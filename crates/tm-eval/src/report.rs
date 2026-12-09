//! Plain-text pass/fail table for scenario runs.

use std::fmt::Write;

use crate::runner::RunReport;

/// Renders the results as a table, then every failure, then the open clinical questions.
pub fn render(reports: &[RunReport]) -> String {
    let w = reports
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(8)
        .max(8);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<w$}  {:<6}  {:<8}  {:<5}  {:>5}  PROTOCOLS",
        "SCENARIO", "RESULT", "SEVERITY", "EVAC", "STEPS"
    );
    for r in reports {
        let _ = writeln!(
            out,
            "{:<w$}  {:<6}  {:<8}  {:<5}  {:>5}  {}",
            r.name,
            if r.passed() { "PASS" } else { "FAIL" },
            r.severity.map_or("-".into(), |s| s.to_string()),
            r.evacuate.map_or("-".into(), |e| e.to_string()),
            r.steps,
            r.protocols.join(" > ")
        );
    }
    let failed: Vec<&RunReport> = reports.iter().filter(|r| !r.passed()).collect();
    let _ = writeln!(
        out,
        "\n{} passed, {} failed",
        reports.len() - failed.len(),
        failed.len()
    );
    if !failed.is_empty() {
        let _ = writeln!(out, "\nFAILURES");
        for r in failed {
            let _ = writeln!(out, "  {}", r.name);
            for f in &r.failures {
                let _ = writeln!(out, "    - {f}");
            }
            if !r.transcript.is_empty() {
                let _ = writeln!(out, "    transcript:");
                for t in &r.transcript {
                    let _ = writeln!(out, "      {}", t.response);
                }
            }
        }
    }
    let review: Vec<&RunReport> = reports
        .iter()
        .filter(|r| !r.clinical_review.is_empty())
        .collect();
    if !review.is_empty() {
        let _ = writeln!(out, "\nFOR CLINICAL REVIEW (not asserted)");
        for r in review {
            for q in &r.clinical_review {
                let _ = writeln!(out, "  {}: {q}", r.name);
            }
        }
    }
    out
}
