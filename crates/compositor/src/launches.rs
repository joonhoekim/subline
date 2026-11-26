//! When the shell opened each app, for home's row of the apps used most:
//! `$XDG_STATE_HOME/subline/launches.json`.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

/// Each app's last launches kept.
const KEEP: usize = 20;
/// A launch this many days old counts half.
const HALF_LIFE_DAYS: f64 = 7.0;

/// By desktop file id, the unix seconds of its launches, oldest first.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Launches(BTreeMap<String, Vec<u64>>);

fn path() -> PathBuf {
    subline_config::file::state_dir().join("launches.json")
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Launches {
    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Kept for next time; a file that cannot be written leaves the launches in memory only.
    pub fn record(&mut self, id: &str, at: u64) {
        let times = self.0.entry(id.to_owned()).or_default();
        times.push(at);
        let over = times.len().saturating_sub(KEEP);
        times.drain(..over);
        let path = path();
        let saved = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                let tmp = path.with_extension("json.tmp");
                std::fs::write(&tmp, serde_json::to_string(&self.0).unwrap_or_default())?;
                std::fs::rename(tmp, &path)
            });
        if let Err(err) = saved {
            tracing::warn!(%err, "home: the launches are not saved");
        }
    }

    fn score(&self, id: &str, now: u64) -> f64 {
        let days = |t: u64| now.saturating_sub(t) as f64 / 86_400.0;
        self.0.get(id).map_or(0.0, |times| {
            times
                .iter()
                .map(|&t| 0.5f64.powf(days(t) / HALF_LIFE_DAYS))
                .sum()
        })
    }

    /// Up to `n` of `ids` launched at least once, highest score first; a tie keeps their order.
    pub fn top<'a>(&self, ids: impl Iterator<Item = &'a str>, n: usize, now: u64) -> Vec<&'a str> {
        let mut scored: Vec<(f64, usize, &str)> = ids
            .enumerate()
            .map(|(i, id)| (self.score(id, now), i, id))
            .filter(|(s, ..)| *s > 0.0)
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().take(n).map(|(.., id)| id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_launches_count_more() {
        let day = 86_400;
        let now = 100 * day;
        let mut launches = Launches::default();
        launches.0.insert("old".into(), vec![now - 30 * day; 5]);
        launches.0.insert("new".into(), vec![now - day, now]);
        launches.0.insert("tie-b".into(), vec![now - 2 * day]);
        launches.0.insert("tie-a".into(), vec![now - 2 * day]);
        let ids = ["tie-a", "never", "old", "tie-b", "new"];
        assert_eq!(
            launches.top(ids.into_iter(), 4, now),
            ["new", "tie-a", "tie-b", "old"],
            "five a month ago weigh less than one two days ago"
        );
        assert_eq!(launches.top(ids.into_iter(), 1, now), ["new"]);
    }
}
