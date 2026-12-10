//! Trusted shell (TCB-01 in `trusted.md`).
//!
//! NOT VERIFIED. This file is plain Rust outside `verus!`. It takes the QNH
//! as typed form text (`&str`) and hands its UTF-8 bytes to the verified core
//! unchanged. It does no trimming, parsing, range checking or arithmetic of
//! its own. Rejection of non-ASCII characters relies on `&str` being valid
//! UTF-8 (TCB-05). Covered by the tests in `tests/shell.rs`.
//!
//! Keep this file small. Logic that can be proved belongs in `verified.rs`.

use crate::spec::TlError;
use crate::verified;

/// [TLC-02] [TLC-06] Work out the transition level from the QNH as typed in a
/// form and the transition altitude in feet. Returns exactly what the
/// verified core returns for the text's bytes.
pub fn transition_level_from_form(qnh_text: &str, ta: i32) -> Result<u16, TlError> {
    verified::transition_level(qnh_text.as_bytes(), ta)
}
