use crate::converter::Fault;
use crate::profile::Profile;
use crate::rime;
use crate::serve::Engines;
use subline_ime::{Engine, Probe};

/// Tries every engine in a profile that is thrown away.
pub fn probe() -> Vec<Probe> {
    let engines = || {
        Profile::temporary()
            .map(|profile| Engines::new(crate::data::dir(), profile, false))
            .map_err(|error| format!("no directory to work in: {error}"))
    };
    let mut there = engines();
    std::iter::once(Engine::Mozc)
        .chain(rime::schemas().map(|id| Engine::Rime(id.into())))
        .map(|engine| {
            let why_not = match &mut there {
                Err(why) => Some(why.clone()),
                Ok(there) => match there.open(&engine, false) {
                    Ok(_) => None,
                    Err(Fault::Refused(why) | Fault::Dead(why)) => Some(why),
                },
            };
            Probe { engine, why_not }
        })
        .collect()
}
