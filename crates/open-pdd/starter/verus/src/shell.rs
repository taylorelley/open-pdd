//! NOT PROVED (TCB-01 in trusted.md): reads the requested value from text.
//! Keep this file small. Whatever can be proved belongs in `verified.rs`.

use crate::verified::next_value;

/// [REQ-04] The next value for a request given as text, or `None` when the
/// text is not a whole number that fits.
pub fn next_from_text(current: u32, requested: &str, max_step: u32) -> Option<u32> {
    let digits = requested.trim();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let requested: u32 = digits.parse().ok()?;
    Some(next_value(current, requested, max_step))
}
