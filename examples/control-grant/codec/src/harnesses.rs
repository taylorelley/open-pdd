//! Kani proofs. `kani::any()` stands for every value, so each proof covers
//! every grant and every 12 bytes.

#[cfg(kani)]
mod verification {
    use crate::codec::{decode, encode, WireGrant, FRAME_LEN};
    use crate::spec::*;

    fn any_grant() -> WireGrant {
        WireGrant { to: kani::any(), epoch: kani::any() }
    }

    /// Harness: encode
    #[kani::proof]
    fn proof_encode() {
        let g = any_grant();
        let r = encode(g);
        assert!(encode_post(g, r));
    }

    /// Harness: decode
    #[kani::proof]
    fn proof_decode() {
        let f: [u8; FRAME_LEN] = kani::any();
        let any = any_grant();
        let r = decode(&f);
        assert!(decode_post(f, any, r));
        // Written, then read back.
        let g = any_grant();
        let back = decode(&encode(g));
        assert!(round_trip(g, back));
        // Written, then one byte changed by any amount.
        let mut bad = encode(g);
        let at = (kani::any::<u8>() % 12) as usize;
        let change: u8 = kani::any();
        bad[at] ^= if change == 0 { 1 } else { change };
        let damaged = decode(&bad);
        assert!(damage_refused(damaged));
    }
}
