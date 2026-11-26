//! MPRIS players, kept by their PropertiesChanged and Seeked signals and the bus's
//! NameOwnerChanged on a thread of their own. The position goes on locally between signals.
//! Commands go to the players from a second thread, so a player slow to answer holds up neither.

use std::{
    collections::HashMap,
    sync::{Arc, mpsc},
    time::Instant,
};

use smithay::reexports::calloop::channel;
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, Proxy, fdo::DBusProxy},
    message::Type,
    zvariant::{OwnedObjectPath, OwnedValue},
};

use super::Update;
use crate::picture::{self, Pixels};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const ROOT: &str = "org.mpris.MediaPlayer2";
/// Album art is kept this big at most [px].
const ART_PX: u32 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    /// By this much [µs].
    #[allow(dead_code)]
    Seek(i64),
    /// To here in the current track [µs].
    SetPosition(i64),
    Raise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    Playing,
    Paused,
    #[default]
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    /// The bus name, org.mpris.MediaPlayer2.…
    pub player: String,
    /// Its unique name, which signals come from.
    owner: String,
    /// The player's own name for itself ("Firefox"), and its desktop entry.
    pub identity: String,
    pub desktop: Option<String>,
    pub status: Status,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// [µs]
    pub length: Option<i64>,
    pub art_url: Option<String>,
    pub art: Option<Arc<Pixels>>,
    pub track: Option<String>,
    /// [µs] at `at`, going on at `rate` while playing.
    position: i64,
    rate: f64,
    at: Instant,
    /// When it last started playing.
    since: Option<Instant>,
}

impl Player {
    fn new(player: String, owner: String, now: Instant) -> Self {
        Self {
            player,
            owner,
            identity: String::new(),
            desktop: None,
            status: Status::Stopped,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            length: None,
            art_url: None,
            art: None,
            track: None,
            position: 0,
            rate: 1.0,
            at: now,
            since: None,
        }
    }

    pub fn playing(&self) -> bool {
        self.status == Status::Playing
    }

    /// What to call it: its identity, else its bus name without the prefix and instance.
    pub fn name(&self) -> String {
        if !self.identity.is_empty() {
            return self.identity.clone();
        }
        let name = self.player.trim_start_matches(PREFIX);
        name.split(".instance").next().unwrap_or(name).to_owned()
    }

    /// What to look its icon up by.
    pub fn app_id(&self) -> String {
        self.desktop
            .clone()
            .unwrap_or_else(|| self.name().to_lowercase())
    }

    /// [µs]
    pub fn position(&self, now: Instant) -> i64 {
        if !self.playing() {
            return self.position;
        }
        let gone = now.saturating_duration_since(self.at).as_micros() as f64 * self.rate;
        let position = self.position + gone as i64;
        self.length
            .filter(|l| *l > 0)
            .map_or(position, |l| position.min(l))
    }
}

/// What a signal or a read of the properties said; None for what it did not mention.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changes {
    pub status: Option<Status>,
    pub meta: Option<Meta>,
    pub position: Option<i64>,
    pub rate: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub length: Option<i64>,
    pub art_url: Option<String>,
    pub track: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Media {
    pub players: Vec<Player>,
}

impl Media {
    /// The one shown and commanded: the most recently started of those playing, else of those
    /// paused; stopped players are left out. `chosen` (a player, and when it was chosen) is
    /// active instead while it is not stopped and no other player has started playing since.
    pub fn active_with(&self, chosen: Option<(&str, Instant)>) -> Option<&Player> {
        let shown = || self.players.iter().filter(|p| p.status != Status::Stopped);
        if let Some((name, at)) = chosen
            && let Some(p) = shown().find(|p| p.player == name)
            && !shown().any(|o| o.player != name && o.playing() && o.since.is_some_and(|s| s > at))
        {
            return Some(p);
        }
        shown().max_by_key(|p| (p.playing(), p.since))
    }

    /// The players shown besides the active one, most recently playing first.
    pub fn others<'a>(&'a self, active: &'a Player) -> impl Iterator<Item = &'a Player> + 'a {
        let mut others: Vec<&Player> = self
            .players
            .iter()
            .filter(|p| p.status != Status::Stopped && p.player != active.player)
            .collect();
        others.sort_by_key(|p| std::cmp::Reverse((p.playing(), p.since)));
        others.into_iter()
    }

    pub fn added(&mut self, player: &str, owner: &str, now: Instant) {
        self.players.retain(|p| p.player != player);
        self.players
            .push(Player::new(player.to_owned(), owner.to_owned(), now));
    }

    pub fn removed(&mut self, player: &str) {
        self.players.retain(|p| p.player != player);
    }

    /// The player's bus name, if it changed its track (and so its position needs reading).
    pub fn changed(&mut self, owner: &str, changes: Changes, now: Instant) -> Option<String> {
        let p = self.players.iter_mut().find(|p| p.owner == owner)?;
        let mut new_track = false;
        if let Some(status) = changes.status.filter(|s| *s != p.status) {
            p.position = p.position(now);
            p.at = now;
            if status == Status::Playing {
                p.since = Some(now);
            }
            p.status = status;
        }
        if let Some(rate) = changes.rate {
            p.position = p.position(now);
            p.at = now;
            p.rate = rate;
        }
        if let Some(meta) = changes.meta {
            new_track = meta.track != p.track || meta.title != p.title;
            if new_track {
                p.position = 0;
                p.at = now;
            }
            if meta.art_url != p.art_url {
                p.art = None;
            }
            (p.title, p.artist, p.album, p.length, p.art_url, p.track) = (
                meta.title,
                meta.artist,
                meta.album,
                meta.length,
                meta.art_url,
                meta.track,
            );
        }
        if let Some(position) = changes.position {
            p.position = position;
            p.at = now;
        }
        new_track.then(|| p.player.clone())
    }

    pub fn seeked(&mut self, owner: &str, position: i64, now: Instant) {
        if let Some(p) = self.players.iter_mut().find(|p| p.owner == owner) {
            p.position = position;
            p.at = now;
        }
    }

    fn set_art(&mut self, player: &str, url: &str, art: Option<Arc<Pixels>>) {
        if let Some(p) = self
            .players
            .iter_mut()
            .find(|p| p.player == player && p.art_url.as_deref() == Some(url))
        {
            p.art = art;
        }
    }
}

fn text(value: &OwnedValue) -> Option<String> {
    value
        .downcast_ref::<&str>()
        .ok()
        .map(str::to_owned)
        .or_else(|| {
            value
                .downcast_ref::<zbus::zvariant::ObjectPath>()
                .ok()
                .map(|p| p.to_string())
        })
}

fn meta(value: &OwnedValue) -> Option<Meta> {
    let map = HashMap::<String, OwnedValue>::try_from(value.try_clone().ok()?).ok()?;
    let get = |key: &str| map.get(key);
    let length = get("mpris:length").and_then(|v| {
        v.downcast_ref::<i64>()
            .ok()
            .or_else(|| v.downcast_ref::<u64>().ok().map(|n| n as i64))
    });
    let artist = get("xesam:artist").and_then(|v| {
        let list = v.downcast_ref::<zbus::zvariant::Array>().ok()?;
        list.first()
            .and_then(|v| v.downcast_ref::<&str>().ok().map(str::to_owned))
    });
    Some(Meta {
        title: get("xesam:title").and_then(text).unwrap_or_default(),
        artist: artist
            .or_else(|| get("xesam:artist").and_then(text))
            .unwrap_or_default(),
        album: get("xesam:album").and_then(text).unwrap_or_default(),
        length,
        art_url: get("mpris:artUrl").and_then(text).filter(|u| !u.is_empty()),
        track: get("mpris:trackid").and_then(text),
    })
}

/// From a PropertiesChanged signal or GetAll.
pub fn changes(props: &HashMap<String, OwnedValue>) -> Changes {
    Changes {
        status: props
            .get("PlaybackStatus")
            .and_then(text)
            .map(|s| match s.as_str() {
                "Playing" => Status::Playing,
                "Paused" => Status::Paused,
                _ => Status::Stopped,
            }),
        meta: props.get("Metadata").and_then(meta),
        position: props
            .get("Position")
            .and_then(|v| v.downcast_ref::<i64>().ok()),
        rate: props.get("Rate").and_then(|v| v.downcast_ref::<f64>().ok()),
    }
}

/// A command for one player: its bus name and track id (which SetPosition needs).
pub struct Call {
    pub player: String,
    pub track: Option<String>,
    pub command: MediaCommand,
}

pub fn start(out: channel::Sender<Update>) -> mpsc::Sender<Call> {
    std::thread::Builder::new()
        .name("media".into())
        .spawn(move || {
            if let Err(err) = run(&out) {
                tracing::warn!(%err, "media players");
            }
        })
        .expect("media thread");
    let (tx, rx) = mpsc::channel::<Call>();
    std::thread::Builder::new()
        .name("media-commands".into())
        .spawn(move || {
            let mut conn = None;
            for call in rx {
                if conn.is_none() {
                    conn = Connection::session()
                        .inspect_err(|err| tracing::warn!(%err, "session bus"))
                        .ok();
                }
                let Some(conn) = &conn else { continue };
                if let Err(err) = command(conn, call) {
                    tracing::warn!(%err, "media command");
                }
            }
        })
        .expect("media command thread");
    tx
}

fn command(conn: &Connection, call: Call) -> Result<(), String> {
    let proxy =
        |iface| Proxy::new(conn, call.player.as_str(), PATH, iface).map_err(|e| e.to_string());
    let result = match call.command {
        MediaCommand::PlayPause => proxy(PLAYER)?.call_method("PlayPause", &()),
        MediaCommand::Play => proxy(PLAYER)?.call_method("Play", &()),
        MediaCommand::Pause => proxy(PLAYER)?.call_method("Pause", &()),
        MediaCommand::Stop => proxy(PLAYER)?.call_method("Stop", &()),
        MediaCommand::Next => proxy(PLAYER)?.call_method("Next", &()),
        MediaCommand::Previous => proxy(PLAYER)?.call_method("Previous", &()),
        MediaCommand::Seek(offset) => proxy(PLAYER)?.call_method("Seek", &(offset,)),
        MediaCommand::SetPosition(position) => {
            let track = call
                .track
                .and_then(|t| OwnedObjectPath::try_from(t).ok())
                .ok_or("no track id")?;
            proxy(PLAYER)?.call_method("SetPosition", &(track, position))
        }
        MediaCommand::Raise => proxy(ROOT)?.call_method("Raise", &()),
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

struct Watch<'a> {
    conn: &'a Connection,
    media: Media,
}

impl Watch<'_> {
    fn read_all(&mut self, player: &str, owner: &str) {
        let now = Instant::now();
        self.media.added(player, owner, now);
        let props: HashMap<String, OwnedValue> =
            Proxy::new(self.conn, player, PATH, "org.freedesktop.DBus.Properties")
                .and_then(|p| p.call("GetAll", &(PLAYER,)))
                .unwrap_or_default();
        self.media.changed(owner, changes(&props), now);
        let root: HashMap<String, OwnedValue> =
            Proxy::new(self.conn, player, PATH, "org.freedesktop.DBus.Properties")
                .and_then(|p| p.call("GetAll", &(ROOT,)))
                .unwrap_or_default();
        if let Some(p) = self.media.players.iter_mut().find(|p| p.player == player) {
            p.identity = root.get("Identity").and_then(text).unwrap_or_default();
            p.desktop = root
                .get("DesktopEntry")
                .and_then(text)
                .filter(|d| !d.is_empty());
        }
        self.art(player);
    }

    fn position(&mut self, player: &str) {
        let Some(owner) = self
            .media
            .players
            .iter()
            .find(|p| p.player == player)
            .map(|p| p.owner.clone())
        else {
            return;
        };
        let position = Proxy::new(self.conn, player, PATH, PLAYER)
            .and_then(|p| p.get_property::<i64>("Position"));
        if let Ok(position) = position {
            self.media.seeked(&owner, position, Instant::now());
        }
    }

    /// Local files only; http art is not fetched.
    fn art(&mut self, player: &str) {
        let Some(url) = self
            .media
            .players
            .iter()
            .find(|p| p.player == player && p.art.is_none())
            .and_then(|p| p.art_url.clone())
        else {
            return;
        };
        let art = picture::open(&url, ART_PX).map(Arc::new);
        self.media.set_art(player, &url, art);
    }

    fn signal(&mut self, message: &zbus::Message) {
        let header = message.header();
        let (Some(member), Some(sender)) = (header.member(), header.sender()) else {
            return;
        };
        let sender = sender.as_str();
        let now = Instant::now();
        match member.as_str() {
            "PropertiesChanged" => {
                let Ok((iface, props, _)) =
                    message
                        .body()
                        .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                else {
                    return;
                };
                if iface != PLAYER {
                    return;
                }
                if let Some(player) = self.media.changed(sender, changes(&props), now) {
                    self.position(&player);
                }
                if let Some(player) = self
                    .media
                    .players
                    .iter()
                    .find(|p| p.owner == sender)
                    .map(|p| p.player.clone())
                {
                    self.art(&player);
                }
            }
            "Seeked" => {
                if let Ok(position) = message.body().deserialize::<i64>() {
                    self.media.seeked(sender, position, now);
                }
            }
            "NameOwnerChanged" => {
                let Ok((name, _, owner)) = message.body().deserialize::<(String, String, String)>()
                else {
                    return;
                };
                if !name.starts_with(PREFIX) {
                    return;
                }
                if owner.is_empty() {
                    self.media.removed(&name);
                } else {
                    self.read_all(&name, &owner);
                }
            }
            _ => {}
        }
    }
}

fn run(out: &channel::Sender<Update>) -> zbus::Result<()> {
    // Signals and calls go over connections of their own: the unfiltered signal queue holds
    // every reply too, and once full it would hold back the reply a call waits for.
    let conn = Connection::session()?;
    let calls = Connection::session()?;
    let bus = DBusProxy::new(&calls)?;
    let rules = [
        MatchRule::builder()
            .msg_type(Type::Signal)
            .path(PATH)?
            .interface("org.freedesktop.DBus.Properties")?
            .member("PropertiesChanged")?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .path(PATH)?
            .interface(PLAYER)?
            .member("Seeked")?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .arg0ns("org.mpris.MediaPlayer2")?
            .build(),
    ];
    // Listening before looking, so nothing in between is missed.
    let messages = MessageIterator::from(&conn);
    let matches = DBusProxy::new(&conn)?;
    for rule in rules {
        matches.add_match_rule(rule)?;
    }
    let mut watch = Watch {
        conn: &calls,
        media: Media::default(),
    };
    for name in bus
        .list_names()?
        .into_iter()
        .filter(|n| n.starts_with(PREFIX))
    {
        if let Ok(owner) = bus.get_name_owner(name.as_ref()) {
            watch.read_all(name.as_str(), owner.as_str());
        }
    }
    let mut sent = watch.media.clone();
    out.send(Update::Media(sent.clone()))
        .map_err(|_| zbus::Error::InvalidReply)?;
    for message in messages {
        let Ok(message) = message else { continue };
        if message.message_type() != Type::Signal {
            continue;
        }
        watch.signal(&message);
        if watch.media != sent {
            sent = watch.media.clone();
            if out.send(Update::Media(sent.clone())).is_err() {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn playing(status: Status) -> Changes {
        Changes {
            status: Some(status),
            ..Changes::default()
        }
    }

    fn track(title: &str) -> Changes {
        Changes {
            meta: Some(Meta {
                title: title.into(),
                track: Some(format!("/t/{title}")),
                length: Some(60_000_000),
                ..Meta::default()
            }),
            ..Changes::default()
        }
    }

    #[test]
    fn the_most_recently_playing_player_is_active() {
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        let mut media = Media::default();
        assert!(media.active_with(None).is_none());
        media.added("org.mpris.MediaPlayer2.a", ":1.1", now);
        media.added("org.mpris.MediaPlayer2.b", ":1.2", now);
        assert!(
            media.active_with(None).is_none(),
            "stopped players are not shown"
        );
        media.changed(":1.1", playing(Status::Playing), at(1));
        media.changed(":1.2", playing(Status::Paused), at(1));
        assert_eq!(
            media.active_with(None).unwrap().player,
            "org.mpris.MediaPlayer2.a"
        );
        media.changed(":1.2", playing(Status::Playing), at(2));
        assert_eq!(
            media.active_with(None).unwrap().player,
            "org.mpris.MediaPlayer2.b",
            "started later"
        );
        media.changed(":1.2", playing(Status::Paused), at(3));
        assert_eq!(
            media.active_with(None).unwrap().player,
            "org.mpris.MediaPlayer2.a",
            "playing beats paused"
        );
        media.changed(":1.1", playing(Status::Paused), at(4));
        assert_eq!(
            media.active_with(None).unwrap().player,
            "org.mpris.MediaPlayer2.b",
            "of the paused, the last to play"
        );
        media.removed("org.mpris.MediaPlayer2.b");
        assert_eq!(
            media.active_with(None).unwrap().player,
            "org.mpris.MediaPlayer2.a"
        );
        assert!(
            media
                .changed(":1.9", playing(Status::Playing), at(5))
                .is_none(),
            "an unknown sender"
        );
    }

    #[test]
    fn a_chosen_player_stays_active_until_another_starts() {
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        let mut media = Media::default();
        media.added("org.mpris.MediaPlayer2.a", ":1.1", now);
        media.added("org.mpris.MediaPlayer2.b.instance_2", ":1.2", now);
        media.changed(":1.1", playing(Status::Playing), at(1));
        media.changed(":1.2", playing(Status::Paused), at(1));
        let b = "org.mpris.MediaPlayer2.b.instance_2";
        assert_eq!(
            media.active_with(Some((b, at(2)))).unwrap().player,
            b,
            "chosen over the one playing"
        );
        assert_eq!(
            media
                .others(media.active_with(Some((b, at(2)))).unwrap())
                .map(|p| p.name())
                .collect::<Vec<_>>(),
            ["a"]
        );
        media.changed(":1.1", playing(Status::Paused), at(3));
        media.changed(":1.1", playing(Status::Playing), at(4));
        assert_eq!(
            media.active_with(Some((b, at(2)))).unwrap().player,
            "org.mpris.MediaPlayer2.a",
            "a started since"
        );
        media.changed(":1.2", playing(Status::Stopped), at(5));
        assert_eq!(
            media.active_with(Some((b, at(5)))).unwrap().player,
            "org.mpris.MediaPlayer2.a",
            "a stopped choice is not shown"
        );
        assert_eq!(media.players[1].name(), "b");
    }

    #[test]
    fn position_goes_on_while_playing() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut media = Media::default();
        media.added("org.mpris.MediaPlayer2.a", ":1.1", now);
        assert_eq!(
            media.changed(":1.1", track("one"), now).as_deref(),
            Some("org.mpris.MediaPlayer2.a"),
            "a new track wants its position read"
        );
        assert_eq!(media.changed(":1.1", track("one"), now), None);
        media.changed(
            ":1.1",
            Changes {
                position: Some(1_000_000),
                ..playing(Status::Playing)
            },
            now,
        );
        assert_eq!(media.players[0].position(at(500)), 1_500_000);
        media.changed(":1.1", playing(Status::Paused), at(1000));
        assert_eq!(
            media.players[0].position(at(5000)),
            2_000_000,
            "held while paused"
        );
        media.changed(":1.1", playing(Status::Playing), at(5000));
        media.changed(
            ":1.1",
            Changes {
                rate: Some(2.0),
                ..Changes::default()
            },
            at(5000),
        );
        assert_eq!(media.players[0].position(at(5500)), 3_000_000);
        media.seeked(":1.1", 59_900_000, at(6000));
        assert_eq!(
            media.players[0].position(at(9000)),
            60_000_000,
            "not past the end"
        );
        media.changed(":1.1", track("two"), at(9000));
        assert_eq!(media.players[0].position(at(9000)), 0);
        assert_eq!(media.players[0].title, "two");
    }

    #[test]
    fn properties_from_the_bus() {
        let mut meta = HashMap::<String, zbus::zvariant::Value>::new();
        meta.insert("xesam:title".into(), "Song".into());
        meta.insert(
            "xesam:artist".into(),
            zbus::zvariant::Value::from(vec!["Band", "Other"]),
        );
        meta.insert("mpris:length".into(), 180_000_000i64.into());
        meta.insert("mpris:artUrl".into(), "file:///tmp/a.png".into());
        meta.insert(
            "mpris:trackid".into(),
            zbus::zvariant::Value::from(zbus::zvariant::ObjectPath::try_from("/org/x/1").unwrap()),
        );
        let mut props = HashMap::<String, OwnedValue>::new();
        props.insert(
            "PlaybackStatus".into(),
            OwnedValue::try_from(zbus::zvariant::Value::from("Playing")).unwrap(),
        );
        props.insert(
            "Metadata".into(),
            OwnedValue::try_from(zbus::zvariant::Value::from(meta)).unwrap(),
        );
        props.insert("Position".into(), OwnedValue::from(5i64));
        let c = changes(&props);
        assert_eq!(c.status, Some(Status::Playing));
        assert_eq!(c.position, Some(5));
        let m = c.meta.unwrap();
        assert_eq!(
            (m.title.as_str(), m.artist.as_str(), m.length),
            ("Song", "Band", Some(180_000_000))
        );
        assert_eq!(m.art_url.as_deref(), Some("file:///tmp/a.png"));
        assert_eq!(m.track.as_deref(), Some("/org/x/1"));
    }
}
