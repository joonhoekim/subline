//! What the tray tab shows and where, for IPC: tests press what they find here.

use super::*;
use crate::providers::tray::{Toggle, TrayIcon};

impl Subline {
    /// The tray as the focused display's tab shows it, for IPC.
    pub fn tray_state(&mut self) -> Option<subline_ipc::TrayState> {
        let tray = self.providers.tray.clone();
        if tray.items.is_empty() {
            return None;
        }
        let here = self.here_at_hand()?;
        let icon = |i: &TrayIcon| match i {
            TrayIcon::Named(name) => format!("name:{name}"),
            TrayIcon::Pixels(p) => format!("pixels:{}x{}", p.1, p.2),
            TrayIcon::None => "none".into(),
        };
        let shown = self.desk().shell.panel.showing(PageId::Tray)
            && self.desk().shell.panel.is_open(PanelKind::Notifications);
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            let origin = cx.viewport.loc;
            let at = |r: Rectangle<i32, Logical>| {
                [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h]
            };
            let rect = if shown {
                panel.tray_rect(cx, kit, paint)
            } else {
                None
            };
            let level = panel.tray.level();
            let settled = !panel.tray.depth.motion.is_moving();
            let rects: Vec<_> = match rect.filter(|_| level == 0 && settled) {
                Some(rect) => cells(rect.loc, rect.size.w, tray.shown().count()),
                None => Vec::new(),
            };
            let mut shown_i = 0;
            let items = tray
                .items
                .iter()
                .map(|item| {
                    let rect = item.shown().then(|| {
                        shown_i += 1;
                        rects.get(shown_i - 1).copied().map(at)
                    });
                    subline_ipc::TrayItem {
                        key: item.key.clone(),
                        id: item.id.clone(),
                        title: item.name().to_owned(),
                        status: item.status.name().into(),
                        icon: icon(item.icon_now()),
                        menu: item.menu.is_some(),
                        rect: rect.flatten(),
                    }
                })
                .collect();
            let mut menu = Vec::new();
            let mut back = None;
            if let (Some(rect), true, true) = (rect, level > 0, settled) {
                let node = panel.tray.node(&tray, level);
                let top =
                    rect.loc - Point::from((0, panel.tray.scroll.value(cx.frame).round() as i32));
                let (head, rows) = rows(top, rect.size.w, node);
                back = Some(at(head));
                if let Some(node) = node {
                    for (r, i) in rows {
                        let c = &node.children[i];
                        let toggle = match c.toggle {
                            Toggle::None => "",
                            Toggle::Check(true) => "check:on",
                            Toggle::Check(false) => "check:off",
                            Toggle::Radio(true) => "radio:on",
                            Toggle::Radio(false) => "radio:off",
                        };
                        menu.push(subline_ipc::TrayRow {
                            id: c.id,
                            label: if c.separator {
                                "-".into()
                            } else {
                                c.label.clone()
                            },
                            enabled: c.enabled,
                            submenu: c.submenu,
                            toggle: toggle.into(),
                            rect: at(r),
                        });
                    }
                }
            }
            Some(subline_ipc::TrayState {
                items,
                depth: level,
                title: panel.tray.title(&tray, level),
                back,
                menu,
                attention: tray.attention(),
            })
        })
    }
}
