//! What control center shows and where, for IPC: tests press what they find here.

use super::detail::Kind;
use super::model::Hit;
use super::tiles::TILES;
use crate::{panel::PanelKind, state::Subline};

impl Subline {
    pub fn cc_state(&mut self) -> Option<subline_ipc::ControlState> {
        if !self.desk().shell.panel.is_open(PanelKind::ControlCenter) {
            return None;
        }
        let facts = self.cc_facts();
        let here = self.here_at_hand()?;
        self.with_panel(&here, false, |panel, cx, kit, paint, _| {
            let layout = panel.cc_layout_now(cx, kit, paint)?;
            let rect = panel.rect(PanelKind::ControlCenter, cx, kit, paint)?;
            let origin = cx.viewport.loc;
            let at = |r: smithay::utils::Rectangle<i32, smithay::utils::Logical>| [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h];
            let rows = layout.bodies.get(1).map(|b| b.rows.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>()).unwrap_or_default();
            let name = |hit: Hit| match hit {
                Hit::Button(b) => format!("button:{}", format!("{b:?}").to_lowercase()),
                Hit::Tile(t) => format!("tile:{}", t.id()),
                Hit::Expand(t) => format!("expand:{}", t.id()),
                Hit::Menu(m) => format!("menu:{}", format!("{m:?}").to_lowercase()),
                Hit::Slider(s) => format!("slider:{}", format!("{s:?}").to_lowercase()),
                Hit::More(d) => format!("more:{}", d.id()),
                Hit::Media(m) => format!("media:{m}"),
                Hit::Item(i) => format!("item:{}", format!("{i:?}").to_lowercase()),
                Hit::Back => "back".into(),
                Hit::Switch(_) => "switch".into(),
                Hit::Row(i) => format!("row:{}", rows.get(i).map_or("", |r| r.name.as_str())),
                Hit::Field => "field".into(),
                Hit::Join => "join".into(),
            };
            let hits = layout.hits().into_iter().map(|(r, hit)| subline_ipc::ControlHit { name: name(hit), rect: at(r) }).collect();
            let body = panel.cc.body();
            let tiles = panel.cc.tiles.iter().map(|t| {
                let (on, text) = facts.tiles.get(*t as usize).cloned().unwrap_or((None, String::new()));
                subline_ipc::ControlTile { name: TILES[*t as usize].id.into(), on, text }
            });
            let kind = |k: &Kind| format!("{k:?}").to_lowercase();
            Some(subline_ipc::ControlState {
                tiles: tiles.collect(),
                detail: panel.cc.detail_shown().map(|d| d.id().into()),
                hits,
                rows: rows.iter().map(|r| subline_ipc::ControlRow { name: r.name.clone(), text: r.sub.clone(), kind: kind(&r.kind), on: r.on }).collect(),
                rect: at(rect),
                scroll: [layout.scroll_max[body].round() as i32, panel.cc.scroll[body].value(cx.frame).round() as i32],
                password: facts.password.clone(),
            })
        })
    }
}
