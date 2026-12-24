//! The special characters and emoji the picker offers: their names in Korean and English, their
//! groups, and the search for one by name.

mod haystack;
mod search;
mod table;
#[cfg(test)]
mod tests;

/// One character (or emoji sequence) as it is typed into an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Symbol {
    pub text: &'static str,
    pub ko: &'static str,
    pub en: &'static str,
    pub group: Group,
}

macro_rules! groups {
    ($($variant:ident $name:literal $kind:ident,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Group { $($variant,)* }

        impl Group {
            /// In the order the picker shows them.
            pub const ALL: &[Group] = &[$(Group::$variant,)*];

            pub fn name(self) -> &'static str {
                match self { $(Group::$variant => $name,)* }
            }

            /// Drawn with the colour emoji font.
            pub fn emoji(self) -> bool {
                match self { $(Group::$variant => groups!(@$kind),)* }
            }
        }
    };
    (@emoji) => { true };
    (@text) => { false };
}

groups! {
    Smileys "smileys" emoji,
    People "people" emoji,
    Animals "animals" emoji,
    Food "food" emoji,
    Travel "travel" emoji,
    Activities "activities" emoji,
    Objects "objects" emoji,
    Signs "signs" emoji,
    Flags "flags" emoji,
    Punctuation "punctuation" text,
    Arrows "arrows" text,
    Shapes "shapes" text,
    Math "math" text,
    Currency "currency" text,
    Units "units" text,
    Enclosed "enclosed" text,
    Greek "greek" text,
    Lines "lines" text,
    Other "other" text,
}

/// Every symbol, group after group in `Group::ALL`'s order.
pub fn all() -> &'static [Symbol] {
    &table::TABLE.symbols
}

/// The symbols of one group.
pub fn of(group: Group) -> &'static [Symbol] {
    table::TABLE.of(group)
}

/// The symbol typed as `text`, for the ones used lately, kept by their text.
pub fn find(text: &str) -> Option<&'static Symbol> {
    all().iter().find(|symbol| symbol.text == text)
}

/// The symbols `query` finds, best first; `recent` (their texts, latest first) goes first among
/// equally good ones.
pub fn search(query: &str, recent: &[String]) -> Vec<&'static Symbol> {
    search::search(query, recent)
}
