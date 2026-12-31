//! Windows above the other tiles of their own cell. The tile id stays the same from
//! launch through mapping, moves between cells and a return to the split.
use std::cell::Cell;

use smithay::{
    desktop::Window,
    utils::{Logical, Point},
};
use subline_ipc::View;

use crate::{
    grids::Grids,
    layout::bsp::Rect,
    state::{Subline, window_id},
    tile::{Tile, TileLayout},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    Move,
    Resize,
}

#[derive(Default)]
struct FloatState {
    active: Cell<bool>,
    // Kept with the window while tiled, released with it when closed.
    last: Cell<Option<Rect>>,
}

fn state(window: &Window) -> &FloatState {
    window.user_data().insert_if_missing(FloatState::default);
    window.user_data().get::<FloatState>().unwrap()
}

pub fn is_floating(window: &Window) -> bool {
    window
        .user_data()
        .get::<FloatState>()
        .is_some_and(|s| s.active.get())
}

struct Entry {
    id: u64,
    window: Option<Window>,
    wanted: Option<Rect>,
    shown: Option<Rect>,
}

#[derive(Default)]
pub struct Floating {
    // Back to front, including places awaiting a window.
    stack: Vec<Entry>,
}

impl Floating {
    pub fn start(&mut self, id: u64) {
        self.stack.push(Entry {
            id,
            window: None,
            wanted: None,
            shown: None,
        });
    }

    pub fn retain_tiles(&mut self, grids: &Grids) {
        self.stack.retain(|entry| {
            let keep = grids
                .numbers()
                .any(|g| grids.get(g).tiles().any(|t| t.id() == entry.id));
            if !keep && let Some(w) = &entry.window {
                state(w).active.set(false);
            }
            keep
        });
    }

    pub fn rect(&self, tile: &Tile) -> Option<Rect> {
        if self.stack.is_empty() {
            return None;
        }
        let id = tile.id();
        self.stack.iter().find(|e| e.id == id)?.shown
    }

    pub fn place(&mut self, layout: &TileLayout, area: Rect) {
        if self.stack.is_empty() {
            return;
        }
        if let Some(active) = layout.active_window()
            && let Some(i) = self.stack.iter().position(|e| e.id == window_id(active))
        {
            self.stack[i..].rotate_left(1);
        }
        for cell in layout.cells() {
            let mut count = 0;
            for tile in cell.windows() {
                let id = tile.id();
                let Some(entry) = self.stack.iter_mut().find(|e| e.id == id) else {
                    continue;
                };
                if let Some(window) = tile.window()
                    && entry.window.as_ref() != Some(window)
                {
                    let data = state(window);
                    data.active.set(true);
                    entry.window = Some(window.clone());
                    entry.wanted = data.last.get().or(entry.wanted);
                }
                let wanted = *entry.wanted.get_or_insert_with(|| {
                    let (w, h) = (area.w / 2, area.h / 2);
                    let step = 24 * (count % 6);
                    Rect::new((area.w - w) / 2 + step, (area.h - h) / 2 + step, w, h)
                });
                entry.shown = Some(fit(wanted, area));
                count += 1;
            }
        }
    }

    pub fn windows(&self) -> impl Iterator<Item = &Window> {
        self.stack.iter().filter_map(|e| e.window.as_ref())
    }
}

// Clamp the displayed rectangle only. A temporary inset or a smaller display
// should not overwrite the size and position the user set.
fn fit(r: Rect, area: Rect) -> Rect {
    let (width, height) = (area.w.max(1), area.h.max(1));
    let w = r.w.clamp(width.min(64), width);
    let h = r.h.clamp(height.min(48), height);
    Rect::new(r.x.clamp(0, width - w), r.y.clamp(0, height - h), w, h)
}

impl Subline {
    pub fn toggle_floating(&mut self) {
        let crate::keyboard_focus::KeyboardOwner::Window(Some(owner)) = self.keyboard_owner()
        else {
            return;
        };
        let Some(window) = self.layout().active_window().cloned() else {
            return;
        };
        if self.desk().shell.view != View::Cell
            || self.fullscreen.contains(&window)
            || Some(&owner) != window.toplevel().map(|t| t.wl_surface())
        {
            return;
        }
        if self.layout().cells()[self.layout().current_cell()].maximized() {
            self.layout_mut().toggle_maximize();
        }
        let id = window_id(&window);
        if let Some(i) = self.floating.stack.iter().position(|e| e.id == id) {
            let entry = self.floating.stack.remove(i);
            let data = state(&window);
            data.last.set(entry.wanted);
            data.active.set(false);
        } else {
            self.floating.start(id);
        }
        self.relayout();
    }

    pub fn floating_window_at(&self, pos: Point<f64, Logical>) -> Option<Window> {
        let w = self.window_at(pos)?;
        let layout = self.layout();
        let cell = &layout.cells()[layout.current_cell()];
        (is_floating(&w)
            && !self.fullscreen.contains(&w)
            && !(cell.maximized() && layout.active_window() == Some(&w))
            && cell.windows().iter().any(|t| t.window() == Some(&w)))
        .then_some(w)
    }

    pub fn floating_drag(&mut self, window: &Window, delta: Point<i32, Logical>, kind: Drag) {
        let cell = self.layout().current_cell();
        let Some(bounds) = self.desk().scene.grid_cells.get(cell) else {
            return;
        };
        let area = Rect::new(0, 0, bounds.size.w, bounds.size.h);
        let Some(entry) = self
            .floating
            .stack
            .iter_mut()
            .find(|e| e.window.as_ref() == Some(window))
        else {
            return;
        };
        let Some(mut r) = entry.shown else { return };
        let (dx, dy) = (delta.x, delta.y);
        match kind {
            Drag::Move => {
                r.x = r.x.saturating_add(dx);
                r.y = r.y.saturating_add(dy);
            }
            Drag::Resize => {
                r.w = r.w.saturating_add(dx).min(area.w - r.x);
                r.h = r.h.saturating_add(dy).min(area.h - r.y);
            }
        }
        let next = fit(r, area);
        if entry.shown != Some(next) {
            entry.wanted = Some(next);
            self.relayout();
        }
    }
}
