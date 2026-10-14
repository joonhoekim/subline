//! Every grid by number, each with its layout, the display it is on and the display it belongs
//! to. Displays show grids by number; no grid is taken out of here to be shown. `W` is a window
//! and `O` a display as the platform knows them.

use subline_layout::Layout;

/// Grids are called by number, 1 to 9.
pub const MAX_GRIDS: usize = 9;

/// A number, with the grid it has if it has one. A number no grid has keeps an empty layout,
/// which a display may stand on while the grids settle.
struct GridSlot<W, O> {
    layout: Layout<W>,
    /// The display it is on, while one is plugged in.
    owner: Option<O>,
    /// The EDID of the display it belongs to, which it goes back to when that comes back.
    home: Option<String>,
}

impl<W, O> Default for GridSlot<W, O> {
    fn default() -> Self {
        Self { layout: Layout::default(), owner: None, home: None }
    }
}

pub struct Grids<W, O> {
    slots: Vec<GridSlot<W, O>>,
    /// The grid each display showed when it went, by its EDID.
    remembered: Vec<(String, usize)>,
}

impl<W, O> Default for Grids<W, O> {
    fn default() -> Self {
        Self { slots: (0..MAX_GRIDS).map(|_| GridSlot::default()).collect(), remembered: Vec::new() }
    }
}

impl<W: PartialEq + Clone, O> Grids<W, O> {
    /// Numbers there are, with a grid or not.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn get(&self, grid: usize) -> &Layout<W> {
        &self.slots[grid].layout
    }

    pub fn get_mut(&mut self, grid: usize) -> &mut Layout<W> {
        &mut self.slots[grid].layout
    }

    /// Whether number `grid` has a grid.
    pub fn exists(&self, grid: usize) -> bool {
        self.slots.get(grid).is_some_and(|s| s.home.is_some())
    }

    /// The numbers with a grid.
    pub fn numbers(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.slots.len()).filter(|&g| self.exists(g))
    }

    /// One more number, with `layout`.
    pub fn push(&mut self, layout: Layout<W>) -> usize {
        self.slots.push(GridSlot { layout, ..Default::default() });
        self.slots.len() - 1
    }

    /// Number `grid` has a grid with `layout`, at home on `home` and on `owner` now.
    pub fn make(&mut self, grid: usize, layout: Layout<W>, home: String, owner: Option<O>) {
        while self.slots.len() <= grid {
            self.slots.push(GridSlot::default());
        }
        self.slots[grid] = GridSlot { layout, owner, home: Some(home) };
    }

    /// Number `grid` has no grid any more; `layout` stands empty in its place.
    pub fn drop_grid(&mut self, grid: usize, layout: Layout<W>) {
        self.slots[grid] = GridSlot { layout, ..Default::default() };
    }

    /// Grid `grid` belongs to `home` from now on and is on `owner`, as it is.
    pub fn rehome(&mut self, grid: usize, home: String, owner: Option<O>) {
        let slot = &mut self.slots[grid];
        slot.home = Some(home);
        slot.owner = owner;
    }

    /// Grid `grid` is on `owner` now.
    pub fn set_owner(&mut self, grid: usize, owner: Option<O>) {
        self.slots[grid].owner = owner;
    }

    pub fn owner(&self, grid: usize) -> Option<&O> {
        self.slots.get(grid)?.owner.as_ref()
    }

    pub fn home(&self, grid: usize) -> Option<&str> {
        self.slots.get(grid)?.home.as_deref()
    }

    /// Every window in a grid.
    pub fn windows(&self) -> impl Iterator<Item = &W> {
        self.slots.iter().flat_map(|s| s.layout.windows())
    }

    pub fn grid_of_window(&self, window: &W) -> Option<usize> {
        self.slots.iter().position(|s| s.layout.windows().any(|w| w == window))
    }

    /// The display with EDID `key` gets `grid` back when it comes again.
    pub fn remember(&mut self, key: String, grid: usize) {
        self.remembered.retain(|(k, _)| *k != key);
        self.remembered.push((key, grid));
    }

    /// Remembers `grid` for `key` unless something is already remembered for it.
    pub fn remember_unless_known(&mut self, key: &str, grid: usize) {
        if !self.remembered.iter().any(|(k, _)| k == key) {
            self.remembered.push((key.to_owned(), grid));
        }
    }

    pub fn remembered(&self, key: &str) -> Option<usize> {
        self.remembered.iter().find(|(k, _)| k == key).map(|(_, g)| *g)
    }

    pub fn all_remembered(&self) -> &[(String, usize)] {
        &self.remembered
    }
}
