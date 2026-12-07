//! Test-only capture of `tracing` events emitted on the current thread.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, Once};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Metadata, Subscriber};

/// Events recorded while the guard from [`capture_logs`] is alive, one line
/// per event: `LEVEL message field=value…`.
#[derive(Clone, Default)]
pub(crate) struct CapturedLogs(Arc<Mutex<Vec<String>>>);

impl CapturedLogs {
    pub(crate) fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    /// The first recorded line containing every needle.
    pub(crate) fn find(&self, needles: &[&str]) -> Option<String> {
        self.lines()
            .into_iter()
            .find(|line| needles.iter().all(|needle| line.contains(needle)))
    }

    /// The first recorded line containing `needle`; panics with every line otherwise.
    pub(crate) fn line_with(&self, needle: &str) -> String {
        self.find(&[needle])
            .unwrap_or_else(|| panic!("no event containing {needle:?} in {:?}", self.lines()))
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<CapturedLogs>> = const { RefCell::new(None) };
}

struct LineVisitor(String);

impl Visit for LineVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, " {value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}

/// Process-wide subscriber that records only on threads holding a capture,
/// deciding per event so no callsite is ever cached as disabled.
struct ThreadCapture;

impl Subscriber for ThreadCapture {
    fn register_callsite(&self, _: &'static Metadata<'static>) -> Interest {
        Interest::sometimes()
    }

    fn enabled(&self, _: &Metadata<'_>) -> bool {
        ACTIVE.with(|active| active.borrow().is_some())
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = LineVisitor(event.metadata().level().to_string());
        event.record(&mut visitor);
        ACTIVE.with(|active| {
            if let Some(logs) = active.borrow().as_ref() {
                logs.0.lock().unwrap().push(visitor.0);
            }
        });
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// Stops the capture it was returned with, restoring any outer capture.
pub(crate) struct CaptureGuard(Option<CapturedLogs>);

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        let outer = self.0.take();
        ACTIVE.with(|active| *active.borrow_mut() = outer);
    }
}

/// Record every event emitted on this thread until the guard drops.
pub(crate) fn capture_logs() -> (CapturedLogs, CaptureGuard) {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        tracing::subscriber::set_global_default(ThreadCapture)
            .expect("no other global subscriber in the test binary");
    });
    let logs = CapturedLogs::default();
    let outer = ACTIVE.with(|active| active.borrow_mut().replace(logs.clone()));
    (logs, CaptureGuard(outer))
}

#[cfg(test)]
#[path = "tracing_test_support_tests.rs"]
mod tests;
