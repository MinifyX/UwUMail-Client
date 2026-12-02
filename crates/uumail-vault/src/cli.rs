//! CLI for the UUMail encrypted local-folder vault (PC / migration helper).
//!
//! Passwords are read from an environment variable (never argv):
//!   export UUMAIL_VAULT_PASSWORD='...'
//!   uumail-vault-cli check --vault /path/vault

use std::env;
use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;
use uumail_license::{self, Payload};
use uumail_vault::{VaultStore, migrate};

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("uumail-vault-cli: {msg}");
    std::process::exit(1);
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn password(var: &str) -> Vec<u8> {
    match env::var(var) {
        Ok(v) if !v.is_empty() => v.into_bytes(),
        Ok(_) => fail(format!("environment variable {var} is empty")),
        Err(_) => fail(format!("set {var} to the vault password")),
    }
}

fn open(vault: &Path, pw: &[u8]) -> VaultStore {
    VaultStore::open(vault, pw).unwrap_or_else(|e| fail(format!("cannot open vault: {e}")))
}

fn main() {
    // Writing to a closed pipe (`| head`) is normal for a CLI; don't panic.
    #[cfg(unix)]
    {
        unsafe { libc_signal_ignore_pipe() };
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or_else(|| fail("no command"));
    match cmd {
        "dev-license" => dev_license(&args),
        "init" => init(&args),
        "check" => check(&args),
        "migrate" => migrate_cmd(&args),
        "list" => list(&args),
        "export" => export(&args),
        other => fail(format!("unknown command: {other}")),
    }
}

fn dev_license(args: &[String]) {
    // DEVELOPMENT / PERSONAL USE ONLY. Production licenses are signed by UUMail.
    let out = PathBuf::from(arg(args, "--out").unwrap_or_else(|| fail("--out is required")));
    let seed_hex = arg(args, "--seed").unwrap_or_else(|| fail("--seed (32-byte hex) is required"));
    let seed_bytes = hex_decode(&seed_hex).unwrap_or_else(|| fail("bad --seed hex"));
    let seed: [u8; 32] = seed_bytes.try_into().unwrap_or_else(|_| fail("--seed must be 32 bytes"));
    let signing = SigningKey::from_bytes(&seed);
    let public = signing.verifying_key().to_bytes();

    let features = arg(args, "--features").unwrap_or_else(|| "local_vault".into());
    let expires = arg(args, "--expires-at").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let payload = Payload {
        v: 1,
        id: arg(args, "--id").unwrap_or_else(|| "DEV-001".into()),
        customer: arg(args, "--customer").unwrap_or_else(|| "Development".into()),
        edition: "enterprise".into(),
        features: features.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        issued_at: chrono::Utc::now().timestamp(),
        expires_at: expires,
        machine: arg(args, "--machine").unwrap_or_default(),
    };
    let file = uumail_license::sign(&payload, &seed).unwrap_or_else(|e| fail(e));
    let bytes = uumail_license::to_bytes(&file).unwrap_or_else(|e| fail(e));
    std::fs::write(&out, &bytes).unwrap_or_else(|e| fail(e));
    println!("license written to {}", out.display());
    println!("public key (hex): {}", hex_encode(&public));
    println!("Keep the seed SECRET; anyone with it can mint licenses for this public key.");
}

fn init(args: &[String]) {
    let vault = PathBuf::from(arg(args, "--vault").unwrap_or_else(|| fail("--vault is required")));
    let license_path = PathBuf::from(arg(args, "--license").unwrap_or_else(|| fail("--license is required")));
    let pubkey_hex = arg(args, "--pubkey").unwrap_or_else(|| fail("--pubkey (hex) is required"));
    let pubkey_bytes = hex_decode(&pubkey_hex).unwrap_or_else(|| fail("bad --pubkey hex"));
    let pubkey: [u8; 32] = pubkey_bytes.try_into().unwrap_or_else(|_| fail("--pubkey must be 32 bytes"));
    let license = std::fs::read(&license_path).unwrap_or_else(|e| fail(e));
    let var = arg(args, "--password-env").unwrap_or_else(|| "UUMAIL_VAULT_PASSWORD".into());
    let pw = password(&var);
    let now = chrono::Utc::now().timestamp();
    let machine = arg(args, "--machine");
    VaultStore::create(&vault, &pw, &license, &pubkey, machine.as_deref(), now)
        .unwrap_or_else(|e| fail(format!("cannot create vault: {e}")));
    println!("vault created: {}", vault.display());
}

fn check(args: &[String]) {
    let vault = PathBuf::from(arg(args, "--vault").unwrap_or_else(|| fail("--vault is required")));
    let var = arg(args, "--password-env").unwrap_or_else(|| "UUMAIL_VAULT_PASSWORD".into());
    let pw = password(&var);
    let store = open(&vault, &pw);
    let count: i64 = store.index().query_row("SELECT count(*) FROM messages", [], |r| r.get(0)).unwrap_or(0);
    println!("OK: vault unlocked, {count} messages in index");
}

fn migrate_cmd(args: &[String]) {
    let vault = PathBuf::from(arg(args, "--vault").unwrap_or_else(|| fail("--vault is required")));
    let dir = PathBuf::from(arg(args, "--mbox-dir").unwrap_or_else(|| fail("--mbox-dir is required")));
    let var = arg(args, "--password-env").unwrap_or_else(|| "UUMAIL_VAULT_PASSWORD".into());
    let pw = password(&var);
    let mut store = open(&vault, &pw);
    let manifest_path = arg(args, "--manifest").map(PathBuf::from);
    let mut manifest = manifest_path
        .as_ref()
        .map(|p| std::fs::File::create(p).unwrap_or_else(|e| fail(format!("cannot create manifest: {e}"))));

    let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| fail(e));
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".msf") || name.contains("filterlog") || name.ends_with(".dat") {
            continue; // Thunderbird index/log files, not mbox
        }
        // Folder name = file name. The mbox splitter safely ignores non-mbox content.
        match migrate::import_mbox(&mut store, &path, &name) {
            Ok(rows) => {
                println!("{}: migrated {} messages", name, rows.len());
                if let Some(file) = manifest.as_mut() {
                    for row in &rows {
                        let line = serde_json::to_string(row).unwrap_or_else(|e| fail(e));
                        use std::io::Write;
                        writeln!(file, "{line}").unwrap_or_else(|e| fail(e));
                    }
                }
            }
            Err(e) => eprintln!("{}: skipped ({e})", name),
        }
    }
    if let Some(path) = manifest_path {
        println!("manifest written to {}", path.display());
    }
}

fn list(args: &[String]) {
    let vault = PathBuf::from(arg(args, "--vault").unwrap_or_else(|| fail("--vault is required")));
    let var = arg(args, "--password-env").unwrap_or_else(|| "UUMAIL_VAULT_PASSWORD".into());
    let pw = password(&var);
    let store = open(&vault, &pw);
    match arg(args, "--folder") {
        Some(folder) => {
            let mut stmt = store
                .index()
                .prepare("SELECT id,subject,seen,flagged,raw_block FROM messages WHERE folder_id=?1 ORDER BY date DESC")
                .unwrap_or_else(|e| fail(e));
            let rows = stmt
                .query_map([&folder], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)? != 0,
                        r.get::<_, i64>(3)? != 0,
                        r.get::<_, i64>(4)?,
                    ))
                })
                .unwrap_or_else(|e| fail(e));
            for row in rows.flatten() {
                let (id, subject, seen, flagged, block) = row;
                println!(
                    "{id}\t{}\t{}{}\tblock={block}",
                    if seen { "r" } else { "-" },
                    if flagged { "F" } else { "-" },
                    subject
                );
            }
        }
        None => {
            let mut stmt = store
                .index()
                .prepare(
                    "SELECT name,(SELECT count(*) FROM messages WHERE folder_id=folders.id) FROM folders ORDER BY name",
                )
                .unwrap_or_else(|e| fail(e));
            for row in stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .unwrap_or_else(|e| fail(e))
                .flatten()
            {
                let (name, count) = row;
                println!("{name}\t{count} messages");
            }
        }
    }
}

fn export(args: &[String]) {
    let vault = PathBuf::from(arg(args, "--vault").unwrap_or_else(|| fail("--vault is required")));
    let id = arg(args, "--id").unwrap_or_else(|| fail("--id is required"));
    let out = PathBuf::from(arg(args, "--out").unwrap_or_else(|| fail("--out is required")));
    let var = arg(args, "--password-env").unwrap_or_else(|| "UUMAIL_VAULT_PASSWORD".into());
    let pw = password(&var);
    let store = open(&vault, &pw);
    let block: i64 = store
        .index()
        .query_row("SELECT raw_block FROM messages WHERE id=?1", [&id], |r| r.get(0))
        .unwrap_or_else(|e| fail(format!("no such message: {e}")));
    let raw = store.get_raw(block as u64).unwrap_or_else(|e| fail(e));
    std::fs::write(&out, &raw).unwrap_or_else(|e| fail(e));
    println!("exported {} bytes to {}", raw.len(), out.display());
}

#[cfg(unix)]
unsafe fn libc_signal_ignore_pipe() {
    // SIGPIPE = 13 on all Unix targets we support.
    unsafe extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
    }
    const SIG_IGN: usize = 1;
    unsafe { signal(13, SIG_IGN) };
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}
