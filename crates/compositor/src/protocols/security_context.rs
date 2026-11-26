//! security-context-v1: a sandbox (Flatpak) opens a socket of its own for its app; clients that
//! come in through it are restricted (see `unrestricted`).

use std::sync::Arc;

use smithay::wayland::security_context::{
    SecurityContext, SecurityContextHandler, SecurityContextListenerSource,
};

use super::ClientState;
use crate::state::Subline;

impl SecurityContextHandler for Subline {
    fn context_created(&mut self, source: SecurityContextListenerSource, context: SecurityContext) {
        tracing::info!(engine = ?context.sandbox_engine, app = ?context.app_id, "security context");
        let inserted = self
            .loop_handle
            .insert_source(source, move |stream, _, state| {
                tracing::debug!(app = ?context.app_id, "restricted client");
                let data = Arc::new(ClientState {
                    restricted: true,
                    ..Default::default()
                });
                if let Err(e) = state.display_handle.insert_client(stream, data) {
                    tracing::warn!("restricted client: {e}");
                }
            });
        if let Err(e) = inserted {
            tracing::warn!("security context listener: {e}");
        }
    }
}
