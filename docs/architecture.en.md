# Code structure

[← Design](design.en.md)

If the design documents are "what it does", this document is "how the code is divided". It is a map that tells you which file to open, and it must match the code as it is now. If you change the structure, fix this map too.

## Crates

```mermaid
graph LR
  compositor["subline"]
  settings["subline-settings"]
  check["subline-check"]
  config["subline-config"]
  ipc["subline-ipc"]
  gesture["subline-gesture"]
  osk["subline-osk-layout"]
  hangul["subline-hangul"]
  symbols["subline-symbols"]
  hanja["subline-hanja"]
  languages["subline-languages"]
  ime["subline-ime"]
  sysinfo["subline-sysinfo"]
  i18n["subline-i18n"]
  layoutc["subline-layout"]
  geom["subline-geom"]
  grid["subline-grid"]
  motion["subline-motion"]
  desktop["subline-desktop"]
  look["subline-look"]
  cursor["subline-cursor"]
  calendar["subline-calendar"]
  countdown["subline-countdown"]
  power["subline-power"]
  color["subline-color"]
  services["subline-services"]
  tutorial["subline-tutorial"]
  compositor --> config & ipc & gesture & osk & hangul & symbols & hanja & languages & ime & sysinfo & i18n & layoutc & geom & motion & desktop & look & cursor & calendar & countdown & power & color & services & tutorial
  settings --> config & ipc & languages & ime & sysinfo & i18n & desktop & look & cursor & services & tutorial
  check --> config & ipc & gesture
  config --> ipc & i18n & geom & gesture & osk & look
  tutorial --> config & i18n
  symbols --> hangul
  languages --> desktop & hangul
  cursor --> config & desktop
  layoutc --> grid & geom
  grid --> geom
  motion --> gesture
  desktop --> i18n
```

| Crate | Role |
| --- | --- |
| `subline` (`crates/compositor`) | The compositor: backends, protocols, shell screens, drawing, the IPC server |
| `subline-settings` | The GTK4 settings app |
| `subline-check` | The real device check that drives and verifies a live session from outside |
| `subline-config` | The config table and the text of actions, the binding grammar, display arrangement, file paths, writing and watching, user files (lock styles, keyboard shapes, looks, skins, sound packs), picture-in-picture rules |
| `subline-ipc` | Requests, responses, events and the client, the action table `Action`, socket names |
| `subline-gesture` | The touch recognizer, edge zones and the ladder, touchpad gestures, continuing a scroll at the edge |
| `subline-osk-layout` | On-screen keyboard layouts and hit testing, shape files, built-in layouts, the boards of the languages |
| `subline-hangul` | The Dubeolsik automaton |
| `subline-symbols` | The table of symbols and emoji, and the search by name |
| `subline-hanja` | The Hanja dictionary: looking up the Hangul before the cursor, a character's meaning and reading, the special characters of a consonant |
| `subline-languages` | Input languages: the table of languages (`data/languages.toml`), making the list from `keyboard.languages` and the system (`sources`), the methods (`Method`: Dubeolsik, rule tables, Vietnamese) |
| `subline-ime` | The helper program that runs the conversion engines of Japanese (mozc) and Chinese (librime), the shell's side that starts it and asks it (`Link`), and the protocol between them |
| `subline-sysinfo` | Reading /proc, sysfs and the record of logins (wtmp) |
| `subline-i18n` | Choosing the language, Fluent catalogs, `tr!` |
| `subline-layout` | The layout `Layout<W>` (the cells of a grid and each cell's tiling `Tiling<W>`: binary splits `bsp`, main tile `main_tiles`), the tiling policy `Policy` that the config gives, the session's saved format and restore rules, the arrangement |
| `subline-geom` | Points, sizes, rectangles, insets, `Rotation` |
| `subline-grid` | The topology of the grid: a cell's neighbors, centering when the shape changes, picking a tile by direction |
| `subline-motion` | Motion (`Motion`, `Slide`, `Scroller`, `Reveal`, `Camera`), timing curves, reduce motion |
| `subline-desktop` | `.desktop` files and XDG directories, choosing a terminal, reading images, the clock's text, `theme`, the list of xkb layouts |
| `subline-look` | Looks: palettes, parts, the current look, built-in looks |
| `subline-cursor` | Cursor themes: the file format, built-in themes, reading installed Xcursor themes, which frame is shown when (`Play`), exporting to other forms |
| `subline-calendar` | Reading vdir and iCalendar and expanding recurrences |
| `subline-countdown` | Timers and the stopwatch |
| `subline-power` | The state machine `Policy` for the screen, the lock and sleep, the curve of automatic brightness |
| `subline-color` | Color temperature and matrices, CTM and LUT, the night light's schedule |
| `subline-services` | The lists that NetworkManager, BlueZ and pw-dump report, and the calls that ask and wait |
| `subline-tutorial` | The tour's steps (`steps.toml`), judging, steps taken, the progress file. The card is the compositor's `tour.rs`, the page is the settings app's `tour.rs` |

### Crates without Smithay

The crates other than the compositor, the settings app and the check tool do not depend on Smithay and are tested with `cargo test` without a backend. The reasons for moving logic that does not depend on a backend into crates:

- It can be unit tested without a backend, and it is not shaken when the Smithay version changes.
- It is shared with the settings app: the two programs read the config table, the action table, the binding grammar, display arrangement, the services' lists and the tour with the same types.
- It is reused on other platforms: geometry, the topology of the grid, motion and the layout take the number type as a parameter or do not depend on the config.

The boundaries are these.

- The models of the shell screens (fingers, notifications, panels, the control center, the pairing of grids and displays `Grids`), protocols, udev and drawing stay in the compositor.
- The compositor converts with `to_smithay()` and `to_geom()` of `geom.rs` only at the boundary (both are foreign types, so `From` cannot be implemented) and uses Smithay's geometry types inside.
- The crates do not read the clock: `Policy` and the calendar are given the time and the time zone, and `subline-sysinfo` is given the root path to read, so that tests read a fake file tree.
- `subline-services` holds only the lists and the rules. The settings app reads with async zbus, the compositor with the provider layer's threads.
- config depends on gesture because the config keys of the edge zones and of three and four fingers, and the recognizer's defaults, come from its types.

- `subline-ime` does not depend on the engines' libraries at build time: librime is opened at run time, and mozc_server is a child process. The helper is the one beside the compositor's binary, or else the one in PATH (`program()`).

The package (`-p subline -p subline-settings -p subline-ime`) contains only the compositor, the settings app and the conversion helper.

### Text and languages

- Text that the user sees is kept per crate in `i18n/en.ftl` and `i18n/ko.ftl` (Fluent) and is called with `tr!("key")`, `tr!("key", n = 3)`.
- A crate's `i18n.rs` is the one line `subline_i18n::catalog!()`. It embeds the two files in the binary and generates tests that check that the two languages have the same keys, that every key called exists, and that no key goes uncalled. So keys are always written literally, and where there is a choice it is written with `match`.
- The language is chosen like gettext from `LANGUAGE` → `LC_ALL` → `LC_MESSAGES` → `LANG`, and it is English for a language that does not exist or for `C`. If `appearance.language` is not auto, it comes first. A key missing in Korean is shown in English.
- When the language changes, the compositor discards the home's app list and the per-frame layouts, and the settings app rebuilds its window.
- The keys and values of the config file, the logs and the IPC are not translated.

## The compositor's layers

What the event loop holds is `State { backend, sub }` (`state.rs`). Callbacks borrow the two separately, as in `state.backend.render(&mut state.sub, output)`, and `State` derefs to `Subline`, so the rest of the code takes `&mut Subline`. The backend has to be kept apart for the borrow checker to pass.

Wayland dispatch receives only `Subline`. So requests that need the backend (importing a dmabuf, applying wlr-output-management) are done with `insert_idle` after the dispatch ends. Callbacks that Smithay calls inside the pointer's and the touch's lock (the end of a drag and drop) also only change state and defer recomputing the pointer to idle.

`impl Subline` is split across files. There is one state, so the real boundary is "which fields it reads and writes". The diagram below follows that criterion. The shell screens are the exception: they draw and tick with their own structs and a narrow context ([Shell screens](#shell-screens)).

```mermaid
graph TB
  subgraph entry["Entry"]
    main["main.rs·log.rs"]
    msg["msg.rs subline msg"]
    restart["restart.rs restart in place"]
    priority["priority.rs the main thread's priority"]
  end
  subgraph be["Backends and the device"]
    backend["backend.rs enum Backend"]
    udev["udev/ seat·session·connectors·drawing"]
    headless["headless.rs pixman or --gpu"]
    device["rotation·power·brightness·feedback·haptics"]
  end
  subgraph inp["Input"]
    input["input/ per device kind"]
    kfocus["keyboard_focus.rs"]
    gesture["gesture.rs recognizer output → shell actions"]
    action["action.rs bindings·actions"]
    dnd["dnd.rs"]
    pad["input_pad/"]
  end
  subgraph model["Model"]
    layout["subline-layout"]
    tile["tile.rs"]
    grids["grids.rs"]
    displays["displays.rs Display·Desk"]
    outputs["outputs.rs heads·targets"]
    session["session.rs"]
    settingsrs["settings.rs"]
  end
  subgraph place["Placement"]
    state["state.rs relayout·layout_here·work_area"]
    floating["fullscreen.rs·pip/·drawer/"]
    moves["moves.rs·window_fades.rs"]
  end
  subgraph shellsg["Shell screens"]
    surfaces["surfaces.rs surface table·Here·Cx·Fx"]
    shell["shell.rs view state"]
    screens1["home/·overview/·scene.rs·tiles.rs·empty.rs<br/>dock/·top_bar.rs·status.rs"]
    panel["panel.rs·panel/·notify/·control_center/"]
    screens2["osk/·osd·switcher·launch·chooser<br/>capture_mode·picker·tour·clipboard·symbols·candidates/"]
    modal["greeter.rs·lock/"]
    layers["layers.rs"]
  end
  subgraph drawsg["Drawing"]
    render["render.rs"]
    frame["frame.rs·pacing.rs"]
    paint["text/·bake.rs·draw.rs·parts/·glass/"]
    stages["gpu.rs·turn.rs·shader.rs·capture.rs·screenshot.rs"]
    color["color/"]
  end
  subgraph outside["Outside"]
    protocols["protocols/"]
    ipcrs["ipc/"]
    providers["providers/"]
    portal["portal/"]
  end
  main --> backend --> udev & headless
  udev & headless --> input
  input --> gesture & action --> shell
  input --> kfocus & dnd & pad & surfaces
  shell --> state --> grids --> tile --> layout
  state --> displays & floating & moves
  outputs --> displays
  frame --> backend & stages
  udev & headless --> render --> surfaces
  surfaces --> screens1 & panel & screens2 & modal & layers
  protocols --> state & layers & modal & dnd
  ipcrs --> action & outputs & state
  providers --> panel & screens1
  settingsrs --> state
  device --> input
  stages --> color
```

`protocols/` keeps the Smithay handlers in one file per protocol. The list of globals and the reasons are in [Wayland protocols](design/protocols.en.md).

## State model

```mermaid
classDiagram
  class State {
    backend : Backend
    sub : Subline
  }
  class Subline {
    displays : Displays
    grids : Grids
    protocols, providers, input, gestures
    home, osk, notes, paint : global shell
    pip, drawers, fullscreen, dialogs
    greeter, lock, power, color ...
  }
  class Displays {
    list : Vec~Display~
    at : display in hand
    keyboard, osk, spare, mirrors
  }
  class Display {
    output, builtin, place
    grid : number of the grid shown
    desk : Box~Desk~
  }
  class Desk {
    shell, scene, last_rest
    tiles, dock, top_bar, empty, moves
    highlight, wallpaper, home_baked
  }
  class Grids {
    slots : a GridSlot per number
    remembered : last grid per EDID
  }
  class GridSlot {
    layout : TileLayout
    owner : display it belongs to now
    home : EDID of its original display
  }
  State --> Subline
  Subline --> Displays
  Subline --> Grids
  Displays --> Display
  Display --> Desk
  Grids --> GridSlot
  Display ..> GridSlot : by number
```

The fields that one group of modules uses are bundled into that module's struct (`protocols`, `providers`, `input`, `gestures`, `key_focus`, `launched`, `feedback`). What remains at the top is what several places read (`displays`, `grids`, `settings`, `space`, `recognizer`, `frame`) and the one struct that each feature owns.

### Displays and grids

- **Desk**: all of one display's shell state is a `Desk`, and it is always in its `Display`. The only per-display state is the fields of `Desk`. The shell while there is no display at all is `Displays.spare`, and the first display plugged in takes it. A display is found by its output. Where to look: `displays.rs`.
- **Grids**: every grid is in `Grids` under its number and is never taken out. A display records only the number of the grid it shows. Only a number that has an original display (EDID) recorded is a grid that "exists", and a display plugged in again gets back the grid it remembered. A number that does not exist also holds an empty `Layout`, so a display can stay on it briefly while grids are being settled. Renumbering is `Grids::swap` trading what two numbers hold, and `renumber_grid` (`displays.rs`) changing the numbers the displays record with it: a new place that records a grid number is changed there too. Where to look: `grids.rs`.
- **Settling the grids** is one path (`grids_settle`): decide which display each grid belongs to → switch a display that shows a grid that is not its own to its last own grid, the first grid, or a new grid, in that order → delete grids that have no windows and are not shown. It runs when a display comes or goes, when a grid is handed over in the overview, and when the session is restored. Grids for which the session is waiting for windows are skipped.
- **Space**: in one Smithay `Space`, each display's view position is 2^20 px apart, so one display's cells do not reach another display.
- **Display in hand**: code that does not name a display (switching views, gestures, placement, actions and IPC, the fingers of some screens) reads the one in `Displays.at` through `desk()`, `layout()`, `viewport()`, `insets()` and `mm()`. Input first makes the display the finger touched the keyboard display with `focus_display`, and outside `with_display_at` the display in hand is always the keyboard display. While a finger is down, nothing moves it: the finger's coordinates are points of that display. It does not change merely because the pointer crosses over, and code that looks under the pointer reads the display the pointer is on. `with_display` and `with_display_at` are used only in placement, settling the grids, applying the config, and running effects.
- **Mirrors** are a separate list outside the display list, so the grid, shell, pointer and placement code do not know about mirrors. When drawing, the source's shell elements are scaled and moved, and meanwhile the mirror's output scale is set to the source's so that the damage is right.
- **Display settings**: the backend reports connectors as heads (`Head`) and does only on, off and mode. Scale, rotation, position and memory are in the one place `outputs.rs`, and the arrangement calculation is in subline-config so that it is shared with the settings app. A mode is tested with the buffer the frame will use (the format and modifier gbm chose), and on failure it goes down to X-tiled, then linear: Smithay's `use_mode` tests only with a linear dumb buffer.

### Windows

- **Tiles and the place of a coming window**: the layout holds whatever it is given for a tile as it is. The compositor gives it `tile::Tile` (a window, or `Coming`, the place where the window of a launched app will come). `Coming` is laid by an app opened from the home, by a preset, and by state restore, and the one that lays it gives the time to wait and the app to wait for. `TileLayout` answers with windows where windows are asked for and with tiles where tiles are asked for. A tile's id stays the same when the window comes. What only windows have (configure, fullscreen, dialogs, text input, restore) skips the place of a coming window, and "there is nothing here" is judged by tiles. Where to look: `tile.rs`, `launch.rs`.
- **[Floating windows in a cell](design/grid.en.md#floating-windows-in-a-cell)** keep their places in the split. `Floating` in `floating.rs` tracks stacking order and geometry by tile id, starting with the waiting tile. `Layout::tile_rects_with` computes the other tiles' rectangles with floating windows removed from a copy of the split. When a window returns to its tile, its `FloatState` keeps its last floating rectangle.
- **Where a new window goes**: a new toplevel is in `Subline.unplaced` until its first commit, and at the first commit the one place `window_first_commit` (`protocols/xdg_shell.rs`) decides where it goes among a dialog, picture-in-picture, a drawer, a waiting tile, and the current grid. That is because the app ID and the title are known then. The window's id is also decided then: a window that goes into a tile receives that tile's id.
- **A window's position**: the position recorded in the space is the origin of the geometry for any window (Smithay's convention). The surface starts earlier by the shadow the app drew, and that position is given by `surface_origin` alone. If the drawing side and the hit-testing side each subtract the origin, one of them easily subtracts it twice.
- **Clipping and scaling** use the tile size in each window's user data (`TileCut`). Fullscreen windows have no cut. If the app's minimum exceeds the tile size, the compositor configures it at its minimum. In `render.rs`, `tile_view` clips oversized tiled windows and scales floating windows down proportionally. Rendering and input share the same position and scale. Shadows extending beyond the geometry at rest are clipped too. A window that fits entirely inside stays eligible for scanout.
- **Direct scanout**: only a window's own surface is a scanout candidate. The popups of a grid's windows are drawn above all the windows of that display: the same as pressing finding the popup first. Each display has two dmabuf feedbacks (render side, scanout side) and each window is sent the one that fits.
- **Fullscreen, picture-in-picture and drawers** are unknown to the layout. The compositor takes the window out of the grid and holds it in its own struct (`Subline.fullscreen`, `pip`, `drawers`). The calculation of the rest position and the size is the pure `pip/place.rs` and `drawer/place.rs`. The windows of picture-in-picture and drawers are placed at the front of the space so that frame callbacks and output enter go as for other windows, and `window_at` and `Windows` skip them. Keys are intercepted before `KeyboardOwner::Window` (picture-in-picture first), and pressing elsewhere gives them back.
- Opening and closing a **drawer** only changes the target of a `Reveal`, and putting in and taking out is what removes the window from the grid and adds it. The bar is the shell's and the body is the app's, so it is two rows in the surface table.
- **When windows come and go**: `Subline.window_fades` holds appearing windows, the ghosts of closed windows, and morphs. A ghost takes the surface's whole renderer state, so the texture remains. When a client disconnects all at once, the wl_surface goes away before the toplevel, so a hook attached to the surface first takes it before that. In headless, which draws on the CPU, the texture reads the client's memory, so the pixels are copied at that time. A ghost is not in the space and receives no input and no frame callbacks.
- **Showing a move**: the map of a cell move, the fade of a grid switch and the glow at the end are `Desk.moves` per display. The bright cell of the map is the current cell minus the view's motion, so it is not moved separately. The dip gives `subline_motion::dip` to the camera from the remaining distance, and what does not dip (the overview's list, picture-in-picture) reads `Camera::view_zoom`. A move with no further cell to go to goes through the one `move_blocked`, whether by key or by finger.
- **Arrangement**: the format, `describe` which writes one grid as a document, and the version are `arrangement` in `subline-layout`. `arrange.rs` does `layout` and `arrange`: it changes things only after checking the whole document as a `Plan`, and while changing, tiles go with springs on every display through `tiles_change_everywhere`.
- **Placing**: `open.rs` does `open` and `move-window`. Every tile going to a cell passes through the one place `tile_place`, which keeps the cell and the window each grid was looking at, and the launch of `open` waits with a waiting tile (a cell) through `launch_into` of `launch.rs` or with `drawer_await` of the drawer (a drawer). The order in which a window is matched at its first commit is the one place `window_first_commit` in `xdg_shell.rs`.
- **Window events**: a window's place is asked in the one place `window_place`. `window-changed` is emitted by `windows_told`, called from `relayout` and when a title changes, by comparing with the title and place it told last time (`told`). Every waiting tile ends with `coming_remove`, which emits `launch-ended` with the reason.
- The per-app rules of **grid presets** (a terminal's session and directory, an editor's folder) are the one place `app_rule` in `preset.rs`, called by `fill_records`. It asks other programs, so it is not called from the event loop: saving writes the file on a thread and answers through the channel of `Saves`, and `subline msg layout` calls it in the CLI process.

### Focus and surfaces

- **Keyboard focus**: who has the keyboard is decided by `keyboard_owner()` alone (lock > exclusive layer > shell text field > an on-demand layer chosen by pressing > a picture-in-picture or drawer window > window). `relayout` only records the focused window, and `keyboard_focus_update()` gives the wl_keyboard focus. When the focus changes, `pointer_refocus()` sends the pointer focus again by a hit test at the cursor's position. Where to look: `keyboard_focus.rs`.
- **Hit testing** is `surface_under` alone: only the lock surface while locked, otherwise overlay → picture-in-picture → top → windows (popups first) → bottom and background. Above a fullscreen window, top is left out.
- **Layer surfaces** are stored in Smithay's `layer_map_for_output` and subline does not hold them separately. While the top bar is visible, surfaces on the top side are lowered by its height, and `insets()` adds the layer map's remaining area on the four sides to the top bar's height.
- **Protocols**: `Protocols::new` creates all the globals at startup and keeps Smithay's state in `Subline.protocols`. The dmabuf global is created only by backends that can import. What Smithay does not have or does not fit (wlr-screencopy, wlr-foreign-toplevel-management, input-method-v2, ext-idle-notify) is hand-written dispatch. The names of the globals are listed in `GLOBALS` and a test compares them with the registry. Privileged globals are hidden from security-context clients (`unrestricted`).
- **Drag and drop**: an app's drag is done by Smithay's `DnDGrab`, and what subline adds is `Subline.dnd` alone. The drop target is overlay → none if the shell covers it → `pointer_under`. Cancellation is gathered into the one `dnd_cancel`.
- **Modal**: the greeter and the lock are one modal state (`modal()`, the lock first), and input, the home, gestures and the surface table all look at it. The greeter and the own lock use `Layout` in `lock::auth` for both drawing and hit testing. Only the length of the password is passed to `Form`.
- The phases of the **lock** are one enum (`lock::Phase`: unlocked, unlocked and fading, locked). Locked holds what fills the place (`Holder`: own, client, waiting, standing in, broken) and whether it has been shown on every display. It is "locked" only after every display has shown a locked frame, and then the client hears `locked` and the policy hears `LockShown`. If the locking client dies, the built-in lock stands in, and if the built-in lock panics, it stays locked in black. Where to look: `lock/`.

### State per feature

- **Power**: `Subline.power` has the policy `subline_power::Policy`, one timer for the next idle step, and the command queue to the logind thread. Every event enters the policy through `power_event`, and effects are done in the one place `power_do`. Where to look: `power.rs`.
- **Screen color**: `Subline.color` has the `Fade` going to the target, what the hardware can do per display, and the clients' gamma ramps. What to show the matrix with (`Path`) and where to put the curve (`Curve`) are each decided by one method of `Hardware`. Where to look: `color/`.
- **Vibration and sound**: the parts of the shell say only what happened as a `feedback::Cue`, and `Cue::outs` looks at the config and decides the vibration, the sound and the event. So the switches and the IPC events follow by themselves.
- **Key sounds**: one thread of the provider layer keeps one stream open to the sound server and mixes into it. It connects with libpulse's simple API, and opens `libpulse-simple.so.0` at run time so that the build needs nothing more (like libpam). The `pipewire` crate is not used because it needs libpipewire and bindgen at build time.
- **Timers**: `Subline.countdowns` measures with time since boot and leaves wall-clock time in the file. The event loop's clock stops during sleep, so it is armed again after `PrepareForSleep(false)`. A file that could not be read is moved aside and not overwritten.
- **Ongoing**: `ongoing.rs` makes recording, timers and progress notifications into one list. Only when there is a place where the time is visible does it schedule a redraw at the moment the visible text next changes.
- **Input languages**: `Subline.languages` (`languages/`) has the list, the language now and what is being composed. `Subline::compose` (`languages/compose.rs`) is the one way from a key to text, shared by hardware keyboards and their repeat, the on-screen keyboard, the shell's fields and the lock screen. Accents are in `accent.rs`, the link to the conversion engines and what they compose in `engine.rs`, the keymap with the layouts as groups in `keymap.rs`. The shell's field changes only through `field_to`, which first commits what was composed.
- **Candidates**: `Subline.candidates` has the one set of candidates shown, given by Hanja (`hanja.rs`) or a conversion engine (`Provider`). Whether they are the list by the cursor (`list.rs`) or the strip over the on-screen keyboard (`strip.rs`) is decided in the one place `candidates_view`. The shell does not choose among an engine's candidates itself: it asks with `Asked` for the one pressed or for how many it needs, and replaces them whole when the answer comes. The list while a field of the shell's is typed in has to lie over the panels, so it is a surface of its own (`FieldCandidates`). Where to look: `candidates/`.
- **Looks**: `subline-look` has the palette, the parts, the current look (`pal()`, `generation()`) and the file format. The `looks!` table in `builtin.rs` supplies the groups, display order and files for built-in looks. A built-in look is the same TOML as a user file and must list every color and part (a test breaks if one is missing). The compositor's `looks.rs` chooses and watches, and screen code only calls the parts in `parts/` and does not look at a look's values directly.

## Rules

These are the rules that the types cannot yet keep. In debug builds `verify_invariants()` (`invariants.rs`) checks them at the end of `reposition`, `grids_settle`, `add_display`, `remove_display`, `session_start` and `relayout`, and if any is broken it writes down all the broken rules and panics. In release builds it does nothing. If you change a rule, fix `invariants.rs` and this table together. The goal is to move the rules into types.

| | Rule | What keeps it |
| --- | --- | --- |
| 1 | If there are displays, `Displays.at` points to one of them. | Checked |
| 2 | Outside `with_display_at`, the display in hand is the keyboard display. A new window goes to the grid that the display in hand shows. | Checked (the first half) |
| 3 | No two displays show one grid, and each display shows a grid that is its own. | Checked |
| 4 | Each grid's model is sound (`Layout::check`). If you change `tiles`, call `sync()`. | Checked |
| 5 | A window is in only one place: one of a grid, the dialogs, picture-in-picture, or a drawer. Every window placed in the space is in one of them. One drawer is out on a display. Every grid that has windows has a plugged-in display. | Checked |
| 6 | A display is in the list once, displays that have a position and mirrors do not overlap, and a mirror's source is a display that has a position. Each display remembers one grid. | Checked |
| 7 | `Layout.cell`, the cell positions of `Desk.scene`, and `Desk.last_rest` are right only after the same display has been laid out again. | Cannot be checked |
| 8 | The only per-display state is the fields of `Desk`. The recognizer, `gestures`, `shell_touch`, the shell pointer and the home's scroll are global, and that is right because input calls `focus_display` first. | Types |
| 9 | `Shell` (view, dock, panel) is per display as a whole and `Home` is global as a whole (only the baked textures are `Desk.home_baked`). | Types |
| 10 | Code that changes the model (grids, window sizes, focus, view) calls `relayout`. When only motion changes, `reposition` moves only the window positions. Configure, IPC focus notices and saving the session are done only in `relayout`. | Convention |
| 11 | What the tiles share is `work_area()`, that is, the rectangle of the view minus `insets()`, and tiles are placed inside it inset by the gaps (`Gaps`). Only the layout knows the gaps: the compositor converts mm to pixels, gives them with `set_gaps`, and uses the positions `arrange` gives. The size that converts the spacing between cells and the fingers to pixels is the view size. | Convention, test (`Layout::check`) |
| 12 | The per-frame layout (`surfaces::Memo`) is used only while the frame and the count of redraw requests are the same. Code that changes what is laid out without a redraw calls `layouts_changed()`. | Convention |
| 13 | The drawing, claim and tick orders of the surface table are exactly as written in the table (a later tick reads what an earlier tick moved). | Test (`the_orders_are_todays`) |
| 14 | Every config key the compositor reads is in the config table. Actions are in one table only (`subline_ipc::Action`). | Test (`every_key_the_code_reads_is_a_knob`), types |
| 15 | The shell rasterizes or bakes only what changed ([Baking](#baking)). | Tests (`home_is_drawn_once_and_moved_until_it_changes` and others), `tools/bench.sh` |

## Flows

### Input

```mermaid
sequenceDiagram
  participant B as Backend
  participant I as input/
  participant R as Recognizer
  participant G as gesture.rs
  participant S as Surface table
  B->>I: InputEvent
  I->>I: keys go to key_input
  I->>R: touch: normalized to 0..1, rotation applied
  R->>G: Forward, SwipeBegin, Edge ...
  G->>S: Forward goes to surfaces_touch in claim order
```

**Device kinds**: `process_input_event` (`input/mod.rs`) only dispatches, apart from taking only keys when the screen is off. The keyboard, the device's buttons and function keys (`device_keys.rs`), the pointer, the touchscreen, device settings (`devices.rs`), touchpad gestures, continuing a scroll at the edge, the lid and tablet mode (`switch.rs`), the pen (`tablet.rs`), and the IPC's fake pen (`synthetic.rs`) each have their own file.

**Key path**: `key_input` sends a pressed key to `key_pressed` and a released key to `key_released`. Where the release goes and the repeat are decided in one place by where the press went (`Press`), so a released key always goes to where it was pressed. The order in `key_pressed`:

1. System keys (`system_key`: switching VTs, leaving the session, turning shaders off, Esc during a drag)
2. Lock: to the lock client, without bindings
3. Edge mode (`edge_mode_key`): it has the direction keys and the rest, and at another binding it closes and passes it on
4. A surface that inhibits shortcuts (keyboard-shortcuts-inhibit): straight to the app
5. A sheet open over the shell (`sheet_key`): the window switcher comes before bindings, other sheets get only keys that have no binding
6. The open Hanja list (`hanja_key`): of the keys without a binding, those that choose and turn pages. Any other key closes it and goes on
7. App shortcuts (`portal/shortcuts.rs`)
8. Bindings (`action.rs`). If the keyboard owner is a layer, straight to the app after this
9. The shell's keys (`shell_key`: an open panel, the home (in an empty drawer too) and the overview)
10. Text (`text_key`): the owner (`text_owner()`) is one of the shell text field (always the built-in Hangul), an external input method, the built-in Hangul, and the app.

If a grab disappears while holding a key, the release of that key goes to the app: the app has to let go of the modifier that the input method gave back.

**Touch**: there is one recognizer and it uses the display's physical size (mm). Edges and swipes are turned into shell actions by `gesture.rs`, and `Forward` goes in the claim order of the surface table, where the first to claim has the finger. Cancellation (the backend's, and also `CancelApp`, with which the recognizer takes back the app's fingers) passes through the one `surfaces_touch(Cancel)`, so a new surface only has to answer `Cancel` in its `claims`.

**Pointer**: whose it is under the pointer is asked in the same claim order as touch (`shell_surface_at`, and `covers`, which does not change state). If it is the shell's, the left button is imitated as a finger, and the wheel and the right button are taken by that surface or by no one (they do not go to the window below).

**Middle-button scrolling** applies `mouse.middle_pan` only when the mouse has no explicit mapping for its middle button. Releasing without dragging sends a middle click. Dragging converts mouse motion into scroll events while keeping the pointer coordinates fixed.

**Touchpad**: `Touchpad` of `subline-gesture` turns libinput's swipes and pinches into the recognizer's output and sends them down the same path as three and four fingers on the screen. The rest goes to apps through pointer-gestures.

**Continuing a scroll at the edge** is done inside the pointer's scroll path. The finger's position is read, only while the setting is on, from the touchpad's event node, read-only and beside libinput. logind does not hand out the same device twice in one session, so the node is opened directly, and the permission is a udev rule that gives `uaccess` to touchpads only (`tools/session/71-subline-touchpad.rules`).

**Remappers** (kanata, keyd) are told apart by device name in `devices.rs`. They cannot be told apart by `/devices/virtual` in sysfs: the panel's touchscreen and Bluetooth keyboards (uhid) are under it too.

While the **input pad** is up, fingers that touch that display do not pass through the recognizer or the display focus. The keyboard part goes to the OSK, and the touchpad part goes to the pointer through the pure state machine `input_pad/trackpad.rs`.

### Frames

```mermaid
sequenceDiagram
  participant C as Commit·input·IPC·vblank
  participant F as frame.rs
  participant B as Backend
  C->>F: queue_redraw or request_redraw
  Note over F: frame_schedule: (time taken + margin) before the next vblank
  F->>F: frame_begin: the clock and tick_motion
  F->>B: stages: rotation capture, screenshot, client capture
  F->>B: render
  F->>F: frame_rendered: instrumentation, glyph cache
  B->>F: frame_shown: vblank
  F->>F: presentation and frame callbacks
```

- **When to draw** is decided per output by `frame.rs`, and the backend only draws. The stage of each output is one enum (`Stage`: idle, waiting for the moment before vblank, drawing on the next turn of the loop, on its way to the screen).
- **Priority**: a session on the device asks RealtimeKit to raise its main thread to nice -15 (`priority.rs`). A build in a terminal is in the session's own cgroup and would share the CPU with it evenly, so input and frames would come late. Apps and the other threads stay at 0. Real-time scheduling is not used: past its limit of CPU time the kernel kills the session. Without RealtimeKit it runs as it is.
- **Pacing**: `pacing.rs` decides, per display, how long before vblank to draw from the time recently taken and a margin. While the shell is moving by itself it is always immediate. The values and the reasons are in [Frames](design/frames.en.md).
- **One frame**: `frame_begin` (the clock `self.frame` and `tick_motion`, once per turn of the loop) → stages (rotation capture `turn.rs`, the shell's shot `screenshot.rs`, screen copy `capture.rs`. They read with the same `ReadBack`) → `Backend::render` (GLES applies rotation and the screen shader with the one `GpuStages::frame`) → `frame_rendered`.
- **Drawing in udev**: CRTC color properties (only when they change) → shell elements → rotation → the screen shader and color stages. A shader in which each pixel reads only its own position passes on the damage of the frame below as it is (`Prepared.local`), otherwise the whole frame is redrawn.
- **Frame callbacks** go only to the windows, layer surfaces and lock surfaces placed at that display's view position when the frame was shown. A window that is on no display receives none (one that is being shared receives the main display's). A window commit redraws only the display the window is placed on and its mirrors.
- **Where udev sits** is the session's seat and that seat's first GPU (a card with a render node first). Smithay's udev watch does not filter cards that appear after startup by seat, so hotplug follows only those of its own card.

### Config, displays, IPC, session

- **Config**: `config.toml` is looked at every second (`file::Watch`), and when it changes, `Settings::parse` → `settings_apply` fixes everything at once. Keys that were renamed or removed are not read: such a key in an old file gets the unknown-key warning.
- **What the watch looks at** is the path with links followed, the inode, the mtime and the length. NixOS home-manager replaces the config file with a link into `/nix/store`, and the files in there all have an mtime of 1, so mtime alone misses it.
- **Writing** is `file::write_atomic` (write to a temporary file beside the target with links followed, with the old permissions, and sync → rename), and editing one key is `subline_config::edit` (toml_edit), so hand-written formatting remains.
- **Files the user chooses by name** (looks, lock styles, keyboard shapes) are one `file::Folder` per kind, and only the format is read per kind. The chosen one is watched by `file::Chosen`, and the warning for a broken file is given only once.
- The right-hand side of a **binding** (an action name, `spawn:`, `cell:`, `grid:` …) is read and written by `bind::Bound`, which the compositor, the settings app and the tour share.
- **Displays**: udev change → `scan` → `outputs_plugged` → target calculation → `outputs_apply` (off → on → mode → scale, rotation, position) → `add_display` → `grids_settle` → `relayout`. The file, the IPC and wlr-output-management take the same path.
- **IPC**: JSON lines on a Unix socket. The socket is bound under a hidden name, starts listening, and is then moved to its own name, so if the name is visible it can be connected to. `State::handle_request` does the requests that need the backend and `Subline::handle_request` dispatches the rest. Queries (`kind()`) do not cause a redraw. Events are queued per connection and a subscriber that is far behind is disconnected: a subscriber that does not read does not make the compositor wait.
- **Session**: `session.rs` writes the arrangement of every grid to `~/.local/state/subline/session.json` whenever it changes, and at startup places that arrangement with `arrange_tiles` of `arrange.rs` (this is before the grids are placed on displays, so settling and checking are done at the end of `session_start`). The format and the rules (`reopened`, which chooses the windows to bring back, swapping places by title, launching the same program once each) are `session` in `subline-layout`, and the compositor has the file, the timer, and launching apps (`comings_keep` of `launch.rs`, which also opens the time for swapping by title). The systemd and D-Bus environment is `session_env.rs`, and X11 apps are `xwayland.rs` (xwayland-satellite).
- **Restart**: `Subline::restart` writes the arrangement right away and stops the loop (the answer goes out before that). When the loop ends, `main` detaches the listening sockets of Wayland and the IPC (`Listening` of `listening.rs`) and gives them to `restart::run`, and `restart::run` ends the helper processes, closes the seat, makes the descriptors other than those sockets close-on-exec, and execs the installed file with the original command line and environment. The new image knows through `restart::restarted()` and listens on the sockets it was passed (`restart::passed_display`, `passed_ipc`). The state passed on in memory is the one `restart::Carried`: a module that has something to pass on puts its share there (the history of `clipboard.rs`, the processes of the windows that `launch.rs` uses).

## Data provider layer

The system values that the shell shows are kept by `providers/` in `Subline.providers`, one snapshot per domain. Outside services are met only through this layer's threads, and the compositor thread does not wait on D-Bus.

- **One fact is read from one source**: battery and brightness from sysfs, Wi-Fi from NetworkManager, Bluetooth from BlueZ's signals, airplane mode from rfkill, time remaining from UPower, audio from `wpctl` and `pw-dump`, logins from other machines and idle locks from logind's signals. So the top bar and the control center do not show different values.
- **The consumer decides the interval**: when a consumer (`Consumer`) reports how many are visible through `providers_watch`, `Interest` picks the most frequent interval per domain. If no one is looking, nothing is read, and while the screen is off or locked, even an open sheet does not count as looking.
- **Commands** are `providers.send(SystemCommand)`, and the control thread reduces those that arrived at once (for brightness and volume of the same kind, only the last). Only the domain a command changed is read again, and a redraw happens only when there is a consumer of the changed domain.
- **Threads**: control, BlueZ (signals, no polling), remote logins (logind's signals), logind's idle locks (signals), the sampler (sysfs and /proc), media and media commands, calendar, tray, logind, ambient light, key sounds. They are divided so that a slow service does not hold up sampling and a late player does not hold up other commands. Commands that take time until the device answers (connecting, pairing) are left to a thread each.
- For **media**, the connection that receives signals and the connection that asks the players are separate: replies also pile up in the unfiltered signal queue, and when it is full, the reply to a question cannot be received.
- **When the bus goes away**, that thread ends and the last value remains. It does not reconnect: the bus daemon coming up again is the same as the session ending.

**Portal**: one thread of `portal/` exposes the backend on the session bus, with one file per interface. What it receives goes to the compositor over a calloop channel, and what needs an answer comes back over the reply channel carried in the request. Choosing what to share of the screen comes not through the portal but through the IPC (`choose-share`).

## Shell screens

### Surface table

What the shell stacks on a display is one table in `surfaces.rs` (`SURFACES`). Each row has a place (`SurfaceId`), a perf part name, a claim rank and a tick rank. Drawing, fingers, ticks and whether something is moving go around this table, and for each place a `match` calls each screen's methods. They are not trait objects because the number of screens is fixed. While a modal is up, only the modal, the OSK and the cursor take part.

| Place (front to back) | File |
| --- | --- |
| `Cursor`, `DragIcon`, `Osd`, `Switcher` | `cursor.rs`, `dnd.rs`, `osd.rs`, `switcher.rs` |
| `EdgeMode`, `Chooser`, `Capture`, `Picker` | `edge_mode.rs`, `chooser.rs`, `capture_mode.rs`, `picker.rs` |
| `FieldCandidates` | `candidates/` |
| `Join` | `control_center/join.rs` |
| `Overlay` | `layers.rs` |
| `TopBar` | `top_bar.rs`, `ssh_menu.rs` |
| `Panel` | `panel.rs`, `panel/`, `notify/`, `control_center/` |
| `Banner` | `notify/view.rs` |
| `Launch` | `launch.rs` |
| `Tour` | `tour.rs` |
| `MoveMap` | `moves.rs` |
| `Candidates` | `candidates/` |
| `Osk` | `osk/` |
| `InputPad` | `input_pad/` |
| `Modal` | `greeter.rs`, `lock/` |
| `Dock` | `dock/` |
| `Pip` | `pip/` |
| `DrawerHome` | `drawer/launcher.rs`, `home/at.rs` |
| `DrawerBar`, `Drawer` | `drawer/` |
| `Fullscreen` | `fullscreen.rs` |
| `Hints` | `dock/hints.rs` |
| `Top` | `layers.rs` |
| `Home` | `home/` |
| `Cover` | `empty.rs` |
| `Tiles` | `tiles.rs` |
| `Overview` | `overview/` |
| `Windows` | `render.rs`, `focus.rs`, `window_fades.rs` |
| `Bottom`, `Background`, `Wallpaper` | `layers.rs`, `wallpaper.rs` |

The order in which fingers are received first (the claim rank) is in `SURFACES` and differs a little from the drawing order: a banner is drawn under the panel but receives fingers first. The input pad (`InputPad`) has no claim rank and receives fingers before the recognizer.

### Telling a screen about the display

- `Here` is the values of that display for this frame or event (the output, the view rectangle, `insets`, mm, the frame time, whether it is the main, keyboard or touch display, the grid shown).
- `Cx` adds to `Here` what a screen only reads (that grid's `Layout`, the config, the loop) and the list of effects, and `Draw` is the renderer, the glyph cache (`Paint`), the icons and the scale.
- `Subline::parts(here, f)` splits `Subline` into that display's `Desk`, the `Cx`, and the state the screens share. A screen changes only its own state and writes the rest down as `Fx`, and when `parts` ends, `Subline` does them in the order written.
- `Scene` (`scene.rs`) is how a display's grid looks through the camera (the windows' positions, the overview's spread, the list of cells, the drop target) and is made once a frame as `Desk.scene` (`Scenery`).
- The screens have `render`, `tick` and `animating` on their own structs. The fingers of the overview, the tiles, the home, the OSK, the layers and the lock are `impl Subline` on the display in hand: the home's fingers touch the shell's text field, the empty cell cover, the dock, launching apps and writing the config, so separating them with `Cx` takes many effects.

### Panels

The container of the panel that comes out from under the top bar is `panel.rs`, the position calculation is `panel/place.rs`, and where the shell touches each display's panel (`with_panel`, which gathers what the pages read, ticks and watching, keys and the wheel) is `panel/shell.rs`.

- **Pages** (`PageId`) are an enum, so `page_size`, `page_input` and `page_elements` dispatch per page. Drawing is generic over the renderer, so they cannot be kept as functions in a table. A vertical drag that the page does not take moves the panel in the container, and an Esc that is not used closes the panel.
- **View state** (`NotesView`, `CcView` …) is in the per-display `Panel`, so panels opened on two displays have their scroll and fingers separately.
- **The notification center's tabs** are in the table `TABS` of `panel/tabs.rs`, one row each (page, IPC name, title, the setting that turns it off). Adding a tab is one row of the table, one `PageId`, and one branch of the dispatch. A page module is divided into a pure `layout` and input and drawing.
- The fingers of the **ongoing strip** (`panel/ongoing.rs`) hold the row touched by what it is (`Spot`), so that even if a row ends or the order changes in between, a different row is not pressed. A notification chosen with the keyboard is also kept by what it is (`Chosen`), not by its position.
- The rules of **notifications** are methods of `Notes` and `NotesView`. Progress notifications are held in `Notes.ongoing`, apart from the list, and change in place.
- The tiles of the **control center** are the table `TILES` of `control_center/tiles.rs`, and the header buttons, the sliders and the power menu are the tables of `items.rs`. The names and order of the tiles are `subline_config::ControlTile`, so the settings app also `match`es on it. The hotspot password is of type `Passphrase`, so it does not appear in logs.
- **Clipboard history** is held by `Subline.clipboard` (in memory only), and it reads the text on its own thread at the idle after `new_selection`. A selection that the shell holds (`field::ShellSelection`) does not enter the history.
- **Symbols and emoji** (`symbols.rs`, `panel/symbols.rs`) read their table when the panel opens, and `Paint::faced` limits how many characters one frame draws for the first time. Once every such panel is closed the glyph cache is dropped.

### Shell kit

- **Motion** (`subline-motion`): `Motion`, `Slide` (`aim` changes the target while carrying the velocity), `Scroller` (1:1 drag, rubber band, fling, wheel), `Reveal` (0 hidden ~ 1 fully out), `Camera`. Every scrolling list of the screens is a `Scroller`. The rules of common interaction are in [Common interaction](design/interaction.en.md).
- **Fingers** (`touch.rs`): `TouchTrack`, `Claim<T>` for a held finger and what it is over, `LongPress`. The feel values are passed by the caller: the kit made only the code one, not the values.
- **Dimensions**: spacing (`SPACE_*`), row heights (`ROW`, `ROW_TALL`), the share that goes past an end (`GIVE` …) and the long press time are `theme.rs` of `subline-desktop`. Screen files do not keep their own `PAD`. Dimensions inside a part and sizes set in mm stay as they are.
- **Colors and parts**: colors are `look::pal()`, the parts that the look decides are `parts/` (one file per part), and glass plates are `glass/` (the GPU redraws what is behind blurred, and pixman leaves the fill as it is).
- **Drawing helpers** are `draw.rs`, what is baked and shown as a texture is `bake.rs`, and glyphs are `text/`.
- **Process globals**: the pace (`set_pace`) and the damping (`set_damping`) of reduce motion are the same values read by every spring. They are values set once and then used, so passing them as arguments only lengthens the call sites. The tests that change those values are their own test file, so they do not run in one process with other tests.

### Baking

- **Glyphs and shapes** are held by `Paint` by content. A large rounded plate whose size keeps changing is two ends cut from a small shape and a solid middle, so it is not rasterized per size. The pictures of the top bar and the system tab are made as SVG and rasterized once per state and scale.
- **The home** is two textures per display. Layers are baked once each into the strip texture in the order they cover one another, and scrolling and the keyboard only move and crop. Where it fades, one screen-sized texture is drawn faded: if the layers are faded separately, the overlapping places come out different. It is baked again only when the visible content changes.
- **The on-screen keyboard** is two textures the size of the board (body, glyphs). A pressed key is drawn between them, so they cannot be baked into one. While it is down, the glyphs of all layers are rasterized ahead of time a little at a time.
- **The empty cell cover and the background** are one texture each. The background image is read on a thread outside rendering and fitted to the screen size once.
- `Baked` holds a `mem::Counted` by kind when it is made, so `subline msg mem` knows the count and the bytes per kind without going around the caches.

## Settings app

```mermaid
graph TB
  main["main.rs"] --> window["window.rs sidebar·search·page stack"]
  window --> search["search.rs"]
  window --> pages["pages.rs page table PAGES"]
  pages -->|knobs::page| knobs["knobs.rs one setting → row"]
  knobs --> rules["rules.rs rows that follow other settings"]
  pages -->|build| custom["page modules"]
  pages -->|build| system["system.rs system bus pages"]
  custom & system --> widgets["widgets.rs·ui.rs"]
  knobs & custom --> file["file.rs config.toml queue·watch"]
  system --> bus["bus.rs zbus"]
  custom --> ipcs["ipc.rs → subline-ipc"]
  file --> config["subline-config"]
```

- **Pages**: `PAGES` is the sidebar order, and each entry has a group (`Section`) and a `build` function. The pages of one group are contiguous (a test). A page that has only setting rows is `knobs::page`. Parts that can be computed without widgets (the hit testing of edge zones, display arrangement) are kept as functions that tests call.
- **Setting rows**: `knobs::row` makes one `Control` per kind and does writing, reset to default and following the file only once. Feel values go in the folded rows of `pages::FOLDED`, and the rules by which a row is dimmed or hidden are all in `rules.rs`.
- **System pages** are made with `system::page`: it takes care of the "no bus" placeholder, a watch of which only one runs at a time, and the interval timer while visible. Widgets that the user changes are filled at once inside `fill()` after all the reading is done.
- **Models**: the parts computed without GTK are in submodules beside the page, with tests (`displays/model.rs`, `wifi/nm.rs` …).
- **Names**: the page passed to a handler is `this`, the flag while filling is `filling`, reading and showing is `refresh`, and showing only is `render`. Failures are reported by `Ui::report`.
- **Writing** is `file.rs`, and after writing it notifies with the IPC `SettingsWritten`.

## Tests

The layers of tests and the tools are in [Testing and verification](testing.en.md).

## Terms

One word being used with two or more meanings is the biggest reason code is hard to read. New names follow this table too. The hierarchy of windows is **Grid > Cell > Tile**, and apart from it there is the **home**.

| Meaning | Name to use |
| --- | --- |
| A numbered grid | **Grid** (`Grids`) |
| A cell of a grid | **Cell** (IPC `cells`, binding `cell:x,y`, config `[grid]`). It is not called a workspace |
| A cell's position | **CellAt**: the column (x, right is +) and the row (y, up is +) from the middle cell. `subline_layout::cell_at`, and going to and from the cell's order (index) is `CellAt::of` and `index` |
| The cell being looked at now | **current cell** (`current_cell`, `go_to_cell`) |
| One place that shares a cell | **Tile** (a `Window` or a `Coming`). window only when speaking of a window. `windows()` of the layout means tiles |
| The tile where the window of an opened app will come | **Coming**, and the picture on it is a card |
| The layout inside a grid | **Layout** (`Layout<W>`, `TileLayout`). Placing the windows again is `relayout` |
| A window above the other tiles of its cell | **Floating window** (`toggle-floating`, `floating-terminal`) |
| The document that records the arrangement of grids | **Arrangement** (`ArrangedGrid`, `ArrangedCell`, `ArrangedWindow`; requests `layout`, `arrange`). It is different from `Layout::arrange`, with which the layout gives rectangles to a cell |
| The division of one cell's tiles | **Tiling** (`Tiling<W>`). What differs by the way of dividing (rectangles, seams, adding and removing, shares, the place to put on a side) is answered by this |
| The way a cell divides its tiles | **tile mode** (`TileMode`: `bsp`, `main`; config `tiles.mode`, action `cycle-tile-mode`). It is different from the layout of the whole grid (Layout) |
| The tile that keeps its share, the tiles that divide what remains evenly | **main tile**, **rest** |
| The line between tiles | **seam** (`Seam`). One that is dragged to change shares (`Split`) and one that only lifts (`Fixed`) |
| The space left empty between tiles and at the edges | **gap** (`Gaps`: `tile`, `edge`; config `tiles.gap_mm`, `tiles.edge_gap_mm`). It is different from the spacing between cells in the overview (`overview.gap`) |
| The share a tile takes of the cell, before the gaps are taken in | **part** (`tile_parts`, `part_at`). The place it occupies on the screen is `tile_rects` |
| The place where a lifted tile will land | **Landing**. `Layout::landing` makes it from the tile under the finger and the zone (`Zone`) |
| The shell's view state | **View** (`Cell`, `Overview`, `Home`). The usual view is the "cell view" |
| The stage of the overview that shows the whole grid | **whole** |
| One screen (a monitor, a panel) | **Display**, a connector the backend knows is a **Head**, and Smithay's is `Output` |
| The shell state of one display | **Desk** |
| The display read by code that does not name a display | **display in hand** (`Displays.at`) |
| The main display | **main**. Only the built-in panel (`builtin`) turns with the accelerometer |
| The visible rectangle, the rectangle where windows are placed | **Viewport**, **work area** (with `insets()` subtracted) |
| The place where the view rests | **rest**. `settled` means only whether the motion has stopped |
| A finger that a shell screen has taken | **claim** |
| The shell strip at the top of a display | **TopBar**, top bar. A bare `bar` is a bar in a picture |
| The scrolling part of the home and the place of one app | **Sheet**, **Slot**. What was found other than apps is **Found** |
| What a panel shows, a tab of the notification center | **page**, **tab**. What a tab shows is a page |
| A sheet that comes down from under the top bar (notification center, control center, clipboard history) | **Panel**, and the screen inside it is a **Page** (`PageId`). The notification center is a Panel that holds its pages as tabs |
| A tile of the control center | **Tile** (`ControlTile`). It is different from a tile of the grid |
| What a long press on a tile opens, the `−` value `+` row inside it | **Detail**, **step row** |
| What the recognizer's gestures move in the shell | **Gestures**. An app's drag and drop is **dnd** |
| The twelve zones made by dividing the four edges into three each | **edge zone** (the name is the edge followed by the position, as in `top.left`) |
| What an edge zone does | **edge action**. It has stages, so it is different from `Action` |
| The rungs and the judgment of the distance dragged from an edge | **ladder**. The value the picture follows is **depth** |
| What is bound to a key or a gesture | **Bound** |
| The owner of the keys, the owner of the keyboard focus | **TextOwner**, **KeyboardOwner** |
| The gestures of the physical touchpad | **PadGestures**, and the recognition is **Touchpad** |
| A scroll continuing at the edge of the touchpad | **edge continue**. It is different from libinput's edge scrolling |
| A touch display as a keyboard and a touchpad | **input pad**, and its touchpad is the **Trackpad** |
| The on-screen keyboard's set of layouts, file format, page, visible keys | **style**, **shape**, **page**, **layer** |
| Where one language's letters are on the on-screen keyboard | **board** (`crates/osk-layout/languages/`) |
| One entry of `keyboard.languages`, the way keys become letters | **source**, an input language. **method** |
| Text laid out to choose from | **candidates**. By the cursor they are the **list**, in one row over the on-screen keyboard the **strip** |
| The greeter and the lock | **modal** |
| What fills the lock's place, unlocking, the appearance, a drawn piece | **Holder**, **Unlock**, **style**, **Item** |
| What decides the screen, the lock and sleep | **policy**, and the compositor side is **Power** |
| The colors and part shapes of the whole shell | **Look** |
| The color shown on the screen | **grade**, going there is a **fade**, the matrix's place is the **path**, and the curve is the **curve**. The shell's highlight color is accent |
| Calling for a window without the right to come to the front | **attention** |
| The last appearance of a closed window, a window appearing | **ghost**, **appearing** |
| Moving from the drawn rectangle to the placed rectangle | **morph**. Rotation is **turn** |
| One window covering the whole display | **fullscreen** |
| A window floating in a corner outside the grid | **pip**, picture-in-picture |
| The place that keeps one window outside the grid | **drawer**. Opening and closing, and putting in and taking out, are different words |
| The guide tried out on the shell | **tour** (inside the shell), **tutorial** (the steps and progress, the name seen from outside) |
| Exec'ing the binary again in the same process | **restart**, and an attached process is a **helper**. A socket handed over is **kept**, and on the receiving side **passed** |
| A domain of system values and the side that looks at it | **provider**, **Consumer** |
| A picture the shell takes, a copy a client asks for | **shot**, **capture**. What the taken picture contains is the **Rendition** |
| The sheet for choosing a screen share, the sheet for picking a color, the cover for choosing what to capture | **chooser**, **picker**, **capture mode** |

## Comparison with the reference compositors

This is the gist of a comparison with the compositors referred to (niri, cosmic-comp, pinnacle, Smithay's anvil) ([Projects referred to](../NOTICE.md)).

- **Splitting the state**: niri and pinnacle are also `State { backend, state }`.
- **Per-display state**: the reference compositors all take "which display" as an argument (niri's `Layout → Monitor → Workspace` tree, cosmic's `WorkspaceSet` per output, pinnacle's output user data). subline puts the `Desk` in its `Display`, and only the display in hand remains as a hidden argument.
- **Ownership of grids**: moving on unplug and giving back on replug is the same in niri, but niri does it with an ownership tree and subline with a store per number and the EDID. Keeping a separate view position per display in one `Space` is not found in the reference compositors.
- **Shell widgets**: like niri's UI pieces, each screen's own struct has `render` and its progress as methods. There is no common trait.
- **Redrawing**: as in niri, the judgment "redraw this output now" is made by common code, not by the backend.
- **Tests**: niri and pinnacle run the server and the clients in one process and move the clock by hand. subline drives a real process through the IPC, so the IPC is tested too, and the model's rules are covered by the checks of debug builds and by randomized tests.

## What is not done

Look at the reason before proposing it again.

- **The key path as an array of steps**: turning the order into data means an interpreter has to be read. Calling named functions in order reads better.
- **Judging the pointer's press on the shell (`press_on_shell`) with `claims`**: `claims` is mixed with the side effect of taking the touch, so judging and taking would have to be separated first. There is no case where the two disagreed.
- **Merging the renderer branches (GLES, pixman)**: the renderer types differ, so it takes macros or trait objects.
- **Putting the cell view's `drag` into `Swipe`**: many places read `drag`, so short judgments become long.
- **The OSK's `manual` and `dismissed` as an enum**: all four combinations have a meaning. The memory of having swiped it down remains even while it is summoned by hand, and is used when the lock releases what was summoned by hand.
- **Choice labels in the config table**: text that the user sees would go into the config crate. Omissions are caught by a test.
- **The two `same_combo` into one**: the compositor compares by keysym, config by text. config has no xkb.
- **A shared type for the panel-side presses (media, calendar, clipboard)**: the three judge movement differently. Bundled, it would be only two fields.
- **Narrowing the crates' `pub` surface**: a wide surface does not slow development, and grid, geom and motion, which other platforms will use, are wide on purpose.
- **Removing the delegating methods over `scene()`**: each holds the default for when there is no display, so removing them spreads that default.
- **The shell screens' models into crates**: another platform has its own shell screens, and moving them out only adds conversions to and from Smithay types.
- **A window index**: the cost of scanning once per commit is small, so an index and the rule to keep it in step do not pay for themselves.
- **The motion globals as arguments**: see the process globals in [Shell kit](#shell-kit).
- **A drawing tool (`Painter`)**: the frame cost was in recomputing the layout rather than in the drawing calls.

## Rules for growing

`impl Subline` is attached file by file, so if a new feature only piles fields and methods onto it, it becomes a god struct. A new feature keeps the following.

1. **Its own module, its own state**: one feature keeps its own struct (`power::Power`, `lock::Lock`, `dnd::AppDrag`, `color::Color`) in its own file or directory, and adds only that one field to `Subline`. It does not modify another feature's fields directly.
2. **Separate decisions and effects**: a state machine is kept as pure code that takes the time and events and returns the next state and a list of effects, and the effects are done in one place. What does not depend on Smithay is moved into a crate.
3. **Input per device kind**: `process_input_event` only dispatches.
4. **Outside services through the provider layer**: they are met only through threads and snapshots and commands, and the compositor thread does not wait on D-Bus.
5. **Portals per interface**: each is kept separately under `portal/` and exchanges over channels.
6. **Lists as tables**: tiles, tabs, surfaces and actions are kept as tables, not as a `match` on numbers. Adding one should be adding one row to the table.
7. **Styles as data**: choosing an appearance has several drawings read the same model, and user customization is taken as data (TOML) or as an outside client.
8. **Watch the size**: when a file passes 1200 lines or a function 150 lines, first look for a place to split it. If you add a field to `Subline`, look at the state model in this document.
