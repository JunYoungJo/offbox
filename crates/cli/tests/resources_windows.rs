//! What Windows shows for `offbox.exe` itself: its icon in Explorer, and its name and version in
//! the file properties and in Task Manager. The build script puts them into the program file.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::c_void;
use std::ptr::null_mut;

use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows_sys::Win32::UI::Shell::ExtractIconExW;

const BIN: &str = env!("CARGO_BIN_EXE_offbox");

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// One string of the version information in the program file, or `None` if the file has no
/// such string.
fn version_string(name: &str) -> Option<String> {
    let file = wide(BIN);
    // SAFETY: `file` is a NUL-terminated string, and the handle pointer may be null.
    let bytes = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), null_mut()) };
    if bytes == 0 {
        return None;
    }
    // The strings in the block are UTF-16, so the block is allocated as u16 to be aligned for them.
    let mut block = vec![0u16; (bytes as usize).div_ceil(2)];
    // SAFETY: `block` is at least `bytes` bytes long.
    if unsafe { GetFileVersionInfoW(file.as_ptr(), 0, bytes, block.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    // The build script writes the strings as US English (0409) in Unicode (04b0).
    let key = wide(&format!(r"\StringFileInfo\040904b0\{name}"));
    let (mut value, mut units) = (null_mut::<c_void>(), 0u32);
    // SAFETY: `block` holds the version information read above, `key` is a NUL-terminated
    // string, and both out pointers are valid for a write.
    if unsafe { VerQueryValueW(block.as_ptr().cast(), key.as_ptr(), &mut value, &mut units) } == 0 || value.is_null() {
        return None;
    }
    // On success `value` points into `block`. The string is read up to its first NUL and not by
    // `units`, because not every resource compiler counts that length in the same unit.
    let start = value.addr().checked_sub(block.as_ptr().addr())? / 2;
    let text: Vec<u16> = block.get(start..)?.iter().copied().take_while(|&unit| unit != 0).collect();
    Some(String::from_utf16_lossy(&text))
}

#[test]
fn the_program_file_has_an_icon() {
    let file = wide(BIN);
    // SAFETY: `file` is a NUL-terminated string. With index -1 and no place for icon handles,
    // the call only counts the icons in the file.
    let icons = unsafe { ExtractIconExW(file.as_ptr(), -1, null_mut(), null_mut(), 0) };
    assert_eq!(icons, 1);
}

#[test]
fn the_program_file_is_named_offbox() {
    assert_eq!(version_string("ProductName").as_deref(), Some("offbox"));
    // Task Manager shows the file description as the name of the program, so it is the name
    // and not a sentence.
    assert_eq!(version_string("FileDescription").as_deref(), Some("offbox"));
}

#[test]
fn the_program_file_states_the_version_of_the_package() {
    assert_eq!(version_string("ProductVersion").as_deref(), Some(env!("CARGO_PKG_VERSION")));
}
