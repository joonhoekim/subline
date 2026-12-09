# Input pad

[← Design](../design.en.md)

This is a mode that, while another display is attached, uses the touch display (the tablet's panel) as the keyboard and touchpad of that display. When it is on, the touch display does not show apps and becomes an input pad drawn by the shell. Where the on-screen keyboard only helps with typing text, the input pad turns the tablet into a keyboard plus touchpad for an external monitor.

![On the tablet's screen there are the top bar and the grid row at the top, the touchpad in the middle, and the keyboard at the bottom. The touchpad moves the pointer shown on the external display beside it.](../figures/input-pad.en.svg)

## Turning it on and off

- **By hand**: the input pad tile of the control center. More devices are not tablets, so it is hidden by default and turned on in the tile list. While the input pad is on it is always there regardless of the list: there has to be a way to turn it off. On a device without a touch display there is no tile, and without another display it is an [unavailable tile](control-center.en.md).
- **Automatically** (`input_pad.auto`, off by default): turns on as soon as another display besides the touch display is attached.
- **By asking** (`input_pad.ask`, off by default): when another display is attached, a notification "Use this screen as an input pad?" is shown, and pressing its button turns it on. If turning on automatically is on, it does not ask.
- When all other displays are removed it turns off, and when one is attached again it turns on only according to the settings above.
- While the lock and login screens are up, the input pad steps back (the lock screen appears on the panel as usual) and returns on unlock.
- It is also turned on and off with `subline msg input-pad on|off`.

## Windows and grids

- When the input pad turns on, **windows and grids are not moved.** The grid of the touch display stays where it is and is merely not visible, and it is visible again when the input pad is turned off. To move it over, the user moves it directly.
- To use an invisible grid on the external display, summon it directly: by pressing it in the grid row at the very top of the input pad, or with Mod+number. Summoning a grid under the input pad moves that grid to the display the input pad serves and shows it there (the same as moving it over in the overview).

## The pad

| Place | Landscape | Portrait |
| --- | --- | --- |
| Very top | Top bar | Same |
| Below that | Grid row and keyboard button | Same |
| Middle | Touchpad | Touchpad |
| Bottom | Keyboard: the undivided 60% layout, half the pad's height (`input_pad.keys_share`) | Keyboard: the same height as the on-screen keyboard |

- Landscape keeps the keyboard undivided and large and uses what is left as the touchpad. In portrait the keyboard's place is narrow, so it is not much different from the on-screen keyboard.
- **Hiding only the keyboard**: when the keyboard is put down with the button at the top right or by swiping the keyboard down, the whole pad is the touchpad.
- **Grid row**: for each grid, its number and a small grid (whether each cell has a window) are drawn. A grid shown on the display the input pad serves is drawn bright, one shown on another display normally, and one that is under the input pad and not visible dimly. Pressing one shows that grid on the display the input pad serves (above). The clock, notifications and resource monitor are in the top bar of the external display, so they are not put here.
- The background of the pad is the same dark color as the top bar, and the touchpad is a card on it.
- **Top bar**: on the input pad too, the top bar that receives edge gestures stays as it is. There is no reason to remove it. Dragging down or pressing in the middle and on the right opens the notification center and the control center on the input pad's display. The left (home, overview) belongs to the hidden grid under the input pad, so the input pad receives it. While a panel is open, all fingers on that display belong to the panel, and only for the duration of those fingers is the input pad's display the display in hand. The keyboard stays on the display the input pad serves.

## Touchpad

- **One finger**: moves the pointer relatively. Moving fast goes farther (`input_pad.speed` px per 1 mm of a slow finger, up to several times that when fast).
- **Tap**: one finger is a left click, two fingers a right click, three fingers a middle click (lifted within `input_pad.tap_ms` having moved less than `input_pad.tap_mm`). Follows `touchpad.tap`.
- **Double tap and drag**: touching down again within `input_pad.drag_ms` after a tap moves with the left button held (`touchpad.tap_drag`). Just lifting is a double click.
- **Dragging with two fingers**: moving `input_pad.scroll_mm` is a scroll (follows `touchpad.natural_scroll`). There is no inertia yet.
- **Three and four fingers**: perform shell actions on the same path as the gestures of a physical touchpad ([Gestures](gestures.en.md)). Moving `input_pad.gesture_mm` together is a swipe, and closing or spreading by that much before that is a pinch. So that the swipe is not too sensitive, it is computed as `input_pad.swipe_share` times the distance traveled.
- Fingers land one at a time, so even if a two-finger scroll started while they were landing, it stops when the third lands, and judging starts again from when the last finger landed.
- The settings shared with the physical touchpad are tap, tap and drag, natural scroll, and the shell gesture distance (`touchpad.gesture_distance`). The speed and the scroll amount are the input pad's own.

## Pointer and keyboard

- The pointer does not enter the input pad's display. Neither does the mouse. If the pointer was on it when it turned on, it goes to the middle of the display the input pad serves.
- Keyboard focus does not go to the input pad's display: touching the input pad is not choosing a display. The display the input pad serves is the display the pointer is on (if there is none, the display the keyboard is on, and failing that the first other display).
- The keyboard is the on-screen keyboard as it is: into an input field it goes through text-input (including Hangul composition), otherwise as keys. The rule that the on-screen keyboard appears only on the touch display ([Multiple displays](multi-display.en.md)) becomes, with the input pad, appearing on the input pad.

## What remains

- Scroll inertia, two-finger pinch (the app's zoom), dimming when untouched for long, and multiple touch displays (for now only the first touch display becomes the input pad) are on the [Roadmap](roadmap.en.md).
- Whether to use part of the pad as a drawing board with the pen is not decided ([Open questions](open-questions.en.md)).
