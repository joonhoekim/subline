//! A colour picked from the screen, written the ways people paste it.

/// Every way, in the order they are offered; the first is the default.
pub const FORMATS: [&str; 4] = ["hex", "rgb", "hsl", "hsv"];

/// `rgb` written as `format` (one of `FORMATS`; an unknown one is hex).
pub fn write(rgb: [u8; 3], format: &str) -> String {
    let [r, g, b] = rgb;
    match format {
        "rgb" => format!("rgb({r}, {g}, {b})"),
        "hsl" => {
            let (h, s, l) = hsl(rgb);
            format!("hsl({h}, {s}%, {l}%)")
        }
        "hsv" => {
            let (h, s, v) = hsv(rgb);
            format!("hsv({h}, {s}%, {v}%)")
        }
        _ => format!("#{r:02x}{g:02x}{b:02x}"),
    }
}

/// Every format, one per line.
pub fn write_all(rgb: [u8; 3]) -> String {
    FORMATS
        .iter()
        .map(|f| write(rgb, f))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Hue in degrees, the channels' extremes, and their spread, from 0..1 channels.
fn hue(rgb: [u8; 3]) -> (f64, f64, f64, f64) {
    let [r, g, b] = rgb.map(|c| c as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, max, min, d)
}

fn round(h: f64, a: f64, b: f64) -> (u32, u32, u32) {
    (
        (h.round() as u32) % 360,
        (a * 100.0).round() as u32,
        (b * 100.0).round() as u32,
    )
}

fn hsl(rgb: [u8; 3]) -> (u32, u32, u32) {
    let (h, max, min, d) = hue(rgb);
    let l = (max + min) / 2.0;
    let s = if d == 0.0 {
        0.0
    } else {
        d / (1.0 - (2.0 * l - 1.0).abs())
    };
    round(h, s, l)
}

fn hsv(rgb: [u8; 3]) -> (u32, u32, u32) {
    let (h, max, _, d) = hue(rgb);
    let s = if max == 0.0 { 0.0 } else { d / max };
    round(h, s, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_format_as_people_paste_it() {
        let c = [0x33, 0x66, 0xcc];
        assert_eq!(write(c, "hex"), "#3366cc");
        assert_eq!(write(c, "rgb"), "rgb(51, 102, 204)");
        assert_eq!(write(c, "hsl"), "hsl(220, 60%, 50%)");
        assert_eq!(write(c, "hsv"), "hsv(220, 75%, 80%)");
        assert_eq!(write(c, "nonsense"), "#3366cc");
        assert_eq!(
            write_all(c),
            "#3366cc\nrgb(51, 102, 204)\nhsl(220, 60%, 50%)\nhsv(220, 75%, 80%)"
        );
    }

    #[test]
    fn greys_and_the_primaries() {
        assert_eq!(write([0, 0, 0], "hsl"), "hsl(0, 0%, 0%)");
        assert_eq!(write([255, 255, 255], "hsv"), "hsv(0, 0%, 100%)");
        assert_eq!(write([255, 0, 0], "hsl"), "hsl(0, 100%, 50%)");
        assert_eq!(write([0, 255, 0], "hsv"), "hsv(120, 100%, 100%)");
        assert_eq!(write([0, 0, 255], "hsl"), "hsl(240, 100%, 50%)");
        assert_eq!(write([255, 0, 128], "hsl"), "hsl(330, 100%, 50%)");
    }
}
