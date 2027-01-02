//! What the code must do. Read this file at review R2; the proofs are in
//! `harnesses.rs`.

use crate::codec::{WireGrant, FRAME_LEN};

/// The byte at position `i` (0 to 7, highest first) of an epoch.
pub fn epoch_byte(epoch: u64, i: u32) -> u8 {
    ((epoch >> (56 - 8 * i)) & 0xff) as u8
}

/// [GW-01] The layout: 0x47, version 1, the sector, the epoch with its
/// highest byte first, and a last byte that makes the exclusive or of all
/// twelve zero.
pub fn is_frame_of(f: [u8; FRAME_LEN], g: WireGrant) -> bool {
    f[0] == 0x47
        && f[1] == 1
        && f[2] == g.to
        && f[3] == epoch_byte(g.epoch, 0)
        && f[4] == epoch_byte(g.epoch, 1)
        && f[5] == epoch_byte(g.epoch, 2)
        && f[6] == epoch_byte(g.epoch, 3)
        && f[7] == epoch_byte(g.epoch, 4)
        && f[8] == epoch_byte(g.epoch, 5)
        && f[9] == epoch_byte(g.epoch, 6)
        && f[10] == epoch_byte(g.epoch, 7)
        && (f[0] ^ f[1] ^ f[2] ^ f[3] ^ f[4] ^ f[5] ^ f[6] ^ f[7] ^ f[8] ^ f[9] ^ f[10] ^ f[11]) == 0
}

/// [GW-01] What `encode` promises: the bytes have the layout above.
pub fn encode_post(g: WireGrant, r: [u8; FRAME_LEN]) -> bool {
    is_frame_of(r, g)
}

/// [GW-02] What `decode` promises: if it returns a grant, the bytes are that
/// grant's, and `any` other grant's bytes are never refused. `any` stands for
/// every grant.
pub fn decode_post(f: [u8; FRAME_LEN], any: WireGrant, r: Option<WireGrant>) -> bool {
    match r {
        Some(g) => is_frame_of(f, g),
        None => !is_frame_of(f, any),
    }
}

/// [GW-01] Reading back what was written gives the same grant.
pub fn round_trip(g: WireGrant, back: Option<WireGrant>) -> bool {
    back == Some(g)
}

/// [GW-03] A frame with one byte changed is refused.
pub fn damage_refused(r: Option<WireGrant>) -> bool {
    r.is_none()
}
