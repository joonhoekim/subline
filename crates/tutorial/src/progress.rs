use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    model::{Chapter, chapters},
    walk::places,
};

/// What has been done, kept across sessions: `$XDG_STATE_HOME/subline/tutorial.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// Steps done, as "chapter.step". A chapter id alone, from before, is all its steps.
    #[serde(default)]
    pub done: Vec<String>,
    /// The first login's offer was made.
    #[serde(default)]
    pub offered: bool,
}

impl Progress {
    pub fn path() -> PathBuf {
        subline_config::file::state_dir().join("tutorial.json")
    }

    /// None when there is no file yet: a first login.
    pub fn load(path: &Path) -> Option<Progress> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut progress: Progress = serde_json::from_str(&text).unwrap_or_default();
        let old: Vec<String> = progress
            .done
            .iter()
            .filter(|d| !d.contains('.'))
            .cloned()
            .collect();
        progress.done.retain(|d| d.contains('.'));
        for id in old {
            if let Some(c) = chapters().iter().find(|c| c.id == id) {
                for s in &c.steps {
                    progress.mark(&c.id, &s.id);
                }
            }
        }
        Some(progress)
    }

    /// Written whole beside it and moved over it: cut off halfway, the old one stays.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let new = path.with_extension("json.new");
        std::fs::write(&new, serde_json::to_string_pretty(self).unwrap_or_default())?;
        std::fs::rename(&new, path)
    }

    pub fn mark(&mut self, chapter: &str, step: &str) {
        let id = format!("{chapter}.{step}");
        if !self.done.contains(&id) {
            self.done.push(id);
        }
    }

    pub fn has(&self, chapter: &str, step: &str) -> bool {
        self.done
            .iter()
            .any(|d| d.split_once('.') == Some((chapter, step)))
    }

    /// Every step of the chapter done.
    pub fn chapter_done(&self, chapter: &Chapter) -> bool {
        chapter.steps.iter().all(|s| self.has(&chapter.id, &s.id))
    }

    /// Steps done, of all.
    pub fn count(&self) -> (usize, usize) {
        let all: Vec<(usize, usize)> = places().collect();
        (
            all.iter()
                .filter(|&&(c, s)| self.has(&chapters()[c].id, &chapters()[c].steps[s].id))
                .count(),
            all.len(),
        )
    }

    /// The first step not done, or the first.
    pub fn next_place(&self) -> (usize, usize) {
        places()
            .find(|&(c, s)| !self.has(&chapters()[c].id, &chapters()[c].steps[s].id))
            .unwrap_or((0, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_kept_by_step_and_none_is_a_first_login() {
        let dir = std::env::temp_dir().join(format!("subline-tutorial-{}", std::process::id()));
        let path = dir.join("subline/tutorial.json");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Progress::load(&path), None);
        let mut p = Progress {
            offered: true,
            ..Progress::default()
        };
        let space = &chapters()[0];
        p.mark(&space.id, &space.steps[0].id);
        p.mark(&space.id, &space.steps[0].id);
        p.save(&path).unwrap();
        let back = Progress::load(&path).unwrap();
        assert_eq!(back.done.len(), 1);
        assert!(back.offered);
        assert_eq!(back.next_place(), (0, 1));
        assert!(!back.chapter_done(space));
        assert_eq!(back.count(), (1, places().count()));
        std::fs::write(&path, r#"{"done":["space.why","space.directions","space.overview","space.whole","space.back"],"offered":true}"#).unwrap();
        assert!(
            Progress::load(&path).unwrap().chapter_done(space),
            "every step there is"
        );
        std::fs::write(&path, r#"{"done":["space"],"offered":true}"#).unwrap();
        let old = Progress::load(&path).unwrap();
        assert!(
            old.chapter_done(space),
            "a chapter id of before is all its steps"
        );
        assert_eq!(old.next_place(), (1, 0));
        assert!(
            !path.with_extension("json.new").exists(),
            "written beside and moved over"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
