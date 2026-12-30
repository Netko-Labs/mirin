use super::*;

fn over_one(below: u32, above: u32) -> u32 {
    let keeps = 255 - (above >> 24);
    let below = below.to_le_bytes();
    let mut bytes = below.iter().zip(above.to_le_bytes()).map(|(below, above)| {
        let kept = (f64::from(*below) * f64::from(keeps) / 255.0).round();
        above.wrapping_add(kept as u8)
    });
    u32::from_le_bytes(std::array::from_fn(|_| bytes.next().expect("four bytes")))
}

fn some(seed: u32, count: usize) -> Vec<u32> {
    let pixel = |at: u32| {
        let mixed = (at + seed).wrapping_mul(0x9e37_79b9);
        let alpha = (mixed >> 8) & 0xff;
        let part = |shift: u32| (mixed >> shift & 0xff) * alpha / 255;
        alpha << 24 | part(0) << 16 | part(5) << 8 | part(13)
    };
    (0..count as u32).map(pixel).collect()
}

/// Every length, so blocks and what is left of them, on both builds.
#[test]
fn both_builds_blend_as_the_formula_says() {
    for rows in [Rows::new(), Rows::baseline()] {
        for count in 0..40 {
            let (below, above) = (some(7, count), some(99, count));
            let mut row = below.clone();
            rows.over(&mut row, &above);
            let expected = below.iter().zip(&above).map(|(b, a)| over_one(*b, *a));
            assert_eq!(row, expected.collect::<Vec<_>>());

            let mut row = below.clone();
            rows.tint(&mut row, 0x8040_2010);
            let expected = below.iter().map(|below| over_one(*below, 0x8040_2010));
            assert_eq!(row, expected.collect::<Vec<_>>());

            let coverage: Vec<u8> = (0..count).map(|at| (at * 37 % 256) as u8).collect();
            let mut row = below.clone();
            rows.stencil(&mut row, &coverage, 0x0010_80ff);
            for ((pixel, below), covered) in row.iter().zip(&below).zip(&coverage) {
                for (at, color) in [0xff_u32, 0x80, 0x10, 0xff].into_iter().enumerate() {
                    let below = u32::from(below.to_le_bytes()[at]);
                    let covered = u32::from(*covered);
                    let sum = (color * covered + below * (255 - covered)) as f64;
                    assert_eq!(f64::from(pixel.to_le_bytes()[at]), (sum / 255.0).round());
                }
            }
        }
    }
}

#[test]
fn moving_within_a_canvas_is_copying_from_a_picture_of_it() {
    for by in [(0, 3), (0, -3), (2, 0), (-2, 0), (3, -2)] {
        let mut memory = some(1, 12 * 10);
        let before = memory.clone();
        let mut expected = memory.clone();
        let rect = Rect::new(2, 1, 9, 9);
        let moved = rect.intersection(Rect::new(0, 0, 10, 10).moved(by));
        for y in moved.top..moved.bottom {
            for x in moved.left..moved.right {
                let from = (y - by.1) as usize * 12 + (x - by.0) as usize;
                expected[y as usize * 12 + x as usize] = before[from];
            }
        }
        Canvas::new(&mut memory, 12, 10, 10).shift(rect, by);
        assert_eq!(memory, expected, "{by:?}");
    }
}

#[test]
fn a_copy_takes_only_its_rectangle() {
    let from = some(3, 12 * 10);
    let mut memory = some(4, 12 * 10);
    let before = memory.clone();
    Canvas::new(&mut memory, 12, 10, 10).copy_from(&from, Rect::new(2, 3, 20, 5));
    for (at, pixel) in memory.iter().enumerate() {
        let (x, y) = ((at % 12) as i32, (at / 12) as i32);
        let is_copied = (2..10).contains(&x) && (3..5).contains(&y);
        assert_eq!(*pixel, if is_copied { from[at] } else { before[at] });
    }
}
