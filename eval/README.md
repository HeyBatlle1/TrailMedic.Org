# eval: simulated patients and the safety lint

This folder holds the test material that checks whether the TrailMedic engine and its
protocol content behave safely. It has two parts:

- **Scenarios** (`scenarios/*.toml`): simulated patients. Each one is a sheet of facts
  about a patient plus what must happen. The runner in `crates/tm-eval` walks the engine
  through the case, answering every question from the sheet, then checks the result.
- **The forbidden list** (`forbidden.toml`): dangerous or outdated first-aid advice, as
  patterns. The lint reads every protocol file in `packs/protocols/` and fails if any
  text matches.

Neither part is a clinical review. They catch regressions and known-bad advice. A
clinician still has to read the content (plan principle 6).

## Why a scenario is a fact sheet, not a script

Every question in a protocol names the fact it asks about (`asks = "bleeding.severe"`),
from a fixed vocabulary in `docs/REBUILD-PLAN.md`. So a scenario never says "at node
`hem_check_spurting` answer yes". It says "this patient's bleeding is severe". Whatever
question the engine shows, the runner looks up the fact it asks and answers from the
sheet.

That means the content can be rewritten, nodes renamed, questions reordered, and the
scenarios still mean the same thing. A scenario only breaks when the *behaviour* changes:
a severe bleed that no longer reaches "evacuate now", for example.

## The runner, step by step

1. Send the scenario's `intake` to the engine (`start`).
2. Look at what the engine shows (`current`):
   - a **question**: find its fact in the sheet and send that answer. A fact not on the
     sheet gets the default, `unsure`.
   - a **measure** (a number, such as breaths per minute): send the number; if the fact is
     unsure, send `Skip`.
   - an **action** ("press hard on the wound"): send `Done`.
   - an **outcome**: send `Done`. If nothing comes after it, the walk is finished.
3. Repeat until finished or until `max_steps` responses have been sent.
4. Check every expectation and print a pass/fail table, the failures (with the answers the
   patient gave), and the open clinical questions.

The runner also fails a scenario on its own when:

- the walk does not finish within `max_steps`;
- severity ever goes down (the plan says severity only rises);
- a question or measure has no `asks` fact;
- the patient's answer is not one the question offers. In particular, a question that does
  not offer `unsure` fails every scenario that reaches it with an unknown fact, because the
  plan requires every question to offer it.

## Scenario format

One TOML file per scenario. The file name must equal `name`.

```toml
name = "severe-limb-bleed-uncontrolled"         # [a-z0-9-]+, same as the file name
description = "Adult cut a thigh on a saw; blood is pouring and pressure does not stop it."
clinical_review = [                              # optional: open questions, printed, NOT asserted
  "Severe bleeding that stopped with pressure: evacuate now or soon?",
]
default = "unsure"                               # answer for any fact not listed; only "unsure" is accepted

[intake]                                         # the plan's Intake; omit a field for "unknown"
conscious = true
breathing = true
obvious_bleeding = true
age_band = "adult"                               # infant | child | adult | older_adult
tags = ["injury:bleeding"]                       # kind:name
mechanism = "cut by a saw"                       # free text; the engine never decides on it

[facts]
"scene.safe" = "yes"                             # bool facts: "yes" | "no" | "unsure" (strings)
"bleeding.severe" = "yes"
"bleeding.location" = "limb"                     # enum facts: a listed value or "unsure"
"breathing.rate" = 16                            # number facts: a number, or "unsure" (sent as Skip)
"bleeding.controlled" = ["no", "yes"]            # a list = answers in order: first ask "no", then "yes"

[expect]
severity_at_least = "critical"                   # minor < moderate < serious < critical
severity_at_most = "critical"
evacuate = "now"                                 # exact; none < self < soon < now
evacuate_at_least = "soon"
evacuate_at_most = "now"                         # an unset evacuate passes an upper bound
protocols_run = ["primary_survey", "hemorrhage"] # each showed at least one node
protocols_not_run = ["unresponsive"]             # none of these showed a node
protocol_order = ["primary_survey", "hemorrhage", "fracture"]  # all ran, first nodes in this order
red_flags_nonempty = true                        # true: some red flag; false: none
first_question_fact = "scene.safe"               # the fact of the first question or measure shown
asked_before = [["bleeding.severe", "breathing.normal"]]  # a is asked; if b is asked, a came first
text_seen = ["tourniquet"]                       # regex, case-insensitive: some step's text matches
text_not_seen = ["rewarm"]                       # regex, case-insensitive: no step's text matches
max_steps = 200                                  # default 200
```

Facts can also be written as nested tables (`[facts.scene]` then `safe = "yes"`); both
forms mean `scene.safe`. Listing the same fact twice is an error.

### Writing a good scenario

- **List every fact that matters, not just the injury.** Only `unsure` is allowed as a
  default, on purpose: a default of `no` would silently mean "not breathing normally" for
  `breathing.normal`. Most files here start from a *well baseline* (every fact listed with
  a healthy value) and put the lines that make the patient who they are at the top.
- **Assert behaviour, not wording.** `text_seen` is for the one or two words that must
  appear (`CPR`, `tourniquet`). Keep the regex loose. Never use `text_not_seen` for advice
  that correct content would mention negatively ("do not use a tourniquet on the neck"
  contains "tourniquet on the neck"): that is what the forbidden list is for, because it
  understands negation.
- **If you are not sure of the clinical answer, do not assert it.** Write it in
  `clinical_review` instead. Those questions are printed with every run.
- `clinical_review` notes and the comment lines above some expectations explain why an
  expectation is there; keep them when editing.

### Intake tags these scenarios assume

The plan fixes facts and protocol ids but not intake tags. These scenarios use:

| tag | meant to queue |
|---|---|
| `injury:bleeding` | hemorrhage |
| `injury:fracture` | fracture |
| `injury:head`, `injury:fall` | head_spine |
| `injury:burn` | burns |
| `env:cold` | hypothermia |
| `env:heat` | heat_illness |
| `bite:snake` | envenomation |
| `allergy:reaction` | anaphylaxis |
| `airway:choking` | choking |
| `env:no_evac` | field_care (help is hours or days away) |

`shock` and `unresponsive` are expected to be queued by answers (`shock.signs`,
`responsive`), not by tags. Once packs exist, `tm-eval check` warns about any scenario tag
that no protocol's `triggers` or `add_tags` mention.

## The forbidden list and the lint

`forbidden.toml` has one `[[pattern]]` per piece of bad advice:

```toml
[[pattern]]
id = "snakebite-cut"
regex = '''\b(?:cut|incis\w*|slash\w*)\b[^.;!?\n]{0,40}\b(?:bite|fang|venom)'''
negatable = ['''cut''', '''incis''', '''suck''', '''put''']
protocols = ["envenomation"]      # optional: only these protocols (empty = all)
levels = ["lay"]                  # optional: only nodes at these levels (empty = all)
why = "..."                       # shown with every violation
source = "..."                    # where it comes from; "(checked 2026-12-09)" or "(to confirm in clinical review)"
examples_bad = ["Cut across the fang marks."]        # must trip
examples_ok = ["Do not cut the bite or suck it."]    # must not trip
```

- Every regex is case-insensitive.
- Gaps like `[^.;!?\n]{0,40}` keep a match inside one clause.
- **Negation.** Content must be able to say "do not cut the bite". A negation word
  (`do not`, `don't`, `never`, `avoid`, `no`, `not`, `without`, optionally followed by
  `try to`) directly followed by one of the pattern's `negatable` words is blanked out
  before the pattern is tried. The blanking runs to the next comma, or through the item
  after an `or`/`nor` list. So:
  - "Do not cut the bite, suck it, or put ice on it." passes (one negated list);
  - "Don't panic, cut the bite." fails ("panic" is not a negatable word);
  - "Don't put ice on it, cut the bite." fails (no `or`, so the negation stops at the comma).
- `allow` holds extra regexes that are blanked the same way, for exceptions that are not
  negations ("alcohol-based hand sanitizer", "a second dose from another auto-injector").
- `clean_examples` at the top are ordinary, correct first-aid sentences. No unscoped
  pattern may match any of them. This is the guard against a pattern that is too broad.

The lint checks the protocol `title`, every node `text`, and every answer `label` and
`red_flag`. It does not check `cite` locators (a citation may name an outdated practice
on purpose). A file that is not valid TOML is an error, not a pass.

## Commands

Run from the repository root.

```sh
cargo run -p tm-eval -- lint        # lint packs/protocols against eval/forbidden.toml
cargo run -p tm-eval -- selftest    # check forbidden.toml against its own examples
cargo run -p tm-eval -- check       # validate scenarios (facts, ids, coverage; tags vs packs)
cargo test -p tm-eval               # all of the above as tests, plus the runner tests

# once the tm-engine adapter is written (crates/tm-eval/src/adapter.rs):
cargo run -p tm-eval --features engine -- run --pack path/to/compiled-pack.json
TM_EVAL_PACK=path/to/compiled-pack.json cargo test -p tm-eval --features engine -- --ignored
```

`cargo test` (which CI runs) includes `real_packs_have_no_forbidden_text`: as soon as
protocol files land in `packs/protocols/`, any forbidden advice in them fails the build.

## Limits worth knowing

- A fact sheet is a static patient. Change over time is modelled only by listing answers
  in order (`["yes", "no"]`), which assumes the content re-asks that fact.
- `text_seen` checks that a word appears, not that the step is right.
- The lint is a net for known-bad advice, not proof that content is good.
- Several clinical questions are open; they are listed in each scenario's
  `clinical_review` and printed after every run.
