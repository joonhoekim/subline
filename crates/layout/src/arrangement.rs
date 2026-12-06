//! The arrangement document: grids, their cells, and each cell's windows in order with the shape
//! of its tiles. `layout` gives it, `arrange` takes it; a preset is one kept by name and the
//! session one kept for the next login. Grids, cells and a cell's windows count from 1.

use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};

use crate::{CellAt, Layout, TileMode, TileShape};

/// What a field belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unit {
    Document,
    Grid,
    Cell,
    Window,
}

/// A field of the document, for a program to read (`subline msg schema`).
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Field {
    pub unit: Unit,
    pub name: &'static str,
    /// Its JSON type.
    pub kind: &'static str,
    pub about: &'static str,
    /// Only `layout` tells it; `arrange` does not read it.
    pub told: bool,
}

/// Every field of the document; a test holds it to the serde form.
#[rustfmt::skip]
pub const FIELDS: &[Field] = &[
    Field { unit: Unit::Document, name: "revision", kind: "integer", about: "the arrangement layout gave it from; arrange refuses it once that changed", told: false },
    Field { unit: Unit::Document, name: "grids", kind: "array of grid", about: "the grids it holds; arrange leaves the others", told: false },
    Field { unit: Unit::Grid, name: "number", kind: "integer", about: "from 1", told: false },
    Field { unit: Unit::Grid, name: "size", kind: "[rows, columns]", about: "odd, 1 to 9; none keeps the size the grid has", told: false },
    Field { unit: Unit::Grid, name: "current", kind: "[x, y]", about: "the cell the grid is on", told: true },
    Field { unit: Unit::Grid, name: "cells", kind: "array of cell", about: "the cells with windows or a way of splitting of their own; any other is empty", told: false },
    Field { unit: Unit::Cell, name: "at", kind: "[x, y]", about: "where it is: the middle cell is [0, 0], x grows to the right and y upward", told: false },
    Field { unit: Unit::Cell, name: "mode", kind: "\"bsp\" or \"main\"", about: "the cell's own way of splitting; none follows tiles.mode", told: false },
    Field { unit: Unit::Cell, name: "tiles", kind: "shape", about: "\"leaf\", {split: {ratio, flip, first, second}} or {main: {main}}, filled with the windows in order; none adds them as new windows", told: false },
    Field { unit: Unit::Cell, name: "active", kind: "integer", about: "the window shown focused, from 1; arrange reads it only for a cell of new windows", told: false },
    Field { unit: Unit::Cell, name: "windows", kind: "array of window", about: "in order", told: false },
    Field { unit: Unit::Window, name: "id", kind: "integer", about: "a window or waiting tile there is; none for one to open", told: false },
    Field { unit: Unit::Window, name: "app_id", kind: "string", about: "its app; needed to open one", told: false },
    Field { unit: Unit::Window, name: "title", kind: "string", about: "which of its app's windows it is", told: false },
    Field { unit: Unit::Window, name: "command", kind: "string", about: "what opens it; none for its app's desktop entry", told: false },
    Field { unit: Unit::Window, name: "cwd", kind: "string", about: "the directory command runs in", told: false },
    Field { unit: Unit::Window, name: "pid", kind: "integer", about: "its process", told: true },
    Field { unit: Unit::Window, name: "coming", kind: "boolean", about: "a tile waiting for its app's window", told: true },
    Field { unit: Unit::Window, name: "fullscreen", kind: "boolean", about: "it covers its display while its cell shows", told: true },
];

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrangement {
    /// What the grids it holds were when `layout` gave it: `arrange` refuses it once they have
    /// changed. None to arrange whatever they are now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grids: Vec<ArrangedGrid>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArrangedGrid {
    pub number: usize,
    /// Rows and columns; none for the size the grid has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[usize; 2]>,
    /// The cell it is on. `layout` tells it; `arrange` does not move a grid's view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<CellAt>,
    /// The cells with windows, or a way of splitting of their own; any other is empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<ArrangedCell>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArrangedCell {
    /// Where it is: `[x, y]` from the middle cell, y upward.
    pub at: CellAt,
    /// The way of splitting chosen for the cell; none for one that follows `tiles.mode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<TileMode>,
    /// The tiles, filled with the windows in order; none to add them as new windows come.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<TileShape>,
    /// The window the cell shows focused, by its place in `windows`. `layout` tells it;
    /// `arrange` takes it only for a cell whose windows are all new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<ArrangedWindow>,
}

/// A window there is, by its id, or one to open: its app, by its own command or else its
/// desktop entry, in its directory.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArrangedWindow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Which of its app's windows it is, for one to open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The directory `command` runs in; none for the home directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Its process. `layout` tells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// A tile waiting for its app's window. `layout` tells it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coming: bool,
    /// It covers its display while its cell shows. `layout` tells it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fullscreen: bool,
}

impl Arrangement {
    /// What its grids hold, for `revision`: the places, not what `layout` only tells.
    pub fn placement(&self) -> u64 {
        let grids: Vec<ArrangedGrid> = self
            .grids
            .iter()
            .map(|g| ArrangedGrid {
                current: None,
                cells: g
                    .cells
                    .iter()
                    .map(|c| ArrangedCell {
                        active: None,
                        windows: c
                            .windows
                            .iter()
                            .map(|w| ArrangedWindow {
                                id: w.id,
                                ..ArrangedWindow::default()
                            })
                            .collect(),
                        ..c.clone()
                    })
                    .collect(),
                ..g.clone()
            })
            .collect();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(&grids)
            .unwrap_or_default()
            .hash(&mut hasher);
        // Within what TOML's integers and a JSON reader's doubles keep exactly.
        hasher.finish() & ((1 << 53) - 1)
    }

    /// Only the windows `keep` keeps, as it leaves them. A cell that loses one loses its tiles'
    /// shape and the window it showed, which fit only all of them; a cell left with no window
    /// and no way of splitting of its own goes.
    pub fn retain_windows(&mut self, mut keep: impl FnMut(&mut ArrangedWindow) -> bool) {
        for grid in &mut self.grids {
            for cell in &mut grid.cells {
                let all = cell.windows.len();
                cell.windows.retain_mut(&mut keep);
                if cell.windows.len() != all {
                    cell.tiles = None;
                    cell.active = None;
                }
            }
            grid.cells
                .retain(|c| !c.windows.is_empty() || c.mode.is_some());
        }
    }

    /// As TOML, for a file the user may edit.
    pub fn write(&self) -> Result<String, String> {
        toml::to_string(self).map_err(|e| e.to_string())
    }

    /// Read from TOML, or JSON when it starts with `{`.
    pub fn read(text: &str) -> Result<Self, String> {
        if text.trim_start().starts_with('{') {
            serde_json::from_str(text).map_err(|e| e.to_string())
        } else {
            toml::from_str(text).map_err(|e| e.message().to_owned())
        }
    }
}

/// Grid `number` (from 1) as `layout` tells it, each window as `window` tells it.
pub fn describe<W: PartialEq + Clone>(
    number: usize,
    layout: &Layout<W>,
    window: impl Fn(&W) -> ArrangedWindow,
) -> ArrangedGrid {
    let (rows, columns) = layout.grid();
    let cells = layout
        .cells()
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.windows().is_empty() || c.own_mode().is_some())
        .map(|(i, c)| ArrangedCell {
            at: CellAt::of(i, (rows, columns)),
            mode: c.own_mode(),
            tiles: c.tiles().shape(),
            active: (!c.windows().is_empty()).then(|| c.active_tile() + 1),
            windows: c.windows().iter().map(&window).collect(),
        })
        .collect();
    ArrangedGrid {
        number,
        size: Some([rows, columns]),
        current: Some(CellAt::of(layout.current_cell(), (rows, columns))),
        cells,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Layout<u32> {
        let mut layout = Layout::default();
        layout.set_grid(2, 2);
        layout.go_to_cell(0);
        layout.place(&7, 1);
        layout.place(&8, 1);
        layout.go_to_cell(3);
        layout
    }

    fn by_id(w: &u32) -> ArrangedWindow {
        ArrangedWindow {
            id: Some(u64::from(*w)),
            title: Some(format!("title {w}")),
            ..ArrangedWindow::default()
        }
    }

    #[test]
    fn a_grid_is_told_by_its_cells_with_windows_where_they_are() {
        let doc = describe(2, &grid(), by_id);
        assert_eq!(doc.number, 2);
        assert_eq!(doc.size, Some([2, 2]));
        assert_eq!(doc.current, Some(CellAt::new(0, 0)));
        assert_eq!(doc.cells.len(), 1, "the empty cells are left out");
        let cell = &doc.cells[0];
        assert_eq!(cell.at, CellAt::new(0, 1), "the top right of two by two");
        let ids: Vec<Option<u64>> = cell.windows.iter().map(|w| w.id).collect();
        assert_eq!(ids, [Some(7), Some(8)]);
        assert!(cell.active.is_some_and(|a| (1..=2).contains(&a)));
        assert!(cell.tiles.is_some());
    }

    #[test]
    fn the_revision_follows_the_places_and_not_the_titles_or_the_focus() {
        let mut layout = grid();
        let doc = |l: &Layout<u32>, title: &str| Arrangement {
            revision: None,
            grids: vec![describe(1, l, |w| ArrangedWindow {
                title: Some(title.to_owned()),
                ..by_id(w)
            })],
        };
        let before = doc(&layout, "a").placement();
        assert_eq!(doc(&layout, "b").placement(), before, "a title is no place");
        layout.go_to_cell(0);
        assert_eq!(doc(&layout, "a").placement(), before, "nor the view");
        layout.place(&8, 0);
        assert_ne!(doc(&layout, "a").placement(), before);
    }

    #[test]
    fn the_field_table_is_the_documents_form() {
        let window = ArrangedWindow {
            id: Some(1),
            app_id: Some("a".into()),
            title: Some("t".into()),
            command: Some("c".into()),
            cwd: Some("/".into()),
            pid: Some(2),
            coming: true,
            fullscreen: true,
        };
        let cell = ArrangedCell {
            at: CellAt::MIDDLE,
            mode: Some(TileMode::Bsp),
            tiles: Some(TileShape::Bsp(crate::bsp::Shape::Leaf)),
            active: Some(1),
            windows: vec![window],
        };
        let doc = Arrangement {
            revision: Some(3),
            grids: vec![ArrangedGrid {
                number: 1,
                size: Some([1, 1]),
                current: Some(CellAt::MIDDLE),
                cells: vec![cell],
            }],
        };
        let json = serde_json::to_value(&doc).unwrap();
        let keys = |v: &serde_json::Value| -> Vec<String> {
            v.as_object().unwrap().keys().cloned().collect()
        };
        let named = |unit: Unit| -> Vec<String> {
            let mut n: Vec<String> = FIELDS
                .iter()
                .filter(|f| f.unit == unit)
                .map(|f| f.name.to_owned())
                .collect();
            n.sort();
            n
        };
        let sorted = |mut v: Vec<String>| {
            v.sort();
            v
        };
        let grid = &json["grids"][0];
        let cell = &grid["cells"][0];
        assert_eq!(sorted(keys(&json)), named(Unit::Document));
        assert_eq!(sorted(keys(grid)), named(Unit::Grid));
        assert_eq!(sorted(keys(cell)), named(Unit::Cell));
        assert_eq!(sorted(keys(&cell["windows"][0])), named(Unit::Window));
    }

    #[test]
    fn the_document_reads_from_toml_and_json_alike() {
        let toml = r#"
            [[grids]]
            number = 2
            size = [1, 3]

            [[grids.cells]]
            at = [1, 0]
            tiles = "leaf"

            [[grids.cells.windows]]
            app_id = "org.gnome.Console"
            cwd = "/tmp"
        "#;
        let doc = Arrangement::read(toml).unwrap();
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(Arrangement::read(&json).unwrap(), doc);
        assert_eq!(
            doc.grids[0].cells[0].windows[0].cwd.as_deref(),
            Some("/tmp")
        );
        assert!(Arrangement::read("[[grids]]\nnumber = \"x\"").is_err());
    }
}
