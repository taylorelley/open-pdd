//! open-pdd example: transition level from QNH text and transition altitude
//! (synthetic rule, not an operational procedure).
//!
//! * `spec` is the specification (Verus spec functions). It is reviewed at R2
//!   and then locked.
//! * The verified core and trusted shell are added at stage 4.

pub mod spec;
