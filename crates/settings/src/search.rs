//! Finding settings by words: every word of the query has to be in a page's names or a knob's
//! title, description, key or group.

use subline_config::Knob;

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
    /// Where it is: "제스처 › 하단 엣지".
    pub place: String,
}

fn matches(query: &[String], fields: &[&str]) -> bool {
    !query.is_empty() && has_words(query, fields)
}

pub fn search(query: &str) -> Vec<Hit> {
    let words = words(query);
    let mut hits = Vec::new();
    for (i, page) in PAGES.iter().enumerate() {
        if matches(&words, &[page.title, page.words, page.id]) {
            hits.push(Hit { page: i, key: None, title: page.title.to_owned(), place: "페이지".to_owned() });
        }
    }
    for (i, page) in PAGES.iter().enumerate() {
        for group in page.groups {
            for key in group.keys {
                let Some(knob) = Knob::get(key) else { continue };
                if matches(&words, &[&knob.title(), &knob.about(), knob.key, group.title]) {
                    let place = if group.title.is_empty() { page.title.to_owned() } else { format!("{} › {}", page.title, group.title) };
                    hits.push(Hit { page: i, key: Some(knob.key), title: knob.title(), place });
                }
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_pages_and_knobs() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert!(search("").is_empty());
            assert!(search("   ").is_empty());
            let hits = search("진동");
            assert_eq!(hits[0].key, None, "the page first");
            assert!(hits.iter().any(|h| h.key == Some("haptics.keys")));
            let hits = search("하단 홈");
            assert!(hits.iter().any(|h| h.key == Some("gesture.home_mm")), "{hits:?}");
            assert!(hits.iter().all(|h| h.key.is_some()));
            assert!(search("EDGE_MM").iter().any(|h| h.key == Some("gesture.edge_mm")));
            assert_eq!(search("와이파이")[0].title, "Wi-Fi");
            assert!(search("없는말").is_empty());
            let place = &search("키보드 호출")[0].place;
            assert_eq!(place, "제스처 › 키보드 엣지");
        });
    }
}
