//! Tests written from the requirements.

use __CRATE__::limiter::next_value;

#[test]
fn req01_a_near_request_is_reached() {
    assert_eq!(next_value(100, 110, 10), 110);
    assert_eq!(next_value(100, 100, 0), 100);
}

#[test]
fn req02_a_far_request_is_limited() {
    assert_eq!(next_value(100, 111, 10), 110);
    assert_eq!(next_value(100, 0, 10), 90);
}

#[test]
fn req03_the_extremes_do_not_overflow() {
    assert_eq!(next_value(0, u32::MAX, u32::MAX), u32::MAX);
    assert_eq!(next_value(u32::MAX, 0, 1), u32::MAX - 1);
}
