//! The PipeWire graph as pw-dump tells it, and the devices, defaults and app streams in it.

use std::collections::BTreeMap;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Sink,
    Source,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub title: String,
    /// Cubic, as wpctl shows and takes it: 0.0–1.0 and more.
    pub volume: f64,
    pub mute: bool,
    pub priority: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub id: u32,
    pub app: String,
    pub media: String,
    pub icon: Option<String>,
    pub volume: f64,
    pub mute: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Audio {
    pub sinks: Vec<Device>,
    pub sources: Vec<Device>,
    pub streams: Vec<Stream>,
    pub default_sink: Option<u32>,
    pub default_source: Option<u32>,
}

/// The graph as pw-dump has told it so far, by object id.
pub type Graph = BTreeMap<u64, Value>;

/// Takes in one array from pw-dump: objects replace what was there under their id, and an
/// object without a type is one that went away.
pub fn apply(graph: &mut Graph, chunk: Vec<Value>) {
    for object in chunk {
        let Some(id) = object.get("id").and_then(Value::as_u64) else {
            continue;
        };
        if object.get("type").is_none() {
            graph.remove(&id);
        } else {
            graph.insert(id, object);
        }
    }
}

fn props(object: &Value) -> Option<&serde_json::Map<String, Value>> {
    object.get("info")?.get("props")?.as_object()
}

fn text(props: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    match props.get(key)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn is(object: &Value, kind: &str) -> bool {
    object
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|t| t.rsplit(':').next() == Some(kind))
}

/// Volume and mute from a node's Props: the mean of the channel volumes, cube-rooted.
fn level(object: &Value) -> (f64, bool) {
    let props = object
        .get("info")
        .and_then(|i| i.get("params"))
        .and_then(|p| p.get("Props"))
        .and_then(Value::as_array);
    let Some(p) = props.and_then(|p| p.iter().find(|p| p.get("channelVolumes").is_some())) else {
        return (1.0, false);
    };
    let volumes: Vec<f64> = p
        .get("channelVolumes")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    let mean = if volumes.is_empty() {
        1.0
    } else {
        volumes.iter().sum::<f64>() / volumes.len() as f64
    };
    (
        mean.cbrt(),
        p.get("mute").and_then(Value::as_bool).unwrap_or(false),
    )
}

/// The node name the "default" metadata gives for `key`, whose value is `{"name": …}` (or
/// that as a string, from older versions).
fn default_name(graph: &Graph, key: &str) -> Option<String> {
    for object in graph.values().filter(|o| is(o, "Metadata")) {
        for entry in object
            .get("metadata")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if entry.get("key").and_then(Value::as_str) != Some(key)
                || entry.get("subject").and_then(Value::as_u64) != Some(0)
            {
                continue;
            }
            let value = match entry.get("value") {
                Some(Value::String(s)) => serde_json::from_str(s).ok(),
                other => other.cloned(),
            };
            if let Some(name) = value
                .as_ref()
                .and_then(|v| v.get("name"))
                .and_then(Value::as_str)
            {
                return Some(name.to_owned());
            }
        }
    }
    None
}

pub fn audio(graph: &Graph) -> Audio {
    let default_sink = default_name(graph, "default.audio.sink");
    let default_source = default_name(graph, "default.audio.source");
    let mut audio = Audio::default();
    for (&id, object) in graph {
        if !is(object, "Node") {
            continue;
        }
        let Some(p) = props(object) else { continue };
        let class = p
            .get("media.class")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let name = text(p, "node.name").unwrap_or_default();
        let (volume, mute) = level(object);
        let direction = if class.starts_with("Audio/Sink") {
            Some(Direction::Sink)
        } else if class.starts_with("Audio/Source") {
            Some(Direction::Source)
        } else {
            None
        };
        if let Some(direction) = direction {
            let is_default = match direction {
                Direction::Sink => default_sink.as_deref() == Some(name.as_str()),
                Direction::Source => default_source.as_deref() == Some(name.as_str()),
            };
            let device = Device {
                id: id as u32,
                title: text(p, "node.description")
                    .or_else(|| text(p, "node.nick"))
                    .unwrap_or_else(|| name.clone()),
                name,
                volume,
                mute,
                priority: p
                    .get("priority.session")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
            };
            let list = match direction {
                Direction::Sink => &mut audio.sinks,
                Direction::Source => &mut audio.sources,
            };
            if is_default {
                match direction {
                    Direction::Sink => audio.default_sink = Some(device.id),
                    Direction::Source => audio.default_source = Some(device.id),
                }
            }
            list.push(device);
        } else if class == "Stream/Output/Audio"
            && p.get("node.link-group").is_none()
            && p.get("stream.monitor").and_then(Value::as_bool) != Some(true)
        {
            let app = text(p, "application.name")
                .or_else(|| text(p, "node.description"))
                .unwrap_or_else(|| name.clone());
            audio.streams.push(Stream {
                id: id as u32,
                media: text(p, "media.name")
                    .filter(|m| *m != app)
                    .unwrap_or_default(),
                app,
                icon: text(p, "application.icon-name")
                    .or_else(|| text(p, "application.process.binary")),
                volume,
                mute,
            });
        }
    }
    for list in [&mut audio.sinks, &mut audio.sources] {
        list.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.title.cmp(&b.title)));
    }
    audio
        .streams
        .sort_by(|a, b| a.app.cmp(&b.app).then(a.id.cmp(&b.id)));
    audio
}

pub fn percent(volume: f64) -> String {
    format!("{}%", (volume * 100.0).round() as i64)
}

pub fn volume_icon(volume: f64, mute: bool, kind: Direction) -> &'static str {
    match (kind, mute || volume <= 0.0) {
        (Direction::Source, true) => "microphone-disabled-symbolic",
        (Direction::Source, false) => "audio-input-microphone-symbolic",
        (Direction::Sink, true) => "audio-volume-muted-symbolic",
        (Direction::Sink, false) if volume < 0.34 => "audio-volume-low-symbolic",
        (Direction::Sink, false) if volume < 0.67 => "audio-volume-medium-symbolic",
        _ => "audio-volume-high-symbolic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> Graph {
        let mut graph = Graph::new();
        apply(
            &mut graph,
            serde_json::from_str(include_str!("fixtures/pw-dump.json")).unwrap(),
        );
        graph
    }

    #[test]
    fn devices_streams_and_defaults() {
        let audio = audio(&graph());
        let titles: Vec<&str> = audio.sinks.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(
            titles.len(),
            2,
            "every sink, the filter's own and the one behind it: {titles:?}"
        );
        assert_eq!(audio.default_sink, Some(36));
        assert_eq!(percent(audio.sinks[0].volume), "97%");
        assert_eq!(audio.sources.len(), 1);
        assert_eq!(audio.default_source, Some(81));
        assert_eq!(
            audio.sources[0].title,
            "Built-in Audio Internal Microphones"
        );
        assert_eq!(audio.streams.len(), 1, "the filter's own stream is no app");
        let firefox = &audio.streams[0];
        assert_eq!(
            (firefox.app.as_str(), firefox.media.as_str(), firefox.mute),
            ("Firefox", "AudioStream", true)
        );
        assert_eq!(percent(firefox.volume), "50%");
    }

    #[test]
    fn a_device_behind_a_filter_shows_when_it_is_the_default() {
        let mut graph = graph();
        for object in graph.values_mut() {
            if let Some(entries) = object.get_mut("metadata").and_then(Value::as_array_mut) {
                for e in entries {
                    if e["key"] == "default.audio.sink" {
                        e["value"] = serde_json::json!({"name": "alsa_output.platform-sound.HiFi__Speaker__sink"});
                    }
                }
            }
        }
        let audio = audio(&graph);
        assert_eq!(audio.sinks.len(), 2);
        assert_eq!(audio.default_sink, Some(80));
    }

    #[test]
    fn monitor_updates_and_removals() {
        let mut graph = graph();
        let mut node: Value = graph[&120].clone();
        node["info"]["params"]["Props"][0]["channelVolumes"] = serde_json::json!([1.0, 1.0]);
        apply(&mut graph, vec![node]);
        assert_eq!(percent(audio(&graph).streams[0].volume), "100%");
        apply(
            &mut graph,
            vec![serde_json::json!({"id": 120, "info": null})],
        );
        assert!(audio(&graph).streams.is_empty());
        apply(
            &mut graph,
            vec![serde_json::json!({"id": 43, "metadata": null})],
        );
        assert_eq!(audio(&graph).default_sink, None);
    }

    #[test]
    fn string_metadata_values() {
        let mut graph = graph();
        apply(
            &mut graph,
            vec![
                serde_json::json!({"id": 43, "type": "PipeWire:Interface:Metadata", "metadata": [
                    {"subject": 0, "key": "default.audio.source", "type": "Spa:String:JSON", "value": "{\"name\": \"alsa_input.platform-sound.HiFi__Mic__source\"}"}
                ]}),
            ],
        );
        let audio = audio(&graph);
        assert_eq!(audio.default_source, Some(81));
        assert_eq!(audio.default_sink, None);
    }

    #[test]
    fn icons() {
        assert_eq!(
            volume_icon(0.5, true, Direction::Sink),
            "audio-volume-muted-symbolic"
        );
        assert_eq!(
            volume_icon(0.0, false, Direction::Sink),
            "audio-volume-muted-symbolic"
        );
        assert_eq!(
            volume_icon(0.2, false, Direction::Sink),
            "audio-volume-low-symbolic"
        );
        assert_eq!(
            volume_icon(0.9, false, Direction::Sink),
            "audio-volume-high-symbolic"
        );
        assert_eq!(
            volume_icon(0.9, true, Direction::Source),
            "microphone-disabled-symbolic"
        );
    }
}
