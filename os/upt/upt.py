#!/usr/bin/env python3
"""Unpack, check, patch and pack `.upt` firmware for the TempoTec Variations V1.

The format, as read from the maker's 1.1 and 1.2 files (see docs/first-flash-plan.md):

  v1.upt                      an ISO 9660 image, volume "CDROM", system id "LINUX"
    ota_config.in             "current_version=0"
    ota_v0/ota_update.in      per image: img_type, img_name, img_size, img_md5
    ota_v0/ota_v0.ok          one newline
    ota_v0/ota_md5_<name>.<md5 of the image>
                              one line per chunk: that chunk's MD5
    ota_v0/<name>.<NNNN>.<md5>
                              chunk NNNN of the image, 512 KiB each (the last
                              one shorter). The MD5 in the name is that of the
                              chunk before it; chunk 0000 carries the image's.
  v1_md5.txt                  beside it: "<md5 of v1.upt>  output/v1/images/v1.upt"

There is no signature. The images are `xImage` (kernel) and `rootfs.squashfs`.

Needs on the PATH: xorriso, unsquashfs and mksquashfs (squashfs-tools 4.6 or
later). Run it as `python3 -I os/upt/upt.py ...`.

Commands:
  unpack <v1.upt> <dir>       check everything and write the images to <dir>
  pack <dir> <out.upt>        build a .upt (and its _md5.txt) from the images in <dir>
  rename <in.squashfs> <out.squashfs> <old path> <new path>
                              rebuild a root filesystem with one file renamed
                              and nothing else changed
  insert <in.squashfs> <out.squashfs> <path> <lines>
                              rebuild it with the text of the file <lines> put
                              into the script <path>, after its first line
  rebuild <in.squashfs> <out.squashfs>
                              the same with no change, to test that a rebuild
                              is faithful
  ls <squashfs>               every entry with mode, owner, size and content hash
"""

import hashlib
import os
import re
import subprocess
import sys
import tempfile

CHUNK = 512 * 1024
# Where a filesystem description (unsquashfs -pf) stops listing entries and
# the files' bytes begin.
DATA_MARKER = b"\n#\n# START OF DATA - DO NOT MODIFY\n#\n"
ORDER = ["xImage", "rootfs.squashfs"]
TYPES = {"xImage": "kernel", "rootfs.squashfs": "rootfs"}
MD5_PATH_IN_TXT = "output/v1/images/v1.upt"


def die(message):
    sys.exit(f"upt: {message}")


def md5(data):
    return hashlib.md5(data).hexdigest()


def md5_file(path):
    digest = hashlib.md5()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def run(args, **kwargs):
    result = subprocess.run(args, capture_output=True, **kwargs)
    if result.returncode != 0:
        die(f"{args[0]} failed:\n{result.stderr.decode(errors='replace')[-2000:]}")
    return result.stdout


def parse_update_in(text):
    """The images listed in ota_update.in, in order."""
    images, current = [], None
    for line in text.splitlines():
        if "=" not in line:
            continue
        key, value = line.split("=", 1)
        if key == "img_type":
            current = {"type": value}
            images.append(current)
        elif current is not None and key.startswith("img_"):
            current[key[4:]] = value
    return images


# ---------------------------------------------------------------- unpack

def unpack(upt, out):
    if os.path.exists(out) and os.listdir(out):
        die(f"{out} is not empty")
    os.makedirs(out, exist_ok=True)
    md5_txt = os.path.join(os.path.dirname(os.path.abspath(upt)), "v1_md5.txt")
    whole = md5_file(upt)
    if os.path.exists(md5_txt):
        stated = open(md5_txt).read().split()[0]
        if stated != whole:
            die(f"{upt} has MD5 {whole}, but v1_md5.txt says {stated}")
        print(f"whole file  {whole}  matches v1_md5.txt")
    else:
        print(f"whole file  {whole}  (no v1_md5.txt beside it to compare)")

    with tempfile.TemporaryDirectory() as tmp:
        run(["xorriso", "-osirrox", "on", "-indev", upt, "-extract", "/", tmp])
        run(["chmod", "-R", "u+w", tmp])
        config = open(os.path.join(tmp, "ota_config.in")).read()
        version = re.search(r"current_version=(\d+)", config)
        if not version:
            die("ota_config.in names no current_version")
        folder = os.path.join(tmp, f"ota_v{version.group(1)}")
        if not os.path.exists(os.path.join(folder, f"ota_v{version.group(1)}.ok")):
            die("the .ok marker is missing")
        images = parse_update_in(open(os.path.join(folder, "ota_update.in")).read())
        if not images:
            die("ota_update.in lists no images")
        known = {"ota_update.in", f"ota_v{version.group(1)}.ok"}
        for image in images:
            name, size, want = image["name"], int(image["size"]), image["md5"]
            manifest = f"ota_md5_{name}.{want}"
            known.add(manifest)
            chunk_md5s = open(os.path.join(folder, manifest)).read().split()
            data, previous = bytearray(), want
            for n, chunk_md5 in enumerate(chunk_md5s):
                chunk_name = f"{name}.{n:04d}.{previous}"
                known.add(chunk_name)
                path = os.path.join(folder, chunk_name)
                if not os.path.exists(path):
                    die(f"chunk {chunk_name} is missing: the chain is broken")
                chunk = open(path, "rb").read()
                if md5(chunk) != chunk_md5:
                    die(f"chunk {chunk_name} does not match its MD5")
                if len(chunk) != CHUNK and n != len(chunk_md5s) - 1:
                    die(f"chunk {chunk_name} is {len(chunk)} bytes, not {CHUNK}")
                data += chunk
                previous = chunk_md5
            if len(data) != size:
                die(f"{name} is {len(data)} bytes; ota_update.in says {size}")
            if md5(data) != want:
                die(f"{name} does not match its MD5")
            with open(os.path.join(out, name), "wb") as f:
                f.write(data)
            print(f"{image['type']:<7} {name:<16} {size:>9} bytes  {want}  {len(chunk_md5s)} chunks, all good")
        extra = sorted(set(os.listdir(folder)) - known)
        for name in extra:
            # Carried over as they are (firmware 1.3 has ota_compatibility.in).
            os.makedirs(os.path.join(out, "extra"), exist_ok=True)
            data = open(os.path.join(folder, name), "rb").read()
            open(os.path.join(out, "extra", name), "wb").write(data)
            print(f"extra   {name}  kept")


# ------------------------------------------------------------------ pack

def pack(images_dir, out):
    names = [n for n in ORDER if os.path.exists(os.path.join(images_dir, n))]
    if names != ORDER:
        die(f"{images_dir} must hold {' and '.join(ORDER)}")
    with tempfile.TemporaryDirectory() as tmp:
        folder = os.path.join(tmp, "ota_v0")
        os.makedirs(folder)
        open(os.path.join(tmp, "ota_config.in"), "w").write("current_version=0\n")
        open(os.path.join(folder, "ota_v0.ok"), "w").write("\n")
        update_in = "ota_version=0\n\n"
        for name in names:
            data = open(os.path.join(images_dir, name), "rb").read()
            whole = md5(data)
            previous, lines = whole, []
            for n in range(0, max(1, -(-len(data) // CHUNK))):
                chunk = data[n * CHUNK:(n + 1) * CHUNK]
                open(os.path.join(folder, f"{name}.{n:04d}.{previous}"), "wb").write(chunk)
                previous = md5(chunk)
                lines.append(previous)
            open(os.path.join(folder, f"ota_md5_{name}.{whole}"), "w").write(
                "".join(line + "\n" for line in lines))
            update_in += (f"img_type={TYPES[name]}\nimg_name={name}\n"
                          f"img_size={len(data)}\nimg_md5={whole}\n\n")
            print(f"{TYPES[name]:<7} {name:<16} {len(data):>9} bytes  {whole}  {len(lines)} chunks")
        open(os.path.join(folder, "ota_update.in"), "w").write(update_in)
        extra = os.path.join(images_dir, "extra")
        if os.path.isdir(extra):
            for name in sorted(os.listdir(extra)):
                data = open(os.path.join(extra, name), "rb").read()
                open(os.path.join(folder, name), "wb").write(data)
        run(["xorriso", "-as", "mkisofs", "-r", "-J", "-V", "CDROM", "-sysid", "LINUX",
             "-quiet", "-o", out, tmp])
    whole = md5_file(out)
    stem = os.path.splitext(out)[0]
    open(f"{stem}_md5.txt", "w").write(f"{whole}  {MD5_PATH_IN_TXT}\n")
    print(f"wrote {out} ({os.path.getsize(out)} bytes, MD5 {whole}) and {stem}_md5.txt")


# --------------------------------------------------------------- squashfs

def superblock(path):
    """What mksquashfs must be told to build the same kind of filesystem."""
    text = run(["unsquashfs", "-s", path]).decode()

    def find(pattern):
        match = re.search(pattern, text)
        if not match:
            die(f"could not read {pattern!r} from the superblock of {path}")
        return match.group(1)

    options = ["-comp", find(r"Compression (\w+)"), "-b", find(r"Block size (\d+)")]
    # The creation time is bytes 8..12 of the superblock, little-endian.
    with open(path, "rb") as f:
        header = f.read(12)
    if header[:4] != b"hsqs":
        die(f"{path} is not a little-endian squashfs")
    seconds = str(int.from_bytes(header[8:12], "little"))
    if "Tailends are not packed" in text:
        options.append("-no-tailends")
    if "Duplicates are not removed" in text:
        options.append("-no-duplicates")
    if "not exportable" in text:
        options.append("-no-exports")
    # Anything else that differs from mksquashfs's defaults would show up as
    # a rebuilt image that is not identical to its source; `rebuild` tests that.
    return options, seconds, text


def with_lines(data, path, lines):
    """The description with `lines` put after the first line of the file at `path`.

    The file's new bytes go to the end of the data, and its entry says so; every
    other entry, and all the bytes there were, stay as they are.
    """
    split = data.find(DATA_MARKER)
    if split < 0:
        die("the description has no data section; is squashfs-tools 4.6 or later?")
    start = split + len(DATA_MARKER)
    head, body = data[:split], data[start:]
    entry = re.compile(
        rb"^" + re.escape(path) + rb" R (\d+ \d+ \S+ \S+) (\d+) (\d+) (\d+)$", re.M)
    found = entry.findall(head)
    if len(found) != 1:
        die(f"{path.decode()} was found {len(found)} times among the files, expected once")
    owner, size, offset, sparse = found[0]
    old = body[int(offset):int(offset) + int(size)]
    first, newline, rest = old.partition(b"\n")
    if not first.startswith(b"#!") or not newline:
        die(f"{path.decode()} is not a script")
    if lines in old:
        die(f"{path.decode()} has these lines already")
    new = first + newline + lines + rest
    line = b"%s R %s %d %d %s" % (path, owner, len(new), len(body), sparse)
    return entry.sub(lambda _: line, head) + DATA_MARKER + body + new


def rebuild(source, out, rename=None, insert=None):
    """Rebuilds a squashfs from its own description, optionally with one path
    renamed, or with lines put into one script.

    unsquashfs -pf writes the whole filesystem as a "pseudo file": one line
    per entry (path, type, mode, owner, and for files where their bytes are),
    followed by the bytes. mksquashfs reads it back. Nothing is extracted to
    the Mac's disk, so ownership, device nodes and names that differ only in
    case survive without root.
    """
    options, seconds, _ = superblock(source)
    with tempfile.TemporaryDirectory() as tmp:
        pseudo = os.path.join(tmp, "pseudo")
        run(["unsquashfs", "-pf", pseudo, source])
        if rename:
            old, new = (p.strip("/").encode() for p in rename)
            if len(old) != len(new):
                die("the new path must be as long as the old one")
            data = open(pseudo, "rb").read()
            split = data.find(DATA_MARKER)
            if split < 0:
                die("the description has no data section; is squashfs-tools 4.6 or later?")
            # Only the list of entries is touched, never the files' bytes.
            # An entry line starts with its path; the new one is as long, so
            # every offset into the data stays right.
            head, body = data[:split], data[split:]
            needle = b"\n" + old + b" "
            count = head.count(needle)
            if count != 1:
                die(f"{old.decode()} was found {count} times among the entries, expected once")
            if head.count(b"\n" + new + b" ") != 0:
                die(f"{new.decode()} already exists")
            open(pseudo, "wb").write(head.replace(needle, b"\n" + new + b" ") + body)
        if insert:
            path, lines = insert
            data = open(pseudo, "rb").read()
            data = with_lines(data, path.strip("/").encode(), open(lines, "rb").read())
            open(pseudo, "wb").write(data)
        if os.path.exists(out):
            os.remove(out)
        args = ["mksquashfs", "-", out, "-pf", pseudo, "-noappend", "-quiet", "-no-progress"]
        args += options
        if seconds:
            args += ["-mkfs-time", seconds]
        run(args)
    print(f"wrote {out} ({os.path.getsize(out)} bytes, MD5 {md5_file(out)})")
    print("  built with: " + " ".join(options + (["-mkfs-time", seconds] if seconds else [])))


def listing(path):
    """Every entry as "mode owner size-or-target path content-hash", sorted by path."""
    with tempfile.TemporaryDirectory() as tmp:
        pseudo = os.path.join(tmp, "pseudo")
        run(["unsquashfs", "-pf", pseudo, path])
        data = open(pseudo, "rb").read()
    split = data.find(DATA_MARKER)
    if split < 0:
        die("the description has no data section; is squashfs-tools 4.6 or later?")
    head, body = data[:split], data[split + len(DATA_MARKER):]
    lines = []
    for line in head.split(b"\n"):
        if not line or line.startswith(b"#"):
            continue
        text = line.decode(errors="surrogateescape")
        # "<path> R <time> <mode> <uid> <gid> <size> <offset> <sparse>" for a file.
        match = re.match(r"^(.*) R (\d+) (\d+) (\S+) (\S+) (\d+) (\d+) (\d+)$", text)
        if match:
            name, time, mode, uid, gid, size, offset, _ = match.groups()
            digest = md5(body[int(offset):int(offset) + int(size)])
            lines.append(f"{name}\tfile {time} {mode} {uid}:{gid} {size} {digest}")
        else:
            # Directories and symbolic links: "<path> <type> <time> <mode> <uid>
            # <gid> [target]". Hard links: "<path> L <the file it is>".
            match = re.match(r"^(.*) ([A-Za-z]) (\d+ \d+ \S+ \S+.*)$", text) or re.match(
                r"^(.*) (L) (.*)$", text)
            if not match:
                die(f"could not read the entry {text!r}")
            lines.append(f"{match.group(1)}\t{match.group(2)} {match.group(3)}")
    return sorted(lines)


def main(argv):
    if len(argv) == 4 and argv[1] == "unpack":
        unpack(argv[2], argv[3])
    elif len(argv) == 4 and argv[1] == "pack":
        pack(argv[2], argv[3])
    elif len(argv) == 6 and argv[1] == "rename":
        rebuild(argv[2], argv[3], rename=(argv[4], argv[5]))
    elif len(argv) == 6 and argv[1] == "insert":
        rebuild(argv[2], argv[3], insert=(argv[4], argv[5]))
    elif len(argv) == 4 and argv[1] == "rebuild":
        rebuild(argv[2], argv[3])
    elif len(argv) == 3 and argv[1] == "ls":
        print("\n".join(listing(argv[2])))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv)
