//! The rules the grids and displays keep without a type to hold them, checked in debug builds
//! wherever they settle.

use crate::state::Subline;

impl Subline {
    /// Panics naming every rule broken; release builds check nothing.
    pub fn verify_invariants(&self) {
        #[cfg(debug_assertions)]
        {
            let broken = self.broken_invariants();
            assert!(broken.is_empty(), "invariants broken:\n  {}", broken.join("\n  "));
        }
    }

    #[cfg(debug_assertions)]
    fn broken_invariants(&self) -> Vec<String> {
        use crate::{ribbon::Mode, state::window_id};

        let mut broken = Vec::new();
        let list = &self.displays.list;
        let grids = self.grids.len();

        let at_hand = list.iter().filter(|s| s.at_hand()).count();
        if !list.is_empty() && at_hand != 1 {
            broken.push(format!("{at_hand} displays at hand of {}", list.len()));
        }
        if let Some(current) = self.current_index()
            && self.displays.keyboard.as_ref() != Some(&list[current].output)
        {
            broken.push(format!("display {current} at hand, the keyboard on {:?}", self.displays.keyboard.as_ref().map(|o| o.name())));
        }

        if self.grid >= grids {
            broken.push(format!("grid {} at hand of {grids}", self.grid));
            return broken;
        }
        if self.grids[self.grid].windows().next().is_some() {
            broken.push(format!("the stand-in for grid {} holds windows", self.grid));
        }
        if self.displays.owned.len() > grids {
            broken.push(format!("{} grids owned of {grids}", self.displays.owned.len()));
        }
        let shown: Vec<usize> = (0..list.len()).map(|i| self.grid_of_screen(i)).collect();
        for (i, &g) in shown.iter().enumerate() {
            if g >= grids {
                broken.push(format!("display {i} shows grid {g} of {grids}"));
                return broken;
            }
            if shown[..i].contains(&g) {
                broken.push(format!("grid {g} shown on two displays"));
            } else if !self.grid_exists(g) {
                broken.push(format!("display {i} shows grid {g}, which no display has"));
            } else if self.owner_of_grid(g) != Some(i) {
                broken.push(format!("display {i} shows grid {g}, which is display {:?}'s", self.owner_of_grid(g)));
            }
        }

        let mut modes: Vec<(usize, Mode)> = Vec::new();
        let mut windows = Vec::new();
        for g in 0..grids {
            let ribbon = self.grid_ref(g);
            if let Err(err) = ribbon.check() {
                broken.push(format!("grid {g}: {err}"));
            }
            let held = ribbon.windows().count();
            windows.extend(ribbon.windows());
            if !self.grid_exists(g) {
                if held > 0 {
                    broken.push(format!("grid {g} has {held} windows and no display"));
                }
                continue;
            }
            if !list.is_empty() && self.owner_of_grid(g).is_none() {
                broken.push(format!("grid {g} on no display plugged in"));
            }
            modes.push((g, ribbon.mode()));
        }
        // Grids may differ in size, not in kind: the session reads the one at hand's for all.
        let kind = |m: Mode| match m {
            Mode::Grid { .. } => Mode::Grid { rows: 0, columns: 0 },
            m => m,
        };
        if let Some(&(first, mode)) = modes.first()
            && let Some(&(g, other)) = modes.iter().find(|(_, m)| kind(*m) != kind(mode))
        {
            broken.push(format!("grid {first} is {mode:?}, grid {g} {other:?}"));
        }

        for (i, w) in windows.iter().enumerate() {
            if windows[..i].contains(w) {
                broken.push(format!("window {} in two grids", window_id(w)));
            }
            if self.dialogs.contains(w) {
                broken.push(format!("window {} both a dialog and in a grid", window_id(w)));
            }
        }
        if let Some(w) = self.space.elements().find(|w| !windows.contains(w) && !self.dialogs.contains(w)) {
            broken.push(format!("window {} mapped but in no grid", window_id(w)));
        }

        for (i, s) in list.iter().enumerate() {
            if list[..i].iter().any(|o| o.output == s.output) {
                broken.push(format!("display {} listed twice", s.output.name()));
            }
            if self.displays.mirror(&s.output).is_some() {
                broken.push(format!("display {} both placed and a mirror", s.output.name()));
            }
        }
        for m in &self.displays.mirrors {
            if !list.is_empty() && !list.iter().any(|s| s.output == m.source) {
                broken.push(format!("mirror {} shows {}, which is not placed", m.output.name(), m.source.name()));
            }
        }
        for (i, (key, _)) in self.displays.remembered.iter().enumerate() {
            if self.displays.remembered[..i].iter().any(|(k, _)| k == key) {
                broken.push(format!("display {key} remembered twice"));
            }
        }
        broken
    }
}
