# Control center

[← Design](../design.en.md)

The content of the panel that comes down from the top right: the header row, sliders, tiles, the media row, the detail opened by long pressing a tile, and the power menu. Where and how the panel comes out is in [Top bar](top-bar.en.md).

## Order of the panel

| Row | Content |
| --- | --- |
| Header row | Battery, and the clipboard · screenshot · settings · power buttons |
| Sliders | Brightness, volume |
| Tiles | "Tiles" below |
| Media | Only when there is an active player |

- The sliders are above the tiles. They are used more often and have to be easy to reach.
- The header row's buttons, the tiles, the sliders and the power menu's items are one table row each. Adding an item is adding one row to a table.

## Header row

- **Battery**: placed in two lines to the left of the buttons. The upper line is the percentage, and the lower line is the remaining time or the charging state (small, dimmed text). On overflow it is cut with an ellipsis. This keeps the remaining time from being hidden behind the buttons even with more buttons and a larger scale. If the remaining time is unknown, only the percentage is written.
- **Clipboard**: puts the panel away and brings out the [Clipboard history](clipboard.en.md). It is there only when the history is on.
- **Screenshot**: puts the panel away and opens capture mode ([Screen capture and color picker](capture.en.md)).
- **Settings**: puts the panel away and opens the [Settings app](settings-app.en.md).
- **Power**: turns what is below the header row into the power menu ("Power menu" below). If a detail is open, it first returns from it.

## Sliders

- Brightness and volume. The › at the right end of a row opens its detail (Display, Sound). The volume's name is "Muted" when muted.
- When the finger leaves the volume slider (also on releasing the mouse or tapping), the sound theme's `audio-volume-change` plays once at the new volume. Brightness has no sound. This is the same as GNOME.
- The volume keys also play it once per press, but when pressed again within 150 ms it plays only once after the last press. The mute key has no sound.
- `sound.volume_feedback` turns it off. If the sound file does not exist, nothing plays.

## Tiles

When `control_center.layout` is `icons` (the default), they are round icons, four to a row; when it is `tiles`, they are two-line tiles, two to a row. The layout is chosen apart from the look, and the colors and the appearance of the on state follow the [look](looks.en.md). Icons are symbolic names from the icon theme, or the first letter of the name if the theme lacks one.

| Name | Tile | On press | On long press |
| --- | --- | --- | --- |
| `wifi` | Wi-Fi (the connection's name) | Turns on and off | Wi-Fi detail |
| `bluetooth` | Bluetooth | Turns on and off | Bluetooth detail |
| `airplane` | Airplane mode | Turns all radios off and on | — |
| `rotation_lock` | Rotation lock | Turns on and off | — |
| `keyboard` | On-screen keyboard (on means the keyboard is up) | Raises and lowers it now | On-screen keyboard detail |
| `do_not_disturb` | Do not disturb | Turns on and off | — |
| `power_saver` | Power saver | Turns power saver on and off ([Power](power.en.md)) | — |
| `dark_style` | Dark style | Turns on and off | — |
| `night_light` | Night light | Turns on and off | — |
| `white_point` | White point (the white level when on) | Turns on and off | White point detail |
| `screen_shader` | Screen shader | Sets the shader aside and applies it again | Screen shader detail |
| `microphone` | Microphone | Toggles mute | Sound detail |
| `recording` | Screen recording | Puts the panel away and opens capture mode on video. Stops if recording | — |
| `lock` | Lock | Locks now | — |
| `input_pad` | [Input pad](input-pad.en.md) | Turns on and off | — |
| `lock_hold` | Hold off lock ([Power](power.en.md)) | Turns on and off | — |
| `keep_awake` | Keep awake ([Power](power.en.md)). "Held by an app" while it is off and an app holds it | Turns on and off | Keep awake detail |
| `color_picker` | Color picker ([Color picker](capture.en.md)) | Puts the panel away and opens the picker | — |
| `torch` | Torch | Turns on and off. Turned off on lock or sleep | — |
| `hotspot` | Wi-Fi hotspot (its name when on) | Off at once; on as in "Hotspot" below | Hotspot detail |
| `haptics` | Vibration | Turns on and off | Vibration detail |
| `resource_monitor` | The top bar's resource monitor | Turns on and off | — |
| `power_mode` | Power mode (the current profile's name, on when performance) | Power detail | Power detail |
| `grayscale` | Grayscale | Turns on and off | — |
| `invert_colors` | Invert colors | Turns on and off | — |
| `vpn` | VPN (the connected VPN's name) | If any are connected, disconnects all; if none, connects the last one used | VPN detail |
| `charge_limit` | Charge limit (the limit when on) | Turns on and off | — |
| `reduce_motion` | Reduce motion | Switches between `full` and `reduced` | Motion detail |
| `focus_dim` | Dim unfocused | Turns on and off | — |

- Press and long press follow [Common interaction](interaction.en.md). A tile that can be long pressed has a small ›: the same picture as the › at the end of a slider row, with the same meaning that there is somewhere further to go.
- A tile that changes a setting writes to the config file, as the settings app does. Only the screen shader tile lasts for the session.
- Where a tile and a status mark in the top bar exist together, they are one picture ([Top bar](top-bar.en.md)). A tile with no fitting picture in the icon theme uses a picture the shell has.
- A tile's height grows with the text size (`appearance.text_scale`). The rows of a detail do the same.
- The icon layout has no line under the name. The network a radio tile is on or how far it has got, and "Held by an app" of the keep awake tile, take the place of the name. The icon says which tile it is, and the state is read in words, not by color. Where the text of keep awake has no room (large text) it is the shorter "By an app".

### When they show

A tile with a condition shows only under that condition.

| Tile | When it shows |
| --- | --- |
| Screen recording | When the recording program (`wf-recorder`) exists |
| Hold off lock | When locking happens by itself (`lock.enabled`) |
| Input pad | When there is a touch display. Always while it is on (it is the way to turn it off) |
| Resource monitor | When there is a top bar (`shell.top_bar`) |
| Invert colors | When drawing with the GPU (inversion is done with a screen shader) |
| Screen shader | When drawing with the GPU and a shader is set or there is a preset |

- `[control_center] hidden` is the tiles the user has hidden, and `order` is the order of the tiles to put first. The config file holds only what the user took out: of the tiles not hidden, those in `order` come first and the rest all show in the table's order. So a tile added later shows too.
- `lock` and `input_pad` are hidden by default. Lock is in the power menu, and for the input pad there are more devices that are not tablets.

### Unavailable tiles

A tile whose device is missing, or whose service does not answer, is neither on nor off but "unavailable".

| Tile | When unavailable |
| --- | --- |
| Wi-Fi, hotspot | NetworkManager is missing or there is no Wi-Fi device. For the hotspot, also when no device can act as an AP |
| Bluetooth | There is no adapter |
| Airplane mode | There is no radio device (rfkill) |
| Microphone | There is no default input |
| Torch | There is no torch LED (the camera's privacy LED is not used) |
| Vibration | There is no motor |
| Power mode | power-profiles-daemon is missing |
| VPN | There are no saved VPN connections or NetworkManager is missing |
| Charge limit | The battery does not support a limit |
| Input pad | There is no other display |

- With `control_center.show_unavailable` (off by default) off, a tile that has never been available since the compositor started is not in the panel. The remaining tiles close up. Having nothing there is less awkward than listing the dimmed names of features that cannot be used.
- A tile that becomes available appears in its place at that moment, and once it has appeared it stays until the compositor exits. If it becomes unavailable again, it shows dimmed. This keeps tiles from coming and going, and the tile under the finger from changing, when a service answers late or restarts.
- Even so, some tiles appear after the panel has opened (the microphone and VPN, which are read only while the panel is showing). So a tap on a tile counts only when the tile pressed and the tile under the release are the same.
- With it on, unavailable tiles also show, dimmed. The two-line layout has "Unavailable" under the name, and the icon layout has the name as it is, dimmed. Pressing does nothing.
- The conditions of "When they show" above, and what the user has hidden, hide the tile regardless of this setting. The screen shader tile stays even with no shader applied, because it is the way to choose a preset.
- An open detail does not close when its tile becomes unavailable. Only the switch in the header disappears.
- The torch is looked for once at startup. Whether to look for a device plugged in later is not decided ([Open questions](open-questions.en.md)).

### While turning on and off

Radios take time to turn on and off. The aim is for the user to wait instead of impatiently pressing again.

- A Wi-Fi, Bluetooth or hotspot tile takes the color of where it is going as soon as it is pressed, and a short arc turns on the tile (a spinning ring) until the radio gets there. The lower line is "Turning on…" or "Turning off…".
- Meanwhile the tile and the detail's switch do not accept another press. Reading the old state does not make the tile bounce back.
- The end is decided by the service, not by time. For Bluetooth it is when BlueZ answers the power setting; for Wi-Fi it is when the wireless device leaves the unavailable state on turning on and reaches it on turning off. The time it takes differs from machine to machine. The 20-second limit is only a safety net.
- If the limit passes or the service refuses, the tile returns to the real state and a notification says "Could not turn it on" or "Could not turn it off".
- With Wi-Fi the ring keeps turning after it is on, while a known network is looked for and connected. The lower line goes "Looking…" → "Connecting" → the network's name. During this time it can be pressed again to turn it off. If a connection does not start soon after a fresh search, it is taken that there is no network to connect to and it ends.

### Particulars of tiles

- **On-screen keyboard**: a press raises and lowers the keyboard now. The panel stays as it is, and the keyboard remains when the panel goes back in. When it appears by itself is chosen in the detail. A tile named on-screen keyboard is easiest to understand if pressing it brings up the keyboard.
- **Airplane mode**: on means every radio device is soft blocked. A press blocks or unblocks them all. NetworkManager and BlueZ follow, so the Wi-Fi and Bluetooth tiles turn off with it. There is no memory that keeps only Bluetooth on.
- **Microphone**: the same way as the microphone key (muting the default input). On means the microphone is live.
- **Screen recording**: on while recording, and the lower line is the elapsed time ("Recording · 0:12"). Pressing again stops it, and when it ends a notification gives the file name. The file and format are in [Screen capture and color picker](capture.en.md).
- **Screen shader**: like the emergency key (Ctrl+Alt+Shift+Esc), it sets the shader aside or applies it again. The tile shows the state, so no OSD appears. If the shader has not compiled, it is dimmed.
- **Hotspot**: if Wi-Fi is connected, it is disconnected. Whether the device can do both at once is not checked.
- **Dim unfocused**: on means that both the highlight (`focus.highlight`) and the dimming (`focus.dim`) are on. With the highlight off, the dimming is not drawn either. Turning it off turns off only the dimming, and turning it on turns on both.
- **Tiles that power saver overrides**: the tile of a setting whose value power saver overrides (resource monitor, reduce motion) shows on by the value written in the file, and while it is overridden the lower line is "Power Saver". A press toggles the file's value, and what is shown follows when power saver ends. How the vibration tile shows an overridden value is not decided ([Open questions](open-questions.en.md)).

### Pages of tiles

With `control_center.pages` (off by default) on, when the tiles exceed `control_center.page_rows` rows, only the tile area becomes horizontal pages. The default spreads them all out and scrolls vertically: some machines have no touch display, and unless it is a small phone screen vertical scrolling is better.

- The tile list decides the order, so that the first page is what is used often. With several pages the tile area's height is the same on every page, and one dot per page is placed below it.
- A finger pushed sideways on the tile area flips pages (the pages of [Common interaction](interaction.en.md)). Pressing a dot goes to that page.
- The wheel flips one page per notch when the content does not overflow vertically. When it overflows, the wheel scrolls vertically.
- When the panel closes, it returns to the first page. On coming back from the power menu or a detail, it is the page it was on.
- A finger that started on a slider belongs to the slider, and there are no pages inside a detail.

### On overflow

If the panel does not fit on the screen, the content below the header row (sliders, tiles, media) scrolls inside the panel. The rule by which the panel and the content share a vertical drag is the same as for the notification list ([Common interaction](interaction.en.md)).

## Detail

Long pressing a tile or pressing the › of a slider row turns the inside of the panel into its detail. It is like going one level into the settings of a mobile OS.

- **Entering**: the content below the header row is pushed out to the left and the detail comes in from the right. The panel's height moves between the heights of the two contents.
- **Leaving**: the ‹ in the header, dragging to the right, Esc (one level back, in [Common interaction](interaction.en.md)).
- When the panel goes back in, the detail is forgotten. The next time it opens, it is the tiles.
- Pressing a picture in the top bar with the mouse opens the panel straight on that detail ([Top bar](top-bar.en.md)).

### A detail is the quick settings of its subject

A detail is not a screen attached to one tile but a small page gathering the settings of that subject that are changed often. The title is the subject's name (Display, not brightness).

- From the top: a slider (if there is one), on/off rows, step rows, choice rows, a list (networks, devices, audio devices), and "More in Settings" at the very bottom.
- It does not replace the settings app. Things that are set once and left (schedules, layout, per-device things) are not included.
- The header has ‹, the title, and, for a subject that turns on and off, a switch. The switch is the same as pressing the tile.

| Kind of row | Shape |
| --- | --- |
| On/off row | A name and a lower line. A press toggles it, and a row that is on has a check and the on background. For something unavailable there is no row |
| Step row | A name, and `−` value `+` on the right. One step per press, and at an end the button on that side is dimmed. If the switch it belongs to is off, the row is dimmed |
| Choice row | A check on one among several |
| List row | A picture on the left, a name, and the state below it |

- Steps are coarser than in the settings app. This is a place reached with a few presses. A press at a value that is not a multiple of the step goes to the nearest step on that side.

| Detail | Opened from | Rows |
| --- | --- | --- |
| Display | The › of the brightness row | Brightness slider · keyboard backlight slider (if there is one) · automatic brightness · scale · text size · dark style · night light · color temperature · white point · white level |
| Sound | The › of the volume row, the microphone tile, the sound picture in the top bar | Volume slider · key sounds · output device · microphone and input device |
| Power | The power mode tile, the battery in the top bar | Power mode profiles · charge limit · screen off |
| On-screen keyboard | The keyboard tile | The three choices for showing automatically · key sounds · key vibration · key preview |
| Vibration | The vibration tile | Vibration strength · key vibration · key vibration strength |
| White point | The white point tile | Five levels of white level |
| Screen shader | The screen shader tile | Saved presets |
| Motion | The reduce motion tile | Full · Reduced · No motion |
| Keep awake | The keep awake tile | Apps keeping the screen on · apps holding only sleep off (below) |
| Wi-Fi, Bluetooth, hotspot, VPN | Their tiles | Below |

- The Keep awake detail names what keeps the device awake now besides the switch, and why: windows and apps keeping the screen on, apps and logind's `idle` locks holding only sleep off, and a running timer. The reason is the program's own text (for a window, its title), so control characters are dropped and it is cut to one line. Up to eight are named in each group, and the rest are only counted. Pressing one does not release it: that is done in the app that holds it.
- The Display and Sound details have their own slider right under the header. The level can be changed while choosing things inside, without going back.
- Grayscale and invert colors are not in the Display detail. They have tiles, and the detail would become longer than the screen.
- The Power detail opens even without power-profiles-daemon (only the profile rows are missing).
- When the text size changes, the panel's rows follow that size at once.

### After pressing a row

- Until the work finishes, the row's lower line is "Connecting" ("Disconnecting" when disconnecting). If the command is refused straight away, it clears at once.
- A failure is announced with a notification. It says what did not work, and its "Open in Settings" button opens that page. This notification appears during do not disturb too ([Notification center](notifications.en.md)).
- A connection given up by pressing another network or turning Wi-Fi off is not announced as a failure.
- A refusal of something a tile or the power menu asked for (airplane mode, power saver, charge limit, VPN, microphone, default device, power off) is announced too. For power off, with the name of the app that is blocking it.
- Data is read only while the detail is showing.

### Scale

- It is the scale of the display the panel is open on. In steps of 0.25, from 1 to 3. Below 1 belongs to a desktop used with a mouse, so it stays in the settings app, which goes through a 15-second confirmation. Here a step is small and the panel fits on the screen even at 3×, so there is no confirmation.
- It is not applied on every press. It is applied once, 0.6 seconds after the last press (at once if the panel closes). When a scale is applied, the panel's size changes and the row moves under the finger: this keeps the row from running away over several steps, and keeps every app from redrawing at each step.
- The value is the scale now applied. For a built-in panel it is written to the file even when it equals the default: if it is not written, it returns to the value chosen from the panel's density.

### Keyboard backlight

- It is changed with the "Keyboard" slider of the Display detail and on the Keyboard page of the settings app. Both show it only while there is a keyboard backlight (the kernel's `kbd_backlight` LED). It appears when a detachable keyboard is attached and goes away when it is detached.
- The slider moves from one step of the device to the next. With steps 0 to 3 there are four places it stops at.
- A value changed with the keyboard's own backlight key is followed within 1 to 2 seconds. While either place is showing, it is read every second, but not while the screen is off or locked. Reading may mean asking the keyboard itself, so it is not done on the compositor's main thread.
- The value is not written to the file. What it is after attaching again or starting up is decided by the keyboard and the system.

### Power mode

- Each profile that power-profiles-daemon has is one row: power saver, balanced, performance (those the device lacks are absent). The current one has a check, and a press switches to that profile.
- The power saver row does the same thing as the power saver tile (the shell's savings turn on with it, [Power](power.en.md)).
- What is chosen here is done by hand. If profiles are set for plugging in and unplugging the charger (`power.profile_ac`, `power.profile_battery`), it lasts until then.

### White point, vibration, screen shader, motion

- **White point**: five rows, 90, 80, 70, 60 and 50 %, with a check on the current value. A press uses that value and turns it on. Other values are set in the settings app ([Screen color and ease of viewing](color.en.md)).
- **Vibration**: Soft, Medium and Strong for the vibration strength and the key vibration strength. On a device without a motor the tile is an unavailable tile.
- **Screen shader**: one row per preset saved by the settings app. The preset equal to the current value gets a check. A press applies that preset and also turns a shader that was set aside back on: what was chosen is meant to be seen ([Screen shaders](shaders.en.md)).
- **Motion**: the three values of `appearance.motion`. A press uses it.

### Wi-Fi

- **List**: one row per name (SSID), by that name's strongest access point. The connected one is at the top, then saved ones, then by signal. Hidden networks without a name are left out. The picture is the same fan as in the top bar, with a padlock added if there is security. The lower line is one of "Connected", "Connecting", "Saved", "Secured", "Open".
- While it is showing, networks are scanned again. If it is still empty after the scan ends, it is "No networks around". If Wi-Fi is off, it is "Wi-Fi is off".
- **On press**: a connected network does nothing. A saved network or an open network connects at once. A new network that needs a password brings up the connection card. Enterprise (802.1X) networks cannot be connected yet ([Open questions](open-questions.en.md)).
- "Join another network…" at the end of the list brings up the same card for a hidden network that does not announce its name.

#### Connection card

The password is taken with a card that appears over the panel. If a field were unfolded inside the panel, a finger pressing outside the panel (the on-screen keyboard) would close the panel, and input would be impossible with touch alone.

- **Position**: it appears in the middle of the space from below the top bar to above the on-screen keyboard, and moves along as the keyboard rises and falls. What is behind it is darkened. If the space is lower than the card, it is placed so that the field being typed in is inside.
- **Header**: "Cancel" on the left, the network's name in the center, "Join" on the right. If something is missing (the password's length is not right), "Join" is dimmed.
- **Visible network**: the security kind and a password field.
- **Hidden network**: a name field, buttons for choosing the security (None · WPA2 · WPA3 · WEP, WPA2 at first), and a password field if needed.
- The password field shows dots and does not compose. Pressing the eye at the end of the field shows the typed characters. The card starts with the Latin layout, and when the card goes away the previous layout returns.
- **Fingers**: while the card is up, fingers on that display belong to the card, and only fingers on the on-screen keyboard go to the keyboard. Pressing a field types into that field and calls the keyboard. Pressing outside the card dismisses it only when nothing has been typed: so that a stray finger does not lose what was typed.
- **Keys**: Enter goes to the next field, or joins when all are filled. Tab moves between fields. Esc closes only the card.
- The card goes away together with the panel going back in, the lock, Wi-Fi turning off, or the network disappearing from the list.

### Hotspot

- **The card that asks before turning on**: the same card as the connection card. "Hotspot" in the center, "Cancel" on the left, "Turn On" on the right.
  - If Wi-Fi is connected, it shows the single line "Turning the hotspot on disconnects Wi-Fi".
  - The first time it is turned on, there are also a name field and a password field. The name is filled in with the host name and the password with 12 random characters (leaving out the confusable 0, O, 1, l and I), and the password is visible. The keyboard is not raised until a field is pressed: "Turn On" is often pressed as it is.
  - The name has to be 1 to 32 bytes, and the password a valid WPA2 one. Otherwise "Turn On" is dimmed.
  - If there is nothing to ask (a saved hotspot exists and Wi-Fi is not connected), it turns on at once without asking.
  - Cancel, Esc and pressing outside the card change nothing.
- While it is turning on, a ring turns as on the Wi-Fi tile. A failure is announced with a notification.
- **Detail**: if nothing is saved, it is the single line "Not made yet. Its name and password are set when it is first turned on". If there is, it has
  - a "Name" row and a "Password" row (as dots; a press shows it and another press hides it. It is hidden when the detail is opened again),
  - a QR code for joining with a phone's camera. Regardless of the look it is black cells on a white background: a camera has to read it,
  - "Change the name and password…": the same card, holding the current values. On saving, if the hotspot is on it restarts at once under the new name. If it stayed on the old values, the QR in the detail would be wrong.
- If the password is not disclosed (permissions), that is stated and there is no QR.
- The password exists only in NetworkManager's connection. It does not appear in logs.

### Bluetooth

- **List**: "My devices" (paired devices: connected ones first, then by name) and "Nearby" (devices that are not paired and have a name: by signal). The lower line is "Connected" (with " · 80%" if it reports its battery), "Not connected" or "Connecting".
- The adapter scans for nearby devices only while the detail is showing.
- **On press**: a connected device is disconnected, and any other is connected. A nearby device is paired, set as trusted, and then connected.
- The shell does not ask for a PIN or passkey, so a device that asks for one cannot be paired here. For such a device the failure is announced and it is paired in the settings app. Devices that just work, such as earphones, speakers and mice, are what this place is for.

### Sound

- Lists of "Output" and "Input" devices. The default device has a check, and a press makes that device the default.

### VPN

- The VPN and WireGuard connections saved in NetworkManager are one row each, in order of name. A connected one is an on row.
- Pressing a row connects it if it is disconnected and disconnects it if it is connected. The header's switch is the same as the tile: on connects the last one used, and off disconnects all.
- While connecting, that row and the tile say "Connecting". A connection that has to ask for a password cannot come up, because the shell has no secret agent, and this is announced with a notification.
- The settings app has no VPN page, so there is no "More in Settings". Where connections are created and edited is not decided ([Open questions](open-questions.en.md)).
- Saved connections are read only while the panel is showing. So the tile appears after the panel opens. Whether a VPN is connected is always read, so the VPN mark in the top bar is shown regardless of the panel.

## Power menu

| Item | Letter | Press |
| --- | --- | --- |
| Lock | L | Press |
| Sleep | S | Press |
| Log out | X | Long press |
| Restart | R | Long press |
| Power off | P | Long press |
| Cancel | Esc | Press |

- The three that cannot be undone need a long press. The buttons are wide, so the inside of the button fills up from the left, and when it is full the action runs with a haptic ([Common interaction](interaction.en.md)). Each of these buttons is labeled "Hold".
- From the keyboard, Mod+Esc opens this menu and the letters do it ([Power](power.en.md)).
