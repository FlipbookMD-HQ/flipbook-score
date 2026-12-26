//! The WebAssembly boundary. The host makes a new instance for each render and then drops it, so
//! nothing here is freed: the whole memory goes away with the instance.

use crate::render;

/// What `score_render` returns: 32-bit values the host reads from memory.
#[repr(C)]
pub struct Output {
    /// 0 is audio, 1 is an error message in UTF-8.
    status: u32,
    first: *const u8,
    second: *const u8,
    /// Frames per channel, or the length of the message in bytes.
    length: u32,
}

fn leak<T>(data: Vec<T>) -> *const u8 {
    data.leak().as_ptr().cast()
}

/// Reserves zeroed memory for the input.
#[no_mangle]
pub extern "C" fn score_alloc(length: usize) -> *mut u8 {
    vec![0u8; length].leak().as_mut_ptr()
}

/// # Safety
/// `input` must come from `score_alloc(length)`.
#[no_mangle]
pub unsafe extern "C" fn score_render(input: *const u8, length: usize) -> *const Output {
    let json = std::slice::from_raw_parts(input, length);
    let output = match render(json) {
        Ok(audio) => Output {
            status: 0,
            length: audio.left.len() as u32,
            first: leak(audio.left),
            second: leak(audio.right),
        },
        Err(error) => {
            let message = error.0.into_bytes();
            Output {
                status: 1,
                length: message.len() as u32,
                first: leak(message),
                second: std::ptr::null(),
            }
        }
    };
    Box::leak(Box::new(output))
}
