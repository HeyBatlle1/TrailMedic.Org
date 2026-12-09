//! Adapter from tm-engine to tm-eval's [`Engine`] trait. Compiled only with the
//! `engine` feature. INTEGRATOR: replace the `todo!()` bodies once tm-engine has landed.
//!
//! What to write (about 60 lines):
//!
//! 1. `load`: read the compiled pack JSON at `path` and build a `tm_engine::Pack`
//!    (tests may use the `dev-unsigned` feature of tm-engine).
//! 2. `start`: convert [`crate::Intake`] into `tm_engine::Intake` (same fields; map
//!    `AgeBand`), create an empty `Session`, call
//!    `tm_engine::apply(&pack, session, Event::Start(intake))`, keep the returned session,
//!    and convert the View (step 4).
//! 3. `respond`: map [`Response`] to `tm_engine::Event`
//!    (`Answer{node,value}`, `Measure{node,value}`, `Done{node}`, `Skip{node}`),
//!    call `apply` with the kept session, keep the new session, convert the View.
//! 4. View conversion: `severity_level` -> [`crate::Severity`], `evacuate` ->
//!    [`crate::Evacuate`] (`null` -> `None`), `red_flags` as is, and `current` ->
//!    [`crate::Step`]. The plan's View does not carry the node's protocol id or its
//!    `asks` fact; look both up in the pack by node id (or add them to tm-engine's View,
//!    which the eval lane asked for). `answers` = the node's answer values. When the
//!    engine has nothing left to show, return `current: None`.
//!
//! Then `cargo test -p tm-eval --features engine -- --ignored` runs every scenario, and
//! `cargo run -p tm-eval --features engine -- run --pack <compiled.json>` prints the table.

use std::path::Path;

use crate::engine::{Engine, EngineFailure, Response, View};
use crate::scenario::Intake;

pub struct TmEngineAdapter {
    // pack: tm_engine::Pack,
    // session: Option<tm_engine::Session>,
}

impl TmEngineAdapter {
    pub fn load(path: &Path) -> Result<Self, String> {
        let _ = path;
        todo!("integrator: load a compiled pack into tm_engine::Pack")
    }
}

impl Engine for TmEngineAdapter {
    fn start(&mut self, intake: &Intake) -> Result<View, EngineFailure> {
        let _ = intake;
        todo!("integrator: tm_engine::apply(Start) and convert the View")
    }

    fn respond(&mut self, response: &Response) -> Result<View, EngineFailure> {
        let _ = response;
        todo!("integrator: tm_engine::apply(event) and convert the View")
    }
}
