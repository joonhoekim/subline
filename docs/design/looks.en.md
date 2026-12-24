# Looks

[← Design](../design.en.md)

A look bundles the choice of colors and parts so that the shell's screens are drawn in the same style. `appearance.look` (default `dots`) picks a built-in look or one user look file, and a change applies at once. The accent color and the global fonts are covered here too.

## Split into three

1. **Colors** (the palette): text (white, dim, faint …), plates (panel, OSD, card, raised, cell, track, well), accent, warnings (amber, red), the border, lit dot, unlit dot and ground that the dot looks use, the color of symbolic icons, and the covering layer (`scrim`).
2. **Parts**: the shapes of the drawing that the screens share.

   | Part | What is chosen |
   | --- | --- |
   | Big numbers `numbers` | Shell font · dot font (the font of the system tab and lock screen E) · 7-segment (the unlit bars show through in the look's unlit color) |
   | Meter `meter` | Bar · dot row |
   | Toggle `toggle` | Fill · one dot |
   | Card `card` | Fill · border |
   | Border width `edge` | 1 · 2 px |
   | Corners `corners` | Round · square. Dots (the lit dot, a meter's dots, handles) are always round |
   | Font `font` | Shell font · monospace. These are the system's `sans-serif` and `monospace` ([Global fonts](#global-fonts)). Monospace applies to all text the shell draws |

3. **Screen layout**: what is placed where is decided by the screen's code. The layout is tied to gestures, so a look or a user file does not change it. So the size and position of what can be pressed are the same regardless of the look. Dot numbers and segment numbers go where that text was.

App icons stay the same in every look. Symbolic icons (the white icons of the control center and others) are painted in the look's `icon` color. The initial on a colored plate for an app without an icon stands in for an icon, so it is always white.

## Built-in looks

Settings groups built-in looks by their numerals, card style and panel transparency. A short description beside each color swatch helps distinguish looks with similar palettes. Dots (`dots`) comes first and is the default. The configuration key `appearance.look` takes the value `default` for Classic.

User looks follow in a separate “My looks” group. Each shows its file name so looks with the same title are easy to tell apart.

| Group | Name | Colors | Parts |
| --- | --- | --- | --- |
| Digital | `dots` | Black plates, white dots, red warning (the same colors as the dots of lock screen E and the system tab) | Dot font, dot row, one dot, border |
| Digital | `segment` | Black plates, amber lit, very dark amber unlit, amber-tinted white text | 7-segment, dot row, one dot, border |
| Digital | `terminal` | Black ground, green text, lit dots and icons | Monospace, dot row, one dot, border, square corners |
| Filled cards | `default` | Dark gray with blue accents | Shell font, bar, fill, fill |
| Filled cards | `braun` | Dark warm gray plates, off-white text, one orange for lit | Shell font, bar, fill, fill |
| Bold outlines | `contrast` (high contrast) | Black plates and ground, white text, lit dots and borders, one blue as the accent | Shell font, dot row, one dot, border 2 px |
| Bold outlines | `paper` | Off-white ground and plates, ink text, borders and icons, highlighter yellow for what is selected. It is a light look, so it tells apps light as well | Shell font, dot row, one dot, border, square corners |
| Translucent panels | `veil` (translucent) | Plates, OSD and cards are slightly see-through, so what is behind shows faintly (there is no blur) | Shell font, bar, fill, border (ring) |
| Translucent panels | `glass` | Colors close to veil, and the plates are glass ([Glass](#glass)) | Shell font, bar, fill, fill. Without a GPU it is drawn as `veil` |

- **High contrast** is for ease of viewing: all text is above 7:1 against black, and the accent is a blue that is above 4.5:1 against both the black ground and the white text on it. Yellow is easier to see on black, but it was not chosen because white text on the accent color, where the shell uses it, could not be read. The accessibility page of the settings app does not have a second copy of the same setting; the words of settings search (고대비, contrast) lead to the appearance page.
- **Having only dark plates is fine.** The built-in looks other than paper are dark regardless of `appearance.dark`. `appearance.dark` remains as the value told to apps, and a light look (`[follow] apps = "light"`) overrides it and tells apps light.
- **segment** uses the same parts in the same places as `dots`, and only the numbers are segments. Segment numbers are the same size as dot numbers of the same pitch (7 cells high, 5 cells per digit, 1 cell between), so they go straight into the place of dot numbers. Only digits and a few symbols are drawn, and letters are not. The system tab (dot style) and lock screen E have dot numbers regardless of the look.

## Text on a fill

Text on a pill filled with the accent color or the lit color is not set per look but chosen by one rule. If the look's text color (`text`) is at least 3:1 (WCAG's large text) against that fill it is the text color; otherwise it is whichever of the text color and the ground color (`ground`) differs more from that fill. The same rule chooses when the user changes the accent color.

- The login and unlock buttons (on the lit color) and the selected row of the user and session lists (on the accent color) use this.
- Elsewhere in the shell (white text on the accent color, such as the notification count) it is still the text color as it is. It moves to this rule when touched.

## Screens that follow

| Follows | Screens |
| --- | --- |
| Colors and parts | Control center, home, dock, notifications (banner and panel), OSD, top bar, the overview's cell list, login and unlock screens |
| Colors only | On-screen keyboard, window switcher, chooser, the calendar, media and tray tabs, the control center's detail |
| Does not follow | The rest of the overview (tiles, grid buttons), the settings app (GTK) |

- The dot style (dot row, dot numbers, border cards) is not extended to the "colors only" places and the overview's grid buttons.
- Of what was in the mockups, the home's row of dots for the 24 hours of today and the banner's new-notification dot change the layout, so they are not done.

### Settings kept per look

The system tab's style (`panel.system_style`), the lock screen's style (`lock.style`) and the keyboard skin (`keyboard.skin`) read the value of the current look: `[look.<name>] system`, `lock`, `keyboard`. Nothing is drawn anew per look; the look receives the chosen style.

- If the look has no value of its own, the setting's original place (`[panel] system_style`, `[lock] style`) is the value for all looks, and if that is missing too it is the default.
- The default of `panel.system_style`, `follow`, follows `[follow] system` of the look file. The default of the lock screen is E in every look.
- Changing the look changes these to that look's values at once.

### Handing over to the login screen

The greeter runs as another user (`_greetd`) and cannot read the user's config. So the session leaves its look in a shared directory (`/var/lib/subline/looks/<user>.toml`, 1777: anyone can write but cannot delete another's file).

- A built-in look is `base = "<name>"`, and a user look is the file as it is. The look's tunables are written into `[glass]`. If the look is broken, the last intact one is left.
- The accent color is put next to it in `<user>.accent` (`#rrggbb`). The greeter uses that color as the look's `accent`.
- It is left when the session starts and when the settings change, so there is nothing else to do, and it applies from the next login screen.
- The greeter reads the file of the selected user and draws in that look: at first the user who logged in last, and when the user is changed in the list, that user's.
- If the file is not that user's (owner), is a link, or is broken, it is the greeter's own `appearance.look`. This keeps a file written by someone else from changing another user's login screen.
- The background image is not handed over.

## User looks

They are `$XDG_CONFIG_HOME/subline/look/<name>.toml`. One is made as a copy of the current look and changed on the appearance page of the [settings app](settings-app.en.md#looks-of-ones-own), or the file is written by hand. Example files that change only a few things are in `tools/looks/`.

- They hold data only. There is nothing that is run and nothing that points to another file.
- `name` is the name shown in the settings app's list. Without it the file's name is shown.
- `base` names a built-in look and only what differs is written. Colors are in `[colors]`, parts in `[parts]`, per-screen colors in `[colors.<screen>]`, glass in `[glass]`, and what it means for other things in `[follow]` (`system`: the system tab's style, `apps`: the lightness told to apps).
- When edited it is read again at once. If there is an unknown key or a wrong value, the whole file is taken as broken, one warning is left, and `default` is drawn. The settings app shows what is wrong in that look's place.

### The file of a new look

The file the settings app makes by copying a built-in look has every shared color and part written in it. This is so that what can be changed, and to which values, can be seen in the file without looking in the documents.

- Each line has a comment saying what the key is and which values it takes. The descriptions are in the settings app's language.
- Per-screen colors are left as comments with their current values. While commented out they follow the shared colors, and with the `#` removed they are set to that color.
- Copying a user look copies its file as it is and changes only `name`.

### Role colors

Besides the shared colors, a color that exists on one screen only (the top bar's boxes, the dock's plate, the on-screen keyboard's keys, notification cards, the overview's buttons, the move map, window shadows …) is a role in `[colors.<screen>]`. The list of roles and where each comes from when not given are in one place, the role table of `crates/look`.

- If a look does not give a role, it comes from the shared colors (for example, the top bar's current box is `lit`, and the keyboard's locked key is `accent`). So a look that writes only a few colors still reaches every screen.
- A role that `base` gives keeps that value. But if the file changes a shared color so that the color the role would come from differs, the role follows the changed color instead of `base`'s value. The same holds for a role that follows another role (`FOLLOWS`): if the file writes only the color of the special keys, the Enter color `base` gave follows the special keys. This is so that a changed color reaches every screen even when starting from `default`, which writes every role. A role the file writes itself always stays.
- Some roles follow another role, not a shared color (`FOLLOWS`): for example, the keyboard's Enter, when not given, is the color of the special keys. A role that follows receives the value that role actually came out as.
- A keyboard skin ([On-screen keyboard](osk.en.md)) is a file that lays a few of these roles and the drawing of keys over the look.

### See-through colors

A color's alpha is written unpremultiplied, and the shell multiplies it when using it. A card whose fill is see-through does not have its border laid under the fill; the border is drawn as a ring only. So lowering only the alpha makes a see-through plate in any look.

### Glass

In a look with a `[glass]` table whose `material` is not `none`, the plates (panels, dock, OSD, notification cards) are glass.

| Key | Meaning |
| --- | --- |
| `material` | `frosted` (blur and tint) · `liquid` (bending at the edge and rim light) · `none` (not glass; the other values may stay and are not used) |
| `blur` | Blur (logical px) |
| `refraction` | The distance of bending at the edge (logical px, `liquid` only) |
| `rim` | Rim light |
| `opacity` | How much the tint hides what is behind. With glass, this is used in place of each plate's alpha |
| `fallback` | The built-in look (one that is not glass) to draw the whole look with when there is no GPU |

- The tint is the fill color of that plate.
- Cards and tiles inside a plate are fills, and only notification cards are glass even inside a panel (glass in glass). That is better than light text on glass with a light tint that cannot be read.
- The lock screen's `lock.blur` also blurs the background image this way, regardless of the look.

### Tunables

A look offers numbers that can be turned without a file (from 0 to a maximum, with a step). For now these are the glass's `opacity`, `blur`, `refraction` and `rim`. The values are written per look in `[look.<name>]` (`[look.glass] opacity = 0.3`). A name the look does not know is passed over, and a value out of range is pulled to the end. Changing the look leaves the other looks' values.

For a user look, the settings app writes these values to `[glass]` in the look's file. This is so that moving the one file gives the same look.

## Accent color

subline has its own accent color (`appearance.accent`): one of libadwaita's named colors (blue (default), teal, green, yellow, orange, red, pink, purple, slate) or a color picked directly (`appearance.accent_color`). Most installs have no GNOME, so GNOME's value is not read.

- The focus border follows this color by default. Inside a look, the look's `accent` is the shell's accent color.
- With `appearance.sync_apps` on, at startup and when the accent color changes, the named color (for a directly picked color, the closest one) is written to `org.gnome.desktop.interface accent-color` in gsettings, only when the value differs. If the schema or the key is missing it is skipped silently, and when the setting is off it is not touched.
- The login screen does not write gsettings; it reads the color the session left ([above](#handing-over-to-the-login-screen)).

## The shell's icons

The images the shell has (`crates/compositor/icons/`) are one color in a 16×16 `viewBox`. Only the alpha is used, and the shell paints the color with the look's icon color. Faint parts are done with `opacity`, and gradients, filters and text are not used.

## Global fonts

**It goes through fontconfig.** There is no IPC or file of subline's own. subline writes the fonts it has set as fontconfig configuration, and the shell, terminals, GTK, Qt and browsers all ask fontconfig. So an app that does not depend on subline follows the system default with the same code on another desktop.

- **Three role fonts**: `appearance.fonts.sans`, `.serif`, `.mono` (a family name; when empty it is not touched). When set, a `strong` alias per role is written to `$XDG_CONFIG_HOME/fontconfig/conf.d/50-subline.conf`. Being `strong`, it also wins over the aliases of the distribution and home-manager and over language selection (`sans-serif:lang=ko`). When all three are empty the file is deleted. The user's `fonts.conf` is not touched. If a font without Hangul is chosen, Hangul comes out through per-glyph fallback.
- **The shell's text**: body and monospace are the families fontconfig gives for `sans-serif` and `monospace` (asked with `fc-match`). This is because the font DB does not resolve all of fontconfig's rules (priority, `binding`, conditions) and picks a different family. If that family is missing or there is no `fc-match`, it is the text engine's default. The shell picks the fonts again when it reloads the config.
- **Fonts by script**: what a script missing from the shell font is drawn with, and which language's shapes Chinese characters take, is in [Languages and typing](languages.en.md#fonts).
- **Faces kept as monospace**: in the font DB the monospace flag is kept only on the chosen monospace family and the first four families of `fc-match -s monospace`, and the rest are left as ordinary faces (they are still used as fallback fonts). When the text engine meets a missing glyph in monospace text it keeps every monospace face open, so this keeps memory from growing a lot on a machine with many monospace fonts.
- **The UI font of GTK apps**: GTK's UI font is gsettings, not fontconfig, so with `appearance.sync_apps` on, `font-name` and `document-font-name` are set to the sans-serif role and `monospace-font-name` to the monospace role (GTK has no place for serif). The size is left as it was in that key. A role that was empty from the start is not touched, and a role that was set and then emptied returns that key to the schema's default. The login screen does not write them.
- **When it takes effect**: GTK mostly follows soon, and an app that reads the system default once and keeps it (a terminal) follows from a new window.
- Picking from the list applies at once, and there is no preview that reverts.
- The font size is `appearance.text_scale` ([Screen color and ease of viewing](color.en.md)). Installing and removing fonts, hinting settings and pushing fonts into terminals are not done.
