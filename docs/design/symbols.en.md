# Symbols and emoji

[← Design](../design.en.md)

Characters that are not on the keyboard (※, →, ㎡) and emoji are found by name and go into the text being written. The shell draws the panel, so it is the same in every app and needs no external input method.

What it does not do:

- Kaomoji, and choosing an emoji's skin tone.
- Changing the keymap for a moment, or pressing the paste key for the person, to get a character into an app.

## Opening it

- `Mod+.` (the `symbols` action) opens it, and pressing once more closes it.
- On the on-screen keyboard it is the "Symbols and emoji" row of the menu a long press on the language key opens ([On-screen keyboard](osk.en.md)).
- It comes down at the top right of the screen, where the [Clipboard history](clipboard.en.md) does. It opens on the display that has the keyboard.

## Finding one

- Typing right after opening looks for a name. Each character has names and other names in Korean and English: ※ is found by "참고표", "당구장" and "reference mark".
- A syllable not finished yet ("화사" → 화살표), initial consonants ("ㅎㅅㅍ") and what is typed with the other language on ("ghktkf") find too. Of several words, all must match. A code point (`U+203B`) or the character itself finds it as well.
- The order is the exact name, the start of the name, another name, the start of a word, the middle of a word. Among equals the ones used lately come first, and then characters before emoji: emoji are easy to find in their groups too.
- When nothing is looked for, the ones used lately and the 19 groups follow one another in one grid, and the buttons above lead to a group.
- The bottom line has the name of the chosen one in the shell's language, and the other language beside it.

## Choosing

| | After it is typed |
| --- | --- |
| Enter, a mouse click | It closes. With Ctrl held it stays |
| A finger's tap | It stays. Tap outside or press Esc when done |

- The arrow keys move, PageUp and PageDown go a screen at a time, Tab and Shift+Tab go to the next and the previous group.
- It goes into the app's text field (text-input) as text. The app keeps the keyboard focus.
- An app that takes no text (an X11 app, for one) gets it on the clipboard, and a notification says to paste it. The shell does not paste for the person: the paste key differs by app, and it could go somewhere unexpected.
- The ones used lately, up to 30, are kept in `$XDG_STATE_HOME/subline/symbols.json`. One typed into a password field is not kept. While the panel is open the order does not change, so what is under a finger does not move.

## Fonts

- Emoji are drawn in fontconfig's colour emoji font, asked for by name. Otherwise another font's monochrome drawing comes first.
- An emoji that font lacks is not shown. Where none can be drawn in colour (no such font, or only a COLRv1 one) every emoji group is left out and the characters remain.

## Data

- `crates/symbols/data/symbols.txt` has 2,901 of them (1,923 emoji) with their names. `tools/symbols/gen.py` makes it from pinned versions of Unicode CLDR (ko, en), `emoji-test.txt` and `UnicodeData.txt`.
- Many names in everyday use in Korea are not in CLDR, so they are written by hand in `names.txt`. To change or add a name, change that file and run the script again.
