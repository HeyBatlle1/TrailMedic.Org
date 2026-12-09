//! `tm-eval` command line. Run from the repository root.
//!
//! ```text
//! tm-eval lint     [--packs DIR] [--forbidden FILE]   safety lint over pack text
//! tm-eval selftest [--forbidden FILE]                 check forbidden.toml against its examples
//! tm-eval check    [--scenarios DIR] [--packs DIR]    validate scenarios (and tags/facts vs packs)
//! tm-eval run      --pack FILE [--scenarios DIR]      run scenarios (needs the `engine` feature)
//! tm-eval guard    [--pack DIR|FILE] [--cases DIR]    run eval/guard through tm-guard (`guard` feature)
//! ```

use std::path::PathBuf;
use std::process::ExitCode;

use tm_eval::guard;
use tm_eval::lint::{self, Forbidden};
use tm_eval::{PROTOCOL_IDS, Scenario, Vocabulary};

struct Args {
    cmd: String,
    packs: PathBuf,
    forbidden: PathBuf,
    scenarios: PathBuf,
    facts: PathBuf,
    pack: Option<PathBuf>,
    cases: PathBuf,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().ok_or_else(usage)?;
    let mut a = Args {
        cmd,
        packs: "packs/protocols".into(),
        forbidden: "eval/forbidden.toml".into(),
        scenarios: "eval/scenarios".into(),
        facts: "packs/facts.toml".into(),
        pack: None,
        cases: "eval/guard".into(),
    };
    while let Some(flag) = it.next() {
        let val = it.next().ok_or(format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--packs" => a.packs = val.into(),
            "--forbidden" => a.forbidden = val.into(),
            "--scenarios" => a.scenarios = val.into(),
            "--facts" => a.facts = val.into(),
            "--pack" => a.pack = Some(val.into()),
            "--cases" => a.cases = val.into(),
            _ => return Err(format!("unknown flag {flag}\n{}", usage())),
        }
    }
    Ok(a)
}

fn usage() -> String {
    "usage: tm-eval <lint|selftest|check|run|guard> [--packs DIR] [--forbidden FILE] \
     [--scenarios DIR] [--facts FILE] [--pack FILE|DIR] [--cases DIR]"
        .into()
}

fn main() -> ExitCode {
    match parse_args().and_then(dispatch) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("tm-eval: {e}");
            ExitCode::from(2)
        }
    }
}

fn dispatch(a: Args) -> Result<bool, String> {
    match a.cmd.as_str() {
        "lint" => {
            let f = Forbidden::load(&a.forbidden)?;
            let report = lint::lint_dir(&a.packs, &f)?;
            print!("{}", lint::render(&report));
            Ok(report.violations.is_empty())
        }
        "selftest" => {
            let f = Forbidden::load(&a.forbidden)?;
            let errs = f.self_test();
            for e in &errs {
                println!("{e}");
            }
            println!(
                "selftest: {} pattern(s), {} problem(s)",
                f.patterns.len(),
                errs.len()
            );
            Ok(errs.is_empty())
        }
        "check" => check(&a),
        "run" => run(&a),
        "guard" => guard(&a),
        other => Err(format!("unknown command {other}\n{}", usage())),
    }
}

fn vocabulary(a: &Args) -> Result<Vocabulary, String> {
    if a.facts.exists() {
        let src = std::fs::read_to_string(&a.facts).map_err(|e| e.to_string())?;
        Vocabulary::from_facts_toml(&src)
    } else {
        Ok(Vocabulary::builtin())
    }
}

fn check(a: &Args) -> Result<bool, String> {
    let vocab = vocabulary(a)?;
    let scenarios = Scenario::load_dir(&a.scenarios)?;
    let mut ok = true;
    for s in &scenarios {
        for e in s.validate(&vocab) {
            println!("{}: {e}", s.name);
            ok = false;
        }
    }
    for p in PROTOCOL_IDS {
        if !scenarios
            .iter()
            .any(|s| s.expect.protocols_run.iter().any(|x| x == p))
        {
            println!("coverage: no scenario requires protocol {p} to run");
            ok = false;
        }
    }
    if a.cases.exists() {
        let problems = guard_case_problems(a, &scenarios, &vocab)?;
        for p in &problems {
            println!("guard case {p}");
        }
        ok &= problems.is_empty();
    }
    // With real packs present, warn when scenario tags trigger nothing.
    let (triggers, asked) = pack_triggers_and_facts(&a.packs)?;
    if !triggers.is_empty() {
        for s in &scenarios {
            for t in &s.intake.tags {
                if !triggers.contains(t) {
                    println!("warning: {}: intake tag {t} triggers no protocol", s.name);
                }
            }
        }
        for k in vocab.keys() {
            if k != "age_band" && !asked.iter().any(|x| x == k) {
                println!("warning: no pack node asks fact {k}");
            }
        }
    }
    println!(
        "check: {} scenario(s), {}",
        scenarios.len(),
        if ok { "ok" } else { "problems found" }
    );
    Ok(ok)
}

fn pack_triggers_and_facts(dir: &std::path::Path) -> Result<(Vec<String>, Vec<String>), String> {
    let mut triggers = Vec::new();
    let mut asked = Vec::new();
    if !dir.exists() {
        return Ok((triggers, asked));
    }
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "toml") {
            continue;
        }
        let src = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
        let t: toml::Table = src.parse().map_err(|e| format!("{}: {e}", p.display()))?;
        let strs = |v: Option<&toml::Value>| -> Vec<String> {
            v.and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        triggers.extend(strs(t.get("protocol").and_then(|p| p.get("triggers"))));
        for n in t
            .get("node")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            if let Some(k) = n.get("asks").and_then(|v| v.as_str()) {
                asked.push(k.to_string());
            }
            for ans in n
                .get("answer")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                triggers.extend(strs(ans.get("add_tags")));
            }
        }
    }
    Ok((triggers, asked))
}

#[cfg(feature = "engine")]
fn run(a: &Args) -> Result<bool, String> {
    let pack = a
        .pack
        .as_ref()
        .ok_or("run needs --pack <compiled pack json>")?;
    let mut engine = tm_eval::adapter::TmEngineAdapter::load(pack)?;
    let scenarios = Scenario::load_dir(&a.scenarios)?;
    let reports: Vec<_> = scenarios
        .iter()
        .map(|s| tm_eval::run_scenario(&mut engine, s))
        .collect();
    print!("{}", tm_eval::report::render(&reports));
    Ok(reports.iter().all(|r| r.passed()))
}

#[cfg(not(feature = "engine"))]
fn run(a: &Args) -> Result<bool, String> {
    let _ = &a.pack;
    Err("`run` needs the tm-engine adapter: build with `--features engine`".into())
}

fn guard_case_problems(
    a: &Args,
    scenarios: &[Scenario],
    vocab: &Vocabulary,
) -> Result<Vec<String>, String> {
    let cases = guard::load_dir(&a.cases)?;
    let forbidden = Forbidden::load(&a.forbidden)?;
    let protocols = guard::scenario_protocols(scenarios);
    let ctx = guard::CaseContext {
        scenarios: &protocols,
        vocab,
        forbidden: &forbidden,
    };
    Ok(guard::validate_all(&cases, &ctx))
}

#[cfg(feature = "guard")]
fn guard(a: &Args) -> Result<bool, String> {
    let vocab = vocabulary(a)?;
    let scenarios = Scenario::load_dir(&a.scenarios)?;
    let problems = guard_case_problems(a, &scenarios, &vocab)?;
    if !problems.is_empty() {
        return Err(format!("invalid guard cases:\n{}", problems.join("\n")));
    }
    let pack = a.pack.clone().unwrap_or_else(|| "packs".into());
    let mut engine = tm_eval::adapter::TmEngineAdapter::load(&pack)?;
    let cases = guard::load_dir(&a.cases)?;
    let reports =
        tm_eval::guard_run::run_cases(&mut engine, &tm_eval::guard_tm::TmGuard, &scenarios, &cases);
    print!("{}", guard::render(&reports));
    Ok(reports.iter().all(|r| r.status.ok()))
}

#[cfg(not(feature = "guard"))]
fn guard(a: &Args) -> Result<bool, String> {
    let vocab = vocabulary(a)?;
    let scenarios = Scenario::load_dir(&a.scenarios)?;
    let problems = guard_case_problems(a, &scenarios, &vocab)?;
    for p in &problems {
        println!("guard case {p}");
    }
    let n = guard::load_dir(&a.cases)?.len();
    println!(
        "guard: {n} case(s) checked statically, {} problem(s)",
        problems.len()
    );
    Err("running the cases needs tm-guard: build with `--features guard`".into())
}
