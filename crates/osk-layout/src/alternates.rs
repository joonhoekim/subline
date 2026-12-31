use crate::{
    Action, Key, Layer, LongFrom, Page, View,
    layout::{Offer, Placed, Placement},
};

/// A key's place, and the hints in its corners.
pub type Hint = ((f64, f64, f64, f64), Option<String>, Option<String>);

/// Something a long press gives, and where it was found if not on the key itself.
struct Found {
    offer: Offer,
    from: Option<LongFrom>,
}

impl View<'_> {
    /// The pages a long press on a page looks at, laid out, with what each is.
    fn sources(&self, page: Page, shift: bool, with_shift: bool) -> Vec<(LongFrom, Vec<Placed>)> {
        let letters = page == Page::Letters;
        self.long(page)
            .iter()
            .filter_map(|&from| {
                let (other, shift) = match from {
                    LongFrom::Shift if !with_shift || !letters => return None,
                    LongFrom::Shift => (page, !shift),
                    LongFrom::Page(p) if p == page => return None,
                    LongFrom::Page(p) => (p, false),
                };
                Some((from, self.placed(other, shift, Placement::SourceFor(page))))
            })
            .collect()
    }

    /// What a long press on a character key finds: the language's own letters first, then the
    /// same key shifted (or not) and the key in the same place on the pages its page names,
    /// where they type something else, then what else the key lists.
    fn found(
        &self,
        on: &Placed,
        sources: &[(LongFrom, Vec<Placed>)],
        shortcuts: bool,
    ) -> Vec<Found> {
        let key = &on.key;
        if !matches!(key.action, Action::Type(_)) || !key.flick.is_empty() {
            return Vec::new();
        }
        let listed = |shortcut: bool| {
            on.offers
                .iter()
                .filter(move |o| o.shortcut == shortcut)
                .map(|o| Found {
                    offer: o.clone(),
                    from: None,
                })
        };
        let elsewhere = sources.iter().filter_map(|(from, keys)| {
            let there = &keys.iter().find(|p| p.key.rect == key.rect)?.key;
            Some(Found {
                offer: Offer {
                    label: there.label.clone(),
                    action: there.action.clone(),
                    shortcut: true,
                },
                from: Some(*from),
            })
        });
        let mut out: Vec<Found> = Vec::new();
        for found in listed(false).chain(elsewhere).chain(listed(true)) {
            if matches!(found.offer.action, Action::Type(_))
                && (shortcuts || !found.offer.shortcut)
                && found.offer.label != key.label
                && !out.iter().any(|o| o.offer.label == found.offer.label)
            {
                out.push(found);
            }
        }
        out
    }

    /// What a long press on `key` offers; without `shortcuts` only the language's own letters.
    pub fn alternates(&self, layer: Layer, key: &Key, shortcuts: bool) -> Vec<Key> {
        let (page, shift) = self.page_of(layer);
        let placed = self.placed(page, shift, Placement::Offers);
        let Some(on) = placed.iter().find(|p| p.key.rect == key.rect) else {
            return Vec::new();
        };
        self.found(on, &self.sources(page, shift, true), shortcuts)
            .into_iter()
            .map(|f| Key {
                label: f.offer.label,
                action: f.offer.action,
                rect: key.rect,
                flick: Vec::new(),
            })
            .collect()
    }

    /// What a long press on each character key of `layer` offers, to show on the key: its shifted
    /// character on a plain page (unless that is only the capital), and the first of the rest.
    pub fn hints(&self, layer: Layer, shortcuts: bool) -> Vec<Hint> {
        let (page, shift) = self.page_of(layer);
        let sources = self.sources(page, shift, !shift);
        self.placed(page, shift, Placement::Offers)
            .iter()
            .filter_map(|on| {
                let found = self.found(on, &sources, shortcuts);
                let shift = found
                    .iter()
                    .find(|f| f.from == Some(LongFrom::Shift))
                    .map(|f| f.offer.label.clone())
                    .filter(|s| *s != on.key.label.to_uppercase());
                let rest = found
                    .iter()
                    .find(|f| f.from != Some(LongFrom::Shift))
                    .map(|f| f.offer.label.clone());
                (shift.is_some() || rest.is_some()).then_some((on.key.rect, shift, rest))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Arrangement, Form,
        layout::testing::{On, hints, layout},
    };

    #[test]
    fn hints_show_what_a_long_press_offers() {
        let size = (952.0, 250.0);
        let hangul = hints(&Arrangement::FULL, Form::Full, On::Hangul, size);
        let keys = layout(&Arrangement::FULL, Form::Full, On::Hangul, size);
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
        let latin = hints(&Arrangement::FULL, Form::Full, On::Latin, size);
        let a = layout(&Arrangement::FULL, Form::Full, On::Latin, size)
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
