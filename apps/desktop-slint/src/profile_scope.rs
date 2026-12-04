//! Reject UI results from an account/profile scope that has since been replaced.
//! Workers may finish committed operations against their original stable IDs,
//! but their presentation results must not reach the new scope.
use std::sync::atomic::{AtomicU64, Ordering};

static GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
pub(crate) struct Scope(u64);

impl Scope {
    pub(crate) fn capture() -> Self {
        Self(GENERATION.load(Ordering::Acquire))
    }

    pub(crate) fn invalidate() {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }

    pub(crate) fn is_current(self) -> bool {
        self.0 == GENERATION.load(Ordering::Acquire)
    }

    pub(crate) fn post(self, callback: impl FnOnce() + Send + 'static) {
        let _ = slint::invoke_from_event_loop(move || {
            if self.is_current() {
                callback();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_away_and_back_does_not_restore_an_old_generation() {
        let first = Scope::capture();
        assert!(first.is_current());
        Scope::invalidate();
        let second = Scope::capture();
        assert!(!first.is_current());
        assert!(second.is_current());
        Scope::invalidate();
        assert!(!first.is_current());
        assert!(!second.is_current());
        assert!(Scope::capture().is_current());
    }
}
