//! The engine for a browser, as WebAssembly with WASI. The page gives it a
//! folder in memory, so projects are the same files as on the desktop.
//!
//! Text goes in and out through the memory of the module: the page asks for
//! room with [`room`], writes UTF-8 there, and [`call`] says where its answer is.
#![cfg(target_family = "wasm")]

mod assistant;

use std::{cell::RefCell, sync::LazyLock};
use zds_agent::{WEB_MOST_AREAS, WEB_MOST_ZONES};
use zds_commands::App;

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    /// Steps finished, and expected so far.
    fn progress(finished: usize, planned: usize);
    /// Why the engine is about to stop for good.
    fn failed(text: *const u8, length: usize);
}

unsafe extern "C" {
    fn __wasm_call_ctors();
    #[cfg(threads)]
    fn __wasi_init_tp();
}

/// Gets the C libraries ready. The page calls it once, before anything else;
/// without it, the linker would start and end them around every call. Newer
/// versions of Rust add `_initialize`, which does the same; the page then calls
/// that one and not this.
#[unsafe(no_mangle)]
pub extern "C" fn start() {
    // SAFETY: made by the linker and the C library for exactly this.
    unsafe {
        #[cfg(threads)]
        __wasi_init_tp();
        __wasm_call_ctors()
    }
}

fn watch(finished: usize, planned: usize) {
    // SAFETY: takes two numbers and touches no memory.
    unsafe { progress(finished, planned) }
}

static APP: LazyLock<App> = LazyLock::new(|| {
    std::panic::set_hook(Box::new(|panic| {
        let text = panic.to_string();
        // SAFETY: the page only reads the text, before this returns.
        unsafe { failed(text.as_ptr(), text.len()) }
    }));
    App::new("/demo".into())
        .with_limits(WEB_MOST_AREAS, WEB_MOST_ZONES).with_watcher(watch)
});

thread_local! {
    static TEXTS: RefCell<[Vec<u8>; 2]> = const { RefCell::new([Vec::new(), Vec::new()]) };
}

/// Makes room for text number `which`: 0 for the name of a command, and 1 for
/// its arguments, where the answer comes too.
#[unsafe(no_mangle)]
pub extern "C" fn room(which: usize, length: usize) -> *mut u8 {
    TEXTS.with_borrow_mut(|texts| {
        texts[which] = vec![0; length];
        texts[which].as_mut_ptr()
    })
}

/// Runs a command. The answer is at [`answer`], and is its length here,
/// negative if it says what went wrong.
#[unsafe(no_mangle)]
pub extern "C" fn call() -> isize {
    let [name, arguments] = TEXTS.with_borrow_mut(std::mem::take);
    let name = String::from_utf8_lossy(&name);
    // Also sets what happens at a panic, so it comes first.
    let app = &*APP;
    let done = serde_json::from_slice(&arguments).map_err(|e| e.to_string()).and_then(|arguments| match assistant::call(&name, &arguments, watch) {
        Some(done) => done.map(|answer| answer.to_string()),
        None => zds_commands::call(app, &name, arguments),
    });
    let (text, sign) = match done {
        Ok(text) => (text, 1),
        Err(text) => (text, -1),
    };
    let length = text.len() as isize;
    TEXTS.with_borrow_mut(|texts| texts[1] = text.into_bytes());
    sign * length
}

#[unsafe(no_mangle)]
pub extern "C" fn answer() -> *const u8 {
    TEXTS.with_borrow(|texts| texts[1].as_ptr())
}
