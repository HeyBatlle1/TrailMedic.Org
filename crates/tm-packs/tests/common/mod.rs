//! Shared test helpers. Everything here uses the neutral fixture pack.
#![allow(dead_code)]

use std::path::PathBuf;

use tm_engine::{
    Event, Intake, NodeData, NodeKind, Pack, PackData, ProtocolData, Session, View, apply,
};
use tm_packs::{SigningKey, load_dir};

pub fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pack")
}

pub fn fixture_data() -> PackData {
    load_dir(&fixture_dir()).expect("fixture pack loads")
}

pub fn fixture_pack() -> Pack {
    Pack::new(fixture_data()).expect("fixture pack validates")
}

/// A fixed test key. Tests make their own keys; none is ever committed as a file.
pub fn test_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

pub fn proto_mut<'a>(d: &'a mut PackData, id: &str) -> &'a mut ProtocolData {
    d.protocols
        .iter_mut()
        .find(|p| p.id == id)
        .expect("protocol exists")
}

pub fn node_mut<'a>(d: &'a mut PackData, id: &str) -> &'a mut NodeData {
    d.protocols
        .iter_mut()
        .flat_map(|p| p.nodes.iter_mut())
        .find(|n| n.id == id)
        .expect("node exists")
}

/// Intake where every field is answered with the "fine" value and no tags.
pub fn calm_intake() -> Intake {
    Intake {
        conscious: Some(true),
        breathing: Some(true),
        obvious_bleeding: Some(false),
        age_band: Some(tm_engine::AgeBand::Adult),
        tags: vec![],
        mechanism: None,
    }
}

pub fn ev_answer(node: &str, value: &str) -> Event {
    Event::Answer {
        node: node.into(),
        value: value.into(),
    }
}
pub fn ev_measure(node: &str, value: f64) -> Event {
    Event::Measure {
        node: node.into(),
        value,
    }
}
pub fn ev_done(node: &str) -> Event {
    Event::Done { node: node.into() }
}
pub fn ev_skip(node: &str) -> Event {
    Event::Skip { node: node.into() }
}

/// Apply a list of events after `Start(intake)`, panicking on the first error.
pub fn run(pack: &Pack, intake: Intake, events: &[Event]) -> (Session, View) {
    let mut session = Session::new(pack);
    let mut view = None;
    for ev in std::iter::once(Event::Start { intake }).chain(events.iter().cloned()) {
        let (s, v) =
            apply(pack, session, ev.clone()).unwrap_or_else(|e| panic!("event {ev:?}: {e}"));
        session = s;
        view = Some(v);
    }
    (session, view.expect("at least start"))
}

/// The valid events for the current step of `view`, in a fixed order.
pub fn valid_events(pack: &Pack, view: &View) -> Vec<Event> {
    let Some(cur) = &view.current else {
        return vec![];
    };
    let node = &cur.node;
    let mut out = Vec::new();
    match cur.kind {
        NodeKind::Question => {
            for a in &cur.answers {
                out.push(ev_answer(node, &a.value));
            }
        }
        NodeKind::Measure => {
            for v in [0.0, 9.0, 9.0004, 15.0, 30.4, 30.5, 120.0] {
                out.push(ev_measure(node, v));
            }
        }
        NodeKind::Action | NodeKind::Outcome => out.push(ev_done(node)),
    }
    out.push(ev_skip(node));
    let _ = pack;
    out
}
