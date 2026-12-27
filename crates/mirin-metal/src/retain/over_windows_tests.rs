//! `over_mixed_tests.rs` with two windows of one app, left for each other:
//! what one is drawn over with is its own.

use sumi::TestAppContext;

use super::over_mixed_tests::{any_turn, Doc, Flaw, Turn, Windows};
use super::over_tests::Random;
use crate::caret::blink::BLINK_TEST_LOCK;
use crate::pulse::REDUCE_TEST_LOCK;

fn env(name: &str, or: u64) -> u64 {
    std::env::var(name).map_or(or, |value| value.parse().expect("a number"))
}

fn run(seed: u64, steps: usize) {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let shared = TestAppContext::single();
    let mut apps = [(); 2].map(|()| {
        [
            shared.clone(),
            TestAppContext::single(),
            TestAppContext::single(),
        ]
    });
    let mut docs = [(); 2].map(|()| Doc::page(&mut random));
    let mut windows: Vec<Windows> = apps
        .iter_mut()
        .zip(&docs)
        .map(|(apps, doc)| {
            let page = doc.json(doc.root, true).to_string();
            let scale = [1.0, 1.25, 1.5, 2.0][random.below(4)];
            Windows::open(apps, &page, scale)
        })
        .collect();
    let mut at = 0;
    for step in 0..steps {
        let mut turns = Vec::new();
        if step == 0 || random.below(6) == 0 {
            let other = 1 - at;
            turns.extend([(at, Turn::Active(false)), (other, Turn::Active(true))]);
            at = other;
        }
        let turn = any_turn(&mut windows[at].kept, &mut docs[at], &mut random);
        if !matches!(turn, Turn::Active(_)) {
            turns.push((at, turn));
        }
        for (at, turn) in turns {
            if let Err(Flaw::New(flaw) | Flaw::Old(flaw)) = windows[at].take(&turn) {
                panic!("seed {seed}, step {step}, window {at}, after {turn:?}: {flaw}");
            }
        }
    }
    eprintln!(
        "SEED {seed}: {} and {} drawn over",
        windows[0].drawn_over(),
        windows[1].drawn_over()
    );
}

/// `MIRIN_MIXED_SEED`, `MIRIN_MIXED_RUNS` and `MIRIN_MIXED_STEPS` ask for
/// others.
#[sumi::test]
fn two_windows_are_each_drawn_over_with_their_own(_cx: &mut TestAppContext) {
    let _blink = BLINK_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _reduce = REDUCE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (first, runs) = (env("MIRIN_MIXED_SEED", 1), env("MIRIN_MIXED_RUNS", 2));
    for seed in first..first + runs {
        run(seed, env("MIRIN_MIXED_STEPS", 120) as usize);
    }
}
