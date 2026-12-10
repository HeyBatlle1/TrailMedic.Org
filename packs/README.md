# TrailMedic packs

This folder is the medical content of TrailMedic. The engine (`crates/tm-engine`) does
not know any medicine. It walks these files, one step at a time, and shows the person
the step it lands on. Change a file here and you change what the app tells someone in an
emergency, so every step has to cite where it came from, and nothing is marked reviewed
until a clinician signs it (see `docs/CLINICAL-REVIEW.md`).

The exact format is defined in `docs/REBUILD-PLAN.md`. This page explains it in plain
language.

## What's here

| File | What it is |
|---|---|
| `sources.toml` | Every document the steps cite: title, publisher, edition, link, the copyright or distribution statement seen on it, and whether its content may be paraphrased (`ingest`, US government public material) or only cited (`cite_only`, copyrighted). |
| `facts.toml` | The things a question can ask about the patient, like `bleeding.severe` or `breathing.normal`. |
| `protocols/<id>.toml` | One emergency per file: `primary_survey`, `hemorrhage`, `shock`, `choking`, `unresponsive`, `head_spine`, `fracture`, `burns`, `hypothermia`, `heat_illness`, `envenomation`, `anaphylaxis`, `field_care` (help is hours or days away). |

## How a protocol file reads

A protocol is a small flowchart. The top says what it is and where it starts:

```toml
[protocol]
id = "shock"
title = "Shock"
version = 1
entry = "sh_signs"                 # the first step
triggers = ["condition:shock"]     # tags that put this protocol in the queue
priority = 5                       # lower runs sooner; primary_survey is 0
```

Then come the steps, each a `[[node]]`. There are four kinds:

- **question**: asks one thing about the patient and branches on the answer.
- **action**: tells the helper to do something, then moves on to one `next` step.
- **measure**: asks for a number (like breaths per minute) and branches on ranges.
  None of the current lay protocols use one (a skipped measure takes the worst range,
  which would put a false red flag on anyone who can't count breaths).
- **outcome**: the end of the protocol. It says how urgently the person needs to get out
  (`evacuate = "now" | "soon" | "self" | "none"`).

Every node also carries:

- `level`: who the step is written for. Almost everything here is `"lay"` (an untrained
  bystander). A step that needs training is `"trained"` or `"medic"`; it is tagged, not
  hidden, and its text opens by saying who it is for (one so far: `fc_tq_medic`).
- `review`: `"unreviewed"` until a clinician signs it.
- `cite`: at least one source id from `sources.toml` plus a `locator` saying exactly where
  in that source (section, page, heading).

An action node also has a `bucket`, which decides where the old results screen lists it:
`immediate` (do it now), `assess` (check this), `next` (after the emergency steps).

### Questions, facts and "not sure"

A question names the fact it asks about with `asks = "..."`. Because questions are tied to
facts and not to screens, a test can describe a patient ("bleeding.severe = yes,
bleeding.location = limb") and check what the app tells them, even after the wording
changes.

Each answer is a `[[node.answer]]` under the question:

```toml
  [[node.answer]]
  value = "yes"
  label = "Yes"
  next = "sh_bleeding_first"
  severity = "critical"            # optional: raises the overall severity
  red_flag = "Signs of shock"      # optional: added to the red-flag list
  add_tags = ["condition:shock"]   # optional: queues another protocol
```

The rules that keep a scared person safe:

1. **Every question has a "Not sure" answer** (`value = "unsure"`).
2. **"Not sure" goes wherever the worst answer goes.** The worst answer is the one with
   the highest `severity`. If someone can't tell whether the bleeding is serious, the
   app treats it as serious. In these files "Not sure" also copies the worst answer's
   `severity`, `red_flag` and `add_tags`.
3. **Severity only goes up.** It starts at `minor` and an answer can raise it to
   `moderate`, `serious` or `critical`, never lower it.

### How protocols chain together

The primary survey always runs first. Its screening questions add tags such as
`injury:bleeding` or `env:cold`, and every protocol whose `triggers` list that tag joins
the queue, in `priority` order. The intake screen in the app can add the same tags
directly.

| Tag | Protocol | Priority |
|---|---|---|
| `airway:choking` | choking | 1 |
| `injury:bleeding` | hemorrhage | 2 |
| `condition:unresponsive` | unresponsive | 3 |
| `allergy:severe` | anaphylaxis | 4 |
| `condition:shock` | shock | 5 |
| `env:heat` | heat_illness | 6 |
| `env:cold` | hypothermia | 7 |
| `bite:snake` | envenomation | 8 |
| `injury:head_spine` | head_spine | 9 |
| `injury:burn` | burns | 10 |
| `injury:fracture` | fracture | 11 |
| `env:no_evac` | field_care | 20 |

### Loops

A protocol may go back to an earlier step only through a node marked `recheck = true`
with a `max_visits` limit. The choking protocol uses this: back blows and thrusts, "still
choking?", "still awake?", and round again.

## How to add a protocol

1. Find a source and read it. Add it to `sources.toml` with the distribution or copyright
   statement you actually saw. US government public material can be `ingest`; anything
   copyrighted is `cite_only` and must never be quoted.
2. If a question needs a patient fact that doesn't exist, add it to `facts.toml` with a
   comment saying why.
3. Create `protocols/<id>.toml`. The file name must equal the protocol `id`. Ids use only
   lowercase letters, digits and `_`, and node ids must be unique across the whole pack
   (a short prefix per protocol, like `hem_` or `bu_`, keeps them apart).
4. Write each step in plain words a frightened stranger can follow. No medicine doses,
   no plant remedies. If you can't source a step, leave it out.
5. Give every node `level`, `review = "unreviewed"`, and at least one `cite` with a
   locator you actually saw.
6. Make sure every step can be reached from `entry`, every `next` points at a real node,
   every path ends in an `outcome`, and every question has an `unsure` answer that goes
   where its worst answer goes.
7. Choose a `triggers` tag, and add a screening question to `primary_survey` that adds
   that tag, if the primary survey should find it.
8. Run the pack linter (`tm-pack lint`) and the eval scenarios, then add the new nodes to
   the sign-off table in `docs/CLINICAL-REVIEW.md`.
