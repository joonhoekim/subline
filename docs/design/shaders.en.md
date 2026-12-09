# Screen shaders

[← Design](../design.en.md)

This covers the convention for applying fragment shaders chosen by the user to the whole frame of a display. Shaders are the one channel for changing the screen a lot without modifying subline, and they are for productivity more than decoration. The default is no shader, and there are no built-in shaders.

## How to apply them

When shaders are listed in `[shaders] chain`, each display's frame is drawn offscreen and then drawn again to the screen with those shaders. Emptying it turns them off.

- **Chain**: they are applied in order from the top. The picture the previous shader drew (a texture of the display's size) is the next shader's `tex`, and the last one draws to the screen. [Screen color](color.en.md) is attached after the last shader in the same pass.
- **Name**: a path under `$XDG_CONFIG_HOME/subline/shaders` without its extension (`crt/crt`), or a path (`~/`, `/`). The file is `.frag`, or `.glsl` as in hyprshade (`.frag` if both exist). There is no limit on folder depth, so shaders for decoration can be sorted into folders, and `.git` is not searched. The first line `// name.frag — description` is the description.
- **Preset**: something that writes the list and the tunables in one go (`[shaders.presets.<name>]`).
- **Reloading**: when the config file or a shader file is edited it is read again at once. A shader that cannot be read or does not compile leaves a warning and drops out, and the rest run. `subline msg shaders` reports the list and why any dropped out.
- They run on the GLES backend only. A headless that draws with pixman leaves one log line and ignores them.

## The same uniforms as Hyprland

The convention is the same as Hyprland's `decoration:screen_shader`, so shaders from there run without changes.

| uniform | Meaning |
| --- | --- |
| `tex` | The frame of this display (in a chain, the previous shader's picture) |
| `v_texcoord` | 0..1, y upward |
| `time` | Seconds since the shader was loaded |
| `screen_size` (`fullSize`, `screenSize`) | Pixels |
| `wl_output` | The display's number |
| `pointer_position` | The same coordinates as `v_texcoord` |
| `pointer_pressed_positions[32]`, `pointer_pressed_times[32]` | The last 32 presses, the most recent at 0, seconds since the press |

- Both GLSL ES 3.00 and 1.00 are accepted. The renderer's vertex stage is 1.00, so 3.00 source is rewritten as 1.00. So a shader that uses what only 3.00 has (bit operations, `uint`, `texelFetch`) does not compile. `textureSize(tex, 0)` is the screen size.
- The screen a shader reads returns the edge for anything outside the edge. A curved CRT does not pull in the opposite side (the same as Hyprland).

## Tunables

A `#define` in a shader is a tunable: `#define CURVE 0.2 // @0..0.3[:step] [!motion] description`.

- The value is written in `[shaders.values."<name>"]` and fitted into the range.
- The value is not turned into a uniform; it is put into the source as it is before compiling. This is so that a `#define` used where a constant is required, such as a loop count, does not break. Changing a value recompiles that shader.
- A `!motion` tunable is 0 while motion is reduced or off ([Screen color and ease of viewing](color.en.md)).

## When it redraws

When a shader is on, windows are not scanned out directly and each frame is drawn once more. How often it redraws is decided by what the shaders read.

- If every shader reads only its own position for each pixel (`tex` only at `v_texcoord`, no derivatives), only what changed (the damage) is redrawn.
- If even one can read neighbors, the whole screen is redrawn.
- If even one reads time (`time`, the press times), every frame is drawn. It redraws at every refresh even when the screen is still, so it uses battery. Whether it reads time is judged by whether that uniform is still live after the tunables are put in and the GPU has compiled it: if the motion tunable is 0 or it is cut by `#if`, it is a still picture.
- If there is a shader that reads time, the shell is taken to be moving by itself and it does not latch late ([Frames](frames.en.md)).

## Uniforms that know the tiles

While the cell view is at rest (not overview or home, and zoom 1), a shader knows the windows shown on that display. So per-tile effects such as "only the chosen apps in grayscale" or "dim what is out of focus" are written as one screen shader.

| uniform | Meaning |
| --- | --- |
| `subline_tile_count` | The number of windows (up to 16) |
| `subline_tiles[i]` | Left, bottom, width, height (the same 0..1 as `v_texcoord`, y upward) |
| `subline_tile_marks[i]` | x: which glob of `[shaders] marks` the app ID first matches (from 1, 0 if none), y: 1 if focused |
| `subline_focus` | The rectangle of the focused window (0 if none) |

The reason for handing positions to the screen shader and not switching the shader program per window: render elements do not have to be split per renderer, and the chain and the rules of the emergency key and the lock apply as they are. The cost is that even to apply it to one tile, one full-screen pass is needed. When the focus or the position of a window changes, it redraws.

## Emergency key

Even when a shader makes the screen unreadable, there has to be a way back. Ctrl+Alt+Shift+Esc does not stop the GPU; it toggles applying the shaders.

- The shaders stay loaded, and the screen is drawn as if there were no shader. The screen's color (night light, filters) is the shell's, so it stays.
- It is a system key that cannot be blocked, so it comes before bindings and shortcut inhibition and works under the lock too. When it changes, the OSD shows on or off.
- The action `toggle-shaders` (over SSH, `subline msg perform toggle-shaders`) and the screen shader tile of the control center do the same thing.
- On or off is kept in `[shaders] on` and stays after a restart in place or logging in again. It stays off also when a shader file is edited and read again.

## Where shaders are not applied

- **Lock screen**: with `display.shader_lock` (off by default) off, it is drawn without shaders while locked (also while waiting for the lock to appear). This is because shaders use resources and little is gained on the lock screen. The screen's color stays.
- **Mirrored displays**: a mirror has no place in the layout, so there is no view to be the reference for shader coordinates.
- **Screenshots and screen capture**: these are the frame that has not passed the shaders. They can be put into the shell's shots with `capture.shader` ([Screen capture](capture.en.md)).
- The rotation animation runs under the shaders.

## The shell's color stage

Of night light, white point and the color filters, the share that hardware (CTM, LUT) cannot do is done by this stage: in the same pass after the user's shaders if there are any, and by itself if not ([Screen color and ease of viewing](color.en.md)).
