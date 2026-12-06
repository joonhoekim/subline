//! What a tile holds, and the grid's layout of them. The layout model (`subline-layout`) keeps
//! whatever it is given in its tiles; here that is a window, or the place of one to come. The
//! shell asks mostly after windows, so `Layout` answers in windows and leaves the rest of the
//! model's own answers (cells, tiles, moves) as they are.

use std::ops::{Deref, DerefMut};

use smithay::desktop::Window;

use crate::layout::{self, Landing, Placement};

#[derive(Debug, Clone, PartialEq)]
pub enum Tile {
    Window(Window),
    /// The place of the window a launched app has yet to open (`launch.rs`), by the id that
    /// window takes when it comes.
    Coming(u64),
}

impl Tile {
    pub fn window(&self) -> Option<&Window> {
        match self {
            Tile::Window(window) => Some(window),
            Tile::Coming(_) => None,
        }
    }

    /// The tile's id, which stays as a window comes into it.
    pub fn id(&self) -> u64 {
        match self {
            Tile::Window(window) => crate::state::window_id(window),
            Tile::Coming(id) => *id,
        }
    }
}

impl From<&Window> for Tile {
    fn from(window: &Window) -> Self {
        Tile::Window(window.clone())
    }
}

#[derive(Debug, Default)]
pub struct TileLayout(layout::Layout<Tile>);

impl Deref for TileLayout {
    type Target = layout::Layout<Tile>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for TileLayout {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl TileLayout {
    pub fn tiles(&self) -> impl Iterator<Item = &Tile> {
        self.0.windows()
    }

    /// The focused tile, window or not.
    pub fn active_tile(&self) -> Option<&Tile> {
        self.0.active_window()
    }

    /// A place for a window to come, where a new window would go.
    pub fn add_coming(&mut self, id: u64) {
        self.0.add_window(Tile::Coming(id));
    }

    /// `window` came: it takes the place kept for it.
    pub fn fill(&mut self, id: u64, window: Window) -> bool {
        self.0
            .replace_window(&Tile::Coming(id), Tile::Window(window))
    }

    pub fn remove_tile(&mut self, tile: &Tile) -> bool {
        self.0.remove_window(tile)
    }

    pub fn remove_coming(&mut self, id: u64) -> bool {
        self.0.remove_window(&Tile::Coming(id))
    }

    pub fn windows(&self) -> impl Iterator<Item = &Window> {
        self.0.windows().filter_map(Tile::window)
    }

    pub fn maximized_windows(&self) -> impl Iterator<Item = &Window> {
        self.0.maximized_windows().filter_map(Tile::window)
    }

    /// The focused tile's window, when it holds one.
    pub fn active_window(&self) -> Option<&Window> {
        self.0.active_window().and_then(Tile::window)
    }

    pub fn add_window(&mut self, window: Window) {
        self.0.add_window(Tile::Window(window));
    }

    pub fn remove_window(&mut self, window: &Window) -> bool {
        self.0.remove_window(&window.into())
    }

    pub fn focus_window(&mut self, window: &Window) -> bool {
        self.0.focus_window(&window.into())
    }

    pub fn locate(&self, window: &Window) -> Option<(usize, usize)> {
        self.0.locate(&window.into())
    }

    pub fn focus_tile(&mut self, tile: &Tile) -> bool {
        self.0.focus_window(tile)
    }

    pub fn locate_tile(&self, tile: &Tile) -> Option<(usize, usize)> {
        self.0.locate(tile)
    }

    pub fn drop_tile(&mut self, tile: &Tile, drop: &Landing<Tile>) -> bool {
        self.0.drop_window(tile, drop)
    }

    pub fn drop_rect(
        &self,
        tile: Option<&Tile>,
        drop: &Landing<Tile>,
    ) -> Option<(usize, layout::bsp::Rect)> {
        self.0.drop_rect(tile, drop)
    }

    /// Where each tile is, in the model's order.
    pub fn arrange(
        &mut self,
        view_width: i32,
        view_height: i32,
        area: layout::bsp::Rect,
    ) -> Vec<(&Tile, Placement)> {
        self.0.arrange(view_width, view_height, area)
    }
}
