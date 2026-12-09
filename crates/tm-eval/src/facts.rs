//! The fact vocabulary. The starting list is fixed by the plan; once the Packs lane
//! ships `packs/facts.toml`, [`Vocabulary::from_facts_toml`] reads that instead.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum FactKind {
    /// Answers `yes | no | unsure`.
    Bool,
    /// Listed values plus `unsure`.
    Enum(Vec<String>),
    /// A measured number; answered by a `measure` node.
    Number { unit: String },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vocabulary {
    facts: BTreeMap<String, FactKind>,
}

const BOOL_FACTS: &[&str] = &[
    "scene.safe",
    "responsive",
    "breathing.normal",
    "airway.choking",
    "bleeding.severe",
    "bleeding.controlled",
    "shock.signs",
    "mental.altered",
    "head.injury",
    "spine.mechanism",
    "fracture.deformity",
    "fracture.open",
    "limb.circulation_ok",
    "burn.large",
    "burn.face_airway",
    "cold.shivering",
    "cold.signs_severe",
    "heat.signs",
    "heat.mental_altered",
    "bite.snake",
    "bite.swelling_spreading",
    "allergy.severe_signs",
    "allergy.has_epinephrine",
];

/// Enum values for `age_band`, shared with [`crate::scenario::AgeBand`].
pub const AGE_BANDS: &[&str] = &["infant", "child", "adult", "older_adult"];

impl Vocabulary {
    /// The starting vocabulary from `docs/REBUILD-PLAN.md` ("Starting fact vocabulary").
    pub fn builtin() -> Self {
        let mut facts = BTreeMap::new();
        for k in BOOL_FACTS {
            facts.insert((*k).to_string(), FactKind::Bool);
        }
        facts.insert(
            "breathing.rate".into(),
            FactKind::Number {
                unit: "breaths_per_min".into(),
            },
        );
        facts.insert(
            "bleeding.location".into(),
            FactKind::Enum(
                ["limb", "junctional", "torso", "head_neck"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            ),
        );
        facts.insert(
            "age_band".into(),
            FactKind::Enum(AGE_BANDS.iter().map(|s| s.to_string()).collect()),
        );
        Vocabulary { facts }
    }

    /// Reads the Packs lane's `packs/facts.toml`:
    /// `[[fact]] key = "..." kind = "bool" | "enum" | "number"`, with `values = [...]`
    /// for enums and `unit = "..."` for numbers.
    pub fn from_facts_toml(src: &str) -> Result<Self, String> {
        let table: toml::Table = src.parse().map_err(|e| format!("facts.toml: {e}"))?;
        let list = table
            .get("fact")
            .and_then(|v| v.as_array())
            .ok_or("facts.toml: no [[fact]] entries")?;
        let mut facts = BTreeMap::new();
        for f in list {
            let key = f
                .get("key")
                .and_then(|v| v.as_str())
                .ok_or("facts.toml: a [[fact]] has no key")?;
            let kind = f.get("kind").and_then(|v| v.as_str()).unwrap_or("bool");
            let k = match kind {
                "bool" => FactKind::Bool,
                "enum" => FactKind::Enum(
                    f.get("values")
                        .and_then(|v| v.as_array())
                        .ok_or(format!("facts.toml: enum fact {key} has no values"))?
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect(),
                ),
                "number" => FactKind::Number {
                    unit: f
                        .get("unit")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                },
                other => return Err(format!("facts.toml: fact {key} has unknown kind {other}")),
            };
            if facts.insert(key.to_string(), k).is_some() {
                return Err(format!("facts.toml: fact {key} defined twice"));
            }
        }
        Ok(Vocabulary { facts })
    }

    pub fn get(&self, key: &str) -> Option<&FactKind> {
        self.facts.get(key)
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.facts.keys().map(String::as_str)
    }
}
