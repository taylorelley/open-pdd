//! Replays executions of the design through the real code, bytes included.
//!
//! `traces/` holds executions of `../../design/grant.qnt` that `quint run`
//! chose at random (`../../verify.sh traces`). This tests the shell and the
//! message format against the design. The proof that the core follows the
//! design is in `../../link`.

use control_grant::shell::{Node, Refusal};
use control_grant::verified;
use control_grant_codec::codec::{encode, WireGrant};
use serde_json::Value;
use std::collections::BTreeSet;

/// A Quint integer.
fn int(v: &Value) -> u64 {
    v["#bigint"].as_str().unwrap().parse().unwrap()
}

/// What a step chose for the name `n`.
fn pick<'a>(state: &'a Value, n: &str) -> &'a Value {
    &state["mbt::nondetPicks"][n]["value"]
}

fn grant(v: &Value) -> WireGrant {
    WireGrant { to: int(&v["to"]) as u8, epoch: int(&v["epoch"]) }
}

/// The nodes hold exactly what the design's state says.
fn assert_same(nodes: &[Node], state: &Value, at: &str) {
    let control: BTreeSet<u64> =
        state["grant_8::grant::control"]["#set"].as_array().unwrap().iter().map(int).collect();
    for pair in state["grant_8::grant::seen"]["#map"].as_array().unwrap() {
        let id = int(&pair[0]);
        let s = nodes[id as usize].sector();
        assert_eq!(s.seen, int(&pair[1]), "{at}: seen of sector {id}");
        assert_eq!(s.control, control.contains(&id), "{at}: control of sector {id}");
    }
}

/// Every grant the design would refuse now is refused by every node.
fn assert_refusals(nodes: &[Node], state: &Value, at: &str) -> usize {
    let mut refused = 0;
    for g in state["grant_8::grant::grants"]["#set"].as_array().unwrap().iter().map(grant) {
        for node in nodes {
            let s = node.sector();
            if g.to == s.id && g.epoch > s.seen {
                continue; // the design would accept it
            }
            let mut copy = *node;
            assert_eq!(copy.receive(&encode(g)), Err(Refusal::NotForNow), "{at}: {g:?}");
            assert_eq!(copy, *node);
            refused += 1;
        }
    }
    refused
}

#[test]
fn cg08_the_code_does_what_the_design_does() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/traces");
    let (mut gives, mut takes, mut refused, mut files) = (0, 0, 0, 0);
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        files += 1;
        let trace: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let states = trace["states"].as_array().unwrap();
        let mut nodes: Vec<Node> = (0..8).map(|i| Node::start(i, i == 0).unwrap()).collect();
        for (i, state) in states.iter().enumerate() {
            let at = format!("{}, state {i}", path.display());
            match state["mbt::actionTaken"].as_str().unwrap() {
                "init" => assert_eq!(i, 0, "{at}"),
                "giveAny" => {
                    let (s, t) = (int(pick(state, "s")), int(pick(state, "t")));
                    let (_, sent) = verified::give(nodes[s as usize].sector(), t as u8).unwrap();
                    let bytes = nodes[s as usize].give(t as u8).expect(&at);
                    assert_eq!(bytes, encode(WireGrant { to: sent.to, epoch: sent.epoch }));
                    // The design sent this same grant.
                    let all = state["grant_8::grant::grants"]["#set"].as_array().unwrap();
                    assert!(all.iter().any(|g| encode(grant(g)) == bytes), "{at}");
                    gives += 1;
                }
                "takeAny" => {
                    let g = grant(pick(state, "g"));
                    nodes[g.to as usize].receive(&encode(g)).expect(&at);
                    takes += 1;
                }
                other => panic!("{at}: unknown action {other}"),
            }
            assert_same(&nodes, state, &at);
            refused += assert_refusals(&nodes, state, &at);
        }
    }
    // The traces must exercise all of it.
    assert!(files >= 10 && gives >= 100 && takes >= 100 && refused >= 1000);
}
