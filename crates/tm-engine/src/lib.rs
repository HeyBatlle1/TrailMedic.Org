//! tm-engine: the TrailMedic protocol engine.
//!
//! A pure library: no I/O, no clock, no randomness. Given a validated [`Pack`] and a
//! [`Session`] (an append-only list of [`Event`]s) it computes the [`View`] the UI
//! draws. Same pack + same events = same View, byte for byte.
//!
//! See README.md in this crate for how each piece works and why.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod canonical;
mod engine;
mod error;
pub mod model;
pub mod pack;
mod session;
mod view;

pub use engine::{MAX_INTAKE_TAGS, MAX_MECHANISM_BYTES, fmt_milli, intake_tags, to_milli};
pub use error::EngineError;
pub use model::*;
pub use pack::{
    Body, ErrorKind, Node, PRIMARY_SURVEY, Pack, Protocol, Recheck, ValidationError,
    ValidationErrors,
};
pub use session::{AgeBand, Event, Intake, Session};
pub use view::{AnswerView, CiteView, CurrentView, TrailEvent, TrailItem, View};

/// Version of this engine, recorded in every session and View.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Recompute the View for a whole session.
///
/// Fails if the session belongs to another pack, has no events, or any event is
/// invalid (the error says which one).
pub fn replay(pack: &Pack, session: &Session) -> Result<View, EngineError> {
    if session.events.is_empty() {
        check_pack(pack, session)?;
        return Err(EngineError::NotStarted);
    }
    Ok(run(pack, session)?.view())
}

/// Append one event to a session and return the new session and its View.
///
/// The event is checked against the state the existing events produce; a rejected
/// event leaves nothing changed (the caller keeps its copy of the old session).
/// `apply` is defined as "replay, then one more step", so `replay` of the returned
/// session always equals the returned View.
pub fn apply(pack: &Pack, mut session: Session, ev: Event) -> Result<(Session, View), EngineError> {
    let mut r = run(pack, &session)?;
    r.step(&ev)?;
    let view = r.view();
    session.events.push(ev);
    Ok((session, view))
}

/// Start a new session: an empty session plus the `Start` event.
pub fn start(pack: &Pack, intake: Intake) -> Result<(Session, View), EngineError> {
    apply(pack, Session::new(pack), Event::Start { intake })
}

fn check_pack(pack: &Pack, session: &Session) -> Result<(), EngineError> {
    if session.pack_hash != pack.hash() {
        return Err(EngineError::PackMismatch {
            session: session.pack_hash.clone(),
            pack: pack.hash().to_string(),
        });
    }
    Ok(())
}

fn run<'p>(pack: &'p Pack, session: &Session) -> Result<engine::Run<'p>, EngineError> {
    check_pack(pack, session)?;
    let mut r = engine::Run::new(pack);
    for (index, ev) in session.events.iter().enumerate() {
        r.step(ev).map_err(|e| EngineError::AtEvent {
            index,
            error: Box::new(e),
        })?;
    }
    Ok(r)
}
