//! What a vendor's fake SDK table was asked, in order, on this test's own thread: the C
//! functions in it take no context to record into.

use std::cell::RefCell;

thread_local! {
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn record(call: impl Into<String>) {
    CALLS.with_borrow_mut(|calls| calls.push(call.into()));
}

pub(super) fn take_calls() -> Vec<String> {
    CALLS.take()
}
