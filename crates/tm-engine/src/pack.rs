//! A validated pack: the only kind of pack the engine will run.
//!
//! `Pack::new` takes the wire-format [`PackData`], checks every rule in the plan, and
//! either returns a `Pack` whose invariants the engine can rely on, or the full list of
//! problems (all of them at once, so a pack author fixes a file in one pass).
//!
//! Validation lives here, in the engine, rather than only in the build tool, so the
//! same checks run twice: when `tm-pack build` compiles a pack and again whenever a
//! device loads one. A pack produced by an older or buggy build tool cannot sneak a
//! dangling `next` past the engine.
//!
//! Signature checking is *not* here: the engine has no keys and does no I/O. The loader
//! (tm-packs) verifies the signature and then calls `Pack::new`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use sha2::{Digest, Sha256};

use crate::canonical::to_canonical_bytes;
use crate::model::*;

/// The protocol that always runs first.
pub const PRIMARY_SURVEY: &str = "primary_survey";
/// Upper bound on `max_visits`, so a typo cannot make a loop effectively endless.
pub const MAX_VISITS_LIMIT: u32 = 50;
/// Upper bound on id and tag length.
pub const MAX_ID_LEN: usize = 64;

/// A validated, hashed pack.
#[derive(Debug, Clone)]
pub struct Pack {
    hash: String,
    data: PackData,
    sources: BTreeMap<String, SourceData>,
    facts: BTreeMap<String, FactData>,
    protocols: BTreeMap<String, Protocol>,
    nodes: BTreeMap<String, Node>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Protocol {
    pub id: String,
    pub title: String,
    pub version: u32,
    pub entry: String,
    pub triggers: Vec<String>,
    pub priority: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recheck {
    pub max_visits: u32,
    pub after_max: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub protocol: String,
    pub text: String,
    pub level: Level,
    pub review: Review,
    pub cite: Vec<CiteData>,
    pub recheck: Option<Recheck>,
    pub body: Body,
}

impl Node {
    pub fn kind(&self) -> NodeKind {
        match self.body {
            Body::Question { .. } => NodeKind::Question,
            Body::Measure { .. } => NodeKind::Measure,
            Body::Action { .. } => NodeKind::Action,
            Body::Outcome { .. } => NodeKind::Outcome,
        }
    }
}

/// What a node does, by kind. Each variant only carries fields that kind may have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Question {
        asks: String,
        answers: Vec<AnswerData>,
        /// Index into `answers` of the `unsure` answer (what `Skip` means).
        unsure: usize,
    },
    Measure {
        asks: String,
        unit: String,
        ranges: Vec<RangeData>,
        /// Index into `ranges` of the worst-case range (what `Skip` means).
        worst: usize,
    },
    Action {
        next: String,
        bucket: Bucket,
    },
    Outcome {
        evacuate: Evacuate,
    },
}

impl Pack {
    /// Validate `data` and compute its hash. Returns every problem found.
    pub fn new(data: PackData) -> Result<Pack, ValidationErrors> {
        let built = Validator::default().run(&data)?;
        let bytes = to_canonical_bytes(&data).map_err(|e| {
            ValidationErrors(vec![ValidationError {
                at: "pack".into(),
                kind: ErrorKind::NotCanonical(e.to_string()),
            }])
        })?;
        let hash = hex::encode(Sha256::digest(&bytes));
        Ok(Pack {
            hash,
            data,
            sources: built.sources,
            facts: built.facts,
            protocols: built.protocols,
            nodes: built.nodes,
        })
    }

    /// Lowercase hex SHA-256 of the canonical JSON of the pack content.
    pub fn hash(&self) -> &str {
        &self.hash
    }

    /// The wire-format content this pack was built from.
    pub fn data(&self) -> &PackData {
        &self.data
    }

    /// The canonical JSON bytes the hash is computed over.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        // Cannot fail: `new` already produced these bytes from the same data.
        to_canonical_bytes(&self.data).unwrap_or_default()
    }

    pub fn source(&self, id: &str) -> Option<&SourceData> {
        self.sources.get(id)
    }
    pub fn fact(&self, key: &str) -> Option<&FactData> {
        self.facts.get(key)
    }
    pub fn protocol(&self, id: &str) -> Option<&Protocol> {
        self.protocols.get(id)
    }
    /// Protocols in id order.
    pub fn protocols(&self) -> impl Iterator<Item = &Protocol> {
        self.protocols.values()
    }
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.get(id)
    }
    /// Nodes in id order.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }
}

// ---------------------------------------------------------------------------------
// Errors

/// One validation problem and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    /// Human-readable location, e.g. `protocol hemorrhage / node hem_pressure`.
    pub at: String,
    pub kind: ErrorKind,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.kind)
    }
}

/// Every problem found in a pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationErrors(pub Vec<ValidationError>);

impl ValidationErrors {
    pub fn kinds(&self) -> impl Iterator<Item = &ErrorKind> {
        self.0.iter().map(|e| &e.kind)
    }
}

impl fmt::Display for ValidationErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} problem(s) in pack:", self.0.len())?;
        for e in &self.0 {
            writeln!(f, "  - {e}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ValidationErrors {}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorKind {
    #[error("pack format {found} is not supported (this engine reads format {supported})")]
    UnsupportedFormat { found: u32, supported: u32 },
    #[error("{what} `{id}` is not allowed (allowed characters: {allowed}, at most {max} long)", max = MAX_ID_LEN)]
    BadId {
        what: &'static str,
        id: String,
        allowed: &'static str,
    },
    #[error("{what} `{id}` is defined more than once")]
    DuplicateId { what: &'static str, id: String },
    #[error("`{0}` is empty")]
    EmptyText(&'static str),
    #[error("required field `{0}` is missing")]
    MissingField(&'static str),
    #[error("field `{0}` is not allowed here")]
    UnexpectedField(&'static str),
    #[error("no citation: every node needs at least one `cite`")]
    NoCitation,
    #[error("cites unknown source `{0}`")]
    UnknownSource(String),
    #[error("asks unknown fact `{0}`")]
    UnknownFact(String),
    #[error("fact `{fact}` is a {found:?} fact; a {node:?} node needs {expected}")]
    FactKindMismatch {
        fact: String,
        found: FactKind,
        node: NodeKind,
        expected: &'static str,
    },
    #[error("unit `{node}` does not match the fact's unit `{fact}`")]
    UnitMismatch { node: String, fact: String },
    #[error("answer `{0}` appears more than once")]
    DuplicateAnswer(String),
    #[error(
        "answers must cover the fact's values exactly; missing {missing:?}, not allowed {unexpected:?}"
    )]
    AnswerValues {
        missing: Vec<String>,
        unexpected: Vec<String>,
    },
    #[error("question has no `unsure` answer")]
    MissingUnsure,
    #[error("more than one answer or range is marked `worst = true`")]
    MultipleWorst,
    #[error(
        "cannot tell which answer or range is the worst case: give one a strictly higher severity or mark it `worst = true`"
    )]
    AmbiguousWorst,
    #[error("`unsure` cannot itself be marked worst")]
    UnsureMarkedWorst,
    #[error(
        "`unsure` goes to `{found}` but the worst answer goes to `{expected}`; unsure must route like the worst answer"
    )]
    UnsureRouting { expected: String, found: String },
    #[error("`unsure` has severity {found:?}, lower than the worst answer's {expected:?}")]
    UnsureSeverity {
        expected: Option<Severity>,
        found: Option<Severity>,
    },
    #[error("`unsure` must add the same tags as the worst answer; missing {0:?}")]
    UnsureTags(Vec<String>),
    #[error("tag `{0}` is not allowed (allowed characters: a-z 0-9 _ : . -)")]
    BadTag(String),
    #[error("enum value `{0}` is not allowed (allowed characters: a-z 0-9 _, and not `unsure`)")]
    BadEnumValue(String),
    #[error("range has min greater than max")]
    RangeOrder,
    #[error("range with no min and no max must be last; ranges after it can never match")]
    UnreachableRange,
    #[error("last range must have no min and no max, so every measured value matches something")]
    NoCatchAll,
    #[error("`next` points at `{0}`, which does not exist")]
    UnresolvedNext(String),
    #[error("`next` points at `{0}`, which belongs to another protocol")]
    CrossProtocolNext(String),
    #[error("node `{0}` cannot be reached from the protocol's entry")]
    Unreachable(String),
    #[error(
        "unbounded loop among {0:?}: every loop must pass through a node with `recheck = true` and `max_visits`, and that node's `after_max` must lead out of the loop"
    )]
    Cycle(Vec<String>),
    #[error("protocol has no outcome node")]
    NoOutcome,
    #[error("node `{0}` can never reach an outcome")]
    CannotReachOutcome(String),
    #[error("recheck: {0}")]
    BadRecheck(&'static str),
    #[error("pack has no `primary_survey` protocol")]
    MissingPrimarySurvey,
    #[error("`primary_survey` must have priority 0")]
    PrimarySurveyPriority,
    #[error("priority 0 is reserved for `primary_survey`")]
    PriorityZeroReserved,
    #[error("version must be at least 1")]
    BadVersion,
    #[error("pack content is not canonical: {0}")]
    NotCanonical(String),
}

// ---------------------------------------------------------------------------------
// Character sets

fn charset_ok(s: &str, extra: &[u8]) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID_LEN
        && s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || extra.contains(&b)
        })
}

/// Node and protocol ids: `[a-z0-9_]+`.
pub fn is_valid_id(s: &str) -> bool {
    charset_ok(s, &[])
}
/// Source ids may also use `-` and `.` (e.g. `ranger-hb-2017`).
pub fn is_valid_source_id(s: &str) -> bool {
    charset_ok(s, b"-.")
}
/// Fact keys are dotted: `bleeding.severe`.
pub fn is_valid_fact_key(s: &str) -> bool {
    charset_ok(s, b".")
}
/// Tags look like `injury:bleeding`.
pub fn is_valid_tag(s: &str) -> bool {
    charset_ok(s, b":.-")
}

const ID_CHARS: &str = "a-z 0-9 _";
const SOURCE_CHARS: &str = "a-z 0-9 _ - .";
const FACT_CHARS: &str = "a-z 0-9 _ .";

// ---------------------------------------------------------------------------------
// Validator

#[derive(Default)]
struct Validator {
    errors: Vec<ValidationError>,
}

struct Built {
    sources: BTreeMap<String, SourceData>,
    facts: BTreeMap<String, FactData>,
    protocols: BTreeMap<String, Protocol>,
    nodes: BTreeMap<String, Node>,
}

impl Validator {
    fn err(&mut self, at: impl Into<String>, kind: ErrorKind) {
        self.errors.push(ValidationError {
            at: at.into(),
            kind,
        });
    }

    fn run(mut self, data: &PackData) -> Result<Built, ValidationErrors> {
        if data.format != PACK_FORMAT {
            self.err(
                "pack",
                ErrorKind::UnsupportedFormat {
                    found: data.format,
                    supported: PACK_FORMAT,
                },
            );
        }

        let sources = self.sources(&data.sources);
        let facts = self.facts(&data.facts);

        // Protocol headers and the pack-wide node index (ids unique per pack).
        let mut protocols = BTreeMap::new();
        let mut node_owner: BTreeMap<&str, &str> = BTreeMap::new();
        for p in &data.protocols {
            let at = format!("protocol {}", p.id);
            if !is_valid_id(&p.id) {
                self.err(
                    &at,
                    ErrorKind::BadId {
                        what: "protocol id",
                        id: p.id.clone(),
                        allowed: ID_CHARS,
                    },
                );
            }
            if p.title.trim().is_empty() {
                self.err(&at, ErrorKind::EmptyText("title"));
            }
            if p.version == 0 {
                self.err(&at, ErrorKind::BadVersion);
            }
            for t in &p.triggers {
                if !is_valid_tag(t) {
                    self.err(&at, ErrorKind::BadTag(t.clone()));
                }
            }
            if p.id == PRIMARY_SURVEY && p.priority != 0 {
                self.err(&at, ErrorKind::PrimarySurveyPriority);
            }
            if p.id != PRIMARY_SURVEY && p.priority == 0 {
                self.err(&at, ErrorKind::PriorityZeroReserved);
            }
            let proto = Protocol {
                id: p.id.clone(),
                title: p.title.clone(),
                version: p.version,
                entry: p.entry.clone(),
                triggers: p.triggers.clone(),
                priority: p.priority,
            };
            if protocols.insert(p.id.clone(), proto).is_some() {
                self.err(
                    &at,
                    ErrorKind::DuplicateId {
                        what: "protocol",
                        id: p.id.clone(),
                    },
                );
            }
            for n in &p.nodes {
                if !is_valid_id(&n.id) {
                    self.err(
                        format!("{at} / node {}", n.id),
                        ErrorKind::BadId {
                            what: "node id",
                            id: n.id.clone(),
                            allowed: ID_CHARS,
                        },
                    );
                }
                if node_owner.insert(&n.id, &p.id).is_some() {
                    self.err(
                        format!("{at} / node {}", n.id),
                        ErrorKind::DuplicateId {
                            what: "node",
                            id: n.id.clone(),
                        },
                    );
                }
            }
        }
        if !protocols.contains_key(PRIMARY_SURVEY) {
            self.err("pack", ErrorKind::MissingPrimarySurvey);
        }

        // Nodes, field by field.
        let mut nodes = BTreeMap::new();
        for p in &data.protocols {
            for n in &p.nodes {
                if let Some(node) = self.node(p, n, &sources, &facts) {
                    nodes.insert(n.id.clone(), node);
                }
            }
        }

        // Graph rules, per protocol.
        for p in &data.protocols {
            self.graph(p, &node_owner);
        }

        if self.errors.is_empty() {
            Ok(Built {
                sources,
                facts,
                protocols,
                nodes,
            })
        } else {
            Err(ValidationErrors(self.errors))
        }
    }

    fn sources(&mut self, list: &[SourceData]) -> BTreeMap<String, SourceData> {
        let mut out = BTreeMap::new();
        for s in list {
            let at = format!("source {}", s.id);
            if !is_valid_source_id(&s.id) {
                self.err(
                    &at,
                    ErrorKind::BadId {
                        what: "source id",
                        id: s.id.clone(),
                        allowed: SOURCE_CHARS,
                    },
                );
            }
            if s.title.trim().is_empty() {
                self.err(&at, ErrorKind::EmptyText("title"));
            }
            if out.insert(s.id.clone(), s.clone()).is_some() {
                self.err(
                    &at,
                    ErrorKind::DuplicateId {
                        what: "source",
                        id: s.id.clone(),
                    },
                );
            }
        }
        out
    }

    fn facts(&mut self, list: &[FactData]) -> BTreeMap<String, FactData> {
        let mut out = BTreeMap::new();
        for f in list {
            let at = format!("fact {}", f.key);
            if !is_valid_fact_key(&f.key) {
                self.err(
                    &at,
                    ErrorKind::BadId {
                        what: "fact key",
                        id: f.key.clone(),
                        allowed: FACT_CHARS,
                    },
                );
            }
            if f.text.trim().is_empty() {
                self.err(&at, ErrorKind::EmptyText("text"));
            }
            match f.kind {
                FactKind::Bool => {
                    if !f.values.is_empty() {
                        self.err(&at, ErrorKind::UnexpectedField("values"));
                    }
                    if f.unit.is_some() {
                        self.err(&at, ErrorKind::UnexpectedField("unit"));
                    }
                }
                FactKind::Enum => {
                    if f.values.is_empty() {
                        self.err(&at, ErrorKind::MissingField("values"));
                    }
                    let mut seen = BTreeSet::new();
                    for v in &f.values {
                        if !is_valid_id(v) || v == "unsure" {
                            self.err(&at, ErrorKind::BadEnumValue(v.clone()));
                        }
                        if !seen.insert(v) {
                            self.err(
                                &at,
                                ErrorKind::DuplicateId {
                                    what: "enum value",
                                    id: v.clone(),
                                },
                            );
                        }
                    }
                    if f.unit.is_some() {
                        self.err(&at, ErrorKind::UnexpectedField("unit"));
                    }
                }
                FactKind::Number => {
                    match &f.unit {
                        None => self.err(&at, ErrorKind::MissingField("unit")),
                        Some(u) if u.trim().is_empty() => {
                            self.err(&at, ErrorKind::EmptyText("unit"))
                        }
                        Some(_) => {}
                    }
                    if !f.values.is_empty() {
                        self.err(&at, ErrorKind::UnexpectedField("values"));
                    }
                }
            }
            if out.insert(f.key.clone(), f.clone()).is_some() {
                self.err(
                    &at,
                    ErrorKind::DuplicateId {
                        what: "fact",
                        id: f.key.clone(),
                    },
                );
            }
        }
        out
    }

    /// Field-level checks for one node. Returns the typed node if it is well formed.
    fn node(
        &mut self,
        p: &ProtocolData,
        n: &NodeData,
        sources: &BTreeMap<String, SourceData>,
        facts: &BTreeMap<String, FactData>,
    ) -> Option<Node> {
        let at = format!("protocol {} / node {}", p.id, n.id);
        let before = self.errors.len();

        if n.text.trim().is_empty() {
            self.err(&at, ErrorKind::EmptyText("text"));
        }
        if n.level.is_none() {
            self.err(&at, ErrorKind::MissingField("level"));
        }
        if n.review.is_none() {
            self.err(&at, ErrorKind::MissingField("review"));
        }
        if n.cite.is_empty() {
            self.err(&at, ErrorKind::NoCitation);
        }
        for c in &n.cite {
            if !sources.contains_key(&c.source) {
                self.err(&at, ErrorKind::UnknownSource(c.source.clone()));
            }
            if c.locator.trim().is_empty() {
                self.err(&at, ErrorKind::EmptyText("locator"));
            }
        }

        // Recheck fields.
        let mut recheck = None;
        if n.recheck {
            if n.kind == NodeKind::Outcome {
                self.err(
                    &at,
                    ErrorKind::BadRecheck("an outcome cannot be a recheck node"),
                );
            }
            match n.max_visits {
                None => self.err(&at, ErrorKind::MissingField("max_visits")),
                Some(0) => self.err(&at, ErrorKind::BadRecheck("max_visits must be at least 1")),
                Some(m) if m > MAX_VISITS_LIMIT => self.err(
                    &at,
                    ErrorKind::BadRecheck("max_visits is above the limit of 50"),
                ),
                Some(_) => {}
            }
            if n.after_max.is_none() {
                self.err(&at, ErrorKind::MissingField("after_max"));
            }
            if let (Some(m), Some(a)) = (n.max_visits, &n.after_max) {
                recheck = Some(Recheck {
                    max_visits: m,
                    after_max: a.clone(),
                });
            }
        } else {
            if n.max_visits.is_some() {
                self.err(&at, ErrorKind::UnexpectedField("max_visits"));
            }
            if n.after_max.is_some() {
                self.err(&at, ErrorKind::UnexpectedField("after_max"));
            }
        }

        // Which kind-specific fields are present.
        let present: [(&'static str, bool); 7] = [
            ("asks", n.asks.is_some()),
            ("unit", n.unit.is_some()),
            ("answer", !n.answers.is_empty()),
            ("range", !n.ranges.is_empty()),
            ("next", n.next.is_some()),
            ("bucket", n.bucket.is_some()),
            ("evacuate", n.evacuate.is_some()),
        ];
        let allowed: &[&str] = match n.kind {
            NodeKind::Question => &["asks", "answer"],
            NodeKind::Measure => &["asks", "unit", "range"],
            NodeKind::Action => &["next", "bucket"],
            NodeKind::Outcome => &["evacuate"],
        };
        for (name, is_present) in present {
            if is_present && !allowed.contains(&name) {
                self.err(&at, ErrorKind::UnexpectedField(name));
            }
        }

        let body = match n.kind {
            NodeKind::Question => self.question(&at, n, facts),
            NodeKind::Measure => self.measure(&at, n, facts),
            NodeKind::Action => {
                if n.next.is_none() {
                    self.err(&at, ErrorKind::MissingField("next"));
                }
                if n.bucket.is_none() {
                    self.err(&at, ErrorKind::MissingField("bucket"));
                }
                match (&n.next, n.bucket) {
                    (Some(next), Some(bucket)) => Some(Body::Action {
                        next: next.clone(),
                        bucket,
                    }),
                    _ => None,
                }
            }
            NodeKind::Outcome => match n.evacuate {
                Some(evacuate) => Some(Body::Outcome { evacuate }),
                None => {
                    self.err(&at, ErrorKind::MissingField("evacuate"));
                    None
                }
            },
        };

        if self.errors.len() != before {
            return None;
        }
        Some(Node {
            id: n.id.clone(),
            protocol: p.id.clone(),
            text: n.text.clone(),
            level: n.level?,
            review: n.review?,
            cite: n.cite.clone(),
            recheck,
            body: body?,
        })
    }

    fn check_effects(
        &mut self,
        at: &str,
        label: Option<&str>,
        red_flag: Option<&str>,
        tags: &[String],
    ) {
        if let Some(l) = label {
            if l.trim().is_empty() {
                self.err(at, ErrorKind::EmptyText("label"));
            }
        }
        if let Some(r) = red_flag {
            if r.trim().is_empty() {
                self.err(at, ErrorKind::EmptyText("red_flag"));
            }
        }
        for t in tags {
            if !is_valid_tag(t) {
                self.err(at, ErrorKind::BadTag(t.clone()));
            }
        }
    }

    fn question(
        &mut self,
        at: &str,
        n: &NodeData,
        facts: &BTreeMap<String, FactData>,
    ) -> Option<Body> {
        let asks = match &n.asks {
            Some(a) => a,
            None => {
                self.err(at, ErrorKind::MissingField("asks"));
                return None;
            }
        };
        if n.answers.is_empty() {
            self.err(at, ErrorKind::MissingField("answer"));
            return None;
        }
        for a in &n.answers {
            self.check_effects(at, Some(&a.label), a.red_flag.as_deref(), &a.add_tags);
        }

        // Answer values against the fact.
        let expected: Option<Vec<String>> = match facts.get(asks) {
            None => {
                self.err(at, ErrorKind::UnknownFact(asks.clone()));
                None
            }
            Some(f) => match f.kind {
                FactKind::Bool => Some(vec!["yes".into(), "no".into()]),
                FactKind::Enum => Some(f.values.clone()),
                FactKind::Number => {
                    self.err(
                        at,
                        ErrorKind::FactKindMismatch {
                            fact: asks.clone(),
                            found: f.kind,
                            node: NodeKind::Question,
                            expected: "a bool or enum fact",
                        },
                    );
                    None
                }
            },
        };
        let mut seen = BTreeSet::new();
        for a in &n.answers {
            if !seen.insert(a.value.as_str()) {
                self.err(at, ErrorKind::DuplicateAnswer(a.value.clone()));
            }
        }
        let unsure_idx = n.answers.iter().position(|a| a.value == "unsure");
        if unsure_idx.is_none() {
            self.err(at, ErrorKind::MissingUnsure);
        }
        if let Some(expected) = expected {
            let have: BTreeSet<&str> = seen.iter().copied().filter(|v| *v != "unsure").collect();
            let want: BTreeSet<&str> = expected.iter().map(String::as_str).collect();
            let missing: Vec<String> = want.difference(&have).map(|s| s.to_string()).collect();
            let unexpected: Vec<String> = have.difference(&want).map(|s| s.to_string()).collect();
            if !missing.is_empty() || !unexpected.is_empty() {
                self.err(
                    at,
                    ErrorKind::AnswerValues {
                        missing,
                        unexpected,
                    },
                );
            }
        }

        // Unsure must route like the worst answer.
        let unsure_idx = unsure_idx?;
        let unsure = n.answers.get(unsure_idx)?;
        if unsure.worst {
            self.err(at, ErrorKind::UnsureMarkedWorst);
        }
        let others: Vec<&AnswerData> = n.answers.iter().filter(|a| a.value != "unsure").collect();
        let keyed: Vec<(Option<Severity>, bool)> =
            others.iter().map(|a| (a.severity, a.worst)).collect();
        match pick_worst(&keyed) {
            Err(kind) => self.err(at, kind),
            Ok(w) => {
                if let Some(worst) = others.get(w) {
                    if unsure.next != worst.next {
                        self.err(
                            at,
                            ErrorKind::UnsureRouting {
                                expected: worst.next.clone(),
                                found: unsure.next.clone(),
                            },
                        );
                    }
                    let max_sev = others.iter().filter_map(|a| a.severity).max();
                    if unsure.severity < max_sev {
                        self.err(
                            at,
                            ErrorKind::UnsureSeverity {
                                expected: max_sev,
                                found: unsure.severity,
                            },
                        );
                    }
                    let missing: Vec<String> = worst
                        .add_tags
                        .iter()
                        .filter(|t| !unsure.add_tags.contains(t))
                        .cloned()
                        .collect();
                    if !missing.is_empty() {
                        self.err(at, ErrorKind::UnsureTags(missing));
                    }
                }
            }
        }

        Some(Body::Question {
            asks: asks.clone(),
            answers: n.answers.clone(),
            unsure: unsure_idx,
        })
    }

    fn measure(
        &mut self,
        at: &str,
        n: &NodeData,
        facts: &BTreeMap<String, FactData>,
    ) -> Option<Body> {
        let asks = match &n.asks {
            Some(a) => a,
            None => {
                self.err(at, ErrorKind::MissingField("asks"));
                return None;
            }
        };
        let unit = match &n.unit {
            Some(u) => u,
            None => {
                self.err(at, ErrorKind::MissingField("unit"));
                return None;
            }
        };
        match facts.get(asks) {
            None => self.err(at, ErrorKind::UnknownFact(asks.clone())),
            Some(f) if f.kind != FactKind::Number => self.err(
                at,
                ErrorKind::FactKindMismatch {
                    fact: asks.clone(),
                    found: f.kind,
                    node: NodeKind::Measure,
                    expected: "a number fact",
                },
            ),
            Some(f) => {
                if f.unit.as_deref() != Some(unit.as_str()) {
                    self.err(
                        at,
                        ErrorKind::UnitMismatch {
                            node: unit.clone(),
                            fact: f.unit.clone().unwrap_or_default(),
                        },
                    );
                }
            }
        }
        if n.ranges.is_empty() {
            self.err(at, ErrorKind::MissingField("range"));
            return None;
        }
        let last = n.ranges.len() - 1;
        for (i, r) in n.ranges.iter().enumerate() {
            self.check_effects(at, r.label.as_deref(), r.red_flag.as_deref(), &r.add_tags);
            if let (Some(lo), Some(hi)) = (r.min_milli, r.max_milli) {
                if lo > hi {
                    self.err(at, ErrorKind::RangeOrder);
                }
            }
            let catch_all = r.min_milli.is_none() && r.max_milli.is_none();
            if catch_all && i < last {
                self.err(at, ErrorKind::UnreachableRange);
            }
            if !catch_all && i == last {
                self.err(at, ErrorKind::NoCatchAll);
            }
        }
        let keyed: Vec<(Option<Severity>, bool)> =
            n.ranges.iter().map(|r| (r.severity, r.worst)).collect();
        let worst = match pick_worst(&keyed) {
            Ok(w) => w,
            Err(kind) => {
                self.err(at, kind);
                return None;
            }
        };
        Some(Body::Measure {
            asks: asks.clone(),
            unit: unit.clone(),
            ranges: n.ranges.clone(),
            worst,
        })
    }

    /// Graph rules for one protocol: targets resolve, everything is reachable, every
    /// loop passes a recheck node, and every node can reach an outcome.
    fn graph<'a>(&mut self, p: &'a ProtocolData, owner: &BTreeMap<&str, &str>) {
        let at = format!("protocol {}", p.id);
        let by_id: BTreeMap<&'a str, &'a NodeData> =
            p.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

        let resolve = |v: &mut Validator, at: &str, target: &str| -> bool {
            if by_id.contains_key(target) {
                true
            } else if owner.contains_key(target) {
                v.err(at, ErrorKind::CrossProtocolNext(target.to_string()));
                false
            } else {
                v.err(at, ErrorKind::UnresolvedNext(target.to_string()));
                false
            }
        };

        // Edges, keeping only targets that resolve inside this protocol.
        let mut edges: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
        for n in &p.nodes {
            let nat = format!("{at} / node {}", n.id);
            let mut targets: Vec<&'a str> = Vec::new();
            for a in &n.answers {
                targets.push(&a.next);
            }
            for r in &n.ranges {
                targets.push(&r.next);
            }
            if let Some(x) = &n.next {
                targets.push(x);
            }
            if let Some(x) = &n.after_max {
                targets.push(x);
                if x == &n.id || by_id.get(x.as_str()).is_some_and(|t| t.recheck) {
                    self.err(
                        &nat,
                        ErrorKind::BadRecheck(
                            "after_max must point at a node that is not a recheck node",
                        ),
                    );
                }
            }
            let mut ok = Vec::new();
            for t in targets {
                if resolve(self, &nat, t) && !ok.contains(&t) {
                    ok.push(t);
                }
            }
            edges.insert(&n.id, ok);
        }

        let entry_ok = resolve(self, &format!("{at} / entry"), &p.entry);

        // Reachability from the entry.
        if entry_ok {
            let mut seen: BTreeSet<&str> = BTreeSet::new();
            let mut queue = VecDeque::from([p.entry.as_str()]);
            while let Some(id) = queue.pop_front() {
                if !seen.insert(id) {
                    continue;
                }
                for t in edges.get(id).into_iter().flatten() {
                    queue.push_back(t);
                }
            }
            for n in &p.nodes {
                if !seen.contains(n.id.as_str()) {
                    self.err(&at, ErrorKind::Unreachable(n.id.clone()));
                }
            }
        }

        // Every node can reach an outcome (reverse search from the outcomes).
        let outcomes: Vec<&str> = p
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Outcome)
            .map(|n| n.id.as_str())
            .collect();
        if outcomes.is_empty() {
            self.err(&at, ErrorKind::NoOutcome);
        } else {
            let mut reverse: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
            for (from, tos) in &edges {
                for t in tos {
                    reverse.entry(t).or_default().push(from);
                }
            }
            let mut good: BTreeSet<&str> = BTreeSet::new();
            let mut queue: VecDeque<&str> = outcomes.into_iter().collect();
            while let Some(id) = queue.pop_front() {
                if !good.insert(id) {
                    continue;
                }
                for f in reverse.get(id).into_iter().flatten() {
                    queue.push_back(f);
                }
            }
            for n in &p.nodes {
                if !good.contains(n.id.as_str()) {
                    self.err(&at, ErrorKind::CannotReachOutcome(n.id.clone()));
                }
            }
        }

        // Loops. A recheck node R can be entered at most max_visits times; after that,
        // every edge into R behaves as an edge into R.after_max. So the graph that
        // remains once every budget is spent is: each edge X->R replaced by
        // X->after_max(R). If that graph has no cycle, every session ends: the walk can
        // enter recheck nodes only finitely often, and between those entries it moves
        // along an acyclic graph. (Kahn's algorithm; whatever cannot be peeled off sits
        // on or behind a cycle.)
        let exhausted = |t: &'a str| -> Option<&'a str> {
            match by_id.get(t) {
                Some(n) if n.recheck => n.after_max.as_deref().filter(|a| by_id.contains_key(a)),
                Some(_) => Some(t),
                None => None,
            }
        };
        let spent: BTreeMap<&str, Vec<&str>> = edges
            .iter()
            .map(|(from, tos)| (*from, tos.iter().filter_map(|t| exhausted(t)).collect()))
            .collect();
        let mut indegree: BTreeMap<&str, usize> = spent.keys().map(|k| (*k, 0)).collect();
        for tos in spent.values() {
            for t in tos {
                *indegree.entry(t).or_default() += 1;
            }
        }
        let mut queue: VecDeque<&str> = indegree
            .iter()
            .filter(|(_, d)| **d == 0)
            .map(|(k, _)| *k)
            .collect();
        let mut removed = BTreeSet::new();
        while let Some(id) = queue.pop_front() {
            removed.insert(id);
            for t in spent.get(id).into_iter().flatten() {
                if let Some(d) = indegree.get_mut(t) {
                    *d = d.saturating_sub(1);
                    if *d == 0 {
                        queue.push_back(t);
                    }
                }
            }
        }
        let stuck: Vec<String> = edges
            .keys()
            .filter(|k| !removed.contains(*k))
            .map(|k| k.to_string())
            .collect();
        if !stuck.is_empty() {
            self.err(&at, ErrorKind::Cycle(stuck));
        }
    }
}

/// The worst-case item: the one marked `worst`, else the unique highest severity.
fn pick_worst(items: &[(Option<Severity>, bool)]) -> Result<usize, ErrorKind> {
    let flagged: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, (_, w))| *w)
        .map(|(i, _)| i)
        .collect();
    match flagged.as_slice() {
        [one] => return Ok(*one),
        [] => {}
        _ => return Err(ErrorKind::MultipleWorst),
    }
    let max = items
        .iter()
        .map(|(s, _)| *s)
        .max()
        .ok_or(ErrorKind::AmbiguousWorst)?;
    let at_max: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, (s, _))| *s == max)
        .map(|(i, _)| i)
        .collect();
    match at_max.as_slice() {
        [one] => Ok(*one),
        _ => Err(ErrorKind::AmbiguousWorst),
    }
}
