use subline_i18n::tr;

use crate::model::Figure;

/// A key of the direction keys' figure, in logical pixels from its corner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cap {
    pub label: String,
    pub at: (i32, i32),
    pub size: (i32, i32),
    /// The way it moves: up, left, down, right.
    pub arrow: Option<Dir>,
    /// The key the step presses.
    pub lit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Up,
    Left,
    Down,
    Right,
}

pub(crate) const CAP: i32 = 44;
pub(crate) const CAP_GAP: i32 = 5;
/// Mod and Shift, wider, in the column before the arrows.
const WIDE: i32 = 72;

/// The four ways and the actions that go them, as the figure lays them out.
const WAYS: [(Dir, &str, &str); 4] = [
    (Dir::Up, "focus-up", "move-tile-up"),
    (Dir::Left, "focus-left", "move-tile-left"),
    (Dir::Down, "focus-down", "move-tile-down"),
    (Dir::Right, "focus-right", "move-tile-right"),
];

/// The direction keys as `bindings` bind them (the first "Mod+<one key>" of each way), an
/// inverted T after the Mod key (`main` its name), Shift over it when the step carries the
/// window; the keys `action` presses lit. None when a way has no such key.
pub fn keys(
    bindings: &[(String, String)],
    action: Option<&str>,
    main: &str,
) -> Option<(Vec<Cap>, (i32, i32))> {
    let key_of = |name: &str| {
        bindings.iter().find_map(|(c, a)| {
            let parts: Vec<&str> = c.split('+').collect();
            (a == name
                && parts.len() == 2
                && parts[0].eq_ignore_ascii_case("mod")
                && parts[1].chars().count() == 1)
                .then(|| parts[1].to_uppercase())
        })
    };
    let labels: Vec<String> = WAYS
        .iter()
        .map(|(_, go, _)| key_of(go))
        .collect::<Option<_>>()?;
    let carry = WAYS.iter().any(|(_, _, carry)| Some(*carry) == action);
    let lit = |i: usize| Some(WAYS[i].1) == action || Some(WAYS[i].2) == action;
    let any = (0..4).any(lit);
    let x0 = WIDE + CAP_GAP;
    let row = CAP + CAP_GAP;
    let mut caps = Vec::new();
    if carry {
        caps.push(Cap {
            label: "Shift".into(),
            at: (0, 0),
            size: (WIDE, CAP),
            arrow: None,
            lit: true,
        });
    }
    caps.push(Cap {
        label: main.into(),
        at: (0, row),
        size: (WIDE, CAP),
        arrow: None,
        lit: any,
    });
    let places = [
        (x0 + row, 0),
        (x0, row),
        (x0 + row, row),
        (x0 + 2 * row, row),
    ];
    for (i, (dir, _, _)) in WAYS.iter().enumerate() {
        caps.push(Cap {
            label: labels[i].clone(),
            at: places[i],
            size: (CAP, CAP),
            arrow: Some(*dir),
            lit: lit(i),
        });
    }
    Some((caps, (x0 + 3 * CAP + 2 * CAP_GAP, 2 * CAP + CAP_GAP)))
}

/// The space as the figure draws it: the compositor's grid at hand.
#[derive(Debug, Clone, PartialEq)]
pub struct Space {
    /// Rows and columns.
    pub grid: (usize, usize),
    /// The cell at hand.
    pub at: usize,
    /// The tiles of the cell at hand, x, y, w, h as fractions of it.
    pub tiles: Vec<[f64; 4]>,
    /// The overview's zoom; none when it shows the whole grid.
    pub zoom: Option<f64>,
}

/// A shape of the space's figure, in logical pixels from its corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub kind: ShapeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Cell,
    /// The cell at hand.
    Here,
    Tile,
    /// An outline: what the overview shows.
    Frame,
}

const FIGURE_W: i32 = 200;
const FIGURE_MIN_W: i32 = 180;
const CELL_GAP: i32 = 4;

/// The space's figure: shapes from the back, its size, and its caption.
pub fn space(space: &Space, figure: Figure) -> (Vec<Shape>, (i32, i32), String) {
    let mut shapes = Vec::new();
    let shape = |at: (i32, i32), size: (i32, i32), kind| Shape { at, size, kind };
    let (rows, cols) = space.grid;
    let (rows, cols) = (rows.max(1), cols.max(1));
    let cw = ((FIGURE_W - CELL_GAP * (cols as i32 - 1)) / cols as i32).min(60);
    let ch = cw * 5 / 8;
    for i in 0..rows * cols {
        let at = (
            (i % cols) as i32 * (cw + CELL_GAP),
            (i / cols) as i32 * (ch + CELL_GAP),
        );
        let here = i == space.at;
        shapes.push(shape(
            at,
            (cw, ch),
            if here {
                ShapeKind::Here
            } else {
                ShapeKind::Cell
            },
        ));
        if here {
            // An empty cell shows how it splits.
            let example = [[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 1.0]];
            let tiles = if space.tiles.is_empty() {
                &example[..]
            } else {
                &space.tiles[..]
            };
            let (iw, ih) = ((cw - 4) as f64, (ch - 4) as f64);
            for [x, y, w, h] in tiles {
                let (x0, y0) = (
                    at.0 + 2 + (x * iw).round() as i32,
                    at.1 + 2 + (y * ih).round() as i32,
                );
                let (x1, y1) = (
                    at.0 + 2 + ((x + w) * iw).round() as i32,
                    at.1 + 2 + ((y + h) * ih).round() as i32,
                );
                shapes.push(shape(
                    (x0 + 1, y0 + 1),
                    ((x1 - x0 - 2).max(1), (y1 - y0 - 2).max(1)),
                    ShapeKind::Tile,
                ));
            }
        }
    }
    let all = (
        cols as i32 * (cw + CELL_GAP) - CELL_GAP,
        rows as i32 * (ch + CELL_GAP) - CELL_GAP,
    );
    let here = (
        ((space.at % cols) as i32) * (cw + CELL_GAP),
        ((space.at / cols) as i32) * (ch + CELL_GAP),
    );
    let frame = match (figure, space.zoom) {
        (Figure::Whole, _) | (Figure::Overview, None) => Some(((-3, -3), (all.0 + 6, all.1 + 6))),
        (Figure::Overview, Some(zoom)) => {
            let (w, h) = (
                (cw as f64 / zoom).round() as i32,
                (ch as f64 / zoom).round() as i32,
            );
            Some(((here.0 + cw / 2 - w / 2, here.1 + ch / 2 - h / 2), (w, h)))
        }
        _ => None,
    };
    shapes.extend(frame.map(|(at, size)| shape(at, size, ShapeKind::Frame)));
    let caption = match figure {
        Figure::Overview | Figure::Whole => tr!("tutorial-space-seen"),
        _ => tr!("tutorial-space-grid", rows = rows, columns = cols),
    };
    // From the corner: a frame may reach out past the cells.
    let (x0, y0) = shapes
        .iter()
        .fold((0, 0), |(x, y), s| (x.min(s.at.0), y.min(s.at.1)));
    for s in &mut shapes {
        s.at = (s.at.0 - x0, s.at.1 - y0);
    }
    let size = shapes.iter().fold((0, 0), |(w, h), s| {
        (w.max(s.at.0 + s.size.0), h.max(s.at.1 + s.size.1))
    });
    // Narrow ones in the middle of room enough for the caption.
    let room = size.0.max(FIGURE_MIN_W);
    for s in &mut shapes {
        s.at.0 += (room - size.0) / 2;
    }
    (shapes, (room, size.1), caption)
}

/// A display's grids, as the grids' figure draws them.
#[derive(Debug, Clone, PartialEq)]
pub struct Shelf {
    /// The display's name (its connector).
    pub name: String,
    pub grids: Vec<GridBox>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GridBox {
    /// Counted from 1.
    pub number: usize,
    /// Rows and columns.
    pub shape: (usize, usize),
    /// Each cell has windows.
    pub used: Vec<bool>,
    /// Its display shows it.
    pub shown: bool,
}

/// A figure's labels and where each begins.
pub type Labels = Vec<((i32, i32), String)>;

const MINI_CELL: (i32, i32) = (11, 7);
const MINI_GAP: i32 = 2;
const LINE: i32 = 15;

/// The grids' figure: a row per display (as the overview's grid buttons), each grid a small
/// grid after its number, the one shown lit, the cells with windows filled. Shapes from the
/// back, its words, its size and its caption.
pub fn grids(shelves: &[Shelf], figure: Figure) -> (Vec<Shape>, Labels, (i32, i32), String) {
    let mut shapes = Vec::new();
    let mut words = Vec::new();
    let mut rows: Vec<(String, &[GridBox])> = shelves
        .iter()
        .map(|s| (s.name.clone(), &s.grids[..]))
        .collect();
    let other = figure == Figure::Displays && rows.len() < 2;
    if other {
        rows.push((tr!("tutorial-grids-other"), &[]));
    }
    let named = rows.len() > 1;
    let mut y = 0;
    let mut widest = 0;
    for (name, boxes) in &rows {
        if named {
            words.push(((2, y), name.clone()));
            y += LINE + 2;
        }
        let tallest = boxes
            .iter()
            .map(|b| b.shape.0 as i32 * (MINI_CELL.1 + MINI_GAP) - MINI_GAP)
            .max()
            .unwrap_or(3 * (MINI_CELL.1 + MINI_GAP) - MINI_GAP);
        let mut x = 6;
        for b in boxes.iter() {
            let (rows, cols) = (b.shape.0.max(1), b.shape.1.max(1));
            words.push(((x, y + 4 + (tallest - LINE) / 2), b.number.to_string()));
            x += 12;
            let (w, h) = (
                cols as i32 * (MINI_CELL.0 + MINI_GAP) - MINI_GAP,
                rows as i32 * (MINI_CELL.1 + MINI_GAP) - MINI_GAP,
            );
            let top = y + 5 + (tallest - h) / 2;
            if b.shown {
                shapes.push(Shape {
                    at: (x - 2, top - 2),
                    size: (w + 4, h + 4),
                    kind: ShapeKind::Here,
                });
            }
            for i in 0..rows * cols {
                let at = (
                    x + (i % cols) as i32 * (MINI_CELL.0 + MINI_GAP),
                    top + (i / cols) as i32 * (MINI_CELL.1 + MINI_GAP),
                );
                let kind = if b.used.get(i).copied().unwrap_or(false) {
                    ShapeKind::Tile
                } else {
                    ShapeKind::Cell
                };
                shapes.push(Shape {
                    at,
                    size: MINI_CELL,
                    kind,
                });
            }
            x += w + 10;
        }
        let row_w = x.max(120);
        shapes.push(Shape {
            at: (0, y),
            size: (row_w, tallest + 10),
            kind: ShapeKind::Frame,
        });
        widest = widest.max(row_w);
        y += tallest + 10 + 6;
    }
    let size = (widest.max(FIGURE_MIN_W), y - 6);
    let caption = match figure {
        Figure::Displays => tr!("tutorial-grids-displays"),
        _ => tr!("tutorial-grids"),
    };
    (shapes, words, size, caption)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_direction_keys_are_the_bindings() {
        let ijkl: Vec<(String, String)> = [
            ("Mod+I", "focus-up"),
            ("Mod+J", "focus-left"),
            ("Mod+Left", "focus-left"),
            ("Mod+K", "focus-down"),
            ("Mod+L", "focus-right"),
            ("Mod+Shift+K", "move-tile-down"),
        ]
        .map(|(c, a)| (c.to_owned(), a.to_owned()))
        .into();
        let labels = |caps: &[Cap]| caps.iter().map(|c| c.label.clone()).collect::<Vec<_>>();
        let lit = |caps: &[Cap]| {
            caps.iter()
                .filter(|c| c.lit)
                .map(|c| c.label.clone())
                .collect::<Vec<_>>()
        };
        let (caps, size) = keys(&ijkl, Some("focus-left"), "Super").unwrap();
        assert_eq!(labels(&caps), ["Super", "I", "J", "K", "L"]);
        assert_eq!(lit(&caps), ["Super", "J"], "Mod goes with the arrow");
        assert_eq!(caps[1].at, (WIDE + CAP_GAP + CAP + CAP_GAP, 0), "I above K");
        assert_eq!(
            size,
            (WIDE + CAP_GAP + 3 * CAP + 2 * CAP_GAP, 2 * CAP + CAP_GAP)
        );
        let (carry, _) = keys(&ijkl, Some("move-tile-down"), "Alt").unwrap();
        assert_eq!(lit(&carry), ["Shift", "Alt", "K"]);
        assert_eq!(carry[0].at, (0, 0), "Shift over Mod");
        let (none, _) = keys(&ijkl, None, "Super").unwrap();
        assert!(lit(&none).is_empty());
        let wasd: Vec<(String, String)> = [
            ("Mod+W", "focus-up"),
            ("Mod+A", "focus-left"),
            ("Mod+S", "focus-down"),
            ("Mod+D", "focus-right"),
        ]
        .map(|(c, a)| (c.to_owned(), a.to_owned()))
        .into();
        assert_eq!(
            labels(&keys(&wasd, None, "Super").unwrap().0),
            ["Super", "W", "A", "S", "D"],
            "rebound, the figure follows"
        );
        assert!(
            keys(&ijkl[..2], None, "Super").is_none(),
            "a way without a key: no figure"
        );
    }

    #[test]
    fn the_space_is_the_persons_grid_with_the_tiles_at_hand() {
        let kinds = |shapes: &[Shape], kind| shapes.iter().filter(|s| s.kind == kind).count();
        let grid = Space {
            grid: (3, 3),
            at: 4,
            tiles: vec![
                [0.0, 0.0, 0.5, 1.0],
                [0.5, 0.0, 0.5, 0.5],
                [0.5, 0.5, 0.5, 0.5],
            ],
            zoom: Some(0.5),
        };
        let (shapes, size, _) = space(&grid, Figure::Space);
        assert_eq!(
            (
                kinds(&shapes, ShapeKind::Cell),
                kinds(&shapes, ShapeKind::Here),
                kinds(&shapes, ShapeKind::Tile),
                kinds(&shapes, ShapeKind::Frame)
            ),
            (8, 1, 3, 0)
        );
        assert!(
            size.0 <= FIGURE_W
                && shapes.iter().all(|s| s.at.0 >= 0
                    && s.at.1 >= 0
                    && s.at.0 + s.size.0 <= size.0
                    && s.at.1 + s.size.1 <= size.1)
        );
        let here = shapes.iter().find(|s| s.kind == ShapeKind::Here).unwrap();
        for tile in shapes.iter().filter(|s| s.kind == ShapeKind::Tile) {
            assert!(
                tile.at.0 >= here.at.0 && tile.at.0 + tile.size.0 <= here.at.0 + here.size.0,
                "the tiles in the cell at hand"
            );
        }
        let empty = Space {
            tiles: Vec::new(),
            ..grid.clone()
        };
        assert_eq!(
            kinds(&space(&empty, Figure::Space).0, ShapeKind::Tile),
            2,
            "an empty cell shows how it splits"
        );
        let (seen, seen_size, _) = space(&grid, Figure::Overview);
        let frame = seen.iter().find(|s| s.kind == ShapeKind::Frame).unwrap();
        assert!(
            frame.size.0 < seen_size.0 && frame.size.0 > here.size.0,
            "the overview sees the cell and around it: {frame:?}"
        );
        let (whole, whole_size, _) = space(&grid, Figure::Whole);
        assert_eq!(
            whole
                .iter()
                .find(|s| s.kind == ShapeKind::Frame)
                .unwrap()
                .size,
            whole_size,
            "the whole grid framed"
        );
        let wide = Space {
            grid: (1, 9),
            ..empty
        };
        assert!(
            space(&wide, Figure::Space).1.0 <= FIGURE_W,
            "nine across fit"
        );
    }

    #[test]
    fn the_grids_are_a_row_a_display_the_one_shown_lit() {
        let grid = |number, shown, used: &[usize]| GridBox {
            number,
            shape: (3, 3),
            used: (0..9).map(|i| used.contains(&i)).collect(),
            shown,
        };
        let one = [Shelf {
            name: "eDP-1".into(),
            grids: vec![grid(1, true, &[4]), grid(2, false, &[0, 4])],
        }];
        let kinds = |shapes: &[Shape], kind| shapes.iter().filter(|s| s.kind == kind).count();
        let (shapes, words, size, _) = grids(&one, Figure::Grids);
        assert_eq!(
            (
                kinds(&shapes, ShapeKind::Cell),
                kinds(&shapes, ShapeKind::Tile),
                kinds(&shapes, ShapeKind::Here),
                kinds(&shapes, ShapeKind::Frame)
            ),
            (15, 3, 1, 1)
        );
        assert_eq!(
            words.iter().map(|(_, w)| w.as_str()).collect::<Vec<_>>(),
            ["1", "2"],
            "one display, no names"
        );
        assert!(
            shapes.iter().all(|s| s.at.0 >= 0
                && s.at.1 >= 0
                && s.at.0 + s.size.0 <= size.0
                && s.at.1 + s.size.1 <= size.1),
            "{size:?} {shapes:?}"
        );
        let (shapes, words, _, _) = grids(&one, Figure::Displays);
        assert_eq!(
            kinds(&shapes, ShapeKind::Frame),
            2,
            "another display beside"
        );
        assert_eq!(words.len(), 4, "named rows: {words:?}");
        let two = [
            one[0].clone(),
            Shelf {
                name: "DP-1".into(),
                grids: vec![grid(3, true, &[])],
            },
        ];
        assert_eq!(
            kinds(&grids(&two, Figure::Displays).0, ShapeKind::Frame),
            2,
            "two displays, none made up"
        );
    }
}
