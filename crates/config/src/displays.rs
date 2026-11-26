//! Display arrangements (`~/.config/subline/displays.toml`): for each set of monitors plugged in
//! together, how each is set up. Monitors are known by their EDID (`make|model|serial`), not by
//! the connector they are on.

use std::fmt::Write as _;

use subline_i18n::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transform {
    #[default]
    Normal,
    R90,
    R180,
    R270,
    Flipped,
    Flipped90,
    Flipped180,
    Flipped270,
}

impl Transform {
    pub const ALL: [Self; 8] = [
        Self::Normal,
        Self::R90,
        Self::R180,
        Self::R270,
        Self::Flipped,
        Self::Flipped90,
        Self::Flipped180,
        Self::Flipped270,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::R90 => "90",
            Self::R180 => "180",
            Self::R270 => "270",
            Self::Flipped => "flipped",
            Self::Flipped90 => "flipped-90",
            Self::Flipped180 => "flipped-180",
            Self::Flipped270 => "flipped-270",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        let text = match text.as_str() {
            "0" => "normal",
            "_90" => "90",
            "_180" => "180",
            "_270" => "270",
            "flipped90" => "flipped-90",
            "flipped180" => "flipped-180",
            "flipped270" => "flipped-270",
            t => t,
        };
        Self::ALL.into_iter().find(|t| t.name() == text)
    }

    /// Turned a quarter one way or the other: width and height trade places.
    pub fn sideways(self) -> bool {
        matches!(
            self,
            Self::R90 | Self::R270 | Self::Flipped90 | Self::Flipped270
        )
    }
}

/// A mode by its size in pixels and refresh in mHz; a refresh of 0 is the highest there is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeSpec {
    pub width: i32,
    pub height: i32,
    pub refresh_mhz: i32,
}

impl ModeSpec {
    /// `WxH` or `WxH@Hz`, the rate with decimals if need be.
    pub fn parse(text: &str) -> Option<Self> {
        let (size, rate) = match text.trim().split_once('@') {
            Some((size, rate)) => (size, Some(rate)),
            None => (text.trim(), None),
        };
        let (w, h) = size.split_once('x')?;
        let (width, height) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
        let refresh_mhz = match rate {
            Some(r) => {
                let hz: f64 = r.trim().trim_end_matches("Hz").parse().ok()?;
                (hz * 1000.0).round() as i32
            }
            None => 0,
        };
        (width > 0 && height > 0 && refresh_mhz >= 0).then_some(Self {
            width,
            height,
            refresh_mhz,
        })
    }

    pub fn text(&self) -> String {
        match self.refresh_mhz {
            0 => format!("{}x{}", self.width, self.height),
            r => format!(
                "{}x{}@{}.{:03}",
                self.width,
                self.height,
                r / 1000,
                r % 1000
            ),
        }
    }

    /// Of `modes` (size and refresh in mHz), the one this names: the same size, the nearest
    /// refresh (the highest when none is named).
    pub fn pick(&self, modes: &[(i32, i32, i32)]) -> Option<usize> {
        modes
            .iter()
            .enumerate()
            .filter(|(_, m)| m.0 == self.width && m.1 == self.height)
            .min_by_key(|(_, m)| match self.refresh_mhz {
                0 => -m.2 as i64,
                r => (m.2 as i64 - r as i64).abs(),
            })
            .map(|(i, _)| i)
    }
}

/// One monitor in an arrangement. What is left out is the monitor's default.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    /// `make|model|serial` from the EDID.
    pub id: String,
    pub enabled: bool,
    pub mode: Option<ModeSpec>,
    pub scale: Option<f64>,
    pub transform: Option<Transform>,
    /// Top left in the arrangement, logical pixels.
    pub position: Option<(i32, i32)>,
    /// The id of the display it shows instead of a place of its own.
    pub mirror: Option<String>,
}

impl Display {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            enabled: true,
            mode: None,
            scale: None,
            transform: None,
            position: None,
            mirror: None,
        }
    }
}

/// The monitors of one set as they were last arranged.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Arrangement {
    pub displays: Vec<Display>,
}

impl Arrangement {
    /// What the set is known by: its monitors' ids, sorted.
    pub fn key(&self) -> Vec<String> {
        key(self.displays.iter().map(|d| d.id.as_str()))
    }

    pub fn get(&self, id: &str) -> Option<&Display> {
        self.get_nth(id, 0)
    }

    /// The `n`th entry with `id`: monitors alike to the EDID, told apart by their connectors'
    /// order.
    pub fn get_nth(&self, id: &str, n: usize) -> Option<&Display> {
        self.displays.iter().filter(|d| d.id == id).nth(n)
    }
}

pub fn key<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut ids: Vec<String> = ids.into_iter().map(str::to_owned).collect();
    ids.sort();
    ids
}

/// Every arrangement, the one arranged last at the end.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Displays {
    pub sets: Vec<Arrangement>,
}

impl Displays {
    /// The arrangement of exactly these monitors.
    pub fn find(&self, ids: &[String]) -> Option<&Arrangement> {
        let wanted = key(ids.iter().map(String::as_str));
        self.sets.iter().find(|a| a.key() == wanted)
    }

    /// The monitor as it was last set up in any arrangement, for a set not seen before.
    pub fn latest(&self, id: &str) -> Option<&Display> {
        self.sets.iter().rev().find_map(|a| a.get(id))
    }

    /// Keeps `arrangement` for its set, in place of the one before.
    pub fn remember(&mut self, arrangement: Arrangement) {
        let key = arrangement.key();
        self.sets.retain(|a| a.key() != key);
        self.sets.push(arrangement);
    }

    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let table: toml::Table = match text.parse() {
            Ok(t) => t,
            Err(err) => {
                return (
                    Self::default(),
                    vec![format!("the displays file does not parse: {err}")],
                );
            }
        };
        let mut sets = Vec::new();
        for (name, value) in &table {
            if name != "set" {
                warnings.push(format!("unknown entry {name}"));
                continue;
            }
            let Some(list) = value.as_array() else {
                warnings.push("set must be a list of [[set]] tables".into());
                continue;
            };
            for set in list {
                let Some(displays) = set.get("display").and_then(|d| d.as_array()) else {
                    warnings.push("a [[set]] without [[set.display]]".into());
                    continue;
                };
                let displays: Vec<Display> = displays
                    .iter()
                    .filter_map(|d| read_display(d, &mut warnings))
                    .collect();
                if !displays.is_empty() {
                    sets.push(Arrangement { displays });
                }
            }
        }
        (Self { sets }, warnings)
    }

    pub fn write(&self) -> String {
        let mut out = tr!("displays-file-head");
        out.push('\n');
        for set in &self.sets {
            out.push_str("\n[[set]]\n");
            for d in &set.displays {
                let _ = writeln!(out, "\n[[set.display]]\nid = {}", quote(&d.id));
                if !d.enabled {
                    out.push_str("enabled = false\n");
                }
                if let Some(mode) = d.mode {
                    let _ = writeln!(out, "mode = {}", quote(&mode.text()));
                }
                if let Some(scale) = d.scale {
                    let _ = writeln!(out, "scale = {}", toml::Value::Float(scale));
                }
                if let Some(t) = d.transform {
                    let _ = writeln!(out, "transform = {}", quote(t.name()));
                }
                if let Some((x, y)) = d.position {
                    let _ = writeln!(out, "position = [{x}, {y}]");
                }
                if let Some(mirror) = &d.mirror {
                    let _ = writeln!(out, "mirror = {}", quote(mirror));
                }
            }
        }
        out
    }
}

fn quote(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

fn read_display(value: &toml::Value, warnings: &mut Vec<String>) -> Option<Display> {
    let Some(table) = value.as_table() else {
        warnings.push("[[set.display]] must be a table".into());
        return None;
    };
    let Some(id) = table.get("id").and_then(|v| v.as_str()) else {
        warnings.push("a [[set.display]] without an id".into());
        return None;
    };
    let mut d = Display::new(id);
    for (key, v) in table {
        let ok = match key.as_str() {
            "id" => true,
            "enabled" => v.as_bool().map(|b| d.enabled = b).is_some(),
            "mode" => v
                .as_str()
                .and_then(ModeSpec::parse)
                .map(|m| d.mode = Some(m))
                .is_some(),
            "scale" => v
                .as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .filter(|s| (0.25..=10.0).contains(s))
                .map(|s| d.scale = Some(s))
                .is_some(),
            "transform" => v
                .as_str()
                .and_then(Transform::parse)
                .map(|t| d.transform = Some(t))
                .is_some(),
            "position" => v
                .as_array()
                .filter(|a| a.len() == 2)
                .and_then(|a| {
                    let at = |v: &toml::Value| {
                        v.as_integer()
                            .filter(|v| v.abs() <= arrange::LIMIT as i64)
                            .map(|v| v as i32)
                    };
                    Some((at(&a[0])?, at(&a[1])?))
                })
                .map(|p| d.position = Some(p))
                .is_some(),
            "mirror" => v
                .as_str()
                .filter(|m| !m.is_empty() && *m != id)
                .map(|m| d.mirror = Some(m.to_owned()))
                .is_some(),
            _ => {
                warnings.push(format!("{id}: unknown entry {key}"));
                true
            }
        };
        if !ok {
            warnings.push(format!("{id}: {key} cannot be read"));
        }
    }
    Some(d)
}

/// Placing displays side by side: none overlaps another and each shares an edge with one.
pub mod arrange {
    /// How far from the origin a display may be put, and how big it may be [px]: well past any
    /// desk, and far enough from i32's ends that the sums here cannot overflow.
    pub const LIMIT: i32 = 1 << 20;

    pub use subline_geom::Rect;

    fn fits(placed: &[Rect], r: &Rect) -> bool {
        !placed.iter().any(|p| p.overlaps(r)) && placed.iter().any(|p| p.touches(r))
    }

    /// The place nearest `r` beside one of `placed`, overlapping none. Edges within `align` of
    /// lining up with the neighbour's line up.
    pub fn snap(placed: &[Rect], r: Rect, align: i32) -> Rect {
        let near = |v: i32, lo: i32, hi: i32, lines: [i32; 2]| {
            let v = v.clamp(lo, hi);
            lines
                .into_iter()
                .filter(|l| (l - v).abs() <= align)
                .min_by_key(|l| (l - v).abs())
                .unwrap_or(v)
        };
        let mut candidates = Vec::new();
        for p in placed {
            let y = near(r.y, p.y - r.h + 1, p.bottom() - 1, [p.y, p.bottom() - r.h]);
            let x = near(r.x, p.x - r.w + 1, p.right() - 1, [p.x, p.right() - r.w]);
            candidates.push(Rect {
                x: p.right(),
                y,
                ..r
            });
            candidates.push(Rect {
                x: p.x - r.w,
                y,
                ..r
            });
            candidates.push(Rect {
                y: p.bottom(),
                x,
                ..r
            });
            candidates.push(Rect {
                y: p.y - r.h,
                x,
                ..r
            });
        }
        let distance = |c: &Rect| {
            (c.x - r.x) as i64 * (c.x - r.x) as i64 + (c.y - r.y) as i64 * (c.y - r.y) as i64
        };
        candidates
            .into_iter()
            .filter(|c| !placed.iter().any(|p| p.overlaps(c)))
            .min_by_key(distance)
            .unwrap_or_else(|| Rect {
                x: placed.iter().map(Rect::right).max().unwrap_or(0),
                y: placed.iter().map(|p| p.y).min().unwrap_or(0),
                ..r
            })
    }

    /// Every display where it wants to be if it can be, else at the nearest place beside the
    /// others; the first stays put. Then the whole moved so its top left is the origin.
    pub fn settle(wanted: &[Rect]) -> Vec<Rect> {
        let wanted: Vec<Rect> = wanted
            .iter()
            .map(|r| {
                Rect::new(
                    r.x.clamp(-LIMIT, LIMIT),
                    r.y.clamp(-LIMIT, LIMIT),
                    r.w.clamp(0, LIMIT),
                    r.h.clamp(0, LIMIT),
                )
            })
            .collect();
        let Some(&first) = wanted.first() else {
            return Vec::new();
        };
        let mut out = vec![None; wanted.len()];
        out[0] = Some(first);
        let mut placed = vec![first];
        let mut rest: Vec<usize> = (1..wanted.len()).collect();
        while !rest.is_empty() {
            let (k, at) = match rest.iter().position(|&i| fits(&placed, &wanted[i])) {
                Some(k) => (k, wanted[rest[k]]),
                None => rest
                    .iter()
                    .enumerate()
                    .map(|(k, &i)| {
                        let at = snap(&placed, wanted[i], 0);
                        (
                            k,
                            at,
                            (at.x - wanted[i].x).abs() as i64 + (at.y - wanted[i].y).abs() as i64,
                        )
                    })
                    .min_by_key(|c| c.2)
                    .map(|(k, at, _)| (k, at))
                    .unwrap(),
            };
            let i = rest.remove(k);
            out[i] = Some(at);
            placed.push(at);
        }
        let out: Vec<Rect> = out.into_iter().map(Option::unwrap).collect();
        normalize(&out)
    }

    /// A mirror's picture of its source: `source` (w, h) scaled to fit `target` (w, h) whole and
    /// centred, the rest left as bars. The scale, then the offset of the picture's top left.
    pub fn letterbox(source: (f64, f64), target: (f64, f64)) -> (f64, (f64, f64)) {
        if source.0 <= 0.0 || source.1 <= 0.0 {
            return (1.0, (0.0, 0.0));
        }
        let k = (target.0 / source.0).min(target.1 / source.1);
        (
            k,
            (
                (target.0 - source.0 * k) / 2.0,
                (target.1 - source.1 * k) / 2.0,
            ),
        )
    }

    /// Moved so the top left of them all is the origin.
    pub fn normalize(rects: &[Rect]) -> Vec<Rect> {
        let x0 = rects.iter().map(|r| r.x).min().unwrap_or(0);
        let y0 = rects.iter().map(|r| r.y).min().unwrap_or(0);
        rects
            .iter()
            .map(|r| Rect {
                x: r.x - x0,
                y: r.y - y0,
                ..*r
            })
            .collect()
    }
}

/// A built-in panel's scale from its density, in quarters from 1 to 3: a small one (under
/// 13.5 inches across) is held close, a step for about every 200 ppi, a laptop's is seen from
/// as far as a monitor, a step for about every 110. None when its size is not known.
pub fn panel_scale(px: (i32, i32), mm: (i32, i32)) -> Option<f64> {
    if px.0 <= 0 || px.1 <= 0 || mm.0 <= 0 || mm.1 <= 0 {
        return None;
    }
    let inches = (mm.0 as f64).hypot(mm.1 as f64) / 25.4;
    let ppi = (px.0 as f64).hypot(px.1 as f64) / inches;
    let step = if inches < 13.5 { 200.0 } else { 110.0 };
    Some((ppi / step * 4.0).round().clamp(4.0, 12.0) / 4.0)
}

#[cfg(test)]
mod tests {
    use super::{arrange::*, *};

    #[test]
    fn panel_scales() {
        assert_eq!(
            panel_scale((2944, 1840), (189, 118)),
            Some(2.0),
            "Y705 as first measured"
        );
        assert_eq!(
            panel_scale((1904, 3040), (118, 190)),
            Some(2.0),
            "Y705's panel, portrait"
        );
        assert_eq!(
            panel_scale((2560, 1600), (251, 157)),
            Some(1.25),
            "an 11.6-inch tablet"
        );
        assert_eq!(
            panel_scale((1920, 1200), (302, 189)),
            Some(1.5),
            "a 14-inch laptop"
        );
        assert_eq!(
            panel_scale((1920, 1080), (344, 194)),
            Some(1.25),
            "a 15.6-inch laptop"
        );
        assert_eq!(panel_scale((1366, 768), (344, 194)), Some(1.0));
        assert_eq!(panel_scale((2880, 1800), (302, 189)), Some(2.25));
        assert_eq!(panel_scale((1920, 1080), (0, 0)), None);
    }

    #[test]
    fn modes_read_and_written() {
        let m = ModeSpec::parse("3840x2160@59.997").unwrap();
        assert_eq!(
            m,
            ModeSpec {
                width: 3840,
                height: 2160,
                refresh_mhz: 59997
            }
        );
        assert_eq!(m.text(), "3840x2160@59.997");
        assert_eq!(ModeSpec::parse("1920x1080").unwrap().text(), "1920x1080");
        assert_eq!(
            ModeSpec::parse("1920x1080@60Hz").unwrap().refresh_mhz,
            60000
        );
        assert_eq!(ModeSpec::parse("1920 by 1080"), None);
        let modes = [
            (1920, 1080, 60000),
            (1920, 1080, 144000),
            (1280, 720, 60000),
        ];
        assert_eq!(
            ModeSpec::parse("1920x1080").unwrap().pick(&modes),
            Some(1),
            "the highest refresh"
        );
        assert_eq!(
            ModeSpec::parse("1920x1080@59.94").unwrap().pick(&modes),
            Some(0),
            "the nearest"
        );
        assert_eq!(ModeSpec::parse("800x600").unwrap().pick(&modes), None);
    }

    #[test]
    fn transforms_by_name() {
        for t in Transform::ALL {
            assert_eq!(Transform::parse(t.name()), Some(t));
        }
        assert_eq!(
            Transform::parse("_90"),
            Some(Transform::R90),
            "smithay's own name"
        );
        assert_eq!(Transform::parse("flipped270"), Some(Transform::Flipped270));
        assert_eq!(Transform::parse("sideways"), None);
    }

    #[test]
    fn a_file_round_trips() {
        let mut displays = Displays::default();
        displays.remember(Arrangement {
            displays: vec![
                Display {
                    position: Some((0, 0)),
                    mode: ModeSpec::parse("2560x1600@164.000"),
                    ..Display::new("BOE|panel|0")
                },
                Display {
                    enabled: true,
                    mode: ModeSpec::parse("3840x2160@60.000"),
                    scale: Some(1.5),
                    transform: Some(Transform::R90),
                    position: Some((1280, -200)),
                    ..Display::new("DEL|DELL \"U2720Q\"|ABC")
                },
            ],
        });
        displays.remember(Arrangement {
            displays: vec![
                Display {
                    enabled: false,
                    ..Display::new("BOE|panel|0")
                },
                Display::new("GSM|LG|1"),
            ],
        });
        displays.remember(Arrangement {
            displays: vec![
                Display::new("BOE|panel|0"),
                Display {
                    mirror: Some("BOE|panel|0".into()),
                    mode: ModeSpec::parse("1920x1080@60.000"),
                    ..Display::new("ACR|X|2")
                },
            ],
        });
        let text = displays.write();
        let (read, warnings) = Displays::parse(&text);
        assert!(warnings.is_empty(), "{warnings:?}\n{text}");
        assert_eq!(read, displays);
        for lang in subline_i18n::Lang::ALL {
            let text = subline_i18n::with_lang(lang, || displays.write());
            assert!(
                text.lines().take(2).all(|l| l.starts_with("# "))
                    && text.lines().nth(2) == Some(""),
                "{text}"
            );
        }
    }

    #[test]
    fn sets_are_found_by_their_monitors_in_any_order() {
        let a = |ids: &[&str]| Arrangement {
            displays: ids.iter().map(|id| Display::new(id)).collect(),
        };
        let mut displays = Displays::default();
        displays.remember(a(&["panel", "dell"]));
        displays.remember(a(&["panel", "lg"]));
        let ids = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(displays.find(&ids(&["dell", "panel"])).is_some());
        assert!(displays.find(&ids(&["dell"])).is_none());
        let mut again = a(&["dell", "panel"]);
        again.displays[0].scale = Some(2.0);
        displays.remember(again);
        assert_eq!(displays.sets.len(), 2, "the same set replaced");
        assert_eq!(displays.latest("dell").unwrap().scale, Some(2.0));
        assert_eq!(
            displays.sets.last().unwrap().key(),
            ids(&["dell", "panel"]),
            "arranged last at the end"
        );
    }

    #[test]
    fn bad_entries_are_reported_and_skipped() {
        let (d, warnings) = Displays::parse(
            "[[set]]\n[[set.display]]\nid = \"a\"\nscale = \"big\"\ncolour = 1\n[[set.display]]\nmode = \"1x1\"\n",
        );
        assert_eq!(d.sets[0].displays, vec![Display::new("a")]);
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        let (d, warnings) = Displays::parse(
            "[[set]]\n[[set.display]]\nid = \"a\"\nmirror = \"a\"\n[[set.display]]\nid = \"b\"\nmirror = \"a\"\n",
        );
        assert_eq!(d.sets[0].displays[0].mirror, None, "not itself");
        assert_eq!(d.sets[0].displays[1].mirror.as_deref(), Some("a"));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[test]
    fn snapping_puts_a_display_beside_without_overlap() {
        let panel = Rect::new(0, 0, 1520, 952);
        assert_eq!(
            snap(&[panel], Rect::new(1600, 30, 1920, 1080), 0),
            Rect::new(1520, 30, 1920, 1080),
            "pulled to the edge"
        );
        assert_eq!(
            snap(&[panel], Rect::new(1600, 30, 1920, 1080), 48),
            Rect::new(1520, 0, 1920, 1080),
            "tops lined up"
        );
        assert_eq!(
            snap(&[panel], Rect::new(200, 100, 1920, 1080), 0),
            Rect::new(200, 952, 1920, 1080),
            "out from under it the short way"
        );
        assert_eq!(
            snap(&[panel], Rect::new(-1900, 2000, 1920, 1080), 0),
            Rect::new(-1900, 952, 1920, 1080),
            "a corner still shares a stretch of edge"
        );
        let monitor = Rect::new(1520, 0, 1920, 1080);
        let third = snap(&[panel, monitor], Rect::new(1000, 900, 800, 600), 0);
        assert!(!third.overlaps(&panel) && !third.overlaps(&monitor));
        assert!(third.touches(&panel) || third.touches(&monitor));
    }

    #[test]
    fn settling_keeps_what_fits_and_moves_the_rest() {
        let panel = Rect::new(0, 0, 1520, 952);
        let monitor = Rect::new(-1920, 0, 1920, 1080);
        assert_eq!(
            settle(&[panel, monitor]),
            vec![Rect::new(1920, 0, 1520, 952), Rect::new(0, 0, 1920, 1080)],
            "left of the panel, the origin the top left"
        );
        let turned = Rect::new(0, 0, 952, 1520);
        assert_eq!(
            settle(&[turned, Rect::new(1520, 0, 1920, 1080)]),
            vec![turned, Rect::new(952, 0, 1920, 1080)],
            "a gap closed after the panel turned"
        );
        let chain = settle(&[
            panel,
            Rect::new(3440, 0, 1000, 800),
            Rect::new(1520, 0, 1920, 1080),
        ]);
        assert_eq!(
            chain[1],
            Rect::new(3440, 0, 1000, 800),
            "beside the one beside the panel"
        );
        assert_eq!(
            settle(&[panel, panel]),
            vec![panel, Rect::new(0, 952, 1520, 952)],
            "two in one place: the nearer side"
        );
    }

    #[test]
    fn far_off_places_neither_overflow_nor_are_read() {
        let (d, warnings) = Displays::parse(
            "[[set]]\n[[set.display]]\nid = \"a\"\nposition = [2147483000, 0]\n[[set.display]]\nid = \"b\"\nposition = [-1048576, 1048576]\n",
        );
        assert_eq!(d.sets[0].displays[0].position, None);
        assert_eq!(d.sets[0].displays[1].position, Some((-LIMIT, LIMIT)));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let far = settle(&[
            Rect::new(i32::MAX, i32::MIN, i32::MAX, 952),
            Rect::new(i32::MIN, i32::MAX, 1920, 1080),
        ]);
        assert_eq!(far.len(), 2);
        assert!(
            !far[0].overlaps(&far[1]) && far[0].touches(&far[1]),
            "{far:?}"
        );
    }

    #[test]
    fn a_mirror_fits_its_source_with_bars() {
        assert_eq!(
            letterbox((1600.0, 1000.0), (1920.0, 1080.0)),
            (1.08, (96.0, 0.0)),
            "bars left and right"
        );
        assert_eq!(
            letterbox((952.0, 1520.0), (1920.0, 1080.0)).1.1,
            0.0,
            "a turned panel fills the height"
        );
        assert_eq!(
            letterbox((1920.0, 1080.0), (1280.0, 1024.0)),
            (2.0 / 3.0, (0.0, 152.0)),
            "bars above and below"
        );
        assert_eq!(
            letterbox((1280.0, 720.0), (1920.0, 1080.0)),
            (1.5, (0.0, 0.0)),
            "the same shape fills it"
        );
    }
}
