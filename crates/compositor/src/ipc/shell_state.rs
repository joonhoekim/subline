//! The shell's state as `state` answers it.

use super::*;

impl Subline {
    pub fn shell_state(&self) -> subline_ipc::ShellState {
        let (notification_list, banner) = self.notes_state();
        subline_ipc::ShellState {
            cells: self
                .layout()
                .cells()
                .iter()
                .map(|ws| {
                    let tiles = self.layout().tile_rects_with(ws, |t| self.floating.rect(t));
                    subline_ipc::CellState {
                        tiles: ws
                            .windows()
                            .iter()
                            .enumerate()
                            .filter_map(|(i, t)| {
                                let tile = tiles.get(i).map(|t| [t.x, t.y, t.w, t.h]);
                                Some(match t {
                                    crate::tile::Tile::Window(w) => subline_ipc::TileState {
                                        window: ipc_window(w),
                                        tile,
                                        fullscreen: self.is_fullscreen(w),
                                        coming: false,
                                    },
                                    crate::tile::Tile::Coming(id) => {
                                        let card = &self.coming(*id)?.card;
                                        let window = subline_ipc::Window {
                                            id: *id,
                                            floating: self.floating.rect(t).is_some(),
                                            app_id: Some(
                                                card.app.trim_end_matches(".desktop").to_owned(),
                                            ),
                                            title: Some(card.name.clone()),
                                        };
                                        subline_ipc::TileState {
                                            window,
                                            tile,
                                            fullscreen: false,
                                            coming: true,
                                        }
                                    }
                                })
                            })
                            .collect(),
                        active_tile: ws.active_tile(),
                        maximized: ws.maximized(),
                        mode: ws.mode().name().to_owned(),
                    }
                })
                .collect(),
            cell: subline_ipc::CellAt::of(self.layout().current_cell(), self.layout().grid()),
            size: Some(self.layout().grid().into()),
            focused_window: self.layout().active_window().map(window_id),
            animating: self.is_animating(),
            view: self.desk().shell.view,
            whole: self.desk().shell.whole,
            dock: self.desk().shell.dock,
            dock_fade: (self.dock_fade(std::time::Instant::now()) * 1000.0).round() as u32,
            dock_up: (self.dock_up(std::time::Instant::now()) * 1000.0).round() as u32,
            control_center: self
                .desk()
                .shell
                .panel
                .is_open(crate::panel::PanelKind::ControlCenter),
            notifications: self
                .desk()
                .shell
                .panel
                .is_open(crate::panel::PanelKind::Notifications),
            osk: self.osk.is_up(),
            language: self.languages.now().id.clone(),
            languages: self.languages.ids(),
            osk_latin_only: self.osk_latin_only(),
            osk_reveal: (self.osk.reveal(std::time::Instant::now()) * 1000.0).round() as u32,
            osk_menu: self.osk_menu_targets(),
            ssh_menu: self.ssh_menu_targets(),
            overview_hits: self.overview_hits(),
            text_input: self.text_input_state(),
            notification_list,
            ongoing: self.ongoing_state(),
            banner,
            home_bakes: self.home.bakes,
            empty: self.empty_state().map(str::to_owned),
            cover_bakes: self.desk().empty.bakes,
            osk_bakes: self.osk.baked.bakes,
            osk_prepared: self.osk.baked.prepared(),
            shape_bakes: self.paint.big_shape_bakes,
            grid: self.grid_at_hand() + 1,
            grids: self.grids_state(),
            displays: self.displays_state(),
            panel_tab: self.desk().shell.panel.tab.name().to_owned(),
            panel_tabs: Vec::new(),
            panel_ongoing: Vec::new(),
            panel_timer: Vec::new(),
            panel_rect: None,
            top_bar_ongoing: None,
            monitor_watchers: self.providers.watching(crate::providers::Consumer::Monitor),
            media_player: self.providers.active_player().map(|p| p.player.clone()),
            calendar_month: self.desk().shell.panel.calendar_month(),
            calendar_day: self.desk().shell.panel.calendar_day(),
            calendar_events: self.providers.calendar.occurrences.len(),
            work_area: self.viewport().map_or([0; 4], |v| {
                let a = self.insets().area(v.size.w, v.size.h);
                [a.x, a.y, a.w, a.h]
            }),
            locked: self.lock.locked(),
            power: self.power_state(),
            idle_ms: self.untouched_for().as_millis() as u64,
            screen_off: self.power.display_off,
            rotation_lock: self.rotation.lock,
            auto_rotate: self.rotation_follows(),
            long_presses_waiting: crate::touch::LONG_PRESSES_WAITING
                .load(std::sync::atomic::Ordering::Relaxed),
            settings_reads: self.settings_reads,
            status: crate::status::Status::new(
                &self.providers,
                String::new(),
                self.status_marks(),
                (Vec::new(), crate::status::Frame::None),
                self.top_bar_clipboard(),
                self.languages.mark(),
            )
            .names(),
            input_pad: self.input_pad_state(),
            top_bar_monitor: self
                .top_bar_readings()
                .into_iter()
                .map(|r| format!("{} {}", r.name, r.text))
                .collect(),
            saving: self.saving(),
            glyph_bakes: self.paint.glyph_bakes,
            figure_bakes: self.paint.figure_bakes,
            switcher: self.switcher.state(std::time::Instant::now()).map(
                |(windows, picked, shown, pick)| subline_ipc::Switcher {
                    windows: windows.into_iter().map(window_id).collect(),
                    picked,
                    shown: (shown * 1000.0).round() as u32,
                    pick: (pick * 1000.0).round() as u32,
                },
            ),
            osd: self
                .osd
                .showing(std::time::Instant::now())
                .map(|k| k.name().to_owned()),
            osd_shown: (self.osd.shown(std::time::Instant::now()) * 1000.0).round() as u32,
            osd_level: self
                .osd
                .level(std::time::Instant::now())
                .map(|l| (l * 1000.0).round() as u32),
            brightness: self
                .providers
                .brightness()
                .map(|b| (b * 1000.0).round() as u32),
            color: self.color_state(),
            auto_brightness: self.brightness_state(),
            control: None,
            chooser: self.chooser_state(),
            join: None,
            lock_power: self.lock_power_state(),
            lock_rotation: self.lock_rotation_state(),
            capture: self.capture_mode_state(),
            picker: self.picker_state(),
            edge_mode: self.edge_mode_state(),
            tutorial: None,
            tray: None,
            clipboard: None,
            symbols: None,
            hanja: self.hanja_state(),
            engine: self.engine_stage(),
            candidates: self.candidates_state(),
            attention: self.attention.iter().map(window_id).collect(),
            pip: self.pip_state(),
            drawers: self.drawers_state(),
            drawer_drop: None,
        }
    }
}

impl Subline {
    /// The recording, the timers and the stopwatch, the notifications telling their progress.
    fn ongoing_state(&self) -> Vec<subline_ipc::Ongoing> {
        self.ongoing_rows(std::time::Instant::now())
            .iter()
            .map(crate::ongoing::OngoingRow::state)
            .collect()
    }
}
