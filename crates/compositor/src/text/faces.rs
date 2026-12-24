use std::cell::OnceCell;

use cosmic_text::{Family, FontSystem, SwashCache};

/// The fonts a text is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// The shell's own, whatever font has a character it lacks.
    Shell,
    /// The colour emoji font: another font's plain drawing of an emoji would come first.
    Emoji,
    /// A Korean font with Hanja: another's would be Chinese or Japanese shapes.
    Hanja,
}

pub(super) struct Text {
    pub(super) fonts: FontSystem,
    pub(super) cache: SwashCache,
    pub(super) mono: bool,
    /// The families of `Face::Emoji` and `Face::Hanja`, asked for when first drawn with.
    pub(super) emoji: OnceCell<Option<String>>,
    pub(super) hanja: OnceCell<Option<String>>,
}

impl Default for Text {
    fn default() -> Self {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_system_fonts();
        db.set_monospace_family("Noto Sans Mono");
        db.set_sans_serif_family("Open Sans");
        db.set_serif_family("DejaVu Serif");
        families(&mut db, system_family);
        monospaced_only(&mut db, &system_monospaced());
        let locale = sys_locale::get_locale().unwrap_or_else(|| "en-US".into());
        Self {
            fonts: FontSystem::new_with_locale_and_db(locale, db),
            cache: SwashCache::new(),
            mono: false,
            emoji: OnceCell::new(),
            hanja: OnceCell::new(),
        }
    }
}

impl Text {
    /// The family fontconfig gives for `face`, where the database has it.
    fn family(&self, face: Face) -> Option<&str> {
        let (kept, alias) = match face {
            Face::Shell => return None,
            Face::Emoji => (&self.emoji, "emoji:color=true"),
            Face::Hanja => (&self.hanja, "sans-serif:lang=ko:charset=6f22"),
        };
        kept.get_or_init(|| system_family(alias).filter(|name| has_family(self.fonts.db(), name)))
            .as_deref()
    }

    /// The name `face`'s texts ask cosmic-text for.
    pub(super) fn attrs_family(&self, face: Face) -> (Option<String>, Family<'static>) {
        let own = if self.mono {
            Family::Monospace
        } else {
            Family::SansSerif
        };
        (self.family(face).map(str::to_owned), own)
    }
}

fn has_family(db: &cosmic_text::fontdb::Database, name: &str) -> bool {
    db.faces()
        .any(|f| f.families.iter().any(|(n, _)| n == name))
}

/// The first families of fontconfig's order for monospace.
fn system_monospaced() -> Vec<String> {
    let Ok(out) = std::process::Command::new("fc-match")
        .args(["-s", "-f", "%{family[0]}\\n", "monospace"])
        .stdin(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for name in String::from_utf8_lossy(&out.stdout).lines() {
        if names.len() == MONOSPACED_KEPT {
            break;
        }
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }
    names
}

const MONOSPACED_KEPT: usize = 4;

/// Only the monospace family and `keep` stay monospaced. cosmic-text opens, and keeps open, every
/// monospaced face to rank them for a word its monospace family can't show whole.
fn monospaced_only(db: &mut cosmic_text::fontdb::Database, keep: &[String]) {
    let mono = db
        .family_name(&cosmic_text::fontdb::Family::Monospace)
        .to_owned();
    let kept = |f: &cosmic_text::fontdb::FaceInfo| {
        f.families
            .iter()
            .any(|(n, _)| *n == mono || keep.contains(n))
    };
    let others: Vec<_> = db
        .faces()
        .filter(|f| f.monospaced && !kept(f))
        .cloned()
        .collect();
    for mut face in others {
        db.remove_face(face.id);
        face.monospaced = false;
        db.push_face_info(face);
    }
}

/// The family fontconfig gives for `alias`: its rules (bindings, priorities, conditions) are more
/// than the font database reads of them.
fn system_family(alias: &str) -> Option<String> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}", alias])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let name = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !name.is_empty()).then_some(name)
}

/// Text is in the system's sans-serif and monospace (`system` answers for each), where the
/// database has them. cosmic-text otherwise asks for families of its own by name; where its
/// monospaced one is missing, the first monospaced family there is, or text falls back to a
/// proportional one.
fn families(db: &mut cosmic_text::fontdb::Database, system: impl Fn(&str) -> Option<String>) {
    if let Some(name) = system("sans-serif").filter(|n| has_family(db, n)) {
        db.set_sans_serif_family(name);
    }
    if let Some(name) = system("monospace").filter(|n| has_family(db, n)) {
        db.set_monospace_family(name);
        return;
    }
    let wanted = db
        .family_name(&cosmic_text::fontdb::Family::Monospace)
        .to_owned();
    if has_family(db, &wanted) {
        return;
    }
    let found = db
        .faces()
        .filter(|f| f.monospaced && !f.post_script_name.contains("Emoji"))
        .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
        .min();
    if let Some(name) = found {
        db.set_monospace_family(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_in_the_systems_families_where_they_are_installed() {
        use cosmic_text::fontdb::Family;
        let mut db = FontSystem::new().into_locale_and_db().1;
        let (sans, mono) = (
            db.family_name(&Family::SansSerif).to_owned(),
            db.family_name(&Family::Monospace).to_owned(),
        );
        let Some(other) = db
            .faces()
            .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
            .find(|n| *n != sans && *n != mono)
        else {
            return;
        };
        families(&mut db, |alias| {
            Some(if alias == "monospace" {
                other.clone()
            } else {
                "none such".into()
            })
        });
        assert_eq!(db.family_name(&Family::Monospace), other);
        assert_eq!(
            db.family_name(&Family::SansSerif),
            sans,
            "one not installed is not taken"
        );
        families(&mut db, |alias| {
            (alias == "sans-serif").then(|| other.clone())
        });
        assert_eq!(db.family_name(&Family::SansSerif), other);
    }

    #[test]
    fn only_the_monospace_family_and_those_kept_stay_monospaced() {
        use cosmic_text::fontdb::Family;
        let mut db = FontSystem::new().into_locale_and_db().1;
        let mut names = db
            .faces()
            .filter(|f| f.monospaced)
            .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
            .collect::<Vec<_>>();
        names.sort();
        names.dedup();
        let [mono, kept, ..] = &names[..] else { return };
        db.set_monospace_family(mono);
        let faces = db.len();
        monospaced_only(&mut db, std::slice::from_ref(kept));
        assert_eq!(
            db.len(),
            faces,
            "the others are still there to fall back to"
        );
        assert!(
            db.faces()
                .filter(|f| f.monospaced)
                .all(|f| f.families.iter().any(|(n, _)| n == mono || n == kept))
        );
        assert!(db.faces().any(|f| f.monospaced && f.families[0].0 == *kept));
        assert_eq!(db.family_name(&Family::Monospace), mono);
    }
}
