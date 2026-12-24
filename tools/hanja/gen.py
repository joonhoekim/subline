#!/usr/bin/env python3
"""Writes the Hanja data of crates/hanja: data/{characters,words,symbols}.txt and tests/ksx1001.txt.

    tools/hanja/gen.py [DIR]

DIR keeps the downloads (a temporary directory otherwise); files already there are used if their
checksums match. The licence texts beside the data are kept by hand.

A word is taken if the frequency survey has it with its Hanja, and hanja.txt agrees. The survey's
proper nouns have no Hanja: theirs is hanja.txt's (only the entries with a note where the key is a
common word too). Results that mix Hangul and Hanja are left out.
"""
import re
import sys
import tempfile
import unicodedata
import urllib.request
import zipfile
from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CRATE = REPO / "crates/hanja"

LIBHANGUL = "https://raw.githubusercontent.com/libhangul/libhangul/7aa71a1477093f8e26598e702bb74a08d880bf51/data/hanja/"
SOURCES = {
    "hanja.txt": (
        LIBHANGUL + "hanja.txt",
        "b1004034589f1357daaea3534a6136f6b5ef825afa8779886b20f0b7908bbe3b",
    ),
    "mssymbol.txt": (
        LIBHANGUL + "mssymbol.txt",
        "4189b27cdf3dd802cba293b2e1abd0cff508585e3e9c31f59169815acdbd0fbb",
    ),
    "Unihan.zip": (
        "https://www.unicode.org/Public/18.0.0/ucd/Unihan.zip",
        "4c93ea9c1f636451729a840978f1667a53886af37ba854fdcce109721c63d43e",
    ),
    "nikl-freq.zip": (
        "https://www.korean.go.kr/common/download.do?file_path=etcData"
        "&c_file_name=0907a2ca-3391-47e8-8216-8867c22add5a_0.zip&o_file_name=freq.zip",
        "fde8b3b47979b7f1273fa423cfe4bfb3298715d831d651ad9fae320e94193d4a",
    ),
}

# A character without a gloss, then the form of the same character that has one. Checked by hand:
# a dictionary's "variant" can be another word (冑 helmet, 胄 descendant).
TWINS = """
絕絶 晚晩 姊姉 豐豊 教敎 国國 来來 礼禮 頼賴 将將 壮壯 双雙 静靜 真眞 賛贊 号號 学學 会會 画畫 医醫 宝寶
寿壽 処處 鉄鐵 荣榮 稳穩 优優 渊淵 顕顯 効效 舘館 叙敍 敘敍 彥彦 兔兎 毀毁 册冊 插揷 弒弑 俞兪 拋抛 濶闊
咲笑 鎻鎖 龎龐 并竝 匀勻 鼔鼓 乹乾 犂犁 崘崙 朢望 旹時 眎視 兖兗 輭軟 穌甦 凑湊 尽盡 鶵雛 麄麤 飆飇 扞捍
熈熙 卹恤 徧遍 亏虧 綉繡 篡簒 槖橐 悊哲 慼慽 韌靭
"""

# The survey writes these characters otherwise than hanja.txt does; a word is offered both ways.
SURVEY_FORMS = str.maketrans("碍隣", "礙鄰")

HAN = "[\u3400-\u9fff\uf900-\ufaff\U00020000-\U0003ffff]"


def fetch(directory: Path) -> None:
    for name, (url, digest) in SOURCES.items():
        path = directory / name
        if not path.exists():
            request = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
            with urllib.request.urlopen(request, timeout=60) as answer:
                path.write_bytes(answer.read())
        found = sha256(path.read_bytes()).hexdigest()
        if found != digest:
            sys.exit(f"{path}: sha256 {found}, expected {digest}")


def nfc(text: str) -> str:
    return unicodedata.normalize("NFC", text)


def entries(path: Path) -> list[list[str]]:
    lines = path.read_text(encoding="utf-8").splitlines()
    return [line.split(":", 2) for line in lines if line and line[0] != "#"]


def unihan(archive: Path) -> tuple[set[str], set[str]]:
    """The characters with a Korean reading, and those of KS X 1001 (its duplicates unified)."""
    read, standard = set(), set()
    with zipfile.ZipFile(archive) as z:
        for name in ("Unihan_Readings.txt", "Unihan_IRGSources.txt"):
            for line in z.read(name).decode().splitlines():
                field = line.split("\t")
                if len(field) != 3 or field[0][0] == "#":
                    continue
                char = nfc(chr(int(field[0][2:], 16)))
                if field[1] == "kHangul":
                    read.add(char)
                elif field[1] == "kIRG_KSource" and field[2].startswith("K0-"):
                    standard.add(char)
    return read, standard


def survey(archive: Path) -> tuple[Counter, list[str]]:
    """How often each (Hangul, Hanja) word occurs, and the proper nouns."""
    words, proper = Counter(), []
    with zipfile.ZipFile(archive) as z:
        tables = [z.read(i).decode("cp949", "replace").splitlines() for i in z.infolist()]
    common = next(t for t in tables if t[0].split("\t")[2] == "풀이")
    names = next(t for t in tables if t[0].split("\t")[2] == "빈도")
    for line in common[1:]:
        field = line.split("\t")
        gloss = re.fullmatch(f"({HAN}{{2,}})[-~\ufffd]*", nfc(field[2].strip()))
        if gloss:
            hanja = gloss[1]
            hangul = re.sub(r"\d+$", "", field[1].strip())[: len(hanja)]
            words[hangul, hanja] += int(field[4].replace(",", ""))
    for line in names[1:]:
        proper.append(line.split("\t")[1].strip())
    return words, proper


def initial_law(a: str, b: str) -> bool:
    """Whether two readings differ only as a word's first syllable changes: 력 역, 녀 여, 락 낙."""
    x, y = ord(a) - 0xAC00, ord(b) - 0xAC00
    if not (0 <= x < 11172 and 0 <= y < 11172) or x % 588 != y % 588:
        return False
    return {x // 588, y // 588} <= {2, 5, 11}


def glosses(singles: list[tuple[str, str, str]]) -> dict[tuple[str, str], str]:
    raw = {(reading, char): text for reading, char, text in singles if text}
    readings = defaultdict(set)
    for reading, char, _ in singles:
        readings[char].add(reading)

    def clean(reading: str, char: str, seen: tuple[str, ...] = ()) -> str:
        parts = []
        same = None
        for part in raw.get((reading, char), "").split(","):
            part = re.sub(r"\([^)]*\)", "", part).strip()
            other = re.match(f"({HAN}).*(字|갖은자)$", part)
            if other:
                same = same or other[1]
            elif part:
                last = part[-1]
                said = " " in part and (
                    last in readings[char] or initial_law(last, reading)
                )
                parts.append(part if said else f"{part} {reading}")
        if not parts and same and same not in seen:
            return clean(reading, same, (*seen, char))
        return ", ".join(dict.fromkeys(parts))

    out = {key: clean(*key) for key in raw}
    out = {key: text for key, text in out.items() if text}
    for char, twin in TWINS.split():
        for reading in readings[char]:
            if (reading, char) not in out and (reading, twin) in out:
                out[reading, char] = out[reading, twin]
    return out


def header(what: str, *sources: str) -> str:
    lines = [what, "Written by tools/hanja/gen.py; do not edit.", "", *sources]
    return "".join(f"# {line}".rstrip() + "\n" for line in lines)


LIBHANGUL_SOURCE = (
    "libhangul 7aa71a1 data/hanja/{}: Copyright (c) {} Choe Hwanjin, BSD-3-Clause",
    "(LICENSE-libhangul.txt)",
)
UNIHAN_SOURCE = "Unihan 18.0.0 {}: Unicode License V3 (LICENSE-unicode.txt)"
SURVEY_SOURCE = "현대 국어 사용 빈도 조사, 국립국어원: 공공누리 제1유형 (LICENSE-nikl.txt)"


def write(path: Path, head: str, table: dict[str, list[str]]) -> None:
    body = "".join(f"{key}\t" + "\t".join(table[key]) + "\n" for key in sorted(table))
    path.write_text(head + body, encoding="utf-8")
    count = sum(map(len, table.values()))
    print(f"{path.relative_to(REPO)}: {len(table)} keys, {count} entries, {path.stat().st_size} bytes")


def main() -> None:
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(scratch)
        fetch(directory)
        table = [(k, nfc(v), note) for k, v, note in entries(directory / "hanja.txt")]
        marks = entries(directory / "mssymbol.txt")
        read, standard = unihan(directory / "Unihan.zip")
        counts, proper = survey(directory / "nikl-freq.zip")

    singles = [e for e in table if len(e[0]) == len(e[1]) == 1]
    gloss = glosses(singles)
    glossed = {char for _, char in gloss}
    characters = defaultdict(dict)
    for wanted in (True, False):
        for reading, char, _ in singles:
            text = gloss.get((reading, char), "")
            if bool(text) == wanted and (char in glossed or char in read):
                characters[reading].setdefault(char, char + text)
    write(
        CRATE / "data/characters.txt",
        header(
            "A reading, then its characters, each with its meaning.",
            LIBHANGUL_SOURCE[0].format("hanja.txt", "2005,2006"),
            LIBHANGUL_SOURCE[1],
            UNIHAN_SOURCE.format("kHangul"),
        ),
        {k: list(v.values()) for k, v in characters.items()},
    )

    known = defaultdict(dict)
    for hangul, hanja, note in table:
        if len(hangul) == len(hanja) > 1 and re.fullmatch(f"{HAN}+", hanja):
            known[hangul].setdefault(hanja, note)
    found = defaultdict(dict)
    for (hangul, hanja), count in counts.items():
        if hanja in known[hangul]:
            found[hangul][hanja] = found[hangul].get(hanja, 0) + count
        elif (other := hanja.translate(SURVEY_FORMS)) in known[hangul]:
            found[hangul][hanja] = count
            found[hangul].setdefault(other, 0)
    words = {}
    for hangul, chosen in found.items():
        order = [*known[hangul], *chosen]
        words[hangul] = sorted(chosen, key=lambda h: (-chosen[h], order.index(h)))
    for hangul in proper:
        notes = known.get(hangul, {})
        named = [h for h, note in notes.items() if note]
        rest = [] if hangul in words else [h for h, note in notes.items() if not note]
        both = list(dict.fromkeys([*words.get(hangul, []), *named, *rest]))
        if both:
            words[hangul] = both
    write(
        CRATE / "data/words.txt",
        header(
            "A word, then its Hanja, the commonest first.",
            LIBHANGUL_SOURCE[0].format("hanja.txt", "2005,2006"),
            LIBHANGUL_SOURCE[1],
            SURVEY_SOURCE,
        ),
        words,
    )

    symbols = defaultdict(list)
    for jamo, rest in ((e[0], ":".join(e[1:])) for e in marks):
        symbol = rest[0]
        if unicodedata.category(symbol) not in ("Zs", "Cf") and symbol not in symbols[jamo]:
            symbols[jamo].append(symbol)
    write(
        CRATE / "data/symbols.txt",
        header(
            "A consonant, then the symbols it stands for.",
            LIBHANGUL_SOURCE[0].format("mssymbol.txt", "2005-2014"),
            LIBHANGUL_SOURCE[1],
        ),
        {jamo: ["".join(s)] for jamo, s in symbols.items()},
    )

    (CRATE / "tests/ksx1001.txt").write_text(
        header(
            "The Hanja of KS X 1001, each once.",
            UNIHAN_SOURCE.format("kIRG_KSource").replace("LICENSE", "../data/LICENSE"),
        )
        + "".join(sorted(standard))
        + "\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
