//! mirin: what changed, as a frame's damage.

use super::{Damage, Drawn, Extent};

/// Every how many changed primitives it is looked at whether what they are
/// clipped to has changed as a whole.
const MANY: usize = 32;

/// Changed primitives, added to a frame's damage.
///
/// Where most of what a run of them is clipped to has changed (a list that
/// scrolled), all of it is taken as damaged and where each one is no longer
/// asked.
pub(super) struct Changed<'a> {
    damage: &'a mut Damage,
    count: usize,
    filled: Option<Extent>,
}

impl<'a> Changed<'a> {
    pub(super) fn new(damage: &'a mut Damage) -> Self {
        Self {
            damage,
            count: 0,
            filled: None,
        }
    }

    #[inline]
    pub(super) fn add(&mut self, drawn: &impl Drawn) {
        let within = drawn.within();
        if self.filled == Some(within) {
            return;
        }
        self.damage.add_drawn(drawn);
        self.count += 1;
        if self.count.is_multiple_of(MANY) && self.damage.fills(within) {
            self.filled = Some(within);
        }
    }
}

impl Damage {
    /// Whether it is most of `extent`, which it then takes in whole.
    fn fills(&mut self, extent: Extent) -> bool {
        let is_most = match self {
            Self::Whole => true,
            Self::Within(damaged) => {
                extent.shows() && damaged.intersection(extent).area() > 0.75 * extent.area()
            }
            Self::Nothing => false,
        };
        if is_most {
            self.add(Self::Within(extent));
        }
        is_most
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi::{Bounds, ContentMask, Quad, ScaledPixels, point, size};

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(x.into(), y.into()),
            size: size(width.into(), height.into()),
        }
    }

    fn rows(clip: Bounds<ScaledPixels>, step: f32) -> Vec<Quad> {
        (0..200)
            .map(|row| Quad {
                bounds: bounds(0.0, row as f32 * step, 80.0, step),
                content_mask: ContentMask { bounds: clip },
                ..Default::default()
            })
            .collect()
    }

    fn damage(quads: &[&[Quad]]) -> Damage {
        let mut damage = Damage::Nothing;
        let mut changed = Changed::new(&mut damage);
        for quad in quads.iter().copied().flatten() {
            changed.add(quad);
        }
        damage
    }

    /// A list scrolled in its clip, and more changed under another clip
    /// after it: nothing that changed is left out.
    #[test]
    fn a_clip_mostly_changed_is_damaged_whole_and_no_other() {
        let clip = bounds(0.0, 0.0, 100.0, 1000.0);
        let list = rows(clip, 6.0);
        assert_eq!(damage(&[&list]), Damage::Within(Extent::of(&clip)));

        let mut beside = rows(bounds(0.0, 0.0, 400.0, 1200.0), 1.0);
        beside.truncate(3);
        beside[2].bounds = bounds(300.0, 1100.0, 10.0, 10.0);
        let all = Extent::of(&bounds(0.0, 0.0, 310.0, 1110.0));
        assert_eq!(damage(&[&list, &beside]), Damage::Within(all));
    }

    #[test]
    fn many_changes_in_a_corner_of_a_clip_damage_the_corner() {
        let few = rows(bounds(0.0, 0.0, 400.0, 1000.0), 1.0);
        let corner = Extent::of(&bounds(0.0, 0.0, 80.0, 200.0));
        assert_eq!(damage(&[&few]), Damage::Within(corner));
    }
}
