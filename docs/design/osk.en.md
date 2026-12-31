# On-screen keyboard

[← Design](../design.en.md)

The on-screen keyboard (OSK) lives inside the compositor. The compositor draws the keyboard itself and also acts as the input method, and touches on the keyboard share the shell's gesture engine. This document covers when and how the keyboard appears, how keys are typed, the layouts, Hangul and external input methods, and customization. How languages are chosen and switched, and where each language's letters are, is in [Languages and typing](languages.en.md).

## Showing

### Shape: per orientation

| Orientation | Shape | Why |
| --- | --- | --- |
| Landscape | Split thumb keyboard (at both ends) | Held in both hands, the thumbs are at both ends, and a full-width keyboard covers nearly half the screen |
| Portrait | Full-width keyboard | Held in one hand and typed with the other, or both thumbs reach the whole width |

![On a tablet held in landscape, two small keyboard halves appear at the bottom of both ends; on a tablet held in portrait, a keyboard spans the whole width; the window is above the keyboard.](../figures/osk-shape.en.svg)

- The split keyboard is low, so windows move out of the way by less.
- The height is `keyboard.height_portrait`·`keyboard.height_landscape` (a multiple of the default height, never more than 45% of the screen height), and the width of one half of the split keyboard is `keyboard.split_width`. The hit areas of the keys, the amount windows move out of the way, and the distance when it is summoned from the right edge all follow this height.
- The keys end above the bottom edge strip. Below that only the background is drawn, and it is left to the bottom edge gesture.

### How windows move out of the way

`keyboard.adjust` decides.

![With resize, the window shrinks to end above the keyboard. With pan, the window keeps its size and is pushed up, so its top goes off the screen and its bottom is hidden under the keyboard, and the cursor is visible just above the keyboard.](../figures/osk-adjust.svg)

- **`resize` (default)**: behaves as if the display shrank to end above the keyboard. While the keyboard occupies the bottom of that display, every window of that display (floating picture-in-picture too) shrinks to above the keyboard, and the app scrolls its own content to show the input position. Only pretending the screen shrank and leaving the rest to the app's own behavior is the simplest, and it does not cover apps that do not report a cursor either.
  - Windows shrink as soon as the keyboard starts to come up. While it comes up, a black gap shows briefly between the bottom of the window and the keyboard, but this feels more responsive than shrinking after it is fully up.
  - Windows do not shrink for the keyboard of shell text fields (home search, passwords) or of the lock screen.
- **`pan`**: leaves the app's size as it is and pushes the whole cell view up with the keyboard overlapping the app. The push = max(0, cursor bottom − (screen height − keyboard height − margin)). If the input position is already above the keyboard nothing moves, and when the cursor moves (a line break) it follows. The cursor comes from `set_cursor_rectangle`. In an app that does not send a cursor, the place last tapped or clicked in that window is taken as a cursor one line high. If the cursor is then moved far using only keys, it cannot follow.

### When it appears

- When an app enables `text-input-v3`, the keyboard comes up from below.
- In the overview and home, the keyboard for an app's input field goes down. The app is behind them ([principle](../design.en.md) 3), so it comes up again on returning to the cell view. Shell text fields (home search) use the keyboard there too.
- Whether it appears by itself when an input field gets focus is decided by `keyboard.show`: `auto` (default, only when there is no physical keyboard), `typing` (even with a physical keyboard), `manual` (only when summoned by hand). Attaching a physical keyboard does not change a mode: UI density and gestures stay the same.
- Ways to summon it by hand: a swipe in the right bottom zone, `toggle-keyboard` (shortcut, gesture), and the on-screen keyboard tile of the control center (a long press chooses `keyboard.show`). On a device without touch, the tile is the way to summon it with the mouse.
- **Summoning again**: a keyboard that was swiped down comes back when the app enables text-input again (GTK does so when the focused field is pressed). In apps that do not enable it again, summon it by hand. If it was summoned by hand after being swiped down, or raised on the lock screen, it stays down again after that ends: a user who put the keyboard away does not get it back every time the lock is released.
- If the physical keyboard is removed while typing, a keyboard that was put down comes up again too.
- **Turning it off**: with `shell.osk` off, the keyboard does not appear by any means. This is for using the keyboard of another shell or of an external input method. subline's lock screen and login screen do not follow this: another keyboard is below the lock, so a touch-only device could not unlock.
- **Multiple displays**: the keyboard appears only on the touch display, and only that display's screen shrinks. The rules are in [Multiple displays](multi-display.en.md), and appearing on the input pad is in [Input pad](input-pad.en.md).

### What counts as a physical keyboard

A libinput device that has the keyboard capability and a letter key (A). The device's power and volume buttons and the headphone jack are detected as keyboards but do not count as a physical keyboard. The same goes for a remapper's virtual keyboard and for a keyboard in tablet mode ([Input ownership](input.en.md)).

## Input

### When a key is typed

- **A letter key is decided by the key where the finger lifts.** If the finger slides to a neighboring key while pressed, the key where it lifts is typed. This is also the basis for telling a swipe on the keyboard (hiding) from a key press.
- **Modifier and layer keys act on touch down.** This is so that one thumb can hold one while the other thumb types.
- **Keys that repeat while held** (⌫, arrow keys) are pressed on touch down and released on lift. The app does the repeat with the repeat info of `wl_keyboard`. If the finger is cancelled or the keyboard hides, the pressed key is always released.
- **⌫ during composition** does not go to the app, so the keyboard repeats it itself (following the repeat settings of the physical keyboard). Once the composition is fully undone, it goes on to send ⌫ to the app: a long hold keeps erasing the characters before it, not only the composition. A physical keyboard is the same: once the shell has fully undone the composition, it hands the still-pressed ⌫ to the app, and the app's repeat goes on erasing.
- ABC, the page keys and the language key act on lift, so that they can be long pressed.

### Key synthesis

Linux apps (terminals, editors) use arrow keys, Esc and Ctrl combinations.

- Key actions are divided into characters (sent through text-input), keys (an evdev code through `wl_keyboard`), modifiers, layers and shell actions.
- A synthesized key takes the same path as a physical keyboard. Super combinations are handled as shell shortcuts ([Keyboard and shortcuts](keys.en.md)).
- A modifier (Ctrl, Alt, Super) tapped once applies to the next key only (latch), tapped twice is locked (lock), and tapped again is released. Typing another key while holding it applies to that key too.
- While a modifier is applied, a letter key is sent as a key, not through text-input. On the Hangul layout too it is sent as the Latin letter at that position, so Ctrl followed by ㅊ is Ctrl+C. The character being composed is committed before sending.

### Apps without text-input

To apps that do not support text-input (some terminals, XWayland apps, Chromium and Electron started without Wayland input method support), key events are synthesized and sent. A character is the key at that position, so even on the Hangul layout a Latin letter goes out. So in such places (also when there is nowhere to type), **you type what you see**.

- Even when 한/영 (the Korean/English toggle) is on Korean, the English layout is shown, the globe key is dimmed and does not change when pressed, and the space bar says that Hangul is not accepted here.
- The chosen 한/영 state remains, and comes back to Korean on going to a place that enables text-input.
- When an external input method receives the keys, the input method composes, so it stays the Hangul layout.
- How to type Hangul in such apps is not decided ([Open questions](open-questions.en.md)).

### Gestures on the keyboard

- **Move the cursor with the space bar**. In an app, hold the space bar for 420 ms, then slide up, down, left or right. This works even with alternate characters (`keyboard.long_press`) turned off. After a long press, lifting without moving types no space.
  - The keyboard taps the arrow keys according to how far and in which direction the finger moves. The finger can cross the gap in a split keyboard or move beyond the keys. An arrow repeats only after the finger moves to the corresponding screen edge and stays there.
  - Tap anywhere on the keyboard with a second finger to select text. Each arrow tap then includes Shift until the first finger lifts.
  - Apps that report a terminal field through text-input receive only left and right arrows. All other apps, including those without text-input, receive all four directions. The app handles cursor movement and selection.
  - This gesture is unavailable in shell fields and on the lock screen. It is canceled if the keyboard hides or loses its input target.
- **Swipe down**: hides it. Past the threshold that tells it from a key press, the keyboard follows the finger down 1:1, and on release, if the projected position is past `gesture.commit_fraction` of the distance to go down it hides, otherwise it returns to its place carrying on that speed. On the input pad it hides by the threshold alone.
- **Swipe right**: hides it as if pushed into the right edge. To tell it from sliding to a neighboring key, it has to go farther than a swipe down. After that it is the same as a swipe down.
- **Swipe inward from the right bottom zone** ([Gestures](gestures.en.md)): summons or dismisses it regardless of input focus. A touch in this section is at first sent to the app and watched, and belongs to the shell only when it passes the move threshold inward. Taps and vertical movement (overlay scrollbars) stay the app's. A small vertical hint in the same color as the bottom handle is drawn there.
  - A keyboard summoned this way comes in from the right following the finger 1:1, and on release, if the projected distance reaches `gesture.keyboard_mm` it comes all the way in, otherwise it goes back out. Half the screen width is too far for a thumb at the edge, so this distance decides instead of the fraction of other drags.
  - Dismissing a raised keyboard with this gesture is decided by the threshold, and it goes in to the right. A keyboard that appeared by input focus comes up from below.
- **Long press** (`keyboard.long_press`, [Common interaction](interaction.en.md)): shows the alternate characters in a row above the key. At first the first cell is selected, sliding sideways without lifting chooses, and the cell where the finger lifts is typed. Lifting more than one cell away from the row types nothing. While the alternate characters are showing, that finger does not hide the keyboard. When it is on, what comes out is written small in the corner of the key.
- Swipe typing is on the [Roadmap](roadmap.en.md).

### Keyboard menu

A long press on the language key (the globe, or ABC on pages without a language key) opens a menu above the key without changing the language or the page. A tap switches to the next input method. As input methods grow in number a long press becomes the way to choose one, so the menu is put there.

- The rows are the input methods (Korean (Dubeolsik), English, with a dot on the current one), "Convert to Hanja" while there is Hangul to convert ([Hanja conversion](hanja.en.md)), "Symbols and emoji" ([Symbols and emoji](symbols.en.md)) and "Keyboard settings…" (the on-screen keyboard page of the settings app). Layout, sound, vibration and skin are changed in the settings, not in the menu.
- It is the same part as the menus of the dock and home: it stays after the finger lifts, pressing a row does that thing and closes it, and pressing elsewhere only closes it (that tap types nothing). Sliding the finger that opened it onto a row without lifting, then lifting, also chooses.
- On the lock screen and in password fields the only input method is English and the settings app does not open either, so the menu does not open.

### Press feedback

What key is under the finger is always visible.

- The moment it is touched the key's background brightens (at the same time as the haptic), and on lift it returns briefly to its original color. Keys that are not characters only brighten their background.
- Preview (`keyboard.preview`, off by default): shows the character large above the key so that the finger does not cover it. At the edge of the screen it is pushed inward, it follows a slide, and on lift it floats up and disappears.
- Applied state: latch is light blue, lock is dark blue with a small bar under the key. The ⇧ label is ⇧ when off, ⬆ for latch, ⇪ for lock.
- The language key is a globe, and the language now being typed is written dimly on the space bar.
- A faint line and a shadow on the top side of the keyboard make it look like a board laid over the app.

### Mouse

The left button on the keyboard is the same as a finger: pressing, dragging, long press, press feedback and key sounds are all the same, and only vibration is absent. The right and middle buttons do nothing and do not go to the app below either. While the menu is open, a press anywhere belongs to the menu.

## Layouts

Choose the layout separately for portrait (`keyboard.style_portrait`) and landscape (`keyboard.style_landscape`). Both default to 60% · Wide (`wide`). You can switch either to 60% (`full`) or Mobile (`mobile`).

The login screen uses the default layout because it does not read the user's config. The lock screen follows the user's config. Changing the layout releases a locked page.

### Mobile

Like a phone, it keeps numbers and symbols on pages and types letters large. Korean and English are ten cells wide with three rows of letters. Where the letters of other languages are is decided by [each language's board](languages.en.md#boards-of-the-on-screen-keyboard): it is as wide as the language's longest row, with up to four rows of letters. Keys such as `[` and `]` are not hunted for in the narrow positions of the 60% but typed large on the symbol page.

| Row | Keys |
| --- | --- |
| 1 | Ten letters (ㅂ~ㅔ, q~p) |
| 2 | Nine letters indented by half a cell (ㅁ~ㅣ, a~l). Pressing the indent gives the nearest key |
| 3 | ⇧, seven letters (ㅋ~ㅡ, z~m), ⌫ |
| 4 | 123, 한/영, `,`, space, `.`, ⏎ |

- 123 shows symbol page 1 while held, and if it is lifted without typing anything it stays on symbol page 1. On the symbol pages ABC goes to letters, #+= goes to symbol page 2, and Fn goes to the function page.
- The function page is F1~F12, Esc, Tab, Home, End, PgUp, PgDn, Del, Ctrl, Alt, Super and the arrow keys. Tapping (latch) Ctrl·Alt·Super returns to the letter page and applies to the next key (Ctrl+C is 123 → Fn → Ctrl → c).
- All printable ASCII is on the letter and symbol pages.
- A long press gives the Shift-side character, then the one in the same row and the same position on symbol page 1.
- The split keyboard divides so that the consonants of Dubeolsik go to the left and the vowels to the right (English is at the same positions). A row whose half has room without narrowing the keys also puts the character at the cut on that half (ㅎ·G and ㅍ·V are on the right too). The bottom row divides the space bar in half.
- The keyboard height is the same as the 60% and is divided into four rows, so the keys are taller.
- No separate number row is added on screens where a password is typed either: there too the numbers are on the symbol page.

### 60%

The shape of a physical 60% keyboard with arrow keys added. On a screen with room for keys, the numbers, modifiers and arrow keys are not hidden.

| Row | Keys |
| --- | --- |
| 1 | Esc, number row (1~0, -, =), ⌫ |
| 2 | Tab, letters, `[ ] \` |
| 3 | 123, letters, `; '`, ⏎ |
| 4 | ⇧, letters, `, . /`, ⇧, ↑, `` ` `` |
| 5 | Ctrl, Super, Alt, 한/영, space, Fn, ← ↓ → |

- **Shift** applies to the number row, symbols and arrow keys too, like a physical keyboard (Shift+arrow selects). A tap applies to the next key only, holding applies to every key in the meantime, two taps lock it (Caps Lock) and another tap releases it. Changing 한/영 releases it. Mobile is the same.
- **Layer keys change the layout only while held** (like a hyper key on a physical keyboard). 123 changes the letter positions into numbers and symbols, and Fn changes the number row into F1~F12, the arrow keys into Home/End/PgUp/PgDn, and ⌫ into Del. Lifting 123 without typing any key locks the symbol layer, and another tap releases it (one-handed typing).
- Modifier keys are narrower than letter keys, and word labels are written in small type.
- A long press gives the Shift side of the same position and the key of the symbol layer.
- The split keyboard divides each row at half its width, and the key at the cut (6, ㅛ·Y, ㅗ·H, ㅠ·B) is on both halves, because the middle column should be within reach of either thumb. The bottom row divides the space bar in half.

### 60% · Wide

This layout removes two punctuation keys from each letter row of the 60% layout to widen the letter keys on both sides and the period key. These keys have equal widths within each row, and their hit areas widen too. The split keyboard keeps the middle keys (`6`, `Y`, `H`, `B`) on both halves.

| Key positions | Width relative to a standard 60% letter key |
| --- | --- |
| Q–P | 1.2× |
| A–L | 11/9× |
| Z–M and the period | 1.25× |

Key positions and widths stay the same across the plain, Shift and Fn layers. Holding Fn switches the letter keys to English, the number row to F1–F12, ⌫ to Delete, and ←, →, ↑ and ↓ to Home, End, PageUp and PageDown respectively.

The 123 symbol page stays the same. Use it to type the six punctuation marks omitted from the letter rows, `[ ] ; ' , /`, and their Shift characters, `{ } : " < ?`. You can also long-press the period to choose a comma or slash.

A shape file that overrides the letter (`letters`) or symbol (`symbols`) page takes precedence. If any of the six keys or the period differs from the US layout, the keyboard keeps the standard 60% layout to preserve the language’s letters.

### Following the xkb layout

The letter keys of a language without a board file follow the compositor's xkb keymap ([Input ownership](input.en.md)). Each key has a position (an evdev code), and the character that code produces in the keymap is used as the label and typed.

- So in `de` (QWERTZ) the US Y position is z, and in `fr` (AZERTY) the number row is `& é " ' ( …`. A dead key shows and types its accent as a character (it does not compose). With several layouts, the first one is followed.
- What is sent matches the label: with an input field, the character goes through text-input; with a modifier applied or without an input field, the key position that produces that character is looked up in the keymap and sent as a key. The app receives the same keymap, so it becomes the same character.
- In the mobile layout, where the keymap produces a letter at a position that only the 60% has (ü ö ä ß in `de`), that key is kept in that row. If it is not a letter, it belongs to the symbol page.
- The symbol and function layouts and those of languages with a board file stay as they are. Hangul is a board too, and Dubeolsik is decided by position.

### Shape files

The two default layouts are data too (they are built into the binary in the same format as shape files). With a name written in `keyboard.osk_layout`, the pages written by `~/.config/subline/osk/<name>.toml` replace those pages of the default layout, and pages not written stay the default.

- The pages are letters (`letters`), the twelve flicked keys (`flick`), two symbol pages (`symbols`, `symbols2`) and function (`function`). The letter page leaves rows for the language's letters with `letters = "rest"` and `"next"`, so one file serves every language. A key is one of a character, a key position (an evdev code, shown and typed as the keymap's character) or an action. The label, the width, the long-press characters and where to divide in the split keyboard can be set per key and per row. A row that sets where to divide is divided there as in the mobile, and a row that does not is divided as in the 60%.
- Reading is strict: if even one thing is wrong, the whole file is discarded, the default layout is used, and one warning line says where it was wrong. When it is fixed, it is read again at once.
- The examples show the format: `tools/osk-layouts/` (Colemak written by character, ISO 60% written by position) and the default layouts in `crates/osk-layout/layouts/`.

## Hangul

- The Dubeolsik automaton is implemented directly. The character being composed is sent as `preedit_string`, and a committed character as `commit_string`. libhangul serves as the reference implementation and the test baseline.
- The Dubeolsik arrangement of the split keyboard stays as it is now. Alternative layouts such as Cheonjiin, and a floating keyboard, are on the [Roadmap](roadmap.en.md).

### Physical keyboard

The physical keyboard uses the same built-in Dubeolsik automaton.

- The 한/영 state and the character being composed are shared by the on-screen keyboard and the physical keyboard. Changing it from either side is the same.
- A character is decided by the key position, not the keysym. It is Dubeolsik regardless of the keymap or Caps Lock.
- The key that switches is the [language key](languages.en.md#switching). With Korean in the list the right Alt is one too by default.
- Keys pressed with Ctrl, Alt or Super, and keys that are not characters (Enter, arrow keys), go to the app as they are after the character being composed is committed. ⌫ during composition undoes one step.
- When input focus changes, or the app is touched or clicked, the character being composed is committed (the cursor may be moved).
- The Hanja key turns the Hangul just typed into Hanja ([Hanja conversion](hanja.en.md)).
- How other languages are chosen and typed is in [Languages and typing](languages.en.md).

### External input methods

An input method such as fcitx5 connects through `input-method-v2`. Only one of the built-in and the external composes into an app's input field (the two do not compose together), and `keyboard.input_method` chooses.

| Value | Who composes the app's input field |
| --- | --- |
| `auto` (default) | The input method if one is connected, otherwise the built-in |
| `builtin` | Always the built-in. An input method that tries to connect receives `unavailable` |
| `external` | Always the external. If there is no input method nobody composes, and keys go to the app |

- The external input method is active only while the text-input of the focused app is enabled. The surrounding text and the input field type reported by the app go through as they are, and one commit of the input method becomes one done of the app.
- While it is active and has grabbed the keyboard, every key not taken by a shell shortcut goes to the input method. Keys the input method does not compose are returned to the app by the input method through a virtual keyboard.
- The shell's input fields are out of the input method's reach, so they always compose with the built-in.
- While the external input method receives keys, the on-screen keyboard becomes the side that supplies keys: letter keys are sent as the key at that position, and the 한/영 key as the `Hangul` key. The 한/영 indicator of the on-screen keyboard does not know the state of the input method and changes only its own.
- The input method's candidate window (`zwp_input_popup_surface_v2`) is visible only while the input method is active. It is placed right below the cursor reported by the app, above the cursor if there is no room below (up to above the keyboard if it is raised), and kept inside the display sideways. It does not receive pointer or touch.

## Customization

Skins, shaders and sounds are all files that can be shared. The default is the current drawing that follows the look, and a user who wants to customize passes around one file (or one folder). There are no built-in skins.

### Skins

- `keyboard.skin` (empty follows the look) is separate per look ([Looks](looks.en.md)): so that a skin chosen in a dark look does not follow into a light look and make the characters invisible.
- The file is `~/.config/subline/osk-skin/<name>.toml` and has the same form as the keyboard part of a look file: a few keyboard color roles (the rest come from that look, so a skin that writes only a few colors draws in any look) and the key drawing (fill, border, flat, corners, space between keys, text size, the language name on the space bar).
- A skin changes only the drawing. The hit areas of the keys stay the same.
- The keyboard on the lock and login screens uses the look's colors. Keyboard skins are disabled on both screens.
- Reading is strict like shape files (one wrong thing gives the look's keyboard and one warning line), and it is read again at once when fixed. New skins can be created and edited in the settings app.
- The keyboard's text is in the shell font. A font for the keyboard alone, and key shapes that follow the look's parts, are not decided ([Open questions](open-questions.en.md)).
- Examples: `tools/osk-skins/` (`mint` colors, `outline` border keys).

### Shaders

A skin can have two shader slots: `background`, which paints the board behind the keys, and `keys`, which draws through the baked key bodies and text. Pressed keys, previews and popups are outside the shaders.

- The inputs have the same names as in [Screen shaders](shaders.en.md), so the same shader code is used in both places. There are more that only the keyboard has (how far it has come up, the position of the key under the finger).
- A skin with shaders is a folder (`osk-skin/<name>/skin.toml` and the shader files beside it), and a shader uses only files in that folder.
- Time flows only while the keyboard is moving and for a moment after the last touch; otherwise it is a still picture and no frames are drawn. With `animate = "always"` it flows the whole time the keyboard is up (it uses battery).
- They are used only when drawing with the GPU. If there is no GPU or they fail to compile, the skin is drawn as it is without shaders and one warning line is left.
- Example: `tools/osk-skins/ripple` (touch ripples and an aurora background).

### Sound

With `keyboard.sound` (off by default) on, a key makes a sound on touch down (at the same time as the vibration). The loudness is `keyboard.sound_volume`, within the system volume.

- Keys sound different per class: letter, space, enter, delete, modifier, layer, other. Each class has several sounds that are chosen in turn. Per class, the sound can be changed or turned off and its loudness multiplied (`keyboard.sound_<class>`).
- **Passwords**: on the lock screen, in the shell's secret fields and in an app's password fields (the `password` purpose or the `sensitive_data` hint of text-input), letters and space all make the letter sound. This is so that what was typed cannot be told from the sound.
- The sound must not be late, so a program is not started per key; one stream is kept open on the sound server and mixed into. The stream is open only while the keyboard is up and for a moment after it goes down, so it does not keep the sound server awake.
- **Sound packs**: `keyboard.sound_pack` is a built-in pack synthesized in code (`soft`, `click`, `typewriter`, with no files and no licenses) or the `pack.toml` and WAVs of `~/.config/subline/osk-sounds/<name>/`. Sounds are set per class and per key. Reading is strict, so one wrong thing discards the whole pack and `soft` is used. The example `tools/osk-sounds/bubble` shows the format.

### Vibration

Key vibration is turned on and off with `haptics.keys`, and its strength is `haptics.key_strength`. It is separate from the vibration of gestures. The switch for all vibration is in the haptics of [Gestures](gestures.en.md).
