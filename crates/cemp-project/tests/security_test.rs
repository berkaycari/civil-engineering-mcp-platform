#[cfg(debug_assertions)]
use cemp_project::security::set_test_approval_signing_key;
use cemp_project::security::{
    acquire_advisory_lock, recover_interrupted_write, write_file_atomically,
    write_file_atomically_with_ops, ApprovalLedger, AtomicFileOps, SignedApprovalToken,
    StandardAtomicFileOps,
};
use cemp_project::{ArtifactManifest, ArtifactType, Project, UnitSystemPreset};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn ensure_key() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        #[cfg(debug_assertions)]
        set_test_approval_signing_key(Some(vec![0x37u8; 32])).unwrap();
        #[cfg(not(debug_assertions))]
        std::env::set_var(
            cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
            "cemp_test_approval_signing_key_0123456789abcdef",
        );
    });
}

#[test]
fn test_signed_approval_token_domain_tamper_expiry_and_persistent_replay() {
    ensure_key();
    let dir = std::env::temp_dir().join(format!("cemp_sec_tok_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let ws = dir.as_path();

    let token = SignedApprovalToken::issue(
        "excel.table.apply.v1",
        "digest_abc",
        Some("PROJ-1"),
        Some(2),
        600,
    )
    .unwrap();

    // Domain mismatch rejected
    let domain_err = SignedApprovalToken::verify(
        &token,
        "dxf.quantity.apply.v1",
        "digest_abc",
        Some("PROJ-1"),
        Some(2),
    )
    .unwrap_err();
    assert!(domain_err.contains("domain mismatch"));

    // Payload digest mismatch rejected
    let digest_err = SignedApprovalToken::verify(
        &token,
        "excel.table.apply.v1",
        "digest_other",
        Some("PROJ-1"),
        Some(2),
    )
    .unwrap_err();
    assert!(digest_err.contains("invalid or stale"));

    // Project revision mismatch rejected
    let rev_err = SignedApprovalToken::verify(
        &token,
        "excel.table.apply.v1",
        "digest_abc",
        Some("PROJ-1"),
        Some(3),
    )
    .unwrap_err();
    assert!(rev_err.contains("project changed"));

    // First verify_and_consume succeeds and persists to .cemp/approval_ledger.json
    let payload = SignedApprovalToken::verify_and_consume(
        Some(ws),
        &token,
        "excel.table.apply.v1",
        "digest_abc",
        Some("PROJ-1"),
        Some(2),
    )
    .unwrap();
    assert!(ws.join(".cemp").join("approval_ledger.json").is_file());

    // Immediate in-process replay rejected
    let replay_err = SignedApprovalToken::verify_and_consume(
        Some(ws),
        &token,
        "excel.table.apply.v1",
        "digest_abc",
        Some("PROJ-1"),
        Some(2),
    )
    .unwrap_err();
    assert!(replay_err.contains("already been consumed"));

    // Persistent ledger on disk records the consumed nonce and rejects replay
    let ledger_raw =
        std::fs::read_to_string(ws.join(".cemp").join("approval_ledger.json")).unwrap();
    assert!(
        ledger_raw.contains(&payload.nonce),
        "persisted ledger must record consumed nonce"
    );
    let persistent_replay_err =
        ApprovalLedger::consume_platform_nonce(Some(ws), &payload.nonce).unwrap_err();
    assert!(
        persistent_replay_err.contains("was already consumed")
            || persistent_replay_err.contains("already been consumed"),
        "unexpected persistent replay error: {persistent_replay_err}"
    );

    // Expired token forged with past timestamps but valid HMAC is rejected
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let expired_payload = serde_json::json!({
        "version": "cemp.ptok.v1",
        "domain": "excel.table.apply.v1",
        "payload_sha256": "digest_abc",
        "project_id": "PROJ-1",
        "project_revision": 2,
        "issued_at_epoch_s": now.saturating_sub(120),
        "expires_at_epoch_s": now.saturating_sub(10),
        "nonce": "expired-nonce-0123456789abcdef"
    });
    let payload_hex = hex::encode(serde_json::to_vec(&expired_payload).unwrap());
    let signing_input = format!("cemp.ptok.v1.{payload_hex}");
    let sig = cemp_project::security::hmac_sha256(&[0x37u8; 32], signing_input.as_bytes());
    let expired_tok = format!("{signing_input}.{}", hex::encode(sig));
    let exp_err = SignedApprovalToken::verify_with_key(
        &[0x37u8; 32],
        &expired_tok,
        "excel.table.apply.v1",
        "digest_abc",
        Some("PROJ-1"),
        Some(2),
    )
    .unwrap_err();
    assert!(exp_err.contains("expired"), "unexpected exp_err: {exp_err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_advisory_lock_and_atomic_write_preserve_concurrent_updates() {
    let dir = std::env::temp_dir().join(format!("cemp_sec_lock_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("counter.txt");
    let lock_path = dir.join(".cemp").join("counter.lock");
    write_file_atomically(&target, b"0").unwrap();

    let barrier = Arc::new(Barrier::new(6));
    let mut handles = Vec::new();
    for _ in 0..6 {
        let t = target.clone();
        let l = lock_path.clone();
        let b = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            b.wait();
            for _ in 0..10 {
                let _guard = acquire_advisory_lock(&l, Duration::from_secs(5)).unwrap();
                let current: u64 = std::fs::read_to_string(&t).unwrap().trim().parse().unwrap();
                write_file_atomically(&t, format!("{}", current + 1).as_bytes()).unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let final_val: u64 = std::fs::read_to_string(&target)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(final_val, 60);
    let _ = std::fs::remove_dir_all(&dir);
}

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        fn make_writable(dir: &Path) {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        make_writable(&p);
                    }
                    if let Ok(meta) = fs::symlink_metadata(&p) {
                        let perms = meta.permissions();
                        if perms.readonly() {
                            #[cfg(unix)]
                            {
                                use std::os::unix::fs::PermissionsExt;
                                let mode = if p.is_dir() { 0o700 } else { 0o600 };
                                let _ = fs::set_permissions(&p, fs::Permissions::from_mode(mode));
                            }
                            #[cfg(not(unix))]
                            {
                                #[allow(clippy::permissions_set_readonly_false)]
                                {
                                    let mut writable = perms;
                                    writable.set_readonly(false);
                                    let _ = fs::set_permissions(&p, writable);
                                }
                            }
                        }
                    }
                }
            }
        }
        make_writable(&self.path);
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn dir_entries_with_prefix(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.starts_with(prefix))
                .unwrap_or(false)
        })
        .collect()
}

#[derive(Default)]
struct FaultyOps {
    inner: StandardAtomicFileOps,
    open_calls: usize,
    write_calls: usize,
    sync_file_calls: usize,
    replace_calls: usize,
    sync_dir_calls: usize,
    fail_open_on_call: Option<usize>,
    fail_write_on_call: Option<usize>,
    fail_sync_file_on_call: Option<usize>,
    fail_replace_on_call: Option<usize>,
    fail_sync_dir_on_call: Option<usize>,
    corrupt_bak_verify_read: bool,
    remove_dest_before_replace_fail: bool,
    fail_restore_replace: bool,
}

impl AtomicFileOps for FaultyOps {
    fn create_dir_all(&mut self, dir: &Path) -> io::Result<()> {
        self.inner.create_dir_all(dir)
    }

    fn open_new_file(&mut self, path: &Path) -> io::Result<File> {
        self.open_calls += 1;
        if self.fail_open_on_call == Some(self.open_calls) {
            return Err(io::Error::other("injected open_new_file failure"));
        }
        self.inner.open_new_file(path)
    }

    fn write_all(&mut self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        self.write_calls += 1;
        if self.fail_write_on_call == Some(self.write_calls) {
            return Err(io::Error::other("injected write_all failure"));
        }
        self.inner.write_all(file, bytes)
    }

    fn flush(&mut self, file: &mut File) -> io::Result<()> {
        self.inner.flush(file)
    }

    fn sync_file(&mut self, file: &File) -> io::Result<()> {
        self.sync_file_calls += 1;
        if self.fail_sync_file_on_call == Some(self.sync_file_calls) {
            return Err(io::Error::other("injected sync_file failure"));
        }
        self.inner.sync_file(file)
    }

    fn read_file(&mut self, path: &Path) -> io::Result<Vec<u8>> {
        let mut data = self.inner.read_file(path)?;
        if self.corrupt_bak_verify_read
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.contains(".cemp-bak-tmp-"))
                .unwrap_or(false)
        {
            if let Some(first) = data.first_mut() {
                *first ^= 0xff;
            } else {
                data.push(0x42);
            }
        }
        Ok(data)
    }

    fn set_permissions(&mut self, path: &Path, perms: fs::Permissions) -> io::Result<()> {
        self.inner.set_permissions(path, perms)
    }

    fn replace_file(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        self.replace_calls += 1;
        if self.fail_replace_on_call == Some(self.replace_calls) {
            if self.remove_dest_before_replace_fail && to.exists() {
                fs::remove_file(to)?;
            }
            return Err(io::Error::other("injected replace_file failure"));
        }
        let is_restore = from
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.ends_with(".cemp-bak"))
            .unwrap_or(false);
        if is_restore && self.fail_restore_replace {
            return Err(io::Error::other("injected backup restore failure"));
        }
        self.inner.replace_file(from, to)
    }

    fn sync_dir(&mut self, dir: &Path) -> io::Result<()> {
        self.sync_dir_calls += 1;
        if self.fail_sync_dir_on_call == Some(self.sync_dir_calls) {
            return Err(io::Error::other("injected sync_dir failure"));
        }
        self.inner.sync_dir(dir)
    }

    fn remove_file(&mut self, path: &Path) -> io::Result<()> {
        self.inner.remove_file(path)
    }
}

#[test]
fn test_atomic_write_first_create_overwrite_permissions_and_cleanup() {
    let dir = TempTestDir::new("cemp_sec_create");
    let nested = dir.path().join("nested").join("dir").join("config.json");
    let initial = br#"{"rev":1,"payload":"initial"}"#;
    write_file_atomically(&nested, initial).unwrap();
    assert_eq!(fs::read(&nested).unwrap(), initial);

    let parent = nested.parent().unwrap();
    assert!(dir_entries_with_prefix(parent, ".config.json.cemp-").is_empty());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o640);
        fs::set_permissions(&nested, perms).unwrap();
    }

    let updated = br#"{"rev":2,"payload":"replaced"}"#;
    write_file_atomically(&nested, updated).unwrap();
    assert_eq!(fs::read(&nested).unwrap(), updated);
    assert!(dir_entries_with_prefix(parent, ".config.json.cemp-").is_empty());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&nested).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
    }

    // Read-only target must fail closed with PermissionDenied without modifying data.
    let mut ro_perms = fs::metadata(&nested).unwrap().permissions();
    ro_perms.set_readonly(true);
    fs::set_permissions(&nested, ro_perms).unwrap();
    let err = write_file_atomically(&nested, b"blocked").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read(&nested).unwrap(), updated);
}

#[test]
fn test_atomic_write_failure_injection_preserves_and_recovers_previous_target() {
    let original = b"ORIGINAL-VALID-ENGINEERING-STATE-0123456789";

    // Case 1: temp open / write / sync failures preserve target and leave zero artifacts.
    for (open_fail, write_fail, sync_fail) in [
        (Some(1), None, None),
        (None, Some(1), None),
        (None, None, Some(1)),
    ] {
        let dir = TempTestDir::new("cemp_sec_tmp_fail");
        let target = dir.path().join("state.bin");
        write_file_atomically(&target, original).unwrap();

        let mut ops = FaultyOps {
            fail_open_on_call: open_fail,
            fail_write_on_call: write_fail,
            fail_sync_file_on_call: sync_fail,
            ..Default::default()
        };
        let err =
            write_file_atomically_with_ops(&target, b"NEW-UNCOMMITTED", &mut ops).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(dir_entries_with_prefix(dir.path(), ".state.bin.cemp-").is_empty());
    }

    // Case 2: backup write / sync / digest verification failures preserve target and reject swap.
    for (open_fail, write_fail, sync_fail, corrupt_verify) in [
        (Some(2), None, None, false),
        (None, Some(2), None, false),
        (None, None, Some(2), false),
        (None, None, None, true),
    ] {
        let dir = TempTestDir::new("cemp_sec_bak_fail");
        let target = dir.path().join("state.bin");
        write_file_atomically(&target, original).unwrap();

        let mut ops = FaultyOps {
            fail_open_on_call: open_fail,
            fail_write_on_call: write_fail,
            fail_sync_file_on_call: sync_fail,
            corrupt_bak_verify_read: corrupt_verify,
            ..Default::default()
        };
        let err =
            write_file_atomically_with_ops(&target, b"NEW-UNCOMMITTED", &mut ops).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(dir_entries_with_prefix(dir.path(), ".state.bin.cemp-").is_empty());
    }

    // Case 3: clean replacement failure (replace #1 is backup staging, replace #2 is target swap).
    {
        let dir = TempTestDir::new("cemp_sec_rep_clean");
        let target = dir.path().join("state.bin");
        write_file_atomically(&target, original).unwrap();

        let mut ops = FaultyOps {
            fail_replace_on_call: Some(2),
            ..Default::default()
        };
        write_file_atomically_with_ops(&target, b"NEW-UNCOMMITTED", &mut ops).unwrap_err();
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(dir_entries_with_prefix(dir.path(), ".state.bin.cemp-").is_empty());
    }

    // Case 4: simulated mid-replace crash where target vanished before swap failed -> auto-restore.
    {
        let dir = TempTestDir::new("cemp_sec_rep_restore");
        let target = dir.path().join("state.bin");
        write_file_atomically(&target, original).unwrap();

        let mut ops = FaultyOps {
            fail_replace_on_call: Some(2),
            remove_dest_before_replace_fail: true,
            ..Default::default()
        };
        let err =
            write_file_atomically_with_ops(&target, b"NEW-UNCOMMITTED", &mut ops).unwrap_err();
        assert!(
            err.to_string().contains("restored from backup"),
            "unexpected error: {err}"
        );
        assert_eq!(fs::read(&target).unwrap(), original);
    }

    // Case 5: swap AND auto-restore both fail -> backup preserved -> recover_interrupted_write restores.
    {
        let dir = TempTestDir::new("cemp_sec_rep_double_fail");
        let target = dir.path().join("state.bin");
        write_file_atomically(&target, original).unwrap();

        let mut ops = FaultyOps {
            fail_replace_on_call: Some(2),
            remove_dest_before_replace_fail: true,
            fail_restore_replace: true,
            ..Default::default()
        };
        let err =
            write_file_atomically_with_ops(&target, b"NEW-UNCOMMITTED", &mut ops).unwrap_err();
        assert!(
            err.to_string().contains("recovery backup preserved"),
            "unexpected error: {err}"
        );
        assert!(!target.exists());
        assert!(dir.path().join(".state.bin.cemp-bak").is_file());

        let recovered = recover_interrupted_write(&target).unwrap();
        assert!(recovered);
        assert_eq!(fs::read(&target).unwrap(), original);
        assert!(dir_entries_with_prefix(dir.path(), ".state.bin.cemp-").is_empty());
    }

    // Case 6: post-commit parent directory sync failure rolls back to original target from backup.
    {
        let dir = TempTestDir::new("cemp_sec_dir_sync_fail");
        let target = dir.path().join("state.bin");
        write_file_atomically(&target, original).unwrap();

        // sync_dir #1 happens after backup staging, sync_dir #2 happens post-commit.
        let mut ops = FaultyOps {
            fail_sync_dir_on_call: Some(2),
            ..Default::default()
        };
        let err =
            write_file_atomically_with_ops(&target, b"NEW-UNCOMMITTED", &mut ops).unwrap_err();
        assert!(
            err.to_string().contains("restored from backup"),
            "unexpected error: {err}"
        );
        assert_eq!(fs::read(&target).unwrap(), original);
    }
}

#[test]
fn test_recover_interrupted_write_deterministic_states_and_safe_cleanup() {
    // 1. Missing target + intact backup + stale temps -> backup restored, temps cleaned.
    {
        let dir = TempTestDir::new("cemp_sec_rec_missing");
        let target = dir.path().join("ledger.json");
        let backup = dir.path().join(".ledger.json.cemp-bak");
        let stale_tmp = dir.path().join(".ledger.json.cemp-tmp-999-abc");
        let stale_bak_tmp = dir.path().join(".ledger.json.cemp-bak-tmp-999-def");

        fs::write(&backup, b"BACKUP-VALID").unwrap();
        fs::write(&stale_tmp, b"PARTIAL-TMP").unwrap();
        fs::write(&stale_bak_tmp, b"PARTIAL-BAK").unwrap();

        assert!(recover_interrupted_write(&target).unwrap());
        assert_eq!(fs::read(&target).unwrap(), b"BACKUP-VALID");
        assert!(!backup.exists());
        assert!(!stale_tmp.exists());
        assert!(!stale_bak_tmp.exists());
    }

    // 2. Intact target + stale backup + stale temps -> target untouched, stale files cleaned.
    {
        let dir = TempTestDir::new("cemp_sec_rec_intact");
        let target = dir.path().join("ledger.json");
        let backup = dir.path().join(".ledger.json.cemp-bak");
        let stale_tmp = dir.path().join(".ledger.json.cemp-tmp-111-xyz");

        fs::write(&target, b"COMMITTED-TARGET").unwrap();
        fs::write(&backup, b"STALE-BACKUP").unwrap();
        fs::write(&stale_tmp, b"PARTIAL-TMP").unwrap();

        assert!(!recover_interrupted_write(&target).unwrap());
        assert_eq!(fs::read(&target).unwrap(), b"COMMITTED-TARGET");
        assert!(!backup.exists());
        assert!(!stale_tmp.exists());
    }

    // 3. Missing target + stale temp ONLY (no verified backup) -> never promotes stale temp.
    {
        let dir = TempTestDir::new("cemp_sec_rec_no_bak");
        let target = dir.path().join("ledger.json");
        let stale_tmp = dir.path().join(".ledger.json.cemp-tmp-222-zzz");
        fs::write(&stale_tmp, b"UNVERIFIED-TMP").unwrap();

        assert!(!recover_interrupted_write(&target).unwrap());
        assert!(!target.exists());
        assert!(stale_tmp.exists());
    }
}

#[test]
fn test_atomic_write_path_safety_and_lock_release_on_error() {
    let dir = TempTestDir::new("cemp_sec_paths");

    // Directory target rejected
    let sub = dir.path().join("subdir");
    fs::create_dir_all(&sub).unwrap();
    let dir_err = write_file_atomically(&sub, b"bad").unwrap_err();
    assert_eq!(dir_err.kind(), io::ErrorKind::InvalidInput);

    // Invalid filenames rejected
    for invalid in [Path::new(""), Path::new("."), Path::new("..")] {
        let err = write_file_atomically(invalid, b"bad").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    // Symlink target rejected on Unix
    #[cfg(unix)]
    {
        let real_file = dir.path().join("real.txt");
        let link_file = dir.path().join("link.txt");
        fs::write(&real_file, b"real").unwrap();
        std::os::unix::fs::symlink(&real_file, &link_file).unwrap();
        let sym_err = write_file_atomically(&link_file, b"overwrite").unwrap_err();
        assert_eq!(sym_err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(fs::read(&real_file).unwrap(), b"real");
    }

    // Advisory lock must be released even when the critical section returns early with an error.
    let lock_path = dir.path().join(".cemp").join("op.lock");
    let res: Result<(), &'static str> = {
        let _guard = acquire_advisory_lock(&lock_path, Duration::from_secs(2)).unwrap();
        Err("simulated critical-section failure")
    };
    assert!(res.is_err());

    let reacquired = acquire_advisory_lock(&lock_path, Duration::ZERO);
    assert!(
        reacquired.is_ok(),
        "advisory lock must be immediately re-acquirable after error"
    );
}

#[test]
fn test_concurrent_readers_never_observe_torn_or_missing_target() {
    let dir = TempTestDir::new("cemp_sec_readers");
    let target = dir.path().join("model_state.bin");
    let payload_a = vec![b'A'; 16 * 1024];
    let payload_b = vec![b'B'; 16 * 1024];
    write_file_atomically(&target, &payload_a).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let barrier = Arc::new(Barrier::new(6));

    let mut writers = Vec::new();
    for wid in 0..4 {
        let t = target.clone();
        let b = Arc::clone(&barrier);
        let pa = payload_a.clone();
        let pb = payload_b.clone();
        writers.push(std::thread::spawn(move || {
            b.wait();
            for iter in 0..15 {
                let bytes = if (wid + iter) % 2 == 0 { &pa } else { &pb };
                write_file_atomically(&t, bytes).unwrap();
            }
        }));
    }

    fn read_target_shared(path: &Path) -> io::Result<Vec<u8>> {
        #[cfg(windows)]
        {
            use std::io::Read;
            use std::os::windows::fs::OpenOptionsExt;
            // Allow concurrent atomic replacement (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).
            let mut file = fs::OpenOptions::new()
                .read(true)
                .share_mode(0x0000_0007)
                .open(path)?;
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)?;
            Ok(buf)
        }
        #[cfg(not(windows))]
        {
            fs::read(path)
        }
    }

    let mut readers = Vec::new();
    for _ in 0..2 {
        let t = target.clone();
        let b = Arc::clone(&barrier);
        let s = Arc::clone(&stop);
        let pa = payload_a.clone();
        let pb = payload_b.clone();
        readers.push(std::thread::spawn(move || {
            b.wait();
            let mut reads = 0usize;
            while !s.load(Ordering::Acquire) {
                let data = read_target_shared(&t).expect("target must stay continuously readable");
                assert!(
                    data == pa || data == pb,
                    "observed torn/partial payload of {} bytes",
                    data.len()
                );
                reads += 1;
                std::thread::yield_now();
            }
            assert!(reads > 0);
        }));
    }

    let writer_results: Vec<_> = writers.into_iter().map(|w| w.join()).collect();
    stop.store(true, Ordering::Release);
    let reader_results: Vec<_> = readers.into_iter().map(|r| r.join()).collect();
    for res in writer_results {
        res.unwrap();
    }
    for res in reader_results {
        res.unwrap();
    }
}

#[test]
fn test_same_process_concurrent_nonce_manifest_and_project_contention() {
    let dir = TempTestDir::new("cemp_sec_same_proc");
    let ws = dir.path();

    // 1. Duplicate nonce contention across 8 threads: exactly 1 succeeds.
    let barrier = Arc::new(Barrier::new(8));
    let mut handles = Vec::new();
    let shared_nonce = "concurrent-same-proc-nonce-012345";
    for _ in 0..8 {
        let ws_buf = ws.to_path_buf();
        let b = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            b.wait();
            ApprovalLedger::consume_platform_nonce(Some(&ws_buf), shared_nonce)
        }));
    }
    let ok_count = handles
        .into_iter()
        .map(|h| h.join().unwrap().is_ok())
        .filter(|&ok| ok)
        .count();
    assert_eq!(ok_count, 1, "exactly one thread may consume the nonce");

    // 2. Concurrent manifest registrations across 8 threads: zero lost updates.
    let (project, _manifest) =
        Project::create_new_in_workspace(ws, "SameProcManifest", UnitSystemPreset::SiMKn).unwrap();
    let mut rel_paths = Vec::new();
    for idx in 0..8 {
        let rel = format!("artifacts/item_{idx}.json");
        let full = ws.join(&rel);
        write_file_atomically(&full, format!(r#"{{"idx":{idx}}}"#).as_bytes()).unwrap();
        rel_paths.push(rel);
    }

    let reg_barrier = Arc::new(Barrier::new(8));
    let mut reg_handles = Vec::new();
    for rel in rel_paths.clone() {
        let ws_buf = ws.to_path_buf();
        let b = Arc::clone(&reg_barrier);
        reg_handles.push(std::thread::spawn(move || {
            b.wait();
            ArtifactManifest::register_artifact_with_lock(&ws_buf, &rel, ArtifactType::MetadataJson)
                .unwrap()
        }));
    }
    for h in reg_handles {
        assert!(h.join().unwrap());
    }
    let final_manifest = ArtifactManifest::load_from_file(&ws.join("manifest.json")).unwrap();
    for rel in &rel_paths {
        assert!(
            final_manifest.artifacts.iter().any(|a| &a.path == rel),
            "missing registered artifact '{rel}'"
        );
    }

    // 3. Concurrent Project::save_to_file calls leave valid parseable project JSON.
    let proj_path = ws.join("cemp_project.json");
    let proj_barrier = Arc::new(Barrier::new(6));
    let mut proj_handles = Vec::new();
    for _ in 0..6 {
        let p = project.clone();
        let pp = proj_path.clone();
        let b = Arc::clone(&proj_barrier);
        proj_handles.push(std::thread::spawn(move || {
            b.wait();
            p.save_to_file(&pp).unwrap();
        }));
    }
    for h in proj_handles {
        h.join().unwrap();
    }
    let loaded = Project::load_from_file(&proj_path).unwrap();
    assert_eq!(loaded.id, project.id);
}

#[test]
fn child_process_worker_entrypoint() {
    let Ok(role) = std::env::var("CEMP_SEC_CHILD_ROLE") else {
        return;
    };
    ensure_key();
    match role.as_str() {
        "counter" => {
            let target = PathBuf::from(std::env::var("CEMP_SEC_TARGET").unwrap());
            let lock_path = PathBuf::from(std::env::var("CEMP_SEC_LOCK").unwrap());
            let iters: usize = std::env::var("CEMP_SEC_ITERS").unwrap().parse().unwrap();
            for _ in 0..iters {
                let _guard = acquire_advisory_lock(&lock_path, Duration::from_secs(10)).unwrap();
                let current: u64 = fs::read_to_string(&target).unwrap().trim().parse().unwrap();
                write_file_atomically(&target, format!("{}", current + 1).as_bytes()).unwrap();
            }
        }
        "manifest" => {
            let ws = PathBuf::from(std::env::var("CEMP_SEC_WS").unwrap());
            let rel = std::env::var("CEMP_SEC_REL").unwrap();
            let registered = ArtifactManifest::register_artifact_with_lock(
                &ws,
                &rel,
                ArtifactType::MetadataJson,
            )
            .unwrap();
            assert!(registered);
        }
        "nonce" => {
            let ws = PathBuf::from(std::env::var("CEMP_SEC_WS").unwrap());
            let token = std::env::var("CEMP_SEC_TOKEN").unwrap();
            let digest = std::env::var("CEMP_SEC_DIGEST").unwrap();
            let res = SignedApprovalToken::verify_and_consume(
                Some(&ws),
                &token,
                "excel.table.apply.v1",
                &digest,
                Some("PROJ-MP"),
                Some(1),
            );
            if res.is_err() {
                std::process::exit(11);
            }
        }
        other => panic!("unknown CEMP_SEC_CHILD_ROLE '{other}'"),
    }
}

#[test]
fn test_multi_process_advisory_lock_manifest_and_nonce_contention() {
    ensure_key();
    let exe = std::env::current_exe().unwrap();

    // 1. Multi-process locked counter + atomic overwrite (4 processes * 10 increments = 40).
    {
        let dir = TempTestDir::new("cemp_sec_mp_counter");
        let target = dir.path().join("counter.txt");
        let lock_path = dir.path().join(".cemp").join("counter.lock");
        write_file_atomically(&target, b"0").unwrap();

        let mut children = Vec::new();
        for _ in 0..4 {
            children.push(
                Command::new(&exe)
                    .arg("--exact")
                    .arg("child_process_worker_entrypoint")
                    .env("CEMP_SEC_CHILD_ROLE", "counter")
                    .env("CEMP_SEC_TARGET", &target)
                    .env("CEMP_SEC_LOCK", &lock_path)
                    .env("CEMP_SEC_ITERS", "10")
                    .spawn()
                    .unwrap(),
            );
        }
        for mut child in children {
            assert!(child.wait().unwrap().success());
        }
        let final_val: u64 = fs::read_to_string(&target).unwrap().trim().parse().unwrap();
        assert_eq!(final_val, 40);
    }

    // 2. Multi-process manifest artifact registration (6 processes registering distinct artifacts).
    {
        let dir = TempTestDir::new("cemp_sec_mp_manifest");
        let ws = dir.path();
        Project::create_new_in_workspace(ws, "MultiProcManifest", UnitSystemPreset::SiMKn).unwrap();

        let mut rels = Vec::new();
        for idx in 0..6 {
            let rel = format!("artifacts/proc_{idx}.json");
            write_file_atomically(&ws.join(&rel), format!(r#"{{"proc":{idx}}}"#).as_bytes())
                .unwrap();
            rels.push(rel);
        }

        let mut children = Vec::new();
        for rel in &rels {
            children.push(
                Command::new(&exe)
                    .arg("--exact")
                    .arg("child_process_worker_entrypoint")
                    .env("CEMP_SEC_CHILD_ROLE", "manifest")
                    .env("CEMP_SEC_WS", ws)
                    .env("CEMP_SEC_REL", rel)
                    .spawn()
                    .unwrap(),
            );
        }
        for mut child in children {
            assert!(child.wait().unwrap().success());
        }

        let manifest = ArtifactManifest::load_from_file(&ws.join("manifest.json")).unwrap();
        for rel in &rels {
            assert!(
                manifest.artifacts.iter().any(|a| &a.path == rel),
                "multi-process manifest missing '{rel}'"
            );
        }
    }

    // 3. Multi-process duplicate signed token replay race (6 processes -> exactly 1 exit 0).
    {
        let dir = TempTestDir::new("cemp_sec_mp_nonce");
        let ws = dir.path();
        let digest = "mp_payload_digest_0123456789abcdef";
        let token = SignedApprovalToken::issue(
            "excel.table.apply.v1",
            digest,
            Some("PROJ-MP"),
            Some(1),
            600,
        )
        .unwrap();

        let mut children = Vec::new();
        for _ in 0..6 {
            children.push(
                Command::new(&exe)
                    .arg("--exact")
                    .arg("child_process_worker_entrypoint")
                    .env("CEMP_SEC_CHILD_ROLE", "nonce")
                    .env("CEMP_SEC_WS", ws)
                    .env("CEMP_SEC_TOKEN", &token)
                    .env("CEMP_SEC_DIGEST", digest)
                    .spawn()
                    .unwrap(),
            );
        }

        let mut winners = 0usize;
        let mut rejects = 0usize;
        for mut child in children {
            let status = child.wait().unwrap();
            if status.success() {
                winners += 1;
            } else {
                assert_eq!(status.code(), Some(11), "unexpected child exit: {status:?}");
                rejects += 1;
            }
        }
        assert_eq!(winners, 1, "exactly one OS process may consume the token");
        assert_eq!(rejects, 5);
    }
}
