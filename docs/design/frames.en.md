# Frames

[← Design](../design.en.md)

This covers, for each display, when drawing a frame starts, when apps are told to draw the next frame, and how variable refresh rate is used.

At 164 Hz the frame budget is about 6.1 ms. The feel is decided by how precisely touch samples and frames are matched within this budget. So the goal is not the amount of change but the best quality that can be reached, and the same rules are used on every device.

## Late latching

A display starts drawing a frame not right after the flip but at the time that is (the time that display's frames have recently taken + a margin) ahead of the next vblank. Client commits and input (pen, finger, pointer) that arrive until then go into that frame and are shown at that vblank. Touch samples are interpolated to the time the frame will be shown.

- **Time taken**: the 95th percentile of the last 240 frames that went to the screen (build + render + submit). Before eight frames have been drawn nothing is known, so it draws at once.
- **Margin**: it starts at 1.5 ms. When a frame that started late misses the vblank it aimed at, it widens by 0.5 ms, and when 60 frames in a row are shown on time it narrows by 0.05 ms (between 0.5 ms and one period).
- **When the time has passed**: even if the time to latch late has passed, if that vblank can still be made it draws at once. If it cannot, it is put off to the late latch time of the vblank after: it is shown at the same time and holds something newer.
- **When the next vblank is not known**: a display that has shown nothing for over 250 ms draws as soon as a request comes.
- **Missed frames**: a frame shown more than one vblank later than the one it aimed at. The frame instrumentation shows their count and the current lead and margin.
- Turning off the config value `display.late_latch` (on by default) draws as soon as a request comes (right after the flip). It is there to compare on and off on a device, and whether to remove it is not decided ([Open questions](open-questions.en.md)).

### When it does not latch late

- **While the shell moves by itself** (animation, rotation, a [screen shader](shaders.en.md) that reads time) it draws right after the flip. These are the longest and most uneven frames, and they follow the clock, not the hand, so nothing is gained by drawing late.
- Frames **while the view moves under a finger** are latched late, but the time taken and the margin are learned separately from frames at rest, and 1/4 of a period more is allowed. This is because a frame that follows the hand is heavier than a frame at rest.
- A frame that needs the whole period is also drawn right after the flip.

### What is not done

- Allowing tearing (`wp_tearing_control`) is not done.
- Reading input is not split into a thread separate from drawing. In its place, the loop iteration that read input drains the client sockets before drawing ([Input](input.en.md)).

## Frame callbacks

- A frame callback is sent when that frame has been shown on the screen (the flip). The client starts drawing at the front of the period, and the compositor latches at the end of the period.
- For a frame that had nothing to put out, and for a frame whose commit came too late to make the next vblank, it is sent by a timer at the place of that vblank. The client draws the next one without waiting for that frame to be shown.
- The windows of a display that has not heard a callback for more than one period hear it as soon as a redraw is requested. This keeps an app that takes more than one period to draw a frame from drawing once every two periods because it waits for the flip.

### Windows that cannot be seen

A window that cannot be seen is told `suspended` of `xdg_toplevel`. With it an app stops drawing and knows that the user is not looking (a terminal marking new output, for example).

- The windows told: those on a grid that no display shows, those in a closed drawer, a stashed picture-in-picture (`pip.stash_pause`), and tiles that a fullscreen window of the same cell covers whole. Once the lock has been shown on every display, and while the screens are off, it is every window.
- The other cells of a grid that is shown are not told. The slightest push of a finger brings them into sight.
- A fullscreen window counts as covering only when it draws the whole view opaque (an opaque region, or a buffer without alpha). A window behind a translucent terminal is seen. The dialogs of a covered tile are not told.
- When the grid changes, the grid left is drawn while it fades, so it is told once it has gone. For the grid arrived at, the state is taken back at the change.
- **When it is taken back**: before the first frame in which the window is seen again is drawn. That frame has the picture the window drew last, and the app draws anew at once.
- A window that is being shared (a window session of `ext-image-copy-capture`) is not told. If it is on no display, it receives callbacks at the frames of the main display. Without callbacks the shared picture would stand still. Taking one picture with `subline msg shot` does not wake the window and gives its last picture.
- A window that has drawn nothing yet is not told, because some apps would then not draw their first picture.
- A configure is sent only when something changed. None is sent for each step of a gesture, and none to a client below `xdg_wm_base` 6.
- **Relation to callbacks**: the two are separate. A window whose grid is not shown, one in a closed drawer and a stashed picture-in-picture receive no callbacks either. A tile behind a fullscreen window is placed on the display and goes on receiving them, and so do windows behind the lock. With the screens off there are no frames, so no window receives any. From callbacks that stopped alone an app cannot tell being hidden from a slow compositor, which is why the state is told.

### Sending callbacks late

With `display.late_frame_callbacks` (off by default, and only when `display.late_latch` is on) on, callbacks are sent not at the flip but at "the next vblank − the time the compositor draws ahead − the time given to the windows".

- The time given to the windows is the longest, over the last 240 periods, of the time from that display's windows hearing the callback to their last commit, plus 1 ms, and it is not smaller than 1/4 of a period.
- It is measured as one per display, not per window. If there is even one window that commits whenever input comes, the longest time gets close to the period and nothing is delayed.
- Before eight periods have been seen, while the shell moves by itself, on a display with variable refresh rate, and when the windows use the whole period, it is sent at the flip.
- The reason the default is off: a window that draws only by following callbacks, like video, gains about half a period, but an app drawn into directly with a pen loses a little, because a commit that came late makes it miss one frame. Whether to make the default on is not decided ([Open questions](open-questions.en.md)).

### Buffers that pass without being shown are accepted

When the compositor misses a deadline, an app that got the signal can put the next buffer on top of a buffer that has not yet gone to the screen, and that buffer can pass without being shown. This is accepted.

- Not telling a window whose new buffer has not yet gone into any frame would lose nothing, but a window that draws slower than one period would fall to 30 or 20 fps even in normal times.
- Measuring how fast each window draws and predicting whether the next buffer will come first would reduce the loss, but it takes a history per window and hand-tuned constants, and whether it is right shows only in statistics.
- The loss happens only when a deadline is missed, that is, only when the GPU is very busy. It is smaller than the constant cost to slow windows or the burden of prediction. If the loss looks frequent in real sessions, this is looked at again.

## Variable refresh rate

`display.vrr` (off by default) is one setting for all displays. When on, `VRR_ENABLED` of the CRTC is turned on for each display whose connector can do it (`vrr_capable`).

- The kernel shows a frame as soon as it is queued, within the panel's range, and when there is no new frame it goes to the panel's lowest refresh rate. So it is up to the mode's refresh rate during gestures and animations, and a low refresh rate when still. A display that cannot do it stays as it is.
- A frame is not shown sooner than one period (of the mode's refresh rate) after the previous frame, so when frames go out one after another, "the earliest time it can be shown" plays the part of the next vblank of a fixed refresh rate: it draws (the time taken + the margin) ahead of that. If that time has passed it draws at once. A frame put out late is shown late only by as much as it is late, not by one period, so it is not counted as a missed frame.
- When the time a frame was shown is reported to apps (presentation-time), it is reported as variable.
- Turning it on per display, turning it on only when fullscreen, and the adaptive sync request of wlr-output-management are not done. Whether to make the default on is not decided ([Open questions](open-questions.en.md)).

### Only while the pen is near

With `display.vrr_pen` (off by default) on, even when `display.vrr` is off, only the pen's display (the built-in panel) goes variable while the pen is in range and for 2 seconds after it leaves.

- During that time it does not wait for the next vblank but draws and queues as soon as a commit comes. A pen stroke does not wait for the next fixed vblank.
- The 2 seconds are so that the panel's mode is not changed every time the pen is lifted between strokes.
- Whether to make the default on is decided after checking that there is no flinger while drawing ([Open questions](open-questions.en.md)).
