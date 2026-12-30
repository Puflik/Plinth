//! Protected test-only apply boundary for the public PLNM inspector.
//! Register only under cfg(test); the ordinary library has no injection hook.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use plinth_types::Timestamp;
use yrs::{Doc, ReadTxn, StateVector, Transact};

use super::InspectError;
use crate::mirror::strict::{NamedPlnm, PlnmLimits, inspect_plnm};
use crate::mirror::{decode, encode};

thread_local! {
    static APPLY_PANIC: RefCell<Option<Rc<Cell<usize>>>> = const { RefCell::new(None) };
}

/// Called after successful v2 decode, immediately before applying that update.
/// Taking the hook releases the borrow and disarms it before the unwind begins.
pub(super) fn before_apply() {
    let armed = APPLY_PANIC.with(|slot| slot.borrow_mut().take());
    if let Some(hits) = armed {
        hits.set(hits.get() + 1);
        panic!("injected panic at the PLNM apply boundary");
    }
}

struct ApplyPanicGuard {
    previous: Option<Rc<Cell<usize>>>,
}

impl ApplyPanicGuard {
    fn arm(hits: Rc<Cell<usize>>) -> Self {
        let previous = APPLY_PANIC.with(|slot| slot.replace(Some(hits)));
        Self { previous }
    }
}

impl Drop for ApplyPanicGuard {
    fn drop(&mut self) {
        APPLY_PANIC.with(|slot| {
            slot.replace(self.previous.take());
        });
    }
}

fn limits() -> PlnmLimits {
    PlnmLimits { max_files: usize::MAX, max_total_bytes: usize::MAX, max_total_name_bytes: usize::MAX }
}

#[test]
fn public_inspector_catches_one_apply_panic_and_restores_the_same_input() {
    let raw_v2 = Doc::new().transact().encode_state_as_update_v2(&StateVector::default());
    let bytes = encode(&raw_v2, Timestamp::from_millis(73));
    assert!(matches!(decode(&bytes), Ok(copy) if copy.snapshot == raw_v2));
    let original = bytes.clone();
    let files = [NamedPlnm { name: "valid.journal", bytes: &bytes }];
    assert!(APPLY_PANIC.with(|slot| slot.borrow().is_none()));
    assert!(inspect_plnm(&files, limits()).is_ok(), "the full v2 fixture must succeed before arming");

    let hits = Rc::new(Cell::new(0));
    let result = catch_unwind(AssertUnwindSafe(|| {
        // If an unwind escapes the production catch, Drop still restores TLS.
        let _guard = ApplyPanicGuard::arm(Rc::clone(&hits));
        let inspected = inspect_plnm(&files, limits());
        assert_eq!(hits.get(), 1, "the successful decode must reach exactly one armed apply boundary");
        assert!(APPLY_PANIC.with(|slot| slot.borrow().is_none()), "the hook must disarm before panicking");
        assert!(inspect_plnm(&files, limits()).is_ok(), "a consumed hook cannot panic a second time");
        assert_eq!(hits.get(), 1, "the hook must fire only once while its guard remains in scope");
        inspected
    }));
    assert!(result.is_ok(), "the injected unwind must be caught by the production public path");
    assert!(matches!(result, Ok(Err(InspectError::Malformed))));
    assert_eq!(hits.get(), 1);
    assert!(APPLY_PANIC.with(|slot| slot.borrow().is_none()), "RAII must restore the thread-local slot");
    assert!(inspect_plnm(&files, limits()).is_ok(), "the same bytes must succeed after dropping the guard");
    assert_eq!(hits.get(), 1);
    assert_eq!(bytes, original);
}
