//! An attempt's `op` (§3.6): 16 bytes of SHA-256 over `cmd`, the canonical
//! args, `if_rev` and the target as given. A retry under the same id must
//! give the same `op`, or it is `conflict`. `wait_ms` and `deadline_ms` are
//! not in it: a retry may wait longer.
//!
//! The preimage is `control/op/1`, then each part after a NUL: `cmd`; the
//! args as compact JSON with every object's keys sorted (so `{"b":1,"a":2}`
//! and `{"a":2,"b":1}` are one op, in either of serde_json's map orders);
//! `if_rev` in decimal, or nothing; the [`Target`]'s JSON, whose key order
//! is fixed. The target is the one the flags made, so `--target 3fa91c/w1`
//! and `--desk 3fa91c --window w1` are one op, and so are `desktop-3fa91c`
//! and `3fa91c`. Numbers are written as serde_json writes them; no
//! command's args take a fraction (§3.1: str, int, bool, enum, id).

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use super::target::Target;
use crate::block::hex;
use crate::digest::sha256;
use crate::sorted_json;

/// The preimage's first part.
pub const TAG: &str = "control/op/1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Op([u8; 16]);

impl Op {
    pub fn of(cmd: &str, args: &Map<String, Value>, if_rev: Option<u64>, target: &Target) -> Op {
        let mut out = [0u8; 16];
        out.copy_from_slice(&sha256(&preimage(cmd, args, if_rev, target))[..16]);
        Op(out)
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// What [`Op::of`] hashes.
pub fn preimage(cmd: &str, args: &Map<String, Value>, if_rev: Option<u64>, target: &Target) -> Vec<u8> {
    let args = sorted_json(&Value::Object(args.clone()));
    let target = serde_json::to_string(target).expect("a target always serializes");
    let rev = if_rev.map(|r| r.to_string()).unwrap_or_default();
    [TAG, cmd, &args, &rev, &target].join("\0").into_bytes()
}

impl std::fmt::Display for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&hex(&self.0))
    }
}

impl Serialize for Op {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
