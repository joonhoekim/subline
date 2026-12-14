#!/usr/bin/env python3
"""The tests the changes since REV are tried by, as tools/test-changed.toml and cargo say.

    tools/test-changed.py [run|clippy|explain] [REV] [-- cargo nextest args]

REV is HEAD by default: the working tree and the index against it, with files git does not
know yet. `run` runs the tests chosen with cargo nextest, `clippy` lints the crates changed,
`explain` says what each changed path chose.
"""

import json
import pathlib
import re
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(
    subprocess.run(
        ["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True
    ).stdout.strip()
)
COMPOSITOR = "subline"
TEST_FILE = re.compile(r"crates/compositor/tests/([^/]+)\.rs$")


def changed(rev):
    def lines(*args):
        out = subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True)
        return out.stdout.splitlines()

    tracked = lines("diff", "--name-only", "--no-renames", rev, "--")
    untracked = lines("ls-files", "--others", "--exclude-standard")
    return sorted(set(tracked + untracked))


def packages():
    """Each workspace crate's folder and the workspace crates that depend on it, all the way up."""
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    meta = json.loads(out.stdout)
    names = {p["name"] for p in meta["packages"]}
    folder = {
        p["name"]: pathlib.Path(p["manifest_path"]).parent.relative_to(ROOT).as_posix() + "/"
        for p in meta["packages"]
    }
    users = {n: set() for n in names}
    for p in meta["packages"]:
        for d in p["dependencies"]:
            if d["name"] in names:
                users[d["name"]].add(p["name"])

    def up(name):
        seen, todo = {name}, [name]
        while todo:
            for u in users[todo.pop()]:
                if u not in seen:
                    seen.add(u)
                    todo.append(u)
        return seen

    return folder, up


def under(path, prefixes):
    return any(path == p or (p.endswith("/") and path.startswith(p)) for p in prefixes)


class Choice:
    """What the changes run: everything, or whole crates and some of the compositor's tests."""

    def __init__(self):
        self.everything = False
        self.crates = set()
        self.compositor = set()
        self.reasons = []

    def why(self, path, what):
        self.reasons.append(f"{path}: {what}")

    def filterset(self):
        parts = [f"package(={c})" for c in sorted(self.crates)]
        if self.compositor and COMPOSITOR not in self.crates:
            files = " | ".join(f"binary(={t})" for t in sorted(self.compositor))
            parts.append(f"(package(={COMPOSITOR}) & (kind(bin) | {files}))")
        return " | ".join(parts)


def choose(paths, table, folder, up):
    rows = table.get("compositor", [])
    choice = Choice()
    for path in paths:
        if under(path, table.get("everything", [])):
            choice.everything = True
            choice.why(path, "everything")
            continue
        if under(path, table.get("nothing", [])):
            choice.why(path, "nothing")
            continue
        tests = {t for row in rows if under(path, row["paths"]) for t in row["tests"]}
        crate = next((c for c, f in folder.items() if path.startswith(f)), None)
        own = TEST_FILE.match(path)
        if crate == COMPOSITOR and own:
            if not (ROOT / path).exists():
                choice.why(path, "nothing: the test file is gone")
                continue
            tests = {own.group(1)}
        if crate is None:
            if tests:
                choice.compositor |= tests
                choice.why(path, "the compositor's " + " ".join(sorted(tests)))
            else:
                choice.everything = True
                choice.why(path, "everything: in no crate and not in tools/test-changed.toml")
            continue
        crates = up(crate)
        whole = crates - {COMPOSITOR}
        choice.crates |= whole
        said = sorted(whole)
        if COMPOSITOR in crates:
            if tests:
                choice.compositor |= tests
                said.append("the compositor's " + " ".join(sorted(tests)))
            else:
                choice.crates.add(COMPOSITOR)
                said.append("the whole compositor")
        choice.why(path, ", ".join(said))
    return choice


def main():
    args = sys.argv[1:]
    extra = []
    if "--" in args:
        extra = args[args.index("--") + 1 :]
        args = args[: args.index("--")]
    mode = args.pop(0) if args and args[0] in ("run", "clippy", "explain") else "run"
    rev = args[0] if args else "HEAD"

    table = tomllib.loads((ROOT / "tools/test-changed.toml").read_text())
    folder, up = packages()
    paths = changed(rev)
    choice = choose(paths, table, folder, up)

    if mode == "explain":
        print("\n".join(choice.reasons) or f"nothing changed since {rev}")
        print("everything" if choice.everything else (choice.filterset() or "no test"))
        return 0

    if mode == "clippy":
        crates = sorted({c for p in paths for c, f in folder.items() if p.startswith(f)})
        if choice.everything:
            command = ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]
        elif crates:
            command = ["cargo", "clippy", "--all-targets"] + [a for c in crates for a in ("-p", c)] + ["--", "-D", "warnings"]
        else:
            print(f"no crate changed since {rev}")
            return 0
    else:
        if choice.everything:
            command = ["cargo", "nextest", "run", "--workspace"]
        elif choice.crates or choice.compositor:
            command = ["cargo", "nextest", "run", "--workspace", "-E", choice.filterset()]
        else:
            print(f"no test is tried by what changed since {rev}")
            return 0
    command += extra
    print("+ " + " ".join(command), file=sys.stderr)
    return subprocess.run(command, cwd=ROOT).returncode


if __name__ == "__main__":
    sys.exit(main())
