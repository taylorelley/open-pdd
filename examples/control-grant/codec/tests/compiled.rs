//! Tests written from the requirements.

use control_grant_codec::codec::{decode, encode, WireGrant};

const FRAME: [u8; 12] = [0x47, 1, 3, 0, 0, 0, 0, 0, 0, 1, 2, 0x46];

#[test]
fn gw01_a_known_frame() {
    let g = WireGrant { to: 3, epoch: 258 };
    assert_eq!(encode(g), FRAME);
    assert_eq!(decode(&FRAME), Some(g));
}

#[test]
fn gw02_other_marks_and_versions_are_refused() {
    // Each with a check byte that fits, so only the mark or version is wrong.
    let mut mark = FRAME;
    mark[0] ^= 1;
    mark[11] ^= 1;
    assert_eq!(decode(&mark), None);
    let mut version = FRAME;
    version[1] = 2;
    version[11] ^= 3;
    assert_eq!(decode(&version), None);
}

#[test]
fn gw03_every_single_bit_error_is_refused() {
    for at in 0..12 {
        for bit in 0..8 {
            let mut bad = FRAME;
            bad[at] ^= 1 << bit;
            assert_eq!(decode(&bad), None, "byte {at}, bit {bit}");
        }
    }
}

#[test]
fn gw04_the_extremes_do_not_panic() {
    let g = WireGrant { to: 255, epoch: u64::MAX };
    assert_eq!(decode(&encode(g)), Some(g));
    assert_eq!(decode(&[0; 12]), None);
    assert_eq!(decode(&[255; 12]), None);
}
