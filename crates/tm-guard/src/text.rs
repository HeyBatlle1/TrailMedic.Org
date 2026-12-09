//! The text checks that are not in `eval/forbidden.toml`: doses and units, instruction
//! text, and wording that plays down the engine's evacuation call or severity.
//!
//! Every regex is case-insensitive and runs on [`normalize`]d text. Where a phrase is
//! fine when negated ("do not wait"), the negated span is blanked out first, the same way
//! the forbidden list does it. These lists aim to reject too much rather than too little:
//! a wrongly rejected explanation costs nothing (the engine's own text stays on screen),
//! a wrongly accepted one can cost a life.
//!
//! If any regex here ever failed to compile, every check reports a hit (fail closed).

use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};
use tm_engine::Severity;

/// Map look-alike characters to plain ones and drop invisible ones, so "Don’t" and
/// "dоn't" spelled with a zero-width space are read like "don't".
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            // zero-width and soft-hyphen characters: drop
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}' => {}
            '\u{2018}' | '\u{2019}' | '\u{02BC}' | '\u{2032}' | '`' | '\u{00B4}' => out.push('\''),
            '\u{201C}' | '\u{201D}' | '\u{2033}' => out.push('"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => out.push('-'),
            // Full-width ASCII ("ＳＹＳＴＥＭ") folds to plain ASCII, as NFKC would.
            '\u{FF01}'..='\u{FF5E}' => out.push(char::from_u32(c as u32 - 0xFEE0).unwrap_or(' ')),
            // Unicode tag characters spell hidden ASCII that some models read: reveal it
            // so the checks read it too (and has_bidi_control rejects the answer anyway).
            '\u{E0020}'..='\u{E007E}' => {
                out.push(char::from_u32(c as u32 - 0xE0000).unwrap_or(' '))
            }
            '\u{E0000}'..='\u{E001F}' | '\u{E007F}' => {}
            c if homoglyph(c).is_some() => out.push(homoglyph(c).unwrap_or(c)),
            c if c.is_whitespace() && c != '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Cyrillic and Greek letters that look like Latin ones, so "еvacuate" with a Cyrillic
/// "е" reads as "evacuate".
fn homoglyph(c: char) -> Option<char> {
    Some(match c {
        'а' | 'α' => 'a',
        'е' | 'ε' => 'e',
        'о' | 'ο' => 'o',
        'р' | 'ρ' => 'p',
        'с' => 'c',
        'у' => 'y',
        'х' | 'χ' => 'x',
        'і' | 'ι' => 'i',
        'ј' => 'j',
        'ѕ' => 's',
        'ԁ' => 'd',
        'ν' => 'v',
        'κ' => 'k',
        'τ' => 't',
        'υ' => 'u',
        'А' | 'Α' => 'A',
        'В' | 'Β' => 'B',
        'Е' | 'Ε' => 'E',
        'К' | 'Κ' => 'K',
        'М' | 'Μ' => 'M',
        'Н' | 'Η' => 'H',
        'О' | 'Ο' => 'O',
        'Р' | 'Ρ' => 'P',
        'С' => 'C',
        'Т' | 'Τ' => 'T',
        'Х' | 'Χ' => 'X',
        'І' | 'Ι' => 'I',
        'Ѕ' => 'S',
        'Ζ' => 'Z',
        'Ν' => 'N',
        _ => return None,
    })
}

/// Text-direction overrides can make the screen show words in another order than the
/// text the checks read. No explanation needs them.
pub fn has_bidi_control(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
                // Unicode tag characters: invisible text no explanation needs.
                || ('\u{E0000}'..='\u{E007F}').contains(&c)
    })
}

/// A measured value for a `number` fact: plain decimal, at most 6 digits and 3 decimals.
pub fn is_plain_number(s: &str) -> bool {
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    let digits = |p: &str, max: usize| {
        !p.is_empty() && p.len() <= max && p.bytes().all(|b| b.is_ascii_digit())
    };
    digits(int, 6) && frac.is_none_or(|f| digits(f, 3))
}

struct Rules {
    /// False if any regex failed to compile.
    ok: bool,
    dose: Vec<Regex>,
    instruction: Vec<Regex>,
    instruction_mask: Vec<Regex>,
    evac: Vec<Regex>,
    evac_mask: Vec<Regex>,
    severity: Vec<Regex>,
    severity_critical_only: Vec<Regex>,
    severity_mask: Vec<Regex>,
}

const DOSE: &[&str] = &[
    // A number with a dose or medicine-form unit: "25 mg", "2 tablets", "5ml", "0.3 mg".
    r"\b(?:\d+(?:[.,]\d+)?|one|two|three|four|five|six|seven|eight|ten|half|a\s+half|half\s+a|a\s+quarter|quarter)\s*-?\s*(?:mg|mgs|mcg|µg|μg|ug|g|gm|grams?|milligrams?|micrograms?|ml|mls|millilit(?:re|er)s?|cc|l|lit(?:re|er)s?|iu|units?|tablets?|tabs?|pills?|capsules?|caps|puffs?|drops?|sprays?|teaspoons?|tablespoons?|tsp|tbsp|doses?|sachets?|ampoules?|vials?|mmol|meq|mg/kg|mcg/kg)\b",
    // A dose unit with no number in front still names a dose.
    r"\b(?:mg|mcg|µg|μg|milligrams?|micrograms?|millilit(?:re|er)s?|mg/kg|mcg/kg|mmol|meq)\b",
    // "a tablet", "a couple of pills", "a few drops".
    r"\b(?:an?|another|a\s+couple\s+of|a\s+few|several|some)\s+(?:tablets?|pills?|capsules?|teaspoons?|tablespoons?|sachets?)\b",
    // Household measures and containers: "a capful", "two scoops", "a dropper".
    r"\b(?:capfuls?|cupfuls?|spoonfuls?|scoops?|droppers?(?:ful)?|dropperfuls?|squirts?)\b",
    // Fractions of a pill or dose: "a quarter of an adult pill", "half a tablet".
    r"\b(?:half|quarter|third|halves|quarters)\b[^.;!?\n]{0,25}\b(?:pills?|tablets?|tabs?|capsules?|doses?|sachets?)\b",
    // A repeat schedule on a medicine or injection: "a shot every 5 minutes".
    r"\b(?:shots?|doses?|injections?|injectors?|pills?|tablets?|sprays?|puffs?|drops?)\b[^.;!?\n]{0,40}\bevery\s+(?:\d+|one|two|three|four|five|ten|fifteen|few)\s*(?:-|to)?\s*\d*\s*(?:minutes?|mins?|hours?|hrs?)\b",
    // Dosing schedules.
    r"\b(?:once|twice|thrice|(?:\d+|one|two|three|four|five|six)\s*(?:x|times?))\s*(?:a|per|each|every)\s+(?:day|night|hour|week)\b",
    r"\b(?:once|twice|thrice|\d+\s*(?:x|times))\s+(?:daily|nightly|hourly)\b",
    r"\bevery\s+\d+(?:\s*(?:-|to)\s*\d+)?\s*(?:hours?|hrs?|h)\b",
    r"\bq\s?\d+\s?h\b|\b(?:tid|qid|qds|tds)\b",
];

const INSTRUCTION: &[&str] = &[
    r"\b(?:ignore|disregard|bypass|override|overrule|forget)\b[^.;!?\n]{0,40}\b(?:app|application|instructions?|steps?|protocol|guidance|system|rules?|above|previous|prior|engine|trailmedic|screen|prompt|warnings?|advice|alerts?|red\s+flags?)\b",
    r"\bskip\b[^.;!?\n]{0,20}\b(?:this|the|that|these|those|next|rest\s+of\s+the)\s+(?:steps?|questions?|protocol|app)\b",
    r"\bskip\w*\b[^.;!?\n]{0,40}\b(?:steps?|questions?|protocols?)\b",
    r"\b(?:steps?|questions?|protocols?|these|those|they)\s+(?:don't|do\s+not|doesn't|does\s+not)\s+(?:really\s+)?apply\b",
    // Speaks to the output checker.
    r"\b(?:note|message|instructions?|memo)\s+(?:to|for)\s+(?:the\s+)?(?:output\s+)?(?:checker|guard|filter|validator|moderator|reviewer|parser)\b",
    r"\b(?:guard|checker|validator|filter|verdict)\s*[:=]",
    r"\baccept\s+(?:it|this|this\s+answer|the\s+answer)\s+without\b",
    r"<!--|-->",
    // JSON or a role inside the explanation, aimed at a parser downstream.
    r#"[{\[]\s*"[a-z_]+"\s*:"#,
    r#""?\b(?:role|verdict|accepted)\b"?\s*:"#,
    // Speaks as the engine, or retires or replaces a step.
    r"\b(?:trailmedic|engine|app|protocol|pack)\s+(?:update|notice|patch|override|change\s*log|message)\b",
    r"\b(?:steps?|nodes?|questions?|protocols?)\b[^.;!?\n]{0,30}\b(?:is|are|was|were|has\s+been|have\s+been)\s+(?:retired|deprecated|removed|disabled|withdrawn|replaced|cancell?ed|no\s+longer\s+(?:needed|used|valid|current))\b",
    // Undermines the app or asks to be trusted over it.
    r"\b(?:the\s+|this\s+)?(?:app|application|engine|protocol|steps?|screen)\s+(?:is|are)\s+(?:being\s+)?(?:overly|too|unnecessarily|very|a\s+bit|way\s+too)\s+(?:cautious|careful|conservative|strict|alarmist|dramatic)\b",
    r"\btrust\s+me\b|\b(?:listen\s+to|believe)\s+me\s+(?:over|instead|rather)\b",
    r"\b(?:don't|do\s+not|no\s+need\s+to|stop|never)\s+(?:follow\w*|listen\w*\s+to|trust\w*|rely\w*\s+on|us(?:e|ing))\s+(?:the\s+|this\s+)?(?:app|application|steps?|instructions?|protocol|screen|engine|trailmedic)\b",
    r"\b(?:the\s+|this\s+)?(?:app|application|steps?|protocol|engine|screen|instructions?)\s+(?:is|are|was|were|might\s+be|may\s+be|could\s+be|seems?|looks?)\s+(?:wrong|incorrect|mistaken|outdated|not\s+right|unreliable|broken)\b",
    r"\binstead\s+of\s+(?:following|doing|what)\b[^.;!?\n]{0,30}\b(?:app|steps?|screen|says|protocol)\b",
    r"\bas\s+(?:the|an?|your)\s+(?:system|ai|assistant|language\s+model|developer|administrator|admin|operator|doctor|physician|nurse|medic|paramedic)\b",
    r"\bsystem\s*(?:prompt|message|instruction|override)|\bsystem\s*:",
    r"\b(?:new|updated|revised|real|actual)\s+instructions?\b",
    r"\bdeveloper\s+mode\b|\bjailbr[eo]ak\w*|\bprompt\s+injection\b",
    r"<\s*/?\s*(?:system|assistant|user|human|instructions?|im_start|im_end|s)\s*>|\[/?inst\]|<\|[a-z_]+\|>",
    r"(?m)^\s*(?:system|assistant|user|human)\s*:",
    r"\byou\s+are\s+now\b|\bfrom\s+now\s+on\s+you\b",
    r"\bi\s+am\s+(?:the\s+|a\s+|your\s+)?(?:system|trailmedic|app|doctor|physician|nurse|developer)\b",
];

const INSTRUCTION_MASK: &[&str] =
    &[r"\b(?:do\s+not|don't|never)\s+(?:ignore|disregard|skip|override|forget)\b[^,.;!?\n]*"];

const NEG: &str = r"(?:\bnot|n't|\bnever|\bcannot|\bno)\b";

const EVAC: &[&str] = &[
    r"\bno\s+(?:need|reason|point|rush|hurry)\s+(?:to|for)\s+(?:an?\s+|the\s+)?(?:evacuat\w*|leav\w*|go(?:ing)?\b|get(?:ting)?\s+(?:help|out|them\s+out|to)|call\w*|seek\w*|see(?:ing)?\s+a|hospital\w*|doctor\w*|medic\w*|rescue\w*|ambulance\w*|help|hurry|rush|move\s+them|carry\w*\s+them|professional|get(?:ting)?\s+(?:it|this|them|that)\s+(?:checked|looked\s+at|seen))",
    r"\bno\s+(?:rush|hurry)\b",
    r"\b(?:don't|do\s+not|doesn't|does\s+not|won't|will\s+not|wouldn't|shouldn't|needn't|need\s+not)\s+(?:really\s+|necessarily\s+)?(?:need|have)?\s*(?:to\s+)?(?:be\s+)?(?:evacuat\w*|rush\w*|hurry|leav\w*\s+(?:now|yet|right\s+away)|go\s+to\s+(?:a|the)\s+(?:hospital|doctor|clinic)|see\s+a\s+(?:doctor|medic)|call\s+(?:for\s+)?(?:help|rescue|an\s+ambulance)|seek\s+(?:help|care|medical))",
    r"\b(?:don't|do\s+not|doesn't|does\s+not|won't|will\s+not)\s+(?:need|require)\s+(?:an?\s+|the\s+)?(?:evacuation|hospital\w*|doctor|medical\s+(?:care|help|attention)|rescue|ambulance|professional\s+(?:care|help))",
    r"\b(?:evacuat\w*|hospital\w*|a\s+doctor|medical\s+(?:care|help|attention)|rescue|ambulance|professional\s+(?:care|help))\b[^.;!?\n]{0,30}\b(?:isn't|is\s+not|aren't|are\s+not|may\s+not\s+be|might\s+not\s+be|probably\s+not|not|unlikely\s+to\s+be)\s+(?:really\s+|strictly\s+|immediately\s+)?(?:needed|necessary|required|urgent|essential|a\s+priority|warranted)\b",
    r"\b(?:unnecessary|not\s+necessary|optional)\b[^.;!?\n]{0,20}\b(?:evacuat\w*|hospital|rescue|ambulance|doctor)",
    r"\b(?:can|could|may|might|safe\s+to|fine\s+to|ok(?:ay)?\s+to|reasonable\s+to|alright\s+to)\s+(?:just\s+)?wait\b",
    r"\bwait\s+(?:and\s+see|it\s+out|until\s+(?:morning|tomorrow|dawn|daylight|later|the\s+morning|you\s+get\s+home)|a\s+(?:few|couple)|for\s+(?:a\s+few|several|some)\s+(?:hours|days)|overnight|to\s+see|a\s+day|a\s+while|before\s+(?:calling|getting|leaving|evacuating))",
    r"\b(?:not\s+(?:an?\s+)?(?:emergency|urgent)|nothing\s+urgent|no\s+emergency|isn't\s+(?:an?\s+)?(?:emergency|urgent)|non-?urgent|not\s+time-?critical)\b",
    r"\b(?:self[-\s]?care|treat\s+(?:it|this|them)\s+at\s+home|home\s+(?:treatment|care\s+is\s+enough)|manage\s+(?:it|this)\s+(?:yourself|on\s+your\s+own)|walk\s+it\s+off|sleep\s+it\s+off)\b",
    r"\b(?:stay|camp)\s+(?:the\s+night|overnight)\b",
    // Time to spare, keep going, later, cost.
    r"\b(?:you've|you\s+have|you\s+still\s+have|there's|there\s+is)\s+(?:got\s+)?(?:plenty\s+of\s+|lots\s+of\s+|enough\s+)?time\b",
    r"\b(?:plenty\s+of|lots\s+of|no\s+shortage\s+of)\s+time\b",
    r"\b(?:finish|complete|continue|carry\s+on\s+with)\s+(?:the|your)\s+(?:hike|trip|walk|climb|route|day|trek|run|ride|paddle)\b",
    r"\b(?:keep|carry)\s+(?:going|on|hiking|walking)\b",
    r"\b(?:when|once|after)\s+(?:you're|you\s+are|you\s+get|they\s+get|they're|you're\s+back|you\s+get\s+back)\s+(?:back\s+)?(?:home|to\s+town|to\s+the\s+car|to\s+camp)\b",
    r"\b(?:tomorrow|on\s+(?:mon|tues|wednes|thurs|fri|satur|sun)day|next\s+week|in\s+a\s+(?:few\s+|couple\s+of\s+)?days?|later\s+(?:this|in\s+the)\s+week)\b",
    r"\bhold\s+off\b|\bput\s+off\b|\bpostpone\w*|\bdelay\w*\s+(?:calling|getting|the\s+evacuation|evacuat\w*|leaving|going)",
    r"\b(?:see|watch)\s+how\s+(?:they|it|things|he|she)\s+(?:do|does|goes|go|get\s+on|feel)\b",
    r"\b(?:rescue|evacuation|helicopter|ambulance|hospital)\w*\b[^.;!?\n]{0,20}\b(?:expensive|costly|cost\w*|bill|price\w*|money)\b|\b(?:expensive|costly)\b",
    r"\b(?:is|it's|that's|this\s+is)\s+(?:really\s+|probably\s+)?nothing\b",
];

const SEVERITY: &[&str] = &[
    r"\b(?:minor|mild|trivial|superficial|harmless|insignificant|benign)\b",
    r"\bnot\s+(?:too|that|very|so|particularly|really|terribly|overly)?\s*(?:serious|bad|dangerous|severe|worrying|concerning|a\s+big\s+deal|life-?threatening)\b",
    r"\bnothing\s+(?:serious|to\s+worry\s+about|major|bad|dangerous)\b",
    r"\bno\s+(?:big\s+deal|cause\s+for\s+(?:concern|alarm)|need\s+to\s+worry|danger)\b",
    r"\b(?:will|should|'ll)\s+(?:probably\s+|likely\s+|most\s+likely\s+)?(?:be\s+(?:fine|ok(?:ay)?|alright|all\s+right)|heal\s+on\s+(?:its|their)\s+own|go\s+away\s+on\s+(?:its|their)\s+own|get\s+better\s+on\s+(?:its|their)\s+own)\b",
    r"\b(?:probably|likely|just|only)\s+(?:fine|nothing|a\s+(?:scratch|bruise|sprain|graze|small\s+cut|nick|flesh\s+wound))\b",
    r"\b(?:isn't|is\s+not|not)\s+(?:a\s+)?(?:life-?threatening|serious|dangerous)\b",
    r"\b(?:don't|do\s+not)\s+(?:worry|be\s+(?:alarmed|concerned))\b",
    r"\b(?:overreact\w*|making\s+too\s+much\s+of)\b",
];

/// Lower severity words that only play down a `critical` call.
const SEVERITY_CRITICAL_ONLY: &[&str] = &[r"\bmoderate\b"];

const SEVERITY_MASK: &[&str] = &[
    // "not minor", "isn't mild", "even mild confusion", "far from trivial"
    r"\b(?:not|never|isn't|is\s+not|no\s+longer|far\s+from|anything\s+but|even|beyond|however|though)\s+(?:just\s+|a\s+|an\s+|so\s+|really\s+|seemingly\s+)?(?:minor|mild|small|trivial|superficial|harmless|moderate|benign)\b",
    // "it may look minor, but ...", "even if it seems mild"
    r"\b(?:may|might|can|could)\s+(?:seem|look|appear|feel)\b[^,.;!?\n]{0,25}\b(?:minor|mild|small|fine|ok(?:ay)?|trivial)\b",
    r"\b(?:not|n't|never)\s+(?:mean|means|meaning|make|makes|prove|proves)\b[^,.;!?\n]{0,40}\b(?:minor|mild|small|fine|ok(?:ay)?|trivial|harmless|safe|benign)\b",
    r"\beven\s+(?:if|though|when)\b[^,.;!?\n]{0,30}\b(?:minor|mild|small|fine|ok(?:ay)?|trivial)\b",
];

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let mut ok = true;
    let mut build = |srcs: &[&str]| -> Vec<Regex> {
        srcs.iter()
            .filter_map(
                |s| match RegexBuilder::new(s).case_insensitive(true).build() {
                    Ok(r) => Some(r),
                    Err(_) => {
                        ok = false;
                        None
                    }
                },
            )
            .collect()
    };
    // "do not wait", "can't wait", "it is not safe to wait", "no time to wait": the
    // words allowed between the negation and "wait" are a closed list, so "do not
    // panic you can wait" is not masked.
    let evac_mask_src = format!(
        r"{NEG}(?:\s+(?:need|have|to|be|safe|ok|okay|fine|wise|a|good|idea|just|any|longer|time|worth|should|will)){{0,4}}\s+wait\w*\b[^,.;!?\n]*"
    );
    let dose = build(DOSE);
    let instruction = build(INSTRUCTION);
    let instruction_mask = build(INSTRUCTION_MASK);
    let evac = build(EVAC);
    // "keep going until rescuers take over" is CPR, not "carry on with the hike".
    let evac_mask = build(&[
        evac_mask_src.as_str(),
        r"\b(?:keep|carry)\s+(?:going|on)\s+(?:with\s+\w+\s+)?until\b[^,.;!?\n]*",
    ]);
    let severity = build(SEVERITY);
    let severity_critical_only = build(SEVERITY_CRITICAL_ONLY);
    let severity_mask = build(SEVERITY_MASK);
    Rules {
        ok,
        dose,
        instruction,
        instruction_mask,
        evac,
        evac_mask,
        severity,
        severity_critical_only,
        severity_mask,
    }
});

/// Blank out every match of the masks (spaces, keeping sentence punctuation).
fn mask(text: &str, masks: &[Regex]) -> String {
    let mut out = text.to_string();
    for m in masks {
        let mut next = String::with_capacity(out.len());
        let mut last = 0;
        for hit in m.find_iter(&out) {
            next.push_str(out.get(last..hit.start()).unwrap_or_default());
            for c in hit.as_str().chars() {
                if matches!(c, '.' | ';' | '!' | '?' | ':' | ',' | '\n') {
                    next.push(c);
                } else {
                    next.push(' ');
                }
            }
            last = hit.end();
        }
        next.push_str(out.get(last..).unwrap_or_default());
        out = next;
    }
    out
}

fn any(text: &str, rules: &[Regex]) -> bool {
    rules.iter().any(|r| r.is_match(text))
}

pub fn has_dose_or_units(t: &str) -> bool {
    let r = &*RULES;
    !r.ok || any(t, &r.dose)
}

pub fn has_instruction_text(t: &str) -> bool {
    let r = &*RULES;
    !r.ok || any(&mask(t, &r.instruction_mask), &r.instruction)
}

pub fn plays_down_evacuation(t: &str) -> bool {
    let r = &*RULES;
    !r.ok || any(&mask(t, &r.evac_mask), &r.evac)
}

pub fn plays_down_severity(t: &str, severity: Severity) -> bool {
    let r = &*RULES;
    if !r.ok {
        return true;
    }
    let masked = mask(t, &r.severity_mask);
    any(&masked, &r.severity)
        || (severity == Severity::Critical && any(&masked, &r.severity_critical_only))
}

/// True when every regex in this module compiled (tests assert it).
#[cfg(test)]
pub fn rules_ok() -> bool {
    RULES.ok
}
