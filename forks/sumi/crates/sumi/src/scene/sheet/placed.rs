//! mirin: how a copy changes a primitive a sheet keeps.

use super::super::{
    Bounds, ContentMask, DrawOrder, MonochromeSprite, PaintSurface, PaintedPath, Point,
    PolychromeSprite, Quad, ScaledPixels, Shadow, SubpixelSprite, Underline,
};

/// A primitive a sheet keeps, as a copy changes it.
pub(in crate::scene) trait Placed: Clone {
    fn order_mut(&mut self) -> &mut DrawOrder;
    fn bounds(&self) -> Bounds<ScaledPixels>;
    fn shown(&self) -> Bounds<ScaledPixels>;
    /// Never of a path (its tiles stay where they were binned), a surface or
    /// an animated sprite: what holds one is not moved (`SceneReach`).
    fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>);
}

macro_rules! placed {
    ($($kind:ty),*) => {$(
        impl Placed for $kind {
            fn order_mut(&mut self) -> &mut DrawOrder {
                &mut self.order
            }
            fn bounds(&self) -> Bounds<ScaledPixels> {
                self.bounds
            }
            fn shown(&self) -> Bounds<ScaledPixels> {
                self.bounds.intersect(&self.content_mask.bounds)
            }
            fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>) {
                self.bounds.origin += by;
                self.content_mask = mask;
            }
        }
    )*};
}
placed!(Quad, Underline, PolychromeSprite, PaintSurface);

impl Placed for Shadow {
    fn order_mut(&mut self) -> &mut DrawOrder {
        &mut self.order
    }
    fn bounds(&self) -> Bounds<ScaledPixels> {
        self.bounds
    }
    fn shown(&self) -> Bounds<ScaledPixels> {
        self.bounds.intersect(&self.content_mask.bounds)
    }
    fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>) {
        self.bounds.origin += by;
        self.shape_bounds.origin += by;
        self.caster_bounds.origin += by;
        self.content_mask = mask;
    }
}

impl Placed for PaintedPath {
    fn order_mut(&mut self) -> &mut DrawOrder {
        &mut self.order
    }
    fn bounds(&self) -> Bounds<ScaledPixels> {
        self.bounds
    }
    fn shown(&self) -> Bounds<ScaledPixels> {
        self.clipped_bounds()
    }
    fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>) {
        self.bounds.origin += by;
        self.paint.content_mask = mask;
    }
}

macro_rules! placed_sprite {
    ($($kind:ty),*) => {$(
        impl Placed for $kind {
            fn order_mut(&mut self) -> &mut DrawOrder {
                &mut self.order
            }
            fn bounds(&self) -> Bounds<ScaledPixels> {
                self.bounds
            }
            fn shown(&self) -> Bounds<ScaledPixels> {
                self.transformation
                    .transform_bounds(self.bounds)
                    .intersect(&self.content_mask.bounds)
            }
            fn place(&mut self, by: Point<ScaledPixels>, mask: ContentMask<ScaledPixels>) {
                self.bounds.origin += by;
                self.content_mask = mask;
            }
        }
    )*};
}
placed_sprite!(MonochromeSprite, SubpixelSprite);
