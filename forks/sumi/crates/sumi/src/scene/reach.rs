//! mirin: what a retained subtree's drawing adds up to while it is made.

use super::{
    Bounds, ContentMask, Primitive, ScaledPixels, SpriteAnimationId, TransformationMatrix,
};

/// What a retained subtree being drawn anew put in the scene: every
/// primitive's bounds, shown or not, and whether one knows where it is (a
/// path, a transformed sprite) so the drawing can't be moved.
/// Of a primitive under a mask pushed inside the subtree, only what that
/// mask lets through counts (the mask moves with it); under the mask around
/// the subtree (`outer`), all of it. A primitive the mask around it hides
/// is kept in the drawing (not shown) within `keep` of it, so the drawing
/// moved where it shows is whole; past that it is left out (`left_out`).
#[derive(Clone)]
pub(crate) struct SceneReach {
    pub(crate) extent: Option<Bounds<ScaledPixels>>,
    pub(crate) left_out: Option<Bounds<ScaledPixels>>,
    pub(crate) pinned: bool,
    outer: ContentMask<ScaledPixels>,
    keep: Bounds<ScaledPixels>,
    /// What the masks pushed inside the subtree let through where the
    /// window draws now, without the one around it (`Window::own_mask`);
    /// `None` under that one.
    pub(crate) own: Option<Bounds<ScaledPixels>>,
}

fn union(into: &mut Option<Bounds<ScaledPixels>>, bounds: Bounds<ScaledPixels>) {
    *into = Some(match *into {
        Some(extent) => extent.union(&bounds),
        None => bounds,
    });
}

impl SceneReach {
    pub(crate) fn new(outer: ContentMask<ScaledPixels>, keep: Bounds<ScaledPixels>) -> Self {
        Self {
            extent: None,
            left_out: None,
            pinned: false,
            outer,
            keep,
            own: None,
        }
    }

    /// What the masks pushed inside the subtree let through of `bounds`,
    /// before clipping to the mask it is being painted under.
    pub(super) fn unmasked(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        match self.own {
            Some(own) => bounds.intersect(&own),
            None => bounds,
        }
    }

    /// Something drawn now covers `bounds`. What of it the masks pushed
    /// inside the subtree let through; empty: they hide it, wherever the
    /// subtree is copied.
    #[inline]
    pub(super) fn include(&mut self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        let reach = self.unmasked(bounds);
        if !reach.is_empty() {
            union(&mut self.extent, reach);
        }
        reach
    }

    /// A primitive drawn now (a border's strip with `strip`): `include`.
    pub(super) fn take_in(
        &mut self,
        primitive: &Primitive,
        strip: Option<Bounds<ScaledPixels>>,
    ) -> Bounds<ScaledPixels> {
        self.pinned |= match primitive {
            Primitive::Path(_) | Primitive::Surface(_) => true,
            Primitive::MonochromeSprite(sprite) => {
                is_pinned(sprite.animation, &sprite.transformation)
            }
            Primitive::SubpixelSprite(sprite) => {
                sprite.transformation != TransformationMatrix::unit()
            }
            _ => false,
        };
        let bounds = *primitive.bounds();
        self.include(strip.map_or(bounds, |strip| bounds.intersect(&strip)))
    }

    /// What the mask around the subtree hides of it, all of `reach`: kept
    /// (unshown) near it, so the drawing moved where it shows is whole, or
    /// left out past that.
    pub(super) fn keeps(&mut self, reach: Bounds<ScaledPixels>) -> bool {
        if reach.is_empty() {
            return false;
        }
        if reach.intersects(&self.keep) {
            return true;
        }
        union(&mut self.left_out, reach);
        false
    }

    /// Something of a drawing copied inside the subtree covers `bounds` here,
    /// under `mask`: that drawing's own record says how far it reaches.
    pub(super) fn take_in_copy(
        &mut self,
        bounds: Bounds<ScaledPixels>,
        mask: ContentMask<ScaledPixels>,
        pinned: bool,
    ) {
        let bounds = match mask == self.outer {
            true => bounds,
            false => bounds.intersect(&mask.bounds),
        };
        if !bounds.is_empty() {
            union(&mut self.extent, bounds);
        }
        self.pinned |= pinned;
    }
}

/// An animation moves its sprite about a center of its own.
pub(super) fn is_pinned(animation: SpriteAnimationId, matrix: &TransformationMatrix) -> bool {
    animation.is_animation() || *matrix != TransformationMatrix::unit()
}
