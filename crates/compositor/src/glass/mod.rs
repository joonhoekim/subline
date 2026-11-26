//! Glass panels. A surface asks for one through `parts::glassed`, which leaves a slot in front of
//! the panel's plain fill; on the GPU the frame's elements behind the slot are drawn again under
//! it, blurred and bent (`gles`), and the slot and its fill give way to that picture. Elsewhere
//! the slot draws nothing and the fill shows.

pub mod gles;

use smithay::{
    backend::renderer::{
        Renderer,
        element::{Element, Id, Kind, RenderElement},
        utils::{CommitCounter, OpaqueRegions},
    },
    utils::{Buffer, Logical, Physical, Rectangle, Scale},
};
use subline_look::Glass;

/// Where a glass panel goes, and the plain fill just behind it in the frame's elements.
#[derive(Debug, Clone)]
pub struct GlassSlot {
    id: Id,
    pub rect: Rectangle<i32, Logical>,
    geometry: Rectangle<i32, Physical>,
    /// The corners' radius, in physical pixels.
    pub radius: f32,
    /// The fill's colour, premultiplied, at the glass's opacity: what tints it.
    pub tint: [f32; 4],
    pub alpha: f32,
    /// How many elements behind it are its fill.
    pub covers: usize,
    /// Where it is cut off, as a list it scrolls in.
    pub clip: Option<Rectangle<i32, Physical>>,
    pub glass: Glass,
    pub scale: f64,
}

impl GlassSlot {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        rect: Rectangle<i32, Logical>,
        radius: i32,
        tint: [u8; 4],
        alpha: f32,
        covers: usize,
        glass: Glass,
        scale: f64,
    ) -> Self {
        let geometry = rect.to_physical_precise_round(scale);
        let [r, g, b, a] = tint.map(|c| c as f32 / 255.0);
        let k = if a > 0.0 { glass.opacity / a } else { 0.0 };
        Self {
            id: Id::new(),
            rect,
            geometry,
            radius: (radius as f64 * scale) as f32,
            tint: [r * k, g * k, b * k, glass.opacity],
            alpha,
            covers,
            clip: None,
            glass,
            scale,
        }
    }
}

impl Element for GlassSlot {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        CommitCounter::default()
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size((self.geometry.size.w as f64, self.geometry.size.h as f64).into())
    }

    fn geometry(&self, _: Scale<f64>) -> Rectangle<i32, Physical> {
        self.geometry
    }

    fn opaque_regions(&self, _: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }

    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: Renderer> RenderElement<R> for GlassSlot {
    fn draw(
        &self,
        _: &mut R::Frame<'_, '_>,
        _: Rectangle<f64, Buffer>,
        _: Rectangle<i32, Physical>,
        _: &[Rectangle<i32, Physical>],
        _: &[Rectangle<i32, Physical>],
        _: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        Ok(())
    }
}
