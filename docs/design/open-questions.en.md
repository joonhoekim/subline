# Open questions

[← Design](../design.en.md)

This collects what is not decided yet. Until it is decided, the "Now" written here is the behavior, and agents do not decide these on their own. Each item states what is being decided, the current behavior, when to revisit, and what is known. Once decided, it moves to the document of its topic and is removed from here. Things to do and ideas are in the [Roadmap](roadmap.en.md).

## Input

### Whether the compositor repeats keys

- **Now**: Key repeat in apps is done by the client. If the compositor cannot read input for more than 0.5 seconds between a press and its release (heavy load), the app sees the key as held and repeats it.
- **When to revisit**: When keys repeating under load becomes annoying again.
- **What is known**: If `repeat_info` announces a rate of 0 and the compositor repeats by event time, it is correct regardless of load. The cost is relying on `repeated` of `wl_keyboard` v10, and having to send repeated presses without a release to lower versions. The repeat of the shell's text fields should also be measured by event time, not by when it was processed.
- **Document**: [Keyboard and shortcuts](keys.en.md)

### Typing composed languages in apps without text-input

- **Now**: Keys are synthesized and sent to such apps (some terminals, XWayland apps, Chromium and Electron started without an input method), so the on-screen keyboard shows only what the layout of the language now can type, and languages that compose, such as Korean and Japanese, cannot be used.
- **When to revisit**: When such languages have to be typed often in such apps.
- **What is known**: A synthesized key is the layout's letter. If an external input method (fcitx5) is attached, it composes.
- **Document**: [On-screen keyboard](osk.en.md)

### Inserting the Space that ends a word together with it

- **Now**: The composed word is inserted as text and the Space after it is sent as a key. They are sent in order, but GTK, Qt and Firefox insert text at once and queue keys, so in what is typed while the app stalls the word overtakes the Space (`안녕 하세` becomes `안녕하세  `).
- **When to revisit**: When spaces out of place in busy apps come up often.
- **What is known**: Inserting the Space as text too keeps the order, but the app then sees no Space key, which changes apps that use it as a shortcut or to complete a word.
- **Document**: [Languages and typing](languages.en.md)

### The Dubeolsik jamo arrangement of the split on-screen keyboard

- **Now**: Consonants go to the left half and vowels to the right half, and a row with room also puts the consonant in the middle (ㅎ, ㅍ) on the right.
- **When to revisit**: When typing Hangul for a long time on the landscape split keyboard shows uncomfortable positions.
- **Document**: [On-screen keyboard](osk.en.md)

### The scope of on-screen keyboard skins

- **Now**: The letters of the keyboard use the shell font (the monospace font in the monospace look), and the skin decides the shape of the keys.
- **When to revisit**: When a different font is wanted for the keyboard only, or when keys that follow the parts of the look (`style = "look"`) are needed.
- **What is known**: A font for the keyboard alone is not discarded, it is a candidate.
- **Document**: [On-screen keyboard](osk.en.md)

### An ink tail drawn by the compositor

- **Now**: Not done. Only up to the last point the app drew is visible.
- **When to revisit**: When pen latency no longer shrinks through optimization on the app side.
- **What is known**: The compositor would connect the app's last point to the latest pen position, and that needs a protocol to exchange with the app.
- **Document**: [Input ownership](input.en.md)

### Drawing with a pen on the input pad

- **Now**: The input pad is only a keyboard and a touchpad.
- **When to revisit**: When the input pad comes to be used together with a pen. Then see whether part of the pad becomes a drawing pad.
- **Document**: [Input pad](input-pad.en.md)

### A setting that turns off only gesture ticks

- **Now**: There are two: `haptics.enabled` (everything) and `haptics.keys` (keys only).
- **When to revisit**: When a user appears who wants to keep key vibration and is bothered only by gesture ticks.
- **Document**: [Gestures](gestures.en.md)

### Vibration settings on devices without a motor

- **Now**: The vibration group of the settings app is shown as it is even without a motor. The IPC state does not say whether there is a motor either.
- **When to revisit**: When that group is reported to be confusing on a device without a motor. Then decide whether to hide it or show a notice.
- **What is known**: Hiding it depending on the device requires adding the presence of a motor to the IPC state.
- **Document**: [Gestures](gestures.en.md), [Settings app](settings-app.en.md)

### How panels and the keyboard appear when bound to another edge

- **Now**: The notification center, the control center and the on-screen keyboard come out from their original side (top, bottom) no matter which edge zone they are bound to.
- **When to revisit**: When a panel or the keyboard is actually bound to another edge and used that way.
- **What is known**: Recognition already works from any edge. A panel is as tall as its content, so to come out from the side, the panel's position and the axis it is revealed along must match the edge. The keyboard attaches to the bottom and makes windows give way, so only the animation of sliding in from the side can change. The drawer already comes out from the edge it is bound to, so the same method can be followed.
- **Document**: [Gestures](gestures.en.md), [Drawer](drawer.en.md)

### A screen for choosing a window from an edge

- **Now**: Binding window switching (`cycle-windows`) to an edge zone only goes to the next window per swipe.
- **When to revisit**: When switching windows from an edge is frequent enough that one next window is not enough.
- **Document**: [Gestures](gestures.en.md), [Keyboard and shortcuts](keys.en.md)

### The default arrangement of edge zones

- **Now**: On the left and right edges, only the lower right zone (on-screen keyboard) belongs to the shell, and the rest belong to the app. The top and the bottom belong to the shell.
- **When to revisit**: After using the proposed arrangement in one's own config for a few days.
- **What is known**: The proposed arrangement is fullscreen, notes and terminal on the left, browser, files and keyboard on the right, and overview, home and window switching at the bottom. All of it can be written with today's `[edges]` values. Making it the default means the side edges no longer belong to the app by default, and the edge steps of the tour and the device check change with it.
- **Document**: [Gestures](gestures.en.md)

## Windows

### The places of apps that have not come back during arrangement restore

- **Now**: Restore starts the apps again without tiles and puts the windows that come back at their saved places. Meanwhile those places are empty or taken by neighbors.
- **When to revisit**: When the look of windows coming back after login feels messy.
- **What is known**: Launch tiles without a window (icon cards) are already used by apps opened from home and by the terminal action. When restore starts, a tile with that app's card can be made for each saved place, and the returning window put into it. To look at first: whether the rule today's restore uses to match windows to places still works when one app has several windows, and when to remove the tile of an app that does not come back.
- **Document**: [Grid and cells](grid.en.md), [Home](home.en.md)

### What to add to tile gaps

- **Now**: The gap between tiles and the gap at the edges are one value each, and the same mm on every display. Window corners are square.
- **When to revisit**: When only one side of the screen has to be left empty (an outside bar, a camera hole), or when square corners become annoying while gaps are in use.
- **What is known**: The area cleared by the top bar and layer surfaces is already taken out of the work area. Per-side gaps only need values added to `Gaps` of the layout. Cutting window corners round needs a GLES-only shader element on client surfaces, and a separate path for drawing with pixman.
- **Document**: [Grid and cells](grid.en.md#gaps)

### The drawer's row for apps that draw a header bar

- **Now**: For apps that draw their own header bar (GTK, libadwaita), the app's header bar comes as one more row below the drawer's row.
- **When to revisit**: When the drawer's row above the header bar becomes annoying on the device. First put the file manager and Rnote into the drawer and use them.
- **What is known**: There are two candidates. A thin row only needs its height reduced, but the buttons become low and hard to press with a finger. Placing only the buttons over the header bar gives the vertical space back, but can cover the app's header bar buttons, loses the title, and requires knowing which apps draw a header bar (windows that chose the client side in xdg-decoration).
- **Document**: [Drawer](drawer.en.md)

## Shell screens

### A force-quit gesture in the overview

- **Now**: The overview only makes close requests (✕, close all windows of a cell). There is no gesture that kills an app that does not answer.
- **When to revisit**: When a frozen app has to be ended from the shell.
- **What is known**: Throwing a tile upward overlaps with vertical dragging, so it is not used for closing either.
- **Document**: [Overview](overview.en.md)

### Home widgets and empty cells that differ per cell

- **Now**: The widget place of home holds only the clock and the date, and the content of empty cells (`empty.content`) is one for all cells.
- **When to revisit**: When widgets other than the clock and date are wanted, or a different cover or home per cell.
- **What is known**: Attaching an external widget app through layer-shell is also a candidate. It is the same branch as the script items and part widgets of [Widgets made by the user](roadmap.en.md).
- **Document**: [Home](home.en.md)

### More status marks for the top bar

- **Now**: Screen color (grayscale, inversion, white point, night light) and performance mode are not shown in the top bar.
- **When to revisit**: When forgetting that something was left on has caused trouble, or when there is room left on the right of the top bar.
- **What is known**: The criterion for choosing is "something that causes trouble if you forget it is on, or that tells why the screen looks like this". Putting up all four screen colors is a lot. One mark is one name in `top_bar.marks` and one picture, and what has a tile shares the tile's picture.
- **Document**: [Top bar](top-bar.en.md)

### Weather in the notification center

- **Now**: None.
- **When to revisit**: When it is decided to use location and an outside service.
- **What is known**: Weather needs an outside service and a location. The shell does not use location now (night light does not determine dusk by location either).
- **Document**: [Notification center](notifications.en.md)

### Focus mode and a time limit for do not disturb

- **Now**: Do not disturb is only on and off and has no time limit ("for 1 hour", "until tomorrow morning"). The timer and do not disturb are separate.
- **When to revisit**: When do not disturb is often turned on and forgotten, or when the focus timer comes to be actually used.
- **What is known**: The time limit can use the same time code as hold off lock and keep awake. Focus mode means tying the timer tab and do not disturb together, so it is worth looking at together with the time limit.
- **Document**: [Notification center](notifications.en.md), [control center](control-center.en.md)

### What remains of the tray

- **Now**: There is no XEmbed tray, tooltip body, overlay icon, or pictures and shortcut labels in menu rows. Only one menu is read at a time, and when another watcher has the name, the shell does not become its host.
- **When to revisit**: When an app in use is inconvenient without them.
- **What is known**: For XEmbed, the session can start a bridge such as snixembed.
- **Document**: [Notification center](notifications.en.md)

### The vibration tile during power saver

- **Now**: While power saver is turning vibration off, the vibration tile shows the overridden value, and pressing it writes "on" to the file but what is shown stays the same.
- **When to revisit**: When pressing the vibration tile during power saver causes confusion.
- **What is known**: The resource monitor tile and the reduce motion tile show the value of the file and write "power saver" on the lower line. It can be matched to the same rule.
- **Document**: [control center](control-center.en.md)

### Finding the torch device again

- **Now**: Once at startup, it looks for the first LED with the `torch` or `flash` function (the camera's privacy LED is not used). Devices that only have V4L2 flash controls cannot be used.
- **When to revisit**: When a device is met where the LED appears after startup.
- **What is known**: Finding it again means watching udev's `leds`.
- **Document**: [control center](control-center.en.md)

### When to ask again for the secret of a saved network

- **Now**: The shell is not a NetworkManager secret agent. The password of a new network is asked once when the connection is created, and saved. When a saved secret no longer matches (the password changed), or for a VPN that has to ask for a password, the connection does not come up and a notification says so.
- **When to revisit**: When a network whose password changed, or a VPN that asks, has to be connected from the shell.
- **Document**: [control center](control-center.en.md)

### Where VPNs are created and edited

- **Now**: The control center only connects and disconnects VPNs saved in NetworkManager. The settings app has no VPN page.
- **When to revisit**: When a VPN has to be created inside the shell.
- **What is known**: A VPN that asks for a password is only usable together with the secret agent above.
- **Document**: [control center](control-center.en.md), [Settings app](settings-app.en.md)

### Enterprise (802.1X) Wi-Fi

- **Now**: It cannot connect, and says it is not supported.
- **When to revisit**: When there is such a network to try connecting to.
- **What is known**: PEAP/MSCHAPv2 (user name and password) can be added, but to avoid creating connections that do not verify the server certificate, there has to be a screen for choosing a certificate.
- **Document**: [control center](control-center.en.md)

## Screen

### Whether to remove the late latch setting

- **Now**: Late latch is the behavior on every device, and the setting `display.late_latch` (on by default), kept for comparison, remains.
- **When to revisit**: When on and off have been compared on the device (the same stroke, the overview and cell switching, the missed frames of `perf status`) and the on side has no problem. Then this setting is removed.
- **What is known**: Removing it means deleting one setting, the off branch, the row in the settings app, and its test.
- **Document**: [Frames](frames.en.md)

### Whether to turn on late frame callbacks by default

- **Now**: `display.late_frame_callbacks` is off by default.
- **When to revisit**: After turning it on on the device and using video and the pen, or after fixing the two things below.
- **What is known**: For a window that draws only by following callbacks (video), the time its content sits stale drops by about half a period. A pen app that draws on every sample gets slightly worse because a commit that arrives late misses one frame. To fix first: keep a frame that is late because of a delayed callback from widening the margin, and take commits without a buffer (ones that only request a callback) out of the time the window used. After that, measure the video and pen scenarios again with `tools/bench.sh --with display.late_frame_callbacks=true`.
- **Document**: [Frames](frames.en.md)

### Whether to turn on variable refresh rate by default

- **Now**: `display.vrr` is off by default.
- **When to revisit**: After comparing mpv video and the numbers of `perf status` (ratio of slow frames, missed frames) with it on and off.
- **What is known**: On the panel of the Surface Pro 9, a still screen, scrolling and the overview were as smooth as at the fixed refresh rate with it on, and there was no flinger. The candidate is on by default only on that device, but a setting has one default, so either a place for per-device defaults has to be made or it has to be written in that device's config file.
- **Document**: [Frames](frames.en.md)

### Whether to turn on pen variable refresh rate by default

- **Now**: `display.vrr_pen` is off by default.
- **When to revisit**: After seeing that there is no flinger while drawing.
- **What is known**: It is variable only while the pen is near and briefly after it leaves, so the panel goes back and forth between fixed and variable between strokes. What to look at is the brightness flinger at those moments (dark screen, low brightness). headless and vkms have no variable refresh rate, so it can only be seen on the device. If `display.vrr` becomes on by default, this setting loses its meaning.
- **Document**: [Frames](frames.en.md)

### Who decides the orientation of auto-rotation

- **Now**: The orientation name decided by iio-sensor-proxy (which side is up) is taken as it is.
- **When to revisit**: When rotation is late, or turning wrongly when laid flat becomes annoying.
- **What is known**: Reading the acceleration (or fused gravity) vector directly lets the shell decide the threshold, the flat angle and the response time. Before that, there has to be a way to grant permission to read the sensor node.
- **Document**: [Multiple displays](multi-display.en.md)

### A backlight curve matched to the eye

- **Now**: The relation between the shell's brightness ratio and the backlight value is linear. The lower limit (1%) is fixed as a linear ratio of raw.
- **When to revisit**: When the steps at low brightness feel coarse. First go up and down between 1% and 10% with the keys in a dark room.
- **What is known**: With `raw = floor + (max − floor) · p^γ` (γ 2.2, the form GNOME and KDE use), the lower steps are even. The code is small, but the same slider position becomes darker, the lux curve of auto brightness and the dim ratio have to be matched again, and backlights that the kernel already matches to the eye (`scale` = `non-linear`) have to be excluded. The lower limit is fixed linearly, so adding the curve does not make it darker. If only the steps are coarse, shrinking the key's step at the low end instead of a curve is another way.
- **Document**: [Screen color and ease of viewing](color.en.md)

### Whether to clear DEGAMMA_LUT when there is no curve

- **Now**: When there is no white point curve, `DEGAMMA_LUT` is cleared (blob 0).
- **When to revisit**: When a driver is met where the screen flingers between cleared and set. Then a straight LUT is kept instead.
- **What is known**: The CTM is, for the same reason on msm, not cleared but kept as the identity matrix. On the Surface Pro 9 (i915), the flinger and the commit time of `DEGAMMA_LUT` have not been looked at yet.
- **Document**: [Screen color and ease of viewing](color.en.md)

## Power

### Whether to postpone idle sleep while busy

- **Now**: Idle sleep looks only at input and at the inhibitors programs take themselves (idle-inhibit, the portal's Inhibit, logind's `idle`). Even while a long build that takes none is running, the device sleeps if it is not touched. The ways to prevent it in advance are the keep awake tile of the control center and running the build under `systemd-inhibit --what=idle`.
- **When to revisit**: When falling asleep while work was running has caused trouble.
- **What is known**: The candidate is postponing while PSI or dirty pages (`Dirty`) are over a threshold. The threshold and the name of the setting have to be decided.
- **Document**: [Power](power.en.md)

## Outside

### What remains of the portal

- **Now**: It does not show whether the screen is being shared. A global shortcut an app asked for is given without asking if it is free, and if it is blocked it is recorded without a key. App shortcuts can be seen and deleted in the settings app, but not newly set or changed. `logout` and `user-switch` inhibitors are only recorded.
- **When to revisit**: When the screen gets shared without knowing it is being shared, or when keys apps asked for are often blocked and left without a shortcut.
- **What is known**: The sharing mark can use the same place as the remote mark (the right-hand group of the top bar), and a way to stop it can be put there with it. Logout in the power menu does not ask now, so using the `logout` inhibitor needs a prompt first.
- **Document**: [Portal](portal.en.md)

### Whether subline takes over the portal's PickColor

- **Now**: The color picking button inside apps (GIMP, Inkscape, GNOME apps) is done by xdg-desktop-portal-wlr with `slurp -p` and grim.
- **When to revisit**: When the shell's magnifier is wanted for color picking in apps.
- **What is known**: The portal chooses a backend per interface, so PickColor alone cannot be taken, and the whole Screenshot interface has to move to subline's portal backend. The shell's picker and capture mode already exist, so the work is connecting the two methods to them (capture mode if `interactive`, otherwise that display directly).
- **Document**: [Screen capture and color picker](capture.en.md), [Portal](portal.en.md)

### What remains of video capture and the capture shader

- **Now**: Recording is left to `wf-recorder` and captured on the CPU. Only one display or a rectangle inside it is recorded, and the region does not cross displays. The screen shader goes only into the shell's shots (`capture.shader`), and not into window shots, recordings, or screen captures by other programs (grim, the portal).
- **When to revisit**: When recording stutters on a tablet (hardware encoder first), or when a region spanning two screens is to be captured.
- **What is known**: A hardware encoder is an argument of `wf-recorder` (`-c <encoder>`, and `-d <render node>` for VAAPI) plus one setting, so it is the cheapest. First look at that device's ffmpeg encoders (`vaapi`, `v4l2m2m`), run it by hand and measure whether it keeps up with the frames. Recording all displays and recording that follows a window cannot be done by `wf-recorder`, so a recorder in which the compositor hands frames directly to the encoder has to be built, and that is the largest.
- **Document**: [Screen capture and color picker](capture.en.md)

### What comes next for remote access

- **Now**: A virtual pointer and a virtual keyboard are accepted (servers such as wayvnc), and during that time a remote mark appears in the top bar. While a session logged in from another machine (SSH) is there, an SSH mark appears, and pressing it shows the logins in a read-only menu.
- **When to revisit**: When wayvnc has actually been used and what is missing shows. When an unknown SSH login should be cut off right on the device.
- **What is known**: The first candidate is pressing the mark to see that client and disconnect it. The client that has the mark and the virtual pointer is already known, so it is the smallest. The RemoteDesktop portal and libei are for remote apps that use the portal (RustDesk, KRdp), and need a new portal backend of subline and an EIS server. A session without a screen is a session that starts on a virtual display. An SSH login can be ended with logind's `TerminateSession`. Ending another user's session needs polkit's permission (`org.freedesktop.login1.manage`), so a card that asks for authentication comes first, and since a wrong press cannot be undone it goes through a confirmation rather than sitting right on the menu's row.
- **Document**: [Remote access](remote.en.md)

### The edge dwell setting of drag and drop

- **Now**: `dnd.edge_dwell` (switching cells by letting a drag dwell at the edge of the display) is off by default. The ways to move a window to another cell are long-press dragging in the overview and the keys.
- **When to revisit**: When settings are cleaned up.
- **What is known**: When on, it triggers wrongly at window edges (scrollbars, tab rows) or at display borders. Removing it deletes one setting, its code and its test.
- **Document**: [Drag and drop](dnd.en.md)

## Tools

### What more to fold into the collapsed "Advanced" of the settings app

- **Now**: Only some of the values that tune the feel are in the collapsed row.
- **When to revisit**: After the feel values are tuned. Then pick the values that will not be touched again (such as the mm of edges and the long press time) and fold them at once.
- **What is known**: Folding is nothing more than adding the key to the list of folded keys. While values are being tuned, having them expanded takes less effort.
- **Document**: [Settings app](settings-app.en.md)

### What remains of printers

- **Now**: Printers are found only over the network (`ippfind`). There is no place to change the driver after adding, and options (paper size, duplex, color) are set in the app's print dialog.
- **When to revisit**: When a USB printer is attached, or when the same options are chosen again and again in each app.
- **What is known**: The device list of CUPS (`lpinfo`) asks for administrator authentication.
- **Document**: [Printers](printers.en.md)

### Whether to rewrite the performance baseline

- **Now**: The baseline of the Surface Pro 9 is left as it is. Changes are judged with `tools/bench.sh --against <revision>`.
- **When to revisit**: When the device gives the same CPU time running the same scenario repeatedly.
- **What is known**: That device goes back and forth between a fast state and a slow state even with the same build, and the baseline is a value between them. Rewriting it in the slow state hides later regressions. First record the frequency and idle state of the cores bench pins to while measuring, to tell the two states apart, then `tools/bench.sh --update` in the fast state.
- **Document**: [Testing and verification](../testing.en.md)

### Whether to test as far as the accelerometer provider

- **Now**: The boundary of the tests is the orientation name subline receives from iio-sensor-proxy. The proxy and the sensor are not tested.
- **When to revisit**: When rotation goes wrong on the device but subline's side, after receiving the orientation name, has no problem.
- **What is known**: The accelerometer of the reference device comes through a sensor hub, not IIO. `iio_simple_dummy` has one axis, so it does not fall under the proxy's rules. The candidate is feeding a uinput accelerometer (`INPUT_PROP_ACCELEROMETER`) to a proxy in a separate system bus and mount namespace. If the system proxy sees the fake, the screen in use can rotate.
- **Document**: [Testing and verification](../testing.en.md#what-cannot-be-checked-yet)

### Whether to test a real PAM login

- **Now**: headless does not call PAM (`SUBLINE_TEST_PASSWORD`). The path from the greeter to the session is checked by hand on the device.
- **When to revisit**: When the greeter → greetd → session path is changed.
- **What is known**: With a test user, the injector can type its password into the greeter and the path can be seen to the end. The test user is created by the administrator of the device.
- **Document**: [Lock and login screen](lock.en.md)
