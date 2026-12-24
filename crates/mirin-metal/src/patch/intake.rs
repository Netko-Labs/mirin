//! What a screen that comes and goes whole costs before a frame: reading its
//! line, applying it, and freeing the one it took the place of.
//! `cargo test --locked --release --lib patch::intake -- --ignored --nocapture`,
//! with `MIRIN_METAL_LINES=<file>` for lines a driver wrote to a host (`tee`).

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::{mpsc, Arc};
use std::time::Instant;

use super::{parse_patch, Applied, Document, PatchOp};
use crate::tree::{parse_tree, NodeSpec};

/// Writes nodes as the drivers do: the type first, the id among the props.
struct Screen {
    json: String,
    next: usize,
}

impl Screen {
    fn new(first: usize) -> Self {
        Self {
            json: String::new(),
            next: first,
        }
    }

    fn view(&mut self, head: &str, tail: &str, children: impl FnOnce(&mut Self)) {
        let id = self.next;
        self.next += 1;
        write!(
            self.json,
            r#"{{"type":"view","props":{{{head}"id":"{id}"{tail}}},"children":["#
        )
        .unwrap();
        children(self);
        if self.json.ends_with(',') {
            self.json.pop();
        }
        self.json.push_str("]},");
    }

    fn text(&mut self, size: &str, color: &str, words: &str) {
        let id = self.next;
        self.next += 1;
        write!(
            self.json,
            r##"{{"type":"text","props":{{"size":{size},"id":"{id}","color":"{color}"}},"children":["{words}"]}},"##
        )
        .unwrap();
    }

    fn done(mut self) -> String {
        self.json.pop();
        self.json
    }
}

/// A wall of cards, five nodes each, in rows of 25.
pub(super) fn wall(first: usize, cards: usize) -> String {
    let mut screen = Screen::new(first);
    screen.view(r#""flex":1,"gap":2,"scroll":true,"#, "", |wall| {
        for row in 0..cards.div_ceil(25) {
            wall.view(r#""direction":"row","gap":2,"#, "", |line| {
                for card in row * 25..cards.min(row * 25 + 25) {
                    line.view(
                        r##""width":44,"shrink":false,"padding":4,"gap":2,"cornerRadius":6,"borderWidth":1,"hoverBackground":"#27272a","onPress":true,"##,
                        r##","borderColor":"#27272a","background":"#18181b""##,
                        |inside| {
                            inside.view(r#""direction":"row","justify":"between","#, "", |top| {
                                top.text(r#"9,"lineHeight":12"#, "#a1a1aa", &format!("#{card}"));
                                top.view(
                                    r##""width":6,"height":6,"cornerRadius":3,"background":"#22c55e","##,
                                    "",
                                    |_| {},
                                );
                            });
                            let count = (card * 81) % 997;
                            inside.text(r#"11,"lineHeight":15"#, "#f4f4f5", &count.to_string());
                        },
                    );
                }
            });
        }
    });
    screen.done()
}

/// The lines of a window that shows one wall, then another, then the first again.
fn lines() -> Vec<String> {
    if let Ok(path) = std::env::var("MIRIN_METAL_LINES") {
        let text = std::fs::read_to_string(path).expect("the lines of a driver");
        return text.lines().map(str::to_owned).collect();
    }
    let swap = |gone: usize, first: usize| {
        let node = wall(first, 2500);
        format!(
            r#"{{"patch":[{{"op":"insert","parent":"1","node":{node}}},{{"op":"remove","id":"{gone}"}}]}}"#
        )
    };
    let first = wall(2, 2500);
    vec![
        format!(r#"{{"type":"view","props":{{"fill":true,"id":"1"}},"children":[{first}]}}"#),
        swap(2, 20_000),
        swap(20_000, 2),
    ]
}

/// One thread reads and another applies, as in the host: what one allocates the other frees.
/// The whole recording is played again and again; its long lines are reported.
#[test]
#[ignore = "measurement in release mode"]
fn screens_that_come_and_go() {
    const ROUNDS: usize = 60;
    let lines = Arc::new(lines());
    let (send, read) = mpsc::channel();
    let (done, idle) = mpsc::channel::<()>();
    let written = Arc::clone(&lines);
    let reader = std::thread::spawn(move || {
        for line in (0..ROUNDS).flat_map(|_| written.iter()) {
            let started = Instant::now();
            let message = if line.starts_with(r#"{"patch""#) {
                Line::Patch(parse_patch(line).expect("a driver's patch"))
            } else {
                Line::Tree(parse_tree(line).expect("a driver's tree"))
            };
            send.send((message, started.elapsed())).unwrap();
            // A person switches tabs once a frame is up: no line is read while another is applied.
            idle.recv().unwrap();
        }
    });
    let mut document = Document::new(NodeSpec::empty());
    let mut lists = HashMap::new();
    let mut times = vec![[const { Vec::new() }; 3]; lines.len()];
    for turn in 0..ROUNDS * lines.len() {
        let (message, parse) = read.recv().unwrap();
        let started = Instant::now();
        let applied = match message {
            Line::Tree(tree) => {
                document.replace(tree);
                Applied::everything()
            }
            Line::Patch(ops) => document.apply(ops).expect("the patch fits"),
        };
        let apply = started.elapsed();
        let started = Instant::now();
        crate::list::sync_patch(&mut lists, &document, &applied, None);
        let stages = &mut times[turn % lines.len()];
        for (stage, time) in stages.iter_mut().zip([parse, apply, started.elapsed()]) {
            stage.push(time);
        }
        done.send(()).unwrap();
    }
    reader.join().unwrap();
    for (line, stages) in lines.iter().zip(times) {
        if line.len() < 64 * 1024 {
            continue;
        }
        let [parse, apply, rows] = stages.map(|mut times| {
            times.sort_unstable();
            times[times.len() / 2].as_secs_f64() * 1e3
        });
        eprintln!(
            "{:5} KB  read {parse:6.3} ms  applied and freed {apply:6.3} ms  rows copied {rows:6.3} ms",
            line.len() / 1024
        );
    }
}

enum Line {
    Tree(NodeSpec),
    Patch(Vec<PatchOp>),
}
