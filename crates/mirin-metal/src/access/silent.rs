//! The standalone AT-SPI publisher stays off elsewhere. On macOS and
//! Windows the platform window publishes through sumi's own adapter.

use accesskit::{ActionRequest, TreeUpdate};

pub(crate) fn name_app(_name: &str) {}

pub(crate) struct Publisher;

impl Publisher {
    pub(crate) fn new(
        _act: impl Fn(ActionRequest) + Send + 'static,
        _wake: impl Fn() + Send + 'static,
    ) -> Self {
        Self
    }

    pub(crate) fn listening(&self) -> bool {
        false
    }

    pub(crate) fn wants_whole(&self) -> bool {
        false
    }

    pub(crate) fn unread(&self) -> bool {
        false
    }

    pub(crate) fn whole_tree_given(&self) {}

    pub(crate) fn signals(&self) -> u64 {
        0
    }

    pub(crate) fn window_active(&mut self, _active: bool) {}

    pub(crate) fn publish(&mut self, _active: bool, _build: impl FnOnce(bool) -> TreeUpdate) {}
}
