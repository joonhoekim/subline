//! Attention: windows that asked to come forward without the right to (another system's
//! flashing taskbar button). They wait at the top of the notifications tab until the person goes
//! to them, or they close.

use smithay::{desktop::Window, reexports::wayland_server::Resource};

use crate::{ipc::ipc_window, state::Subline};

/// A window waiting for attention, as the panel lists it.
#[derive(Debug, Clone)]
pub struct AttentionRow {
    pub window: Window,
    pub app_id: Option<String>,
    pub title: String,
    /// Its grid's number, while there is more than one.
    pub grid: Option<usize>,
}

impl Subline {
    /// `window` asks to come forward and may not: it waits, newest first, unless it has the
    /// keyboard already.
    pub fn attention_ask(&mut self, window: Window) {
        let surface = window.toplevel().map(|t| t.wl_surface().clone());
        if surface.is_some() && self.keyboard().current_focus() == surface {
            return;
        }
        tracing::info!(app = crate::state::window_app_id(&window), "attention");
        self.attention.retain(|w| *w != window);
        self.attention.insert(0, window);
        self.request_redraw();
    }

    /// `window` was gone to, or closed, or let be: it waits no longer.
    pub fn attention_drop(&mut self, window: &Window) {
        let before = self.attention.len();
        self.attention.retain(|w| w != window);
        if self.attention.len() != before {
            self.request_redraw();
        }
    }

    /// The window the keyboard went to waits no longer.
    pub fn attention_seen(&mut self) {
        let Some(surface) = self.keyboard().current_focus() else {
            return;
        };
        if let Some(window) = self
            .attention
            .iter()
            .find(|w| w.toplevel().is_some_and(|t| *t.wl_surface() == surface))
            .cloned()
        {
            self.attention_drop(&window);
        }
    }

    /// The process `window`'s client runs in.
    pub fn window_pid(&self, window: &Window) -> Option<u32> {
        let client = window.toplevel()?.wl_surface().client()?;
        client
            .get_credentials(&self.display_handle)
            .ok()
            .map(|c| c.pid as u32)
    }

    pub fn attention_rows(&self) -> Vec<AttentionRow> {
        let numbered = self.grid_count() > 1;
        self.attention
            .iter()
            .map(|window| {
                let w = ipc_window(window);
                AttentionRow {
                    window: window.clone(),
                    app_id: w.app_id,
                    title: w.title.unwrap_or_default(),
                    grid: self
                        .grid_of_window(window)
                        .filter(|_| numbered)
                        .map(|g| g + 1),
                }
            })
            .collect()
    }
}
