#!/usr/bin/env python3
r"""Makes the file of weights that DACOS listens with (crates/dacos-listen).

    python3 -m venv venv && venv/bin/pip install onnx numpy
    venv/bin/python os/model/make.py discogs-effnet-bsdynamic-1.onnx model
    venv/bin/python os/model/make.py discogs-effnet-bsdynamic-1.onnx model \
        discogs-effnet-bsdynamic-1.json styles

The second also makes the table that tells what kind of music a song is, from
the numbers kept of it (crates/dacos-library/src/styles.rs). It goes on the
card as `.dacos/styles`. It is a file of its own so that `model` stays the
same: with another one all songs would be listened to again.

The network is Discogs-EffNet of the Music Technology Group, Universitat
Pompeu Fabra (https://essentia.upf.edu/models.html). Its licence is CC
BY-NC-SA 4.0: not for anything commercial, and what is made of it is passed on
under the same terms. So neither it nor the files made here are in
the repository. The first goes on the player's card as `.dacos/model`.

The weights become 8 bits, with a scale for each output channel. The last
layer is not the network's own: it turns the 1,280 numbers of a song into 128,
along the directions in which the network tells its 400 styles apart.
"""
import json
import struct
import sys
import zlib

import numpy as np
import onnx
from onnx import numpy_helper

NUMBERS = 128

# What a listener would call the 400 styles, which are named "Genre---Style".
KINDS = (
    "Metal Rock Indie Pop Electronic Downtempo Hip-Hop Jazz Brazilian Soul Blues Folk "
    "Classical World Reggae"
).split()
NO_KIND = 255
# A style by its own name, whatever genre it is filed under.
BY_STYLE = {
    "Brazilian": "Bossa Nova, Bossanova, MPB, Samba, Baião, Batucada, Forró",
    "Indie": "Indie Rock, Indie Pop, Dream Pop, Shoegaze, Lo-Fi, Brit Pop, Post Rock, "
    "Math Rock, Chillwave, Emo",
    "Metal": "Thrash, Metalcore, Deathcore, Grindcore, Goregrind, Pornogrind, Noisecore",
    "Folk": "Folk Rock, Acoustic, Neofolk, Country Rock, Folk, Country, Bluegrass, "
    "Honky Tonk, Hillbilly, Celtic",
    "Downtempo": "Downtempo, Trip Hop, Ambient, Dark Ambient, New Age, Drone, Lounge, "
    "Easy Listening, Illbient, Acid Jazz, Future Jazz, Modern Classical, Leftfield, "
    "Berlin-School",
    "Soul": "Doo Wop, Gospel, Disco",
    "Pop": "Dance-pop, Synth-pop, Europop, Eurobeat, Euro-Disco",
    "Hip-Hop": "Hip Hop, Grime",
    "World": "Bollywood",
}
BY_STYLE = {s.strip(): kind for kind, all in BY_STYLE.items() for s in all.split(",")}
BY_GENRE = {
    "Rock": "Rock",
    "Pop": "Pop",
    "Electronic": "Electronic",
    "Hip Hop": "Hip-Hop",
    "Jazz": "Jazz",
    "Funk / Soul": "Soul",
    "Folk, World, & Country": "World",
    "Latin": "World",
    "Blues": "Blues",
    "Classical": "Classical",
    "Reggae": "Reggae",
}
# The length of what the network gives for a song before it is made 1, and what
# all styles have in common in it, which the 128 numbers leave out. Averages
# over 247 songs.
LENGTH, COMMON = 2.708, -7.089


def kind_of(name):
    genre, style = name.split("---")
    if genre == "Rock" and "Metal" in style:
        return "Metal"
    return BY_STYLE.get(style) if genre in BY_GENRE and style in BY_STYLE else BY_GENRE.get(genre)


def checksum(data):
    """FNV-1a, as in crates/dacos-library/src/sounds.rs."""
    total = 0x811C9DC5
    for byte in data:
        total = (total ^ byte) * 0x01000193 & 0xFFFFFFFF
    return total


def write_styles(target, network, names, styles, bias, directions):
    """How to get from the 128 numbers of a song to the 400 styles, and from
    those to the kinds."""
    assert len(names) == len(styles)
    rows = (styles - styles.mean(0)) @ directions.T * LENGTH
    scale = np.abs(rows).max(axis=1) / 127
    whole = np.clip(np.round(rows / scale[:, None]), -127, 127).astype(np.int8)
    kinds = [kind_of(name) for name in names]
    file = b"DACSTY1\0" + struct.pack("<4I", network, len(names), NUMBERS, len(KINDS))
    file += b"".join(kind.encode().ljust(16, b"\0") for kind in KINDS)
    file += bytes(NO_KIND if kind is None else KINDS.index(kind) for kind in kinds)
    file += scale.astype("<f4").tobytes() + (bias + COMMON).astype("<f4").tobytes()
    file += whole.tobytes()
    with open(target, "wb") as out:
        out.write(file + struct.pack("<I", checksum(file)))
    print(f"{target}: {len(file) + 4} bytes, {len(KINDS)} kinds")


def main(source, target, names=None, table=None):
    graph = onnx.load(source).graph
    values = {t.name: numpy_helper.to_array(t) for t in graph.initializer}
    layers = []
    for node in graph.node:
        if node.op_type == "Conv":
            weights, bias = values[node.input[1]], values[node.input[2]]
            said = {a.name: a for a in node.attribute}
            step, group = said["strides"].ints[0], said["group"].i
            layers.append((weights.astype(np.float64), bias, step, group))
    last = next(n for n in graph.node if n.op_type == "Gemm")
    styles, style_bias = (values[name].astype(np.float64) for name in last.input[1:3])
    assert styles.shape == (400, 1280)

    body = bytearray()

    def layer(rows, bias, order):
        """rows: [outputs][everything else]; order puts the whole numbers right."""
        scale = np.abs(rows).max(axis=1) / 127
        scale[scale == 0] = 1
        whole = np.clip(np.round(rows / scale[:, None]), -127, 127).astype(np.int8)
        body.extend(scale.astype("<f4").tobytes() + np.asarray(bias).astype("<f4").tobytes())
        packed = order(whole).tobytes()
        body.extend(packed + bytes(-len(packed) % 4))

    fours = lambda w: w.reshape(len(w) // 4, 4, -1).transpose(0, 2, 1).copy()
    turned = lambda w: w.T.copy()
    plain = lambda w: w

    first, head = layers[0], layers[-1]
    stem = len(first[0])
    layer(first[0].reshape(stem, 9), first[1], fours)
    blocks, channels, at = [], stem, 1
    while at < len(layers) - 1:
        wide = channels
        if layers[at][3] == 1:
            weights, bias, _, _ = layers[at]
            wide = len(weights)
            assert weights.shape == (wide, channels, 1, 1)
            layer(weights.reshape(wide, channels), bias, fours)
            at += 1
        weights, bias, step, group = layers[at]
        kernel = weights.shape[2]
        assert group == wide and weights.shape == (wide, 1, kernel, kernel)
        layer(weights.reshape(wide, -1), bias, turned)
        (down, down_bias, _, _), (up, up_bias, _, _), (out, out_bias, _, _) = layers[at + 1 : at + 4]
        squeeze = len(down)
        layer(down.reshape(squeeze, wide), down_bias, plain)
        layer(up.reshape(wide, squeeze), up_bias, plain)
        layer(out.reshape(len(out), wide), out_bias, fours)
        blocks.append((wide // channels, kernel, len(out), step, squeeze))
        channels = len(out)
        at += 4
    layer(head[0].reshape(len(head[0]), channels), head[1], fours)
    _, _, directions = np.linalg.svd(styles - styles.mean(0), full_matrices=False)
    layer(directions[:NUMBERS], np.zeros(NUMBERS), plain)

    header = b"DACNET1\0" + struct.pack("<4I", stem, len(head[0]), NUMBERS, len(blocks))
    header += b"".join(struct.pack("<5I", *b) for b in blocks)
    file = header + bytes(body)
    with open(target, "wb") as out:
        out.write(file + struct.pack("<I", zlib.crc32(file)))
    print(f"{target}: {len(file) + 4} bytes, {len(blocks)} blocks, id {zlib.crc32(file):08x}")
    if table:
        with open(names) as said:
            names = json.load(said)["classes"]
        write_styles(table, zlib.crc32(file), names, styles, style_bias, directions[:NUMBERS])


if __name__ == "__main__":
    if len(sys.argv) not in (3, 5):
        sys.exit(__doc__)
    main(*sys.argv[1:])
