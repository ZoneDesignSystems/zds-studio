//! What a browser does for this program, which has no threads or network there.
//! Requests to a model are sent by the page, and conversations go on as the
//! parts of an answer come in. Data services are waited for.

use std::{cell::{Cell, RefCell}, collections::{HashMap, VecDeque}, future::poll_fn, task::Poll};

mod page {
    #[link(wasm_import_module = "page")]
    unsafe extern "C" {
        /// Sends a request, described as JSON, and gives it a number.
        pub fn ask(text: *const u8, length: usize) -> u32;
        /// Nobody waits for that answer any more.
        pub fn forget(number: u32);
        /// Sends a request and waits. Gives the status, or 0 if nobody answered.
        pub fn fetch(text: *const u8, length: usize) -> u32;
        /// The length of what came, and then its bytes.
        pub fn fetched_length() -> usize;
        pub fn fetched(to: *mut u8);
    }
}

#[derive(Default)]
struct Arrived {
    status: Option<u16>,
    parts: VecDeque<Vec<u8>>,
    /// Whether it ended well.
    ended: Option<bool>,
}

thread_local! {
    static OPEN: RefCell<HashMap<u32, Arrived>> = RefCell::default();
    static PAUSED: Cell<bool> = const { Cell::new(false) };
}

/// The answer to one request, as it arrives.
pub(crate) struct Stream(u32);

impl Drop for Stream {
    fn drop(&mut self) {
        OPEN.with_borrow_mut(|open| open.remove(&self.0));
        // SAFETY: takes a number and touches no memory.
        unsafe { page::forget(self.0) }
    }
}

pub(crate) fn ask(what: &serde_json::Value) -> Stream {
    let text = what.to_string();
    // SAFETY: the page only reads the text, before this returns.
    let number = unsafe { page::ask(text.as_ptr(), text.len()) };
    OPEN.with_borrow_mut(|open| open.insert(number, Arrived::default()));
    Stream(number)
}

impl Stream {
    /// `None` if nobody answered.
    pub async fn status(&mut self) -> Option<u16> {
        self.wait(|a| match (a.status, a.ended) {
            (Some(status), _) => Some(Some(status)),
            (None, Some(_)) => Some(None),
            _ => None,
        }).await
    }

    /// The next part, or `None` at the end. `Err` if the answer broke off.
    pub async fn part(&mut self) -> Result<Option<Vec<u8>>, ()> {
        self.wait(|a| match (a.parts.pop_front(), a.ended) {
            (Some(part), _) => Some(Ok(Some(part))),
            (None, Some(true)) => Some(Ok(None)),
            (None, Some(false)) => Some(Err(())),
            _ => None,
        }).await
    }

    async fn wait<T>(&self, mut look: impl FnMut(&mut Arrived) -> Option<T>) -> T {
        poll_fn(|_| OPEN.with_borrow_mut(|open| look(open.get_mut(&self.0).expect("open while it is waited for"))).map_or(Poll::Pending, Poll::Ready)).await
    }
}

/// News about a request: its status, more of the answer, or its end.
pub fn feed(number: u32, status: Option<u16>, part: Option<String>, ended: Option<bool>) {
    OPEN.with_borrow_mut(|open| {
        let Some(arrived) = open.get_mut(&number) else { return };
        arrived.status = status.or(arrived.status);
        arrived.parts.extend(part.map(String::into_bytes));
        arrived.ended = ended.or(arrived.ended);
    });
}

/// Lets the page show what has happened, and then goes on.
pub(crate) async fn pause() {
    let mut paused = false;
    poll_fn(|_| {
        if std::mem::replace(&mut paused, true) {
            return Poll::Ready(());
        }
        PAUSED.set(true);
        Poll::Pending
    }).await
}

/// Whether something paused since the last time, so that it should go on at once.
pub fn take_pause() -> bool {
    PAUSED.take()
}

/// Waits for something that only the page can bring about.
pub(crate) async fn until(ready: impl Fn() -> bool) {
    poll_fn(|_| if ready() { Poll::Ready(()) } else { Poll::Pending }).await
}

/// Gets something at once, for a tool. The status is 0 if nobody answered.
pub(crate) fn fetch(url: &str, form: Option<String>) -> (u16, Vec<u8>) {
    let text = serde_json::json!({ "url": url, "form": form }).to_string();
    // SAFETY: the page only reads the text, before this returns.
    let status = unsafe { page::fetch(text.as_ptr(), text.len()) };
    // SAFETY: takes nothing and touches no memory.
    let mut bytes = vec![0; unsafe { page::fetched_length() }];
    // SAFETY: there is room for exactly that many bytes.
    unsafe { page::fetched(bytes.as_mut_ptr()) };
    (status as u16, bytes)
}
