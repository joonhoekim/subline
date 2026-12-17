# Notification center

[← Design](../design.en.md)

The panel pulled down from the top center. It holds notifications and attention requests, things that have not finished (ongoing), and the calendar, timer, system, media, files and tray tabs. How the panel comes out and goes back in is in [Top bar](top-bar.en.md).

## Notification server

- subline is the session's notification server (`org.freedesktop.Notifications`). Notifications are kept in this panel, apart from the control center.
- Up to 50 notifications are kept.
- The shell itself notifies this way too: battery warnings, a timer ending, the failure of something the user just asked for (connecting, turning on and off, a refused power off).

### Cards

- A card grows with its content: app icon, app name and time, title (up to two lines), body (up to three lines in a banner, eight in the notification center), buttons (up to three).
- By default the time is the full date and time of arrival as `YYMMDD-HHMMSS` (even when the card is narrow, and in groups and on the lock screen). With `notifications.time_format = "relative"` it is the time elapsed (now, 2 min ago).
- Korean breaks lines at word boundaries.
- The icon's place uses whichever exists first of: the picture the notification sent as pixels (`image-data`), a picture path (`image-path`), the app icon (the specification's priority). It is fitted to the icon size, keeping its aspect ratio. A large picture such as a photo is also shown only at icon size.
- A tap goes to the notification's default action. If there is none, it goes to that app's window. With `notifications.find_by_pid` on, the window of the process that sent the notification is looked for first.

## Banners

- A new notification comes down from the top as a banner and disappears after 5 seconds. An urgent notification stays until it is touched.
- The banner comes down on the display that has keyboard focus. Its width is one card (480) and does not follow the notification center's width.
- A banner follows the finger too: pushed up it goes into the notification center, pushed sideways it is dismissed, and a tap is the same as tapping the card. When it is dragged up or down and released, it changes direction if the projected position passes a quarter from the side it was heading to ([Common interaction](interaction.en.md)).
- A banner also leaves by going up: when its time is up, when the app closes it, and when it is dismissed.
- If a new notification arrives while a banner is showing, the earlier banner leaves upward and the new banner comes down.
- While the notification center shows the notifications tab, no banner appears. The new card comes down from under the header row and the cards below slide down by that much. While another tab is showing, the banner comes down as usual.
- Banners are not grouped.

### Do not disturb

- The control center's do not disturb blocks banners that are not urgent. Notifications still pile up in the notification center.
- The shell's own warnings are not blocked. Battery at 5 % is urgent, and the failure of something the user just asked for appears and disappears like any banner. The result of what was just done is an answer, not news.
- While do not disturb is on, a struck-through bell is shown in the top bar. It stays on in the next session.

## Notification list

- Cards are stacked newest first. The notification center grows only up to the screen's height, and beyond that the list scrolls inside the notification center ([Common interaction](interaction.en.md)). Cards are clipped below the header row and at the panel's inner bottom end.
- A card is dismissed by pushing it left or right. A card that the app closed or that was dismissed disappears in place and the remaining cards close the space.
- The header row has the title and clear all.

### Groups

- Notifications of the same app (desktop entry, or the app name if there is none) are stacked as one group. An app with a single notification is just a card.
- A collapsed group shows the newest card, the edges of the cards sticking out below it (up to two), and "+N" at the card's top right.
- Tapping a collapsed group expands it, the cards sliding out from under the newest card, and a row with the app name and "Show less" appears above the group.
- The cards of an expanded group are tapped and pushed like single cards. The buttons of a collapsed group are the top card's buttons, and pushing a collapsed group sideways dismisses the whole group.
- When the notification center goes back in, groups collapse again.

### Attention

When a window asks to come to the front but has no right to (`xdg_activation_v1`, [Wayland protocols](protocols.en.md)), the window enters the attention list. This corresponds to the flashing taskbar entry of other operating systems.

- At the very top of the notifications tab there is an "Attention" section (absent when empty), and below it the notification list. The window that asked most recently is at the top.
- A row is the app icon, one line of window title, and, when there are two or more grids, the window's grid number on the right.
- Pressing a row goes to that window: the display the window is on shows its grid, the tile in its cell gets focus, and the notification center goes back in.
- When the window gets the keyboard or closes, it leaves the list.
- Attention requests are not added to the notification count. In the top bar they show as an amber dot ([Top bar](top-bar.en.md)).
- With `attention.raise` (off by default) on, such a window does not enter the list and comes to the front at once. By default a window has no right to come to the front by itself.
- With `attention.swipe` (off by default) on, a row is removed by pushing it sideways (like a card). When off, only Delete removes it.

### Keys in the notifications tab

- ↑ and ↓ select, in order, the ongoing rows, the attention rows and the notification cards (a collapsed group is one). The first press is the top one, and the selection has an accent-colored outline.
- Enter is the same as pressing the selection (the top one if there is none). A collapsed group expands.
- Delete dismisses the selected notification. An attention row is only removed from the list, and a timer or the stopwatch is ended.

## Ongoing

A strip of things that have not finished, fixed above the tab header, apart from the notification list. It is the same on every tab. Something ongoing is a state, not news, so it is not mixed into the list.

| Row | What it shows | Buttons |
| --- | --- | --- |
| Screen recording | "Screen recording" · elapsed time | Stop (the recording program cannot pause) |
| Timer | Name · remaining time. The one with less time left comes first | Pause/resume, ✕ |
| Stopwatch | Elapsed time | Pause/resume, ✕ (clear) |
| Progress notification | App icon, title, first line of the body, a thin bar and the percentage | The notification's first action only ("Cancel" for a download) |

- From the top: recording, timers, stopwatch, progress notifications. While the timer tab is showing, the timer and stopwatch rows are left out of the strip (the tab shows the same things).
- Up to four rows are shown, and beyond that the fourth row is "N more". Pressing it expands all of them in place; the strip grows up to half of the notification center's maximum height and scrolls inside that beyond it. It collapses when the notification center goes back in.
- When empty, nothing is drawn. When the strip's height changes, the notification center's height follows with a spring.
- Pressing a timer or stopwatch row goes to the timer tab. The recording row takes only its button. A progress notification's row is pressed and pushed away like a card, and a ✕ shows when the mouse is over it.
- The lock screen has neither the strip nor the chip.

### Progress notifications

- A notification that has the `value` hint (the value is clamped to 0–100). One that has a hint of the `synchronous` family is an ordinary notification, though: there is a convention (dunst, mako) by which volume and brightness scripts imitate an OSD with the same hint.
- It is in the strip, not in the notification list. So it is not counted in the notification count, the lock screen's count, groups, clear all or the number kept.
- No banner comes down. If it is urgent, one comes down the first time only.
- When it is replaced under the same id, it changes in place: the order stays and nothing moves. Replacing an ordinary notification under the same id brings it to the top and the banner comes down again (apps do notify again under the same id).
- When it is replaced by a notification without progress (a download's "done"), it leaves the strip, enters the top of the list as an ordinary notification, and a banner comes down.

### The chip in the top bar

- When the strip has a timer, the stopwatch or a progress notification, one chip appears before the notification count in the top bar's center. It is the picture and short text (`3:12`, `45%`) of the strip's top item (leaving out recording: recording is already the red dot on the right).
- Its width is fixed, fitted to the widest text (`00:00`, `100%`), and digits are drawn at equal width. This keeps the center group and the zone boundaries from moving as time passes ([principle 7](../design.en.md#principles)). A time over one hour is written in minutes, like `65m` (up to `999m`).
- With two or more, "+1" to "+9" is placed at the right inside the chip. That place is always reserved too.
- Pressing the chip opens the notification center on the remembered tab. `top_bar.ongoing` turns it off.

## Tabs

| Tab | Config that turns it off |
| --- | --- |
| Notifications | Always there |
| Calendar | `panel.calendar_tab` |
| Timer | `panel.timer_tab` |
| System | `panel.system_tab` |
| Media | `panel.media_tab` |
| Files | `panel.files_tab` |
| Tray | `panel.tray_tab` |

- The order is the table's order. When only one tab remains, the tab header disappears and only the notification list is shown.
- The height is that of the current tab's content.

### Tab header

- The tab names are laid out at equal width at the very top of the notification center, with an accent-colored pill behind the current tab. When moving between tabs, the pill's position and width move together.
- If a name is longer than its share, only that tab widens to fit its name. Names are not shortened and the text is not made smaller. If it still overflows, the header scrolls sideways, moving as little as possible so that the current tab is always visible. An end with more beyond it fades out to show that it continues.
- Pressing a name goes to that tab. The wheel over the header does nothing.

### Flipping tabs

- Pushing sideways on the header slides the pages sideways with the finger (the neighboring tab comes in from the side), and the notification center's height moves between the two pages' heights. On release it goes to the nearer tab. At most one tab at a time (the pages of [Common interaction](interaction.en.md)).
- A sideways drag on a page belongs to the page (dismissing a card, the position bar, flipping months).
- A vertical drag raises and lowers the notification center or scrolls the list. The rule that tells the two apart is in [Common interaction](interaction.en.md).
- While the notification center is open, Ctrl+Tab cycles to the next tab and Ctrl+Shift+Tab to the previous one (from the end to the beginning). ← and → stop at the ends. These keys do not go to the app.

### Which tab it opens on

- Each display remembers its last tab. Pulling down from the top edge or opening with the shortcut opens that tab.
- Pressing the notification count in the top bar opens the notifications tab, the attention dot the notifications tab or the tray tab, the clock the calendar tab, and the resource monitor the system tab ([Top bar](top-bar.en.md)).

### Esc and the mouse in the notification center

- An Esc that the page does not use closes the notification center on any tab. A level inside a page (the tray's submenu, the files menu) steps back one level first.
- A click, right click or wheel over the notification center belongs to the notification center or is nothing. It does not go to the window behind ([Common interaction](interaction.en.md)).

### Width of the notification center

The notification center's width is the same on every tab and grows with the screen.

**width = clamp(round(0.4 × W), 504, 720)**. If the screen is narrower than 504, it is the screen's width.

- W is the output's logical width (physical pixels ÷ `display.scale`). The shell lays everything out in this unit, so with a larger scale the notification center is only as wide as the screen allows in terms of content. Measured by physical width, it would always stay at the maximum on a 4K screen at a large scale and would not follow a change of scale.
- `appearance.text_scale` does not enter the calculation. It only enlarges the text, and the line wrapping inside the cards absorbs it.
- 0.4 keeps a panel that comes down in the center from exceeding half of the screen. 720 keeps a line of notification body from passing about 90 characters and becoming hard to read. 504 is one card and the margins on both sides.
- There is no config for it. On most screens the lower and upper bounds decide, so a single ratio changes almost nothing.
- When it widens, the rows of the list, the strip, system, media and files widen. The calendar's month grid stays centered at a width of 504 (if the day cells stretched sideways, the circle marks would look awkward) and only the event rows below it widen. The tray grid gains columns.
- The control center and the clipboard history have their own widths and do not follow this.

## Calendar tab

A month calendar and events. It is read-only: events are not created or edited.

- From the top: month header, weekday row, six weeks of day cells, the selected day's event list.
- **Month header**: the month's name in the center, with previous month ‹ and next month › at the sides. Pressing the month's name returns to the month that has today and selects today.
- **Day cells**: a week starts on Sunday. Six weeks are always drawn, so the height is the same when the month changes. Days of the neighboring months are dimmed. Today is a circle filled with the accent color, and the selected day is an outlined circle. A day with events has up to three dots under its number, in the calendar colors of that day's events.
- **Flipping months**: pushing sideways on the day cells brings the neighboring month in from the side, and on release it goes to the nearer month. At most one month at a time. Months have no end, so there is no rubber band. ‹ ›, the wheel (one month per 60 px) and Page Up/Down also move one month at a time.
- **Selecting a day**: pressing a day selects it and the list below becomes that day's events. Pressing a dimmed day of a neighboring month selects that day and moves to that month. Flipping to another month selects the 1st of that month (today, if it is today's month).
- After the notification center goes back in or another tab is opened, it returns to today the next time. Past midnight the today mark moves on.
- **Event list**: the header row is the selected day ("Today" or the date), and each row below is a bar in the calendar's color, a time ("All day", or "~18:00" on the later days of a multi-day event) and a title. All-day events come first, then by start time.
  - There are up to four rows, and beyond that the fourth row is "N more". The list's height is always four rows, so the notification center's height stays the same when the day changes.
  - If the selected day is today and today has no events, up to three of the next events within the coming 14 days are shown as "Coming up". If there is nothing, "No events".

### Where events come from

- A vdir (the layout of vdirsyncer and khal). The root is `$XDG_DATA_HOME/calendars`, each directory under it is one calendar, and the `*.ics` files in it are the events. It does not depend on GNOME (evolution-data-server).
- If the directory has `displayname` and `color` files, that name and color are used; otherwise the directory's name and a color from a fixed palette.
- Remote calendars (Google, CalDAV) are synchronized into this directory by an outside tool ([Install](../install.en.md)). subline does not write here.
- Recurrence (RRULE, RDATE, EXDATE) is expanded by subline. Time zones are a TZID's IANA name, UTC, or floating time, and an unknown TZID is treated as floating time. RECURRENCE-ID changes that occurrence and `STATUS:CANCELLED` is left out. Everything shown is in the device's local time.
- Files are read only while the tab is showing, and while it is showing only changed files are read again. If the directory does not exist, it is a calendar without events. Files that cannot be read are skipped.

## Timer tab

Several timers and one stopwatch.

### Setting

- **Time**: three fields `HH : MM : SS` in large digits, each with + above and − below. + carries into the higher field on overflow, and − borrows from the higher field when short. The range is 0 to `99:59:59`. Holding repeats, like key repeat.
- **Add chips**: 1 · 3 · 5 · 10 · 15 · 20 · 30 minutes. Each adds that much to the set time. Pressing several times accumulates.
- **What to do at the end**: the toggles "Sound" and "Alert", and "Clear". The toggles attach to the timer when it starts, and the last choice is the default for the next one.
- **Start**: one wide button. It is dimmed when the set time is 0 or when all eight timers are in use. On start the set time returns to 0: the chips add, so a leftover value would easily pile onto the next timer by mistake. The way to use the same time again is "Again" on the end notification.
- The time being set stays, per display, even when the notification center closes.

### What is running

- Below that is the list of started timers. They have the same shape and buttons as the ongoing rows.
- At the very bottom there is always one row for the stopwatch: the elapsed time (`12:34.5`, or `1:02:03` past one hour) with start/pause and clear.
- A timer's name uses only the non-zero units, like "Timer 5 min" or "Timer 1 h 30 min".

### At the end

- If **Alert** was chosen, the urgent notification "Timer 5 min: time's up" is shown. It stays until touched and also shows on the lock screen, and its "Again" button starts a new timer with the same time and the same choices. If the screen is off, it is turned on.
- If **Sound** was chosen, the sound theme's `alarm-clock-elapsed` plays once and the device vibrates twice. Vibration is tied to the sound: it is not different enough to choose separately. The screen is not turned on.
- It goes off during do not disturb too. It is an alarm the user set.
- If both are off, its ongoing row shows "Done" for 3 seconds and disappears.

### Time and sleep

- Time is measured with the time since boot (`CLOCK_BOOTTIME`). It keeps running during sleep and does not move when the clock is set. On waking, the end time is armed again and whatever has already passed is announced at once.
- A running timer blocks idle sleep. A sleeping device cannot ring. When the last one ends or is paused, idle sleep is counted again from then. Closing the lid or putting it to sleep from the power menu is not blocked.
- Timers and the stopwatch are kept in `$XDG_STATE_HOME/subline/countdowns.json` and continue after a restart in place and after logging in again. Whatever ended in between is announced as soon as the shell is up. A file that cannot be read is moved aside.

### Keys

- ← and → move the selected field (hours, minutes, seconds; minutes at first). ← on hours and → on seconds go to the neighboring tab.
- ↑ and ↓ are the field's + and −, Enter is "Start", and Space is pause/resume of the top timer.

## System tab

The device's state at a glance.

- **Loads**: CPU (total %, the number of cores and the fastest core's clock, a bar per core), memory (used and total) and GPU. Each has its trend over the last 2 minutes (memory in the list style is a bar as full as it is).
  - The GPU's main value is how busy it is; its clock and its own memory are fainter second values. The clock is the main value only on a device where how busy it is cannot be told. On the first sample that is not known yet, and it shows "—".
  - With several GPUs the busiest is the main one, and each one's value is in the small lines below.
- **Storage**: what is left and the total of every file system on this device's disks. The bar is the used share (as `df` has it, used ÷ (used + what the user can still write)).
  - The root is named "System", places under home `~/…`, a plugged-in drive by its name, the rest by path.
  - A boot partition shows only while it is nearly full. Network file systems and read-only images do not show.
- **Traffic**: network (the sum of the hardware interfaces) and disk I/O. Both ways are drawn in one graph on the same axis. The newest is at the right end, and until 2 minutes have filled it fills from the right.
  - Virtual interfaces such as bridges, containers and VPNs are not counted: their traffic also goes through a hardware interface and would count twice. Where there is no hardware interface, all but loopback are counted.
- **Temperature and battery**: the temperature is the hottest value, and the small lines below it have one per part, up to the four hottest. They are in the order the device lists its sensors, so they keep their places as temperatures change.
- What the device does not have does not show. What it has takes its place as "—" before there is a value, so the height does not change when the value comes.
- Where it is taller than the screen it scrolls as the files tab does (finger, wheel, ↑ and ↓, Page Up/Down). Pushed up further at its end, the notification center closes.
- It is read every second only while this tab is showing on any display (including while it is being pushed sideways). Measuring while nobody is looking is needless load. So the graphs start empty when it is opened again.
- To hide temperatures, set `monitor.sensors = "none"`.
- `panel.system_style` chooses the style. It is kept separately per look ([Looks](looks.en.md)). Every style shows the same content, and the notification center's width is the same.
  - `list`: a name and a value per row, with its trend or a bar below. Traffic has a small trend line between its name and its values. The default (`follow`) is what the look specifies, and this one if the look specifies nothing.
  - `cards`: loads, temperature and battery as ring gauges on cards. The loads' cards have a trend line.
  - `dots`: dot-matrix text and rows of dots on a black card. The card is black in a light look too.
- Trends and bars are in the look's accent. Where the accent is below 3:1 against the ground (paper's yellow), they are in the look's lit colour.
- Near a limit it is amber, and at the limit red: CPU 80/95 %, memory 85/95 %, temperature 70/85 °C, storage 90/98 %, battery 25/15 % when not charging.

## Media tab

- The active player's album art (the app icon if there is none, and the first letter of the app's name if that is missing too), title (up to two lines), artist, album and player name. Below that the position bar and elapsed time / length, and below that previous · play/pause · next.
- The position bar grabs the finger the moment it is pressed and follows the drag, and on release seeks to that position.
- Pressing the art and title row brings that player to the front (`Raise`).
- If nothing is playing, only "Nothing playing" is shown.

### Active player

- With several players, the active one is the most recently started among those playing, or, if there is none, the most recently played among those paused. Stopped ones are not shown.
- If there are other players that are not stopped, an "Other players" list follows, and pressing one makes it active. This lasts until another player starts playing after that.
- The control center's media row and the media keys show and command the same active player.
- Album art uses `file://` pictures only. The shell does not fetch from the network.

## Files tab

The place to take out and use recently created files.

- **Sources**: the screenshot directory (`<Pictures>/Screenshots`), the screen recording directory (`<Videos>/Screencasts`) and the downloads directory. Of those from the last 7 days, the newest first, up to twenty-four.
  - Hidden files, empty files and files still downloading (`.part`, `.crdownload`, `.download`) are left out.
- **Row**: a picture (a preview for image files, the file type's icon for the rest), one line of name, and a dimmed description ("Screenshot · 3 min ago · 1.2 MB"). The list scrolls inside the notification center.
- **On press**: it opens with the default app and the notification center goes back in. The path is passed as a single argument without going through a shell: the name of a downloaded file cannot be trusted.
- **Long press or right click**: a menu of the same shape as the dock's. "Open", "Open Folder", "Copy", "Remove from List".
  - "Copy" puts the file on the clipboard (as a file list, and also its bytes if it is an image). A file held by the shell does not enter the clipboard history.
  - "Remove from List" does not delete the file; it only hides it from this list for the session.
  - "Copy" and "Remove from List" leave the notification center open.
  - The menu appears below the row, or above it if there is no room, and while it is open the page grows enough to hold the menu. A menu outside the notification center would close the notification center when a finger touched it.
- **Keys**: ↑ and ↓ select a row and Enter opens it. The Menu key or Shift+F10 opens the menu. Esc closes the menu first.
- If there is nothing, "No recent files".
- There is no dragging and dropping onto an app. The shell has no path for starting a drag and drop, so "Copy" stands in for it.

## Tray tab

The status icons that apps put up (nm-applet, blueman, Electron apps, Telegram, KeePassXC) are gathered in this tab. There is no row of icons in the top bar: the top bar's center is where the current cell's windows are shown.

### Bus

- subline is the session bus's `org.kde.StatusNotifierWatcher` and registers itself as a host. Like the notification server, it does so only in a device session.
- If another program already has the watcher name, subline stands down and the tray stays empty. It does not take the name even if replacement is allowed.
- Turning `panel.tray_tab` off leaves the watcher as it is. The hosts of other bars (waybar and others) also attach to subline's watcher and see the same items.
- When a registration arrives as a path (Ayatana, libappindicator), the caller's name and that path are taken as the item. When the owner of that name leaves the bus, the item is removed.
- A slow app does not hold up the shell. A read that is not answered within 2 seconds is dropped.
- XEmbed trays (old X11 apps) are not handled. If an outside bridge such as snixembed is started, they show as items.

### Items

- `Passive` is hidden. `NeedsAttention` is the attention icon (the normal icon if there is none) and the attention dot in the top bar.
- If the icon has a name, it is looked up in `IconThemePath` and then in the shell's theme; otherwise the pixels the app sent are used. If there is neither, the first letter of the name is written on a cell in the app's color.
- The name is `Title`, or the tooltip's title if there is none, or `Id` if there is none.
- Items are read again only when the app signals a change. There is no polling.

### The tab

- The tab is always there even with no visible items, and shows the single line "No tray icons". This keeps the other tabs from moving as the tab comes and goes.
- The content is a grid. Each cell has an icon and one line of name below it, and the order is the order of registration. Columns are added as long as cells stay 112 or wider.
- **Press**: an item that is only a menu (`ItemIsMenu`) opens its menu. Otherwise the press is sent to the app and the notification center goes back in: the app brings up its own window.
- **Long press and right click**: after the cell fills up, the menu comes in. For an item without a menu, `ContextMenu` is sent to the app and the notification center goes back in.
- **Wheel**: the wheel over a cell goes to the app as `Scroll`.

### Menu

- It is read with `com.canonical.dbusmenu`. If the app changes it while it is open, it is read again.
- A row shows its name, dimming (cannot be pressed), a thin line, a check or radio dot, a small icon, and › for a submenu.
- The menu is a sub-screen inside the tab. Like the control center's detail, it slides in from the right and the notification center's height follows. The header row is "‹ item name", and a submenu comes in one level further.
- Going back is pressing the header row, dragging to the right, or Esc (one level back, in [Common interaction](interaction.en.md)).
- If the menu is longer than the panel, it scrolls inside the panel.
- Pressing a row tells the app and the notification center goes back in. This is the same as a desktop menu closing when pressed.
- When the notification center goes back in or another tab is opened, the menu closes and the grid is shown the next time. If the menu's item disappears, the menu closes too, and if the submenu being viewed is gone, it goes back to the level that still exists.
- Only one menu is read at a time. If menus of different items are opened on two displays, only the later one is shown.

## What it does not do

- There is no expanded notification center (a second size that attaches a today column of date, coming events and world clocks beside the tabs). The handle is dragged vertically while the panel would grow sideways, and the today column would be the same whichever tab it was expanded from, so it adds nothing.
- Weather, and a focus mode that ties timers and do not disturb together, are not decided ([Open questions](open-questions.en.md)).
