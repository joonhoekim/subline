//! The system bus as the system pages use it: plain proxies, property maps, and a page that
//! reads again a moment after its service says something changed.

use std::{collections::HashMap, future::Future, rc::Rc, time::Duration};

use futures_util::StreamExt;
use gtk::{glib, prelude::*};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy,
    message::Type,
    proxy::{CacheProperties, MethodFlags},
    zvariant::OwnedValue,
};

pub type Props = HashMap<String, OwnedValue>;

pub async fn proxy(
    bus: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
) -> zbus::Result<Proxy<'static>> {
    zbus::proxy::Builder::new(bus)
        .destination(dest.to_owned())?
        .path(path.to_owned())?
        .interface(iface.to_owned())?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

pub async fn props(bus: &Connection, dest: &str, path: &str, iface: &str) -> zbus::Result<Props> {
    proxy(bus, dest, path, "org.freedesktop.DBus.Properties")
        .await?
        .call("GetAll", &(iface,))
        .await
}

pub async fn set(
    bus: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    name: &str,
    value: impl Into<zbus::zvariant::Value<'_>>,
) -> zbus::Result<()> {
    proxy(bus, dest, path, "org.freedesktop.DBus.Properties")
        .await?
        .call("Set", &(iface, name, value.into()))
        .await
}

/// Calls a method that polkit may guard, letting its agent ask for a password: services like
/// timedated refuse without the message's interactive flag, whatever their arguments say.
pub async fn call_auth<B>(
    bus: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<()>
where
    B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
{
    proxy(bus, dest, path, iface)
        .await?
        .call_with_flags::<_, _, ()>(method, MethodFlags::AllowInteractiveAuth.into(), body)
        .await
        .map(|_| ())
}

/// `set` through `call_auth`.
pub async fn set_auth(
    bus: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    name: &str,
    value: impl Into<zbus::zvariant::Value<'_>>,
) -> zbus::Result<()> {
    call_auth(
        bus,
        dest,
        path,
        "org.freedesktop.DBus.Properties",
        "Set",
        &(iface, name, value.into()),
    )
    .await
}

pub fn get<T: TryFrom<OwnedValue>>(props: &Props, key: &str) -> Option<T> {
    props.get(key)?.try_clone().ok()?.try_into().ok()
}

/// The D-Bus error's name without its service prefix ("AuthenticationFailed"), or the whole
/// error when it is not a method error.
pub fn error_name(err: &zbus::Error) -> String {
    match err {
        zbus::Error::MethodError(name, _, _) => {
            name.rsplit('.').next().unwrap_or_default().to_owned()
        }
        other => other.to_string(),
    }
}

/// Runs `refresh` when `page` is shown and, while it is shown, `delay` after the last burst of
/// signals from any of `senders`. One refresh at a time; signals during one make another.
pub fn watch<F, Fut>(
    bus: &Connection,
    senders: &[&'static str],
    page: &impl IsA<gtk::Widget>,
    delay: Duration,
    refresh: F,
) -> Kick
where
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = ()>,
{
    let (tx, rx) = async_channel::unbounded::<()>();
    let kick = Kick(tx.clone());
    {
        let kick = kick.clone();
        page.connect_map(move |_| kick.kick());
    }
    for &sender in senders {
        let (signals, bus) = (tx.clone(), bus.clone());
        glib::spawn_future_local(async move {
            let rule = MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(sender)
                .map(|b| b.build());
            let Ok(rule) = rule else { return };
            let Ok(mut stream) = MessageStream::for_match_rule(rule, &bus, None).await else {
                return;
            };
            while stream.next().await.is_some() {
                if signals.send(()).await.is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    let page = page.as_ref().clone();
    let refresh = Rc::new(refresh);
    glib::spawn_future_local(async move {
        while rx.recv().await.is_ok() {
            glib::timeout_future(delay).await;
            while rx.try_recv().is_ok() {}
            if page.is_mapped() {
                refresh().await;
            }
        }
    });
    kick
}

/// Asks a watched page to read again.
#[derive(Clone)]
pub struct Kick(async_channel::Sender<()>);

impl Kick {
    pub fn kick(&self) {
        let _ = self.0.try_send(());
    }
}
