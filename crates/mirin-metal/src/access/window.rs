//! Per-window accessibility state and synchronization with the platform adapter.

use std::sync::{Arc, Mutex};

use accesskit::ActionRequest;

#[cfg(target_os = "linux")]
use super::linux::{name_app, Publisher};
use super::published::Published;
#[cfg(not(target_os = "linux"))]
use super::silent::{name_app, Publisher};
use super::stub::Stub;
use super::{act, tree};
use crate::layout::LayoutMap;
use crate::patch::Document;
use crate::sim::SimCommand;

/// Named by a host binary that publishes an accessibility tree and takes
/// `access` props on views and inputs; also the variable that turns it off.
pub const ACCESSIBLE_MARKER: &str = "MIRIN_METAL_ACCESSIBLE";

/// Whether this process publishes the tree: unless `MIRIN_METAL_ACCESSIBLE=0`.
fn wanted() -> bool {
    std::env::var(ACCESSIBLE_MARKER).map_or(true, |value| value != "0")
}

/// The variable a driver names its app with, for screen readers (`appName`).
pub const APP_NAME_VAR: &str = "MIRIN_METAL_APP_NAME";

/// `MIRIN_METAL_ACCESS_CHECK=1`: after every update the kept tree is
/// compared with one made from nothing, and a difference is reported on
/// stderr (for trying a change to `published.rs` on a real app); so is a
/// node that can be pressed or focused but has no name (`names.rs`).
const CHECK_VAR: &str = "MIRIN_METAL_ACCESS_CHECK";

/// What a screen reader calls the app: the driver's name for it, else the
/// first window's title unless it is the host's own stand-in ("mirin metal").
pub(super) fn app_name(given: Option<&str>, title: &str) -> Option<String> {
    let given = given.map(str::trim).filter(|name| !name.is_empty());
    let title = title.trim();
    let titled = (!title.is_empty() && !title.starts_with("mirin metal")).then_some(title);
    given.or(titled).map(str::to_owned)
}

/// Named by a host binary whose fields publish their text (AT-SPI `Text`
/// and `EditableText`, `text.rs`) and that takes the `settext` and
/// `inserttext` simulations.
pub const FIELD_TEXT_MARKER: &str = "MIRIN_METAL_FIELD_TEXT";

/// The field with the keyboard, and what is typed in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Focused {
    pub id: String,
    pub text: Option<String>,
    /// A field's selection, from its anchor to the caret, in chars of `text`.
    pub selection: Option<(usize, usize)>,
}

/// What the tree was last brought in line with; the same again changes
/// nothing. The tree is known by its generation (`patch::Document`), which
/// every whole tree and every patch changes; holding the tree itself would
/// make every patch copy it.
struct Built {
    generation: u64,
    /// The layout's revision: bounds that moved (a resize, a scroll) with the
    /// same tree still need publishing.
    layout: u64,
    focused: Option<Focused>,
    window_active: bool,
    title: String,
}

impl Built {
    fn same(&self, other: &Self) -> bool {
        self.generation == other.generation
            && self.layout == other.layout
            && self.focused == other.focused
            && self.window_active == other.window_active
            && self.title == other.title
    }
}

/// One window's accessibility tree and where it is published.
pub(crate) struct Accessibility {
    title: String,
    /// What the adapter's tree was last brought in line with; none while it
    /// has no tree.
    last: Option<Built>,
    /// The tree as the adapter has it.
    published: Published,
    /// What it has instead while nothing has read the application.
    stub: Option<Stub>,
    /// Where a screen reader's press or focus goes (shared with the adapter's thread).
    targets: Arc<Mutex<tree::Targets>>,
    /// Whether the adapter was last told the window has the keyboard.
    window_active: Option<bool>,
    publisher: Publisher,
    /// `CHECK_VAR`: every update is compared with a tree made from nothing.
    checked: bool,
    /// The nameless elements last reported (`CHECK_VAR`): each set once.
    nameless: Vec<String>,
}

impl Accessibility {
    /// The tree for a window titled `title`; `act` performs what a screen
    /// reader asks, and `wake` has the window publish its tree now (a screen
    /// reader started listening); both are called from another thread. None
    /// when it is turned off.
    pub(crate) fn new(
        title: &str,
        act: impl Fn(SimCommand) + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        if !wanted() {
            return None;
        }
        let targets: Arc<Mutex<tree::Targets>> = Arc::default();
        let press = {
            let targets = Arc::clone(&targets);
            move |request: ActionRequest| {
                let command = targets.lock().ok().and_then(|targets| {
                    let (action, node) = (request.action, request.target_node);
                    let asked = targets.request(action, node, request.data.as_ref());
                    asked.map(act::command_for)
                });
                if let Some(command) = command {
                    act(command);
                }
            }
        };
        let name = app_name(std::env::var(APP_NAME_VAR).ok().as_deref(), title);
        // The first window names the app; later ones (a resident host's) keep it.
        if let Some(name) = &name {
            name_app(name);
        }
        crate::trace::log(format_args!(
            "{ACCESSIBLE_MARKER}: publishing {title:?} for {name:?} ({FIELD_TEXT_MARKER})"
        ));
        Some(Self {
            title: title.to_owned(),
            last: None,
            published: Published::default(),
            stub: None,
            targets,
            window_active: None,
            publisher: Publisher::new(press, wake),
            checked: std::env::var(CHECK_VAR).is_ok_and(|value| value == "1"),
            nameless: Vec::new(),
        })
    }

    pub(crate) fn retitle(&mut self, title: &str) {
        title.clone_into(&mut self.title);
    }

    /// Bring the published tree in line with `tree` as just painted (bounds
    /// from `layout`, `retained` naming the group of a view GPUI keeps the
    /// drawing of): nothing while nobody listens or nothing it is made from
    /// changed, else the nodes that changed (`published.rs`).
    pub(crate) fn refresh(
        &mut self,
        tree: &Document,
        layout: &LayoutMap,
        retained: &dyn Fn(&str) -> Option<u64>,
        focused: Option<Focused>,
        window_active: bool,
    ) {
        if !self.publisher.listening() {
            self.forget(layout);
            // The adapter still hears whether the window has the keyboard,
            // to announce it when a screen reader starts.
            if self.window_active != Some(window_active) {
                self.publisher.window_active(window_active);
                self.window_active = Some(window_active);
            }
            return;
        }
        let now = Built {
            generation: tree.generation(),
            layout: layout.revision(),
            focused,
            window_active,
            title: self.title.clone(),
        };
        let same = self.last.as_ref().is_some_and(|last| last.same(&now));
        let unread = self.publisher.unread();
        let read_at_last = !unread && self.stub.is_some();
        if same && !read_at_last && !self.publisher.wants_whole() {
            return;
        }
        if unread {
            self.refresh_stub(tree, now, layout);
            return;
        }
        let started = std::time::Instant::now();
        let facts = tree::Facts {
            title: &self.title,
            layout,
            retained,
            focused: now.focused.as_ref().map(|focused| focused.id.as_str()),
            typed: now
                .focused
                .as_ref()
                .and_then(|focused| focused.text.as_deref()),
            selection: now.focused.as_ref().and_then(|focused| focused.selection),
        };
        let (published, targets) = (&mut self.published, &self.targets);
        let stub = &mut self.stub;
        let signals = self.publisher.signals();
        let mut made = None;
        let mut given_whole = false;
        self.publisher.publish(window_active, |whole| {
            given_whole = whole || stub.take().is_some();
            if given_whole {
                // The adapter has no tree, or a stub: it gets every node.
                layout.drop_changes();
                *published = Published::default();
                if let Ok(mut targets) = targets.lock() {
                    *targets = tree::Targets::default();
                }
            }
            let update = published.update(tree, &facts, targets);
            let sent = update.tree.nodes.len();
            made = Some((update.built, update.compared, sent, started.elapsed()));
            update.tree
        });
        self.window_active = Some(window_active);
        if given_whole {
            self.publisher.whole_tree_given();
        }
        // The adapter stopped listening meanwhile: nothing was made.
        let Some((built, compared, sent, tree_took)) = made else {
            return;
        };
        let took = started.elapsed();
        crate::trace::log(format_args!(
            "access: built {built} nodes, published {sent} in {:.2}ms \
             ({compared} placed again; the adapter took {:.2}ms, {} signals)",
            took.as_secs_f64() * 1000.0,
            (took - tree_took).as_secs_f64() * 1000.0,
            self.publisher.signals() - signals
        ));
        if self.checked {
            self.check(tree, &facts);
            self.report_nameless();
        }
        self.last = Some(now);
    }

    /// Nothing has read the application: only the focus and the window go out.
    fn refresh_stub(&mut self, tree: &Document, now: Built, layout: &LayoutMap) {
        if !self.published.is_empty() {
            self.forget(layout);
        }
        let focused = now.focused.as_ref().map(|focused| focused.id.as_str());
        let stub = Stub::new(&self.title, tree, focused);
        if self.stub.as_ref() != Some(&stub) || self.publisher.wants_whole() {
            self.publisher
                .publish(now.window_active, |_whole| stub.update());
            self.stub = Some(stub);
        } else if self.window_active != Some(now.window_active) {
            self.publisher.window_active(now.window_active);
        }
        self.window_active = Some(now.window_active);
        self.last = Some(now);
    }

    /// Nobody listens: nothing is kept for them.
    fn forget(&mut self, layout: &LayoutMap) {
        self.stub = None;
        if self.last.take().is_none() && self.published.is_empty() {
            return;
        }
        layout.drop_changes();
        self.published = Published::default();
        if let Ok(mut targets) = self.targets.lock() {
            *targets = tree::Targets::default();
        }
    }

    /// What can be pressed or focused and has no name (`CHECK_VAR`), each
    /// time that changes.
    fn report_nameless(&mut self) {
        let nameless = self.published.nameless();
        if !nameless.is_empty() && self.nameless != nameless {
            eprintln!(
                "[mirin-metal] access check: {} pressable or focusable nodes have no name: {}",
                nameless.len(),
                nameless.join(", ")
            );
        }
        self.nameless = nameless;
    }

    /// The kept tree against one made from nothing (`CHECK_VAR`).
    fn check(&self, tree: &Document, facts: &tree::Facts) {
        let targets = Mutex::default();
        let mut whole = Published::default();
        whole.update(tree, facts, &targets);
        crate::trace::log(format_args!("access check: compared with a whole tree"));
        let nodes = self.published.differences(&whole);
        let same_targets = match (self.targets.lock(), targets.lock()) {
            (Ok(kept), Ok(whole)) => *kept == *whole,
            _ => false,
        };
        if nodes > 0 || !same_targets {
            eprintln!(
                "[mirin-metal] access check: {nodes} nodes differ from a whole tree{}",
                if same_targets {
                    ""
                } else {
                    ", and the targets"
                }
            );
        }
        // And where a screen reader finds each node is where it was painted.
        let misplaced = self.published.misplaced(facts.layout);
        if misplaced > 0 {
            eprintln!(
                "[mirin-metal] access check: {misplaced} nodes are not where they were painted"
            );
        }
    }
}
