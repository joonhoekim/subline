//! Display transforms as displays.toml, Smithay and the wire name them.

use smithay::{
    reexports::wayland_server::protocol::wl_output::Transform as WlTransform, utils::Transform,
};
use subline_config::displays as conf;

use crate::rotation::Rotation;

pub fn to_transform(t: conf::Transform) -> Transform {
    match t {
        conf::Transform::Normal => Transform::Normal,
        conf::Transform::R90 => Transform::_90,
        conf::Transform::R180 => Transform::_180,
        conf::Transform::R270 => Transform::_270,
        conf::Transform::Flipped => Transform::Flipped,
        conf::Transform::Flipped90 => Transform::Flipped90,
        conf::Transform::Flipped180 => Transform::Flipped180,
        conf::Transform::Flipped270 => Transform::Flipped270,
    }
}

pub fn of_transform(t: Transform) -> conf::Transform {
    conf::Transform::ALL
        .into_iter()
        .find(|c| to_transform(*c) == t)
        .unwrap_or_default()
}

/// The panel turned `r`: displays.toml's first four transforms are the four turns, in order.
pub fn rotation_transform(r: Rotation) -> Transform {
    to_transform(conf::Transform::ALL[r as usize])
}

pub fn rotation_of(t: Transform) -> Option<Rotation> {
    Rotation::ALL
        .into_iter()
        .find(|r| rotation_transform(*r) == t)
}

pub fn wl_transform(name: &str) -> WlTransform {
    to_transform(conf::Transform::parse(name).unwrap_or_default()).into()
}

pub fn conf_transform(t: WlTransform) -> Option<conf::Transform> {
    conf::Transform::ALL
        .into_iter()
        .find(|c| WlTransform::from(to_transform(*c)) == t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_transform_goes_there_and_back() {
        for t in conf::Transform::ALL {
            assert_eq!(of_transform(to_transform(t)), t);
            assert_eq!(conf_transform(wl_transform(t.name())), Some(t));
        }
        let turns = [
            Transform::Normal,
            Transform::_90,
            Transform::_180,
            Transform::_270,
        ];
        for (r, t) in Rotation::ALL.into_iter().zip(turns) {
            assert_eq!(rotation_transform(r), t);
            assert_eq!(rotation_of(t), Some(r));
        }
    }
}
