//! The list out of the setting and out of the system.

use subline_languages::{
    Came, Env, MethodId, Problem, Source, Written, Xkb, find, greeter_sources, listed, setting,
    sources,
};

/// `layouts` as the system has them, "us,ru(phonetic)".
fn env(locale: &str, zone: &str, layouts: &str) -> Env {
    let layouts = layouts.split(',').filter(|l| !l.is_empty());
    Env {
        language: None,
        locale: Some(locale.to_owned()),
        zone: Some(zone.to_owned()),
        layouts: layouts.map(|l| l.parse().unwrap()).collect(),
        exists: |xkb| xkb.layout != "nowhere",
    }
}

fn plain() -> Env {
    env("en_US.UTF-8", "Etc/UTC", "")
}

/// Every source as "id@layout".
fn shown(sources: &[Source]) -> String {
    let shown = |s: &Source| match s.id.contains('@') {
        true => s.id.clone(),
        false => format!("{}@{}", s.id, s.layout),
    };
    sources.iter().map(shown).collect::<Vec<_>>().join(", ")
}

fn written(text: &str) -> String {
    let (sources, problems) = sources(text, &plain());
    assert_eq!(problems, [], "{text}");
    shown(&sources)
}

#[test]
fn the_list_of_a_system() {
    for (locale, zone, layouts, list) in [
        ("en_US.UTF-8", "Asia/Seoul", "", "en@us, ko@us"),
        ("ko_KR.UTF-8", "Asia/Seoul", "", "ko@us, en@us"),
        ("ko_KR.UTF-8", "ROK", "kr", "ko@kr, en@kr"),
        ("ja_JP.UTF-8", "Asia/Tokyo", "", "ja@jp, en@jp"),
        ("en_US.UTF-8", "Japan", "jp", "en@jp, ja@jp"),
        ("en_US.UTF-8", "America/New_York", "us", "en@us"),
        ("en_GB.UTF-8", "Europe/London", "", "en@gb"),
        ("en_US.UTF-8", "Asia/Shanghai", "us", "en@us, zh-Hans@us"),
        ("zh_TW.UTF-8", "Asia/Taipei", "", "zh-Hant@us, en@us"),
        (
            "zh_HK.UTF-8",
            "Asia/Hong_Kong",
            "",
            "zh-Hant:cangjie@us, en@us",
        ),
        ("pt_BR.UTF-8", "America/Sao_Paulo", "", "pt@br"),
        ("pt_PT.UTF-8", "Europe/Lisbon", "", "pt@pt"),
        ("es_MX.UTF-8", "America/Mexico_City", "", "es@latam"),
        ("fr_CA.UTF-8", "America/Toronto", "", "fr@ca"),
        ("de_CH.UTF-8", "Europe/Zurich", "", "de@ch"),
        ("de_DE.UTF-8", "Asia/Seoul", "", "de@de, ko@us"),
        ("en_US.UTF-8", "Europe/Berlin", "de", "en@de"),
        (
            "ar_MA.UTF-8",
            "Africa/Casablanca",
            "",
            "ar@ara(azerty), en@us",
        ),
        (
            "en_US.UTF-8",
            "Africa/Algiers",
            "fr",
            "en@fr, ar@ara(azerty)",
        ),
        ("ru_RU.UTF-8", "Europe/Moscow", "", "ru@ru, en@us"),
        (
            "ru_RU.UTF-8",
            "Europe/Moscow",
            "us,ru(phonetic)",
            "ru@ru(phonetic), en@us",
        ),
        ("en_US.UTF-8", "Europe/Kiev", "us", "en@us, uk@ua"),
        ("sr_RS@latin", "Europe/Belgrade", "", "sr@rs(latin)"),
        ("vi_VN", "Asia/Saigon", "", "vi@us, en@us"),
        ("pl_PL.UTF-8", "Europe/Warsaw", "us,pl", "pl@pl"),
        ("C.UTF-8", "Asia/Seoul", "", "en@us, ko@us"),
        ("tlh", "Mars/Olympus", "nowhere", "en@us"),
        ("hi_IN.UTF-8", "Asia/Kolkata", "", "hi@in, en@us"),
        ("be_BY.UTF-8@latin", "Europe/Minsk", "", "be@by(latin)"),
        ("sd_IN.UTF-8@devanagari", "Asia/Kolkata", "", "sd@in, en@us"),
        ("az_IR", "Asia/Tehran", "", "az@ir(azb), fa@ir, en@us"),
        ("nn_NO.UTF-8", "Europe/Oslo", "no", "nb@no"),
    ] {
        let env = env(locale, zone, layouts);
        let (sources, problems) = sources("", &env);
        assert_eq!(shown(&sources), list, "{locale} {zone} {layouts}");
        assert_eq!(problems, []);
        assert_eq!(
            self::sources(&setting(&sources, &env), &plain()).0,
            sources,
            "written down"
        );
    }
}

#[test]
fn a_chosen_language_goes_before_the_systems() {
    let mut env = env("en_US.UTF-8", "Asia/Seoul", "");
    env.language = Some("ko".to_owned());
    assert_eq!(shown(&sources("  ", &env).0), "ko@us, en@us");
    env.locale = None;
    env.zone = None;
    env.language = None;
    assert_eq!(shown(&sources("", &env).0), "en@us", "nothing is known");
}

#[test]
fn what_is_written() {
    for (text, list) in [
        ("ko", "ko@us, en@us"),
        ("en, ko", "en@us, ko@us"),
        ("vi:vni", "vi:vni@us, en@us"),
        ("en@us(dvorak)", "en@us(dvorak)"),
        ("ja@de", "ja@de, en@de"),
        ("fr, ja", "fr@fr, ja@fr"),
        ("fr, ja, vi@de", "fr@fr, ja@fr, vi@de"),
        ("ru", "ru@ru, en@us"),
        ("sr@rs(latin)", "sr@rs(latin)"),
        ("en,en,, ko,", "en@us, ko@us"),
        ("vi, vi:vni", "vi@us, vi:vni@us, en@us"),
        ("en, en@us(dvorak)", "en@us, en@us(dvorak)"),
        ("hi, hi:phonetic", "hi@in, hi:phonetic@us, en@us"),
        (
            "ta, ta:none@in(tamilnet)",
            "ta@us, ta:none@in(tamilnet), en@us",
        ),
        ("ko, zh-Hant:pinyin", "ko@us, zh-Hant:pinyin@us, en@us"),
        ("fr, ko", "fr@fr, ko@us"),
    ] {
        assert_eq!(written(text), list, "{text}");
    }
    assert_eq!(written("hi, hi:phonetic"), "hi@in, hi:phonetic@us, en@us");
}

#[test]
fn what_cannot_be_followed() {
    let problems = |text: &str| sources(text, &plain());
    let entry = |s: &str| s.to_owned();
    let (list, said) = problems("xx, ko:dance, ko@us(, :vni, ko:, de@nowhere, de@../de");
    assert_eq!(shown(&list), "de@de");
    assert_eq!(
        said,
        [
            Problem::Language { entry: entry("xx") },
            Problem::Method {
                entry: entry("ko:dance")
            },
            Problem::Syntax {
                entry: entry("ko@us(")
            },
            Problem::Syntax {
                entry: entry(":vni")
            },
            Problem::Syntax {
                entry: entry("ko:")
            },
            Problem::Layout {
                entry: entry("de@nowhere"),
                layout: Xkb::new("nowhere", "")
            },
            Problem::Syntax {
                entry: entry("de@../de")
            },
        ]
    );
    assert_eq!(
        shown(&problems("xx").0),
        "en@us",
        "there is always something"
    );
}

#[test]
fn four_layouts_and_no_more() {
    let list = |text: &str| {
        let (list, said) = sources(text, &plain());
        let left_out = said.into_iter().map(|p| match p {
            Problem::TooMany { entry } => entry,
            other => panic!("{other}"),
        });
        (shown(&list), left_out.collect::<Vec<_>>())
    };
    let left_out = |entries: &[&str]| entries.iter().map(|e| (*e).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        list("en, ru, el, he, ar, ko"),
        (
            "en@us, ru@ru, el@gr, he@il, ko@us".to_owned(),
            left_out(&["ar"])
        )
    );
    assert_eq!(
        list("ru, el, he, ar"),
        ("ru@ru, el@gr, he@il, en@us".to_owned(), left_out(&["ar"])),
        "English needs one of them"
    );
    assert_eq!(
        list("ru, el, he, ar, de"),
        ("ru@ru, el@gr, he@il, de@de".to_owned(), left_out(&["ar"])),
        "the one kept is there for German"
    );
}

#[test]
fn a_source_by_its_name() {
    let id = |text: &str, name: &str| find(&sources(text, &plain()).0, name).map(|s| s.id.clone());
    assert_eq!(id("vi:vni, ko", "vi").as_deref(), Some("vi:vni"));
    assert_eq!(id("vi:vni, ko", "vi:telex"), None);
    assert_eq!(id("ko", "ko:hangul@us").as_deref(), Some("ko"));
    assert_eq!(id("vi:vni, vi", "vi").as_deref(), Some("vi"));
    assert_eq!(
        id("hi:phonetic, hi:none, de", "hi:none").as_deref(),
        Some("hi")
    );
    assert_eq!(id("de@us, de@ch", "de@us").as_deref(), Some("de"));
    assert_eq!(id("ko", "ru"), None);
}

#[test]
fn ids_are_apart_and_stay_when_the_list_grows() {
    let mut text = String::new();
    let mut before: Vec<String> = Vec::new();
    for entry in [
        "vi:vni",
        "vi",
        "en@us(dvorak)",
        "en",
        "vi@us(dvorak)",
        "zh-Hant:pinyin",
        "ko",
    ] {
        text += &format!("{entry},");
        let ids: Vec<String> = sources(&text, &plain())
            .0
            .into_iter()
            .map(|s| s.id)
            .collect();
        let kept = before
            .iter()
            .filter(|id| *id != "en")
            .all(|id| ids.contains(id));
        assert!(kept, "{before:?} {ids:?}");
        let mut apart = ids.clone();
        apart.sort();
        apart.dedup();
        assert_eq!(apart.len(), ids.len(), "{ids:?}");
        before = ids;
    }
}

#[test]
fn the_login_screen_has_layouts_and_ends_in_us() {
    for (locale, zone, layouts, list) in [
        ("ko_KR.UTF-8", "Asia/Seoul", "", "en@us"),
        ("ja_JP.UTF-8", "Asia/Tokyo", "", "en@jp, en@us"),
        ("fr_FR.UTF-8", "Europe/Paris", "fr", "fr@fr, en@us"),
        ("ru_RU.UTF-8", "Europe/Moscow", "", "ru@ru, en@us"),
        ("en_US.UTF-8", "Europe/Athens", "us", "en@us, el@gr"),
        ("en_US.UTF-8", "Europe/Berlin", "de", "en@de, en@us"),
    ] {
        let list_here = greeter_sources(&env(locale, zone, layouts));
        assert_eq!(shown(&list_here), list, "{locale} {zone} {layouts}");
        assert!(list_here.iter().all(|s| s.method.is_none()));
    }
}

#[test]
fn accents_go_by_the_language_and_its_region() {
    let compose = |text: &str| sources(text, &plain()).0[0].compose();
    assert_eq!(compose("pt"), "pt_BR.UTF-8");
    assert_eq!(compose("pt@pt"), "pt_PT.UTF-8");
    assert_eq!(compose("de"), "en_US.UTF-8");
    assert_eq!(compose("el"), "el_GR.UTF-8");
}

#[test]
fn a_method_none_is_the_layout_alone() {
    let (list, _) = sources("ta:none, ta", &plain());
    assert_eq!(list[0].method, None);
    assert_eq!(list[1].method, Some(MethodId::Table("ta-tamil99")));
}

#[test]
fn each_entry_with_what_came_of_it() {
    let came = |text: &str, env: &Env| -> Vec<(Option<String>, &'static str, String)> {
        let all = listed(text, env).into_iter();
        all.map(|l| {
            let id = l.source().map_or(String::new(), |s| s.id.clone());
            let what = match l.came {
                Came::Used { layout, .. } => match layout {
                    Written::Nothing => "used",
                    Written::Chosen => "chosen",
                    Written::Missing(_) => "missing",
                },
                Came::ByItself(_) => "by itself",
                Came::Twice => "twice",
                Came::Refused(_) => "refused",
            };
            (l.entry, what, id)
        })
        .collect()
    };
    let row = |entry: &str, what, id: &str| (Some(entry.to_owned()), what, id.to_owned());
    assert_eq!(
        came("ko, xx, ja@nowhere, ko:hangul, ko:none@ru, vi@us", &plain()),
        [
            row("ko", "used", "ko"),
            row("xx", "refused", ""),
            row("ja@nowhere", "missing", "ja"),
            row("ko:hangul", "twice", ""),
            row("ko:none@ru", "chosen", "ko:none"),
            row("vi@us", "chosen", "vi"),
            (None, "by itself", "en".to_owned()),
        ]
    );
    assert_eq!(
        came("", &env("ko_KR.UTF-8", "Asia/Seoul", "us")),
        [
            (None, "used", "ko".to_owned()),
            (None, "by itself", "en".to_owned())
        ],
        "nothing of the automatic list is written"
    );
}

#[test]
fn an_entry_is_written_as_short_as_it_can_be() {
    let vi = subline_languages::language("vi").unwrap();
    let german = Xkb::new("de", "");
    assert_eq!(vi.entry(vi.method, None), "vi");
    assert_eq!(vi.entry(Some(MethodId::Vni), Some(&german)), "vi:vni@de");
    assert_eq!(vi.entry(None, None), "vi:none");
}
