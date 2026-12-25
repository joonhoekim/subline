# Lock and login screen

[← Design](../design.en.md)

This covers the lock screen (who holds the lock, the rules that keep it from being bypassed, unlocking, styles) and the login screen that subline draws. When it locks is in [Power](power.en.md).

## The owner of the lock

The lock is one modal slot, and what fills that slot (the owner) is one of five.

| Owner | Meaning |
| --- | --- |
| `own` | The built-in lock screen (default). The compositor draws it |
| `client` | An outside lock client (`lock.command`, for example swaylock). It locks with ext-session-lock |
| `waiting` | The black shown while waiting for the client of `lock.command`. If it does not lock within 5 seconds, the built-in lock is put up |
| `standing-in` | The built-in lock put up in place of a client that died or did not come |
| `broken` | The black of a built-in lock that failed |

**Taking over**: a client takes the lock only from an unlocked session, `waiting`, `standing-in` and `broken`. What the built-in lock locked from the start is not handed over: if any app could lock and unlock right away, it would unlock without a password. When the client dies the built-in lock is put up in its place, and another client can take over as ext-session-lock allows.

The rules while an outside lock client has locked (input, screen copy, when the client dies) are under the lock in [Wayland protocols](protocols.en.md).

## Keeping it from being bypassed

- If drawing the built-in lock or handling its input panics, it becomes `broken`, stays locked in black and takes no input. The only ways out are logind's Unlock (`loginctl unlock-session`) and ending the session (Ctrl+Alt+Backspace).
- Ctrl+Alt+Backspace does not work while the lock is properly in place (`own`, `waiting`, a live client).
- It is "locked" only after the lock has been drawn once on every display. The client's `locked` and releasing logind's sleep delay happen then too.
- On a restart in place while locked, the new image locks again before the first IPC reply (the client of `lock.command` if there is one, otherwise the built-in lock). A client that had locked goes away with its connection, so the old image tells it through an environment variable.
- While locked, screen capture sees only the lock.

## Appearing and disappearing

- **When locking**: from the first locked frame the whole screen is covered in black (input and screen capture see only the lock from then on too), and over it the lock screen fades in with a spring. The reason for not leaving the screen from before locking behind, blurred: if it were left, content that is not locked would be visible on the screen and in captures during that time, and "locked" would come that much later. So the covering is immediate and only what is shown fades in over black.
- **When unlocking**: input goes to the session at once. The lock screen, as it looked when unlocked and together with its black ground, fades out over the session. The password has been matched, so the session may show through during that time. An outside client's lock goes away with its surface on unlock, so it disappears at once.
- If it locks while the screen is off, the fade ends in the dark.

## Unlocking

- Swiping up anywhere or dragging the bottom edge brings up the unlock panel, following the finger 1:1. On release, the momentum of the fling decides which way it goes and it goes by a spring, like the shell's other panels ([Common interaction](interaction.en.md)). A press or any key opens the panel too.
- The on-screen keyboard (OSK) comes up following the same finger unless a physical keyboard is in use. When it did not come up because there is a physical keyboard, pressing the password field brings it out, and it comes out even when `shell.osk` is off.
- Esc or a swipe down lowers the panel and clears what was typed. When the screen turns off the panel is lowered and cleared too. If `lock.panel_idle` is not 0, a panel left untouched for that long is lowered and cleared too.
- While an outside client has locked, dragging the bottom edge also brings up the OSK in the same way, and the keys go to the lock surface. This is because a passphrase has to be enterable on a touch-only device too. The other edges and the shortcuts do not work.
- The power button of the lock screen is the power menu in [Power](power.en.md).
- Left of the power button is a **rotation lock** button (in the power button's place when the power menu is off). A tablet picked up locked is turned, or kept from turning, without unlocking it. It is the same value as the session's [rotation lock](multi-display.en.md#rotation), so it changes with the control center tile and stays as it is after unlocking. It is only on subline's own lock screen. On a device with nothing to turn (no built-in panel or no accelerometer) it is dimmed and pressing it changes nothing: it is not hidden, so that the feature can be seen to exist.

## Password

- A password is what the layout at hand types. Nothing composes while locked, so Hangul composition cannot change the password. With two layouts or more the name of the one at hand is beside the field, and pressing it or the language key goes to the next ([Languages and typing](languages.en.md#passwords)).
- The typed characters are only in a 256-byte buffer allocated in advance, and it is overwritten on clearing or release. They are not left in the log, and there is no paste or copy.
- Pressing Enter or Unlock hands the buffer to the checking thread and PAM checks the account password. The service is `subline` if `/etc/pam.d/subline` exists, otherwise `login`.
- A wrong password shows an error. The dots shake and clear, with one vibration. After `lock.retry` wrong tries in a row, it makes the user wait `lock.retry_wait` seconds.
- If the check cannot answer (the thread cannot be created, or the thread dies), it is taken as wrong. The waiting side always gets an answer.

## The lock screen's styles

### The model and the style are separate

What the lock screen shows is one model: the clock, the date, the battery, Wi-Fi, the 24 hours of the day, today's remaining events, notifications per app (name, count, count since locking, when the last one came, app icon), the media that is playing, the user name and the unlock panel. A style is a different drawing of the same model, and a user style is data. The flow of unlocking (the panel, the keyboard, the shake, the wait) is the same for every style, and a style only draws that state.

What is not in the model cannot be drawn by any style. So what must not be seen is left out of the model.

- **The body of a notification** does not enter the model. The image a notification sent is not used either, and the app icon is looked up in the icon theme only.
- **The summary of a notification** enters only when `lock.notification_summary` (off by default) is turned on.
- **The titles of events and songs** do not enter when `lock.titles` (on by default) is turned off. Then an event shows its time only, and a song shows "재생 중" (playing) or "일시 정지" (paused) and the position only.

### Built-in styles

`lock.style` chooses. The default is `e`, and it can be set separately per look ([Looks](looks.en.md)).

| Style | What it looks like locked |
| --- | --- |
| `a` clock | A big clock and the date over the background image, and the number of notifications |
| `b` notifications | Over a darkened background image, a notification card per app and a card for the media that is playing. The media buttons are sent to that player without unlocking. Pressing a card only brings up the panel, as anywhere else |
| `c` thumb | Black, with the clock and a one-line summary at the bottom left where the thumb reaches |
| `d` glance board | Three boxes: today's remaining events, the battery, notifications |
| `e` dots | The clock, the date and the status row in the dot font on black. The same font and drawing as the dot style of the system tab |

- Built-in styles differ only in the information and layout shown while locked. All open the same password screen used for login. The account's GECOS name is shown, falling back to the login name.
- The shell's text size setting does not reach the lock screen styles: a style sizes and lays out text by the display size.
- An unknown name or a broken user style leaves one warning and shows as E. If any style panics while drawing, it is `broken`.

### Blur of the background

With `lock.blur` (off by default) on, the styles that darken the background image (A while the panel rises, B, `dim` of a user style) blur the image as well. The blur is not made separately; it uses the glass look's method (a glass slot that only blurs, with no tint and no rim light, [Looks](looks.en.md)). Without a GPU it only darkens.

### User styles

If `lock.style` is not one of the five built-in ones, `$XDG_CONFIG_HOME/subline/lock/<name>.toml` is read. The lock screen is a screen anyone sees on a locked device, so what a user style can do is kept narrow.

- The name is ASCII letters, digits, `-` and `_` only, up to 64 characters. It cannot leave the path.
- The file is data only: it states only where the model's elements (clock, date, battery, day, next event, notifications, text) are placed and with what size, color and font, and the background and the look of the unlock panel. There is no code, no command and no other file (image path).
- The content of notifications cannot be shown by any key (it is not in the model).
- If it is over 64 KiB, is not TOML, has an unknown key or value, has no element or has more than 64, it is taken as broken and shows as E. When fixed, it is drawn with it again at once.
- `panel = "dots"` uses the same unlock panel as the built-in styles. With `field`, the password field uses the style’s background and accent color. Press Enter on the keyboard to submit.
- Example files are in `tools/lock-styles/`.

## Login screen

greetd handles authentication and starting the session, and subline draws the login screen itself (`subline --greeter`, run by greetd as the `_greetd` user). It uses the same on-screen keyboard, rotation and looks, and the same password entry as the lock screen. Another login screen can be used through greetd's configuration. Auto login is greetd's `initial_session`.

The reason for using greetd and not writing a login manager is privilege separation. The login screen has to run as a different user from the session user, and that work remains just the same when a login manager is written from scratch.

- Login and unlock share a single column with the clock, date, battery level, user name, password field and submit button. Only login lets the user switch accounts and choose a session. On the display with the OSK, the controls take priority and the clock shrinks to fit the remaining height.
- **Look**: it is drawn in the look and accent color that the selected user was using in the session ([Looks](looks.en.md)).
- **Displays**: the same screen is on every display and it can be pressed with the mouse too. The built-in panel rotates automatically by the accelerometer.
- **On-screen keyboard**: without a physical keyboard (including a folded convertible) it is up from the start, and with one it stays down and comes up when the password row is pressed. It goes down when the user starts typing the password on a physical keyboard. There are no shell gestures (edges, three fingers).
- **User and session**: tapping the row unfolds a list in place and tapping one selects it. The last choice is remembered. Other desktops (GNOME and so on) appear in the session list too ([Session](session.en.md)).
- **Password**: the same as the lock screen (256-byte buffer, no Hangul composition, no paste). If authentication fails the dots shake, the reason is shown under the dots, and the password is cleared.
- **Power**: the rules for the power key and idle are in [Power](power.en.md). There is no power menu.

## Shell text fields

The text fields of the lock screen, the login screen and home search are subline's own. The on-screen keyboard and the physical keyboard (including Hangul composition) type into these fields in place of an app's text-input.
