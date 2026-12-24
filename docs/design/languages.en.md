# Languages and typing

[← Design](../design.en.md)

Choose the languages to use and they can be typed at once. No input method framework is installed and no environment variable is set, and it is the same on a hardware keyboard and on the on-screen keyboard. This document covers choosing and switching languages, how a key becomes a letter, candidates, the conversion engines and fonts. How the on-screen keyboard appears and moves is in [On-screen keyboard](osk.en.md), and turning Hangul into Hanja in [Hanja conversion](hanja.en.md).

What it does not do:

- Handwriting, voice, swipe typing.
- Remembering a different language for each window.
- Spell checking and autocorrection. What a conversion engine gives as candidates is used as it is.

## The list of languages

`keyboard.languages` has the languages to use, in order. The keyboard page of the settings app edits this list.

| Written | Meaning |
| --- | --- |
| `ko` | The language's default method and default layout |
| `vi:vni` | Chooses the method |
| `ko:none` | A language with a default method, typed with the layout alone |
| `en@us(dvorak)` | Chooses the xkb layout |
| `ja@de` | Japanese typed on a German keyboard |

An entry is `language[:method][@layout(variant)]`, and entries are joined with commas as in `"en, ko"`. An entry that cannot be read, or that names an unknown language or method, is left out with a warning. A layout the machine does not have is replaced with the language's default one, with a warning. One entry of the list is called an **input language**. An input language decides one xkb layout, one method and one or more boards of the on-screen keyboard.

- If no entry in the list types Latin letters without a method, English is added at the end. This is because English has to be typeable even with only `"ko"` written, and shortcuts, addresses and passwords need Latin letters too. The added English uses the first Latin layout in the list, or else the Latin layout the system is set to, or else `us`.
- The same language can be in the list several times with different methods or layouts. The method or the layout is then shown beside the short name.

### When it is empty

When it is empty (the default), the list is chosen in this order, so that it is right from the first login.

1. The language chosen in `appearance.language`, or else the system's (`LC_ALL`, `LC_MESSAGES`, `LANG`). If it has a region, the region's layout is used: `br` for `pt_BR`, `pt` for `pt_PT`. Where the method differs by region, that is followed too: Traditional Chinese in Hong Kong and Macau is Cangjie.
2. The language of the country the time zone (`TZ`, or else `/etc/localtime`) is in. This is because many users keep the system in English and write in their own language. It is added only for countries where most people use one language and that language cannot be typed on an English keyboard alone (Korean for `Asia/Seoul`, Japanese for `Asia/Tokyo`).
3. The layouts are the ones the system is set to, if it is (`XKB_DEFAULT_LAYOUT` and `XKB_DEFAULT_VARIANT`, or else `XKBLAYOUT` and `XKBVARIANT` of `/etc/default/keyboard` or `/etc/vconsole.conf`). It is the keyboard chosen when the distribution was installed. A Latin layout is used by the entries that type Latin letters, and a layout of a chosen language (`ru(phonetic)` for Russian) by that language.

The list chosen this way is shown in the settings app as it is, and once anything in it is changed only the written list is used.

### Layouts

- One keymap is made with the list's different xkb layouts as its groups, and switching the language switches the group. Between languages with the same layout (Korean and US English) nothing changes in the keymap.
- A limit of xkb allows up to four different layouts. The settings app does not let a language beyond that be added, and one written by hand is left out with a warning.
- The place of the added English counts among these four.
- Methods typed with Latin letters (romaji, Pinyin, Telex) use the first Latin layout in the list unless a layout is written. A user of a French keyboard who adds Japanese keeps the keys where they are.
- `keyboard.xkb_options` applies to the whole keymap. When a `grp:` option changes the group and it stays, the language follows to one that uses that layout. An option that changes it only while held does not change the language.
- Changing or rereading the layouts leaves Caps Lock, Num Lock and the keys being held as they are.

### Switching

| What is done | Result |
| --- | --- |
| `Mod+Shift+Space` (the `next-language` action) | The next language in the list |
| The language key: 한/영, 半角/全角 of a Japanese keyboard | Goes back and forth with the language used just before |
| The language key of the on-screen keyboard | The next language in the list. A long press shows the list |
| `subline msg language ko` | That language |

- The language key goes back and forth between two because that matches the habit of 한/영, and because with three or more languages the two used often are still one press apart. At first it is between the first and the second of the list.
- Whether the right Alt is a language key is decided by `keyboard.right_alt_language`. `auto` (default) turns it on when Korean is in the list and no layout of the list uses the right Alt as AltGr.
- With two or more languages the top bar shows the short name of the current one (한, A, あ, 中). With three or more, the full name appears for a moment when switching.
- There is one language for the whole session. A login starts with the first language of the list.

## How a key becomes a letter

The shell composes when what receives the text is a field of the shell's or an app's text-input, and no external input method is in charge. One key goes in this order.

1. **Accents.** If it is a dead key or the Compose key, or a key that follows one, it is combined with xkb's Compose table. When combining begins, what was being composed is committed.
2. **The current language's method.**
3. **The receiver.** The rest goes to the app or the shell's field as the key it is.

- While something is being composed, the arrows, Enter, Esc and ⌫ go to the method first too. In a language with a conversion engine, the first Enter in home search inserts the converted text and the next Enter opens the app. Dubeolsik and the rule tables have nothing to choose, so one Enter inserts and opens.
- The shell's shortcuts always come first. A key pressed with Ctrl, Alt or Super commits what was being composed and goes to the receiver. AltGr is not among these, because it is a key that chooses the layout's letters.

### Methods

| Method | Languages that use it | What it reads |
| --- | --- | --- |
| None | Languages the layout alone is enough for (Russian, German, Arabic, Hindi's InScript and so on) | |
| Dubeolsik | Korean | The key's position |
| Rule table | SERA for Amharic and Tigrinya, Tamil99 for Tamil, phonetic Hindi and so on | The letter the layout gives, or the key's position (the table decides) |
| Vietnamese | Telex, VNI | The letter the layout gives |
| Conversion engine | Japanese, Chinese | The letter the layout gives, or the key's position (Bopomofo, Cangjie) |

- SERA, Tamil99 and Telex are their languages' default methods. The phonetic methods of the languages of India (`hi:phonetic`, and `ml:mozhi` for Malayalam) and VNI are used only when written in the entry; Hindi without one is the InScript layout.
- A rule table keeps the keys that make up the word and makes the letters again from the start at each key. ⌫ takes keys away so that the last letter goes. Vietnamese removes only the letter and keeps the tone (from `tiếng` to `tiến`).
- Dubeolsik and the rule tables run inside the shell and answer at once. The conversion engines are [another process](#conversion-engines).
- The letters being composed are shown as preedit, and the app draws the underline. Deleting committed text and inserting it again would have no underline, but it breaks text in Chrome and foot.

### Accents

- When an app's text-input is enabled, the shell combines dead keys. From GTK 4.20 on, the app does not combine them and leaves it to the compositor.
- While combining, the accent is shown as preedit, and if a key comes that does not combine, both are dropped (the same as libX11). What ends a composition, such as a click, a language switch or the lock, types the accent by itself. An accent begun on the lock screen is dropped as its panel closes or the session unlocks.
- The table is the one of the current input language, not of the system's language: ´ and c make ç in Brazilian Portuguese and ć in other languages.
- An app without text-input is sent the dead key as it is. Such an app combines it itself.
- Layouts where one key makes two letters (the vowels of Khmer, لا of Arabic) work with the same table.

### Committing and order

- The shell asks the engine and **waits for the answer** before it handles the next input. So keys, clicks and focus do not overtake one another, and an answer that comes late does not go into another field. The answer usually comes within 1 ms, and within a frame or two even when every CPU is busy. Past the limit of 200 ms the [engine is taken to be dead](#conversion-engines). All that one key or one switch of the language asks shares that limit.
- Before a click, a tap, a switch of the language, a screen lock or a move of the focus by the shell, what was being composed is first committed in its place **as it is shown**. Segments already chosen stay as chosen, and the spaces shown in Pinyin are taken out.
- When the app closes or changes its field by itself, what was being composed is dropped. The place to insert it is already gone. A key held on the on-screen keyboard is released too, and that finger types nothing into the next field.
- With nothing being composed, keys such as the arrows, Enter and ⌫ go straight on without asking the engine. Space is asked about: in Japanese it inserts a full-width space.
- What inserts text later, such as candidates, composition and Hanja, is bound to the field it began in. If the field changes, even within the same app, it is dropped.

### Passwords

- In password fields (the shell's, and those an app says are for a password, a PIN, sensitive or hidden text), on the lock screen and on the login screen, no method is used. Nothing is sent to the engine or to an external input method, and the letters being typed are not shown as preedit.
- If the current language uses a method, its layout's letters go in as they are. Languages the layout alone is enough for, and accents, can be used, so a password with `é` or `п` in it can be typed.
- The lock screen and the login screen show the short name of the current layout beside the field, and pressing it or the language key goes to the next layout. The login screen does not read the user's config, so it makes the [list for when it is empty](#when-it-is-empty) from the system's language and the system's layouts, with `us` at the end. It starts on the first Latin layout of the list, since user names and most passwords are in Latin letters.
- After a click, a tap or the Tab key, until the app tells the new state of the field, 50 ms at the longest, nothing is sent to the engine or an external input method and the layout's letters go in as they are. This is because it is not yet known whether what was just pressed is a password field. A terminal has one field, so there is no wait there. Dubeolsik and the rule tables, which compose in the shell, do not wait either: what they composed is dropped when the app says the field is a password.
- A password prompt inside a terminal (`sudo`) cannot be known, because the terminal does not tell. With a language that uses a method, switch to English before typing. In an app that says it is a terminal, the engine does not learn.

## Candidates

The candidates a conversion engine gives and Hanja are drawn with the same parts. How they change the text differs: a candidate replaces the text being composed, and Hanja [deletes and inserts](hanja.en.md#replacing-the-apps-text) text that is already in.

- **Hardware keyboard**: a list by the cursor. It looks the same as [the list of Hanja](hanja.en.md#the-list), and shows a candidate's note and the key that chooses it. If the engine has more candidates, a `+` follows the number of pages. In a field of the shell's it is by that field's cursor.
- **While the on-screen keyboard is up**: a strip over the keys. It shows only the text of the candidates, without the notes or the keys that choose them. It is pressed, so it needs no such keys, and without the notes more candidates are in sight at once. Sliding it sideways shows more. This is because the thumbs are there, and because it also works in apps that do not tell where the cursor is. The strip's height is kept even without candidates. If it came and went, `resize` would change the app's size at every word.
- Hanja has to show meanings and readings, so it is the list by the cursor even while the on-screen keyboard is up.
- The engine decides the keys that choose a candidate. The list shows them only when they can choose: in Japanese they are numbers from the second press of Space on, and in Bopomofo, where digits are tones, A–I instead of numbers (or Shift and a digit, depending on the version of librime's data). A candidate pressed with a finger or the mouse is told to the engine by the shell.
- If the list changes while one is being pressed, that press is dropped.
- The app's keyboard focus stays as it is.

### The engines' keys

| Language | Convert | Insert | Lengthen or shorten a segment |
| --- | --- | --- | --- |
| Japanese | Space | Enter, or the next letter | Shift+→, Shift+← |
| Chinese, Pinyin | By itself while typing | Space, a number | |
| Chinese, Bopomofo | Space | Enter | |
| Chinese, Cangjie; Cantonese, Jyutping | By itself while typing | Space, a number | |

## Conversion engines

Japanese is mozc and Chinese is librime. Once they are installed there is nothing to turn on. The Nix package contains both, and Debian and Ubuntu use the distribution's packages ([Install](../install.en.md)).

![The compositor is connected to subline-ime by pipes; subline-ime loads librime and runs mozc_server as a child process.](../figures/ime-processes.en.svg)

- One helper process, `subline-ime`, runs both engines. If an engine dies, the session stays as it is.
- It is started when Japanese or Chinese is first chosen, and ended when those languages are all taken out of the list. A language that is not used takes no memory. Each engine takes about 30 MB.
- When an engine dies or does not answer within the limit, the text that was shown is committed as it is and the engine is started again. If the key pressed then is a letter it goes in as it is, and if it is a key such as Space or Enter it is dropped, so that an Enter meant to insert the conversion does not send the message. The limit applies once per press. Keys typed while it starts (usually 0.1 seconds) go in as the layout's letters. Keys already typed are not sent again to continue: text already inserted could go in twice.
- If it dies three times in a minute it is not started again, and a notification says so. Choosing the language again tries again.
- Where the engine is not installed the language types its layout's letters, and a notification names the packages to install, once, when it is first chosen. The on-screen keyboard shows the layout's letters too. An engine that dies as it starts is taken as not installed, and the other goes on working.
- In Chinese the same key goes into a composition up to 20 times in a row (a consonant of Cantonese 5 times) and is dropped after that, so that a key held down does not make the engine slower than the limit.
- How the engine of the language now is, is `engine` in `subline msg state`.
- Starting it does not make the shell wait. The helper says it is ready only after it has tried a first conversion.

### Methods of Chinese

| Input language | Method | Characters |
| --- | --- | --- |
| `zh-Hans` | Pinyin | Simplified |
| `zh-Hant` | Bopomofo (default), Pinyin `:pinyin`, Cangjie `:cangjie` | Traditional (Taiwan) |
| `yue` | Jyutping | Traditional (Hong Kong) |

A method missing from the installed data cannot be chosen in the settings app, which shows why.

### What is learned

- The engines remember the words chosen and put them first the next time. This is only in `$XDG_DATA_HOME/subline/ime` (`~/.local/share/subline/ime` by default) and does not leave the machine.
- With `keyboard.learn` off nothing is remembered. Turned off in the middle of a composition, it commits what was being composed as it is shown, and learns nothing from then on. "Forget Learned Words" in the settings app and `subline msg forget-typing` delete all of it and say whether they did. If another session is using it, it is not deleted and they say so.
- Only the user can read the directory, and only one helper uses it at a time. If another session's helper is using it, this session does not learn.
- The shell and the helper do not leave typed text in logs, and the helper leaves no core dump.

## Boards of the on-screen keyboard

Where the letters are in the phone layout (`mobile`) is decided by a board file per language. The file is a short TOML with the rows of letters, the rows with Shift and the letters that come out on a long press; the function keys, the symbol pages and the way it splits in landscape are shared by every language.

```toml
version = 1
name = "Русский"
letters = ["й ц у к е н г ш щ з х", "ф ы в а п р о л д ж э", "я ч с м и т ь б ю"]
abc = "АБВ"
[long]
"е" = "ё"
"ь" = "ъ"
```

- One letter can be several code points (`क्ष`). There are up to four rows, and up to thirteen places in a row.
- `types` is what is typed where that differs from the letter shown. ㅂ of the Hangul board gives the method `q`, and ㄅ of the Bopomofo board gives it `1`.
- For a language without a file it is made from the xkb layout. If the number row has six or more letters there are four rows of letters, and otherwise those letters come out on a long press of the key right below. AltGr's letters come out on a long press of their key. The language's letters come out on a long press even with `keyboard.long_press` off. Only the shortcuts to the Shift letters and the symbols are turned off.
- The 60% layout (`full`) follows the xkb layout like a hardware keyboard, and shows the names the method gives (ㅂ) on the keys.
- A mark that is not visible alone (the tones of Thai, the vowels of Arabic) is shown on a dotted circle, and only the mark is inserted.
- The places of the keys are not mirrored for languages written from right to left. Paired brackets are drawn as they will look in the text.
- The digits, the comma and the period are the language's (٣, 、, 。, ।).
- The space bar shows the language's name in that language.
- A user's board is `~/.config/subline/osk/languages/<board>.toml`, and takes the place of the built-in board of the same name. A board is named after its language (`ko`, `ru`), and has a name of its own where one language has several or several languages share it (`ja-flick`, `zh-pinyin`, `zh-bopomofo`, `cangjie`). It is read again at once when changed, and a file with a mistake is not used and leaves one warning line.

### The 12 keys of Japanese

- Japanese has two boards: the 12 keys (kana, the default) and QWERTY for romaji. They are switched in the menu a long press on the language key opens, and the choice stays in `keyboard.boards` as `language=board` (`ja=ja` is QWERTY for romaji).
- The ゛゜小 key at the bottom turns the kana just before it into the voiced, the semi-voiced and the small one in turn.
- On the 12 keys, sliding left, up, right or down from where the key was pressed chooses い, う, え or お. A finger that began on these keys does not swipe the keyboard down. The keyboard is swiped down from the other keys.
- In landscape the 12 keys are not split but kept together on the right.

### Apps that receive no text

An app without text-input can only be sent keys. In such an app the on-screen keyboard shows only the letters the current language's xkb layout can type, and what is shown is what goes in. Languages that compose, such as Korean, Vietnamese, Japanese and Chinese, cannot be used in these apps (X11 apps, Chromium started without an input method).

## Fonts

- The shell's text and the keys' letters are drawn in the [global font](looks.en.md#global-fonts), and letters missing from it in the Noto font set for their script. If that Noto font is not installed, the font fontconfig gives for the script is used. Chinese characters with the same code have different shapes in Japanese, Simplified Chinese, Traditional Chinese (Taiwan and Hong Kong) and Korean, so candidates and keys are drawn with the input language's.
- If there is no font to draw a chosen language's letters with, that language's row in the settings app tells which font is needed. On NixOS, `programs.subline.fonts` installs the Noto fonts too.

## Adding a language

| What is added | File | What is changed with it |
| --- | --- | --- |
| A language: its name (in itself, English and Korean), default layout, other layouts, methods, time zones, the locale of its Compose table | An entry of `crates/languages/data/languages.toml` | Nothing |
| A rule table | `crates/languages/data/methods/<table>.toml`. The source and the license are on its first line | Its name in the list of tables in `crates/languages/src/rules.rs`, and `crates/languages/tests/words/<table>.tsv` with the keys and the text that has to come out on each line. If the method's name is new, the words the settings app shows for it (`method_label` in `crates/settings/src/languages.rs`) |
| A board of the on-screen keyboard | `crates/osk-layout/languages/<board>.toml` | Its name in the list of boards in `crates/osk-layout/src/language.rs`, and the language's letters in `crates/osk-layout/tests/languages.rs` |

A language's entry and a board say whether a user who writes the language has checked it (`reviewed`). A language that has not been checked is shown as such in the settings app.

## External input methods

When an external input method such as fcitx5 is started, it is in charge ([On-screen keyboard](osk.en.md#external-input-methods)), and the methods and candidates of this document rest. The language key goes to the external input method, and `next-language` changes only the layout. The shell's fields are out of an external input method's reach, so they work as in this document.
