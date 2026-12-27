//! mirin: what is drawn anew goes into the frame's sheet (`sheet.rs`), for
//! later frames to copy, and into the lists the renderer reads. Upstream's
//! `insert_primitive` and its layers, but for two things. While a retained
//! subtree is drawn, what the mask around it hides is kept near it, unshown.
//! And there a primitive gets its draw order by how far it may show wherever
//! the subtree is copied, not by what shows of it here, so its order is right
//! in every copy.

use super::{
    AtlasTile, Bounds, ContentMask, Hsla, MonochromeSprite, Primitive, PrimitiveKind, Quad,
    ScaledPixels, Scene, SpriteAnimation, SpriteAnimationId,
    sheet::{GridGlyph, NONE, Run, Under},
};

/// What a layer open now holds, but for its primitives (`Scene::pending`).
pub(super) struct Layer {
    bounds: Option<Bounds<ScaledPixels>>,
    max_kind: PrimitiveKind,
    max_shared_kind: PrimitiveKind,
}

impl Layer {
    fn include(&mut self, reach: Bounds<ScaledPixels>, kind: PrimitiveKind) {
        self.bounds = Some(match self.bounds {
            Some(bounds) => bounds.union(&reach),
            None => reach,
        });
        self.max_kind = self.max_kind.max(kind);
        self.max_shared_kind = self.max_shared_kind.min(kind.max_shared_kind());
    }
}

/// A primitive of an open layer: it gets its draw order when the outermost
/// closes.
pub(super) enum Pending {
    Primitive {
        primitive: Primitive,
        under: Under,
        shows: bool,
    },
    Run(Run),
}

#[expect(missing_docs)]
impl Scene {
    pub fn insert_primitive(&mut self, primitive: impl Into<Primitive>) {
        self.insert_op(primitive.into(), None, None);
    }

    /// One strip of a quad drawn in strips (`Window::insert_quad`: a border's
    /// four, and the interior they surround): `quad` under the mask it is
    /// drawn under, clipped to `strip`. The strip is kept with it, so a
    /// retained subtree's drawing copied elsewhere clips it there as drawing
    /// it there would, and while one is drawn anew a strip that mask hides is
    /// kept near it (unshown) as any primitive is.
    pub(crate) fn insert_strip(&mut self, quad: Quad, strip: Bounds<ScaledPixels>) {
        let content_mask = ContentMask {
            bounds: quad.content_mask.bounds.intersect(&strip),
        };
        self.insert_op(
            Primitive::Quad(Quad {
                content_mask,
                ..quad
            }),
            Some(strip),
            None,
        );
    }

    /// Inserts a sprite that [`Self::advance_animations`] keeps moving. The
    /// sprite's color is taken as its color before the animation's alpha.
    pub(crate) fn insert_animated_sprite(
        &mut self,
        mut sprite: MonochromeSprite,
        mut animation: SpriteAnimation,
    ) {
        animation.base_color = sprite.color;
        animation.base_transformation = sprite.transformation;
        // In a sheet the id only says that there is one: which, the sprite's
        // operation does. Ids are places in a scene's list.
        sprite.animation = SpriteAnimationId(0);
        self.insert_op(sprite.into(), None, Some(animation));
    }

    fn insert_op(
        &mut self,
        mut primitive: Primitive,
        strip: Option<Bounds<ScaledPixels>>,
        animation: Option<SpriteAnimation>,
    ) {
        let shown = primitive.clipped_bounds();
        let shows = !shown.is_empty();
        let mut reach = shown;
        if let Some(recording) = &mut self.reach {
            let own = recording.take_in(&primitive, strip);
            if !shows && !recording.keeps(own) {
                return;
            }
            // A transformed sprite shows where its bounds are not.
            reach = own.join(&shown);
        } else if !shows {
            return;
        }
        let op = self.next_op();
        if let Some(animation) = animation {
            self.fresh.animations.push((op, animation));
        }
        let strip = strip.map_or(NONE, |strip| {
            self.fresh.strips.push(strip);
            self.fresh.strips.len() as u32 - 1
        });
        let under = Under {
            op,
            mask: self.mask_id,
            strip,
            reach,
        };
        let kind = primitive.kind();
        if let Some(&layer) = self.layer_stack.last() {
            self.layers[layer].include(reach, kind);
            self.pending.push((
                layer as u32,
                Pending::Primitive {
                    primitive,
                    under,
                    shows,
                },
            ));
        } else {
            let order = self
                .primitive_bounds
                .insert(reach, kind, kind.max_shared_kind());
            primitive.set_order(order);
            self.write_primitive(primitive, under, shows);
        }
    }

    pub(super) fn next_op(&mut self) -> u32 {
        self.fresh.ops += 1;
        self.len += 1;
        self.fresh.ops - 1
    }

    /// Writes a primitive that has its draw order.
    fn write_primitive(&mut self, primitive: Primitive, under: Under, shows: bool) {
        if shows {
            match &primitive {
                Primitive::Shadow(shadow) => self.shadows.push(*shadow),
                Primitive::Quad(quad) => self.quads.push(*quad),
                Primitive::Path(path) => self.paths.push(path.clone()),
                Primitive::Underline(underline) => self.underlines.push(*underline),
                Primitive::MonochromeSprite(sprite) => {
                    let mut sprite = *sprite;
                    if let Some(animation) = self.fresh.animation(&sprite, under.op) {
                        sprite.animation = SpriteAnimationId(self.animations.len() as u32);
                        self.animations.push(*animation);
                    }
                    self.monochrome_sprites.push(sprite);
                }
                Primitive::SubpixelSprite(sprite) => self.subpixel_sprites.push(*sprite),
                Primitive::PolychromeSprite(sprite) => self.polychrome_sprites.push(*sprite),
                Primitive::Surface(surface) => self.surfaces.push(surface.clone()),
            }
        }
        self.fresh.push(primitive, under);
    }

    fn write_run(&mut self, run: Run) {
        let output = &mut self.monochrome_sprites;
        let by = Default::default();
        run.write(&self.fresh, by, run.clip, run.order, false, output);
        self.fresh.runs.push(run);
    }

    /// A glyph's sprite. Those of a layer drawn one after another under one
    /// mask make one operation.
    pub(crate) fn insert_glyph(
        &mut self,
        bounds: Bounds<ScaledPixels>,
        clip: ContentMask<ScaledPixels>,
        tile: AtlasTile,
        color: Hsla,
        variant: u8,
    ) {
        let shown = bounds.intersect(&clip.bounds);
        let shows = !shown.is_empty();
        let mut reach = shown;
        if let Some(recording) = &mut self.reach {
            let own = recording.include(bounds);
            if !shows && !recording.keeps(own) {
                return;
            }
            reach = own.join(&shown);
        } else if !shows {
            return;
        }
        let at = self.fresh.glyphs.len() as u32;
        let glyph = GridGlyph {
            bounds,
            tile,
            color,
            variant,
        };
        self.fresh.glyphs.push(glyph.sprite());
        let kind = PrimitiveKind::MonochromeSprite;
        let layer = self.layer_stack.last().copied();
        if let Some(layer) = layer {
            self.layers[layer].include(reach, kind);
            if let Some((in_layer, Pending::Run(run))) = self.pending.last_mut()
                && *in_layer as usize == layer
                && run.under.mask == self.mask_id
                && run.under.op + 1 == self.fresh.ops
                && run.clip == clip
            {
                run.under.reach = run.under.reach.union(&reach);
                run.full = run.full.union(&bounds);
                run.glyphs.end = at + 1;
                return;
            }
        }
        let run = Run {
            under: Under {
                op: self.next_op(),
                mask: self.mask_id,
                strip: NONE,
                reach,
            },
            order: 0,
            clip,
            full: bounds,
            glyphs: at..at + 1,
            sprite: NONE,
        };
        if let Some(layer) = layer {
            self.pending.push((layer as u32, Pending::Run(run)));
        } else {
            let order = self
                .primitive_bounds
                .insert(reach, kind, kind.max_shared_kind());
            self.write_run(Run { order, ..run });
        }
    }

    /// The glyphs of a grid's row, in its layer: one operation when each
    /// shows and no mask inside the retained subtree being drawn cuts one.
    pub(crate) fn insert_grid_glyphs(
        &mut self,
        clip: ContentMask<ScaledPixels>,
        glyphs: Vec<GridGlyph>,
    ) {
        let bounds = |glyph: &GridGlyph| glyph.bounds;
        let Some(full) = glyphs.iter().map(bounds).reduce(|a, b| a.union(&b)) else {
            return;
        };
        let own = self.reach.as_ref().and_then(|recording| recording.own);
        let shows = |glyph: &GridGlyph| !glyph.bounds.intersect(&clip.bounds).is_empty();
        let layer = self.layer_stack.last().copied();
        let Some(layer) = layer.filter(|_| {
            own.is_none_or(|own| own.intersect(&full) == full) && glyphs.iter().all(shows)
        }) else {
            for glyph in glyphs {
                self.insert_glyph(glyph.bounds, clip, glyph.tile, glyph.color, glyph.variant);
            }
            return;
        };
        let reach = match &mut self.reach {
            Some(recording) => recording.include(full),
            None => full.intersect(&clip.bounds),
        };
        self.layers[layer].include(reach, PrimitiveKind::MonochromeSprite);
        let start = self.fresh.glyphs.len() as u32;
        let sprites = glyphs.into_iter().map(GridGlyph::sprite);
        self.fresh.glyphs.extend(sprites);
        let run = Run {
            under: Under {
                op: self.next_op(),
                mask: self.mask_id,
                strip: NONE,
                reach,
            },
            order: 0,
            clip,
            full,
            glyphs: start..self.fresh.glyphs.len() as u32,
            sprite: NONE,
        };
        self.pending.push((layer as u32, Pending::Run(run)));
    }

    pub fn push_layer(&mut self) {
        self.layer_stack.push(self.layers.len());
        self.layers.push(Layer {
            bounds: None,
            max_kind: PrimitiveKind::Shadow,
            max_shared_kind: PrimitiveKind::Surface,
        });
    }

    pub fn pop_layer(&mut self) {
        self.layer_stack.pop();
        if !self.layer_stack.is_empty() {
            return;
        }
        // Layer by layer, as they opened: what a layer paints after a nested
        // one still goes below that one.
        let mut pending = std::mem::take(&mut self.pending);
        let mut layers = std::mem::take(&mut self.layers);
        if layers.len() > 1 {
            pending.sort_by_key(|(layer, _)| *layer);
        }
        let mut orders = layers.drain(..).map(|layer| {
            let bounds = layer.bounds?;
            let tree = &mut self.primitive_bounds;
            Some(tree.insert(bounds, layer.max_kind, layer.max_shared_kind))
        });
        // An open layer rarely holds another: no list for one order.
        let first = orders.next().flatten();
        let nested: Vec<_> = orders.collect();
        for (layer, pending) in pending.drain(..) {
            let order = match layer {
                0 => first,
                layer => nested[layer as usize - 1],
            };
            let order = order.unwrap_or_default();
            match pending {
                Pending::Primitive {
                    mut primitive,
                    under,
                    shows,
                } => {
                    primitive.set_order(order);
                    // A layered caret first reaches its batch here.
                    if let Some(fade) = &mut self.caret
                        && fade.operation == under.op
                    {
                        fade.quad = Some(self.quads.len());
                    }
                    self.write_primitive(primitive, under, shows);
                }
                Pending::Run(run) => self.write_run(Run { order, ..run }),
            }
        }
        self.pending = pending;
        self.layers = layers;
    }
}
