# Screen color and ease of viewing

[← Design](../design.en.md)

This covers night light, reduce white point, the color filters (grayscale, inversion), the brightness floor and auto brightness, text and cursor size, and reducing or turning off motion. What changes does not jump: color changes over a few seconds, and brightness follows slowly while the user is not touching it.

## The color transform

A color shown on the screen passes through four steps in order: inversion → white point → grayscale → night light. As a formula it is `c' = N · G · W(inv(c))`.

| Step | What |
| --- | --- |
| Inversion `inv` | `1 − c`. It has an added term, so a matrix cannot do it |
| White point `W` | A curve applied to each channel ([below](#reduce-white-point)) |
| Grayscale `G` | A matrix that turns every channel into luma (Rec. 709: 0.2126 R + 0.7152 G + 0.0722 B) |
| Night light `N` | A diagonal matrix of the color temperature turned into RGB gains. 6500 K is gain 1, and the lower it is the more blue and green are reduced. The gains are the approximation of the black-body color (Tanner Helland) divided so that it is 1 at 6500 K |

- Because of this order, night light reduces the blue of an inverted screen too, and turning night light on over grayscale gives a warm gray.
- The curve comes before the matrix, so the pressed-down white is still warm in the color of the night light, and the hardware CTM that carries the matrix does not change when white point is turned on or off.
- **While it changes**: turning on and off, changing the color temperature and the boundaries of the schedule all move smoothly (smoothstep) from the current value to the new one over `color.fade` seconds. Inversion is blended over the same time, so in the middle the screen is briefly close to gray. If it is changed again while changing, it goes on from the value shown at that moment.

## Where it is done

For each display, the cheapest of hardware and the screen shader is chosen by what the display has. The hardware CTM and LUT add nothing to drawing, and direct scanout of a window stays as it is. While the screen shader does it, the frame is drawn once more ([Screen shaders](shaders.en.md)).

### The matrix and inversion

| What the display has | Matrix `N·G` | Inversion |
| --- | --- | --- |
| `CTM` on the CRTC (Y700/Y705 panel) | Hardware CTM | Screen shader |
| Only `GAMMA_LUT`, no `CTM` (vkms, some laptops) | The slope of the LUT if the matrix is diagonal (grayscale is off), otherwise the screen shader | Screen shader |
| Neither, headless `--gpu` | Screen shader | Screen shader |
| headless (pixman) | Not drawn, state only | State only |

### The white point curve

The curve is not a matrix, so it does not fit in the CTM. The path of the matrix is left as it is, and the place where the curve is applied before the matrix is chosen for each display, from the top of this table.

| Condition | Curve `W` | Reason |
| --- | --- | --- |
| The matrix goes to the screen shader | Screen shader (after inversion, before the matrix) | Every hardware LUT is after the shader, so it would be after the matrix |
| The CRTC has `DEGAMMA_LUT` and also a CTM or `GAMMA_LUT` (Surface Pro 9) | `DEGAMMA_LUT` | The kernel's order is DEGAMMA → CTM → GAMMA, so it is before the CTM |
| No CTM, and `GAMMA_LUT` is there (vkms) | The curve and then the gains are baked into the one `GAMMA_LUT` | There is no matrix, or it is the gains of the same LUT |
| Anything else (CTM only, CTM and `GAMMA_LUT` only), headless `--gpu` | Screen shader. The matrix stays in the CTM | The shader is before the CTM |

- The place of the curve is decided only by what the display has and whether the matrix goes to the shader. Turning night light or white point on or off does not move the path of the other. When the path of the matrix changes (grayscale turned on or off on a display that has only a LUT), the place of the curve moves with it, and one frame can be off.
- `DEGAMMA_LUT` gets the same curve in all three channels, with as many entries as that display has. It is cleared when there is no curve and at startup.

### Sending to the hardware

- The CTM and LUT are changed as CRTC properties of the kernel (a blocking commit that changes one property only). It waits about one frame until that commit finishes, so while changing, at most 20 values a second are sent to the hardware. The last value is always sent.
- When the session comes back from another VT they are sent again. At startup the LUT left by the previous session is cleared.
- **The CTM is not cleared.** The msm kernel does a full modeset when the CTM of a CRTC changes between absent and present, and the screen turns off and on once (it does not for blob to blob). So an identity matrix is set as soon as the CRTC is found (before the first modeset), and an identity matrix is sent also when no matrix is needed (night light turned off, or done by the LUT or the shader).

### What is not colored

- **The user's screen shaders**: color is applied after those shaders, in the same pass. Inversion, the curve and the matrix apply to the shader's result.
- **Screenshots, screen capture, color picking**: these are the frame before color is applied (the same as with the hardware CTM). A shell shot with `capture.shader` on is the frame that passed the screen shader, so the share done by the shader (inversion, the curve when it is in the shader) is in the shot too ([Screen capture](capture.en.md)).
- **Mirrored displays**: no screen shader is applied to them, so only the share done by hardware is seen.

## Night light

- With `night.schedule` set to `always` it is on for as long as it is turned on, and with `times` it is on from `night.from` to `night.to` (which may cross midnight).
- The schedule is checked every 30 seconds against the device's clock. After waking from sleep or a time zone change it is right at the next check.
- There is no sunset and sunrise schedule: nothing is decided by location, only by time. There is no turning it off for today only regardless of the schedule.

## Reduce white point

While a dark screen is used with the brightness turned up, this makes only the bright parts less bright to ease the eyes. Multiplying every color by the same number is the same as lowering the backlight, so that is not done: it is a curve that leaves dark colors as they are and presses down only the bright side.

### The curve

For each channel value `x` separately (0..1, the value as it is sent to the screen, not linear light), with the brightness of white called `L` (`white_point.level`):

- `L ≥ 2/3`: the knee is `k = 1 − 3(1 − L)`. If `x ≤ k`, `W(x) = x`; if `x > k`, `t = (x − k) / (1 − k)` and `W(x) = x − (1 − L) · t²`. If `L ≥ 1`, `W(x) = x`.
- `L < 2/3`: the knee has nowhere lower to go, so the curve of `L = 2/3`, `x − x²/3`, is multiplied by one number to lower it: `W(x) = 1.5 L · (x − x²/3)`. To bring white below middle gray, pressing down dark colors with it cannot be avoided.
- The value and the slope are continuous at the knee, and `W(1) = L`. It always rises at any `L`, and lowering `L` makes no value brighter.
- The 3 of the knee was chosen by comparison: with 2 the slope at the end is 0 and light gray and white clump together, and with 4 dark colors are pressed down too. There is no setting for the knee itself.
- The lower limit of `L` (0.1) is not the hardware's: at 0 the screen is black and cannot be turned back, so a little is left.

### Properties

- **Color**: it is applied per channel, so bright saturated colors lose a little saturation, and bright text is pressed down together with white. A curve that keeps the color (pressing all three by the brightest channel) cannot be done with a LUT, so it is not done.
- **Turning on and off**: the user turns it on and off. It does not turn on by itself with the dark style, the brightness, the time or power saver. When it changes, `L` is moved over `color.fade` seconds (off is `L = 1`).
- **Where**: the whole screen. Photos, videos and apps with a light style are pressed down as well.

## wlr-gamma-control

`zwlr_gamma_control_manager_v1` is offered (the Wayland backend of wlsunset, gammastep and redshift).

- Only displays with `GAMMA_LUT` are accepted. Control of a display without it is `failed` at once. There is one client per display, and the second hears `failed`.
- The client's ramp becomes the LUT of that display. On a display where subline's night light is done by the LUT, the two are multiplied. On a display with a CTM, the CTM is before the LUT, so the two stack (with both on it is warmed twice).
- The ramp is after the white point curve wherever the curve is. On a display where the curve is baked into `GAMMA_LUT`, the ramp is read at `W(x)`.
- When the client releases control or dies, the LUT goes back to subline's. Sandboxed apps do not see it.

## The brightness floor

The value the shell handles the backlight with is 0..1, and it is linear in the backlight's value (`round(ratio × max_brightness)`). There is no curve fitted to the eye ([Open questions](open-questions.en.md)).

### The lower limit

The brightness slider, the brightness keys, the idle dim and auto brightness do not go below the lower limit (1% of the backlight's value). This prevents the screen from getting too dark to see, so that the slider cannot be found.

### Very dark

For use in a very dark place, a backlight value (from 0 to just below the lower limit) entered in the settings app goes below the lower limit.

- When applied it becomes that brightness at once, and as with display settings, if keep is not chosen within 15 seconds (also when the dialog is closed or the settings app quits) it goes back to the brightness before applying. The confirmation takes care of a screen that cannot be seen, so 0 is accepted too.
- There is no separate setting to turn it on and off. This one input is the only way below the lower limit and it always goes through the confirmation, so a toggle would have nothing to prevent.
- It cannot be used while auto brightness is on, because the brightness would soon move to the value of the curve.
- A value below the lower limit stays when the screen turns off and on or the lock is released: for continued use in a dark room it does not have to be entered again every time the screen turns on.
- Below the lower limit, the dim does not make the screen brighter than it is. The down key does nothing, and the up key and the slider return to the normal range above the lower limit.
- The brightness OSD shows two decimal places below the lower limit (`0.42%`, and 0 is `0.00%`).

## Auto brightness

With `display.auto_brightness` (off by default) on, the backlight of the built-in panel is set from the illuminance of iio-sensor-proxy. Without an ambient light sensor or the service, nothing is done. The sensor is claimed only while this is on and the screen is on.

- **Curve**: brightness = 0.05 + 0.95 · log₁₀(1 + lux) / log₁₀(1 + 2000), clamped to 0.05–1. A sensor whose unit is `vendor` is read as lux too.
- **The user's adjustment**: when the brightness keys, the slider or an outside tool (brightnessctl) change the brightness, the difference (current brightness − the value of the curve) is remembered and added to the curve from then on. It is remembered for the session only and forgotten when auto brightness is turned off. The sum stays between the lower limit and 100%.
- **Slowly**: it moves only when the new brightness differs from the current one by more than 0.04, and moves little by little over 2 seconds.
- It does not move while the screen is dimmed or off ([Power](power.en.md)). When the dim ends it follows again from the restored brightness.

## Text and cursor size

- **Text size** (`appearance.text_scale`): the scale is multiplied in the one place where the shell draws and measures text. Where the layout measures text it grows with it, and boxes of a fixed size (the keys of the on-screen keyboard, the top bar) stay as they are, so the text fills the box. At no size does text overlap other text or go outside its box: the home is pushed down by the text size, a key's letter grows only as far as it does not touch the long press hint, and the name of a tile is cut with an ellipsis. It does not reach the lock screen styles ([Lock and login screen](lock.en.md)).
- **Cursor size** (`appearance.cursor_size`): the cursor that subline draws is this logical size. A cursor surface drawn by an app is decided by the app. Of an installed theme, the image closest to size × scale pixels is drawn at its own pixel size, and subline's own themes are drawn anew at that size ([Cursor themes](cursor.en.md)). At a scale below 1 it is chosen as for scale 1, so the cursor does not shrink below the size.

## Reducing and turning off motion

`appearance.motion` is one of `full`, `reduced` (reduce) and `off` (turn off). It is one setting, not two that are turned on separately, so there is no need to decide what both turned on together would mean.

### Reduce

- Motion that goes on by itself after the hand lets go (springs) and motion of a fixed time (the curve of a cell move, rotation, the OSD fading, the press and preview of the on-screen keyboard) finish three times faster. Springs do not overshoot and come back.
- What appears while changing size is changed to a fade only: the camera does not pull back when moving between cells, the move map does not have the map of another grid come in from the side, the OSD only appears without coming down, and changing grids only cross-fades without scaling ([Grid and cells](grid.en.md)).
- The `!motion` tunables of screen shaders are 0 ([Screen shaders](shaders.en.md)).

### Off

It does everything that reduce does, and what moves by itself goes straight to its place.

- Aiming, easing and release stop at the target without motion, and what has a fixed length finishes at once: rotation is the new direction at once, and the OSD appears and disappears at once (the time it stays up is the same).
- There is no key press trail, no shake on the lock and login screens, and no blur when a window's size changes. Screen shaders and on-screen keyboard shaders stop time.
- An open or close that was dragged and released (the bottom edge, three fingers) goes straight to its place.

### What stays the same even when off

- What follows the finger: it is the finger's position, so it is not an animation.
- The glide of a flung scroll: it is what is left of the hand's force.
- What tells of waiting (the filling ring of a long press, the loading spinner) and content (the playback position).
- The change of screen color (`color.fade`): it is not motion but for the eyes, so it is set separately.

## Telling apps

With `appearance.sync_apps` (on by default) on, `text-scaling-factor`, `cursor-size` and `enable-animations` (false for reduce and off) are written to `org.gnome.desktop.interface` in gsettings, only when the value differs. If the schema or the key is missing, it is skipped silently.

- GTK's portal backend passes these values on to sandboxed apps too. subline's portal (Settings) offers only `org.freedesktop.appearance`: if it offered the `org.gnome.desktop.interface` namespace, the portal would hide the same namespace of the GTK backend (fonts, icon theme and so on).
- Apps that subline launches (dock, home, state restore) are given `XCURSOR_SIZE`. The cursor theme follows the same setting ([Cursor themes](cursor.en.md#the-same-theme-in-apps)).
- The login screen does not write gsettings.
