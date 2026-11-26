use crate::{
    Action, Arrangement, Form, Key, Layer, LongFrom, Page,
    layout::{layer_of, layout, page_of, placed, rows},
};

/// The pages a long press on `layer` looks at, laid out, with what each is.
fn long_sources(
    arrangement: &Arrangement,
    form: Form,
    layer: Layer,
    size: (f64, f64),
    with_shift: bool,
) -> Vec<(LongFrom, Vec<Key>)> {
    let (page, shift) = page_of(layer);
    let (_, _, long) = rows(arrangement, form, layer);
    long.iter()
        .filter_map(|&from| {
            let other = match from {
                LongFrom::Shift if !with_shift || !matches!(page, Page::Hangul | Page::Latin) => {
                    return None;
                }
                LongFrom::Shift => layer_of(page, !shift),
                LongFrom::Page(p) if p == page => return None,
                LongFrom::Page(p) => layer_of(p, false),
            };
            Some((from, layout(arrangement, form, other, size)))
        })
        .collect()
}

/// What a long press on a character key finds, each with where it was found: the same key
/// shifted (or not) and the key in the same place on the pages its page names, where they type
/// something else, then what the key itself lists.
fn offers(
    key: &Key,
    own: &[char],
    sources: &[(LongFrom, Vec<Key>)],
) -> Vec<(Key, Option<LongFrom>)> {
    if !matches!(key.action, Action::Char(_)) {
        return Vec::new();
    }
    let found = sources.iter().filter_map(|(from, keys)| {
        Some((
            keys.iter().find(|k| k.rect == key.rect)?.clone(),
            Some(*from),
        ))
    });
    let listed = own.iter().map(|&c| {
        (
            Key {
                label: c.to_string(),
                action: Action::Char(c),
                rect: key.rect,
            },
            None,
        )
    });
    let mut out: Vec<(Key, Option<LongFrom>)> = Vec::new();
    for (k, from) in found.chain(listed) {
        if matches!(k.action, Action::Char(_))
            && k.label != key.label
            && !out.iter().any(|(o, _)| o.label == k.label)
        {
            out.push((k, from));
        }
    }
    out
}

/// What a long press on `key` offers.
pub fn alternates(
    arrangement: &Arrangement,
    form: Form,
    layer: Layer,
    size: (f64, f64),
    key: &Key,
) -> Vec<Key> {
    let own = placed(arrangement, form, layer, size)
        .into_iter()
        .find(|(k, _)| k.rect == key.rect)
        .map(|(_, long)| long)
        .unwrap_or_default();
    offers(
        key,
        &own,
        &long_sources(arrangement, form, layer, size, true),
    )
    .into_iter()
    .map(|(k, _)| k)
    .collect()
}

/// A key's place, and the hints in its corners.
pub type Hint = ((f64, f64, f64, f64), Option<String>, Option<String>);

/// What a long press on each character key of `layer` offers, to show on the key: its shifted
/// character on a plain page (unless that is only the capital), and the first of the rest.
pub fn hints(arrangement: &Arrangement, form: Form, layer: Layer, size: (f64, f64)) -> Vec<Hint> {
    let sources = long_sources(
        arrangement,
        form,
        layer,
        size,
        matches!(layer, Layer::Hangul | Layer::Latin),
    );
    placed(arrangement, form, layer, size)
        .iter()
        .filter_map(|(k, own)| {
            let offers = offers(k, own, &sources);
            let shift = offers
                .iter()
                .find(|(_, from)| *from == Some(LongFrom::Shift))
                .map(|(o, _)| o.label.clone())
                .filter(|s| *s != k.label.to_uppercase());
            let rest = offers
                .iter()
                .find(|(_, from)| *from != Some(LongFrom::Shift))
                .map(|(o, _)| o.label.clone());
            (shift.is_some() || rest.is_some()).then_some((k.rect, shift, rest))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_show_what_a_long_press_offers() {
        let size = (952.0, 250.0);
        let hangul = hints(&Arrangement::US, Form::Full, Layer::Hangul, size);
        let keys = layout(&Arrangement::US, Form::Full, Layer::Hangul, size);
        let at = |label: &str| {
            let rect = keys.iter().find(|k| k.label == label).unwrap().rect;
            hangul
                .iter()
                .find(|h| h.0 == rect)
                .map(|h| (h.1.clone(), h.2.clone()))
        };
        assert_eq!(at("ㅂ"), Some((Some("ㅃ".into()), Some("·".into()))));
        assert_eq!(
            at("ㅁ"),
            Some((None, Some("@".into()))),
            "ㅁ has no shifted letter of its own"
        );
        let latin = hints(&Arrangement::US, Form::Full, Layer::Latin, size);
        let a = layout(&Arrangement::US, Form::Full, Layer::Latin, size)
            .into_iter()
            .find(|k| k.label == "a")
            .unwrap()
            .rect;
        assert_eq!(
            latin.iter().find(|h| h.0 == a).map(|h| h.1.clone()),
            Some(None),
            "A is only the capital"
        );
    }
}
