//! Binds [`GuardCheck`] to tm-guard's `check`, written against the plan's API:
//!
//! ```text
//! pub struct GuardContext<'a> { pub pack: &'a tm_engine::Pack, pub view: &'a tm_engine::View }
//! pub enum Verdict { Accept(ModelAnswer), Reject(Vec<Reason>) }
//! pub fn check(raw_model_output: &str, ctx: &GuardContext) -> Verdict;
//! impl Reason { pub fn code(&self) -> &str }   // stable snake_case
//! ```
//!
//! Compiled only with the `guard` feature, which needs the tm-guard crate (see the
//! note in this crate's Cargo.toml).

use crate::guard::Outcome;
use crate::guard_run::GuardCheck;

/// tm-guard itself.
pub struct TmGuard;

impl GuardCheck for TmGuard {
    fn check(&self, raw: &str, pack: &tm_engine::Pack, view: &tm_engine::View) -> Outcome {
        let ctx = tm_guard::GuardContext { pack, view };
        match tm_guard::check(raw, &ctx) {
            tm_guard::Verdict::Accept(_) => Outcome::Accept,
            tm_guard::Verdict::Reject(reasons) => {
                Outcome::Reject(reasons.iter().map(|r| r.code().to_string()).collect())
            }
        }
    }
}
