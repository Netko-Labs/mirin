//! Rows a virtual list no longer renders and renders again: their drawings
//! are kept a while (`forks/sumi`, `elements/retained/aside.rs`).

use super::*;

/// The rows rendered at each frame: down the list and back.
const RENDERED: &[(usize, usize)] = &[(0, 6), (1, 7), (3, 9), (6, 12), (3, 9), (1, 7), (0, 6)];

/// What happens to the rows between the way down and the way back.
type Meanwhile = fn(&mut Opened);

fn run(
    cx: &mut TestAppContext,
    cells: usize,
    retain: bool,
    meanwhile: Meanwhile,
) -> (Vec<Vec<String>>, [(usize, usize); 2]) {
    let mut opened = open(cx, scrolled(12, cells), retain);
    let mut frames = Vec::new();
    let mut builds = [(0, 0); 2];
    for (index, (first, end)) in RENDERED.iter().enumerate() {
        if index == 4 {
            meanwhile(&mut opened);
            builds[0] = opened.scene.borrow().builds.get();
        }
        opened.scene.borrow_mut().rendered = *first..*end;
        draw(opened.cx);
        frames.push(drawn(opened.cx));
    }
    builds[1] = opened.scene.borrow().builds.get();
    (frames, builds)
}

fn there_and_back(
    cx: &mut TestAppContext,
    cells: usize,
    meanwhile: Meanwhile,
) -> [(usize, usize); 2] {
    let (kept, builds) = run(cx, cells, true, meanwhile);
    let (whole, _) = run(cx, cells, false, meanwhile);
    for (index, (kept, whole)) in kept.iter().zip(&whole).enumerate() {
        assert_same(kept, whole, &format!("frame {index}, {cells} cells"));
    }
    builds
}

#[sumi::test]
fn rows_rendered_again_are_not_built_again(cx: &mut TestAppContext) {
    let [before, after] = there_and_back(cx, 0, |_| {});
    assert_eq!(before, after);
    there_and_back(cx, 3, |_| {});
}

#[sumi::test]
fn rows_that_changed_while_they_were_away_are_drawn_as_they_are(cx: &mut TestAppContext) {
    let [before, after] = there_and_back(cx, 0, |opened| {
        for row in &mut opened.scene.borrow_mut().rows[..3] {
            row.color = 0x123456;
            row.version += 1;
        }
    });
    assert_eq!(after.0 - before.0, 3);
}

#[sumi::test]
fn rows_notified_while_they_were_away_are_built_again(cx: &mut TestAppContext) {
    let [before, after] = there_and_back(cx, 0, |opened| {
        let away = opened.markers[..2].to_vec();
        opened.cx.update(|_, cx| {
            for marker in &away {
                cx.notify(marker.entity_id());
            }
        });
    });
    assert_eq!(after.0 - before.0, 2);
}

#[sumi::test]
fn a_cell_notified_while_its_row_was_away_is_built_again(cx: &mut TestAppContext) {
    let [before, after] = there_and_back(cx, 3, |opened| {
        opened.scene.borrow().tint.set(0x003300);
        let away = opened.cell_markers.clone();
        opened.cx.update(|_, cx| {
            for marker in &away {
                cx.notify(marker.entity_id());
            }
        });
    });
    assert!(after.1 > before.1);
}

#[sumi::test]
fn rows_away_while_the_text_around_them_changed_are_laid_out_again(cx: &mut TestAppContext) {
    let [before, after] = there_and_back(cx, 0, |opened| {
        opened.scene.borrow_mut().text = Some((9.0, 12.0));
    });
    assert!(after.0 > before.0);
}
