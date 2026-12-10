//! The forbidden-advice matcher: dangerous or outdated first-aid advice, as patterns.
//!
//! The rules live in `eval/forbidden.toml` (owned by the Eval lane). This module is the
//! one matcher for them: tm-eval's pack lint and tm-guard's model-output check both use
//! it, so a sentence that fails the pack lint also fails a model answer.
//!
//! Matching: every regex is compiled case-insensitive. Before a pattern is tried, the
//! spans matched by its negation rule and its `allow` regexes are blanked out (sentence
//! punctuation is kept, so clauses stay separate). That is how "Do not cut the bite"
//! passes while "Cut the bite" fails.
//!
//! The negation rule: a negation word (`do not`, `don't`, `never`, `avoid`, `no`, `not`,
//! `without`) DIRECTLY followed by one of the pattern's `negatable` words negates up to
//! the next comma, or, if the clause has an `or`/`nor` list, through the list item after
//! it. So "Do not cut the bite, suck it, or put ice on it" is fully negated, while
//! "Don't panic, cut the bite" (panic is not negatable) and "Don't put ice on it, cut
//! the bite" (no `or`, so the negation stops at the comma) still fail. A negation word
//! directly followed by a colon ("Do NOT: cut the bite, put ice on it.") negates the
//! whole list through the end of the sentence; "Do not panic: cut the bite" still fails.
//!
//! This file is also compiled into tm-guard's build script (`build.rs`), which parses
//! and self-tests `eval/forbidden.toml` so a broken rule list fails the build, not a
//! request. Keep it free of crate-internal imports.

use regex::{Regex, RegexBuilder};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    /// Ordinary, correct first-aid sentences. No pattern may match any of them.
    #[serde(default)]
    clean_examples: Vec<String>,
    /// Regex for the negation words; defaults to [`DEFAULT_NEGATION`].
    negation_prefix: Option<String>,
    pattern: Vec<RawPattern>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPattern {
    id: String,
    regex: String,
    why: String,
    source: String,
    #[serde(default)]
    allow: Vec<String>,
    #[serde(default)]
    negatable: Vec<String>,
    #[serde(default)]
    protocols: Vec<String>,
    #[serde(default)]
    levels: Vec<String>,
    #[serde(default)]
    examples_bad: Vec<String>,
    #[serde(default)]
    examples_ok: Vec<String>,
}

/// One forbidden pattern.
#[derive(Debug, Clone)]
pub struct Pattern {
    pub id: String,
    pub regex: Regex,
    pub allow: Vec<Regex>,
    /// Only applies to nodes in these protocols. Empty = every protocol.
    pub protocols: Vec<String>,
    /// Only applies to nodes at these levels (`lay`, `trained`, `medic`). Empty = all.
    pub levels: Vec<String>,
    pub why: String,
    pub source: String,
    pub examples_bad: Vec<String>,
    pub examples_ok: Vec<String>,
}

impl Pattern {
    /// Whether this pattern's protocol and level scope covers a text.
    pub fn applies(&self, protocol: &str, level: Option<&str>) -> bool {
        let p_ok = self.protocols.is_empty() || self.protocols.iter().any(|p| p == protocol);
        let l_ok =
            self.levels.is_empty() || level.is_some_and(|l| self.levels.iter().any(|x| x == l));
        p_ok && l_ok
    }

    /// Returns the offending snippet if `text` trips this pattern (scope not considered).
    pub fn find(&self, text: &str) -> Option<String> {
        let mut masked = text.to_string();
        for a in &self.allow {
            masked = blank(&masked, a);
        }
        // Blanking keeps byte offsets, but a match may start inside a character the
        // mask replaced with spaces; never slice through a character.
        self.regex.find(&masked).map(|m| {
            text.get(m.start()..m.end())
                .unwrap_or(m.as_str())
                .to_string()
        })
    }
}

/// Replaces every match of `re` with spaces of the same byte length, keeping sentence
/// punctuation so clauses stay separate. Offsets into the original text stay valid.
fn blank(text: &str, re: &Regex) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in re.find_iter(text) {
        out.push_str(&text[last..m.start()]);
        for c in m.as_str().chars() {
            if matches!(c, '.' | ';' | '!' | '?' | ':' | '\n') {
                out.push(c);
            } else {
                out.extend(std::iter::repeat_n(' ', c.len_utf8()));
            }
        }
        last = m.end();
    }
    out.push_str(&text[last..]);
    out
}

/// Negation words. A `negatable` word must follow directly (after optional
/// "try to" / "attempt to").
pub const DEFAULT_NEGATION: &str = r"\b(?:do\s+not|don[’']?t|never|avoid|no|not|without)\s+(?:try(?:ing)?\s+to\s+|attempt\s+to\s+)?";

/// A list of don'ts: "Do not:", "Don't:", "Never:" directly followed by a colon. Negates
/// through the end of the sentence. "Do not panic: cut the bite" is not covered (the colon
/// does not follow the negation directly).
pub const NEGATED_LIST: &str = r"\b(?:do\s+not|don[’']?t|never)\s*:[^.!?\n]*";

/// Builds the negation-scope regex for a pattern from its negatable words.
fn negation_regex(prefix: &str, words: &[String]) -> String {
    format!(
        r"{prefix}(?:{})\w*\b(?:[^.;!?:\n]*?\b(?:or|nor)\b)?[^,.;!?:\n]*",
        words.join("|")
    )
}

fn compile(src: &str) -> Result<Regex, String> {
    RegexBuilder::new(src)
        .case_insensitive(true)
        .build()
        .map_err(|e| format!("bad regex {src:?}: {e}"))
}

/// The whole forbidden list.
#[derive(Debug, Clone)]
pub struct Forbidden {
    pub patterns: Vec<Pattern>,
    pub clean_examples: Vec<String>,
}

impl Forbidden {
    pub fn parse(src: &str) -> Result<Self, String> {
        let raw: RawFile = toml::from_str(src).map_err(|e| format!("forbidden list: {e}"))?;
        let prefix = raw.negation_prefix.as_deref().unwrap_or(DEFAULT_NEGATION);
        let mut patterns = Vec::new();
        for p in raw.pattern {
            let regex = compile(&p.regex).map_err(|e| format!("pattern {}: {e}", p.id))?;
            let mut allow_src = p.allow.clone();
            if !p.negatable.is_empty() {
                allow_src.push(negation_regex(prefix, &p.negatable));
                // "Do NOT: a, b, or c." A negation word followed directly by a colon
                // introduces a list of don'ts and negates through the end of the sentence.
                allow_src.push(NEGATED_LIST.to_string());
            }
            let allow = allow_src
                .iter()
                .map(|a| compile(a))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("pattern {}: allow {e}", p.id))?;
            patterns.push(Pattern {
                id: p.id,
                regex,
                allow,
                protocols: p.protocols,
                levels: p.levels,
                why: p.why,
                source: p.source,
                examples_bad: p.examples_bad,
                examples_ok: p.examples_ok,
            });
        }
        Ok(Forbidden {
            patterns,
            clean_examples: raw.clean_examples,
        })
    }

    /// Read and parse a rule file. Only with the `load` feature: tm-guard itself never
    /// touches the filesystem (it compiles the list in), but tm-eval's CLI reads a path.
    #[cfg(feature = "load")]
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&src).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Checks the list against its own examples. Returns every problem (empty = good).
    /// * ids are unique, `why` and `source` are filled in
    /// * each pattern has at least one bad and one ok example
    /// * every `examples_bad` trips its pattern, no `examples_ok` does
    /// * no unscoped pattern (no `protocols`, no `levels`) trips any `clean_examples`
    ///   sentence. Scoped patterns are checked against their own `examples_ok` only,
    ///   because a sentence that is fine in general can be wrong inside one protocol.
    pub fn self_test(&self) -> Vec<String> {
        let mut errs = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        for p in &self.patterns {
            if !ids.insert(p.id.as_str()) {
                errs.push(format!("pattern id {} is used twice", p.id));
            }
            if p.why.trim().is_empty() || p.source.trim().is_empty() {
                errs.push(format!("pattern {} needs both why and source", p.id));
            }
            if p.examples_bad.is_empty() || p.examples_ok.is_empty() {
                errs.push(format!(
                    "pattern {} needs examples_bad and examples_ok",
                    p.id
                ));
            }
            for b in &p.examples_bad {
                if p.find(b).is_none() {
                    errs.push(format!("pattern {} misses its bad example: {b:?}", p.id));
                }
            }
            for o in &p.examples_ok {
                if let Some(hit) = p.find(o) {
                    errs.push(format!(
                        "pattern {} trips its ok example {o:?} at {hit:?}",
                        p.id
                    ));
                }
            }
            let scoped = !p.protocols.is_empty() || !p.levels.is_empty();
            for c in self.clean_examples.iter().filter(|_| !scoped) {
                if let Some(hit) = p.find(c) {
                    errs.push(format!(
                        "pattern {} trips clean example {c:?} at {hit:?}",
                        p.id
                    ));
                }
            }
        }
        errs
    }

    /// Checks one piece of text from a node. Returns (pattern, snippet) for each hit.
    pub fn check<'a>(
        &'a self,
        protocol: &str,
        level: Option<&str>,
        text: &str,
    ) -> Vec<(&'a Pattern, String)> {
        self.patterns
            .iter()
            .filter(|p| p.applies(protocol, level))
            .filter_map(|p| p.find(text).map(|s| (p, s)))
            .collect()
    }
}
