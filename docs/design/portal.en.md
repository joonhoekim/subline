# Portal

[← Design](../design.en.md)

Sandboxed apps and browsers ask xdg-desktop-portal for screen sharing, screenshots, sleep inhibit and global shortcuts. The portal passes them on to the backend chosen for each desktop (`subline-portals.conf`). This document covers which backend handles what, and the behavior of what subline handles.

| Interface | Backend | What it does |
| --- | --- | --- |
| Screenshot, ScreenCast | xdg-desktop-portal-wlr (xdpw) 0.8 or later | A display or a single window as PipeWire video, through subline's screen copy ([Wayland protocols](protocols.en.md)). What to share is decided by the chooser that subline draws |
| Inhibit | subline | An app's inhibit holds back the idle stages of [Power](power.en.md) |
| GlobalShortcuts | subline | An app hears the keys it bound even without focus |
| Wallpaper, Settings | subline | Wallpaper, dark appearance and accent color |
| The rest (file chooser and so on) | gtk | |

Screen sharing is left to xdpw so as not to implement the PipeWire video path anew. Sharing a single window needs the ext-image-copy-capture of xdpw 0.8.

## Screen share chooser

**How it is connected**

- xdpw's chooser command is `subline msg choose-share --dmenu`. xdpw passes the list of the kinds the app requested (displays, windows, both) line by line, and the command requests only those kinds from the compositor and returns the chosen line as it is.
- On cancel it writes nothing and exits with 1, and xdpw refuses the share.
- The config file is put in place by the install ([Install](../install.en.md)). The user's xdpw config takes precedence over it.

**The chooser**

- It rises with a spring from the bottom of the display that has the keyboard. The screen behind it darkens.
- At the top is "Share your screen", and below it a group of displays (a thumbnail of the current picture and the name) and a group of windows (app icon and title). A thumbnail is drawn once when the chooser appears, by shrinking a frame of that display without the chooser.
- The cards fill a row to the chooser's width and then wrap to the next row. The chooser does not exceed the height of the screen.

**Choosing and canceling**

- Pressing a card chooses it and the chooser goes down.
- Dragging the chooser down makes it follow the finger, and dragging it more than a third or flinging it down cancels, otherwise it comes back. Pressing outside the chooser cancels.
- With the keyboard, ←, → and Tab select, Enter confirms and Esc cancels. While the chooser is up, other keys do not reach apps (shortcuts stay as they are).

**One at a time**

- A second request that arrives while the chooser is up is refused.
- Requests are refused while locked, and locking while the chooser is up cancels it.
- If the chooser command is cut off (xdpw exits), the chooser goes down. There is no timeout on the wait.

**After choosing**

- There is no sharing indicator. It is not decided ([Open questions](open-questions.en.md)).
- For the screenshot portal, xdpw captures without asking.

## Settings

- subline answers whether apps should prefer a dark appearance (`appearance.dark`), the accent color and the contrast through `org.freedesktop.appearance`, and sends `SettingChanged` when they change. subline handles this so as not to rely on GNOME services.
- The other settings namespaces are answered by the gtk backend.
- For apps that read only GSettings, when `appearance.sync_apps` is on, the same values in GSettings and the GTK 3 theme (Adwaita-dark, only when it is Adwaita) are kept in step too.
- The colors of the shell itself are set by the look, regardless of this value ([Looks](looks.en.md)).

## Inhibit

- It inhibits while the request object is alive. It releases when the portal closes the request (the app closed it or left the bus) or the portal leaves the bus.

| Flag | What it inhibits |
| --- | --- |
| `idle` | The same as an idle-inhibit surface: dimming, turning off, locking after turning off, idle sleep. It does not inhibit while locked. It also holds back the ordinary notifications of idle notification (ext-idle-notify) |
| `suspend` | Only idle sleep, also while locked. Sleep from the power menu, the lid, and sleep ordered by logind are not inhibited |
| `logout`, `user-switch` | Only recorded. What to use them for is not decided ([Open questions](open-questions.en.md)) |

- The app id and flags of the inhibiting apps are shown in the power state of `subline msg state`.
- A `CreateMonitor` session hears `StateChanged` on locking and unlocking (whether it is locked; the session state is always "running"). Asking before ending (query-end) is not done.

## GlobalShortcuts

**Binding**

- `CreateSession` is always accepted. A session belongs to that app id, and ends when the portal closes the session or leaves the bus.
- `BindShortcuts` decides without asking. For each shortcut: the key bound earlier to the same id of that app if there is one, and otherwise the key the app requested, if it is free.
- Free means it is not a subline shortcut, a key bound by another app, or a system key (VT switching, Ctrl+Alt+Backspace).
- Of keys without any of Ctrl, Alt and Mod, only F1–F24 are accepted. This keeps apps from taking characters away.
- Anything else is recorded without a key, and only those that have a key are returned in the result. There is no prompt that asks when binding. Whether to have one is not decided ([Open questions](open-questions.en.md)).
- Keys are read in the XDG shortcuts format (`CTRL+SHIFT+a`, `LOGO+F1`), and `LOGO` is Mod.

**Pressing**

- On the key path, app shortcuts come after subline's shortcuts, window switching and the screen share chooser, and before open panels, shell text fields and apps.
- They are not heard while locked, or while a window that inhibited shortcuts has the keyboard in the cell view.
- A press sends `Activated` and a release sends `Deactivated` to every live session of that app id, and the key does not reach apps. If there is no live session, the key goes to the app as it is.

**Remembering and editing**

- Bound keys are kept per app id in `$XDG_STATE_HOME/subline/shortcuts.json`.
- App shortcuts can be seen and deleted in the settings app. On deletion, live sessions hear `ShortcutsChanged`. There is no place to set a new key or change one. It is not decided ([Open questions](open-questions.en.md)).
- `ConfigureShortcuts` opens the shortcuts page of the settings app.
- An app outside the sandbox has an empty app id unless it registered with the portal (the portal's behavior). Such apps share the one empty app id.
