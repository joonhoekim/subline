//! The displays as the page edits them: places side by side, modes, the ways they go
//! together, and what to ask of the compositor to get there.

use subline_config::displays::{
    Transform,
    arrange::{self, Rect},
};
use subline_i18n::tr;
use subline_ipc::{ModeInfo, OutputChange, OutputInfo};

/// Below 1 a screen holds more; offered for every display, the built-in panel too.
pub const SCALES: [f64; 11] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0];

/// One display as the compositor reports it, or as it is being edited.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    pub name: String,
    pub make: String,
    pub model: String,
    pub builtin: bool,
    pub primary: bool,
    pub enabled: bool,
    pub mode: [i32; 2],
    pub refresh: i32,
    pub scale: f64,
    pub transform: String,
    pub position: [i32; 2],
    pub modes: Vec<ModeInfo>,
    /// The display it shows, by name.
    pub mirror: Option<String>,
    /// Variable refresh, where the display can.
    pub vrr: Option<bool>,
}

/// How the displays go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// Side by side, each with a place of its own.
    Extend,
    /// The others show the main display's picture.
    Mirror,
    /// The built-in panel off, the monitors side by side.
    External,
}

impl Join {
    pub const ALL: [Self; 3] = [Self::Extend, Self::Mirror, Self::External];

    pub fn label(self) -> String {
        match self {
            Self::Extend => tr!("displays-join-extend"),
            Self::Mirror => tr!("displays-join-mirror"),
            Self::External => tr!("displays-join-external"),
        }
    }
}

impl Display {
    pub fn of(o: &OutputInfo) -> Self {
        Self {
            name: o.name.clone(),
            make: o.make.clone(),
            model: o.model.clone(),
            builtin: o.builtin,
            primary: o.primary,
            enabled: o.enabled,
            mode: o.mode,
            refresh: o.refresh_mhz,
            scale: o.scale,
            transform: o.transform.clone(),
            position: [o.logical[0], o.logical[1]],
            modes: o.modes.clone(),
            mirror: o.mirror.clone(),
            vrr: o.vrr,
        }
    }

    /// On with a place of its own: drawn in the arrangement.
    pub fn placed(&self) -> bool {
        self.enabled && self.mirror.is_none()
    }

    /// Its size in the arrangement: the mode at its scale, turned.
    pub fn size(&self) -> (i32, i32) {
        let w = (self.mode[0] as f64 / self.scale).ceil() as i32;
        let h = (self.mode[1] as f64 / self.scale).ceil() as i32;
        match Transform::parse(&self.transform).is_some_and(Transform::sideways) {
            true => (h, w),
            false => (w, h),
        }
    }

    pub fn rect(&self) -> Rect {
        let (w, h) = self.size();
        Rect::new(self.position[0], self.position[1], w, h)
    }

    pub fn title(&self) -> String {
        match (self.make.as_str(), self.model.as_str()) {
            ("subline", "panel") | ("Unknown", _) | ("", _) => self.name.clone(),
            (make, model) => format!("{make} {model}"),
        }
    }
}

/// What an external touchscreen's display is picked from: what each entry writes to the file
/// and how it reads. First the compositor's own pick (the first display that is not built in),
/// then the displays by connector, and last what the file names when no connector here is
/// called that (part of an EDID, or a monitor not plugged in).
pub fn touch_choices(displays: &[Display], wanted: &str) -> (Vec<String>, Vec<String>) {
    let mut outputs = vec![String::new()];
    let mut labels = vec![tr!("displays-touch-auto")];
    for d in displays {
        outputs.push(d.name.clone());
        labels.push(if d.title() == d.name {
            d.name.clone()
        } else {
            format!("{} ({})", d.title(), d.name)
        });
    }
    if !outputs.iter().any(|o| o == wanted) {
        outputs.push(wanted.to_owned());
        labels.push(tr!("displays-touch-other", output = wanted));
    }
    (outputs, labels)
}

/// The sizes it can show, largest first.
pub fn sizes(modes: &[ModeInfo]) -> Vec<[i32; 2]> {
    let mut sizes: Vec<[i32; 2]> = Vec::new();
    for m in modes {
        if !sizes.contains(&m.size) {
            sizes.push(m.size);
        }
    }
    sizes.sort_by_key(|s| std::cmp::Reverse((s[0] as i64 * s[1] as i64, s[0])));
    sizes
}

/// The refresh rates it can show at `size`, highest first.
pub fn rates(modes: &[ModeInfo], size: [i32; 2]) -> Vec<i32> {
    let mut rates: Vec<i32> = modes
        .iter()
        .filter(|m| m.size == size)
        .map(|m| m.refresh_mhz)
        .collect();
    rates.sort_unstable_by(|a, b| b.cmp(a));
    rates.dedup();
    rates
}

/// The scales to offer, with the display's own when it is not among them.
pub fn scales(current: f64) -> Vec<f64> {
    let mut scales = SCALES.to_vec();
    if !scales.iter().any(|x| (x - current).abs() < 1e-6) {
        scales.push(current);
        scales.sort_by(f64::total_cmp);
    }
    scales
}

fn mode_text(size: [i32; 2], refresh: i32) -> String {
    format!(
        "{}x{}@{}.{:03}",
        size[0],
        size[1],
        refresh / 1000,
        refresh % 1000
    )
}

/// The displays with a place of their own, settled side by side without overlap; the main one
/// holds still and the top left of them all is the origin, as the compositor will have them. A
/// mirror lies where what it shows does.
pub fn settle(screens: &mut [Display]) {
    let on: Vec<usize> = (0..screens.len())
        .filter(|&i| screens[i].placed())
        .collect();
    let rects: Vec<Rect> = on.iter().map(|&i| screens[i].rect()).collect();
    for (&i, r) in on.iter().zip(arrange::settle(&rects)) {
        screens[i].position = [r.x, r.y];
    }
    for i in 0..screens.len() {
        if let Some(at) = screens[i]
            .mirror
            .as_ref()
            .and_then(|m| screens.iter().find(|s| s.name == *m))
            .map(|s| s.position)
        {
            screens[i].position = at;
        }
    }
}

/// Display `i` let go at `at`: at the nearest place beside the others, edges within `align`
/// lined up with a neighbour's.
pub fn drop_at(screens: &mut [Display], i: usize, at: (i32, i32), align: i32) {
    let others: Vec<Rect> = (0..screens.len())
        .filter(|&j| j != i && screens[j].placed())
        .map(|j| screens[j].rect())
        .collect();
    let r = Rect {
        x: at.0,
        y: at.1,
        ..screens[i].rect()
    };
    let r = if others.is_empty() {
        r
    } else {
        arrange::snap(&others, r, align)
    };
    screens[i].position = [r.x, r.y];
    settle(screens);
}

/// A display turned on, or no longer mirroring, comes right of the others.
pub fn turn_on(screens: &mut [Display], i: usize) {
    let right = screens
        .iter()
        .filter(|s| s.placed())
        .map(|s| s.rect())
        .map(|r| r.x + r.w)
        .max()
        .unwrap_or(0);
    screens[i].enabled = true;
    screens[i].mirror = None;
    screens[i].position = [right, 0];
    settle(screens);
}

/// A display turned off; those that mirrored it get places of their own.
pub fn turn_off(screens: &mut [Display], i: usize) {
    screens[i].enabled = false;
    screens[i].mirror = None;
    let name = screens[i].name.clone();
    for j in 0..screens.len() {
        if screens[j].mirror.as_ref() == Some(&name) {
            turn_on(screens, j);
        }
    }
    settle(screens);
}

/// How the displays go together now; None with no monitor plugged in.
pub fn join_of(screens: &[Display]) -> Option<Join> {
    if screens.len() < 2 {
        return None;
    }
    Some(match () {
        _ if screens.iter().any(|s| s.enabled && s.mirror.is_some()) => Join::Mirror,
        _ if screens.iter().any(|s| s.builtin && !s.enabled)
            && screens.iter().any(|s| !s.builtin && s.enabled) =>
        {
            Join::External
        }
        _ => Join::Extend,
    })
}

/// The ways the displays can go together: the monitors alone only beside a built-in panel.
pub fn joins(screens: &[Display]) -> Vec<Join> {
    match screens.len() < 2 {
        true => Vec::new(),
        false => Join::ALL
            .into_iter()
            .filter(|j| *j != Join::External || screens.iter().any(|s| s.builtin))
            .collect(),
    }
}

/// The display the others mirror: the built-in panel, else the main display.
fn main_display(screens: &[Display]) -> Option<usize> {
    screens
        .iter()
        .position(|s| s.builtin)
        .or_else(|| screens.iter().position(|s| s.primary))
        .or((!screens.is_empty()).then_some(0))
}

/// Every display set up to go together as `join` asks.
pub fn join(screens: &mut [Display], join: Join) {
    let Some(main) = main_display(screens) else {
        return;
    };
    match join {
        Join::Extend | Join::External => {
            for i in 0..screens.len() {
                let off = join == Join::External && screens[i].builtin;
                if off {
                    screens[i].enabled = false;
                    screens[i].mirror = None;
                } else if !screens[i].placed() {
                    turn_on(screens, i);
                }
            }
        }
        Join::Mirror => {
            let name = screens[main].name.clone();
            if !screens[main].placed() {
                turn_on(screens, main);
            }
            for (i, s) in screens.iter_mut().enumerate() {
                if i != main {
                    s.enabled = true;
                    s.mirror = Some(name.clone());
                }
            }
        }
    }
    settle(screens);
}

/// What to ask of the compositor to go from `before` to `after`. Once one display moves,
/// every display that is on is given its place.
pub fn changes(before: &[Display], after: &[Display]) -> Vec<OutputChange> {
    let moved = after.iter().filter(|a| a.placed()).any(|a| {
        before
            .iter()
            .find(|b| b.name == a.name)
            .is_none_or(|b| !b.placed() || b.position != a.position)
    });
    after
        .iter()
        .filter_map(|a| {
            let b = before.iter().find(|b| b.name == a.name)?;
            let mut c = OutputChange {
                name: a.name.clone(),
                ..Default::default()
            };
            if a.enabled != b.enabled {
                c.enabled = Some(a.enabled);
            }
            if a.enabled {
                if (a.mode, a.refresh) != (b.mode, b.refresh) || !b.enabled {
                    c.mode = Some(mode_text(a.mode, a.refresh));
                }
                if (a.scale - b.scale).abs() > 1e-6 {
                    c.scale = Some(a.scale);
                }
                if a.transform != b.transform {
                    c.transform = Some(a.transform.clone());
                }
                if a.mirror != b.mirror {
                    c.mirror = Some(a.mirror.clone().unwrap_or_default());
                }
                if moved && a.placed() {
                    c.position = Some(a.position);
                }
            }
            (c != OutputChange {
                name: a.name.clone(),
                ..Default::default()
            })
            .then_some(c)
        })
        .collect()
}

/// Everything as it was in `before`, for going back. The panel's rotation is the sensor's.
pub fn restore(before: &[Display]) -> Vec<OutputChange> {
    before
        .iter()
        .map(|b| OutputChange {
            name: b.name.clone(),
            enabled: Some(b.enabled),
            mode: b.enabled.then(|| mode_text(b.mode, b.refresh)),
            scale: b.enabled.then_some(b.scale),
            transform: (b.enabled && !b.builtin).then(|| b.transform.clone()),
            position: b.placed().then_some(b.position),
            mirror: (b.enabled && !b.builtin).then(|| b.mirror.clone().unwrap_or_default()),
        })
        .collect()
}

/// How the arrangement is drawn: logical pixels scaled down and centred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
}

impl Fit {
    pub fn new(rects: &[Rect], width: f64, height: f64, margin: f64) -> Self {
        let x0 = rects.iter().map(|r| r.x).min().unwrap_or(0) as f64;
        let y0 = rects.iter().map(|r| r.y).min().unwrap_or(0) as f64;
        let w = (rects.iter().map(|r| r.x + r.w).max().unwrap_or(1) as f64 - x0).max(1.0);
        let h = (rects.iter().map(|r| r.y + r.h).max().unwrap_or(1) as f64 - y0).max(1.0);
        let scale = ((width - 2.0 * margin) / w)
            .min((height - 2.0 * margin) / h)
            .max(0.01);
        Self {
            scale,
            x: (width - w * scale) / 2.0 - x0 * scale,
            y: (height - h * scale) / 2.0 - y0 * scale,
        }
    }

    pub fn to_screen(&self, r: &Rect) -> (f64, f64, f64, f64) {
        (
            self.x + r.x as f64 * self.scale,
            self.y + r.y as f64 * self.scale,
            r.w as f64 * self.scale,
            r.h as f64 * self.scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touchscreens_display_is_picked_from_those_here() {
        let here = [
            screen("DSI-1", [1200, 1920], 2.0, [0, 0]),
            Display {
                make: "Dell".into(),
                model: "U2720Q".into(),
                ..screen("DP-1", [3840, 2160], 1.5, [600, 0])
            },
        ];
        let (outputs, labels) = touch_choices(&here, "");
        assert_eq!(outputs, ["", "DSI-1", "DP-1"]);
        assert_eq!(labels[1..], ["DSI-1", "Dell U2720Q (DP-1)"]);
        assert_eq!(touch_choices(&here, "DP-1").0.len(), 3);
        let (outputs, labels) = touch_choices(&here, "Dell|U2720Q");
        assert_eq!(
            outputs.last().map(String::as_str),
            Some("Dell|U2720Q"),
            "what the file names stays to be picked"
        );
        assert_eq!(labels.len(), 4);
    }

    fn mode(w: i32, h: i32, hz: i32, preferred: bool) -> ModeInfo {
        ModeInfo {
            size: [w, h],
            refresh_mhz: hz * 1000,
            preferred,
        }
    }

    fn screen(name: &str, mode: [i32; 2], scale: f64, position: [i32; 2]) -> Display {
        Display {
            name: name.into(),
            make: "Unknown".into(),
            model: "Unknown".into(),
            builtin: false,
            primary: false,
            enabled: true,
            mode,
            refresh: 60000,
            scale,
            transform: "normal".into(),
            position,
            modes: vec![mode_info(mode)],
            mirror: None,
            vrr: None,
        }
    }

    fn mode_info(size: [i32; 2]) -> ModeInfo {
        ModeInfo {
            size,
            refresh_mhz: 60000,
            preferred: true,
        }
    }

    #[test]
    fn modes_group_by_size_then_rate() {
        let modes = [
            mode(1920, 1080, 60, true),
            mode(3840, 2160, 30, false),
            mode(1920, 1080, 144, false),
            mode(1280, 720, 60, false),
            mode(3840, 2160, 60, false),
        ];
        assert_eq!(sizes(&modes), [[3840, 2160], [1920, 1080], [1280, 720]]);
        assert_eq!(rates(&modes, [1920, 1080]), [144000, 60000]);
        assert_eq!(rates(&modes, [800, 600]), Vec::<i32>::new());
    }

    #[test]
    fn scales_go_below_one_and_keep_an_odd_one() {
        assert_eq!(scales(1.0)[..3], [0.5, 0.75, 1.0]);
        assert_eq!(scales(1.0).len(), SCALES.len());
        let odd = scales(1.1);
        assert_eq!(odd.len(), SCALES.len() + 1);
        assert_eq!(odd[3], 1.1);
        let s = screen("eDP-1", [1920, 1080], 0.75, [0, 0]);
        assert_eq!(s.size(), (2560, 1440));
    }

    #[test]
    fn size_follows_scale_and_rotation() {
        let mut s = screen("DP-1", [3840, 2160], 1.5, [0, 0]);
        assert_eq!(s.size(), (2560, 1440));
        s.transform = "90".into();
        assert_eq!(s.size(), (1440, 2560));
        s.scale = 1.25;
        s.transform = "flipped-270".into();
        assert_eq!(s.size(), (1728, 3072));
    }

    #[test]
    fn a_display_let_go_snaps_beside_without_overlap() {
        let mut screens = vec![
            screen("eDP-1", [1520, 952], 1.0, [0, 0]),
            screen("DP-1", [1920, 1080], 1.0, [1520, 0]),
        ];
        screens[0].primary = true;
        drop_at(&mut screens, 1, (-1900, 30), 48);
        assert_eq!(
            screens[1].position,
            [0, 0],
            "left of the panel, tops lined up, the origin its top left"
        );
        assert_eq!(screens[0].position, [1920, 0]);
        let mut screens = vec![
            screen("eDP-1", [1520, 952], 1.0, [0, 0]),
            screen("DP-1", [1920, 1080], 1.0, [1520, 0]),
        ];
        drop_at(&mut screens, 1, (1400, 200), 0);
        assert_eq!(
            screens[1].position,
            [1520, 200],
            "over the panel: out to its nearest side"
        );
        assert_eq!(screens[0].position, [0, 0]);
        let r = (screens[0].rect(), screens[1].rect());
        assert!(!r.0.overlaps(&r.1) && r.0.touches(&r.1));
    }

    #[test]
    fn a_scale_change_keeps_them_side_by_side() {
        let mut screens = vec![
            screen("eDP-1", [1520, 952], 1.0, [0, 0]),
            screen("DP-1", [1920, 1080], 1.0, [1520, 0]),
        ];
        screens[0].scale = 0.5;
        settle(&mut screens);
        let (panel, monitor) = (screens[0].rect(), screens[1].rect());
        assert!(
            !panel.overlaps(&monitor) && panel.touches(&monitor),
            "{panel:?} {monitor:?}"
        );
        assert_eq!(
            (monitor.x, monitor.y + monitor.h),
            (1520, panel.y),
            "out of the way of the bigger panel at its nearest side, above"
        );
    }

    #[test]
    fn turned_on_it_comes_right_of_the_others() {
        let mut screens = vec![
            screen("eDP-1", [1520, 952], 1.0, [0, 0]),
            screen("DP-1", [1920, 1080], 1.0, [0, 0]),
        ];
        screens[1].enabled = false;
        turn_on(&mut screens, 1);
        assert_eq!(screens[1].position, [1520, 0]);
    }

    #[test]
    fn only_what_changed_is_asked() {
        let before = vec![
            screen("eDP-1", [1520, 952], 1.0, [0, 0]),
            screen("DP-1", [1920, 1080], 1.0, [1520, 0]),
        ];
        assert!(changes(&before, &before).is_empty());
        let mut after = before.clone();
        after[1].scale = 1.5;
        assert_eq!(
            changes(&before, &after),
            [OutputChange {
                name: "DP-1".into(),
                scale: Some(1.5),
                ..Default::default()
            }]
        );
        after[1].position = [0, 952];
        let asked = changes(&before, &after);
        assert_eq!(asked.len(), 2, "a move places every display");
        assert_eq!(asked[0].position, Some([0, 0]));
        after[1].enabled = false;
        assert_eq!(
            changes(&before, &after),
            [OutputChange {
                name: "DP-1".into(),
                enabled: Some(false),
                ..Default::default()
            }]
        );
    }

    #[test]
    fn going_back_sets_everything_as_it_was() {
        let mut before = vec![
            screen("eDP-1", [1520, 952], 2.0, [0, 0]),
            screen("DP-1", [1920, 1080], 1.0, [760, 0]),
        ];
        before[0].builtin = true;
        before[1].enabled = false;
        let back = restore(&before);
        assert_eq!(
            back[0].transform, None,
            "the panel's rotation is the sensor's"
        );
        assert_eq!(back[0].mode.as_deref(), Some("1520x952@60.000"));
        assert_eq!(back[0].scale, Some(2.0));
        assert_eq!(
            back[1],
            OutputChange {
                name: "DP-1".into(),
                enabled: Some(false),
                ..Default::default()
            }
        );
    }

    fn tablet() -> Vec<Display> {
        let mut screens = vec![
            screen("eDP-1", [1520, 952], 1.0, [0, 0]),
            screen("DP-1", [1920, 1080], 1.0, [1520, 0]),
        ];
        screens[0].builtin = true;
        screens[0].primary = true;
        screens
    }

    #[test]
    fn the_ways_to_go_together_with_a_monitor() {
        let mut alone = tablet();
        alone.truncate(1);
        assert_eq!(joins(&alone), [], "nothing to choose without a monitor");
        assert_eq!(join_of(&alone), None);
        assert_eq!(joins(&tablet()), Join::ALL);
        assert_eq!(join_of(&tablet()), Some(Join::Extend));
        let desk = vec![
            screen("DP-1", [1920, 1080], 1.0, [0, 0]),
            screen("DP-2", [1920, 1080], 1.0, [1920, 0]),
        ];
        assert_eq!(
            joins(&desk),
            [Join::Extend, Join::Mirror],
            "the monitors alone only beside a panel"
        );
    }

    #[test]
    fn mirroring_and_back() {
        let before = tablet();
        let mut after = before.clone();
        join(&mut after, Join::Mirror);
        assert_eq!(join_of(&after), Some(Join::Mirror));
        assert_eq!(after[1].mirror.as_deref(), Some("eDP-1"));
        assert_eq!(after[1].position, [0, 0], "it lies where the panel does");
        assert_eq!(
            changes(&before, &after),
            [OutputChange {
                name: "DP-1".into(),
                mirror: Some("eDP-1".into()),
                ..Default::default()
            }]
        );
        assert_eq!(
            restore(&before)[1].mirror.as_deref(),
            Some(""),
            "going back stops it mirroring"
        );

        let mirrored = after.clone();
        join(&mut after, Join::Extend);
        assert_eq!(after, before, "right of the panel again");
        assert_eq!(changes(&mirrored, &after)[1].mirror.as_deref(), Some(""));
    }

    #[test]
    fn the_monitor_alone() {
        let before = tablet();
        let mut after = before.clone();
        join(&mut after, Join::External);
        assert_eq!(join_of(&after), Some(Join::External));
        assert!(!after[0].enabled && after[1].enabled);
        assert_eq!(after[1].position, [0, 0], "the monitor alone at the origin");
        let asked = changes(&before, &after);
        assert_eq!(
            asked[0],
            OutputChange {
                name: "eDP-1".into(),
                enabled: Some(false),
                ..Default::default()
            }
        );
        assert_eq!(asked[1].position, Some([0, 0]));
        join(&mut after, Join::Mirror);
        assert!(
            after[0].enabled && after[1].mirror.as_deref() == Some("eDP-1"),
            "mirroring brings the panel back"
        );
    }

    #[test]
    fn turning_off_what_is_mirrored_gives_the_mirror_a_place() {
        let mut screens = tablet();
        screens.push(screen("DP-2", [1280, 720], 1.0, [0, 0]));
        join(&mut screens, Join::Mirror);
        screens[0].builtin = false;
        turn_off(&mut screens, 0);
        assert!(screens[1].placed() && screens[2].placed());
        assert_eq!(
            (screens[1].position, screens[2].position),
            ([0, 0], [1920, 0])
        );
    }

    #[test]
    fn the_arrangement_fits_the_canvas() {
        let rects = [Rect::new(0, 0, 1000, 500), Rect::new(1000, 0, 1000, 500)];
        let fit = Fit::new(&rects, 420.0, 300.0, 10.0);
        assert_eq!(fit.scale, 0.2);
        assert_eq!(
            fit.to_screen(&rects[0]),
            (10.0, 100.0, 200.0, 100.0),
            "centred top to bottom"
        );
        assert_eq!(fit.to_screen(&rects[1]).0, 210.0);
    }
}
