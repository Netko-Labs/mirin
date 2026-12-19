use super::{is_shape, make, CellPixels, Rect, Shape};

const CELL: CellPixels = CellPixels {
    width: 9,
    height: 11,
    light: 1,
};

/// The shape's pixels, a line a row, `#` where it is drawn.
fn picture(character: char, cell: CellPixels) -> Vec<String> {
    let Shape::Rects(rects) = make(character, cell) else {
        panic!("{character} is not made of rectangles");
    };
    (0..cell.height)
        .map(|y| {
            (0..cell.width)
                .map(|x| if covers(&rects, x, y) > 0 { '#' } else { '.' })
                .collect()
        })
        .collect()
}

fn covers(rects: &[Rect], x: i32, y: i32) -> usize {
    rects
        .iter()
        .filter(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
        .count()
}

#[test]
fn a_double_corner_turns_both_its_lines() {
    assert_eq!(
        picture('╔', CELL),
        [
            ".........",
            ".........",
            ".........",
            ".........",
            "...######",
            "...#.....",
            "...#.####",
            "...#.#...",
            "...#.#...",
            "...#.#...",
            "...#.#...",
        ]
    );
}

#[test]
fn a_double_crossing_stays_open() {
    let drawn = picture('╬', CELL);
    assert_eq!(drawn[4], "####.####");
    assert_eq!(drawn[5], ".........");
    assert_eq!(drawn[6], "####.####");
    assert_eq!(drawn[0], "...#.#...");
}

#[test]
fn a_single_meets_a_double_where_it_should() {
    // Off the side of a double: from its nearer line.
    let tee = picture('╟', CELL);
    assert_eq!(tee[5], "...#.####");
    assert_eq!(tee[0], "...#.#...");
    // Into a corner: to the farther line.
    let corner = picture('╒', CELL);
    assert_eq!(corner[3], ".........");
    assert_eq!(corner[4], "....#####");
    assert_eq!(corner[5], "....#....");
    assert_eq!(corner[6], "....#####");
    // Through it.
    assert_eq!(picture('╫', CELL)[5], "#########");
}

#[test]
fn heavy_and_light_share_their_middle() {
    let heavy = picture('╼', CELL);
    assert_eq!(heavy[5], "#########");
    assert_eq!(heavy[4], "....#####");
    assert_eq!(heavy[6], "....#####");
}

#[test]
fn an_arm_reaches_its_edge_and_only_its_edge() {
    // The same edges are open whatever the cell's size and the line's weight.
    for (width, height, light) in [(9, 11, 1), (16, 36, 2), (17, 35, 3), (8, 16, 1)] {
        let cell = CellPixels {
            width,
            height,
            light,
        };
        for code in 0x2500..=0x257fu32 {
            let character = char::from_u32(code).expect("a box-drawing character");
            let Some(rects) = super::arms::arms(character, width, height, light) else {
                continue;
            };
            let name = format!("{character} in {cell:?}");
            let digits = expected(character);
            let reaches = [
                rects.iter().any(|r| r.top == 0),
                rects.iter().any(|r| r.right == width),
                rects.iter().any(|r| r.bottom == height),
                rects.iter().any(|r| r.left == 0),
            ];
            assert_eq!(reaches, digits, "{name}");
            for r in &rects {
                assert!(r.left >= 0 && r.right <= width, "{name}: {r:?}");
                assert!(r.top >= 0 && r.bottom <= height, "{name}: {r:?}");
            }
        }
    }
}

/// Whether the character goes up, right, down and left, from its glyph's
/// family: every character of one shape beside each other in Unicode.
fn expected(character: char) -> [bool; 4] {
    let (up, right, down, left) = match character {
        '─' | '━' | '═' | '╼' | '╾' => (false, true, false, true),
        '│' | '┃' | '║' | '╽' | '╿' => (true, false, true, false),
        '┌'..='┏' | '╒'..='╔' => (false, true, true, false),
        '┐'..='┓' | '╕'..='╗' => (false, false, true, true),
        '└'..='┗' | '╘'..='╚' => (true, true, false, false),
        '┘'..='┛' | '╛'..='╝' => (true, false, false, true),
        '├'..='┣' | '╞'..='╠' => (true, true, true, false),
        '┤'..='┫' | '╡'..='╣' => (true, false, true, true),
        '┬'..='┳' | '╤'..='╦' => (false, true, true, true),
        '┴'..='┻' | '╧'..='╩' => (true, true, false, true),
        '┼'..='╋' | '╪'..='╬' => (true, true, true, true),
        '╴' | '╸' => (false, false, false, true),
        '╵' | '╹' => (true, false, false, false),
        '╶' | '╺' => (false, true, false, false),
        '╷' | '╻' => (false, false, true, false),
        other => panic!("{other} has no arms"),
    };
    [up, right, down, left]
}

#[test]
fn no_shape_covers_a_pixel_twice_or_leaves_its_cell() {
    for (width, height, light) in [(9, 11, 1), (16, 36, 2), (17, 35, 3), (5, 7, 1)] {
        let cell = CellPixels {
            width,
            height,
            light,
        };
        for code in 0x2500..=0x259fu32 {
            let character = char::from_u32(code).expect("a block character");
            assert!(is_shape(character));
            let Shape::Rects(rects) = make(character, cell) else {
                continue;
            };
            assert!(!rects.is_empty(), "{character} draws nothing in {cell:?}");
            for y in 0..height {
                for x in 0..width {
                    let times = covers(&rects, x, y);
                    assert!(times <= 1, "{character} covers {x},{y} {times} times");
                }
            }
            let inside =
                |r: &Rect| r.left >= 0 && r.top >= 0 && r.right <= width && r.bottom <= height;
            assert!(rects.iter().all(inside), "{character} leaves {cell:?}");
        }
    }
}

#[test]
fn blocks_are_eighths_and_quarters_that_meet() {
    let rects = |character| match make(character, CELL) {
        Shape::Rects(rects) => rects,
        other => panic!("{other:?}"),
    };
    assert_eq!(rects('█'), [Rect::new(0, 0, 9, 11)]);
    // The halves of an odd cell meet on one line, with no gap and no overlap.
    assert_eq!(rects('▀')[0].bottom, rects('▄')[0].top);
    assert_eq!(rects('▌')[0].right, rects('▐')[0].left);
    assert_eq!(rects('▁'), [Rect::new(0, 10, 9, 11)]);
    assert_eq!(rects('▏'), [Rect::new(0, 0, 1, 11)]);
    assert_eq!(rects('▚'), [Rect::new(0, 0, 5, 6), Rect::new(5, 6, 9, 11)]);
    assert_eq!(make('▒', CELL), Shape::Shade(0.5));
}
