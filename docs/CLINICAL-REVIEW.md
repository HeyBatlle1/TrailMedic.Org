# Clinical review: TrailMedic lay protocol packs

Status: **nothing here is clinically reviewed.** Every node in `packs/protocols/` carries
`review = "unreviewed"`. This document is the reviewer's starting point: what was wrong
in the old guides, where sources disagree and which way the packs went, which nodes need
a clinician's signature, what was left out on purpose, and one legal question that is
still open.

Sources are named by their id in `packs/sources.toml`. "Read" below means the page or
section was actually opened in this pass (2026-12-09). Copyrighted sources
(`cite_only`) are cited, never quoted; pack wording is written fresh.

---

## A. Errors in the old `Guides.tsx` content

`sb1-y838qkrb 2/src/pages/Guides.tsx` holds ten static guides. Each row below was checked
against the sources read. "Not verified" means no source read in this pass confirms or
refutes the claim; those items were left out of the packs rather than carried over.

| # | Guide | What it says | Why it's wrong | Corrected guidance (packs) | Source |
|---|---|---|---|---|---|
| 1 | Hemorrhage Control | "Elevate injury above heart level if possible" | Not part of any current bleeding sequence read. Every current lay source goes straight from firm direct pressure to a tourniquet (limb) or wound packing (where a tourniquet can't go). Lifting the limb spends time and hands that should be pressing. | Removed. Press hard; tourniquet for arm/leg; pack and press elsewhere. | `aha-fa-2024-top-things` item 2; `usuhs-stb`; `ready-uha-bleeding` p. 57; `redcross-bleeding` (none of them includes elevation) |
| 2 | Hemorrhage Control | "Apply pressure to arterial pressure points" (brachial, femoral, carotid) | Same: absent from every current source read. Pressing the side of the neck is listed as a "pressure point." Earlier AHA/ARC first-aid guidance advised against pressure points and elevation; that older text was not re-opened in this pass, so the reviewer should confirm. | Removed. | as row 1 |
| 3 | Hemorrhage Control | Tourniquet: "maximum 2 hours" next to "Do NOT remove once applied"; "Mark 'TK' and time on patient's forehead" | The two lines contradict each other and invite a lay person to loosen it at the 2-hour mark. Lay sources say never loosen or remove it; professionals take it off. | Never loosen or remove it. Write the time it went on, on the tourniquet or the skin, and tell rescuers. | `usuhs-stb` "Serious bleeding on an arm or leg" step 7; `usuhs-stb-jit` APPLY PRESSURE step 6; `tccc-2016` Tactical Field Care para 4 |
| 4 | Fracture Management | "Apply traction only if circulation compromised" | Pulling a limb into line is a trained skill. The lay source says not to straighten the injured part. | Poor circulation below an injury = get help now; don't pull or straighten. Traction is off the lay path. | `redcross-fractures` What Not to Do, Care Step 4 |
| 5 | Fracture Management | "Monitor for shock - elevate legs" | A fracture is trauma. AHA/ARC 2024 limits leg raising for shock to people *without* trauma (and even then only "may be reasonable", Class 2b). Lifting a broken leg or a pelvis injury can do harm. | Shock: flat on the back, legs not raised if injured in any way; side position if the airway is at risk. | `aha-arc-fa-2024` sec 5.2 recs 1-3 |
| 6 | Thermal Injury | "Cool with room temperature water 10-20 minutes" | Close but not right: cool running water, not room temperature; the Red Cross range is 5-20 minutes, lukewarm only when cool isn't available, with a watch for hypothermia on large burns. | Cool, clean running water 5 to 20 minutes; chemical and electrical 15+; no ice; watch for getting cold. | `redcross-burns`; `usfa-burns` |
| 7 | Thermal Injury | "Conscious patient: sips of water" | Not in any source read for burns. | Removed. | - |
| 8 | Hypothermia | "Body-to-body contact in sleeping bag" | AHA/ARC 2024 rates body-to-body rewarming as no better than other active methods (Class 3: No Benefit). CDC still lists skin-to-skin as an option, so this is a disagreement, not an outright error (see B). | Not used; insulate, vapor barrier, wrapped heat sources on the trunk. | `aha-arc-fa-2024` sec 7.7 rec 7; `cdc-hypothermia` step 3 |
| 9 | Hypothermia | "Apply heat packs to trunk, neck, armpits, groin" (no wrapping) | Heat sources need insulation between them and the skin; small chemical packs are not enough as the main method. | Wrap each heat source in cloth; never straight on skin. | `aha-arc-fa-2024` sec 7.7 recs 3 and 8 |
| 10 | Envenomation | "Immobilize bitten extremity below heart level" | Neither source read gives a height for the limb. NIOSH says a comfortable, neutral position; AHA/ARC 2024 says rest and immobilize and does not address elevation. "Below the heart" is folklore with no support in what was read. | Bitten limb resting in a comfortable, natural position; person calm and still; carried if possible. | `niosh-snakes` First Aid; `aha-arc-fa-2024` sec 7.4 rec 2 |
| 11 | Envenomation | DO NOT list omits electric shock, pressure bandaging, driving yourself, and pain relievers | AHA/ARC 2024 rates electric shock and pressure immobilization as potentially harmful in North America; NIOSH says don't drive yourself and don't take aspirin, ibuprofen or naproxen. | Added to the "do not" step. | `aha-arc-fa-2024` sec 7.4 recs 4-8; `niosh-snakes` What Not to Do |
| 12 | Envenomation | Spider/scorpion "cold compress"; marine "vinegar (jellyfish), hot water (stingray), no fresh water" | Not verified: AHA/ARC 2024 secs 7.5 and 7.6 exist but were not read. | Left out of the packs. | - |
| 13 | Airway Management | "Jaw thrust (spinal injury)", "Head tilt-chin lift" | Trained airway maneuvers; AHA/ARC 2024 tells lay helpers to leave a suspected spine injury as found. Not wrong for trained rescuers, wrong for this audience. | Off the lay path. CPR prompt is compressions first, breaths only if taught and willing. | `aha-arc-fa-2024` sec 5.1 rec 5; `aha-bls-adult-2025` sec 6.2 |
| 14 | Natural Medicine | Willow bark: "Max: 6 cups/day (equivalent to ~1200mg aspirin)" | False equivalence. The EMA assessment puts 240 mg of salicin at roughly the serum salicylate exposure of only 50-87 mg aspirin, finds willow's effect on platelets "significantly lower" than aspirin's, notes salicin content varies by species and plant, and lists the traditional uses as contraindicated under 18. A cup count cannot be converted to an aspirin dose. | Whole guide dropped (see D). | `ema-salix` secs 1.1, 2.2, 4.1.1 |
| 15 | Natural Medicine | "Wild Ginger: Anti-nausea ... Max: 4g daily ... Pregnancy: Limit to 1g daily" | In North America "wild ginger" is *Asarum* (e.g. *Asarum canadense*), which FDA Import Alert 54-10 lists among botanicals known or suspected to contain aristolochic acid, which the alert calls a potent carcinogen and nephrotoxin causing kidney damage and failure. The doses given are the kind quoted for culinary ginger (*Zingiber officinale*, the species NCCIH's ginger page covers, an unrelated plant); the specific 4 g / 1 g figures were not found in the NCCIH page and are not verified. Either way the guide tells people to eat a toxic plant at a dose meant for a different one. | Dropped. | `fda-ia-54-10`; `nccih-ginger` |
| 16 | Natural Medicine | Pine needle tea, "2-3 cups daily"; only warning is Ponderosa in pregnancy | No yew warning. Yew (*Taxus*) needles are poisonous, and adults have been poisoned by brewing tea from yew needles. The "5x more vitamin C than oranges" and Ponderosa claims were not verified. | Dropped. | `ncpc-yew` |
| 17 | Natural Medicine | Plantain "natural antibiotic", yarrow "hemostatic", mullein smoking, birch bark tea dosing | Not verified; foraged remedies with doses are out of scope for a lay emergency tool. | Dropped. | - |
| 18 | Pediatric Emergency | "Natural medicine modifications: 1/4 adult dose for ages 2-6, 1/2 dose for ages 6-12"; "Pine needle tea: Safe in small amounts for children >2 years" | Herb dosing for children with no source; the willow assessment lists children as contraindicated; pine needle tea carries the yew risk above. | Dropped. | `ema-salix` sec 2.2; `ncpc-yew` |
| 19 | Pediatric Emergency | Acetaminophen 10-15 mg/kg, ibuprofen 5-10 mg/kg | Medicine dosing. Lay users do not dose medicines in this app (scope rule). Figures not checked. | Dropped. | - |
| 20 | Pediatric Emergency | "Oral rehydration: 5ml every 5 minutes for infants", "Avoid plain water in infants - can cause seizures" | Not verified. | Dropped. | - |
| 21 | Shock | "Legs elevated 12 inches (unless spinal injury)" | AHA/ARC 2024: alert person in shock lies flat on the back; side position if the airway is at risk or they can't be watched; leg raising only considered without trauma and only Class 2b. "Unless spinal injury" is the wrong exclusion: any trauma excludes it. | Flat; side if airway at risk; no leg raising if injured. | `aha-arc-fa-2024` sec 5.2 recs 1-4 |
| 22 | Shock | "IV access if trained", "Urine output 30 ml/hour" | Not lay skills or lay observations. | Off the lay path. | - |
| 23 | Shock | "Conscious patient: Small sips of water" | Not in any shock source read. | Removed; no food/fluid advice for shock in the packs. | - |
| 24 | Toxic Plants | "Activated charcoal if available" | A medicine with dosing and contraindications; not a lay step in this app. Not verified against a source in this pass. | Guide not carried into packs (no protocol id for poisoning). | - |

Items in `Guides.tsx` that checked out and are carried into the packs in fresh words:
direct pressure first; tourniquet for life-threatening limb bleeding and note the time;
splint in the position found and check circulation below; no ice/butter on burns; remove
jewelry before swelling; handle severe hypothermia gently; no alcohol; don't rub the limbs;
snakebite: calm, still, rings off, mark the swelling, no cutting/suction/tourniquet/ice;
adult choking 5 back blows + 5 abdominal thrusts (this now matches AHA 2025); infant
5 back blows + 5 chest thrusts; no blind finger sweeps.

## B. Where sources disagree, and what the packs chose

The rule applied: when sources disagree, take the choice that is safer for an untrained
person in the backcountry, and say so here.

| Topic | Source A | Source B | Packs chose | Why |
|---|---|---|---|---|
| Leg elevation in shock | AHA/ARC 2024 sec 5.2 rec 3: raising the feet may be reasonable when there is no trauma (Class 2b) | Guides.tsx: 12 inches unless spinal injury | Never raise legs on the lay path; text says don't raise them if injured in any way | Wilderness shock is mostly trauma; the lay helper can't rule out a pelvis, hip, leg or spine injury; the benefit is weak (2b). |
| Wound packing by lay people | `redcross-bleeding`: packing "only if trained" | `aha-fa-2024-top-things` item 2 and `acs-stb-journalists`: tourniquet or packing depending on wound location, taught to the public | Packing is on the lay path for groin/armpit/neck/scalp, with "chest or belly: press only"; flagged for sign-off (C) | Pressure alone often fails on deep junctional wounds and there is no tourniquet option there; the lay Stop the Bleed course teaches it. The reviewer may move it to `level = "trained"`. |
| Second tourniquet position | `tccc-2016` para 4: side by side with the first | `usuhs-stb`: above the first, closer to the body | "Right above the first, closer to the body" | Satisfies both. |
| How long to hold pressure | `tccc-2016` para 4: at least 3 minutes (with hemostatic gauze) | `usuhs-stb`: at least 5 minutes before checking | 5 minutes | Longer; plain gauze or cloth, not hemostatic. |
| Open chest wound | `aha-fa-2024-top-things` item 7; `aha-fa-2024-highlights` p. 8: leave open, nonocclusive dressing, or vented seal; loosen if breathing worsens | (older teaching of occlusive three-sided dressings; not read) | Leave open or cover loosely, never airtight; remove the cover if breathing worsens | Current guideline. |
| Burn cooling time | `usfa-burns`: 3-5 minutes | `redcross-burns`: 5-20 minutes; chemical/electrical 15+ | 5 to 20 minutes; chemical/electrical 15+; watch for getting cold | Longer cooling where it's safe, bounded by hypothermia risk outdoors. |
| Skin-to-skin rewarming | `cdc-hypothermia` step 3: skin-to-skin under loose dry layers is an option | `aha-arc-fa-2024` sec 7.7 rec 7: no benefit over other active methods | Not used; insulation, vapor barrier, wrapped heat sources | The newer graded guideline. Not harmful, so a reviewer may add it as a fallback when nothing else is available. |
| Drinks in hypothermia | `cdc-hypothermia` step 4: warm drinks; nothing to an unconscious person | `aha-arc-fa-2024` sec 7.7 rec 5: high-calorie food or drink only when alert and able to swallow safely | Warm sweet drinks or high-energy food, only if fully alert and able to swallow | Combines both with the stricter gate. |
| Where to put heat packs | `cdc-hypothermia`: chest, neck, head, groin | (common teaching includes armpits; not in sources read) | Chest, neck and groin, wrapped | Sourced locations only. |
| Heat stroke cooling endpoint | `niosh-heat`: cool quickly (no endpoint) | `aha-arc-fa-2024` sec 7.9: neck-down cold-water immersion up to 15 minutes or until neurologic symptoms resolve; core-temperature target 39 C only for trained providers (2b) | Immerse up to 15 min or until thinking clearly; otherwise wet, fan and cold packs until help arrives or they act normally | Lay helpers can't measure core temperature. |
| "Cool first, evacuate second" in heat stroke | Both sources read say cool on scene while emergency help is called | (The WMS heat illness guideline is reported to say this explicitly; its full text was not read) | Text says start cooling now, where you are, and don't wait | Matches what was read; the WMS wording is not cited. |
| Adult choking technique | `aha-bls-adult-2025` sec 10.1: alternate 5 back blows and 5 abdominal thrusts | Earlier AHA (abdominal thrusts first; not read) | AHA 2025 | Current guideline. |
| Choking, age not known | `aha-pbls-2025` 6.3: no abdominal thrusts for infants | `aha-bls-adult-2025` 10.3: back blows with chest thrusts are acceptable for adults who can't be encircled | "Not sure" age routes to back blows + chest thrusts | Safe at every age; abdominal thrusts are not. |
| Snakebite pressure bandage | Used for some snakes outside North America (not read) | `aha-arc-fa-2024` sec 7.4 rec 8: potentially harmful in North America | Explicitly "do not" | North America scope. |

## C. Nodes a clinician must sign before release

Every node in every protocol needs a signature before `review` can change. These are the
ones where this pass made a judgment call, combined sources, or wrote beyond what a single
source says. Review them first.

| Protocol | Node(s) | What to check |
|---|---|---|
| primary_survey | order of `ps_*` nodes | Order is scene, response, (choking), call, bleeding, breathing, shock, then screens. In the unresponsive branch bleeding is asked before breathing. Confirm the order for a lone lay helper. |
| primary_survey | `ps_call_resp`, `ps_call_unresp`, `an_help` | "Satellite device's SOS" is not covered by `noaa-sarsat-406`, which covers 406 MHz PLBs only. Needs a source or rewording. |
| primary_survey | `ps_out_choking` | Choking ends the primary survey early so the choking protocol (priority 1) runs next; the other screens are skipped until the survey is rerun. |
| primary_survey | `ps_cpr` | Adult CPR prompt inside the survey; child/infant detail lives in `un_cpr`. |
| hemorrhage | `hem_pack` | Lay wound packing (see B). Neck wounds included per `redcross-bleeding`'s list. |
| hemorrhage | `hem_tourniquet` | One node covers both "have a tourniquet" and "no tourniquet" (no fact for tourniquet availability). Improvised tourniquets deliberately not mentioned. |
| hemorrhage | `hem_torso` | Open chest wound wording. |
| hemorrhage | `hem_location` (unsure -> `hem_pack`) | "Not sure where" routes to pack-and-press with a "chest or belly: press only" caveat. |
| shock | `sh_flat`, `sh_side` | No leg raising (B). |
| choking | `ch_bb_abd`, `ch_bb_chest` | No hand-position detail is given (sources read don't describe it); needs a clinician's wording and ideally illustrations. `max_visits = 10` is arbitrary. |
| choking | `ch_age` | Unsure age routes to chest thrusts (B). |
| unresponsive | `un_cpr` | One node for adult, child and baby; depths from AHA 2025; breaths "if taught and willing"; no ratio given (not in sections read). |
| unresponsive | `un_spine_still`, `hs_still` | Rolling a possible spine injury onto the side when the airway is at risk. AHA 5.1 rec 5 covers responsive people only; the side-position rule borrowed from 5.2 is about shock. No log-roll technique is given. |
| head_spine | `hs_out_watch` | Evacuate "soon" for a head injury with no danger signs. |
| fracture | `fx_splint`, `fx_splint_n` | "Pad it and tie it to something stiff" is the improvised-splint method; `redcross-fractures` doesn't cover splinting and `tccc-2016` is medic-level. |
| fracture | `fx_pelvis_act` | No pelvic binder on the lay path. |
| burns | `bu_cool` | 5-20 minute range (B). |
| burns | `bu_special`, `bu_out_self` | Thresholds for "see a professional" vs "trail care". |
| hypothermia | `hy_sev_wrap`, `hy_sev_heat` | Wet clothes off only if quick; heat-pack placement (B). |
| heat_illness | `he_stroke_cool` | Cold-water immersion in natural water: someone must hold the person and keep the head out; drowning risk with an altered person. |
| envenomation | `en_still` | "Carry rather than walk" is often not possible; the source wording is "minimize exertion without delaying care." |
| anaphylaxis | `an_assist`, `an_no_epi` | Helping with the person's own device per its printed instructions; "only use one prescribed to them" is a scope rule, not a source statement. |
| anaphylaxis | (missing) | AHA/ARC 2024 sec 6.5 rec 4 says a repeat dose may be considered if there's no response and EMS is more than 5-10 minutes away (Class 2b). Left out because it is a dosing decision. In the backcountry EMS is almost always more than 10 minutes away, so a clinician should decide whether to add "if they have a second auto-injector and are not improving, follow the device's instructions about a second dose." |
| all | every `outcome` | The `evacuate` level (now / soon / self) on each outcome. |

## D. Dropped on purpose

- **"Natural Medicine & Dosages" guide, all of it.** Foraged-plant remedies with doses
  have no place in a tool for scared, untrained bystanders. Four of its items were checked
  and are wrong or dangerous (rows 14-16, 18 above). Plant identification errors in the
  field can be fatal (wild ginger, yew), and nothing in it treats an emergency.
- **Pediatric herb dosing** ("1/4 adult dose ages 2-6..."), **pine needle tea for
  children**, and **pediatric medicine dosing** (acetaminophen, ibuprofen). Lay users do
  not dose medicines in this app. Children are covered inside each protocol where the
  sources give child-specific steps (choking, CPR depth, head-injury danger signs).
- **Toxic Plants & Poisons guide.** No poisoning protocol is in the required set;
  activated charcoal is a medicine. Candidate for a later protocol built on a poison
  center source.
- **Spider, scorpion and marine envenomation.** AHA/ARC 2024 secs 7.5 and 7.6 exist but
  were not read.
- **Frostbite.** AHA/ARC 2024 sec 7.8 was read and could support a protocol; not in the
  required set for this pass.
- **Fluids by mouth for shock and burns.** No source read supports it.
- **Hypothermia temperature stages.** A lay helper rarely has a way to measure core
  temperature; the packs use signs instead.
- **Second epinephrine dose.** See C.

## E. Is triage-decision software a regulated medical device?

Unresolved. Software that walks a specific patient's answers to a specific treatment and
urgency recommendation may meet the FDA definition of a medical device (or of device
software that is not exempt as clinical decision support), even when the content is
first-aid education. Whether TrailMedic stays inside FDA's general-wellness /
first-aid-education space, or needs clearance or an enforcement-discretion position,
needs a **regulatory lawyer** before the engine is released to the public. Nothing in this
pass answers it, and the packs should not be described as diagnostic.

## Sources that could not be reached in this pass

- **Ranger Handbook TC 3-21.76 (2017)**, Chapter 15 First Aid. The cover and table of
  contents were read on irp.fas.org (distribution: "Approved for public release;
  distribution is unlimited", dated 26 April 2017; Chapter 15 First Aid starts p. 15-1).
  The full PDF could not be downloaded from this environment and the web reader stopped
  in Chapter 2, so no step cites it. Mirrors were not used.
- **Current TCCC guidelines** (deployedmedicine.com) require sign-in. The 2016 edition on
  a US Marine Corps site was used instead and is marked superseded.
- **Wilderness Medical Society practice guidelines** (hypothermia 2019, heat illness 2024,
  spinal cord protection 2024): only abstracts/summaries were reachable; none is cited.
- **AHA/ARC 2024 trauma sections** (bleeding, burns cooling, spine, fractures, concussion):
  past the length the reader could reach; the 2024 Highlights PDF and Top Things to Know
  page were used for the parts they cover.
- **Ready.gov "Until Help Arrives" web tutorial** and the **ACS lay Stop the Bleed
  presentation**: fetch failed.

---

## F. Field-care lane (2026-12-09): prolonged care, spine facts, Ottawa rules

What this pass added: a new protocol `field_care` (help is hours or days away), a
primary-survey screen that reaches it, spine questions in `head_spine`, and the Ottawa
ankle and foot rules in `fracture`. Every node is `review = "unreviewed"`. Sources are
listed in `packs/sources.toml`; "read" means the pages named were actually opened.

### F.1 Sources

Read and cited:

- `jts-pcc-2021` JTS Prolonged Casualty Care CPG (ID 91): pp. 1 to about 35 (through Pain
  Management). Written for military medical personnel.
- `jts-nursing-pcc-2025` JTS Nursing Interventions, Wound Care and Splint Management in PCC
  (ID 70): whole document as summarised by the reader.
- `usu-pcc-lay-2025` USU/HJF *A Practical Guide to Prolonged Casualty Care* (layperson's
  guide): front matter, Chapters 1-4, Chapter 5 pp. 65-74. CC BY-NC-SA, cited only.
- `nps-emergency-plan` NPS Outdoor Emergency Plan; `usfs-backcountry` USFS Pacific
  Southwest backcountry safety (stay put, sending for help, signals in threes).
- `wms-spine-2013` WMS Spine Immobilization guideline 2013 (full text, free access);
  `wms-spine-summary-2024` WMS summary page of the 2024 update.
- `aafp-ankle-2012`, `aafp-ankle-2004` (Ottawa ankle and foot rules, SORT grades).

Could not be reached, so nothing is written from them:

- The rest of the USU layperson guide (pp. 75 on): pressure sores and toileting in
  Ch. 5, bleeding (Ch. 6), wounds and fractures (Ch. 13), and the appendices on
  tourniquets, dressings, oral rehydration and urine output. The PDF reader stopped at
  p. 74. These chapters are the best lay source for this protocol; a reviewer with the
  book should check `fc_*` nodes against them first.
- JTS PCC CPG pp. 36 on (antibiotics, wound care table, splinting, burns).
- WMS Spinal Cord Protection 2019 and 2024 full text (paywalled; only the abstract and
  the WMS summary page were read). The 2013 guideline still allowed collars; the packs
  follow the 2024 summary (no rigid collar).
- Current TCCC guidelines (sign-in), as before.
- No source was found that gives a lay rule for **when to carry or walk someone out
  instead of waiting**. The packs say stay put unless staying is a danger to life (NPS),
  and stop there.

### F.2 New and changed nodes

| Protocol | Node(s) | What to check |
|---|---|---|
| primary_survey | `ps_delay_r`, `ps_delay_u` (new) | "More than about an hour" is the threshold for prolonged care (JTS Role 1a is under 1 hour). Asked at the end of each branch, after the life threats; not asked on the CPR branch, so field care never runs for someone receiving CPR unless the intake tag adds it. |
| field_care | `fc_plan` | "Stay put; move only if staying is a danger to life" (NPS). Is that right for a lay helper when help may be days away? |
| field_care | `fc_signal` | Send two or more for help; if alone, stabilise then go (NPS). Leaving a casualty alone is a hard call; the text does not decide it for them. PLB only: satellite messenger SOS still has no source (same gap as `ps_call_*`). |
| field_care | `fc_visible` | Threes, mirror, ground signals, fire only when fire danger is low (USFS, NPS). |
| field_care | `fc_shelter` | Warm, dry, insulated from the ground, vapor barrier (JTS PCC, USU guide, AHA/ARC 7.7). |
| field_care | `fc_tq`, `fc_tq_check` | Lay: check tightness at every check and after every move, keep the time visible, never loosen or remove, however long. |
| field_care | `fc_tq_medic` (`level = "medic"`) | States the JTS conversion windows (under 2 h TCCC, 2 to 6 h PCC, never after 6 h) and opens with "trained medics only". It is shown to lay users, tagged. Keep it, move it to a responder pack, or drop it? |
| field_care | `fc_log` | Check every 15 to 30 minutes while badly hurt (JTS critical interval), less often once steady. Adult danger limits for breathing, fewer than 10 or more than 24 a minute, come from the WMS 2013 field algorithm's "severe injury" definition. **No child or infant ranges were sourced.** Pulse is counted but has no danger limit in the text. AVPU is written out in plain words. |
| field_care | `fc_alert`, `fc_drink`, `fc_nil_mouth` | Fluids and food only if fully alert, can swallow, not vomiting. No exclusion for belly injuries (JTS gives oral fluids to "any casualty who can tolerate it"; no lay source read addresses abdominal trauma). No rehydration recipe (the lint would rightly read teaspoons as a dose; the text says mix as the packet says). Someone who stays drowsy for a day gets nothing by mouth: needs a clinician's rule. |
| field_care | `fc_wounds` | Daily wash and irrigation with drinking water, dressing changes; packing and dressings that stopped a bad bleed stay in place. |
| field_care | `fc_infect`, `fc_infect_act` | Infection signs from JTS (color, drainage, pain, odor) plus fever over 38 C. Severity serious, evacuation stays at the field-care default (soon) unless they get worse. Should infection with fever be "now"? Antibiotics are not mentioned (scope). "Red streaks" was left out: no source read. |
| field_care | `fc_skin` | Turn at least every two hours, hourly on hard ground; pad back of head, elbows, tailbone, heels; non-blanching redness (JTS ID 70). With a possible spine injury, shift only with helpers keeping head, neck and body in line. **No lay log-roll technique** is given; WMS 2024 prefers lift-and-slide over log-roll. Needs wording and an illustration. |
| field_care | `fc_toilet` | Any container; record each pee; much less pee can mean more fluid needed or getting worse; cathole 15-20 cm, 200 m from water. No urine-color guidance (not in sources read). |
| field_care | `fc_worse`, `fc_keep`, `fc_worse_act` | Recheck loop, `max_visits = 4`, then the hold outcome. "Getting worse" sends the helper back to the primary survey; a clinician may want a specific re-bleed or tourniquet check first. `max_visits` is arbitrary. |
| field_care | `fc_out_hold` (soon), `fc_out_worse` (now) | Field care never lowers evacuation (the engine keeps the highest), but its hold outcome is "soon", so a probable sprain with no signal reads "soon" rather than "self". |
| head_spine | `hs_neuro_hi`, `hs_neuro_lo` (new) | Numbness, tingling, weakness or can't move a limb, with a wiggle-and-squeeze check. Any yes: critical, spinal cord protection, now (WMS 2013 step 4; NEXUS; Canadian rule paresthesias). Asked even without a high-energy mechanism. |
| head_spine | `hs_neck_lo` (new) | Neck or midline back pain without a high-energy mechanism: treat as a possible neck injury, evacuate now. Lay helpers are not asked to press on the spine (NEXUS midline tenderness is a clinician's test). |
| head_spine | `hs_cord` (new) | Keep still, padding on both sides of the head, no stiff collar (WMS 2024 summary), don't let them walk or sit up (inferred from "reduce motion"; confirm), side position with the body in line if they vomit. |
| head_spine | (unchanged) | With a high-energy mechanism the lay path never rules a spine injury out, even with no pain and no neurologic signs. WMS lets trained rescuers use NEXUS or the Canadian rule (Grade 1A) and lets alert, reliable patients self-extricate. Should any lay rule-out exist when help is days away? |
| fracture | `fx_support` (changed) | "Don't ask them to test it by moving or standing on it" became "Don't force them to move it or stand on it", because the Ottawa question asks whether they can take four steps now. Red Cross says not to assume no break because they can move it; the Ottawa bone-tenderness check is what answers that. |
| fracture | `fx_ankle`, `fx_ottawa_walk`, `fx_ottawa_bone` (new) | Ottawa ankle and foot rules, asked only for an ankle or foot with no deformity, open wound, hip/pelvis/thigh injury or poor circulation. Children under 5 answer no (rules validated from age 5). The four bone points are described in plain words; they need an illustration and a reviewer's wording. The rules were validated in emergency departments, applied by clinicians. |
| fracture | `fx_sprain`, `fx_out_sprain` (new, evacuate **self**) | Probable sprain: firm wrap or lace-up support, cold for pain, walk as pain allows (AAFP 2012, SORT B). This is the only new path that lowers an expected evacuation (`minor-ankle-sprain-bears-weight` now expects at most "self"). |

### F.3 Judgment calls a clinician should know about

- **The text lint.** `eval/forbidden.toml` pattern `medicine-dose-words` matches "every N
  hours" written with digits. The turning interval in `fc_skin` is written "every two
  hours" in words. It is a repositioning interval, not a dose, so the wording is honest,
  but the reviewer should know the lint did not look at it.
- **No measure node.** A skipped measure takes the worst range, which would put a false
  "breathing very slow" red flag on anyone who can't count breaths. The breathing limits
  are in the log text instead, and the recheck question asks about change.
- **Several new facts are compound** (`wound.infection_signs`,
  `condition.worsening`, `spine.neuro_signs`): any one sign means yes.
- **Field care runs last** (priority 20). In an everything-unsure case the injury
  protocols come first and warmth and signalling come only at the end of the session.
  An early "keep them warm" already exists in `ps_warm_r` and `ps_warm_u`.

### F.4 Still needs a source (not written)

- When to walk or carry someone out rather than wait.
- Child and infant vital-sign ranges for the log.
- Lay log-roll or lift-and-slide technique.
- Pain care in prolonged lay care (no medicines on the lay path; non-drug measures
  not sourced).
- Frostbite and cold injury during an overnight hold (AHA/ARC 7.8 was read in the
  first pass but no frostbite protocol exists).
- When lay CPR may stop when no help is coming.
- Eye care, mouth care and clot prevention for someone lying for days (JTS ID 70
  covers mouth care for medical responders; not carried into the lay text).
