#!/usr/bin/env python3
"""Makes the file of weights that DACOS listens with (crates/dacos-listen).

    python3 -m venv venv && venv/bin/pip install onnx numpy
    venv/bin/python os/model/make.py discogs-effnet-bsdynamic-1.onnx model

The network is Discogs-EffNet of the Music Technology Group, Universitat
Pompeu Fabra (https://essentia.upf.edu/models.html). Its licence is CC
BY-NC-SA 4.0: not for anything commercial, and what is made of it is passed on
under the same terms. So neither it nor the file made here is in the
repository. The file goes on the player's card as `.dacos/model`.

The weights become 8 bits, with a scale for each output channel. The last
layer is not the network's own: it turns the 1,280 numbers of a song into 128,
along the directions in which the network tells its 400 styles apart.
"""
import struct
import sys
import zlib

import numpy as np
import onnx
from onnx import numpy_helper

NUMBERS = 128


def main(source, target):
    graph = onnx.load(source).graph
    values = {t.name: numpy_helper.to_array(t) for t in graph.initializer}
    layers = []
    for node in graph.node:
        if node.op_type == "Conv":
            weights, bias = values[node.input[1]], values[node.input[2]]
            said = {a.name: a for a in node.attribute}
            step, group = said["strides"].ints[0], said["group"].i
            layers.append((weights.astype(np.float64), bias, step, group))
    styles = next(n for n in graph.node if n.op_type == "Gemm")
    styles = values[styles.input[1]].astype(np.float64)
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


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
