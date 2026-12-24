# Wayland protocols

[← Design](../design.en.md)

These are the Wayland globals subline offers, and what apps and desktop tools can do with them. The `protocols` field of `subline msg version` shows the globals the running subline offers.

## What apps use

| Global | Used by | Behavior |
| --- | --- | --- |
| `wl_compositor`, `wl_subcompositor`, `wl_shm`, `wl_seat`, `wl_output`, `zxdg_output_manager_v1` | Every app | |
| `wl_data_device_manager` | Every app | Clipboard and [drag and drop](dnd.en.md) |
| `zwp_primary_selection_device_manager_v1` | Terminals, editors, browsers | Selected text is pasted with the middle button. As with the clipboard, only the app that has the keyboard hears the current one |
| `xdg_wm_base` | Every app | A window is placed in the grid, and a window with a parent is placed as a dialog over its parent. Fullscreen requests are accepted ([Fullscreen](fullscreen.en.md)), maximize and minimize requests are not. A window that cannot be seen is told `suspended` (from version 6, [Frames](frames.en.md)) |
| `xdg_wm_dialog_v1` | GTK4 | The modal hint is only accepted. A dialog is placed over its parent anyway |
| `zxdg_decoration_manager_v1` | GTK, Qt, Chromium, Firefox | Whatever is requested, the answer is server-side decoration. The app does not draw a title bar and subline does not draw decorations either, so a window appears in its tile without a border. Dialogs are the same |
| `zxdg_exporter_v2`, `zxdg_importer_v2` | Portal dialogs | A dialog takes a window of another process as its parent and is placed over it |
| `xdg_activation_v1` | Opening links, notification actions | **Activation** below |
| `zwp_text_input_manager_v3` | GTK and Qt text fields | Used by the on-screen keyboard, Hangul composition and external input methods ([On-screen keyboard](osk.en.md)) |
| `wp_viewporter`, `wp_fractional_scale_manager_v1`, `wp_single_pixel_buffer_manager_v1` | Video, HiDPI apps, xwayland-satellite | |
| `wp_content_type_manager_v1` | Video, games | Only accepted, not used |
| `wp_presentation` | Video, games | On a device it is the hardware time of the vblank. On a VRR display it reports that the refresh rate is variable ([Frames](frames.en.md)) |
| `zwp_linux_dmabuf_v1` | Apps that draw with the GPU | Only on backends that have a render node. Import only |
| `wp_cursor_shape_manager_v1` | GTK4, Qt 6, Chromium | The cursor the app picks by name is drawn from the cursor theme (`XCURSOR_THEME`, Adwaita if unset) |
| `zwp_idle_inhibit_manager_v1` | Video players | Keeps the screen from turning off ([Power](power.en.md)) |
| `zwp_pointer_constraints_v1`, `zwp_relative_pointer_manager_v1` | Games, remote desktop, 3D tools | A locked pointer does not move and the window hears only relative motion. A confined pointer does not leave the window (and the given region). The constraint takes effect when the pointer is inside the region and is released when the pointer leaves the window. It is not applied while the mouse is using the shell like a finger (shell pointer) |
| `zwp_pointer_gestures_v1` | Pinch zoom in browsers and image viewers | The touchpad's two-finger pinch and hold go to the app under the pointer. Three fingers and more belong to the shell and do not reach apps ([Gestures](gestures.en.md)) |
| `zwp_tablet_manager_v2` | Drawing apps | Pen pressure, tilt and buttons. Over an app without this protocol the pen is a pointer ([Input ownership](input.en.md)) |
| `zwp_keyboard_shortcuts_inhibit_manager_v1` | Remote desktop, virtual machine windows, games, shortcut recording in the settings app | A request is always granted. While that surface has the keyboard and the cell view is showing, shell shortcuts go to that app. System keys (VT switching, Ctrl+Alt+Backspace, the device's buttons and function keys) cannot be inhibited ([Keyboard and shortcuts](keys.en.md)) |

### Activation

- A token is valid for 10 seconds.
- A token requested by an app brings a window to the front only when the app that has the keyboard requested it with the serial of a later input event. This keeps an app in the back from coming to the front on its own. Sandboxed apps are the same.
- Tokens that subline makes (notification actions, the one passed when launching an app) are always honored.
- When a window is called with a token that cannot be used, subline does not go to that window and marks it with **attention** ([Top bar](top-bar.en.md)). The mark is not added if that window already has the keyboard. With `attention.raise` on, such a token also brings the window to the front.

## What desktop tools use

These are privileged globals: sandboxed apps do not see them (**Sandbox** below).

| Global | Used by | Behavior |
| --- | --- | --- |
| `zwlr_layer_shell_v1` | Waybar, swaybg, fuzzel, mako, quickshell shells | **layer-shell** below |
| `ext_session_lock_manager_v1` | swaylock, the lock of an outside shell | **Lock** below |
| `zwlr_output_manager_v1` | kanshi, wlr-randr | [Multiple displays](multi-display.en.md) |
| `ext_idle_notifier_v1` | swayidle | Every input (touch, key, pointer) is activity. When a window inhibits idle, ordinary notifications are held back and count again from when it lets go, and input idle notifications are not |
| `ext_foreign_toplevel_list_v1` | Taskbars, picking a window for window capture | Title and app id of every window (dialogs included) |
| `zwlr_foreign_toplevel_manager_v1` | Waybar, outside shells | The one activated window is the window that has the keyboard. Activate shows that window's grid and focuses it (its parent, if it is a dialog). Close asks the window to close. Turning fullscreen on and off takes the same path as the app's own request. Minimize and maximize requests are dropped because this is a tiling shell |
| `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1` | cliphist, `wl-paste --watch` | Read and write the clipboard and the primary selection without a window |
| `zwlr_gamma_control_manager_v1` | wlsunset, gammastep | Accepted only on displays that have a gamma LUT, one client per display. On a display where night light works through the LUT, it is multiplied with that gain ([Screen color and ease of viewing](color.en.md)) |
| `zwlr_screencopy_manager_v1` | grim, wf-recorder, xdg-desktop-portal-wlr | **Screen copy** below |
| `ext_image_copy_capture_manager_v1`, `ext_output_image_capture_source_manager_v1`, `ext_foreign_toplevel_image_capture_source_manager_v1` | Newer grim, xdg-desktop-portal-wlr 0.8, wayvnc | **Screen copy** below |
| `zwp_input_method_manager_v2` | fcitx5 | **Input method** below |
| `zwp_virtual_keyboard_manager_v1` | fcitx5, wayvnc, wtype | Keys from the input method go straight to the app, keys from other clients take the same path as a physical keyboard ([Remote access](remote.en.md)). Keys are read with the seat's keymap, so the characters of a client that uploads its own keymap (wtype) can be wrong |
| `zwlr_virtual_pointer_manager_v1` | wayvnc | [Remote access](remote.en.md) |
| `wp_security_context_manager_v1` | Flatpak | **Sandbox** below |

Portals (screenshot, screen sharing, sleep inhibit, global shortcuts) are in [Portal](portal.en.md).

## layer-shell

**Placement**

- A surface is placed on the display it requested, or on the display that has the keyboard if it requested none.
- overlay is drawn above the shell (below the cursor and the OSD), top above windows, home and overview and below the top bar, panels, dock and on-screen keyboard, bottom and background below windows. When there is a background surface, it replaces the wallpaper.
- Layer surfaces do not follow the overview's camera.
- A popup is placed inside that display.
- A surface requested on a mirrored display is not drawn.
- When a display goes away, its surfaces are closed (`closed`).

**Exclusive zone**

- All four sides are taken out of the area for windows.
- While the top bar is showing, a surface anchored to the top side (anchored to the top and not to the bottom) hangs below the top bar, and its exclusive zone is added to the top bar's height.
- A surface that spans top to bottom is left as it is, and the top bar covers its upper part.
- When another shell's bar is used, the top bar is turned off ([Session](session.en.md)).

**Input**

- Fingers and the pointer reach overlay and top surfaces before windows, and bottom and background surfaces after windows. overlay and top also receive them in home and overview.
- A finger is claimed by overlay after banners and panels, and by top after the dock.
- The keyboard goes entirely to overlay and top surfaces that are `exclusive` (shortcuts still work), and an `on_demand` surface takes it when pressed and gives it back when a window is pressed.

## Lock

These are the rules while a lock client (such as swaylock) locks the session. subline's built-in lock screen is in [Lock and login screen](lock.en.md).

**What is shown, and input**

- Each display shows only that display's lock surface (black if there is none yet), with the cursor.
- Fingers, the pointer and keys all go to the lock surface. Fingers and the pointer that were down when locking are canceled: shell gestures end as canceled, and apps hear a touch cancel and lose the pointer.
- Shortcuts and shell gestures are not heard. The power key, turning the screen off on idle, and VT switching stay as they are.
- Ctrl+Alt+Backspace (end the session) is not heard while a live client holds the lock, and goes to the lock surface. This keeps someone passing by the device from ending the session and losing the work. It ends the session only when the locking client has died and the screen is left black.
- Shell actions over IPC (actions, moving between cells and grids) are refused. Other IPC requests are not blocked: the socket belongs to that user.

**Screen copy**

- A display capture contains the lock as it appears on the screen.
- A capture of a single window receives an empty frame while locked.

**Locking and unlocking**

- The client hears `locked` after every display (mirrors included) has shown a locked frame on screen once. Frames that failed or could not be sent (while another VT has the screen) are not counted. If the screen is off or turns off, it hears it right away.
- A rotation animation running at lock time holds the picture from before the lock, so it is discarded.
- If the locking client dies without unlocking, the screen stays locked and black (as the protocol says), and another lock client can take over.
- Another lock request while a live client holds the lock is refused (`finished`).

## Sandbox

- Flatpak opens its own socket for each app and hands it to security-context. A client that comes in through that socket is a restricted client.
- A restricted client does not see privileged globals in the registry: screen capture, gamma, window list and management, clipboard management, display configuration, injecting input (input method, virtual keyboard, virtual pointer), surfaces of other shells (layer-shell, session-lock), and security-context itself. The chosen list is the same as niri's.
- Idle notification is not blocked. This lets a sandboxed app learn whether the user is present, but chat apps installed with Flatpak use it for their "away" status.
- Clients outside the sandbox (portals, shell tools) see everything.

## Screen copy

**What**

- wlr-screencopy copies a whole display or part of it (a region in logical coordinates), ext-image-copy-capture copies a display or a single window (a window from ext-foreign-toplevel-list).
- When requested with damage (wlr's `copy_with_damage`, an ext session), a frame is sent when something has changed since that client last received one, and the changed area is reported. The first frame of an ext session is sent right away.
- When a window's size changes, the new buffer size is announced and that frame fails.
- The cursor is included as drawn on the screen, as the client requested, and is not given separately.
- A copy of a rotated display is in scanout orientation (the mode's size), and the client applies the rotation of `wl_output`.
- Screen shaders are not included ([Screen capture and color picker](capture.en.md)).

**When**

- A copy is one step of the display's frame: when that display next draws (for a window, when any display draws first), it draws once more.
- When the screen is off no frame is drawn, so wlr-screencopy fails right away, and a waiting copy also fails when the screen turns off. Otherwise tools like grim never finish.
- While the session is on another VT, it waits.

**Buffers**

- The buffer must be the same size as the region.
- With a dmabuf buffer, subline draws straight into that buffer and reports after waiting for the GPU to finish drawing. There is no readback and no pixel conversion. dmabuf is advertised only on backends that have a render node.
- With an shm buffer (`xrgb8888`, `argb8888`), subline draws and reads it back with the CPU. This works on every backend.

## Text input

- Apps get version 1 of text-input-v3.
- Each `enable` from the app, the field closing and focus leaving begin a new field. What was composed in the one before, and text still to be inserted there, is dropped.
- With the password and PIN of `content_purpose`, or sensitive data and hidden text of `content_hint`, nothing is composed and no preedit is sent ([Passwords](languages.en.md#passwords)).

## Input method

- There is one per seat. One that attaches later, and one that attaches when `keyboard.input_method = "builtin"`, receive `unavailable`.
- It is active when the focused app's text-input is enabled, except in password fields.
- The keyboard grab receives keys after shell shortcuts.
- The popup is placed below the cursor rectangle and drawn right in front of the window (the external input method in [On-screen keyboard](osk.en.md)).

## What is not there

- xdg-system-bell, xdg-toplevel-icon: there is nothing to receive them.
- ext-workspace: how to place displays, grids and cells on the two levels of group and workspace comes first.
- ext-background-effect-v1: outside shells use it for blur behind panels. Without it they draw without blur.
- wlr-output-power-management: wayvnc uses it to turn on a screen that is off ([Remote access](remote.en.md)).
