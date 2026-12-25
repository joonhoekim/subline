# Settings app

[← Design](../design.en.md)

`subline-settings` is the app that changes subline's settings ([principle](../design.en.md) 6) and the system settings. It is not drawn inside the shell: it is a separate GTK4 and libadwaita app, and it appears as one window in the grid. The app is the source for which pages exist.

## How to open it

- `Mod+,`, the app in home, the gear in the control center, the settings row in the overview.
- `--page <id>` selects a page, and adding `--key <setting>` selects that row. With an id that does not exist it prints the usage and exits with failure. The selected row is highlighted briefly. If a window is already up, no new one is launched and that window goes to that page.
- The last page viewed is remembered and the app opens on it next time.
- When narrow, the page list and the page are shown one screen at a time.

## The screen is built from the schema

Rows are built from the config schema (description, unit, range, default). When a setting is added, the app only has to put that row on a page.

- A number is a −/+ field with its unit. Pressing −/+ does not bring up the on-screen keyboard, and pressing the number itself allows typing it.
- True/false is a switch, a choice is a dropdown.
- The row title is the setting's short name and the subtitle is the first sentence of the description. If there is more description, the row's (i) button expands the rest.
- A reset button is shown at the left of the control only when the value differs from the default. If it were on the right, the control under the finger would move when the button appears.
- Search looks up page names and the names, descriptions and keys of settings word by word, and choosing a result highlights that row on its page. Home search reads the same index ([Home](home.en.md)).

## Folded rows and dimmed rows

- Settings that tune the feel are inside a folded "Fine Tuning" row at the end of their group. A group that has only such settings is a single folded row with that group's name. Arriving through search expands it.
- A group folds either nothing or two or more. With only one there is no reason to fold.
- Which feel values to fold further is not decided ([Open questions](open-questions.en.md)).
- A row that is not used because of another setting is dimmed, and the reason is written in the subtitle (the lock's times when the lock is off, the vibration strength when vibration is off).
- A row that has meaning only in one state is shown only then (the two times of night light only when the schedule is "Between Times").

## Writing to the file

The config is the single file `config.toml`, and the user also edits it by hand. So the app does not overwrite the file with its own.

- **Writes that keep comments.** Only the one changed key is edited, and the file's comments and order are left as they are.
- **Defaults are removed.** A value that has become equal to the default is removed from the file. Only what was changed remains in the file.
- **Delayed writes.** A change shows on the screen right away and is written to the file a moment after the last change. When writing, the changes are applied again to the file that is on disk at that time, so what a hand or another program edited in the meantime remains.
- After writing, the app tells the compositor to read it again right away. The compositor looks at the file periodically, so without telling it, a shell screen opened right after a change would open with the old config.

## Following outside edits

- When the file is edited from outside, the screen follows right away. While there is a change the app is waiting to write, and for a field being typed in, it is left as it is.
- If the file is a symbolic link, changes to its target are watched too.
- If there are values that could not be read, each page says so in a banner, and the about page shows what they are.
- "Reset All" asks for confirmation, keeps the shortcuts, and can be undone from a toast.

## Dialogs

Every dialog is drawn inside the window. Shown separately, it would become a new window in the cell view and divide the tiles.

- Long lists (time zones, locales, apps to add) are chosen from an in-window list with a search field. On opening, focus is put on the row of the current value instead of the search field, so that the on-screen keyboard does not come up right away.
- Removing and turning off can be undone from a toast.

## Changes that may become impossible to undo

Things that may leave the user unable to see or press the screen after the change, such as the arrangement, mode and scale of displays and a very dim backlight, ask for confirmation within 15 seconds after being applied. If the user does not confirm, or closes the app before answering, the change is reverted. This is the same rule as GNOME's.

## Values that belong to a look

Values that are separate for each look, such as the lock style, the shape of the system tabs, the keyboard skin and the look's own adjustments, are written to the table of the current look (`[look.<name>]`) and deleted on reset ([Looks](looks.en.md)). When the look is changed, that look's values come back.

- The lock style has no preview picture. Drawing one would require the settings app to borrow the compositor's drawing.
- The glass look can be chosen even on a device without a GPU. When chosen, the compositor draws with the look that stands in for it.

## Looks of one's own

Look files ([User looks](looks.en.md#user-looks)) are made and changed on the appearance page.

- The list of looks shows a small swatch before each name: the look's panel, text, lit dot and accent color.
- **Make** makes a file that copies the current look and picks it. The values in the current look's table (`[look.<name>]`) are copied to the new look too, and the tunables are written into the new file.
- When the picked look is a user look, it is changed right below. The name and the six colors changed most often are in the open, and the other colors and the parts are folded. Per-screen colors are changed in the file.
- A look file is written in the same way as the settings file ([Writing to the file](#writing-to-the-file)): only the changed value is edited, and comments, order and per-screen colors stay as they are. When it is edited from outside, the page follows.
- When the file cannot be read, the reason is shown in place of the rows that change it, and only opening the file and deleting it remain.
- **Delete** asks for confirmation. It deletes the file and the look's table and goes back to the look's `base`. When the file cannot be read, it goes back to the default of `appearance.look`.
- When the file cannot be written (a link to a read-only store, for example), the rows that change it are off, and the tunables are written to the current look's table as for a built-in look.

## Shortcuts

- The shortcuts in use are one folded row per action category (shell, movement, windows and tiles, opening, tools, system), and the row shows the number of actions in that category. There are many, so left expanded the category being looked for would be far away. The categories are the same as in the action list of the edge zones, and the order inside a category is the order of the action list.
- Inside a category there is one row per action, and all of that action's keys are on that row. Pressing a key edits that key, and the + at the end of the row gives the action one more key. An action without a key has a row too, and gets its first key here.
- The page's search field looks up the action's name, the name written in the config file, the category and the key combination, word by word. A key combination is found both by `Mod` and by the real name of the Mod key (Super, Alt). While searching, only the categories that have matching rows stay, expanded, and when the search ends they fold again.
- In the shortcut dialog the action is chosen from a list with a search field, divided into the same categories.

### Recording

While a shortcut is being recorded, the app asks the compositor to inhibit shortcuts (keyboard-shortcuts-inhibit). So a combination that is in use is recorded instead of being run, and the app says what will change. System keys (VT switching, Ctrl+Alt+Backspace, the device's buttons and function keys) are still received by the compositor first, so they are chosen by typing them.

## Input languages

The top of the Keyboard page edits the [list of input languages](languages.en.md#the-list-of-languages). What the list decides, and the order things are chosen in when it is empty, are in that document.

- Each language is a row. Under its name in its own language is its name in the settings app's language, with a method or layout that is not the default. The opened row changes the method, the layout and the place in the list.
- While "Follow the System" is on, the list chosen by itself shows as it is. The first change turns it off and writes the list to the config file. Turning it on again deletes the list from the file, which the message that follows can undo.
- A language to add is chosen from a list with a search field, which finds it by its own name, its Korean and English names and its code.
- A language that cannot be added and a method that cannot be used are dimmed, with the reason: there are four layouts already, or the conversion engine is missing or does not answer. The engines are asked for once, by `subline-ime --probe`, when the page opens.
- The only language that types Latin letters cannot be removed.
- An entry written by hand that cannot be read is a row of its own, as it is written, with the reason. Entries that are not changed stay as they are written.
- Where no font can draw a language's letters, the row names the font to install, and the row's title is then in the settings app's language.
- Deleting what the engines learned asks first.

## System settings

Wi-Fi, Bluetooth, sound, power, date and time, users, language and region, default apps and autostart, and printers are also handled directly by this app. GNOME may not be on the device, so the app does not rely on gnome-control-center and has no rows that open its panels.

- System services are handled over the system bus.
- Writes guarded by polkit carry the interactive authorization flag on the message, so that the session's polkit agent asks for the password.
- A list does not change its order as long as its contents are the same. This keeps rows from moving under the finger.

| Area | Path | What was chosen and why |
| --- | --- | --- |
| Wi-Fi | NetworkManager | Connects to personal security (WPA/WPA2, WPA3, WEP) and hidden networks. For enterprise (802.1X) it says it is not supported. If a newly made connection fails it is deleted, so that the password is asked again next time |
| Bluetooth | BlueZ | While the app is running, the app is the default pairing agent. Discovery runs only while that page is showing |
| Sound | PipeWire (read with `pw-dump`, changed with `wpctl`) | WirePlumber keeps the chosen device and volume across the next login. Every device that PipeWire shows is shown: device-specific matters (a device behind a speaker protection filter) are left to that device's WirePlumber configuration |
| Power | UPower, power-profiles-daemon | On devices where UPower gives no value, it is filled in from the battery's sysfs |
| Date and time | timedated | |
| Users | AccountsService | Only the user's own account is handled. The account type is only shown: changing oneself to a standard user can lose sudo |
| Password | `passwd` in a pseudo-terminal | PAM checks the current password and the strength of the new one, and no administrator rights are needed. AccountsService's SetPassword needs administrator authentication and a hash made by the caller, and `pkexec chpasswd` does not check the current password |
| Language and region | The system locale of localed | The PAM of a login session reads only the system locale, so a per-user locale does not reach the session. So the system value is changed, and it applies to every user from the next login. The language of the shell and the settings app is chosen separately (`appearance.language`) |
| Keyboard layout | Not offered | subline's layouts come from the [list of input languages](#input-languages) |
| Default apps | GIO (`mimeapps.list`) | Choosing for the representative format of a kind also writes that app for the other formats of the same kind |
| Autostart | XDG autostart entries | Turning one off is a copy with `Hidden=true` in the user's folder. The subline session starts entries through systemd's xdg-autostart generator, and the generator does not read `X-GNOME-Autostart-enabled` |
| Custom apps | Desktop entries in `$XDG_DATA_HOME/applications` | Only entries that carry the mark the app made are shown and edited. The icon is written as text (a theme name or a picture path) |
| Displays | IPC (`outputs`, `output-set`) | Displays are managed by the compositor ([Multiple displays](multi-display.en.md)) |
| Keyboard backlight | IPC (`keyboard-backlight`) | The compositor writes it through logind. Shown only while a keyboard with a backlight is attached ([Control center](control-center.en.md)) |
| Printers | CUPS | [Printers](printers.en.md) |
