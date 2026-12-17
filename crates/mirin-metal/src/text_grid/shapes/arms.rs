//! The box-drawing characters made of arms: lines from a cell's centre to
//! its edges, each light, heavy or double (U+2500 to U+257F, without the
//! dashes, the arcs and the diagonals).

use super::{centred, disjoint, Rect};

/// Each character's arms from U+2500, a digit each for up, right, down and
/// left: 0 none, 1 light, 2 heavy, 3 double. Read off the characters'
/// Unicode names ("DOWN LIGHT AND RIGHT HEAVY" is `0x0210`); 0 is a
/// character drawn otherwise.
#[rustfmt::skip]
const ARMS: [u16; 128] = [
    0x0101, 0x0202, 0x1010, 0x2020, 0x0000, 0x0000, 0x0000, 0x0000,
    0x0000, 0x0000, 0x0000, 0x0000, 0x0110, 0x0210, 0x0120, 0x0220,
    0x0011, 0x0012, 0x0021, 0x0022, 0x1100, 0x1200, 0x2100, 0x2200,
    0x1001, 0x1002, 0x2001, 0x2002, 0x1110, 0x1210, 0x2110, 0x1120,
    0x2120, 0x2210, 0x1220, 0x2220, 0x1011, 0x1012, 0x2011, 0x1021,
    0x2021, 0x2012, 0x1022, 0x2022, 0x0111, 0x0112, 0x0211, 0x0212,
    0x0121, 0x0122, 0x0221, 0x0222, 0x1101, 0x1102, 0x1201, 0x1202,
    0x2101, 0x2102, 0x2201, 0x2202, 0x1111, 0x1112, 0x1211, 0x1212,
    0x2111, 0x1121, 0x2121, 0x2112, 0x2211, 0x1122, 0x1221, 0x2212,
    0x1222, 0x2122, 0x2221, 0x2222, 0x0000, 0x0000, 0x0000, 0x0000,
    0x0303, 0x3030, 0x0310, 0x0130, 0x0330, 0x0013, 0x0031, 0x0033,
    0x1300, 0x3100, 0x3300, 0x1003, 0x3001, 0x3003, 0x1310, 0x3130,
    0x3330, 0x1013, 0x3031, 0x3033, 0x0313, 0x0131, 0x0333, 0x1303,
    0x3101, 0x3303, 0x1313, 0x3131, 0x3333, 0x0000, 0x0000, 0x0000,
    0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x1000, 0x0100, 0x0010,
    0x0002, 0x2000, 0x0200, 0x0020, 0x0201, 0x1020, 0x0102, 0x2010,
];

const DOUBLE: u16 = 3;

/// The line across the cell's centre an arm runs to, and through.
#[derive(Clone, Copy)]
enum Meets {
    /// The nearer line of a double.
    Near,
    /// A line this thick.
    Centre(i32),
    /// The farther line of a double, which it turns into.
    Far,
}

/// The shape of `character` in a `width` by `height` cell, its light lines
/// `light` thick; `None` for one not made of arms.
pub(super) fn arms(character: char, width: i32, height: i32, light: i32) -> Option<Vec<Rect>> {
    let index = (character as u32).checked_sub(0x2500)? as usize;
    let digits = *ARMS.get(index)?;
    if digits == 0 {
        return None;
    }
    let [up, right, down, left] = [12, 8, 4, 0].map(|shift| (digits >> shift) & 0xf);
    let mut rects = Vec::new();
    for (arm, opposite, is_first) in [(up, down, true), (down, up, false)] {
        for ((left, right), meets) in strokes(arm, opposite, [left, right], width, light) {
            let (top, bottom) = run(meets, is_first, height, light);
            rects.push(Rect::new(left, top, right, bottom));
        }
    }
    for (arm, opposite, is_first) in [(left, right, true), (right, left, false)] {
        for ((top, bottom), meets) in strokes(arm, opposite, [up, down], height, light) {
            let (left, right) = run(meets, is_first, width, light);
            rects.push(Rect::new(left, top, right, bottom));
        }
    }
    Some(disjoint(&rects))
}

/// An arm's lines: where each is across the arm, and what it runs to. `sides`
/// are the arms across it, the one towards its first line first.
fn strokes(
    arm: u16,
    opposite: u16,
    sides: [u16; 2],
    across: i32,
    light: i32,
) -> Vec<((i32, i32), Meets)> {
    let [first, second] = sides;
    if arm == 0 {
        return Vec::new();
    }
    if arm == DOUBLE {
        let (start, _) = centred(across, light);
        return vec![
            (
                (start - light, start),
                of_a_double(first, second, opposite, light),
            ),
            (
                (start + light, start + 2 * light),
                of_a_double(second, first, opposite, light),
            ),
        ];
    }
    let meets = match (first == DOUBLE, second == DOUBLE) {
        (false, false) => Meets::Centre(thickness(first.max(second), light)),
        _ if opposite > 0 => Meets::Centre(light),
        (true, true) => Meets::Near,
        _ => Meets::Far,
    };
    vec![(centred(across, thickness(arm, light)), meets)]
}

/// What one line of a double runs to: `beside` is the arm on its side,
/// `beyond` the one on the other.
fn of_a_double(beside: u16, beyond: u16, opposite: u16, light: i32) -> Meets {
    match (beside, beyond) {
        (DOUBLE, _) => Meets::Near,
        (0, DOUBLE) if opposite == 0 => Meets::Far,
        (0, _) if opposite > 0 => Meets::Centre(light),
        (0, beyond) => Meets::Centre(thickness(beyond, light)),
        (beside, _) => Meets::Centre(thickness(beside, light)),
    }
}

/// From where to where an arm is drawn along a cell `length` long: from its
/// edge (the cell's start for the first arm, its end for the other) through
/// the line it meets.
fn run(meets: Meets, is_first: bool, length: i32, light: i32) -> (i32, i32) {
    let (start, _) = centred(length, light);
    let (before, after) = ((start - light, start), (start + light, start + 2 * light));
    let line = match (meets, is_first) {
        (Meets::Centre(thick), _) => centred(length, thick),
        (Meets::Near, true) | (Meets::Far, false) => before,
        (Meets::Near, false) | (Meets::Far, true) => after,
    };
    if is_first {
        (0, line.1)
    } else {
        (line.0, length)
    }
}

/// A light or heavy line's thickness. Heavy is two pixels more, so both are
/// centred on the same pixels and meet flush; no line is as a light one.
fn thickness(weight: u16, light: i32) -> i32 {
    if weight == 2 {
        light + 2
    } else {
        light
    }
}
