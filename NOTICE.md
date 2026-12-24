# License and notices

## License

subline is free software under the GNU General Public License, version 3 or (at your option) any later version (GPL-3.0-or-later). The full text is in [LICENSE](LICENSE). The documentation and the website in this repository are under the same license.

## Trademarks

Lenovo and Legion are trademarks of Lenovo. Microsoft and Surface are trademarks of the Microsoft group of companies. Other product and company names are trademarks of their owners. They are used only to name the hardware subline runs on; subline is not affiliated with or endorsed by any of them.

## Built on

- [Smithay](https://github.com/Smithay/smithay) (MIT): the compositor library subline is built on, through a fork with a few changes ([docs/smithay-fork.md](docs/smithay-fork.md)).
- The other Rust dependencies and their licenses are listed in `Cargo.lock`; `cargo license` or a similar tool prints them.
- The website is built with open-source packages; their license texts are in `third-party-licenses.txt` on the site.

## Derived material

- `crates/compositor/tests/shaders/crt.frag` is derived from Maxim Samoliuk's Hyprland screen shader (MIT).
- `crates/hangul/tests/libhangul-vectors.jsonl` holds test vectors produced by running [libhangul](https://github.com/libhangul/libhangul) (LGPL-2.1) with `tools/hangul-vectors/`; the Hangul automaton is checked against them.
- `crates/hanja/data/characters.txt`, `words.txt` and `symbols.txt` are derived from the data of libhangul: `hanja.txt` (Copyright (c) 2005,2006 Choe Hwanjin) and `mssymbol.txt` (Copyright (c) 2005-2014 Choe Hwanjin), BSD-3-Clause; its text is in `crates/hanja/data/LICENSE-libhangul.txt`.
- `crates/hanja/data/words.txt` also uses the word counts of 현대 국어 사용 빈도 조사, 국립국어원 (공공누리 제1유형: 출처표시), <https://www.korean.go.kr/front/etcData/etcDataView.do?mn_id=46&etc_seq=61>.
- `crates/hanja/data/characters.txt` and `crates/hanja/tests/ksx1001.txt` use the Unihan database of Unicode 18.0. Copyright © 1991-2026 Unicode, Inc. Unicode License v3 (Unicode-3.0); its text is in `crates/hanja/data/LICENSE-unicode.txt`.
- `crates/languages/data/methods/*.toml` are converted from the input methods of [m17n-db](https://www.nongnu.org/m17n/) 1.8.10 (Copyright (C) National Institute of Advanced Industrial Science and Technology (AIST) and the authors each `.mim` file names), LGPL-2.1-or-later; its text is in `crates/languages/data/LICENSE-m17n.txt`.
- `crates/languages/tests/words/vi-telex.tsv` holds the test vectors of [fcitx5-unikey](https://github.com/fcitx/fcitx5-unikey) (`test/testunikey.cpp`, Copyright 2021 CSSlayer), GPL-2.0-or-later; the Vietnamese methods are checked against them.
- The other files of `crates/languages/tests/words/` hold names from Unicode CLDR (`common/main`). Copyright © 1991-2026 Unicode, Inc. Unicode License v3 (Unicode-3.0); its text is in `crates/symbols/data/UNICODE-LICENSE.txt`.
- `crates/symbols/data/symbols.txt` is derived from Unicode CLDR 49.1 annotations (Korean and English) and from `emoji-test.txt` and `UnicodeData.txt` of Unicode 18.0. Copyright © 1991-2026 Unicode, Inc. Unicode License v3 (Unicode-3.0); its text is in `crates/symbols/data/UNICODE-LICENSE.txt`.
- `crates/osk-layout/languages/{ar,cs,el,fa,he,hi,hy,ka,ru,th,uk}.toml` are derived from the keyboards of AOSP LatinIME (<https://android.googlesource.com/platform/packages/inputmethods/LatinIME>). Copyright (C) The Android Open Source Project, Apache-2.0; its text is in `crates/osk-layout/languages/LICENSE-APACHE-2.0.txt`. The files say what was changed.

## Conversion engines

`subline-ime` runs these as programs and libraries of their own; the packages of subline carry or name them unchanged, apart from the schemas being compiled. The licence texts are in `crates/ime/licenses/`, and the Nix package installs them in `share/doc/subline/engines/`. On Debian the engines are Debian's packages, with their own copyright files.

- [mozc](https://github.com/google/mozc) (BSD-3-Clause), `mozc_server` alone, with the dictionary built into it: from IPAdic (NAIST, ICOT), Okinawa Dictionary (public domain), Japanese Usage Dictionary (BSD-2-Clause) and others, whose notices are in `mozc-credits.html`. `crates/ime/proto/` holds mozc's protocol definitions and `crates/ime/src/mozc/proto/` what is generated from them, under the same licence.
- [librime](https://github.com/rime/librime) (BSD-3-Clause).
- [OpenCC](https://github.com/BYVoid/OpenCC) (Apache-2.0), its conversion tables.
- The rime schemas and dictionaries [luna-pinyin](https://github.com/rime/rime-luna-pinyin), [terra-pinyin](https://github.com/rime/rime-terra-pinyin), [bopomofo](https://github.com/rime/rime-bopomofo), [cangjie](https://github.com/rime/rime-cangjie), [stroke](https://github.com/rime/rime-stroke), [essay](https://github.com/rime/rime-essay) and [prelude](https://github.com/rime/rime-prelude) (LGPL-3.0). By their `AUTHORS`, they use data of Chewing (LGPL), OpenCC and the Android Pinyin IME (Apache-2.0), 萌典 (CC0-1.0) and CNS11643 (stroke), and cangjie comes from ibus-table (LGPL). `cangjie5.dict.yaml` itself says "GPL".
- `luna_pinyin.dict.yaml` and `terra_pinyin.dict.yaml` also name [CC-CEDICT](https://cc-cedict.org/), published by MDBG, among the works they use; terra_pinyin gives its licence as [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/).
- [rime-cantonese](https://github.com/rime/rime-cantonese) (CC-BY-4.0), by CanCLID, with its list of place names `jyut6ping3.maps`: data © OpenStreetMap and its contributors, under the [Open Database License 1.0](https://opendatacommons.org/licenses/odbl/1-0/).

## Projects that informed the design

subline's design looked at these projects for ideas and for how others solved the same problems. Little was taken over as is, and what was has been changed to fit.

| Project | License | What it informed |
| --- | --- | --- |
| [niri](https://github.com/YaLTeR/niri) | GPL-3.0-or-later | finger-following gestures and spring animation, the overview, a JSON IPC, headless tests |
| [cosmic-comp](https://github.com/pop-os/cosmic-comp) | GPL-3.0-only | touch and gestures, tiling, session handling on Smithay |
| [Pinnacle](https://github.com/pinnacle-comp/pinnacle) | GPL-3.0-or-later | configuration and scripting on Smithay |
| [phoc](https://gitlab.gnome.org/World/Phosh/phoc) | GPL-3.0-or-later | a mobile, touch-first compositor: edge gestures, working with an on-screen keyboard |
| [squeekboard](https://gitlab.gnome.org/World/Phosh/squeekboard) | GPL-3.0-or-later | on-screen keyboard layouts, input-method and text-input |
| [libhangul](https://github.com/libhangul/libhangul) | LGPL-2.1 | the two-set Hangul automaton, as a reference and as test vectors |
| [xwayland-satellite](https://github.com/Supreeeme/xwayland-satellite) | MPL-2.0 | running X11 apps outside the compositor |
| [DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell) | MIT | how a desktop shell reads and writes system settings |
| [Hyprland](https://github.com/hyprwm/Hyprland) | BSD-3-Clause | the screen shader convention (uniform names) that subline's screen shaders accept |
| [wayland-protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) | MIT | the protocol texts |
