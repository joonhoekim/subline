//! ext-idle-notify-v1: swayidle and shells hear when nobody has touched anything for a while.
//! Any input counts (`power_input`); windows inhibiting idle (idle-inhibit) hold it off for
//! notifications that respect inhibitors, which count again from the last let go. Smithay's
//! needs the event loop's state to be the dispatch state, which `State` is not, so it is served
//! here. Each notification not idle has one timer, which looks at that time when it fires.

use std::time::Duration;

use smithay::reexports::{
    calloop::timer::{TimeoutAction, Timer},
    wayland_protocols::ext::idle_notify::v1::server::{
        ext_idle_notification_v1::{self, ExtIdleNotificationV1},
        ext_idle_notifier_v1::{self, ExtIdleNotifierV1},
    },
    wayland_server::{Client, DataInit, DisplayHandle, New, backend::ClientId},
};
use smithay::wayland::{Dispatch2, GlobalDispatch2};

use crate::state::Subline;

pub const VERSION: u32 = 2;

#[derive(Default)]
pub struct IdleNotify {
    list: Vec<Notification>,
    next: u64,
}

struct Notification {
    id: u64,
    obj: ExtIdleNotificationV1,
    timeout: Duration,
    /// Held off while a window inhibits idle (all but input-idle notifications).
    inhibitable: bool,
    idle: bool,
}

pub struct NotifierGlobal;
pub struct NotifierData;
pub struct NotificationData(u64);

pub fn init(dh: &DisplayHandle) {
    dh.create_global::<Subline, ExtIdleNotifierV1, _>(VERSION, NotifierGlobal);
}

impl Subline {
    fn idle_check_in(&self, id: u64, after: Duration) {
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(after), move |_, _, state| {
                state.sub.idle_check(id);
                TimeoutAction::Drop
            });
    }

    fn idle_check(&mut self, id: u64) {
        let untouched = self.power_idle_for();
        let let_be = self.power_quiet_for();
        let Some(n) = self
            .protocols
            .idle_notify
            .list
            .iter_mut()
            .find(|n| n.id == id && !n.idle)
        else {
            return;
        };
        let quiet = if n.inhibitable {
            let_be
        } else {
            Some(untouched)
        };
        let after = match quiet {
            None => n.timeout,
            Some(quiet) if quiet >= n.timeout => {
                n.idle = true;
                n.obj.idled();
                self.flush_clients();
                return;
            }
            Some(quiet) => n.timeout - quiet,
        };
        self.idle_check_in(id, after);
    }

    /// Someone touched something: idle notifications resume and start counting again.
    pub fn idle_activity(&mut self) {
        let resumed: Vec<(u64, Duration)> = self
            .protocols
            .idle_notify
            .list
            .iter_mut()
            .filter(|n| n.idle)
            .map(|n| {
                n.idle = false;
                n.obj.resumed();
                (n.id, n.timeout)
            })
            .collect();
        for (id, timeout) in resumed {
            self.idle_check_in(id, timeout);
        }
    }
}

impl GlobalDispatch2<ExtIdleNotifierV1, Subline> for NotifierGlobal {
    fn bind(
        &self,
        _: &mut Subline,
        _: &DisplayHandle,
        _: &Client,
        notifier: New<ExtIdleNotifierV1>,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        data_init.init(notifier, NotifierData);
    }
}

impl Dispatch2<ExtIdleNotifierV1, Subline> for NotifierData {
    fn request(
        &self,
        state: &mut Subline,
        _: &Client,
        _: &ExtIdleNotifierV1,
        request: ext_idle_notifier_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        let (id, timeout, inhibitable) = match request {
            ext_idle_notifier_v1::Request::GetIdleNotification { id, timeout, .. } => {
                (id, timeout, true)
            }
            ext_idle_notifier_v1::Request::GetInputIdleNotification { id, timeout, .. } => {
                (id, timeout, false)
            }
            _ => return,
        };
        let idle = &mut state.protocols.idle_notify;
        idle.next += 1;
        let n = idle.next;
        let obj = data_init.init(id, NotificationData(n));
        let timeout = Duration::from_millis(timeout as u64);
        idle.list.push(Notification {
            id: n,
            obj,
            timeout,
            inhibitable,
            idle: false,
        });
        state.idle_check_in(n, timeout);
    }
}

impl Dispatch2<ExtIdleNotificationV1, Subline> for NotificationData {
    fn request(
        &self,
        _: &mut Subline,
        _: &Client,
        _: &ExtIdleNotificationV1,
        _: ext_idle_notification_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Subline>,
    ) {
    }

    fn destroyed(&self, state: &mut Subline, _: ClientId, _: &ExtIdleNotificationV1) {
        state.protocols.idle_notify.list.retain(|n| n.id != self.0);
    }
}
