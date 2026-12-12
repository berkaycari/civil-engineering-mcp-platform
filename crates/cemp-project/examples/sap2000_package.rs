//! Offline transport of explicitly selected SAP2000 siblings. No host launch or native result claims.
use cemp_project::manifest::{compute_file_sha256, resolve_safe_workspace_path};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};
use tempfile::{Builder, NamedTempFile};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: u64 = 4 * 1024 * 1024 * 1024;
const MAX_FILES: usize = 1024;
const META: &str = "inventory.json";

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Inventory {
    format: u32,
    model: String,
    declared_solver_version: String,
    files: BTreeMap<String, (String, u64)>,
}

fn validate(inv: &Inventory) -> Result<()> {
    if inv.format != 1
        || inv.declared_solver_version.trim().is_empty()
        || inv.files.len() > MAX_FILES
        || !inv.files.contains_key(&inv.model)
    {
        return Err("Invalid package metadata".into());
    }
    let stem = inv
        .model
        .strip_suffix(".sdb")
        .or_else(|| inv.model.strip_suffix(".SDB"))
        .ok_or("Expected .sdb model")?;
    let base = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_uppercase();
    if base.is_empty()
        || matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || ["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix)
                .is_some_and(|v| v.chars().count() == 1 && v.chars().all(char::is_numeric))
        })
    {
        return Err("Reserved file name".into());
    }
    let mut names = std::collections::BTreeSet::new();
    let mut remaining = LIMIT;
    for (name, (_, size)) in &inv.files {
        let ext = name
            .strip_prefix(stem)
            .and_then(|s| s.strip_prefix('.'))
            .ok_or("Mismatched model stem")?;
        let kind = ext.to_ascii_uppercase();
        if !matches!(
            kind.as_str(),
            "SDB" | "S2K" | "$2K" | "ICO" | "LOG" | "OUT" | "MSH"
        ) && !(kind.len() <= 3 && (kind.starts_with("K_") || kind.starts_with('Y')))
        {
            return Err("Unsupported companion type".into());
        }
        if stem.is_empty()
            || name.len() > 240
            || name
                .chars()
                .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
            || ext.is_empty()
            || !ext
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_$".contains(c))
            || !names.insert(name.to_lowercase())
            || name.eq_ignore_ascii_case(META)
            || *size > remaining
            || (*size == 0 && name == &inv.model)
        {
            return Err("Unsafe, duplicate or oversized package entry".into());
        }
        remaining -= size;
    }
    Ok(())
}

fn export(root: &Path, out: &str, version: &str, inputs: &[String]) -> Result<()> {
    let model = inputs.first().ok_or("Missing SDB")?;
    let path = resolve_safe_workspace_path(root, model)?;
    let dir = path.parent().ok_or("Missing parent")?;
    let mut inv = Inventory {
        format: 1,
        model: path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid name")?
            .into(),
        declared_solver_version: version.into(),
        files: BTreeMap::new(),
    };
    if inputs.len() > MAX_FILES {
        return Err("Too many inputs".into());
    }
    for rel in inputs {
        let p = resolve_safe_workspace_path(root, rel)?;
        if p.parent() != Some(dir) || !fs::symlink_metadata(&p)?.is_file() {
            return Err("Expected regular sibling".into());
        }
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid name")?;
        if inv
            .files
            .insert(name.into(), compute_file_sha256(&p)?)
            .is_some()
        {
            return Err("Duplicate member".into());
        }
    }
    validate(&inv)?;
    let dest = resolve_safe_workspace_path(root, out)?;
    if dest.extension().and_then(|e| e.to_str()) != Some("zip") {
        return Err("Expected .zip output".into());
    }
    let tmp = NamedTempFile::new_in(dest.parent().ok_or("Missing output directory")?)?;
    let mut zip = ZipWriter::new(tmp);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file(META, opts)?;
    zip.write_all(&serde_json::to_vec(&inv)?)?;
    for (name, (_, len)) in &inv.files {
        zip.start_file(name, opts)?;
        if io::copy(&mut File::open(dir.join(name))?.take(len + 1), &mut zip)? != *len {
            return Err("Source changed".into());
        }
    }
    let tmp = zip.finish()?;
    tmp.as_file().sync_all()?;
    check(tmp.path(), root, false)?;
    tmp.persist_noclobber(dest)?;
    Ok(())
}

// Restore only into a fresh, randomly named directory. Never use an archive-provided path.
fn check(path: &Path, root: &Path, keep: bool) -> Result<Inventory> {
    let mut zip = ZipArchive::new(File::open(path)?)?;
    if zip.len() > MAX_FILES + 1 {
        return Err("Too many entries".into());
    }
    let mut meta = Vec::new();
    zip.by_name(META)?.take(524289).read_to_end(&mut meta)?;
    if meta.len() > 524288 {
        return Err("Oversized inventory".into());
    }
    let inv: Inventory = serde_json::from_slice(&meta)?;
    validate(&inv)?;
    if zip.len() != inv.files.len() + 1 {
        return Err("INCOMPLETE_RESULT_PACKAGE".into());
    }
    let stage = Builder::new().prefix("cemp-sap-").tempdir_in(root)?;
    for (name, (sha, size)) in &inv.files {
        let mut member = zip.by_name(name)?;
        if !member.is_file() || member.is_symlink() || member.size() != *size {
            return Err("INCOMPLETE_RESULT_PACKAGE".into());
        }
        let p = stage.path().join(name);
        let mut out = File::create_new(&p)?;
        io::copy(&mut member.by_ref().take(size + 1), &mut out)?;
        drop(out);
        let (actual, n) = compute_file_sha256(&p)?;
        if actual != *sha || n != *size {
            return Err("STALE_RESULTS: digest mismatch".into());
        }
    }
    if keep {
        println!("Restored to {}", stage.keep().display());
    }
    Ok(inv)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let root = std::env::current_dir()?;
    match args.as_slice() {
        [cmd, out, version, inputs @ ..] if cmd == "export" => export(&root, out, version, inputs),
        [cmd, archive] if cmd == "verify" || cmd == "restore" => {
            let inv = check(
                &resolve_safe_workspace_path(&root, archive)?,
                &root,
                cmd == "restore",
            )?;
            println!("{} files verified against inventory. Native status unverified. Reopen and reconcile target cases.",inv.files.len());
            Ok(())
        }
        _ => Err(
            "export OUT.zip VERSION MODEL.sdb [COMPANION ...] | verify ARCHIVE | restore ARCHIVE"
                .into(),
        ),
    }
}

#[test]
fn roundtrip_never_overwrites_or_trusts_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("m.sdb"), b"model").unwrap();
    fs::write(root.join("m.Y00"), b"results").unwrap();
    let inputs = ["m.sdb".into(), "m.Y00".into()];
    export(root, "copy.zip", "test", &inputs).unwrap();
    assert!(export(root, "copy.zip", "test", &inputs).is_err());
    let mut inv = check(&root.join("copy.zip"), root, false).unwrap();
    assert_eq!(inv.files.len(), 2);
    assert_eq!(fs::read_dir(root).unwrap().count(), 3);
    inv.files.insert("../escape".into(), ("".into(), 0));
    assert!(validate(&inv).is_err());
    let mut bytes = fs::read(root.join("copy.zip")).unwrap();
    let offset = bytes.windows(7).position(|w| w == b"results").unwrap();
    bytes[offset] ^= 1;
    fs::write(root.join("broken.zip"), bytes).unwrap();
    assert!(check(&root.join("broken.zip"), root, true).is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 4);
    assert_eq!(fs::read(root.join("m.sdb")).unwrap(), b"model");
}
