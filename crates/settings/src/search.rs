//! Finding settings by words: every word of the query has to be in a page's names or a knob's
//! title, description, key or group.

use subline_config::Knob;
use subline_i18n::tr;

use crate::{
    pages::PAGES,
    widgets::{has_words, words},
};

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub page: usize,
    /// The knob found, or `None` for the page itself.
    pub key: Option<&'static str>,
    pub title: String,
    /// Where it is: "Gestures › Bottom Edge".
    pub place: String,
}

fn matches(query: &[String], fields: &[&str]) -> bool {
    !query.is_empty() && has_words(query, fields)
}

/// Everything a search can find, pages first, each with the fields it is found by.
pub fn index() -> Vec<(Hit, Vec<String>)> {
    let mut all = Vec::new();
    for (i, page) in PAGES.iter().enumerate() {
        let title = (page.title)();
        let fields = vec![title.clone(), (page.words)(), page.id.to_owned()];
        all.push((
            Hit {
                page: i,
                key: None,
                title,
                place: tr!("search-page"),
            },
            fields,
        ));
    }
    for (i, page) in PAGES.iter().enumerate() {
        for group in page.groups {
            let group_title = (group.title)();
            for key in group.keys {
                let Some(knob) = Knob::get(key) else { continue };
                let mut fields = vec![
                    knob.title(),
                    knob.about(),
                    knob.key.to_owned(),
                    group_title.clone(),
                ];
                if knob.key == "appearance.look" {
                    fields.extend(crate::knobs::look_words());
                }
                if knob.key == crate::languages::KEY {
                    fields.extend(crate::languages::words());
                }
                let place = if group_title.is_empty() {
                    (page.title)()
                } else {
                    format!("{} › {}", (page.title)(), group_title)
                };
                all.push((
                    Hit {
                        page: i,
                        key: Some(knob.key),
                        title: knob.title(),
                        place,
                    },
                    fields,
                ));
            }
        }
    }
    all
}

pub fn search(query: &str) -> Vec<Hit> {
    let words = words(query);
    index()
        .into_iter()
        .filter(|(_, fields)| {
            matches(
                &words,
                &fields.iter().map(String::as_str).collect::<Vec<_>>(),
            )
        })
        .map(|(hit, _)| hit)
        .collect()
}

/// The index as home's search reads it: `subline-settings --search-index`.
pub fn entries() -> Vec<subline_ipc::SettingsEntry> {
    index()
        .into_iter()
        .map(|(hit, fields)| subline_ipc::SettingsEntry {
            page: PAGES[hit.page].id.to_owned(),
            key: hit.key.map(str::to_owned),
            title: hit.title,
            place: hit.place,
            icon: PAGES[hit.page].icon.to_owned(),
            words: fields.join("\n").to_lowercase(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_are_found_by_id_title_and_detail() {
        use subline_i18n::{Lang, with_lang};
        for lang in Lang::ALL {
            with_lang(lang, || {
                let (_, fields) = index()
                    .into_iter()
                    .find(|(hit, _)| hit.key == Some("appearance.look"))
                    .unwrap();
                let fields: Vec<_> = fields.iter().map(String::as_str).collect();
                for name in subline_look::BUILT_IN {
                    let detail = tr!("look-detail", name = name);
                    assert_ne!(detail, name);
                    for query in [name.to_owned(), crate::knobs::look_title(name), detail] {
                        assert!(matches(&words(&query), &fields), "{query}");
                    }
                }
            });
        }
    }

    #[test]
    fn finds_pages_and_knobs() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, finds_in_korean);
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(search("wireless")[0].title, "Wi-Fi");
            assert_eq!(search("vibration")[0].key, None);
            assert!(search("와이파이").is_empty());
            assert!(
                search("vietnamese")
                    .iter()
                    .any(|h| h.key == Some("keyboard.languages"))
            );
        });
    }

    fn finds_in_korean() {
        assert!(search("").is_empty());
        assert!(search("   ").is_empty());
        let hits = search("진동");
        assert_eq!(hits[0].key, None, "the page first");
        assert!(hits.iter().any(|h| h.key == Some("haptics.keys")));
        let hits = search("하단 홈");
        assert!(
            hits.iter().any(|h| h.key == Some("gesture.dock_mm")),
            "{hits:?}"
        );
        assert!(hits.iter().all(|h| h.key.is_some()));
        assert!(
            search("EDGE_MM")
                .iter()
                .any(|h| h.key == Some("gesture.edge_mm"))
        );
        assert_eq!(search("와이파이")[0].title, "Wi-Fi");
        assert!(search("없는말").is_empty());
        let place = &search("키보드 호출")[0].place;
        assert_eq!(place, "엣지 › 키보드 부르기");
        let hit = search("잠금 화면 모양")
            .into_iter()
            .find(|h| h.key == Some("lock.style"))
            .expect("lock.style found");
        assert_eq!(
            PAGES[hit.page].id, "lock",
            "a moved knob is found on its new page"
        );
        assert!(
            search("화면 속 화면")
                .iter()
                .any(|h| h.key.is_none() && PAGES[h.page].id == "pip")
        );
    }
}
