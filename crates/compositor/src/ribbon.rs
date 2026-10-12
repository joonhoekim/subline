#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnWidth {
    Third,
    Half,
    TwoThirds,
    FiveSixths,
    Full,
}

impl ColumnWidth {
    pub fn next(self) -> Self {
        match self {
            Self::Third => Self::Half,
            Self::Half => Self::TwoThirds,
            Self::TwoThirds | Self::FiveSixths => Self::Full,
            Self::Full => Self::Third,
        }
    }

    fn sixths(self) -> i32 {
        match self {
            Self::Third => 2,
            Self::Half => 3,
            Self::TwoThirds => 4,
            Self::FiveSixths => 5,
            Self::Full => 6,
        }
    }

    /// A sixth of the screen wider or narrower, between a third and the whole.
    pub fn step(self, delta: i32) -> Option<Self> {
        [Self::Third, Self::Half, Self::TwoThirds, Self::FiveSixths, Self::Full].into_iter().find(|w| w.sixths() == self.sixths() + delta)
    }

    pub fn pixels(self, view_width: i32) -> i32 {
        view_width * self.sixths() / 6
    }
}

#[derive(Debug)]
pub struct Column<W> {
    pub window: W,
    pub width: ColumnWidth,
}

#[derive(Debug)]
pub struct Workspace<W> {
    columns: Vec<Column<W>>,
    active: usize,
    view_x: i32,
}

impl<W> Default for Workspace<W> {
    fn default() -> Self {
        Self { columns: Vec::new(), active: 0, view_x: 0 }
    }
}

impl<W> Workspace<W> {
    pub fn columns(&self) -> &[Column<W>] {
        &self.columns
    }

    pub fn active_column(&self) -> usize {
        self.active
    }

    fn column_x(&self, index: usize, view_width: i32) -> i32 {
        self.columns[..index].iter().map(|c| c.width.pixels(view_width)).sum()
    }

    fn scroll_to_active(&mut self, view_width: i32) {
        if self.columns.is_empty() {
            self.view_x = 0;
            return;
        }
        let x = self.column_x(self.active, view_width);
        let w = self.columns[self.active].width.pixels(view_width);
        if x < self.view_x {
            self.view_x = x;
        } else if x + w > self.view_x + view_width {
            self.view_x = x + w - view_width;
        }
        let total = self.column_x(self.columns.len(), view_width);
        self.view_x = self.view_x.clamp(0, (total - view_width).max(0));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// On the row a horizontal move slides; the rows above and below keep their own scroll.
    pub scrolls: bool,
}

/// Dynamic workspaces stack downward with an empty one kept at the bottom and emptied ones
/// dropped when left; `fixed` keeps exactly that many, empty or not.
#[derive(Debug)]
pub struct Ribbon<W> {
    workspaces: Vec<Workspace<W>>,
    active: usize,
    fixed: Option<usize>,
}

impl<W> Default for Ribbon<W> {
    fn default() -> Self {
        Self { workspaces: vec![Workspace::default()], active: 0, fixed: None }
    }
}

impl<W: PartialEq> Ribbon<W> {
    pub fn workspaces(&self) -> &[Workspace<W>] {
        &self.workspaces
    }

    pub fn active_workspace(&self) -> usize {
        self.active
    }

    pub fn fixed(&self) -> Option<usize> {
        self.fixed
    }

    /// `Some(count)` keeps that many workspaces: those past it give their windows to the last
    /// one kept, in order, and missing ones are added empty. `None` goes back to stacking.
    pub fn set_fixed(&mut self, count: Option<usize>) {
        self.fixed = count.map(|n| n.max(1));
        let Some(count) = self.fixed else {
            self.normalize();
            return;
        };
        if self.workspaces.len() > count {
            let mut at = self.workspaces[count - 1].columns.len();
            let (mut moved, mut focus) = (Vec::new(), None);
            for (i, ws) in self.workspaces.drain(count..).enumerate() {
                if count + i == self.active && !ws.columns.is_empty() {
                    focus = Some(at + ws.active);
                }
                at += ws.columns.len();
                moved.extend(ws.columns);
            }
            let last = &mut self.workspaces[count - 1];
            if let Some(focus) = focus {
                last.active = focus;
            } else if last.columns.is_empty() {
                last.active = 0;
            }
            last.columns.extend(moved);
            self.active = self.active.min(count - 1);
        }
        self.workspaces.resize_with(count, Workspace::default);
    }

    pub fn active_is_empty(&self) -> bool {
        self.workspaces[self.active].columns.is_empty()
    }

    pub fn active_window(&self) -> Option<&W> {
        let ws = &self.workspaces[self.active];
        ws.columns.get(ws.active).map(|c| &c.window)
    }

    pub fn windows(&self) -> impl Iterator<Item = &W> {
        self.workspaces.iter().flat_map(|ws| ws.columns.iter().map(|c| &c.window))
    }

    pub fn add_window(&mut self, window: W, width: ColumnWidth) {
        let ws = &mut self.workspaces[self.active];
        let index = if ws.columns.is_empty() { 0 } else { ws.active + 1 };
        ws.columns.insert(index, Column { window, width });
        ws.active = index;
        self.normalize();
    }

    /// `window` moved to `column` of `workspace` at `width`; with `new`, into a workspace of
    /// its own put in at that index, the others moving down.
    pub fn place(&mut self, window: &W, workspace: usize, column: usize, width: ColumnWidth, new: bool)
    where
        W: Clone,
    {
        self.remove_window(window);
        // The empty one at the bottom stays at the bottom; fixed ones end at the last.
        let workspace = workspace.min(self.workspaces.len() - 1);
        if new && self.fixed.is_none() && !self.workspaces[workspace].columns.is_empty() {
            self.workspaces.insert(workspace, Workspace::default());
            if self.active >= workspace {
                self.active += 1;
            }
        }
        let ws = &mut self.workspaces[workspace];
        let index = column.min(ws.columns.len());
        ws.columns.insert(index, Column { window: window.clone(), width });
        self.normalize();
    }

    pub fn set_width(&mut self, window: &W, width: ColumnWidth) {
        if let Some(column) = self.workspaces.iter_mut().flat_map(|ws| ws.columns.iter_mut()).find(|c| &c.window == window) {
            column.width = width;
        }
    }

    pub fn remove_window(&mut self, window: &W) -> bool {
        for ws in &mut self.workspaces {
            if let Some(index) = ws.columns.iter().position(|c| &c.window == window) {
                ws.columns.remove(index);
                if index < ws.active || ws.active >= ws.columns.len() {
                    ws.active = ws.active.saturating_sub(1);
                }
                self.normalize();
                return true;
            }
        }
        false
    }

    pub fn focus_window(&mut self, window: &W) -> bool {
        for (wi, ws) in self.workspaces.iter_mut().enumerate() {
            if let Some(index) = ws.columns.iter().position(|c| &c.window == window) {
                ws.active = index;
                self.active = wi;
                self.normalize();
                return true;
            }
        }
        false
    }

    pub fn focus_column(&mut self, delta: isize) -> bool {
        let ws = &mut self.workspaces[self.active];
        let Some(target) = ws.active.checked_add_signed(delta) else {
            return false;
        };
        if target >= ws.columns.len() {
            return false;
        }
        ws.active = target;
        true
    }

    pub fn focus_workspace(&mut self, delta: isize) -> bool {
        let Some(target) = self.active.checked_add_signed(delta) else {
            return false;
        };
        if target >= self.workspaces.len() {
            return false;
        }
        self.active = target;
        self.normalize();
        true
    }

    pub fn move_column(&mut self, delta: isize) -> bool {
        let ws = &mut self.workspaces[self.active];
        let Some(target) = ws.active.checked_add_signed(delta).filter(|&t| t < ws.columns.len()) else {
            return false;
        };
        ws.columns.swap(ws.active, target);
        ws.active = target;
        true
    }

    /// Takes the active column to the workspace `delta` away, beside that workspace's active
    /// column, and goes with it.
    pub fn move_column_to_workspace(&mut self, delta: isize) -> bool {
        let Some(target) = self.active.checked_add_signed(delta).filter(|&t| t < self.workspaces.len()) else {
            return false;
        };
        let ws = &mut self.workspaces[self.active];
        if ws.columns.is_empty() {
            return false;
        }
        let column = ws.columns.remove(ws.active);
        ws.active = ws.active.min(ws.columns.len().saturating_sub(1));
        let to = &mut self.workspaces[target];
        let index = if to.columns.is_empty() { 0 } else { to.active + 1 };
        to.columns.insert(index, column);
        to.active = index;
        self.active = target;
        self.normalize();
        true
    }

    /// Goes to workspace `index` (0-based), if there is one.
    pub fn focus_workspace_at(&mut self, index: usize) -> bool {
        if index >= self.workspaces.len() || index == self.active {
            return false;
        }
        self.active = index;
        self.normalize();
        true
    }

    pub fn cycle_active_width(&mut self) -> bool {
        let ws = &mut self.workspaces[self.active];
        let Some(column) = ws.columns.get_mut(ws.active) else {
            return false;
        };
        column.width = column.width.next();
        true
    }

    pub fn resize_active(&mut self, delta: i32) -> bool {
        let ws = &mut self.workspaces[self.active];
        let Some(column) = ws.columns.get_mut(ws.active) else {
            return false;
        };
        match column.width.step(delta) {
            Some(width) => {
                column.width = width;
                true
            }
            None => false,
        }
    }

    /// Places the active workspace and its neighbors above and below, one screen apart.
    pub fn arrange(&mut self, view_width: i32, view_height: i32) -> Vec<(&W, Placement)> {
        self.workspaces[self.active].scroll_to_active(view_width);
        let first = self.active.saturating_sub(1);
        let last = (self.active + 1).min(self.workspaces.len() - 1);
        let active = self.active as i32;
        self.workspaces[first..=last]
            .iter()
            .zip(first as i32..)
            .flat_map(|(ws, i)| {
                let y = (i - active) * view_height;
                let mut x = -ws.view_x;
                ws.columns.iter().map(move |c| {
                    let width = c.width.pixels(view_width);
                    let placement = Placement { x, y, width, height: view_height, scrolls: i == active };
                    x += width;
                    (&c.window, placement)
                })
            })
            .collect()
    }

    pub fn view_x(&self) -> i32 {
        self.workspaces[self.active].view_x
    }

    pub fn neighbor_column_width(&self, delta: isize) -> Option<ColumnWidth> {
        let ws = &self.workspaces[self.active];
        ws.columns.get(ws.active.checked_add_signed(delta)?).map(|c| c.width)
    }

    pub fn has_neighbor_workspace(&self, delta: isize) -> bool {
        self.active.checked_add_signed(delta).is_some_and(|i| i < self.workspaces.len())
    }

    fn normalize(&mut self) {
        if self.fixed.is_some() {
            return;
        }
        let last = self.workspaces.len() - 1;
        let keep: Vec<bool> = (0..=last)
            .map(|i| !self.workspaces[i].columns.is_empty() || i == self.active || i == last)
            .collect();
        self.active -= keep[..self.active].iter().filter(|k| !**k).count();
        let mut keep = keep.into_iter();
        self.workspaces.retain(|_| keep.next().unwrap());
        if !self.workspaces.last().unwrap().columns.is_empty() {
            self.workspaces.push(Workspace::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ribbon(windows: &[u32]) -> Ribbon<u32> {
        let mut r = Ribbon::default();
        for &w in windows {
            r.add_window(w, ColumnWidth::Full);
        }
        r
    }

    fn order(r: &Ribbon<u32>, ws: usize) -> Vec<u32> {
        r.workspaces()[ws].columns().iter().map(|c| c.window).collect()
    }

    #[test]
    fn new_window_opens_right_of_active() {
        let mut r = ribbon(&[1, 2, 3]);
        r.focus_column(-2);
        r.add_window(4, ColumnWidth::Full);
        assert_eq!(order(&r, 0), [1, 4, 2, 3]);
        assert_eq!(r.active_window(), Some(&4));
    }

    #[test]
    fn empty_workspace_stays_at_bottom() {
        let mut r = ribbon(&[1]);
        assert_eq!(r.workspaces().len(), 2);
        assert!(r.focus_workspace(1));
        r.add_window(2, ColumnWidth::Full);
        assert_eq!(r.workspaces().len(), 3);
        assert!(r.workspaces()[2].columns().is_empty());
        assert!(!r.focus_workspace(2));
    }

    #[test]
    fn emptied_workspace_is_dropped_when_left() {
        let mut r = ribbon(&[1]);
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        r.remove_window(&2);
        assert_eq!(r.workspaces().len(), 3);
        r.focus_workspace(-1);
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(r.active_workspace(), 0);
        assert_eq!(r.active_window(), Some(&1));
    }

    #[test]
    fn leaving_upper_empty_workspace_keeps_lower_active() {
        let mut r = ribbon(&[1]);
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        r.focus_workspace(-1);
        r.remove_window(&1);
        assert_eq!(r.workspaces().len(), 3);
        r.focus_workspace(1);
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(r.active_workspace(), 0);
        assert_eq!(r.active_window(), Some(&2));
    }

    #[test]
    fn closing_keeps_other_widths_and_order() {
        let mut r = Ribbon::default();
        r.add_window(1, ColumnWidth::Third);
        r.add_window(2, ColumnWidth::TwoThirds);
        r.add_window(3, ColumnWidth::Half);
        r.focus_window(&2);
        r.remove_window(&2);
        assert_eq!(order(&r, 0), [1, 3]);
        let widths: Vec<_> = r.workspaces()[0].columns().iter().map(|c| c.width).collect();
        assert_eq!(widths, [ColumnWidth::Third, ColumnWidth::Half]);
        assert_eq!(r.active_window(), Some(&3));
    }

    #[test]
    fn closing_last_column_focuses_left_neighbor() {
        let mut r = ribbon(&[1, 2]);
        r.remove_window(&2);
        assert_eq!(r.active_window(), Some(&1));
    }

    #[test]
    fn focus_column_stops_at_ends() {
        let mut r = ribbon(&[1, 2]);
        assert!(!r.focus_column(1));
        assert!(r.focus_column(-1));
        assert!(!r.focus_column(-1));
        assert_eq!(r.active_window(), Some(&1));
    }

    #[test]
    fn arrange_scrolls_minimally() {
        let mut r = Ribbon::default();
        r.add_window(1, ColumnWidth::Half);
        r.add_window(2, ColumnWidth::Half);
        r.add_window(3, ColumnWidth::Half);
        let xs = |r: &mut Ribbon<u32>| r.arrange(1200, 800).iter().map(|(_, p)| p.x).collect::<Vec<_>>();
        assert_eq!(xs(&mut r), [-600, 0, 600]);
        r.focus_column(-1);
        assert_eq!(xs(&mut r), [-600, 0, 600]);
        r.focus_column(-1);
        assert_eq!(xs(&mut r), [0, 600, 1200]);
    }

    #[test]
    fn arrange_pulls_columns_after_close() {
        let mut r = Ribbon::default();
        r.add_window(1, ColumnWidth::Half);
        r.add_window(2, ColumnWidth::Half);
        r.add_window(3, ColumnWidth::Half);
        r.arrange(1200, 800);
        r.remove_window(&3);
        let xs: Vec<_> = r.arrange(1200, 800).iter().map(|(_, p)| p.x).collect();
        assert_eq!(xs, [0, 600]);
    }

    #[test]
    fn arrange_places_neighbor_workspaces_a_screen_apart() {
        let mut r = ribbon(&[1]);
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        r.focus_workspace(-1);
        r.focus_workspace(1);
        let ys: Vec<_> = r.arrange(1200, 800).iter().map(|(w, p)| (**w, p.y)).collect();
        assert_eq!(ys, [(1, -800), (2, 0)]);
    }

    #[test]
    fn widening_and_narrowing_by_sixths() {
        let mut r = Ribbon::default();
        r.add_window(1, ColumnWidth::Half);
        assert!(r.resize_active(1));
        assert_eq!(r.workspaces()[0].columns()[0].width.pixels(1200), 800);
        for _ in 0..3 {
            r.resize_active(1);
        }
        assert_eq!(r.workspaces()[0].columns()[0].width, ColumnWidth::Full, "stops at the whole screen");
        for _ in 0..3 {
            r.resize_active(-1);
        }
        assert_eq!(r.workspaces()[0].columns()[0].width, ColumnWidth::Half, "three steps are half the screen");
        r.resize_active(-1);
        assert!(!r.resize_active(-1), "stops at a third");
    }

    #[test]
    fn width_cycles_through_presets() {
        let mut r = Ribbon::default();
        r.add_window(1, ColumnWidth::Third);
        let mut seen = vec![];
        for _ in 0..4 {
            r.cycle_active_width();
            seen.push(r.workspaces()[0].columns()[0].width);
        }
        assert_eq!(seen, [ColumnWidth::Half, ColumnWidth::TwoThirds, ColumnWidth::Full, ColumnWidth::Third]);
    }

    #[test]
    fn moving_columns_within_and_across_workspaces() {
        let mut r = ribbon(&[1, 2, 3]);
        assert!(r.move_column(-1));
        assert_eq!(order(&r, 0), [1, 3, 2]);
        assert_eq!(r.active_window(), Some(&3));
        assert!(r.move_column_to_workspace(1), "into the empty workspace below");
        assert_eq!(r.active_workspace(), 1);
        assert_eq!(r.active_window(), Some(&3));
        assert_eq!(r.workspaces().len(), 3, "a new empty one is kept at the bottom");
        assert!(r.focus_workspace_at(0));
        assert_eq!(order(&r, 0), [1, 2]);
        assert!(!r.focus_workspace_at(9));
    }

    fn fixed(count: usize) -> Ribbon<u32> {
        let mut r = Ribbon::default();
        r.set_fixed(Some(count));
        r
    }

    #[test]
    fn fixed_workspaces_are_kept_empty() {
        let mut r = fixed(3);
        assert_eq!(r.workspaces().len(), 3);
        assert!(r.focus_workspace_at(1));
        r.add_window(1, ColumnWidth::Full);
        assert_eq!(r.workspaces().len(), 3, "no empty one is added below");
        r.remove_window(&1);
        assert!(r.focus_workspace(-1));
        assert_eq!(r.workspaces().len(), 3, "an emptied one is not dropped when left");
        assert!(r.active_is_empty());
        assert!(r.focus_workspace_at(2));
        assert_eq!(r.active_workspace(), 2);
    }

    #[test]
    fn fixed_workspaces_end() {
        let mut r = fixed(3);
        assert!(!r.focus_workspace(-1));
        assert!(!r.has_neighbor_workspace(-1));
        r.add_window(1, ColumnWidth::Full);
        assert!(!r.move_column_to_workspace(-1), "nothing above the first");
        r.focus_workspace_at(2);
        assert!(!r.focus_workspace(1));
        assert!(!r.has_neighbor_workspace(1));
        r.add_window(2, ColumnWidth::Full);
        assert!(!r.move_column_to_workspace(1), "nothing below the last");
        assert!(r.move_column_to_workspace(-1));
        assert_eq!(r.active_workspace(), 1);
        assert_eq!(r.workspaces().len(), 3);
        assert!(r.workspaces()[2].columns().is_empty());
    }

    #[test]
    fn fewer_fixed_workspaces_give_their_windows_to_the_last() {
        let mut r = fixed(4);
        r.add_window(1, ColumnWidth::Full);
        for (ws, w) in [(1, 2), (2, 3), (2, 4), (3, 5)] {
            r.focus_workspace_at(ws);
            r.add_window(w, ColumnWidth::Full);
        }
        r.set_fixed(Some(2));
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(order(&r, 1), [2, 3, 4, 5]);
        assert_eq!(r.active_workspace(), 1);
        assert_eq!(r.active_window(), Some(&5), "the focused window keeps the focus");
        r.set_fixed(Some(3));
        assert_eq!(r.workspaces().len(), 3);
        assert!(r.workspaces()[2].columns().is_empty());
    }

    #[test]
    fn switching_between_fixed_and_stacking() {
        let mut r = fixed(3);
        r.focus_workspace_at(2);
        r.add_window(1, ColumnWidth::Full);
        r.focus_workspace_at(0);
        r.set_fixed(None);
        assert_eq!(r.workspaces().len(), 3, "the current empty one stays until left");
        r.focus_workspace(1);
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(order(&r, 0), [1]);
        assert!(r.workspaces()[1].columns().is_empty());
        r.focus_workspace(1);
        r.add_window(2, ColumnWidth::Full);
        r.focus_workspace(1);
        r.add_window(3, ColumnWidth::Full);
        assert_eq!(r.workspaces().len(), 4);
        r.set_fixed(Some(2));
        assert_eq!(r.workspaces().len(), 2);
        assert_eq!(order(&r, 1), [2, 3]);
        assert_eq!(r.active_workspace(), 1);
        let mut r = ribbon(&[1]);
        r.set_fixed(Some(3));
        assert_eq!(r.workspaces().len(), 3, "padded");
    }

    #[test]
    fn fixed_places_keep_their_index() {
        let mut r = fixed(3);
        r.add_window(1, ColumnWidth::Full);
        r.place(&1, 2, 0, ColumnWidth::Half, true);
        assert_eq!(r.workspaces().len(), 3);
        assert_eq!(order(&r, 2), [1]);
        r.add_window(2, ColumnWidth::Full);
        r.place(&2, 7, 5, ColumnWidth::Full, true);
        assert_eq!(order(&r, 2), [1, 2], "past the last: the last, at its end");
    }
}
