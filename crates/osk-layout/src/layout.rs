use std::sync::OnceLock;

use crate::{
    Action, Board, Gives, KeyDef, Layer, Letters, LongFrom, Page, PageDef, Part, RowDef, Rows,
    Shape, ShapeKey, Stroke, Typed, action_label,
    keymap::{us_char, us_key},
    language::{Face, Slot},
    shape,
    text::{capital, is_letter, shown},
};

/// Full width in portrait, split to the two thumbs in landscape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Full,
    Split,
}

/// The board the keys come from when no shape of one's own writes a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    /// The 60% board with arrows.
    Full,
    /// A phone's: letters in four rows, symbols and functions on pages of their own.
    Mobile,
    /// The 60% board with wider letters under both thumbs.
    #[default]
    Wide,
}

impl Style {
    pub const ALL: [Self; 3] = [Self::Full, Self::Mobile, Self::Wide];

    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Mobile => "mobile",
            Self::Wide => "wide",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Full | Self::Wide => include_str!("../layouts/full.toml"),
            Self::Mobile => include_str!("../layouts/mobile.toml"),
        }
    }

    pub fn shape(self) -> &'static Shape {
        static FULL: OnceLock<Shape> = OnceLock::new();
        static MOBILE: OnceLock<Shape> = OnceLock::new();
        let cell = match self {
            Self::Full | Self::Wide => &FULL,
            Self::Mobile => &MOBILE,
        };
        cell.get_or_init(|| {
            shape::parse(self.text())
                .unwrap_or_else(|e| panic!("the built-in {} board: {e}", self.name()))
        })
    }
}

/// What the keyboard is made of besides its letters: the built-in board of each form, a shape of
/// one's own over it, and how wide the split keyboard's halves are.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrangement {
    /// The board of the full-width keyboard, and of the split one.
    pub style: Style,
    pub split_style: Style,
    pub shape: Option<Shape>,
    /// Each half of the split keyboard takes this share of the width.
    pub split_width: f64,
}

impl Default for Arrangement {
    fn default() -> Self {
        Self {
            style: Style::default(),
            split_style: Style::default(),
            shape: None,
            split_width: SPLIT_FRACTION,
        }
    }
}

impl Arrangement {
    pub const FULL: Self = Self {
        style: Style::Full,
        split_style: Style::Full,
        shape: None,
        split_width: SPLIT_FRACTION,
    };

    pub fn style(&self, form: Form) -> Style {
        match form {
            Form::Full => self.style,
            Form::Split => self.split_style,
        }
    }

    fn has(&self, form: Form, page: Page) -> bool {
        let own = self.shape.as_ref().and_then(|s| s.page(page));
        own.or_else(|| self.style(form).shape().page(page))
            .is_some()
    }

    /// A page as one's own shape writes it, or as the board does (its first page of symbols
    /// for one it does not have), with the width its rows spread over.
    fn page(&self, form: Form, page: Page) -> (&PageDef, f64) {
        let style = self.style(form);
        let board = style.shape();
        let units = |def: &PageDef, s: &Shape| def.units.or(s.units).or(board.units).unwrap_or(0.0);
        match self
            .shape
            .as_ref()
            .and_then(|s| s.page(page).map(|def| (def, units(def, s))))
        {
            Some(found) => found,
            None => {
                let def = board
                    .page(page)
                    .or_else(|| board.page(Page::Symbols))
                    .unwrap_or_else(|| {
                        panic!(
                            "the built-in {} board has no {} page",
                            style.name(),
                            page.name()
                        )
                    });
                (def, units(def, board))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// What it shows; what it types is its action's.
    pub label: String,
    pub action: Action,
    /// Position and size in pixels within the keyboard area.
    pub rect: (f64, f64, f64, f64),
    /// What a finger on a flick key gives where it lands, then to the left, up, right and down;
    /// empty for any other key.
    pub flick: Vec<Key>,
}

/// Something else a key types.
#[derive(Debug, Clone)]
pub(crate) struct Offer {
    pub label: String,
    pub action: Action,
    /// A short way to what another page has, not a letter of the language.
    pub shortcut: bool,
}

/// A key of a row before it is placed; without an action, room left empty.
#[derive(Debug, Clone)]
pub(crate) struct Cell {
    label: String,
    action: Option<Action>,
    width: f64,
    pub offers: Vec<Offer>,
    flick: Vec<Offer>,
}

impl Cell {
    fn new(label: String, action: Action, width: f64) -> Self {
        Self {
            label,
            action: Some(action),
            width,
            offers: Vec::new(),
            flick: Vec::new(),
        }
    }

    fn room(width: f64) -> Self {
        Self {
            label: String::new(),
            action: None,
            width,
            offers: Vec::new(),
            flick: Vec::new(),
        }
    }

    fn types(&self) -> bool {
        matches!(self.action, Some(Action::Type(_))) && self.flick.is_empty()
    }
}

struct Row {
    cells: Vec<Cell>,
    split: Option<usize>,
    indent: f64,
}

impl Row {
    fn width(&self) -> f64 {
        self.indent + self.cells.iter().map(|c| c.width).sum::<f64>()
    }
}

/// A key and what a long press on it finds by itself.
pub(crate) struct Placed {
    pub key: Key,
    pub offers: Vec<Offer>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placement {
    Keys,
    Offers,
    SourceFor(Page),
}

/// A board as it is shown: its letters on an arrangement, in a form and a size.
#[derive(Debug, Clone, Copy)]
pub struct View<'a> {
    pub arrangement: &'a Arrangement,
    pub letters: &'a Letters,
    /// Only what the keymap types shows.
    pub keys_only: bool,
    pub form: Form,
    pub size: (f64, f64),
}

impl<'a> View<'a> {
    pub fn new(
        arrangement: &'a Arrangement,
        board: &'a Board,
        form: Form,
        size: (f64, f64),
    ) -> Self {
        Self {
            arrangement,
            letters: board.shown(),
            keys_only: board.keys_only,
            form,
            size,
        }
    }

    /// The page a layer shows, and whether shifted.
    pub(crate) fn page_of(&self, layer: Layer) -> (Page, bool) {
        let letters = if self.letters.is_flick() && self.arrangement.has(self.form, Page::Flick) {
            Page::Flick
        } else {
            Page::Letters
        };
        match layer {
            Layer::Letters => (letters, false),
            Layer::LettersShift => (letters, true),
            Layer::Symbols => (Page::Symbols, false),
            Layer::Symbols2 => (Page::Symbols2, false),
            Layer::Function => (Page::Function, false),
        }
    }

    /// The keys of `layer`, laid out in the keyboard's area.
    pub fn keys(&self, layer: Layer) -> Vec<Key> {
        let (page, shift) = self.page_of(layer);
        self.placed(page, shift, Placement::Keys)
            .into_iter()
            .map(|p| p.key)
            .collect()
    }

    /// Where a long press on `page` looks.
    pub(crate) fn long(&self, page: Page) -> &'a [LongFrom] {
        &self.arrangement.page(self.form, page).0.long
    }

    fn typed(&self, text: &str) -> Action {
        Action::Type(Typed {
            gives: Gives::Text(text.to_owned()),
            stroke: self.letters.keymap().stroke(text),
        })
    }

    fn shows(&self, text: &str) -> String {
        shown(text, self.letters.language().rtl)
    }

    fn offer(&self, text: &str, shortcut: bool) -> Offer {
        Offer {
            label: self.shows(text),
            action: self.typed(text),
            shortcut,
        }
    }

    /// Whether what the language writes here can be typed: always, but where only keys go.
    fn typable(&self, text: &str) -> bool {
        !self.keys_only || self.letters.keymap().stroke(text).is_some()
    }

    fn text_cell(&self, text: &str, width: f64) -> Cell {
        Cell::new(self.shows(text), self.typed(text), width)
    }

    fn face(&self, face: &Face, width: f64) -> Cell {
        let action = match &face.gives {
            Gives::Text(text) | Gives::Dead(text) => self.typed(text),
            Gives::Us(c) => Action::Type(Typed {
                gives: Gives::Us(*c),
                stroke: us_key(*c).map(|(code, shift)| Stroke {
                    code,
                    shift,
                    level3: false,
                }),
            }),
        };
        let mut cell = Cell::new(self.shows(&face.shown), action, width);
        cell.offers = face.long.iter().map(|t| self.offer(t, false)).collect();
        cell
    }

    fn slot(&self, slot: &Slot, shift: bool) -> Cell {
        match slot {
            Slot::Letter { plain, shift: over } => self.face(if shift { over } else { plain }, 1.0),
            Slot::Flick(kana) => {
                let flick: Vec<Offer> = kana.iter().map(|k| self.offer(k, false)).collect();
                Cell {
                    flick,
                    ..self.text_cell(&kana[0], 1.0)
                }
            }
            Slot::CycleKana => Cell::new(action_label(&Action::CycleKana), Action::CycleKana, 1.0),
        }
    }

    /// The face an input method gives the key with `us` on it, if it has one there.
    fn method_face(&self, us: char, shift: bool, width: f64) -> Option<Cell> {
        match self.letters.label(us)? {
            Slot::Letter { plain, shift: over } => {
                // Without a Shift of its own, a shifted key is the keymap's.
                if shift && !self.letters.has_shift() {
                    return None;
                }
                Some(self.face(if shift { over } else { plain }, width))
            }
            Slot::Flick(_) | Slot::CycleKana => None,
        }
    }

    fn char_cell(&self, def: &KeyDef, page: Page, shift: bool) -> Cell {
        let ShapeKey::Char {
            plain,
            shift: shifted,
        } = def.key
        else {
            unreachable!("asked for a character key only");
        };
        let language = self.letters.language();
        let symbols = match page {
            Page::Symbols | Page::Symbols2 => true,
            Page::Letters | Page::Flick | Page::Function => false,
        };
        let part = match def.part {
            Some(Part::Comma) => &language.comma,
            Some(Part::Period) => &language.period,
            None => &Vec::new(),
        };
        let digit = plain
            .to_digit(10)
            .filter(|_| symbols)
            .and_then(|d| language.digits.get((d as usize + 9) % 10));
        let mut cell = if let Some((first, rest)) = part.split_first()
            && self.typable(first)
        {
            let mut cell = self.text_cell(first, def.width);
            cell.offers = rest.iter().map(|t| self.offer(t, false)).collect();
            cell
        } else if let Some(digit) = digit
            && self.typable(digit)
        {
            let mut cell = self.text_cell(digit, def.width);
            cell.offers.push(self.offer(&plain.to_string(), false));
            cell
        } else if page == Page::Letters
            && let Some(cell) = self.method_face(plain, shift, def.width)
        {
            cell
        } else {
            let text = own_text(plain, shifted, shift);
            self.text_cell(&text, def.width)
        };
        let label = if shift {
            def.shift_label.as_ref().or(def.label.as_ref())
        } else {
            def.label.as_ref()
        };
        if let Some(label) = label {
            cell.label.clone_from(label);
        }
        cell
    }

    fn code_cell(
        &self,
        code: u32,
        own: Option<(char, Option<char>)>,
        shift: bool,
        width: f64,
    ) -> Cell {
        if let Some(cell) = us_char(code, false).and_then(|c| self.method_face(c, shift, width)) {
            return cell;
        }
        if let Some((plain, shifted)) = own {
            return self.text_cell(&own_text(plain, shifted, shift), width);
        }
        let keymap = self.letters.keymap();
        let here = |level: usize| keymap.text(code, level);
        let Some(text) = here(shift as usize)
            .map(str::to_owned)
            .or_else(|| us_char(code, shift).map(String::from))
        else {
            let action = Action::Key(code);
            return Cell::new(action_label(&action), action, width);
        };
        let mut cell = self.text_cell(&text, width);
        if keymap.is_dead(code, shift as usize) {
            cell.action = Some(Action::Type(Typed {
                gives: Gives::Dead(text),
                stroke: Some(Stroke {
                    code,
                    shift,
                    level3: false,
                }),
            }));
        }
        if let Some(name) = self
            .letters
            .name_of(code, shift)
            .filter(|_| !self.keys_only)
        {
            cell.label = self.shows(name);
            if let (Some(us), Some(Action::Type(typed))) = (us_char(code, shift), &mut cell.action)
            {
                typed.gives = Gives::Us(us);
            }
        }
        let (near, far) = (2 + shift as usize, 3 - shift as usize);
        for text in [near, far].into_iter().filter_map(here) {
            let known = [here(0), here(1)].contains(&Some(text))
                || cell.offers.iter().any(|o| o.label == self.shows(text));
            if is_letter(text) && !known {
                cell.offers.push(self.offer(text, false));
            }
        }
        cell
    }

    fn cell(&self, def: &KeyDef, page: Page, shift: bool) -> Cell {
        let mut cell = match &def.key {
            ShapeKey::Char { .. } => self.char_cell(def, page, shift),
            ShapeKey::Code { code, own } => self.code_cell(*code, *own, shift, def.width),
            ShapeKey::Action(action) => {
                let label = match action {
                    Action::Page(None) => self.letters.language().abc.clone(),
                    Action::Type(_)
                    | Action::CycleKana
                    | Action::Shift
                    | Action::Backspace
                    | Action::Space
                    | Action::Enter
                    | Action::Language
                    | Action::Symbols
                    | Action::Function
                    | Action::Key(_)
                    | Action::Mod(_)
                    | Action::Page(Some(_)) => None,
                };
                let label = label.unwrap_or_else(|| action_label(action));
                Cell::new(label, action.clone(), def.width)
            }
            ShapeKey::Letters(_) => unreachable!("the rows of letters are laid out by themselves"),
        };
        if let Some(label) = &def.label
            && !matches!(def.key, ShapeKey::Char { .. })
        {
            cell.label.clone_from(label);
        }
        let listed = def.long.iter().map(|c| self.offer(&c.to_string(), true));
        cell.offers.extend(listed);
        self.only_keys(cell)
    }

    /// Where only keys go, what the keymap does not type is left out: its place stays empty.
    fn only_keys(&self, mut cell: Cell) -> Cell {
        if !self.keys_only {
            return cell;
        }
        let typed = |action: &Action| {
            if let Action::Type(typed) = action {
                typed.stroke.is_some()
            } else {
                true
            }
        };
        cell.offers.retain(|o| typed(&o.action));
        match &cell.action {
            Some(action) if !typed(action) => Cell::room(cell.width),
            _ => cell,
        }
    }

    /// The language's row `at` as cells, each offering the character in its place on `from`.
    fn letters_row(&self, at: usize, from: Option<Page>, shift: bool, offers: bool) -> Vec<Cell> {
        let symbols: Vec<Cell> = from
            .filter(|_| offers)
            .and_then(|page| {
                let row = self.arrangement.page(self.form, page).0.rows.get(at)?;
                let plain =
                    |k: &&KeyDef| matches!(k.key, ShapeKey::Char { .. }) && k.part.is_none();
                Some(
                    row.keys
                        .iter()
                        .filter(plain)
                        .map(|k| self.cell(k, page, false))
                        .collect(),
                )
            })
            .unwrap_or_default();
        self.letters.language().rows[at]
            .iter()
            .enumerate()
            .map(|(i, slot)| {
                let mut cell = self.slot(slot, shift);
                if let Some(symbol) = symbols.get(i)
                    && let Some(action) = &symbol.action
                    && cell.flick.is_empty()
                {
                    cell.offers.push(Offer {
                        label: symbol.label.clone(),
                        action: action.clone(),
                        shortcut: true,
                    });
                }
                self.only_keys(cell)
            })
            .collect()
    }

    /// The rows of a page, and the width they spread over.
    fn rows(&self, page: Page, shift: bool, offers: bool) -> (Vec<Row>, f64) {
        let (def, given) = self.arrangement.page(self.form, page);
        let language = self.letters.language();
        let letters_in = |r: &RowDef| {
            r.keys.iter().enumerate().find_map(|(i, k)| {
                if let ShapeKey::Letters(rows) = k.key {
                    Some((i, rows))
                } else {
                    None
                }
            })
        };
        // The row holding the language's last letters has keys beside them, no narrower than a
        // letter.
        let sides = |r: &RowDef| {
            r.keys
                .iter()
                .filter(|k| !matches!(k.key, ShapeKey::Letters(_)) && !self.left_out(&k.key))
                .count()
        };
        let mut next = 0;
        let mut taken: Vec<(&RowDef, Option<usize>)> = Vec::new();
        for r in &def.rows {
            match letters_in(r) {
                // A layout may type no letters.
                Some(_) if language.rows.is_empty() => {}
                Some((_, Rows::Rest)) => {
                    let rest = language.rows.len() - 1;
                    taken.extend((next..rest).map(|at| (r, Some(at))));
                    next = rest;
                }
                Some((_, Rows::Next)) => {
                    taken.push((r, Some(next)));
                    next += 1;
                }
                None => taken.push((r, None)),
            }
        }
        let units = taken
            .iter()
            .filter_map(|(r, at)| Some(language.rows[(*at)?].len() + sides(r)))
            .fold(given, |most, n| most.max(n as f64));
        let mut rows: Vec<Row> = taken
            .into_iter()
            .map(|(r, at)| match (at, letters_in(r)) {
                (Some(at), Some((place, _))) => {
                    let letters = self.letters_row(at, r.keys[place].long_from, shift, offers);
                    self.around(r, place, letters, (page, shift), units)
                }
                _ => Row {
                    cells: r.keys.iter().map(|k| self.cell(k, page, shift)).collect(),
                    split: r.split,
                    indent: r.indent,
                },
            })
            .collect();
        let units = rows.iter().map(Row::width).fold(units, f64::max);
        // Where the letters are wider than the shape, the space bar takes what its row has left.
        if units > given {
            for row in &mut rows {
                let left = units - row.width();
                let space = |c: &&mut Cell| c.action == Some(Action::Space);
                if left > 0.0
                    && let Some(space) = row.cells.iter_mut().find(space)
                {
                    space.width += left;
                }
            }
        }
        (rows, units)
    }

    /// ⇧ beside letters it does not change.
    fn left_out(&self, key: &ShapeKey) -> bool {
        *key == ShapeKey::Action(Action::Shift) && !self.letters.has_shift()
    }

    /// A row of letters with the keys `r` puts beside them, which share what is left of `units`
    /// by their widths; letters alone stand in the middle. Split, half the letters go left.
    fn around(
        &self,
        r: &RowDef,
        place: usize,
        letters: Vec<Cell>,
        (page, shift): (Page, bool),
        units: f64,
    ) -> Row {
        let n = letters.len();
        let split = r.split.map_or(
            place + n.div_ceil(2),
            |s| {
                if s > place { s + n - 1 } else { s }
            },
        );
        let left = units - n as f64;
        let wide = |keep: &dyn Fn(&KeyDef) -> bool| {
            let sides = r.keys.iter().enumerate().filter(|(i, _)| *i != place);
            sides
                .map(|(_, k)| k)
                .filter(|k| keep(k))
                .map(|k| k.width)
                .sum::<f64>()
        };
        let all = wide(&|_| true);
        if all == 0.0 {
            return Row {
                cells: letters,
                split: Some(split),
                indent: left / 2.0,
            };
        }
        let width = |k: &KeyDef| (left * k.width / all).max(1.0);
        let kept: f64 = r
            .keys
            .iter()
            .enumerate()
            .filter(|(i, k)| *i != place && !self.left_out(&k.key))
            .map(|(_, k)| width(k))
            .sum();
        let mut letters = Some(letters);
        let mut cells = Vec::new();
        for (i, key) in r.keys.iter().enumerate() {
            if i == place {
                cells.extend(letters.take().into_iter().flatten());
            } else if self.left_out(&key.key) {
                cells.push(Cell::room((left - kept).max(0.0)));
            } else {
                cells.push(Cell {
                    width: width(key),
                    ..self.cell(key, page, shift)
                });
            }
        }
        Row {
            cells,
            split: Some(split),
            indent: 0.0,
        }
    }

    fn wide(&self, page: Page) -> bool {
        if self.arrangement.style(self.form) != Style::Wide
            || self.arrangement.shape.as_ref().is_some_and(|s| {
                s.page(Page::Letters).is_some()
                    || s.page(Page::Symbols).is_some()
                    || s.page(page).is_some()
            })
        {
            return false;
        }
        // A punctuation position can be a letter or a dead key in another language.
        let keymap = self.letters.keymap();
        "[];',./".chars().all(|plain| {
            let (code, _) = us_key(plain).expect("US punctuation");
            self.letters.label(plain).is_none()
                && [0, 1].into_iter().all(|level| {
                    !keymap.is_dead(code, level)
                        && self.letters.name_of(code, level != 0).is_none()
                        && keymap
                            .text(code, level)
                            .is_some_and(|s| s.chars().eq(us_char(code, level != 0)))
                })
        })
    }

    /// A page's keys in the keyboard's area. A long press finds the key at the same
    /// rectangle, so its source page follows the width of the key that asks.
    pub(crate) fn placed(&self, page: Page, shift: bool, placement: Placement) -> Vec<Placed> {
        let (mut rows, units) = self.rows(page, shift, placement == Placement::Offers);
        let size = self.size;
        let row_h = size.1 / rows.len() as f64;
        let mut keys = Vec::new();
        let wide = self.wide(page);
        let wide_letters = wide
            && (matches!(page, Page::Letters | Page::Function)
                || matches!(
                    placement,
                    Placement::SourceFor(Page::Letters | Page::Function)
                ));
        if wide && matches!(page, Page::Symbols | Page::Symbols2) {
            // The other copies of -, ' and ; stay on the number and home rows.
            for (row, at, text) in [(2, 6, "<"), (3, 3, ":"), (3, 4, "{"), (3, 5, "}")] {
                rows[row].cells[at] = self.only_keys(self.text_cell(text, 1.0));
            }
            if !wide_letters {
                rows[3].cells.swap(10, 11);
                rows[3].cells[10] = self.only_keys(self.text_cell("|", 1.0));
            }
        }
        if wide_letters {
            self.widen_letters(&mut rows, placement);
        }
        match self.form {
            Form::Full => {
                let unit = size.0 / units;
                for (i, row) in rows.iter().enumerate() {
                    place(
                        &mut keys,
                        &row.cells,
                        (row.indent * unit, i as f64 * row_h),
                        unit,
                        row_h,
                    );
                }
            }
            Form::Split => {
                let mut halves: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        // Widening the letters moves the midpoint. Keep Y, H and B on both halves.
                        match (wide_letters, i) {
                            (true, 1 | 2) => share(&row.cells, 6),
                            (true, 3) => share(&row.cells, 5),
                            _ => halves(row),
                        }
                    })
                    .collect();
                let width = |cells: &[Cell]| cells.iter().map(|k| k.width).sum::<f64>();
                let widest = rows
                    .iter()
                    .zip(&halves)
                    .map(|(row, (l, r))| (row.indent + width(l)).max(width(r)))
                    .fold(units / 2.0 + 0.75, f64::max);
                for (row, (left, right)) in rows.iter().zip(&mut halves) {
                    if row.split.is_none() {
                        continue;
                    }
                    let (Some(last), Some(first)) = (left.last().cloned(), right.first().cloned())
                    else {
                        continue;
                    };
                    if last.types() && width(right) + last.width <= widest {
                        right.insert(0, last);
                    } else if first.types() && row.indent + width(left) + first.width <= widest {
                        left.push(first);
                    }
                }
                let unit = size.0 * self.arrangement.split_width / widest;
                for (i, (row, (left, right))) in rows.iter().zip(&halves).enumerate() {
                    let y = i as f64 * row_h;
                    place(&mut keys, left, (row.indent * unit, y), unit, row_h);
                    let start = size.0 - width(right) * unit;
                    place(&mut keys, right, (start, y), unit, row_h);
                }
            }
        }
        keys
    }

    fn widen_letters(&self, rows: &mut [Row], placement: Placement) {
        rows[1].cells.drain(11..13); // [ ]
        rows[2].cells.drain(10..12); // ; '
        rows[2].cells[10].width += 0.2; // Enter
        let bottom = &mut rows[3].cells;
        bottom.remove(11); // Right Shift
        bottom.remove(8); // Comma
        bottom[0].width += 0.2;
        if placement == Placement::Offers {
            for text in [",", "/"] {
                if self.typable(text) {
                    bottom[8].offers.push(self.offer(text, true));
                }
            }
        }
        for (row, count) in rows[1..=3].iter_mut().zip([10, 9, 9]) {
            for cell in &mut row.cells[1..=count] {
                cell.width = 1.2;
            }
        }
    }
}

fn share(cells: &[Cell], index: usize) -> (Vec<Cell>, Vec<Cell>) {
    (cells[..=index].to_vec(), cells[index..].to_vec())
}

/// A row's keys under the left thumb and under the right: where the shape says, a space bar
/// under each thumb, or else about half the row each, with the key at the cut on both sides.
/// A row cut where the shape says repeats a character key at the cut only where the half has room.
fn halves(row: &Row) -> (Vec<Cell>, Vec<Cell>) {
    let cells = &row.cells;
    match (
        row.split,
        cells.iter().position(|k| k.action == Some(Action::Space)),
    ) {
        (Some(at), _) => (cells[..at].to_vec(), cells[at..].to_vec()),
        (None, Some(s)) => {
            let half_space = Cell {
                width: cells[s].width / 2.0,
                ..cells[s].clone()
            };
            let mut left = cells[..s].to_vec();
            left.push(half_space.clone());
            let mut right = vec![half_space];
            right.extend_from_slice(&cells[s + 1..]);
            (left, right)
        }
        (None, None) => {
            let at = split_point(cells, cells.iter().map(|k| k.width).sum::<f64>() / 2.0);
            let shared = if at > 0 && at < cells.len() {
                at - 1
            } else {
                at
            };
            (cells[..at].to_vec(), cells[shared..].to_vec())
        }
    }
}

/// Each half of the split keyboard takes this share of the width unless set.
pub(crate) const SPLIT_FRACTION: f64 = 0.36;

/// Index where the cumulative width first reaches `target`, so both halves get about half a row.
fn split_point(row: &[Cell], target: f64) -> usize {
    let mut acc = 0.0;
    for (i, k) in row.iter().enumerate() {
        if acc + k.width / 2.0 >= target {
            return i;
        }
        acc += k.width;
    }
    row.len()
}

/// What a character key of a shape types: `shift`, or the capital, with Shift.
fn own_text(plain: char, shifted: Option<char>, shift: bool) -> String {
    let plain = plain.to_string();
    if !shift {
        return plain;
    }
    shifted
        .map(String::from)
        .or_else(|| capital(&plain))
        .unwrap_or(plain)
}

fn place(keys: &mut Vec<Placed>, row: &[Cell], origin: (f64, f64), unit: f64, h: f64) {
    let mut x = origin.0;
    for c in row {
        let rect = (x, origin.1, c.width * unit, h);
        x += rect.2;
        let Some(action) = &c.action else { continue };
        let key = |label: &str, action: &Action, flick: Vec<Key>| Key {
            label: label.to_owned(),
            action: action.clone(),
            rect,
            flick,
        };
        let flick = c.flick.iter().map(|o| key(&o.label, &o.action, Vec::new()));
        keys.push(Placed {
            key: key(&c.label, action, flick.collect()),
            offers: c.offers.clone(),
        });
    }
}

/// The key under a touch, or the nearest one within its row when the touch falls in a gap.
pub fn hit(keys: &[Key], x: f64, y: f64) -> Option<&Key> {
    let inside = |k: &&Key| {
        x >= k.rect.0 && x < k.rect.0 + k.rect.2 && y >= k.rect.1 && y < k.rect.1 + k.rect.3
    };
    if let Some(k) = keys.iter().find(inside) {
        return Some(k);
    }
    let row: Vec<&Key> = keys
        .iter()
        .filter(|k| y >= k.rect.1 && y < k.rect.1 + k.rect.3)
        .collect();
    let gap = row.iter().map(|k| k.rect.2).fold(f64::INFINITY, f64::min) / 2.0;
    row.into_iter()
        .map(|k| (k, (x - (k.rect.0 + k.rect.2 / 2.0)).abs() - k.rect.2 / 2.0))
        .filter(|(_, d)| *d <= gap)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

#[cfg(test)]
pub(crate) mod testing {
    use std::sync::Arc;

    use super::*;
    use crate::{Hint, Keymap};

    /// A page of the Korean board or of the keymap's.
    #[derive(Debug, Clone, Copy)]
    pub enum On {
        Hangul,
        HangulShift,
        Latin,
        LatinShift,
        Symbols,
        Symbols2,
        Function,
    }

    pub const ALL_LAYERS: [On; 7] = [
        On::Hangul,
        On::HangulShift,
        On::Latin,
        On::LatinShift,
        On::Symbols,
        On::Symbols2,
        On::Function,
    ];

    fn with<T>(
        (keymap, on): (&Keymap, On),
        (arrangement, form, size): (&Arrangement, Form, (f64, f64)),
        read: impl FnOnce(&View, Layer) -> T,
    ) -> T {
        let keymap = Arc::new(keymap.clone());
        let (korean, layer) = match on {
            On::Hangul => (true, Layer::Letters),
            On::HangulShift => (true, Layer::LettersShift),
            On::Latin => (false, Layer::Letters),
            On::LatinShift => (false, Layer::LettersShift),
            On::Symbols => (false, Layer::Symbols),
            On::Symbols2 => (false, Layer::Symbols2),
            On::Function => (false, Layer::Function),
        };
        let letters = if korean {
            Letters::built_in("ko", keymap).unwrap()
        } else {
            Letters::of_keymap(keymap)
        };
        let view = View {
            arrangement,
            letters: &letters,
            keys_only: false,
            form,
            size,
        };
        read(&view, layer)
    }

    pub fn layout_on(
        keymap: &Keymap,
        arrangement: &Arrangement,
        form: Form,
        on: On,
        size: (f64, f64),
    ) -> Vec<Key> {
        with((keymap, on), (arrangement, form, size), |v, layer| {
            v.keys(layer)
        })
    }

    pub fn layout(arrangement: &Arrangement, form: Form, on: On, size: (f64, f64)) -> Vec<Key> {
        layout_on(&Keymap::us(), arrangement, form, on, size)
    }

    pub fn alternates(
        arrangement: &Arrangement,
        form: Form,
        on: On,
        size: (f64, f64),
        key: &Key,
    ) -> Vec<Key> {
        with(
            (&Keymap::us(), on),
            (arrangement, form, size),
            |v, layer| v.alternates(layer, key, true),
        )
    }

    pub fn hints(arrangement: &Arrangement, form: Form, on: On, size: (f64, f64)) -> Vec<Hint> {
        with(
            (&Keymap::us(), on),
            (arrangement, form, size),
            |v, layer| v.hints(layer, true),
        )
    }

    /// QWERTZ's letters: Y and Z change places, and there are more of them.
    pub fn german() -> Keymap {
        let letter = |lower, upper| [Some(lower), Some(upper), None, None];
        let moved = [
            (12, letter('ß', '?')),
            (21, letter('z', 'Z')),
            (26, letter('ü', 'Ü')),
            (39, letter('ö', 'Ö')),
            (40, letter('ä', 'Ä')),
            (44, letter('y', 'Y')),
            (86, letter('<', '>')),
        ];
        let us = (1..=53).filter_map(|code| {
            let at = |shift| crate::us_char(code, shift);
            Some((code, letter(at(false)?, at(true)?)))
        });
        Keymap::new("German", us.chain(moved), None)
    }

    /// The key typing `c` as text on a US keymap.
    pub fn text(c: char) -> Action {
        Action::Type(Typed {
            gives: Gives::Text(c.to_string()),
            stroke: Keymap::us().stroke(&c.to_string()),
        })
    }

    /// The key in the place of the US `c`, for an input method.
    pub fn place(c: char) -> Action {
        Action::Type(Typed {
            gives: Gives::Us(c),
            stroke: Keymap::us().stroke(&c.to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        testing::{ALL_LAYERS, On, alternates, layout, place, text},
        *,
    };
    use crate::{Modifier, code};

    #[test]
    fn the_default_board_has_equal_letters_and_keeps_every_key_in_place_on_fn() {
        let board = Arrangement::default();
        for (form, size) in [(Form::Full, (952.0, 250.0)), (Form::Split, (1520.0, 250.0))] {
            assert_eq!(board.style(form), Style::Wide);
            let letters = layout(&board, form, On::Hangul, size);
            for layer in [On::HangulShift, On::Latin, On::LatinShift, On::Function] {
                let keys = layout(&board, form, layer, size);
                assert!(
                    keys.iter()
                        .map(|k| k.rect)
                        .eq(letters.iter().map(|k| k.rect))
                );
            }
            let latin = layout(&board, form, On::Latin, size);
            let unit = find(&latin, "1").rect.2;
            for c in "abcdefghijklmnopqrstuvwxyz./".chars() {
                let key = find(&latin, &c.to_string());
                assert!((key.rect.2 - unit * 1.2).abs() < 1e-6, "{c}");
            }
            for (label, width) in [("123", 1.75), ("⏎", 2.45), ("⇧", 2.2)] {
                assert!((find(&latin, label).rect.2 - unit * width).abs() < 1e-6);
            }
            let slash = find(&latin, "/");
            assert_eq!(slash.action, text('/'));
            for (layer, c) in [(On::LatinShift, '?'), (On::Function, '/')] {
                let keys = layout(&board, form, layer, size);
                let key = find(&keys, &c.to_string());
                assert_eq!(key.rect, slash.rect);
                assert_eq!(key.action, text(c));
            }
            let offers = alternates(&board, form, On::Latin, size, &find(&latin, "."));
            for c in [',', '/'] {
                assert!(offers.iter().any(|k| k.action == text(c)));
            }
        }
    }

    #[test]
    fn wide_symbols_replace_the_right_shift_with_slash_and_keep_the_same_widths() {
        for form in [Form::Full, Form::Split] {
            let size = (1520.0, 250.0);
            let full = layout(&Arrangement::FULL, form, On::Symbols, size);
            let wide = layout(&Arrangement::default(), form, On::Symbols, size);
            assert!(wide.iter().map(|k| k.rect).eq(full.iter().map(|k| k.rect)));
            for (old, new) in full.iter().zip(&wide) {
                if old.action == Action::Shift && old.rect.0 > 0.0 {
                    assert_eq!(new.action, text('/'));
                } else if old.label == "/" {
                    assert_eq!(new.action, text('|'));
                } else if old.label == "\\" || old.action == Action::Shift {
                    assert_eq!(new, old);
                }
            }
        }
    }

    #[test]
    fn wide_keeps_the_full_board_for_other_punctuation_and_custom_pages() {
        let wide = Arrangement {
            split_style: Style::Wide,
            ..Arrangement::FULL
        };
        let size = (1280.0, 250.0);
        let german = testing::german();
        for layer in ALL_LAYERS {
            let de = |a| testing::layout_on(&german, a, Form::Split, layer, size);
            assert_eq!(de(&wide), de(&Arrangement::FULL));
        }
        for name in ["letters", "symbols", "symbols2"] {
            let shape = shape::parse(&format!(
                "version = 3\n[{name}]\n[[{name}.row]]\nkeys = [\"a\", \"b\"]\n"
            ))
            .unwrap();
            let custom = |style| Arrangement {
                split_style: style,
                shape: Some(shape.clone()),
                ..Arrangement::FULL
            };
            for layer in ALL_LAYERS {
                if name != "symbols2" || matches!(layer, On::Symbols2) {
                    let keys = |style| layout(&custom(style), Form::Split, layer, size);
                    assert_eq!(keys(Style::Wide), keys(Style::Full));
                }
            }
        }
    }

    #[test]
    fn wide_keeps_ascii_without_long_press_even_with_only_key_events() {
        let arrangement = Arrangement {
            split_style: Style::Wide,
            ..Arrangement::FULL
        };
        let letters = Letters::of_keymap(std::sync::Arc::new(crate::Keymap::us()));
        let view = View {
            arrangement: &arrangement,
            letters: &letters,
            keys_only: true,
            form: Form::Split,
            size: (1520.0, 250.0),
        };
        let keys: Vec<_> = [Layer::Letters, Layer::LettersShift, Layer::Symbols]
            .into_iter()
            .flat_map(|layer| view.keys(layer))
            .collect();
        for c in '!'..='~' {
            let (code, shift) = us_key(c).unwrap();
            let stroke = Stroke {
                code,
                shift,
                level3: false,
            };
            let label = c.to_string();
            let types = |k: &Key| {
                k.label == label
                    && matches!(&k.action, Action::Type(typed) if typed.stroke == Some(stroke))
            };
            assert!(keys.iter().any(types), "{c}");
        }
    }

    #[test]
    fn long_press_offers_the_shifted_key_and_the_symbol() {
        let size = (1500.0, 500.0);
        let labels = |layer, label| {
            let keys = layout(&Arrangement::FULL, Form::Full, layer, size);
            alternates(
                &Arrangement::FULL,
                Form::Full,
                layer,
                size,
                &find(&keys, label),
            )
            .into_iter()
            .map(|k| (k.label, k.action))
            .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(On::Hangul, "ㅂ"),
            [("ㅃ".to_owned(), place('Q')), ("·".to_owned(), text('·'))]
        );
        assert_eq!(
            labels(On::Hangul, "ㅁ"),
            [("@".to_owned(), text('@'))],
            "no ㅁ twice"
        );
        assert_eq!(
            labels(On::Latin, "a"),
            [("A".to_owned(), text('A')), ("@".to_owned(), text('@'))]
        );
        assert_eq!(labels(On::Latin, "1"), [("!".to_owned(), text('!'))]);
        assert!(labels(On::Latin, "Tab").is_empty());
        let split = layout(&Arrangement::FULL, Form::Split, On::Latin, (1600.0, 300.0));
        assert_eq!(
            alternates(
                &Arrangement::FULL,
                Form::Split,
                On::Latin,
                (1600.0, 300.0),
                &find(&split, "p")
            )[0]
            .label,
            "P"
        );
    }

    fn find(keys: &[Key], label: &str) -> Key {
        keys.iter().find(|k| k.label == label).cloned().unwrap()
    }

    #[test]
    fn every_row_spans_the_width() {
        for layer in ALL_LAYERS {
            let keys = layout(&Arrangement::FULL, Form::Full, layer, (1500.0, 500.0));
            for row in 0..5 {
                let y = row as f64 * 100.0;
                let span: f64 = keys
                    .iter()
                    .filter(|k| k.rect.1 == y)
                    .map(|k| k.rect.2)
                    .sum();
                assert!((span - 1500.0).abs() < 1e-9, "{layer:?} row {row}: {span}");
            }
        }
    }

    #[test]
    fn letters_numbers_modifiers_and_arrows_on_one_layout() {
        let keys = layout(&Arrangement::FULL, Form::Full, On::Hangul, (1500.0, 500.0));
        assert_eq!(find(&keys, "ㅂ").action, place('q'));
        assert_eq!(find(&keys, "ㅂ").rect.0, 150.0, "after a 1.5-unit Tab");
        assert_eq!(find(&keys, "1").action, text('1'));
        assert_eq!(find(&keys, "Ctrl").action, Action::Mod(Modifier::Ctrl));
        assert_eq!(
            find(&keys, "↑").rect.0,
            find(&keys, "↓").rect.0,
            "↑ sits over ↓"
        );
        let shifted = layout(
            &Arrangement::FULL,
            Form::Full,
            On::HangulShift,
            (1500.0, 500.0),
        );
        assert_eq!(find(&shifted, "ㄲ").action, place('R'));
        assert_eq!(
            find(&shifted, "!").action,
            text('!'),
            "shift reaches the number row"
        );
    }

    #[test]
    fn hold_layers_swap_keys_in_place() {
        let sym = layout(&Arrangement::FULL, Form::Full, On::Symbols, (1500.0, 500.0));
        let base = layout(&Arrangement::FULL, Form::Full, On::Latin, (1500.0, 500.0));
        assert_eq!(
            hit(&sym, 160.0, 150.0).unwrap().action,
            text('·'),
            "q becomes ·"
        );
        assert_eq!(hit(&base, 160.0, 150.0).unwrap().action, text('q'));
        let fun = layout(
            &Arrangement::FULL,
            Form::Full,
            On::Function,
            (1500.0, 500.0),
        );
        assert_eq!(find(&fun, "F12").action, Action::Key(code::F12));
        assert_eq!(find(&fun, "Home").rect, find(&base, "←").rect);
    }

    #[test]
    fn split_keeps_both_halves_at_the_edges() {
        let keys = layout(&Arrangement::FULL, Form::Split, On::Hangul, (1600.0, 300.0));
        assert_eq!(find(&keys, "Esc").rect.0, 0.0);
        let half = 1600.0 * SPLIT_FRACTION;
        assert!(
            keys.iter()
                .all(|k| k.rect.0 + k.rect.2 <= half + 1e-9 || k.rect.0 >= 1600.0 - half - 1e-9),
            "nothing in the middle"
        );
        for row in 0..5 {
            let y = row as f64 * 60.0;
            let row_end = keys
                .iter()
                .filter(|k| k.rect.1 == y)
                .map(|k| k.rect.0 + k.rect.2)
                .fold(0.0, f64::max);
            assert!(
                (row_end - 1600.0).abs() < 1e-9,
                "row {row} reaches the right edge"
            );
        }
        assert_eq!(
            keys.iter().filter(|k| k.action == Action::Space).count(),
            2,
            "space on both thumbs"
        );
    }

    #[test]
    fn the_key_at_the_cut_is_under_both_thumbs() {
        for board in [Arrangement::FULL, Arrangement::default()] {
            let keys = layout(&board, Form::Split, On::Latin, (1600.0, 300.0));
            for label in ["6", "y", "h", "b"] {
                let at: Vec<f64> = keys
                    .iter()
                    .filter(|k| k.label == label)
                    .map(|k| k.rect.0)
                    .collect();
                assert!(
                    at.len() == 2 && at[0] < 800.0 && at[1] > 800.0,
                    "{label} on both sides: {at:?}"
                );
            }
            assert_eq!(keys.iter().filter(|k| k.label == "t").count(), 1);
        }
        let mobile = Arrangement {
            split_style: Style::Mobile,
            ..Arrangement::FULL
        };
        let hangul = layout(&mobile, Form::Split, On::Hangul, (1600.0, 300.0));
        let twice: Vec<&str> = hangul
            .iter()
            .filter(|k| k.action != Action::Space)
            .filter(|k| hangul.iter().filter(|o| o.label == k.label).count() == 2)
            .map(|k| k.label.as_str())
            .collect();
        assert_eq!(
            twice,
            ["ㅎ", "ㅎ", "ㅍ", "ㅍ"],
            "where the shape cuts, a key repeats only where its half has room"
        );
        assert!(
            (find(&hangul, "ㅂ").rect.2 - 1600.0 * SPLIT_FRACTION / 5.75).abs() < 1e-9,
            "the keys stay as wide as without the repeat"
        );
    }

    #[test]
    fn the_split_halves_are_as_wide_as_set() {
        let narrow = Arrangement {
            split_width: 0.3,
            ..Arrangement::FULL
        };
        let keys = layout(&narrow, Form::Split, On::Hangul, (1600.0, 300.0));
        let half = 1600.0 * 0.3;
        assert!(
            keys.iter()
                .all(|k| k.rect.0 + k.rect.2 <= half + 1e-9 || k.rect.0 >= 1600.0 - half - 1e-9)
        );
        let left_end = |a: &Arrangement| {
            layout(a, Form::Split, On::Hangul, (1600.0, 300.0))
                .iter()
                .map(|k| k.rect.0 + k.rect.2)
                .filter(|&x| x < 800.0)
                .fold(0.0, f64::max)
        };
        assert!(
            left_end(&narrow) < left_end(&Arrangement::FULL) * 0.85,
            "narrower than the default"
        );
    }

    #[test]
    fn hits_keys() {
        let keys = layout(&Arrangement::FULL, Form::Full, On::Hangul, (1500.0, 500.0));
        assert_eq!(hit(&keys, 5.0, 50.0).unwrap().label, "Esc");
        assert_eq!(hit(&keys, 180.0, 250.0).unwrap().label, "ㅁ");
        assert!(hit(&keys, 500.0, 550.0).is_none());
    }
}

#[cfg(test)]
mod mobile_tests {
    use super::{
        testing::{ALL_LAYERS, On, alternates, german, hints, layout, layout_on, text},
        *,
    };
    use crate::{Modifier, code};

    const MOBILE: Arrangement = Arrangement {
        style: Style::Mobile,
        split_style: Style::Mobile,
        shape: None,
        split_width: SPLIT_FRACTION,
    };
    const SIZE: (f64, f64) = (1000.0, 400.0);

    fn find(keys: &[Key], label: &str) -> Key {
        keys.iter()
            .find(|k| k.label == label)
            .cloned()
            .unwrap_or_else(|| panic!("no {label}"))
    }

    #[test]
    fn every_ascii_character_is_on_a_letter_or_symbol_page() {
        let typed: Vec<char> = [On::Latin, On::LatinShift, On::Symbols, On::Symbols2]
            .into_iter()
            .flat_map(|l| layout(&MOBILE, Form::Full, l, SIZE))
            .filter_map(|k| match k.action {
                Action::Type(Typed {
                    gives: Gives::Text(text),
                    ..
                }) => text.chars().next(),
                _ => None,
            })
            .collect();
        let missing: String = (0x21u8..=0x7e)
            .map(char::from)
            .filter(|c| !typed.contains(c))
            .collect();
        assert!(missing.is_empty(), "not on the board: {missing}");
    }

    #[test]
    fn four_rows_of_ten_units_with_the_middle_row_set_in() {
        let keys = layout(&MOBILE, Form::Full, On::Hangul, SIZE);
        assert_eq!(find(&keys, "ㅂ").rect, (0.0, 0.0, 100.0, 100.0));
        assert_eq!(find(&keys, "ㅁ").rect.0, 50.0, "half a key in");
        assert_eq!(
            hit(&keys, 10.0, 150.0).unwrap().label,
            "ㅁ",
            "the gap before it is its own"
        );
        assert_eq!(find(&keys, "⌫").rect, (850.0, 200.0, 150.0, 100.0));
        assert_eq!(
            keys.iter()
                .filter(|k| k.rect.1 == 300.0)
                .map(|k| k.label.as_str())
                .collect::<Vec<_>>(),
            ["123", "한/영", ",", "", ".", "⏎"]
        );
        for layer in ALL_LAYERS {
            for row in 0..4 {
                let y = row as f64 * 100.0;
                let end = layout(&MOBILE, Form::Full, layer, SIZE)
                    .iter()
                    .filter(|k| k.rect.1 == y)
                    .map(|k| k.rect.0 + k.rect.2)
                    .fold(0.0, f64::max);
                assert!(end <= 1000.0 + 1e-9, "{layer:?} row {row} ends at {end}");
            }
        }
    }

    #[test]
    fn split_puts_consonants_left_and_vowels_right() {
        let keys = layout(&MOBILE, Form::Split, On::Hangul, (1600.0, 400.0));
        let left = |label: &str| find(&keys, label).rect.0 < 800.0;
        for c in [
            "ㅂ", "ㅈ", "ㄷ", "ㄱ", "ㅅ", "ㅁ", "ㄴ", "ㅇ", "ㄹ", "ㅎ", "ㅋ", "ㅌ", "ㅊ", "ㅍ",
            "⇧", "123",
        ] {
            assert!(left(c), "{c} on the left");
        }
        for c in [
            "ㅛ", "ㅕ", "ㅑ", "ㅐ", "ㅔ", "ㅗ", "ㅓ", "ㅏ", "ㅣ", "ㅠ", "ㅜ", "ㅡ", "⌫", "⏎",
        ] {
            assert!(!left(c), "{c} on the right");
        }
        assert_eq!(
            keys.iter().filter(|k| k.action == Action::Space).count(),
            2,
            "space on both thumbs"
        );
        let half = 1600.0 * SPLIT_FRACTION;
        assert!(
            keys.iter()
                .all(|k| k.rect.0 + k.rect.2 <= half + 1e-9 || k.rect.0 >= 1600.0 - half - 1e-9),
            "nothing in the middle"
        );
    }

    #[test]
    fn a_long_press_offers_the_shifted_letter_then_the_symbol_in_its_place() {
        let offered = |layer, label: &str| {
            let keys = layout(&MOBILE, Form::Full, layer, SIZE);
            alternates(&MOBILE, Form::Full, layer, SIZE, &find(&keys, label))
                .into_iter()
                .map(|k| k.label)
                .collect::<Vec<_>>()
        };
        assert_eq!(offered(On::Hangul, "ㅂ"), ["ㅃ", "1"]);
        assert_eq!(offered(On::Hangul, "ㅁ"), ["@"]);
        assert_eq!(offered(On::Latin, "q"), ["Q", "1"]);
        assert_eq!(offered(On::Latin, "l"), ["L", ")"]);
        assert_eq!(offered(On::Latin, "m"), ["M", "?"]);
        assert_eq!(offered(On::Latin, "."), ["…", "!", "?"]);
        let symbols = layout(&MOBILE, Form::Full, On::Symbols, SIZE);
        let row = |keys: &[Key], y: f64| {
            keys.iter()
                .filter(|k| k.rect.1 == y && matches!(k.action, Action::Type(_)))
                .map(|k| k.label.clone())
                .collect::<Vec<_>>()
        };
        let letters = layout(&MOBILE, Form::Full, On::Latin, SIZE);
        for (y, of) in [(100.0, 100.0), (200.0, 200.0)] {
            let longs: Vec<String> = row(&letters, y)
                .iter()
                .map(|l| offered(On::Latin, l)[1].clone())
                .collect();
            assert_eq!(
                longs,
                row(&symbols, of)[..longs.len()],
                "row at {y} offers the 123 page's row in order"
            );
        }
        let hints = hints(&MOBILE, Form::Full, On::Hangul, SIZE);
        let at = |label: &str| {
            hints
                .iter()
                .find(|h| h.0 == find(&layout(&MOBILE, Form::Full, On::Hangul, SIZE), label).rect)
                .map(|h| (h.1.clone(), h.2.clone()))
        };
        assert_eq!(at("ㅂ"), Some((Some("ㅃ".into()), Some("1".into()))));
        assert_eq!(at("ㅁ"), Some((None, Some("@".into()))));
    }

    #[test]
    fn page_keys_and_the_function_page() {
        let symbols = layout(&MOBILE, Form::Full, On::Symbols, SIZE);
        assert_eq!(find(&symbols, "ABC").action, Action::Page(None));
        assert_eq!(
            find(&symbols, "#+=").action,
            Action::Page(Some(Layer::Symbols2))
        );
        assert_eq!(
            find(&symbols, "Fn").action,
            Action::Page(Some(Layer::Function))
        );
        assert_eq!(
            find(&symbols, "ABC").rect,
            find(&layout(&MOBILE, Form::Full, On::Latin, SIZE), "123").rect,
            "ABC where 123 was"
        );
        let more = layout(&MOBILE, Form::Full, On::Symbols2, SIZE);
        assert_eq!(
            find(&more, "123").action,
            Action::Page(Some(Layer::Symbols))
        );
        assert_eq!(find(&more, "[").action, text('['));
        let function = layout(&MOBILE, Form::Full, On::Function, SIZE);
        for label in [
            "F1", "F12", "Esc", "Tab", "Del", "Ctrl", "Alt", "Super", "←", "↑", "↓", "→", "PgUp",
            "Home",
        ] {
            find(&function, label);
        }
        assert_eq!(find(&function, "Ctrl").action, Action::Mod(Modifier::Ctrl));
        let full = Arrangement {
            split_style: Style::Mobile,
            ..Arrangement::FULL
        };
        assert_eq!(
            find(&layout(&full, Form::Full, On::Symbols2, SIZE), "Esc").action,
            Action::Key(code::ESC),
            "a board without the page shows its symbols"
        );
        assert_eq!(
            layout(&full, Form::Split, On::Hangul, SIZE).len(),
            layout(&MOBILE, Form::Split, On::Hangul, SIZE).len(),
            "each form its own board"
        );
    }

    #[test]
    fn a_keymaps_letters_are_all_on_its_board() {
        let layout = |form, on, size| layout_on(&german(), &MOBILE, form, on, size);
        let keys = layout(Form::Full, On::Latin, SIZE);
        for c in ["ü", "ö", "ä", "z", "y"] {
            find(&keys, c);
        }
        assert!(
            !keys
                .iter()
                .any(|k| k.label == "<" || k.label == ";" || k.label == "["),
            "no punctuation from the US places"
        );
        let split = layout(Form::Split, On::Latin, (1600.0, 400.0));
        assert!(
            find(&split, "c").rect.0 < 800.0 && find(&split, "b").rect.0 > 800.0,
            "the split stays after v"
        );
        assert_eq!(keys.iter().filter(|k| k.rect.1 == 0.0).count(), 11);
        let us = super::testing::layout(&MOBILE, Form::Full, On::Latin, SIZE);
        assert_eq!(us.iter().filter(|k| k.rect.1 == 0.0).count(), 10);
    }
}

#[cfg(test)]
mod arrangement_tests {
    use super::{
        testing::{On, german, layout, layout_on, place, text},
        *,
    };
    use crate::parse;

    const SIZE: (f64, f64) = (1500.0, 500.0);

    /// The key where the 60% board has the US `c`.
    fn at(keys: &[Key], c: char) -> &Key {
        let built = layout(&Arrangement::FULL, Form::Full, On::Latin, SIZE);
        let rect = built.iter().find(|k| k.action == text(c)).unwrap().rect;
        keys.iter().find(|k| k.rect == rect).unwrap()
    }

    #[test]
    fn keys_follow_the_keymap_by_position() {
        let full = |on| layout_on(&german(), &Arrangement::FULL, Form::Full, on, SIZE);
        let keys = full(On::Latin);
        let label = |c| at(&keys, c).label.as_str();
        assert_eq!(
            [label('y'), label('z'), label('-'), label('['), label('q')],
            ["z", "y", "ß", "ü", "q"]
        );
        let Action::Type(typed) = &at(&keys, 'y').action else {
            panic!("z is typed");
        };
        assert_eq!(typed.gives, Gives::Text("z".into()));
        assert_eq!(
            typed.stroke,
            Some(Stroke::plain(21)),
            "and goes out as that key"
        );
        assert_eq!(at(&full(On::LatinShift), 'y').label, "Z");

        let hangul = full(On::Hangul);
        assert_eq!(at(&hangul, 'y').label, "ㅛ", "2-bul stays where it is");
        assert_eq!(at(&hangul, 'y').action, place('y'));
        assert_eq!(at(&hangul, '-').label, "ß", "the rest as the keymap says");
    }

    #[test]
    fn a_shape_of_ones_own_takes_the_letters() {
        let shape = parse(
            r#"version = 3
[letters]
[[letters.row]]
keys = ["q", { code = 21 }, { code = 18, char = "f" }, { action = "backspace", width = 2 }]
[[letters.row]]
keys = [{ action = "esc" }, { action = "space", label = "space", width = 3 }]
"#,
        )
        .unwrap();
        let arrangement = Arrangement {
            shape: Some(shape),
            ..Default::default()
        };
        let full = |on| layout_on(&german(), &arrangement, Form::Full, on, SIZE);
        let labels = |on| -> Vec<String> { full(on).into_iter().map(|k| k.label).collect() };
        assert_eq!(labels(On::Latin), ["q", "z", "f", "⌫", "Esc", "space"]);
        assert_eq!(
            full(On::Latin)[0].rect,
            (0.0, 0.0, 100.0, 250.0),
            "spread as fifteen units"
        );
        assert_eq!(labels(On::LatinShift)[..3], ["Q", "Z", "F"]);
        assert_eq!(
            labels(On::HangulShift)[..3],
            ["ㅃ", "ㅛ", "ㄸ"],
            "an input method's keys by their places"
        );
        assert_eq!(
            labels(On::Symbols).len(),
            layout(&Arrangement::FULL, Form::Full, On::Symbols, SIZE).len(),
            "the symbols are built in"
        );
        let split = layout_on(
            &german(),
            &arrangement,
            Form::Split,
            On::Latin,
            (1600.0, 300.0),
        );
        assert_eq!(
            split.len(),
            8,
            "the space bar is cut in two, and the key at the cut repeats"
        );
    }
}
