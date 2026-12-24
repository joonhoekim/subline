#!/usr/bin/env python3
"""Writes data/methods/*.toml from m17n-db and tests/words/*.tsv from CLDR's names.

  gen.py M17N_DB CLDR [M17N]

M17N_DB: the source of m17n-db 1.8.10. CLDR: its source. M17N: m17n.c built against m17n-lib
(cc m17n.c -o m17n $(pkg-config --cflags --libs m17n-shell)); given, a word whose keys m17n-lib
makes something else of is left out and counted. ti-sera.toml, vi-telex and vi-vni are not made here.
"""
import json
import pathlib
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
METHODS = HERE.parent.parent / "data/methods"
WORDS = HERE.parent / "words"
WORDS_EACH = 120

# Method, m17n's file, the virama its consonants end in, whether the file drops it at a word's end.
TABLES = [
    ("am-sera", "am-sera", "", False),
    ("as-phonetic", "as-itrans", "্", False),
    ("bn-phonetic", "bn-itrans", "্", False),
    ("gu-phonetic", "gu-itrans", "્", False),
    ("hi-phonetic", "hi-itrans", "्", True),
    ("kn-phonetic", "kn-itrans", "್", False),
    ("ml-mozhi", "ml-mozhi", "്", False),
    ("mr-phonetic", "mr-itrans", "्", False),
    ("or-phonetic", "or-itrans", "୍", False),
    ("pa-phonetic", "pa-itrans", "੍", False),
    ("ta-phonetic", "ta-itrans", "்", False),
    ("ta-tamil99", "ta-tamil99", "", False),
    ("te-phonetic", "te-itrans", "్", False),
]
POSITION = {"ta-tamil99"}
# Whose names the words are, where it is not the method's own language.
ALSO = {"ti-sera": ("ti", "am-sera")}


def types_itself(key, text):
    """Digits, and symbols m17n gives a conjunct (#: ra below, $: ra above, ^: tra, *: shra), a dot
    below or a Vedic accent that no spelling needs. `_` stays where it is a non-joiner."""
    return key.isdigit() or key in ("#", "$", "^", "*", "]") or (key == "_" and text != "\u200c")


def parse(text):
    """The file's S-expressions: strings as ("text", s), characters as ("char", c)."""
    stack, i = [[]], 0
    while i < len(text):
        c = text[i]
        if c.isspace():
            i += 1
        elif c == ";":
            i = text.index("\n", i)
        elif c == "(":
            stack.append([])
            i += 1
        elif c == ")":
            done = stack.pop()
            stack[-1].append(done)
            i += 1
        elif c == '"':
            i, out = i + 1, ""
            while text[i] != '"':
                i += text[i] == "\\"
                out += text[i]
                i += 1
            stack[-1].append(("text", out))
            i += 1
        elif c == "?":
            i += 1 + (text[i + 1] == "\\")
            stack[-1].append(("char", text[i]))
            i += 1
        else:
            m = re.compile(r"[^\s()\";]+").match(text, i)
            stack[-1].append(m[0])
            i = m.end()
    return stack[0]


def rows(parsed, name):
    """Key to text of one map. What a row does besides inserting (delete, set) is the caller's."""
    out = {}
    for section in parsed:
        if not (isinstance(section, list) and section and section[0] == "map"):
            continue
        for m in section[1:]:
            if name is not None and m[0] != name:
                continue
            for key, *actions in m[1:]:
                if isinstance(key, tuple) and actions:
                    out[key[1]] = "".join(a[1] for a in actions if isinstance(a, tuple))
    return out


def table(source, virama, trims):
    """The sections of a method's file."""
    parsed = parse(source)
    if not virama:
        return {"rules": rows(parsed, None)}
    # A few nuktas in the Kannada file are followed by a non-joiner no vowel could take off.
    consonants = {k: v.rstrip("\u200c ") for k, v in rows(parsed, "consonant").items()}
    independent = rows(parsed, "independent") | rows(parsed, "digit")
    independent |= {k: v for k, v in rows(parsed, "danda").items() if k in ("..", ".,", "...")}
    dependent = {k: v for k, v in rows(parsed, "dependent").items() if v or k == "a"}
    if rows(parsed, "eo-dot-c"):
        independent |= {"e.c": "ऍ", "o.c": "ऑ"}
        dependent |= {"e.c": "ॅ", "o.c": "ॉ"}
    if ".h" in independent and not trims:
        dependent[".h"] = virama
    # "n " is n at the word's end.
    last = {k[0]: v[:-1] for k, v in independent.items() if len(k) == 2 and k[1] == " "}
    independent = {k: v for k, v in independent.items() if k[0] not in last or k[1:] not in (" ", ".", "?", ",")}
    independent = {k: v for k, v in independent.items() if not re.fullmatch(r"M[.?,]", k)}
    independent = {k: v for k, v in independent.items() if not types_itself(k, v)}
    if trims:
        out = {"rules": consonants, "closing": independent}
    else:
        out = {"rules": consonants | independent}
    if last:
        out["last"] = last
    out[f"after.{quoted(virama)}"] = dependent
    return out


def quoted(text):
    return "".join(f"\\u{ord(c):04X}" if c in "\u200c\u200d" else c for c in json.dumps(text, ensure_ascii=False))


def write_method(method, file, virama, trims, sections):
    out = [f"# Converted from {file}.mim of m17n-db 1.8.10 (LGPL-2.1-or-later, LICENSE-m17n.txt) by"]
    out += ["# tests/gen/gen.py, which leaves digits and plain symbols to type themselves; do not edit.", f'reads = "{"position" if method in POSITION else "text"}"']
    if trims:
        out.append(f"ending = {quoted(virama)}")
    for name, section in sections.items():
        out += ["", f"[{name}]"] + [f"{quoted(k)} = {quoted(v)}" for k, v in section.items()]
    (METHODS / f"{method}.toml").write_text("\n".join(out) + "\n", encoding="utf-8")


def names(cldr, language):
    """The words of CLDR's names of places, languages and days, in its order."""
    tags = {"month", "day", "territory", "language", "displayName", "script", "exemplarCity"}
    seen = {}
    for e in ET.parse(cldr / f"common/main/{language}.xml").getroot().iter():
        if e.tag in tags and e.text:
            for word in re.split(r"[\s()\-–/,።፣.:’'\u200c\u200d|0-9A-Za-z\[\]]+", e.text):
                if len(word) > 1:
                    seen[word] = None
    return list(seen)


def spell(word, sections, virama):
    """Keys that should type `word`: the longest text a row gives, by its shortest key."""
    def rank(key):
        return sum(not c.isalpha() for c in key), len(key), key.lower(), key

    def inverse(section):
        out = {}
        for key, text in section.items():
            if text and (text not in out or rank(key) < rank(out[text])):
                out[text] = key
        return out

    plain = inverse(sections["rules"] | sections.get("closing", {}))
    signs = inverse(sections.get(f"after.{quoted(virama)}", {}))
    keys, i = "", 0
    while i < len(word):
        for n in range(min(8, len(word) - i), 0, -1):
            piece = word[i : i + n]
            if virama and piece + virama in plain:
                i += n
                keys += plain[piece + virama]
                sign = next((s for s in (word[i : i + 2], word[i : i + 1]) if s in signs and s != virama), None)
                if sign:
                    keys, i = keys + signs[sign], i + len(sign)
                elif word[i : i + 1] == virama:
                    i += 1
                else:
                    keys += "a"
                break
            if piece in plain:
                keys, i = keys + plain[piece], i + n
                break
        else:
            return None
    return keys


def write_words(method, language, m17n_name, sections, virama, cldr, m17n):
    pairs = [(k, w) for w in names(cldr, language) if (k := spell(w, sections, virama))]
    found = len(pairs)
    if m17n:
        run = subprocess.run([m17n, *m17n_name.split("-", 1)], input="".join(f"{k}\n" for k, _ in pairs),
                             capture_output=True, text=True, check=True)
        made = [line.removesuffix(" ") for line in run.stdout.split("\n")]
        pairs = [(k, w) for (k, w), got in zip(pairs, made) if got == w]
    print(f"{method}: {found} words spelt, {len(pairs)} as m17n-lib makes them")
    pairs = pairs[:: max(1, len(pairs) // WORDS_EACH)][:WORDS_EACH]
    head = [f"# Keys, tab, text. The words are names in CLDR common/main/{language}.xml (Unicode-3.0), spelt back",
            "# with the method's table and kept where m17n-lib makes them of the keys. By tests/gen/gen.py."]
    (WORDS / f"{method}.tsv").write_text("\n".join(head + [f"{k}\t{w}" for k, w in pairs]) + "\n", encoding="utf-8")


def main():
    db, cldr = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    m17n = sys.argv[3] if len(sys.argv) > 3 else None
    made = {}
    for method, file, virama, trims in TABLES:
        source = (db / f"MIM/{file}.mim").read_text(encoding="utf-8")
        assert "GNU Lesser General Public" in source, file
        made[method] = table(source, virama, trims), virama, file
        write_method(method, file, virama, trims, made[method][0])
        write_words(method, method.split("-")[0], file, *made[method][:2], cldr, m17n)
    for method, (language, base) in ALSO.items():
        write_words(method, language, made[base][2], *made[base][:2], cldr, m17n)


main()
