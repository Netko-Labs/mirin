//! `MIRIN_METAL_TRACE=1` timing logs on stderr. Timestamps are wall-clock
//! milliseconds since the Unix epoch, so a driver can line its own timings up
//! with the renderer's (see `packages/mirin-metal/bench/native.tsx`).

use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

static STARTED: OnceLock<Instant> = OnceLock::new();

/// The `log` target the GPUI fork reports its startup milestones under (the
/// text system, the GPU context, a window's renderer, a font family loaded).
const STARTUP_TARGET: &str = "mirin::startup";

/// The host's logger: errors (and warnings) from the host, the GPUI fork and
/// wgpu reach stderr, so a host that stops on one says why. sumi's event loop
/// ends on a Wayland or GPU error through `log_err()`, and with no logger the
/// host exited 0 with nothing said. `MIRIN_METAL_LOG` sets the level (`error`
/// by default; `warn`, `info`, `debug`, `trace`, or `off`). With tracing on,
/// the fork's startup milestones are trace lines too.
struct HostLog {
    level: log::LevelFilter,
}

impl HostLog {
    fn traces(metadata: &log::Metadata<'_>) -> bool {
        enabled() && metadata.target() == STARTUP_TARGET
    }
}

impl log::Log for HostLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.level || Self::traces(metadata)
    }

    fn log(&self, record: &log::Record<'_>) {
        if Self::traces(record.metadata()) {
            log(format_args!(
                "startup: {}, {:.1}ms after the host started",
                record.args(),
                since_start_ms()
            ));
        } else if record.level() <= self.level {
            eprintln!("{}", host_log_line(record));
        }
    }

    fn flush(&self) {}
}

/// One log record as the host writes it to stderr.
fn host_log_line(record: &log::Record<'_>) -> String {
    format!(
        "[mirin-metal] {} {}: {}",
        record.level().as_str().to_ascii_lowercase(),
        record.target(),
        record.args()
    )
}

/// The level `MIRIN_METAL_LOG` names; `error` when unset or unknown.
fn log_level(value: Option<&str>) -> log::LevelFilter {
    value
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(log::LevelFilter::Error)
}

/// Note when the host started (first thing in `main`); later calls keep the
/// first. Installs the host's logger (`HostLog`).
pub fn mark_start() {
    STARTED.get_or_init(Instant::now);
    let level = log_level(std::env::var("MIRIN_METAL_LOG").ok().as_deref());
    static LOGGER: OnceLock<HostLog> = OnceLock::new();
    let logger = LOGGER.get_or_init(|| HostLog { level });
    if log::set_logger(logger).is_ok() {
        // Startup milestones are info: tracing lets them through.
        log::set_max_level(if enabled() {
            level.max(log::LevelFilter::Info)
        } else {
            level
        });
    }
}

/// Milliseconds since `mark_start` (since the first call, if it never ran).
pub fn since_start_ms() -> f64 {
    STARTED.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// Whether tracing is on for this process.
pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("MIRIN_METAL_TRACE").is_ok_and(|v| v == "1"))
}

/// Log one trace line when tracing is on.
pub fn log(message: std::fmt::Arguments<'_>) {
    if enabled() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0);
        eprintln!("[mirin-metal trace] {now:.1} {message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_level_defaults_to_errors() {
        assert_eq!(log_level(None), log::LevelFilter::Error);
        assert_eq!(log_level(Some("nonsense")), log::LevelFilter::Error);
        assert_eq!(log_level(Some("warn")), log::LevelFilter::Warn);
        assert_eq!(log_level(Some(" DEBUG ")), log::LevelFilter::Debug);
        assert_eq!(log_level(Some("off")), log::LevelFilter::Off);
    }

    #[test]
    fn a_record_says_its_level_target_and_message() {
        let line = host_log_line(
            &log::Record::builder()
                .level(log::Level::Error)
                .target("sumi::platform::linux::wayland")
                .args(format_args!("Wayland connection lost: Broken pipe"))
                .build(),
        );
        assert_eq!(
            line,
            "[mirin-metal] error sumi::platform::linux::wayland: Wayland connection lost: Broken pipe"
        );
    }
}
