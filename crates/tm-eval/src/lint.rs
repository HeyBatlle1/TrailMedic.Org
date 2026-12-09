//! Safety lint: dangerous or outdated advice that must never appear in pack text.
//!
//! Reads `packs/protocols/*.toml` as plain TOML (no engine, no pack build) and checks
//! every node's `text`, every answer `label` and `red_flag`, and the protocol `title`
//! against the patterns in `eval/forbidden.toml`.
//!
//! The matcher itself (negation handling, `allow` masks, scoping, the self-test) lives in
//! `tm_guard::forbidden`, so the pack lint and the model-output guard can never drift
//! apart. It is re-exported here unchanged.

use std::path::{Path, PathBuf};

pub use tm_guard::forbidden::{DEFAULT_NEGATION, Forbidden, NEGATED_LIST, Pattern};

/// One hit in a pack file.
#[derive(Debug, Clone, PartialEq)]
pub struct Violation {
    pub file: PathBuf,
    pub protocol: String,
    pub node: String,
    /// `text`, `answer[N].label`, `answer[N].red_flag` or `protocol.title`.
    pub field: String,
    pub pattern: String,
    pub snippet: String,
    pub why: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LintReport {
    pub files: usize,
    pub nodes: usize,
    pub texts: usize,
    pub violations: Vec<Violation>,
}

/// Lints every `*.toml` in `dir`. A missing directory or one with no files is an empty
/// report (packs may not exist yet); a file that is not valid TOML is an error.
pub fn lint_dir(dir: &Path, forbidden: &Forbidden) -> Result<LintReport, String> {
    let mut report = LintReport::default();
    if !dir.exists() {
        return Ok(report);
    }
    // Accept the pack root (`packs/`) as well as `packs/protocols/`: linting the root
    // alone would only see sources.toml and facts.toml and pass with nothing checked.
    let nested = dir.join("protocols");
    let dir = if nested.is_dir() {
        nested.as_path()
    } else {
        dir
    };
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    paths.sort();
    for path in paths {
        let src = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        lint_source(&path, &src, forbidden, &mut report)?;
    }
    Ok(report)
}

/// Lints one protocol file's source.
pub fn lint_source(
    path: &Path,
    src: &str,
    forbidden: &Forbidden,
    report: &mut LintReport,
) -> Result<(), String> {
    let table: toml::Table = src
        .parse()
        .map_err(|e| format!("{}: not valid TOML: {e}", path.display()))?;
    report.files += 1;
    let protocol = table
        .get("protocol")
        .and_then(|p| p.get("id"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let mut texts: Vec<(String, Option<String>, String, String)> = Vec::new(); // node, level, field, text
    if let Some(t) = table
        .get("protocol")
        .and_then(|p| p.get("title"))
        .and_then(|v| v.as_str())
    {
        texts.push(("(protocol)".into(), None, "protocol.title".into(), t.into()));
    }
    let nodes = table
        .get("node")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for n in &nodes {
        report.nodes += 1;
        let id = n
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("(no id)")
            .to_string();
        let level = n.get("level").and_then(|v| v.as_str()).map(str::to_string);
        if let Some(t) = n.get("text").and_then(|v| v.as_str()) {
            texts.push((id.clone(), level.clone(), "text".into(), t.into()));
        }
        let answers = n
            .get("answer")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        for (i, a) in answers.iter().enumerate() {
            for field in ["label", "red_flag"] {
                if let Some(t) = a.get(field).and_then(|v| v.as_str()) {
                    texts.push((
                        id.clone(),
                        level.clone(),
                        format!("answer[{i}].{field}"),
                        t.into(),
                    ));
                }
            }
        }
    }
    for (node, level, field, text) in texts {
        report.texts += 1;
        for (p, snippet) in forbidden.check(&protocol, level.as_deref(), &text) {
            report.violations.push(Violation {
                file: path.to_path_buf(),
                protocol: protocol.clone(),
                node: node.clone(),
                field: field.clone(),
                pattern: p.id.clone(),
                snippet,
                why: p.why.clone(),
            });
        }
    }
    Ok(())
}

/// Human-readable lint output.
pub fn render(report: &LintReport) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for v in &report.violations {
        let _ = writeln!(
            out,
            "{}: {} node {} {}: [{}] \"{}\"\n    why: {}",
            v.file.display(),
            v.protocol,
            v.node,
            v.field,
            v.pattern,
            v.snippet,
            v.why
        );
    }
    let _ = writeln!(
        out,
        "lint: {} file(s), {} node(s), {} text field(s), {} violation(s)",
        report.files,
        report.nodes,
        report.texts,
        report.violations.len()
    );
    out
}
