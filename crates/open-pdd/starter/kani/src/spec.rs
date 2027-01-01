//! What the code must do. Read this file at review R2; the proofs are in
//! `harnesses.rs`.

/// How far apart two values are.
pub fn distance(a: i64, b: i64) -> i64 {
    if a > b {
        a - b
    } else {
        b - a
    }
}

/// [REQ-01] [REQ-02] What `next_value` promises: the requested value when it
/// is no more than `max_step` away, and otherwise `max_step` from the current
/// value, towards the requested one.
pub fn next_value_post(current: u32, requested: u32, max_step: u32, r: u32) -> bool {
    let (c, q, m, r) = (current as i64, requested as i64, max_step as i64, r as i64);
    if distance(c, q) <= m {
        r == q
    } else if q > c {
        r == c + m
    } else {
        r == c - m
    }
}
