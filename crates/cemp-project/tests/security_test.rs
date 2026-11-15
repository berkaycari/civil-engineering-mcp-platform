#[cfg(debug_assertions)]
use cemp_project::security::set_test_approval_signing_key;
use cemp_project::security::{
    acquire_advisory_lock, write_file_atomically, ApprovalLedger, SignedApprovalToken,
};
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
