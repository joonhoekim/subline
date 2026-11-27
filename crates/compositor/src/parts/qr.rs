//! A QR code: dark modules on a light ground with its quiet zone, whatever the look, as a
//! phone's camera wants it.

use std::fmt::Write;

use qrcode::{Color, EcLevel, QrCode};
use smithay::utils::{Logical, Rectangle, Size};

use super::figures::{hash, svg};
use crate::{render::ShellElement, text::Label, text::Paint};

/// The quiet zone the standard asks around the code [modules].
const QUIET: usize = 4;

/// The code's modules, row by row, dark ones true, and how many a side has.
fn modules(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = QrCode::with_error_correction_level(text, EcLevel::M).ok()?;
    let dark = code.to_colors().iter().map(|c| *c == Color::Dark).collect();
    Some((code.width(), dark))
}

fn picture(size: Size<i32, Logical>, n: usize, dark: &[bool], scale: f64) -> Label {
    let side = size.w.min(size.h) as f64;
    let module = side / (n + 2 * QUIET) as f64;
    let mut body = format!(
        r##"<rect width="{side}" height="{side}" rx="{:.2}" fill="#ffffff"/><g fill="#000000" shape-rendering="crispEdges">"##,
        module * 2.0
    );
    for (y, row) in dark.chunks(n).enumerate() {
        let mut x = 0;
        while x < n {
            let run = row[x..].iter().take_while(|d| **d).count();
            if run == 0 {
                x += 1;
                continue;
            }
            let _ = write!(
                body,
                r#"<rect x="{:.3}" y="{:.3}" width="{:.3}" height="{:.3}"/>"#,
                (x + QUIET) as f64 * module,
                (y + QUIET) as f64 * module,
                run as f64 * module,
                module
            );
            x += run;
        }
    }
    body.push_str("</g>");
    Label::from_svg(&svg(size, &body), size, scale)
}

/// The QR code of `text` filling the square `rect`; none for more than a code holds.
pub fn qr<R>(
    paint: &mut Paint,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    text: &str,
    scale: f64,
    alpha: f32,
) -> Option<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let (n, dark) = modules(text)?;
    let label = paint.figure(hash(("qr", rect.size.w, rect.size.h, text)), scale, || {
        picture(rect.size, n, &dark, scale)
    });
    label.shell(renderer, rect.loc, scale, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_square_with_its_three_finders() {
        let (n, dark) = modules("WIFI:T:WPA;S:tablet;P:abcdefghjkmn;;").unwrap();
        assert_eq!(dark.len(), n * n);
        assert_eq!((n - 17) % 4, 0, "a version's side: {n}");
        let at = |x: usize, y: usize| dark[y * n + x];
        for (x, y) in [(0, 0), (n - 7, 0), (0, n - 7)] {
            assert!(
                (0..7)
                    .all(|i| at(x + i, y) && at(x + i, y + 6) && at(x, y + i) && at(x + 6, y + i)),
                "a finder's ring at {x},{y}"
            );
            assert!(
                at(x + 3, y + 3) && !at(x + 1, y + 1),
                "its middle, and the gap"
            );
        }
        assert!(modules(&"가".repeat(3000)).is_none(), "too much for a code");
    }
}
