//! The desktop owns one picker-selected window at a time. Frames are pulled
//! individually so a slow or disconnected driver never queues captured data.
use std::{cell::Cell, rc::Rc};
use sumi::AsyncApp;

use super::{DesktopError, Operation, Payload};

#[cfg(target_os = "macos")]
mod macos;

#[derive(Clone, Default)]
pub(super) struct Sharing {
    #[cfg(target_os = "macos")]
    state: macos::State,
}

impl Sharing {
    pub(super) async fn run(
        &self,
        op: Operation,
        request: u64,
        picker: Rc<Cell<bool>>,
        cx: &mut AsyncApp,
    ) -> Result<Payload, DesktopError> {
        #[cfg(target_os = "macos")]
        return self.state.run(op, request, picker, cx).await;
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (op, request, picker, cx);
            Err(DesktopError::Unsupported)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::desktop::DesktopRequest;

    #[test]
    fn only_the_picker_chooses_a_window_and_session_ids_are_bounded() {
        for (command, valid) in [
            (r#""op":"shareWindow""#, true),
            (r#""op":"shareWindow","window":42"#, false),
            (r#""op":"shareFrame","session":0"#, false),
            (r#""op":"shareFrame","session":1"#, true),
            (r#""op":"shareFrame","session":1,"path":"/tmp/file""#, false),
            (r#""op":"stopSharing","session":"1""#, false),
            (r#""op":"stopSharing","session":9007199254740991"#, true),
            (r#""op":"stopSharing","session":9007199254740992"#, false),
        ] {
            let line = format!("{{\"desktop\":{{\"id\":3,{command}}}}}");
            let parsed = DesktopRequest::parse(&line).unwrap();
            assert_eq!(parsed.op.is_ok(), valid, "{command}");
        }
    }
}
