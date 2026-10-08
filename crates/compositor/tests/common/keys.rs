//! The on-screen keyboard of a 952x1520 portrait output (see osk.rs): five rows of 50 px above
//! the bottom-edge zone (3.5 mm = 28.07 px, rounded up, plus 6 px); every row is fifteen units.

pub const TOP: f64 = 1520.0 - 35.0 - 250.0;

/// A point on the keyboard by row and position in key units.
pub fn at(row: usize, units: f64) -> (f64, f64) {
    (units / 15.0, (TOP + 50.0 * row as f64 + 25.0) / 1520.0)
}

/// Letter rows start after Tab (1.5 units), 123 (1.75) and Shift (2).
pub fn letter(c: char) -> (f64, f64) {
    for (row, (keys, offset)) in [("qwertyuiop", 1.5), ("asdfghjkl", 1.75), ("zxcvbnm", 2.0)].iter().enumerate() {
        if let Some(i) = keys.find(c) {
            return at(row + 1, offset + i as f64 + 0.5);
        }
    }
    panic!("no key {c}");
}

/// The top-left corner of a key's cell (its share of the row, gaps included) in output pixels,
/// for a key starting `units` into `row`.
pub fn cell(row: usize, units: f64) -> (f64, f64) {
    (units * 952.0 / 15.0, TOP + 50.0 * row as f64)
}
