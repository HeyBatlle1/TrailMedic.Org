//! `tm-pack`: build, verify, lint packs and make signing keys.
//!
//! Secret keys are never printed. `keygen` writes the secret seed (hex) to a file
//! readable only by its owner and prints the public key, which is safe to share.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tm_packs::{
    PackError, build_dir, key_id, load, public_key_from_hex, sign, signing_key_from_hex,
};

#[derive(Parser)]
#[command(name = "tm-pack", version, about = "TrailMedic pack tool")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Validate a pack source directory, compile it, sign it and write the compiled pack.
    Build {
        /// Directory holding sources.toml, facts.toml and protocols/
        packs_dir: PathBuf,
        /// Output file for the compiled, signed pack
        #[arg(long)]
        out: PathBuf,
        /// Secret key file written by `tm-pack keygen`
        #[arg(long)]
        key: PathBuf,
        /// Also write `<hash>.json` and `latest.json` into this directory, the layout
        /// tm-server reads from TM_PACKS_DIR
        #[arg(long)]
        publish: Option<PathBuf>,
    },
    /// Check a compiled pack's hash, signature and content against a trusted public key.
    Verify {
        file: PathBuf,
        /// Trusted Ed25519 public key, 64 hex characters
        #[arg(long)]
        pubkey: String,
    },
    /// Make a new signing key. Writes the secret to --out (mode 0600) and the public key
    /// to --out with `.pub` appended. Refuses to overwrite.
    Keygen {
        #[arg(long)]
        out: PathBuf,
    },
    /// Validate a pack source directory and print every problem. Writes nothing.
    Lint { packs_dir: PathBuf },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli.cmd) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(cmd: Cmd) -> Result<(), String> {
    match cmd {
        Cmd::Build {
            packs_dir,
            out,
            key,
            publish,
        } => {
            let secret = fs::read_to_string(&key).map_err(|e| format!("{}: {e}", key.display()))?;
            let key = signing_key_from_hex(&secret).map_err(|e| e.to_string())?;
            let pack = build_dir(&packs_dir).map_err(show_pack_error)?;
            let bytes = sign(&pack, &key).map_err(|e| e.to_string())?;
            fs::write(&out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
            println!("built {}", out.display());
            if let Some(dir) = &publish {
                fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let file = dir.join(format!("{}.json", pack.hash()));
                fs::write(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
                // Written last, so a server never points at a pack file that is not there yet.
                let latest = dir.join("latest.json");
                let tmp = dir.join("latest.json.tmp");
                let body = format!("{{\"hash\":\"{}\"}}\n", pack.hash());
                fs::write(&tmp, body).map_err(|e| format!("{}: {e}", tmp.display()))?;
                fs::rename(&tmp, &latest).map_err(|e| format!("{}: {e}", latest.display()))?;
                println!("published {} and {}", file.display(), latest.display());
            }
            println!("  hash     {}", pack.hash());
            println!("  key_id   {}", key_id(&key.verifying_key()));
            println!(
                "  protocols {}  nodes {}  bytes {}",
                pack.protocols().count(),
                pack.nodes().count(),
                bytes.len()
            );
            Ok(())
        }
        Cmd::Verify { file, pubkey } => {
            let trusted = public_key_from_hex(&pubkey).map_err(|e| e.to_string())?;
            let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let pack = load(&bytes, &trusted).map_err(|e| e.to_string())?;
            println!("ok: {} verifies", file.display());
            println!("  hash     {}", pack.hash());
            println!("  key_id   {}", key_id(&trusted));
            println!(
                "  protocols {}  nodes {}",
                pack.protocols().count(),
                pack.nodes().count()
            );
            Ok(())
        }
        Cmd::Keygen { out } => keygen(&out),
        Cmd::Lint { packs_dir } => {
            let pack = build_dir(&packs_dir).map_err(show_pack_error)?;
            println!(
                "ok: {} protocols, {} nodes, hash {}",
                pack.protocols().count(),
                pack.nodes().count(),
                pack.hash()
            );
            Ok(())
        }
    }
}

fn show_pack_error(e: PackError) -> String {
    e.to_string()
}

fn keygen(out: &Path) -> Result<(), String> {
    let mut pub_path = out.as_os_str().to_owned();
    pub_path.push(".pub");
    let pub_path = PathBuf::from(pub_path);
    if out.exists() || pub_path.exists() {
        return Err(format!(
            "{} or its .pub already exists; refusing to overwrite",
            out.display()
        ));
    }
    let key = tm_packs::generate_key()?;
    let public = hex::encode(key.verifying_key().as_bytes());

    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    writeln!(f, "{}", hex::encode(key.to_bytes()))
        .map_err(|e| format!("{}: {e}", out.display()))?;
    fs::write(&pub_path, format!("{public}\n"))
        .map_err(|e| format!("{}: {e}", pub_path.display()))?;

    println!(
        "secret key written to {} (keep it out of git)",
        out.display()
    );
    println!("public key {public}");
    println!("key_id     {}", key_id(&key.verifying_key()));
    Ok(())
}
