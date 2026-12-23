#!/usr/bin/env python3
"""Makes the release notes from the whole of the commit messages.

release-please works out the version and lists the first line of each commit;
it has no setting for the text under it. This puts that text in, and sorts
the changes of each kind (its "changelog-sections") by the areas of
.github/notes.json. How a commit is written for it: docs/versioning.md, §3.

  notes.py write CHANGELOG.md   the newest release in the file, rewritten;
                                printed too, for the pull request
  notes.py check FROM..TO       fails if a commit has no description

What a pushed commit says cannot be changed. A file
.github/release-notes/<its number, 7 or more digits>.md is used in its place.
"""

import html
import json
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TYPES = "feat|fix|perf|revert|docs|test|refactor|build|ci|chore|style"
HEADER = re.compile(rf"^({TYPES})(?:\(([^)]*)\))?!?: (.+)$")
# "* **ui:** What changed ([1234567](https://...))", as release-please writes.
ENTRY = re.compile(r"^\* (?:\*\*(.+?):\*\* )?(.+?) (\(\[([0-9a-f]{7,40})\]\(\S+?\)\).*)$")
RELEASE = re.compile(r"^##+ \[?v?\d")
# A pull request holds 65,536 characters, and there is more than this in it.
ROOM = 60_000


def git(*args):
    done = subprocess.run(["git", *args], capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"git {' '.join(args)}: {done.stderr.strip()}")
    return done.stdout


def changes(message):
    """The changes of a commit message: (scope, title, description) of each."""
    found, before = [], ""
    for line in message.strip().splitlines():
        header = HEADER.match(line)
        # Another change begins after an empty line, or right under a header.
        if header and (not found or not before or HEADER.match(before)):
            found.append((header[2] or "", header[3].strip(), []))
        elif found:
            found[-1][2].append(line.rstrip())
        before = line.strip()
    return [(scope, title, description(lines)) for scope, title, lines in found]


def description(lines):
    """What is for the release notes: up to "Internal:", without footers, and
    each paragraph and point on one line, since GitHub breaks lines where the
    text does."""
    out, footer = [], False
    for line in lines:
        text = line.strip()
        if re.match(r"internal:", text, re.I):
            break
        if re.match(r"(BREAKING[ -]CHANGE|Release-As|Co-authored-by|Signed-off-by): ", text, re.I):
            footer = True
            continue
        if not text:
            footer = False
            out.append("")
        elif footer:
            continue
        elif re.match(r"[-*] ", text):
            if out and out[-1] and not out[-1].startswith("- "):
                out.append("")
            out.append("- " + text[2:])
        elif out and out[-1]:
            out[-1] += " " + text
        else:
            out.append(text)
    text = re.sub(r"\n{3,}", "\n\n", "\n".join(out)).strip()
    return "\n".join(safe(line) for line in text.splitlines())


def safe(line):
    """Nothing in it is taken for a heading, a rule, HTML or somebody's name."""
    line = re.sub(r"^(#+ |-{3,}$|={3,}$)", r"\\\1", line)
    parts = re.split(r"(`[^`]*`)", line)
    for i in range(0, len(parts), 2):
        part = parts[i].replace("<", "&lt;").replace(">", "&gt;")
        parts[i] = re.sub(r"(?<!\w)@(?=\w)", "@\u200b", part)
    return "".join(parts)


def message_of(sha):
    for file in sorted((HERE / "release-notes").glob("*.md")):
        if sha.startswith(file.stem) or file.stem.startswith(sha):
            return file.read_text(encoding="utf-8")
    return git("log", "-1", "--format=%B", sha)


def described(scope, title, sha):
    """The scope and the description of one line of release-please's."""
    plain = html.unescape(title).strip()
    for other, name, text in changes(message_of(sha)):
        if name == plain:
            return other or scope, text
    print(f"notes.py: {sha} does not say \"{plain}\"", file=sys.stderr)
    return scope, ""


def section(text, short=False):
    """One release as release-please writes it, made into full notes."""
    areas = json.loads((HERE / "notes.json").read_text(encoding="utf-8"))["areas"]
    place = {scope: i for i, area in enumerate(areas) for scope in area["scopes"]}
    names = [area["name"] for area in areas]
    head, *kinds = re.split(r"(?m)^### ", text)
    glance, parts = [], []
    for kind in kinds:
        name, _, body = kind.partition("\n")
        entries, rest = {}, []
        for line in body.strip().splitlines():
            entry = ENTRY.match(line)
            if not entry:
                rest.append(line)
                continue
            scope, title, link, sha = entry.groups()
            scope, about = described(scope or "", title, sha)
            if short:
                about = about.split("\n\n")[0]
            at = place.get(scope, place[""])
            entries.setdefault(at, []).append((title, link, about))
        # What asks something of the listener has no commit beside it, and
        # stays as it is.
        out = [f"### {name.strip()}"] + (["\n".join(rest).strip()] if any(rest) else [])
        for at in sorted(entries):
            out.append(f"#### {names[at]}")
            for title, link, about in entries[at]:
                out.append(f"**{title}** {link}")
                if about:
                    out.append(about)
        parts.append("\n\n".join(out))
        if entries:
            lines = [f"- {title}" for at in sorted(entries) for title, _, _ in entries[at]]
            glance.append((name.strip(), lines))
    if not glance:
        return text.strip()
    out = [head.strip()]
    if sum(len(lines) for _, lines in glance) > 3:
        out.append("### In short")
        out += [f"**{name}**\n\n" + "\n".join(lines) for name, lines in glance]
    return "\n\n".join(out + parts)


def write(name):
    file = Path(name)
    lines = file.read_text(encoding="utf-8").splitlines()
    starts = [i for i, line in enumerate(lines) if RELEASE.match(line)] + [len(lines)]
    if len(starts) < 2:
        sys.exit(f"{name} has no release in it")
    old = "\n".join(lines[starts[0] : starts[1]])
    new = section(old)
    text = "\n".join(lines[: starts[0]] + [new, ""] + lines[starts[1] :])
    file.write_text(text.rstrip() + "\n", encoding="utf-8")
    if len(new) > ROOM:
        print("notes.py: too long for a pull request, so shortened there", file=sys.stderr)
        new = section(old, short=True)
    print(new)


def check(commits):
    bad = []
    for sha in git("rev-list", "--no-merges", "--reverse", commits).split():
        message = git("log", "-1", "--format=%B", sha).strip()
        first = message.partition("\n")[0]
        # The release pull request's own.
        if re.match(r"chore\(\S+\): release ", first):
            continue
        said = changes(message_of(sha))
        if not HEADER.match(first):
            bad.append(f"{sha[:7]} \"{first}\": the first line is not \"type(scope): What changed\"")
        bad += [f"{sha[:7]} \"{title}\" has no description" for _, title, text in said if not text]
    for line in bad:
        print(f"::error::{line} (docs/versioning.md §3)")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["write", name]:
            write(name)
        case ["check", commits]:
            check(commits)
        case _:
            sys.exit(__doc__)
