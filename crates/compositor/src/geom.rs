//! subline-geom's types as Smithay names them, and back. Both are foreign here, so the
//! conversions are traits rather than `From`.

use smithay::utils::{Coordinate, Logical, Point, Rectangle, Size};
use subline_geom::{Coord, Insets};

pub trait ToSmithay {
    type Out;
    fn to_smithay(self) -> Self::Out;
}

pub trait ToGeom {
    type Out;
    fn to_geom(self) -> Self::Out;
}

impl<N: Coord + Coordinate> ToSmithay for subline_geom::Point<N> {
    type Out = Point<N, Logical>;
    fn to_smithay(self) -> Self::Out {
        Point::new(self.x, self.y)
    }
}

impl<N: Coord + Coordinate> ToSmithay for subline_geom::Size<N> {
    type Out = Size<N, Logical>;
    fn to_smithay(self) -> Self::Out {
        Size::new(self.w, self.h)
    }
}

impl<N: Coord + Coordinate> ToSmithay for subline_geom::Rect<N> {
    type Out = Rectangle<N, Logical>;
    fn to_smithay(self) -> Self::Out {
        Rectangle::new(self.loc().to_smithay(), self.size().to_smithay())
    }
}

impl<N: Coord + Coordinate> ToGeom for Point<N, Logical> {
    type Out = subline_geom::Point<N>;
    fn to_geom(self) -> Self::Out {
        subline_geom::Point::new(self.x, self.y)
    }
}

impl<N: Coord + Coordinate> ToGeom for Size<N, Logical> {
    type Out = subline_geom::Size<N>;
    fn to_geom(self) -> Self::Out {
        subline_geom::Size::new(self.w, self.h)
    }
}

impl<N: Coord + Coordinate> ToGeom for Rectangle<N, Logical> {
    type Out = subline_geom::Rect<N>;
    fn to_geom(self) -> Self::Out {
        subline_geom::Rect::new(self.loc.x, self.loc.y, self.size.w, self.size.h)
    }
}

/// `rect` without the room `insets` keep clear along its sides.
pub fn inside(insets: Insets, rect: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    insets.shrink(rect.to_geom()).to_smithay()
}

pub(crate) fn middle(r: Rectangle<f64, Logical>) -> Point<f64, Logical> {
    r.loc + r.size.downscale(2.0).to_point()
}

pub(crate) fn around(rect: Rectangle<f64, Logical>, side: f64) -> Rectangle<f64, Logical> {
    let size: Size<f64, Logical> = (rect.size.w.max(side), rect.size.h.max(side)).into();
    let center = rect.loc + rect.size.downscale(2.0).to_point();
    Rectangle::new(center - size.downscale(2.0).to_point(), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let r = subline_geom::Rect::new(-3, 4, 50, 60);
        assert_eq!(
            r.to_smithay(),
            Rectangle::<i32, Logical>::new((-3, 4).into(), (50, 60).into())
        );
        assert_eq!(r.to_smithay().to_geom(), r);
        assert_eq!(r.to_f64().to_smithay(), r.to_smithay().to_f64());
    }
}
