//! The panels of the displays, as the shell reaches them: `with_panel` gives a display's panel
//! what its pages read, the pages' ticks and what they watch, and the state IPC reports.

use std::time::Instant;

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::TouchEvent;

use super::*;
use crate::field::Purpose;
use crate::providers::Consumer;
use crate::theme::{FONT, SPACE_M};

/// The panels of the displays, for the shell.
impl Subline {
    /// The pages a panel holds here.
    pub fn panel_tabs(&self, kind: PanelKind) -> Vec<PageId> {
        tabs(&self.settings, kind)
    }

    /// The notification center's tabs, for IPC: where each is on the display at hand.
    pub fn panel_tabs_state(&mut self) -> Vec<subline_ipc::ButtonRect> {
        let Some(here) = self
            .here_at_hand()
            .filter(|_| self.desk().shell.panel.is_open(PanelKind::Notifications))
        else {
            return Vec::new();
        };
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            let pages = tabs(cx.settings, PanelKind::Notifications);
            let Some(rect) = panel
                .rect(PanelKind::Notifications, cx, kit, paint)
                .filter(|_| pages.len() > 1)
            else {
                return Vec::new();
            };
            let origin = cx.viewport.loc;
            let strip = panel.strip_h(PanelKind::Notifications, cx, kit);
            let header = tabs::header(
                paint,
                below(rect, strip),
                &pages,
                panel.header_scroll(cx.frame),
            );
            pages
                .iter()
                .enumerate()
                .filter_map(|(i, page)| {
                    let r = header.seen(i)?;
                    Some(subline_ipc::ButtonRect {
                        name: page.name().into(),
                        rect: [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h],
                    })
                })
                .collect()
        })
    }

    /// The notification center at hand while it is out, from the display's corner, for IPC.
    pub fn panel_rect_state(&mut self) -> Option<[i32; 4]> {
        let here = self.here_at_hand()?;
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            let r = panel.rect(PanelKind::Notifications, cx, kit, paint)?;
            let origin = cx.viewport.loc;
            Some([r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h])
        })
    }

    /// The strip's rows and buttons on the open notification center at hand, for IPC.
    pub fn panel_ongoing_state(&mut self) -> Vec<subline_ipc::ButtonRect> {
        let Some(here) = self
            .here_at_hand()
            .filter(|_| self.desk().shell.panel.is_open(PanelKind::Notifications))
        else {
            return Vec::new();
        };
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            match panel.rect(PanelKind::Notifications, cx, kit, paint) {
                Some(rect) => panel.strip_hits(cx, kit, paint, rect),
                None => Vec::new(),
            }
        })
    }

    /// The timer tab's buttons and rows while it shows on the open panel at hand, for IPC.
    pub fn panel_timer_state(&mut self) -> Vec<subline_ipc::ButtonRect> {
        let Some(here) = self
            .here_at_hand()
            .filter(|_| self.desk().shell.panel.is_open(PanelKind::Notifications))
        else {
            return Vec::new();
        };
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            panel.timer_hits(cx, kit, paint)
        })
    }

    /// `f` with display `here`'s panel, what its pages read, and the drawing tools.
    pub fn with_panel<T>(
        &mut self,
        here: &Here,
        cc: bool,
        f: impl FnOnce(&mut Panel, &mut Cx, &mut PageKit, &mut Paint, &mut crate::icons::Icons) -> T,
    ) -> T {
        let cc = cc.then(|| self.cc_facts());
        let clip = self
            .displays
            .list
            .get(here.display)
            .is_some_and(|d| d.desk.shell.panel.shown(PanelKind::Clipboard))
            .then(|| self.clip_facts());
        let symbols = self
            .displays
            .list
            .get(here.display)
            .is_some_and(|d| d.desk.shell.panel.shown(PanelKind::Symbols))
            .then(|| self.symbol_facts());
        let attention = self.attention_rows();
        let ongoing = self.ongoing_rows(here.frame);
        let timers = timer::TimerFacts {
            ends: self.countdowns.model.ends(),
            full: self.countdowns.model.full(),
        };
        let pointer = self
            .seat
            .get_pointer()
            .filter(|_| self.cursor.visible)
            .map(|p| p.current_location());
        self.parts(here, |p| {
            let mut kit = PageKit {
                notes: &mut *p.notes,
                providers: &mut *p.providers,
                cc,
                clip,
                symbols,
                attention,
                ongoing,
                pointer,
                timers,
            };
            f(
                &mut p.desk.shell.panel,
                &mut p.cx,
                &mut kit,
                &mut *p.paint,
                &mut *p.icons,
            )
        })
    }

    /// Whether the panel out on `here`'s display lies over `at`: what is drawn under it there
    /// (the tour's card) does not take that finger.
    pub fn panel_covers(&mut self, here: &Here, at: Point<f64, Logical>) -> bool {
        self.with_panel(here, false, |panel, cx, kit, paint, _| {
            panel.kind.is_some_and(|kind| {
                panel
                    .rect(kind, cx, kit, paint)
                    .is_some_and(|r| r.to_f64().contains(at))
            })
        })
    }

    /// `f` with the panel of the display at hand.
    pub(crate) fn with_panel_here<T>(
        &mut self,
        f: impl FnOnce(&mut Panel, &mut Cx, &mut PageKit, &mut Paint) -> T,
    ) -> Option<T> {
        let here = self.here_at_hand()?;
        Some(self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            f(panel, cx, kit, paint)
        }))
    }

    pub fn panel_close(&mut self, kind: PanelKind) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        for panel in self.panels_mut() {
            if panel.wants(kind) {
                panel.settle(kind, false, now, omega);
            }
        }
        self.panel_fields_follow();
    }

    /// What is typed in a panel's field, the letter being composed too.
    pub fn panel_filter(&self, purpose: Purpose) -> Option<String> {
        self.field
            .as_ref()
            .filter(|f| f.purpose == purpose)
            .map(|f| f.shown())
    }

    /// Where the caret of the field `purpose` is, on the panel of `here` that has it.
    pub fn panel_caret(
        &mut self,
        here: &Here,
        purpose: Purpose,
    ) -> Option<Rectangle<i32, Logical>> {
        let (kind, head) = match purpose {
            Purpose::Filter => (PanelKind::Clipboard, super::clipboard::HEAD_H),
            Purpose::Symbols => (PanelKind::Symbols, super::symbols::HEAD_H),
            Purpose::Password | Purpose::Search | Purpose::WifiPassword | Purpose::WifiName => {
                return None;
            }
        };
        let typed = self.panel_filter(purpose)?;
        self.with_panel(here, false, |panel, cx, kit, paint, _| {
            let rect = panel.rect(kind, cx, kit, paint)?;
            let w = paint.width(&typed, FONT).min(rect.size.w - 2 * SPACE_M);
            let at = rect.loc + Point::from((SPACE_M + w, 0));
            Some(Rectangle::new(at, (0, head).into()))
        })
    }

    /// A panel's field is there exactly while the panel is out or on its way.
    pub fn panel_fields_follow(&mut self) {
        let wanted = [
            (PanelKind::Clipboard, Purpose::Filter),
            (PanelKind::Symbols, Purpose::Symbols),
        ]
        .into_iter()
        .find(|(kind, _)| self.panels().any(|p| p.wants(*kind)))
        .map(|(_, purpose)| purpose);
        let there = self.field.as_ref().map(|f| f.purpose);
        if wanted.map_or(there.is_none_or(|p| !p.in_panel()), |w| there == Some(w)) {
            return;
        }
        self.compose_flush();
        self.field = wanted.map(crate::field::Field::new);
        self.keyboard_focus_update();
        self.request_redraw();
    }

    /// Every page's motion, on every display; and the tabs: one turned off is left.
    pub fn pages_tick(&mut self, now: Instant) {
        self.notes_tick(now);
        self.cc_tick();
        self.panel_fields_follow();
        self.symbols_tick();
        let tabs = self.panel_tabs(PanelKind::Notifications);
        for panel in self.panels_mut() {
            panel.tabs_tick(&tabs, now);
            let in_sight = panel.sees_page(&tabs, PageId::Calendar, now);
            panel.calendar_tick(in_sight, now);
            panel.clips.tick(now);
            panel.symbols.tick(panel.shown(PanelKind::Symbols), now);
            let shown = panel.shown(PanelKind::Notifications);
            panel.timer.tick(shown, now);
            panel.monitor.tick(shown, now);
            if !shown {
                panel.strip = Default::default();
            }
        }
        for here in (0..self.displays.list.len())
            .filter(|&i| self.panel_of_display(i).shown(PanelKind::Notifications))
            .filter_map(|i| self.here(i))
            .collect::<Vec<_>>()
        {
            self.with_panel(&here, false, |panel, cx, kit, paint, _| {
                panel.strip_tick(cx, kit, now);
                panel.timer_hold(cx, now);
                panel.header_tick(cx, kit, paint, now);
            });
        }
        self.ongoing_tick(now);
        self.pages_watch(now);
        self.media_tick(now);
        self.tray_tick(now);
    }

    /// The monitor, the players and the calendars are watched while their tab is in sight
    /// anywhere, on a screen that is on and not locked; the calendars for the days in sight. The
    /// monitor also while a top bar shows its readings.
    pub fn pages_watch(&mut self, now: Instant) {
        let tabs = self.panel_tabs(PanelKind::Notifications);
        let shown = !self.power.display_off && !self.lock.locked();
        let seeing = |page| {
            if shown {
                self.panels()
                    .filter(|p| p.sees_page(&tabs, page, now))
                    .count()
            } else {
                0
            }
        };
        let (monitor, media) = (seeing(PageId::Monitor), seeing(PageId::Media));
        self.providers_watch(Consumer::Monitor, monitor);
        // A screen off shows no top bar: its battery, network and Bluetooth wait for it to come on.
        self.providers_watch(Consumer::TopBar, (!self.power.display_off) as usize);
        let bars = if shown && self.top_bar_reserve() > 0 && self.settings.flag("top_bar.monitor") {
            (0..self.displays.list.len())
                .filter(|&d| !self.top_bar_covered(d))
                .count()
        } else {
            0
        };
        self.providers_watch(Consumer::TopBarMonitor, bars);
        let gpu = self
            .settings
            .text("top_bar.monitor_items")
            .split([',', ' '])
            .any(|w| w == "gpu");
        self.providers_watch(Consumer::TopBarGpu, if gpu { bars } else { 0 });
        let audio = shown
            && self.top_bar_reserve() > 0
            && self
                .settings
                .text("top_bar.marks")
                .split([',', ' '])
                .any(|w| w == "mic" || w == "volume");
        self.providers_watch(Consumer::TopBarAudio, audio as usize);
        self.providers_watch(Consumer::Media, media);
        let mut calendars: Vec<_> = if shown {
            self.panels()
                .filter(|p| p.sees_page(&tabs, PageId::Calendar, now))
                .map(|p| p.calendar_days(now))
                .collect()
        } else {
            Vec::new()
        };
        // The own lock screen shows today, and the battery.
        let lock = self.lock.own() && !self.power.display_off;
        if lock && let Some(day) = crate::lock::today() {
            calendars.push((day, day + subline_calendar::Duration::days(1)));
        }
        self.providers_watch(Consumer::Lock, lock as usize);
        self.providers_watch(Consumer::Calendar, calendars.len());
        let days = calendars
            .into_iter()
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        self.providers.calendar_want(days);
    }

    pub fn pages_animating(&self) -> bool {
        self.notes_animating()
            || self.cc_animating()
            || self.panels().any(|p| {
                p.slide.motion.is_moving()
                    || p.calendar.animating()
                    || p.clips.animating()
                    || p.symbols.animating()
                    || p.strip.animating()
                    || p.timer.animating()
                    || p.monitor.animating()
                    || p.header_moving()
            })
            || self.tray_animating()
    }

    /// `y` is logical.
    pub fn panel_reveal_at(&mut self, kind: PanelKind, y: f64) -> Option<f64> {
        self.with_panel_here(|panel, cx, kit, paint| panel.reveal_at(kind, cx, kit, paint, y))
    }

    /// The notification center opened on its notifications, as from their count in the top bar.
    pub fn panel_open_notifications(&mut self) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.desk_mut().shell.panel.open_notifications(now, omega);
    }

    /// The notification center opened on `page`, if it has that tab.
    pub fn panel_open_tab(&mut self, page: PageId) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let Some(index) = self
            .panel_tabs(PanelKind::Notifications)
            .iter()
            .position(|t| *t == page)
        else {
            return;
        };
        self.desk_mut()
            .shell
            .panel
            .open_tab(page, index, now, omega);
    }

    /// A finger on display `here`'s panel.
    pub fn panel_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        self.with_panel(here, false, |panel, cx, kit, paint, _| {
            panel.touch(cx, kit, paint, t_us, event)
        });
    }

    /// The wheel over a panel is the panel's, whether or not its page scrolls.
    pub fn panel_scroll(&mut self, pos: Point<f64, Logical>, delta: Point<f64, Logical>) -> bool {
        self.with_panel_here(|panel, cx, kit, paint| panel.scroll(cx, kit, paint, pos, delta))
            .unwrap_or(false)
    }

    /// The right button on the panel at hand: its page's, if the page does anything with it.
    pub fn panel_secondary(&mut self, pos: Point<f64, Logical>) {
        self.with_panel_here(|panel, cx, kit, paint| {
            let Some(kind) = panel.kind.filter(|k| panel.is_open(*k)) else {
                return;
            };
            let page = panel.page_of(kind);
            if panel
                .page_rect(page, cx, kit, paint)
                .is_some_and(|r| r.to_f64().contains(pos))
                && panel.page_input(page, cx, kit, paint, PageInput::Secondary { pos })
            {
                cx.redraw();
            }
        });
    }

    /// A key goes to the panel shown on this display before the app.
    pub fn panel_key(&mut self, sym: Keysym, mods: ModifiersState) -> bool {
        self.with_panel_here(|panel, cx, kit, paint| panel.key(cx, kit, paint, sym, mods))
            .unwrap_or(false)
    }

    /// A key let go, for the page that took its press.
    pub fn panel_key_up(&mut self, sym: Keysym) -> bool {
        self.with_panel_here(|panel, cx, kit, paint| {
            let Some(kind) = panel.kind else { return false };
            let page = panel.page_of(kind);
            panel.page_input(page, cx, kit, paint, PageInput::KeyUp { sym })
        })
        .unwrap_or(false)
    }

    pub fn panel_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let cc =
            self.displays.list[here.display].desk.shell.panel.page() == Some(PageId::ControlCenter);
        self.with_panel(here, cc, |panel, cx, kit, paint, icons| {
            panel.render(
                cx,
                kit,
                &mut Draw {
                    renderer,
                    paint,
                    icons,
                    scale,
                },
            )
        })
    }
}
