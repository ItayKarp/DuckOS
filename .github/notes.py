#!/usr/bin/env python3
"""Makes the release notes from the whole of the commit messages.

release-please works out the version and lists the first line of each commit;
it has no setting for the text under it. This puts that text in. A change
with two or three pictures is a highlight and comes first; the others are
short points, with their picture if they have one, by kind (its "changelog-sections") and by the areas of .github/notes.json.
How a commit is written for it: docs/versioning.md, §3.

  notes.py write CHANGELOG.md   the newest release in the file, rewritten;
                                printed too, for the pull request
  notes.py check FROM..TO       fails if a commit has no description, or
                                names a picture that is not there
  notes.py pictures FROM..TO    fails if something new has no picture and
                                does not say why ("No picture: a sound")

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
# "Picture: search_best.png | The best two show while you type"
PICTURE = re.compile(r"^Picture: *([^|\s]+) *(?:\| *(.*))?$", re.I)
NO_PICTURE = re.compile(r"^No picture: *\S", re.I)
# Where the pictures are that the interface's tests keep of its screens.
SCREENS = "crates/dacos-ui/tests/golden/"
RELEASE = re.compile(r"^##+ \[?v?\d")
# A pull request holds 65,536 characters, and there is more than this in it.
ROOM = 60_000


def git(*args):
    done = subprocess.run(["git", *args], capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"git {' '.join(args)}: {done.stderr.strip()}")
    return done.stdout


def split(message):
    """The changes of a commit message: (type, scope, title, lines) of each."""
    found, before = [], ""
    for line in message.strip().splitlines():
        header = HEADER.match(line)
        # Another change begins after an empty line, or right under a header.
        if header and (not found or not before or HEADER.match(before)):
            found.append((header[1], header[2] or "", header[3].strip(), []))
        elif found:
            found[-1][3].append(line.rstrip())
        before = line.strip()
    return found


def changes(message):
    """The changes of a commit message: (scope, title, description, pictures)."""
    return [
        (scope, title, description(lines), pictures(lines))
        for _, scope, title, lines in split(message)
    ]


def pictures(lines):
    """The pictures of a change: (path, what is on it) of each."""
    found = [PICTURE.match(line.strip()) for line in lines]
    return [
        (m[1] if "/" in m[1] else SCREENS + m[1], safe((m[2] or "").strip())) for m in found if m
    ]


def description(lines):
    """What is for the release notes: up to "Internal:", without footers, and
    each paragraph and point on one line, since GitHub breaks lines where the
    text does."""
    out, footer = [], False
    for line in lines:
        text = line.strip()
        if re.match(r"internal:", text, re.I):
            break
        if PICTURE.match(text) or NO_PICTURE.match(text):
            continue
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
    """The scope, description and pictures of one line of release-please's."""
    plain = html.unescape(title).strip()
    for other, name, text, shown in changes(message_of(sha)):
        if name == plain:
            return other or scope, text, shown
    print(f"notes.py: {sha} does not say \"{plain}\"", file=sys.stderr)
    return scope, "", []


def images(shown, link):
    """The pictures of a change as HTML, each with what is on it."""
    repository = re.search(r"https://github\.com/([^/]+/[^/]+)/", link)[1]
    found = []
    for path, about in shown:
        # The commit is in the address, so that the picture stays as it was.
        sha = git("log", "-1", "--format=%H", "--", path).strip()
        if not sha:
            print(f"notes.py: there is no picture {path}", file=sys.stderr)
            continue
        address = f"https://raw.githubusercontent.com/{repository}/{sha}/{path}"
        alt = html.escape(html.unescape(about) or Path(path).stem.replace("_", " "))
        found.append((f'<img src="{address}" width="200" alt="{alt}">', about))
    return found


def gallery(found):
    """Pictures side by side, with the words underneath."""
    row = lambda texts: "| " + " | ".join(texts) + " |"
    words = [about.replace("|", "\\|") or " " for _, about in found]
    return "\n".join([row(image for image, _ in found), row(":---:" for _ in found), row(words)])


def point(title, link, about, found):
    """A change as one point of a list, with its own points under it."""
    first, _, more = about.partition("\n\n")
    text = f"- **{title}** {link}"
    if first.startswith("- "):
        more = about
    elif first:
        text += f"<br>{first}"
    for image, words in found:
        more += f"\n\n{image}" + (f"<br><sub>{words}</sub>" if words else "")
    more = "\n".join("  " + line if line else "" for line in more.strip().splitlines())
    return text + (f"\n\n{more}" if more else "")


def section(text, short=False):
    """One release as release-please writes it, made into full notes."""
    areas = json.loads((HERE / "notes.json").read_text(encoding="utf-8"))["areas"]
    place = {scope: i for i, area in enumerate(areas) for scope in area["scopes"]}
    names = [area["name"] for area in areas]
    head, *kinds = re.split(r"(?m)^### ", text)
    highlights, first, parts, seen = [], [], [], False
    for kind in kinds:
        name, _, body = kind.partition("\n")
        name, entries, rest = name.strip(), {}, []
        for line in body.strip().splitlines():
            entry = ENTRY.match(line)
            if not entry:
                rest.append(line)
                continue
            seen = True
            scope, title, link, sha = entry.groups()
            scope, about, shown = described(scope or "", title, sha)
            if short:
                about = about.split("\n\n")[0]
            at = place.get(scope, place[""])
            found = images(shown, link)
            if len(found) > 1:
                text_of = "\n\n".join(filter(None, [f"#### {title}", about, gallery(found), f"<sub>{link}</sub>"]))
                highlights.append((at, text_of))
            else:
                entries.setdefault(at, []).append(point(title, link, about, found))
        if any(rest):
            # What asks something of the listener has no commit beside it. It
            # stays as it is, before everything else.
            first.append(f"### {name}\n\n" + "\n".join(rest).strip())
        if entries:
            parts.append((name, entries))
    if not seen:
        return text.strip()
    out = [head.strip()] + first
    if highlights:
        out.append("### Highlights")
        out += [text for _, text in sorted(highlights, key=lambda h: h[0])]
    for name, entries in parts:
        out.append(f"### {'Also new' if highlights and name == 'New' else name}")
        for at in sorted(entries):
            out += [f"#### {names[at]}", "\n".join(entries[at])]
    return "\n\n".join(out)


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


def commits_in(commits):
    """(number, message) of each but the release pull request's own."""
    for sha in git("rev-list", "--no-merges", "--reverse", commits).split():
        message = git("log", "-1", "--format=%B", sha).strip()
        if not re.match(r"chore\(\S+\): release ", message):
            yield sha, message


def fail(bad):
    for line in bad:
        print(f"::error::{line} (docs/versioning.md §3)")
    sys.exit(1 if bad else 0)


def check(commits):
    bad = []
    top = git("rev-parse", "--show-toplevel").strip()
    for sha, message in commits_in(commits):
        first = message.partition("\n")[0]
        if not HEADER.match(first):
            bad.append(f"{sha[:7]} \"{first}\": the first line is not \"type(scope): What changed\"")
        for _, title, text, shown in changes(message_of(sha)):
            if not text:
                bad.append(f"{sha[:7]} \"{title}\" has no description")
            for path, _ in shown:
                if not Path(top, path).is_file():
                    bad.append(f"{sha[:7]} names a picture that is not there, {path}")
    fail(bad)


def pictured(commits):
    bad = []
    for sha, _ in commits_in(commits):
        for kind, _, title, lines in split(message_of(sha)):
            if kind != "feat" or pictures(lines):
                continue
            if not any(NO_PICTURE.match(line.strip()) for line in lines):
                bad.append(f"{sha[:7]} \"{title}\" is new and has no picture")
    fail(bad)


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["write", name]:
            write(name)
        case ["check", commits]:
            check(commits)
        case ["pictures", commits]:
            pictured(commits)
        case _:
            sys.exit(__doc__)
