// Copyright 2022 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

/// ## Compatibility with async runtimes
///
/// While this crate's API is purely blocking, it internally spawns asynchronous tasks on an executor.
///
/// - If you use tokio, make sure to enable the `tokio` feature of this crate.
/// - If you use another async runtime or if you don't use one at all, the default feature will suit your needs.

#[cfg(all(not(feature = "async-io"), not(feature = "tokio")))]
compile_error!("Either \"async-io\" (default) or \"tokio\" feature must be enabled.");

#[cfg(all(feature = "async-io", feature = "tokio"))]
compile_error!(
    "Both \"async-io\" (default) and \"tokio\" features cannot be enabled at the same time."
);

mod adapter;
mod atspi;
mod context;
mod executor;
// mirin: which events are listened for, and how many signals were made.
mod listeners;
// mirin: whether anything has read the application's tree.
mod readers;
mod util;

pub use adapter::Adapter;
// mirin: the application's name on the bus.
pub use context::set_app_name;
// mirin: how many signals this process has queued for the bus.
pub use listeners::signals_queued;
// mirin: whole trees only for an application something reads.
pub use readers::{unread, wait_for_readers};
