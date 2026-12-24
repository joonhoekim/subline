#!/usr/bin/env python3
"""Writes crates/symbols/data/symbols.txt.

    tools/symbols/gen.py [--cache DIR] [--check]

The sources are downloaded into DIR (a temporary directory without it) and checked against the
checksums below. --check writes nothing and fails if the file would change.
"""

import argparse
import hashlib
import pathlib
import re
import sys
import tempfile
import unicodedata
import urllib.request
import xml.etree.ElementTree as ET

DATA = pathlib.Path(__file__).resolve().parents[2] / "crates/symbols/data"
CLDR = "https://raw.githubusercontent.com/unicode-org/cldr/1b98531561a28455c66522b7fdff24718433472a"
UNICODE = "https://www.unicode.org/Public/18.0.0"
SOURCES = {
    "ko.xml": (
        f"{CLDR}/common/annotations/ko.xml",
        "a218aeb90eb919826ed8bddc174941ba45713e03be87ae11f8d0529363c3a2e6",
    ),
    "ko-derived.xml": (
        f"{CLDR}/common/annotationsDerived/ko.xml",
        "f03e72542e5178babfa085aeabda6e33f88191a41164c7806ebf6e07701d392c",
    ),
    "en.xml": (
        f"{CLDR}/common/annotations/en.xml",
        "14d0e9bb5003c085250df4ac7bd7ba1e26d92e74174d7a3a2f42dc16e07fb155",
    ),
    "en-derived.xml": (
        f"{CLDR}/common/annotationsDerived/en.xml",
        "a4a6c1a4c341d94179cb116623c5f44c47400a5bc55da483423ef7430ecf622e",
    ),
    "emoji-test.txt": (
        f"{UNICODE}/emoji/emoji-test.txt",
        "8f3735cda1f92a779d78af67cf86066bb1f07143dc22f2ac29394d9bc57ab21a",
    ),
    "UnicodeData.txt": (
        f"{UNICODE}/ucd/UnicodeData.txt",
        "0736451de439ae7baf1425136617da495e09ee5afbe6e394374db7009ea08950",
    ),
}

HEADER = """\
# Made by tools/symbols/gen.py: change names.txt or the script, not this file.
# From CLDR 49.1 annotations (ko, en), emoji-test.txt and UnicodeData.txt of Unicode 18.0,
# Copyright 1991-2026 Unicode, Inc., under the Unicode License v3 (UNICODE-LICENSE.txt), and names.txt.
# symbol, group, Korean name, Korean keywords, English name, English keywords; tabs between, | in a list
"""

EMOJI_GROUPS = {
    "Smileys & Emotion": "smileys",
    "People & Body": "people",
    "Animals & Nature": "animals",
    "Food & Drink": "food",
    "Travel & Places": "travel",
    "Activities": "activities",
    "Objects": "objects",
    "Symbols": "signs",
    "Flags": "flags",
}


def span(first, last):
    return "".join(map(chr, range(ord(first), ord(last) + 1)))


# The symbols that are not emoji, each group in the order it is shown.
SYMBOLS = {
    "punctuation": "·…※「」『』〈〉《》【】〔〕“”‘’—–•ㆍ・‥～〜、。†‡§¶〃―‐‹›«»〖〗„‚¡¿‽‖¦⁂‾‸‧⁄",
    "arrows": (
        "→←↑↓↔↕⇒⇐⇔⇑⇓⇕↗↘↙↖➜➔➤↩↪↵⏎↻↺⇄⇆⇅⟶⟵⟷⟹⟸⟺☞☜☝☟"
        "⇨⇦⇧⇩⇢⇠⇡⇣↳↲↱↰↴↷↶⇉⇇⇈⇊⇵↦↤↥↧↨↹⇥⇤⇀⇁↼↽↾↿⇂⇃⇌⇋↠↞↟↡↣↢↬↫⇛⇚⇝⇜↝↜↭↛↚↮⇏⇍⇎⇗⇘⇙⇖⇞⇟↸↯"
    ),
    "shapes": (
        "★☆●○■□▲△▼▽◆◇▶▷◀◁◎♥♡♠♤♣♧♦♢✓✔✕✖✗✘☐☑☒◈▣◉▢◯✚✦✧✩✪✳✴❖❤❥❀✿❁❄"
        "◊◦▴▵▾▿▸▹◂◃►▻◄◅▬▭▮▰◐◑◒◓◔◕◖◗◌◍◘◙◜◝◞◟◠◡◢◣◤◥◿⊿◳◷▤▥▦▧▨▩"
    ),
    "math": (
        "±×÷−≠≈≒≡≤≥<>√∞∑∫π∴∵∂∆∇∏∈∋∉⊂⊃⊆⊇∪∩∅∀∃∄∧∨¬∠⊥∥∽∝≪≫≦≧∓∛∜∬∮"
        "½⅓⅔¼¾⅕⅖⅗⅘⅙⅚⅛⅜⅝⅞⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁽⁾ⁿ₀₁₂₃₄₅₆₇₈₉₊₋₍₎ℕℤℚℝℂ"
        "≃≅≌≖≣∼∾≬≮≯≳≺≻⊁⩽⪍⪚⪺⋘⋙⊕⊖⊗⊘⊙⊚⊛⊞⊟⋅∙∘∗∕⋆∟∣∶∷∎⋁⋂⋃⋒⋈⋭⊮⊰⊱⊶⊹⋮⋯⋰⋱⨧⨯⨼⩣"
    ).translate({ord(c): None for c in "<>π"}),
    "currency": "₩$€¥£￦￥¢₿₹₽₱฿₫₺₴₪₮₸₦₲₡₭₵₾₼৳៛֏؋﷼₨¤₣₤₧₥₰₢₳₶₷",
    "units": (
        "℃℉°′″‴‰‱㎜㎝㎞㎡㎢㎟㎠㏊㎥㎤㎣㎦㎎㎏㎍㏏ℓ㎖㎗㎘㎕㏄㎧㎨㎐㎑㎒㎓㎔㎾㎿㎽㎼㎻㎺㎸㎹㎷㎶㎵㎴"
        "㎃㎄㎂㎁㎀\u2126㏀㏁㏈㎈㎉㎩㎪㎫㎬㎛㎚㎙\u212b\u00b5㎳㎲㎱㎰㎌㎋㎊㎭㎮㎯㏖㏅㏐㏓㏜㏉㏃㏝㏛㏆"
    ),
    "enclosed": (
        span("①", "⑳") + "⓪" + span("㉑", "㉟") + span("㊱", "㊿")
        + span("❶", "❿") + span("⓫", "⓴") + "⓿" + span("⑴", "⒇")
        + span("㉠", "㉭") + span("㉮", "㉻") + span("㈀", "㈍") + span("㈎", "㈛").replace("㈔", "")
        + span("ⓐ", "ⓩ") + span("Ⓐ", "Ⓩ") + span("⒜", "⒵")
        + span("Ⅰ", "Ⅻ") + span("ⅰ", "ⅻ")
    ),
    "greek": "".join(c for c in span("α", "ω") + span("Α", "Ω") if c.isalpha()),
    "lines": (
        "─│┌┐└┘├┤┬┴┼━┃┏┓┗┛┣┫┳┻╋═║╔╗╚╝╠╣╦╩╬╭╮╰╯┄┆┈┊┅┇┉┋╌╎╍╏"
        "░▒▓█▀▄▌▐▁▂▃▅▆▇▏▎▍▋▊▉"
    ),
    "other": "㈜№℡☎☏✉©®™℠℗㉿〒〶㊞㈔㏇℅ℹª º㋿㏂㏘⌘⌥⇪⌃⎋⌫⌦␣⏻⌨♪♫♩♬♭♯♮☀☁☂☃☺☹☻♂♀☯☮☢☣⚠♨✂✏¨´".replace(" ", ""),
}

# What CLDR names but the picker does not offer: Arabic punctuation and the parts of emoji.
LEFT_OUT = set("،؛؟🦰🦱🦲🦳")

GREEK = (
    "알파 베타 감마 델타 엡실론 제타 에타 세타 이오타 카파 람다 뮤 뉴 크시 오미크론 파이 로 "
    "시그마 타우 입실론 피 키 프시 오메가"
).split()
GREEK_ENGLISH = (
    "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho "
    "sigma tau upsilon phi chi psi omega"
).split()
GREEK_LETTERS = "αβγδεζηθικλμνξοπρστυφχψω"
GREEK_MORE = {"θ": ["쎄타"], "ξ": ["크사이", "자이"], "φ": ["파이"], "χ": ["카이"], "ψ": ["프사이"]}
JAMO = "기역 니은 디귿 리을 미음 비읍 시옷 이응 지읒 치읓 키읔 티읕 피읖 히읗".split()
CONSONANTS = "ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ"

LINE_WEIGHTS = {"LIGHT": "가는", "HEAVY": "굵은", "DOUBLE": "이중"}
LINE_SHAPES = {
    "HORIZONTAL": ("가로선", ["가로줄"]),
    "VERTICAL": ("세로선", ["세로줄"]),
    "DOWN AND RIGHT": ("왼쪽 위 모서리", ["ㄱ자"]),
    "DOWN AND LEFT": ("오른쪽 위 모서리", ["ㄱ자"]),
    "UP AND RIGHT": ("왼쪽 아래 모서리", ["ㄴ자"]),
    "UP AND LEFT": ("오른쪽 아래 모서리", ["ㄴ자"]),
    "VERTICAL AND RIGHT": ("ㅏ자 선", ["오른쪽 갈림"]),
    "VERTICAL AND LEFT": ("ㅓ자 선", ["왼쪽 갈림"]),
    "DOWN AND HORIZONTAL": ("ㅜ자 선", ["아래쪽 갈림"]),
    "UP AND HORIZONTAL": ("ㅗ자 선", ["위쪽 갈림"]),
    "VERTICAL AND HORIZONTAL": ("십자선", ["교차"]),
}
DASHES = {"DOUBLE DASH": "2점", "TRIPLE DASH": "3점", "QUADRUPLE DASH": "4점"}
SHADES = {"░": "옅은", "▒": "중간", "▓": "짙은"}
EIGHTHS = "8분의 1|4분의 1|8분의 3|절반|8분의 5|4분의 3|8분의 7".split("|")
DENOMINATORS = dict(zip("23456789", "이 삼 사 오 육 칠 팔 구".split()))
NUMERATORS = dict(zip("1234567", "일 이 삼 사 오 육 칠".split()))


def fail(message):
    sys.exit(f"gen.py: {message}")


def fetch(cache):
    files = {}
    for name, (url, checksum) in SOURCES.items():
        path = cache / name
        if not path.exists():
            with urllib.request.urlopen(url, timeout=60) as answer:
                path.write_bytes(answer.read())
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != checksum:
            fail(f"{path} is not the file expected from {url}")
        files[name] = data.decode()
    return files


def bare(text):
    """CLDR writes its symbols without the variation selector."""
    return text.replace("\ufe0f", "")


def annotations(*sources):
    names, keywords = {}, {}
    for source in sources:
        for item in ET.fromstring(source).iter("annotation"):
            symbol, text = item.get("cp"), " ".join((item.text or "").split())
            if text == "↑↑↑":
                continue
            if item.get("type") == "tts":
                names[symbol] = text
            else:
                keywords[symbol] = text.split(" | ")
    return names, keywords


def by_rule(symbol, unicode_name):
    """The Korean name and other names of a symbol that is one of a series."""
    flat = unicodedata.normalize("NFKC", symbol)
    if flat in ("ᄀ", "ᄂ", "ᄃ", "ᄅ", "ᄆ", "ᄇ", "ᄉ", "ᄋ", "ᄌ", "ᄎ", "ᄏ", "ᄐ", "ᄑ", "ᄒ"):
        flat = CONSONANTS["ᄀᄂᄃᄅᄆᄇᄉᄋᄌᄎᄏᄐᄑᄒ".index(flat)]
    inner = flat.strip("()")
    if "㈀" <= symbol <= "㈍":
        inner = CONSONANTS[ord(symbol) - ord("㈀")]
    spoken = [JAMO[CONSONANTS.index(inner)]] if len(inner) == 1 and inner in CONSONANTS else []
    if "NEGATIVE CIRCLED" in unicode_name:
        number = unicodedata.numeric(symbol)
        return f"검은 원문자 {number:.0f}", [f"원문자 {number:.0f}", f"{number:.0f}", "동그라미 숫자"]
    if unicode_name.startswith("CIRCLED"):
        return f"원문자 {inner}", [f"동그라미 {inner}", *(f"원문자 {s}" for s in spoken)]
    if unicode_name.startswith("PARENTHESIZED"):
        return f"괄호 문자 {inner}", [f"괄호 {inner}", inner, *(f"괄호 {s}" for s in spoken)]
    if "ROMAN NUMERAL" in unicode_name:
        number = f"{unicodedata.numeric(symbol):.0f}"
        small = "소문자 " if unicode_name.startswith("SMALL") else ""
        return f"로마 숫자 {small}{number}".replace("  ", " "), [f"로마 숫자 {number}", number]
    if unicode_name.startswith("GREEK"):
        if symbol == "ς":
            return "그리스 문자 어말 시그마", ["시그마", "끝 시그마"]
        letter = symbol.lower()
        name = GREEK[GREEK_LETTERS.index(letter)]
        if symbol == letter:
            return f"그리스 문자 {name}", [name, *GREEK_MORE.get(letter, [])]
        return f"그리스 대문자 {name}", [name, f"대문자 {name}", *GREEK_MORE.get(letter, [])]
    if unicode_name.startswith("VULGAR FRACTION"):
        over, under = flat.split("⁄")
        spoken = f"{DENOMINATORS[under]}분의 {NUMERATORS[over]}"
        half = ["반", "절반"] if symbol == "½" else []
        return f"{under}분의 {over}", [spoken, "분수", f"{over}/{under}", *half]
    if unicode_name.startswith(("SUPERSCRIPT", "SUBSCRIPT")):
        flat = flat.replace("−", "-")
        sign = {"+": "더하기", "-": "빼기", "(": "여는 괄호", ")": "닫는 괄호"}.get(flat, flat)
        above = unicode_name.startswith("SUPER")
        return (f"위첨자 {sign}", ["윗첨자", "지수"]) if above else (f"아래첨자 {sign}", ["밑첨자"])
    if unicode_name.startswith("BOX DRAWINGS"):
        words = unicode_name.removeprefix("BOX DRAWINGS ")
        weight, rest = words.split(" ", 1)
        look = LINE_WEIGHTS[weight]
        if rest.startswith("ARC "):
            look, rest = "둥근", rest.removeprefix("ARC ")
        for dash, points in DASHES.items():
            if rest.startswith(dash):
                look, rest = f"{look} {points} 파선", rest.removeprefix(dash).strip()
                return f"{look} {LINE_SHAPES[rest][0]}", ["점선", *LINE_SHAPES[rest][1], "선 그리기", "괘선"]
        shape, more = LINE_SHAPES[rest]
        return f"{look} {shape}", [*more, "선 그리기", "괘선"]
    if symbol in SHADES:
        return f"{SHADES[symbol]} 음영", ["음영 블록", "블록", "블럭", "무늬"]
    if symbol == "█":
        return "꽉 찬 블록", ["블록", "블럭", "검은 칸", "커서"]
    if "▁" <= symbol <= "▇":
        return f"아래쪽 {EIGHTHS[ord(symbol) - ord('▁')]} 블록", ["블록", "블럭", "막대"]
    if "▉" <= symbol <= "▏":
        return f"왼쪽 {EIGHTHS[ord('▏') - ord(symbol)]} 블록", ["블록", "블럭", "막대"]
    if symbol in "▀▐":
        return ("위쪽" if symbol == "▀" else "오른쪽") + " 절반 블록", ["블록", "블럭", "막대"]
    return None, []


def english(symbol, unicode_name):
    """The English name of a symbol CLDR has none for."""
    if unicode_name.startswith("GREEK") and symbol != "ς":
        name = GREEK_ENGLISH[GREEK_LETTERS.index(symbol.lower())]
        return name if symbol == symbol.lower() else f"capital {name}"
    return unicode_name.lower()


def flattened(symbol):
    """What a symbol made of plain characters is written as without it: mm2, (1), 1/2."""
    flat = unicodedata.normalize("NFKC", symbol).replace("⁄", "/").replace("∕", "/")
    if flat == symbol or re.search("[\u1100-\u11ff ]", flat):
        return []
    return [flat, flat.replace("μ", "u")]


def by_hand():
    names = {}
    for line in (DATA / "names.txt").read_text().splitlines():
        if not line or line.startswith("# "):
            continue
        fields = line.split("\t")
        if not 2 <= len(fields) <= 4:
            fail(f"names.txt: {line!r}")
        symbol, name, more, english = fields + [""] * (4 - len(fields))
        if symbol in names:
            fail(f"names.txt has {symbol} twice")
        names[symbol] = ("" if name == "-" else name, [m for m in more.split("|") if m], english)
    return names


def hangul(text):
    return re.search("[ㄱ-ㅣ가-힣]", text) is not None


def unique(words, *names):
    seen = {n.lower() for n in names}
    return [w for w in words if w and not (w.lower() in seen or seen.add(w.lower()))]


def build(files):
    ko_names, ko_words = annotations(files["ko.xml"], files["ko-derived.xml"])
    en_names, en_words = annotations(files["en.xml"], files["en-derived.xml"])
    unicode_names = {
        chr(int(fields[0], 16)): fields[1]
        for fields in (line.split(";") for line in files["UnicodeData.txt"].splitlines())
    }
    hand = by_hand()

    symbols, group = [], None
    for line in files["emoji-test.txt"].splitlines():
        if line.startswith("# group: "):
            group = line.removeprefix("# group: ")
        elif "; fully-qualified" in line:
            text = "".join(chr(int(c, 16)) for c in line.split(";")[0].split())
            if not re.search("[\U0001f3fb-\U0001f3ff]", text):
                symbols.append((text, EMOJI_GROUPS[group]))
    emoji = {bare(text) for text, _ in symbols}
    symbols += [(text, group) for group, texts in SYMBOLS.items() for text in texts]

    texts = [text for text, _ in symbols]
    if len(set(texts)) != len(texts):
        fail(f"twice: {sorted({t for t in texts if texts.count(t) > 1})}")
    if unknown := hand.keys() - set(texts):
        fail(f"names.txt names what is not offered: {sorted(unknown)}")
    missing = {t for t in ko_names if bare(t) not in emoji and not t.isascii()} - set(texts) - LEFT_OUT
    if missing := {t for t in missing if not re.search("[\U0001f3fb-\U0001f3ff]", t)}:
        fail(f"named by CLDR but neither offered nor left out: {sorted(missing)}")

    lines = []
    for text, group in symbols:
        key = bare(text)
        unicode_name = unicode_names.get(text, "")
        rule_name, rule_more = by_rule(text, unicode_name)
        hand_name, hand_more, hand_english = hand.get(text, ("", [], ""))
        cldr_name = ko_names.get(key, "")
        ko = hand_name or cldr_name or rule_name
        en = hand_english or en_names.get(key) or english(text, unicode_name)
        if not ko or not en:
            fail(f"no name for {text} {unicode_name}")
        ko_more = [*hand_more, *ko_words.get(key, []), cldr_name, rule_name or "", *rule_more]
        if group == "arrows" and "화살표" in ko:
            ko_more.append("화살표")
        en_more = list(en_words.get(key, []))
        if not unicode_name.startswith("SQUARE "):
            en_more += [en_names.get(key, ""), unicode_name.lower()]
        if key not in emoji:
            en_more += flattened(text)
        en_more += [m for m in ko_more if not hangul(m)]
        ko_more = [m for m in ko_more if hangul(m)]
        fields = [text, group, ko, "|".join(unique(ko_more, ko)), en, "|".join(unique(en_more, en))]
        if any("\t" in f or "\n" in f for f in fields):
            fail(f"a tab in {fields}")
        lines.append("\t".join(fields))
    return HEADER + "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--cache", type=pathlib.Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if args.cache:
        args.cache.mkdir(parents=True, exist_ok=True)
        text = build(fetch(args.cache))
    else:
        with tempfile.TemporaryDirectory() as cache:
            text = build(fetch(pathlib.Path(cache)))
    out = DATA / "symbols.txt"
    if args.check:
        if not out.exists() or out.read_text() != text:
            fail("symbols.txt is not what the script writes")
        return
    out.write_text(text)


if __name__ == "__main__":
    main()
