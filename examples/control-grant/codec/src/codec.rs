//! The code. A grant is 12 bytes:
//!
//! ```text
//! 0     1        2    3..=10                 11
//! 0x47  version  to   epoch (high byte first) check byte
//! ```
//!
//! [GW-04] Kani also checks that nothing here panics or overflows, for every
//! grant and every 12 bytes.

pub const FRAME_LEN: usize = 12;
pub const MARK: u8 = 0x47;
pub const VERSION: u8 = 1;

/// A grant as it travels: which sector gets control, and the epoch.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub struct WireGrant {
    pub to: u8,
    pub epoch: u64,
}

/// The check byte of a frame: all other bytes combined with exclusive or.
fn check_byte(f: &[u8; FRAME_LEN]) -> u8 {
    f[0] ^ f[1] ^ f[2] ^ f[3] ^ f[4] ^ f[5] ^ f[6] ^ f[7] ^ f[8] ^ f[9] ^ f[10]
}

/// Write a grant as bytes. [GW-01]
pub fn encode(g: WireGrant) -> [u8; FRAME_LEN] {
    let e = g.epoch.to_be_bytes();
    let mut f = [
        MARK, VERSION, g.to, e[0], e[1], e[2], e[3], e[4], e[5], e[6], e[7], 0,
    ];
    f[11] = check_byte(&f);
    f
}

/// Read a grant from bytes, or refuse them. [GW-01] [GW-02] [GW-03]
pub fn decode(f: &[u8; FRAME_LEN]) -> Option<WireGrant> {
    if f[0] != MARK || f[1] != VERSION || f[11] != check_byte(f) {
        return None;
    }
    let epoch = u64::from_be_bytes([f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10]]);
    Some(WireGrant { to: f[2], epoch })
}
