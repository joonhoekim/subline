use subline_i18n::tr;

/// The card's own words.
pub fn words() -> Words {
    Words {
        next: tr!("tutorial-next"),
        skip: tr!("tutorial-skip"),
        all_done: tr!("tutorial-all-done"),
        contents: tr!("tutorial-contents"),
        back: tr!("tutorial-back"),
        done: tr!("tutorial-done"),
        offer_app: tr!("tutorial-offer-app"),
        offer: tr!("tutorial-offer"),
        offer_body: tr!("tutorial-offer-body"),
        offer_start: tr!("tutorial-offer-start"),
        unbound: tr!("tutorial-unbound"),
    }
}

pub struct Words {
    pub next: String,
    pub skip: String,
    pub all_done: String,
    pub contents: String,
    pub back: String,
    pub done: String,
    pub offer_app: String,
    pub offer: String,
    pub offer_body: String,
    pub offer_start: String,
    pub unbound: String,
}
