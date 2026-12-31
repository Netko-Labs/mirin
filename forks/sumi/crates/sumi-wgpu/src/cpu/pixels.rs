//! mirin: rows of pixels, `0xAARRGGBB` with the colour times its alpha, as
//! `wl_shm` has them.
//!
//! Each loop is written once, over fixed blocks the compiler turns into
//! vectors, and built twice on x86-64: for AVX2, taken when the processor has
//! it, and for the target's baseline (SSE2 there, NEON on ARM).

use super::region::Rect;

/// Pixels in one block of a loop.
const BLOCK: usize = 8;

/// The memory a window is painted into.
pub struct Canvas<'a> {
    pixels: &'a mut [u32],
    stride: usize,
    width: i32,
    height: i32,
}

impl<'a> Canvas<'a> {
    /// `stride` pixels from one row to the next.
    pub fn new(pixels: &'a mut [u32], stride: usize, width: u32, height: u32) -> Self {
        assert!(width as usize <= stride && stride * height as usize <= pixels.len());
        Self {
            pixels,
            stride,
            width: width as i32,
            height: height as i32,
        }
    }

    /// All its pixels.
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// The pixels from `left` to `right` in row `y`.
    #[inline]
    pub(super) fn row(&mut self, y: i32, left: i32, right: i32) -> &mut [u32] {
        let start = y as usize * self.stride;
        &mut self.pixels[start + left as usize..start + right as usize]
    }

    /// Takes `rect` from `from`, a canvas as large as this one.
    pub fn copy_from(&mut self, from: &[u32], rect: Rect) {
        let rect = rect.intersection(self.bounds());
        for y in rect.top..rect.bottom {
            let start = y as usize * self.stride + rect.left as usize;
            let from = &from[start..start + rect.width() as usize];
            self.row(y, rect.left, rect.right).copy_from_slice(from);
        }
    }

    /// Copies into `rect` what `from`, a canvas as large, has `by` rows
    /// higher.
    pub(super) fn copy_moved_from(&mut self, from: &[u32], rect: Rect, by: i32) {
        let rect = rect
            .intersection(self.bounds())
            .intersection(self.bounds().moved((0, by)));
        for y in rect.top..rect.bottom {
            let start = (y - by) as usize * self.stride + rect.left as usize;
            let from = &from[start..start + rect.width() as usize];
            self.row(y, rect.left, rect.right).copy_from_slice(from);
        }
    }

    /// Moves what is in `rect` moved back by `by` into `rect`.
    pub fn shift(&mut self, rect: Rect, by: (i32, i32)) {
        let rect = rect.intersection(self.bounds());
        let rect = rect.intersection(self.bounds().moved(by));
        if rect.is_empty() {
            return;
        }
        let width = rect.width() as usize;
        let mut copy = |y: i32| {
            let from = (y - by.1) as usize * self.stride + (rect.left - by.0) as usize;
            let to = y as usize * self.stride + rect.left as usize;
            self.pixels.copy_within(from..from + width, to);
        };
        if by.1 > 0 {
            (rect.top..rect.bottom).rev().for_each(&mut copy);
        } else {
            (rect.top..rect.bottom).for_each(&mut copy);
        }
    }
}

type Block = [u8; BLOCK * 4];

/// `value / 255`, rounded, for what two bytes multiplied can be.
#[inline(always)]
fn by_255(value: u16) -> u8 {
    let value = value + 128;
    ((value + (value >> 8)) >> 8) as u8
}

#[inline(always)]
fn block(pixels: &[u32]) -> Block {
    let mut bytes = [0; BLOCK * 4];
    for (bytes, pixel) in bytes.chunks_exact_mut(4).zip(pixels) {
        bytes.copy_from_slice(&pixel.to_le_bytes());
    }
    bytes
}

#[inline(always)]
fn put(pixels: &mut [u32], bytes: Block) {
    for (pixel, bytes) in pixels.iter_mut().zip(bytes.chunks_exact(4)) {
        *pixel = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }
}

/// Each pixel's alpha at its four bytes.
#[inline(always)]
fn alphas(of: [u32; BLOCK]) -> Block {
    block(&of.map(|alpha| alpha * 0x0101_0101))
}

/// Runs `body` on whole blocks of `row`, the last one past its end through a copy.
#[inline(always)]
fn in_blocks(row: &mut [u32], mut body: impl FnMut(&mut [u32; BLOCK], usize)) {
    let (blocks, rest) = row.as_chunks_mut::<BLOCK>();
    let count = blocks.len();
    for (at, block) in blocks.iter_mut().enumerate() {
        body(block, at * BLOCK);
    }
    if !rest.is_empty() {
        let mut last = [0; BLOCK];
        last[..rest.len()].copy_from_slice(rest);
        body(&mut last, count * BLOCK);
        rest.copy_from_slice(&last[..rest.len()]);
    }
}

#[inline(always)]
fn fill_body(row: &mut [u32], color: u32) {
    row.fill(color);
}

#[inline(always)]
fn tint_body(row: &mut [u32], color: u32) {
    let color_bytes = block(&[color; BLOCK]);
    let keeps = u16::from(255 - (color >> 24) as u8);
    in_blocks(row, |pixels, _| {
        let mut bytes = block(pixels);
        for (byte, color) in bytes.iter_mut().zip(color_bytes) {
            *byte = color.wrapping_add(by_255(u16::from(*byte) * keeps));
        }
        put(pixels, bytes);
    });
}

#[inline(always)]
fn over_body(row: &mut [u32], above: &[u32]) {
    in_blocks(row, |pixels, at| {
        let mut colors = [0; BLOCK];
        match above.get(at..at + BLOCK) {
            Some(whole) => colors.copy_from_slice(whole),
            None => colors[..above.len() - at].copy_from_slice(&above[at..]),
        }
        let keeps = alphas(colors.map(|color| 255 - (color >> 24)));
        let colors = block(&colors);
        let mut bytes = block(pixels);
        for ((byte, color), keep) in bytes.iter_mut().zip(colors).zip(keeps) {
            *byte = color.wrapping_add(by_255(u16::from(*byte) * u16::from(keep)));
        }
        put(pixels, bytes);
    });
}

#[inline(always)]
fn stencil_body(row: &mut [u32], coverage: &[u8], color: u32) {
    let color = block(&[color | 0xff00_0000; BLOCK]);
    in_blocks(row, |pixels, at| {
        let mut covered = [0; BLOCK];
        match coverage.get(at..at + BLOCK) {
            Some(whole) => covered.copy_from_slice(whole),
            None => covered[..coverage.len() - at].copy_from_slice(&coverage[at..]),
        }
        if u64::from_le_bytes(covered) == 0 {
            return;
        }
        let covered = alphas(covered.map(u32::from));
        let mut bytes = block(pixels);
        for ((byte, color), covered) in bytes.iter_mut().zip(color).zip(covered) {
            let covered = u16::from(covered);
            *byte = by_255(u16::from(color) * covered + u16::from(*byte) * (255 - covered));
        }
        put(pixels, bytes);
    });
}

macro_rules! rows {
    ($($(#[$about:meta])* $name:ident($($arg:ident: $type:ty),*) = $body:ident;)*) => {
        /// The loops, as built for this processor.
        #[derive(Clone, Copy)]
        pub(super) struct Rows {
            $($name: unsafe fn(&mut [u32], $($type),*),)*
        }

        #[cfg(target_arch = "x86_64")]
        mod avx2 {
            $(#[target_feature(enable = "avx2,bmi1,bmi2")]
            pub(super) fn $name(row: &mut [u32], $($arg: $type),*) {
                super::$body(row, $($arg),*);
            })*
        }

        mod baseline {
            $(pub(super) fn $name(row: &mut [u32], $($arg: $type),*) {
                super::$body(row, $($arg),*);
            })*
        }

        impl Rows {
            pub(super) fn new() -> Self {
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2")
                    && is_x86_feature_detected!("bmi1")
                    && is_x86_feature_detected!("bmi2")
                {
                    return Self { $($name: avx2::$name,)* };
                }
                Self::baseline()
            }

            pub(super) fn baseline() -> Self {
                Self { $($name: baseline::$name,)* }
            }

            $($(#[$about])*
            #[inline]
            pub(super) fn $name(&self, row: &mut [u32], $($arg: $type),*) {
                // SAFETY: `new` takes the AVX2 loops only where the processor has it.
                unsafe { (self.$name)(row, $($arg),*) }
            })*
        }
    };
}

rows! {
    /// All of it `color`.
    fill(color: u32) = fill_body;
    /// One colour over it.
    tint(color: u32) = tint_body;
    /// As many pixels over it.
    over(above: &[u32]) = over_body;
    /// An opaque colour over it, as far as each pixel is covered.
    stencil(coverage: &[u8], color: u32) = stencil_body;
}

impl Rows {
    /// One colour over a row, whatever its alpha.
    #[inline]
    pub(super) fn paint(&self, row: &mut [u32], color: u32) {
        match color >> 24 {
            0 if color == 0 => {}
            255 => self.fill(row, color),
            _ => self.tint(row, color),
        }
    }
}

#[cfg(test)]
mod tests;
