//! The Croft compiler built as WebAssembly, for running it in a browser.
//!
//! JavaScript talks to it through four plain C functions and JSON, so no
//! binding generator is needed: it asks `alloc` for room, writes a UTF-8 JSON
//! request there, calls `handle` with it, reads `response_len` bytes of JSON
//! from the pointer `handle` gave back, and frees the request with `dealloc`.
//! The request and response are described in this crate's README;
//! `handle_request` is the same work as a plain Rust function.

mod request;

#[cfg(test)]
mod tests;

use std::cell::RefCell;

pub use request::handle_request;

thread_local! {
    /// The last response `handle` gave, kept until the next call so the
    /// caller can read it.
    static RESPONSE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Makes room for `len` bytes, such as a request, and gives back where it
/// starts. Free it with `dealloc` and the same `len`.
#[no_mangle]
pub extern "C" fn alloc(len: u32) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(len as usize);
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);

    pointer
}

/// Frees the room `alloc` made.
///
/// # Safety
///
/// `pointer` must come from `alloc(len)`, with the same `len`, and mustn't
/// be freed twice.
#[no_mangle]
pub unsafe extern "C" fn dealloc(pointer: *mut u8, len: u32) {
    drop(Vec::from_raw_parts(pointer, 0, len as usize));
}

/// Answers the UTF-8 JSON request of `len` bytes at `pointer` and gives back
/// where its JSON response starts; `response_len` gives its length. The
/// response stays there until the next call.
///
/// # Safety
///
/// `pointer` must point to `len` readable bytes, or be null with `len` 0.
#[no_mangle]
pub unsafe extern "C" fn handle(pointer: *const u8, len: u32) -> *const u8 {
    let bytes = if pointer.is_null() {
        &[][..]
    } else {
        std::slice::from_raw_parts(pointer, len as usize)
    };

    let response = match std::str::from_utf8(bytes) {
        Ok(request) => handle_request(request),
        Err(_) => request::failure("the request isn't UTF-8"),
    };

    RESPONSE.with(|kept| {
        *kept.borrow_mut() = response;
        kept.borrow().as_ptr()
    })
}

/// How many bytes long the last response from `handle` is.
#[no_mangle]
pub extern "C" fn response_len() -> u32 {
    RESPONSE.with(|kept| kept.borrow().len() as u32)
}
