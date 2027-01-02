//! Trusted shell (TCB-01): bytes in, bytes out. Not proved; see `trusted.md`.
//!
//! The caller owns the network and the storage. It must store the whole
//! `Node` after every change and before it sends the bytes that change
//! produced (TCB-04): a sector that forgets what it has seen can accept an old
//! grant again.

use crate::spec::{Grant, Sector};
use crate::verified;
use control_grant_codec::codec::{decode, encode, WireGrant, FRAME_LEN};

/// Why a message was not acted on.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Refusal {
    /// [CG-08] The bytes are not a grant.
    NotAGrant,
    /// [CG-03] The grant is for another sector, old, or repeated.
    NotForNow,
}

/// One sector and the last grant it sent.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub struct Node {
    sector: Sector,
    last_sent: Option<[u8; FRAME_LEN]>,
}

impl Node {
    /// [CG-06] Start sector `id`. Exactly one sector may be `first` (TCB-04).
    pub fn start(id: u8, first: bool) -> Option<Node> {
        let sector = verified::start(id, first)?;
        Some(Node { sector, last_sent: None })
    }

    pub fn sector(&self) -> Sector {
        self.sector
    }

    /// [CG-02] [CG-08] Give control to sector `to`. Returns the bytes to send.
    pub fn give(&mut self, to: u8) -> Option<[u8; FRAME_LEN]> {
        let (after, grant) = verified::give(self.sector, to)?;
        let bytes = encode(WireGrant { to: grant.to, epoch: grant.epoch });
        self.sector = after;
        self.last_sent = Some(bytes);
        Some(bytes)
    }

    /// [CG-03] [CG-08] Act on bytes that arrived. A refusal changes nothing.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<(), Refusal> {
        let frame: &[u8; FRAME_LEN] = bytes.try_into().map_err(|_| Refusal::NotAGrant)?;
        let wire = decode(frame).ok_or(Refusal::NotAGrant)?;
        let grant = Grant { to: wire.to, epoch: wire.epoch };
        self.sector = verified::take(self.sector, grant).ok_or(Refusal::NotForNow)?;
        self.last_sent = None;
        Ok(())
    }

    /// [CG-05] [CG-08] The last grant sent, to send again in case it was lost.
    /// Repeating it is harmless. `None` once this sector has control back.
    pub fn resend(&self) -> Option<[u8; FRAME_LEN]> {
        self.last_sent
    }
}
