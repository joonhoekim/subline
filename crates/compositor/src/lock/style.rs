//! Which style draws the own lock: one of the five built in, or a file of one's own read again
//! whenever it changes. An unknown name or a broken file shows E, with one warning for it.

use smithay::utils::{Logical, Rectangle};
use subline_config::{
    file::Chosen,
    lock_style::{self, FOLDER, Panel, Style},
};

use super::{
    auth::{Form, Layout},
    clock, dots,
    draw::Items,
    glance,
    model::Model,
    notes, thumb, user,
};

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Drawn {
    Clock,
    Notes,
    Thumb,
    Glance,
    #[default]
    Dots,
    User(String, Box<Style>),
}

#[derive(Default)]
pub struct Styles {
    /// `lock.style` as last chosen, and its file.
    chosen: Chosen,
    pub drawn: Drawn,
}

impl Styles {
    /// `lock.style` says `name`: whether what is drawn changed.
    pub fn choose(&mut self, name: &str) -> bool {
        self.chosen.choose(name, &FOLDER) && self.load()
    }

    /// The style file changed on disk: read again. Whether what is drawn changed.
    pub fn poll(&mut self) -> bool {
        self.chosen.changed() && self.load()
    }

    fn load(&mut self) -> bool {
        let name = self.chosen.name().to_owned();
        let built_in = match name.as_str() {
            "a" => Some(Drawn::Clock),
            "b" => Some(Drawn::Notes),
            "c" => Some(Drawn::Thumb),
            "d" => Some(Drawn::Glance),
            "e" => Some(Drawn::Dots),
            _ => None,
        };
        let own = |path: &std::path::Path| {
            lock_style::load(path).map(|s| Drawn::User(name.clone(), Box::new(s)))
        };
        let drawn = crate::settings::picked(
            &mut self.chosen,
            "lock.style",
            built_in,
            own,
            "not a style: a, b, c, d, e or a file's name of letters, digits, - and _",
            "the lock screen shows e",
        )
        .unwrap_or_default();
        let changed = drawn != self.drawn;
        self.drawn = drawn;
        changed
    }

    /// What IPC calls the style drawn: the built-in letter or the file's name.
    pub fn name(&self) -> String {
        match &self.drawn {
            Drawn::Clock => "a".into(),
            Drawn::Notes => "b".into(),
            Drawn::Thumb => "c".into(),
            Drawn::Glance => "d".into(),
            Drawn::Dots => "e".into(),
            Drawn::User(name, _) => name.clone(),
        }
    }

    /// The only style that may show notification titles, and what plays.
    pub fn notes(&self) -> bool {
        self.drawn == Drawn::Notes
    }

    pub fn layout(&self, m: &Model, view: Rectangle<i32, Logical>) -> Items {
        let mut items = Vec::new();
        if m.panel.reveal > 0.0 && self.shared_panel() {
            let layout = Layout::new(view, m.panel.keys_top).unlocking(m.panel.reveal);
            let form = Form {
                user: m.user.clone(),
                session: None,
                clock: m.clock.clone(),
                date: m.date_words.clone(),
                battery: m.battery.map(|b| (b, m.charging)),
                typed: m.panel.typed,
                shake: m.panel.shake,
                feedback: m.panel.feedback.clone(),
                layout: m.panel.layout.clone(),
            };
            items = layout.items(form);
            if m.panel.reveal >= 1.0 {
                return items;
            }
            for (_, alpha) in &mut items {
                *alpha *= m.panel.reveal as f32;
            }
        }
        let cover = match &self.drawn {
            Drawn::Clock => clock::layout(m, view),
            Drawn::Notes => notes::layout(m, view),
            Drawn::Thumb => thumb::layout(m, view),
            Drawn::Glance => glance::layout(m, view),
            Drawn::Dots => dots::layout(m, view),
            Drawn::User(_, style) => user::layout(style, m, view),
        };
        if items.is_empty() {
            return cover;
        }
        items.extend(cover);
        items
    }

    pub fn shared_panel(&self) -> bool {
        !matches!(&self.drawn, Drawn::User(_, style) if style.panel == Panel::Field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::{
        draw,
        model::{Facts, Panel, model, tests::facts},
    };

    /// Every style, built in or not, from the same model.
    fn all() -> Vec<Drawn> {
        let user = lock_style::parse(include_str!(
            "../../../../tools/lock-styles/thumb-dots.toml"
        ))
        .unwrap();
        let minimal =
            lock_style::parse(include_str!("../../../../tools/lock-styles/minimal.toml")).unwrap();
        vec![
            Drawn::Clock,
            Drawn::Notes,
            Drawn::Thumb,
            Drawn::Glance,
            Drawn::Dots,
            Drawn::User("thumb-dots".into(), Box::new(user)),
            Drawn::User("minimal".into(), Box::new(minimal)),
        ]
    }

    #[test]
    fn all_built_ins_open_the_same_password_screen_above_the_keyboard() {
        use crate::lock::draw::Item;
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            for (w, h, keys) in [
                (952, 1520, 1200),
                (1520, 952, 610),
                (640, 360, 185),
                (390, 844, 480),
            ] {
                let view = Rectangle::new((100, -40).into(), (w, h).into());
                let keys_top = Some(view.loc.y + keys);
                let m = model(
                    &facts(),
                    Panel {
                        reveal: 1.0,
                        typed: 4,
                        keys_top,
                        ..Panel::default()
                    },
                );
                let expected = Styles::default().layout(&m, view);
                let layout = Layout::new(view, keys_top);
                let visible = Rectangle::new(view.loc, (w, keys).into());
                for r in [layout.user, layout.session, layout.password, layout.button] {
                    assert!(visible.contains_rect(r), "{r:?} in {visible:?}");
                }
                let labels = draw::texts(&expected);
                assert!(
                    labels.contains(&"Joonhoe Kim".into()) && labels.contains(&"UNLOCK".into())
                );
                assert!(
                    expected.iter().any(
                        |(item, _)| matches!(item,Item::Bar {rect,..} if *rect == layout.button)
                    )
                );
                assert!(expected.iter().any(|(item,_)| matches!(item,Item::Dots {rect,colors} if layout.password.contains_rect(*rect) && colors.len() == 6 && colors[..4].iter().all(|c| *c == crate::look::pal().lit))));
                for drawn in all() {
                    let styles = Styles {
                        drawn,
                        ..Styles::default()
                    };
                    if styles.shared_panel() {
                        assert_eq!(styles.layout(&m, view), expected, "{}", styles.name());
                    }
                }
            }
        });
    }

    #[test]
    fn no_style_shows_what_a_notification_says_and_only_b_its_title() {
        const BODY: &str = "the body 7f3a";
        const TITLE: &str = "the title 51c9";
        for lang in subline_i18n::Lang::ALL {
            subline_i18n::with_lang(lang, || {
                let view = Rectangle::new((0, 0).into(), (952, 1520).into());
                for drawn in all() {
                    let styles = Styles {
                        drawn: drawn.clone(),
                        ..Styles::default()
                    };
                    let mut f = facts();
                    // What lock_facts gathers: the title only for the style that shows it.
                    f.notes[0].summary = styles.notes().then(|| TITLE.to_owned());
                    for reveal in [0.0, 0.5, 1.0] {
                        let texts = draw::texts(&styles.layout(
                            &model(
                                &f,
                                Panel {
                                    reveal,
                                    typed: 2,
                                    ..Panel::default()
                                },
                            ),
                            view,
                        ))
                        .join("\n");
                        assert!(
                            !texts.contains(BODY) && !texts.contains("7F3A"),
                            "{drawn:?}"
                        );
                        assert_eq!(
                            texts.contains(TITLE),
                            styles.notes() && reveal < 1.0,
                            "{drawn:?} at {reveal}"
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn without_titles_no_style_tells_what_an_event_or_the_song_is_called() {
        const NAMES: [&str; 5] = [
            "디자인 리뷰",
            "new york call",
            "저녁 약속",
            "song title",
            "artist",
        ];
        for lang in subline_i18n::Lang::ALL {
            subline_i18n::with_lang(lang, || {
                let view = Rectangle::new((0, 0).into(), (952, 1520).into());
                for drawn in all() {
                    let styles = Styles {
                        drawn: drawn.clone(),
                        ..Styles::default()
                    };
                    let texts = |facts: &Facts| {
                        draw::texts(&styles.layout(&model(facts, Panel::default()), view))
                            .join("\n")
                            .to_lowercase()
                    };
                    let hidden = texts(&facts().untitled());
                    for name in NAMES {
                        assert!(!hidden.contains(name), "{drawn:?} tells {name}");
                    }
                    let shown = texts(&facts());
                    let names = match drawn {
                        Drawn::Notes => &NAMES[3..],
                        Drawn::Thumb => &NAMES[..1],
                        Drawn::Glance => &NAMES[..3],
                        Drawn::Clock | Drawn::Dots | Drawn::User(..) => &[],
                    };
                    for name in names {
                        assert!(shown.contains(name), "{drawn:?} leaves out {name}");
                    }
                }
            });
        }
    }

    #[test]
    fn a_wrong_name_or_a_missing_file_shows_e() {
        let mut s = Styles::default();
        assert!(s.choose("a"));
        assert_eq!(s.name(), "a");
        s.choose("../../etc/passwd");
        assert_eq!(
            (s.name().as_str(), s.chosen.path().is_none()),
            ("e", true),
            "never a path"
        );
        s.choose("no-such-style-here");
        assert_eq!(s.name(), "e");
        assert!(
            s.chosen
                .path()
                .is_some_and(|p| p.ends_with("lock/no-such-style-here.toml"))
        );
    }
}
