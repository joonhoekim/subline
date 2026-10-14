//! A new secured Wi-Fi network's password: the shell's own secret field takes it from the
//! on-screen keyboard (or a physical one) while its row is out, and joining hands it to
//! NetworkManager once, in the new connection.

use crate::{
    field::{Field, Purpose},
    panel::PanelKind,
    providers::SystemCommand,
    state::Subline,
};

impl Subline {
    /// The network whose password row is out on some display.
    pub(super) fn cc_asked(&self) -> Option<subline_services::wifi::Network> {
        let key = self.panels().filter(|p| p.shown(PanelKind::ControlCenter)).find_map(|p| p.cc.password.as_ref().filter(|(_, r)| r.target() > 0.5).map(|(k, _)| k.clone()))?;
        self.providers.wifi_list.networks.iter().find(|n| n.key() == key).cloned()
    }

    /// The field is there exactly while a password row is out.
    pub(super) fn cc_password_follow(&mut self, asking: bool) {
        let ours = self.field.as_ref().is_some_and(|f| f.purpose == Purpose::WifiPassword);
        if asking && !ours {
            self.compose_flush();
            self.cc.hangul = Some(self.osk_hangul());
            self.osk_latin(true);
            self.field = Some(Field::new(Purpose::WifiPassword));
            self.osk_wake();
        } else if !asking && ours {
            self.field = None;
            if let Some(hangul) = self.cc.hangul.take() {
                self.osk_latin(!hangul);
            }
            self.osk_wake();
        }
    }

    /// Enter in the field, or its button: the network is joined with the password, if it takes
    /// one like it.
    pub fn cc_wifi_join(&mut self) {
        let Some(network) = self.cc_asked() else { return };
        let Some(password) = self.field.as_ref().filter(|f| f.purpose == Purpose::WifiPassword).map(|f| f.text.clone()) else { return };
        if !subline_services::wifi::password_fits(network.security, &password) {
            return;
        }
        let Some(device) = self.providers.wifi_list.device.clone() else { return };
        let key = network.key();
        if self.providers.send(SystemCommand::WifiConnect { network, device, password: Some(password) }) {
            self.providers.busy.push(key);
        }
        let (now, omega) = (std::time::Instant::now(), self.recognizer.config.spring_omega);
        for panel in self.panels_mut() {
            panel.cc_password_close(now, omega);
        }
        self.cc_password_follow(false);
        self.request_redraw();
    }
}
