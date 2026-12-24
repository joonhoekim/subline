# Hanja conversion

[← Design](../design.en.md)

Hangul just typed is turned into Hanja. The shell draws the list of candidates beside the text cursor. It works with the built-in Dubeolsik input, so it needs no external input method.

What it does not do:

- Convert in the shell's own fields (the home search, a panel's filter).
- Turn Hanja back into Hangul, or write both as in `한자(漢字)`.
- A personal dictionary, or an order that follows what was chosen before.
- Convert selected text.

## Opening it

- Press the Hanja key after typing Hangul. Pressing once more closes it.
- On a keyboard without that key it is `Mod+Shift+.` (the `hanja` action), and on the on-screen keyboard the "Convert to Hanja" row of the menu a long press on the language key opens. That row shows only while there is something to convert.
- To use right Ctrl as the Hanja key, turn on "Right Ctrl Is the Hanja Key" (`keyboard.rctrl_hanja`) on the settings app's keyboard page. It is the same as adding the xkb option `korean:rctrl_hanja`. Right Ctrl is then no longer Ctrl, so it is off by default.
- While an external input method owns text input ([Input ownership](input.en.md)), or the app takes no text, the Hanja key goes there. In a password field nothing opens.

## What it converts

- Of the Hangul right before the cursor, the longest word in the dictionary comes first, then shorter ones, down to the last syllable, all in one list. After "대한민국" the order is 大韓民國, 民國, 國. Choosing a candidate settles the length, so there is no separate step for it.
- When only a consonant is being composed, the special characters of that consonant come up: ㅁ has shapes such as ※ ☆ →, ㄷ mathematics, ㄹ units. Looking one up by name is [Symbols and emoji](symbols.en.md).

## The list

It is the same list that shows a conversion engine's candidates by the cursor ([Languages and typing](languages.en.md#candidates)).

- A row has a number, the Hanja, and its meaning and reading. A word has those of each character in turn: "큰 대 · 나라 한". Special characters are a grid nine across, with numbers on the cells of the chosen row.
- It lies under the cursor, or above it where there is not enough room. It does not cover the top bar or the on-screen keyboard. In a tight place a page has fewer rows.
- Hanja are drawn in a Korean font. Otherwise the Chinese or Japanese shape of the same code point would show.
- The app keeps the keyboard focus. When a candidate window takes it, the app commits the syllable being composed, and both the Hangul and the Hanja end up in the text.

| Key | |
| --- | --- |
| 1 to 9 | Types that one |
| ↑ ↓ | Move. In the grid ← → too |
| ← →, PageUp PageDown | The previous and the next page |
| Enter | Types the chosen one |
| Esc, the Hanja key | Close it. The syllable being composed is still being composed |
| Any other key | Closes the list and goes on as usual |

- A finger's tap or a mouse click types that one. The arrows in the bottom line and the wheel turn the page.

## Replacing the app's text

The syllable being composed is not in the app's text yet, so it is simply committed as Hanja. The syllables before it are, and have to be deleted first. How depends on the app.

| What the app tells | How the syllables before are known | How they are deleted |
| --- | --- | --- |
| The text before the cursor (GTK, Firefox) | From that text | `delete_surrounding_text` |
| Nothing, late, or something other than what was just typed (terminals, Chrome) | The shell remembers the syllables just typed | That many ⌫ keys |

- What the app tells counts only if it ends with the syllables just typed and the app has also said what changed its text (`set_text_change_cause`). Chrome tells its text one step late and deletes from the wrong place on `delete_surrounding_text`; it is known by never saying what changed it.
- After ⌫ the Hanja follow 50 ms later. A terminal made with GTK handles text that came later before keys that came earlier, so ⌫ would delete the Hanja. If something else is typed or the focus moves in between, the Hanja go in first.
- In a program that reads whole lines (`cat`) some of the Hangul may stay on the screen. The tty shows one column less where a character of two is deleted; what the program receives is right.
- The shell remembers up to twelve syllables typed without a break, in memory only. Any other key, a click or a move of the focus forgets them, since the cursor may be elsewhere. In Chrome and in terminals it is therefore not possible to go back to a word that was already there. In a password field nothing is remembered.
- Typing anything while the list is open closes it, so the text at the time of choosing is the text at the time of opening.

## Data

- `crates/hanja/data` has 9,225 characters (7,828 with a meaning), 35,073 words and the special characters of 18 consonants. It is about 0.8 MB and is built into the binary.
- From libhangul's dictionary it takes the words found in the National Institute of Korean Language's frequency survey, and the proper nouns the survey lists without Hanja (대한민국, place names). The whole dictionary (over 270,000 words) would be more than 6 MB and would put rare homophones in the way.
- Words are in order of frequency and characters in the dictionary's order. `tools/hanja/gen.py` makes the files from pinned versions of the sources.
