//! P6-H3 Preservation-First XER Edits, Approval-Bound Preview, Transactional
//! Publishing, Concurrency Locking, Rollback & Weekly Handoff Integrity Tests.

use cemp_primavera::{
    apply_pmxml_patch_transactional, apply_xer_patch_transactional,
    check_update_existing_isolation, compute_xer_bytes_sha256, encode_xer_text, parse_xer_bytes,
    preview_pmxml_patch, preview_xer_patch, reconcile_publication_journal, EppmAdapterConfig,
    EppmAdapterError, EppmClient, EppmCredentials, EppmRestTransport, PmxmlPatchOperation,
    PmxmlPatchPlan, PublicationJournal, PublicationJournalEntry, PublicationJournalState,
    PublicationRecoveryKind, XerEncoding, XerPatchOperation, XerPatchPlan, XerReadOptions,
    XER_PUBLISH_JOURNAL_REL_PATH,
};
use cemp_project::manifest::ArtifactManifest;
use cemp_project::ArtifactType;
use cemp_schedule::RelationshipType;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Barrier,
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> std::io::Result<Self> {
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("cemp_p6h3_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn configure_test_signing_key() {
    #[cfg(debug_assertions)]
    cemp_project::security::set_test_approval_signing_key(Some(vec![0x53u8; 32]))
        .expect("set test signing key");
    #[cfg(not(debug_assertions))]
    if std::env::var_os("CEMP_APPROVAL_KEY").is_none() {
        std::env::set_var(
            "CEMP_APPROVAL_KEY",
            "5353535353535353535353535353535353535353535353535353535353535353",
        );
    }
}

fn weekly_handoff_cp1254_crlf_xer() -> Vec<u8> {
    let text = "ERMHDR\t25.12\t2026-11-01\tProject\tadmin\tadmin\tdbx\tP6\tTRY\r\n\
%T\tCURRTYPE\r\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\r\n\
%R\t1\tTRY\tTurkish Lira\t1\r\n\
%T\tUMEASURE\r\n\
%F\tunit_id\tunit_abbrev\tunit_name\r\n\
%R\t10\thr\tHour\r\n\
%T\tPROJECT\r\n\
%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\tplan_start_date\r\n\
%R\t100\tTR-MAIN\t200\t1\t2026-11-02 08:00\r\n\
%R\t200\tUNRELATED\t200\t1\t2026-11-02 08:00\r\n\
%T\tCALENDAR\r\n\
%F\tclndr_id\tdefault_flag\tclndr_name\tclndr_type\tday_hr_cnt\tweek_hr_cnt\tclndr_data\r\n\
%R\t200\tY\tİstanbul 5g\tCA_Base\t8\t40\t(0||CalendarData()((0||DaysOfWeek()((0||1())(0||2()((0||0(s|08:00|f|17:00)())))(0||3()((0||0(s|08:00|f|17:00)())))(0||4()((0||0(s|08:00|f|17:00)())))(0||5()((0||0(s|08:00|f|17:00)())))(0||6()((0||0(s|08:00|f|17:00)())))(0||7())))(0||Exceptions()())))\r\n\
%T\tPROJWBS\r\n\
%F\twbs_id\tproj_id\twbs_short_name\twbs_name\tproj_node_flag\r\n\
%R\t300\t100\tROOT\tŞantiye Kök\tY\r\n\
%R\t301\t200\tU-ROOT\tUnrelated Root\tY\r\n\
%T\tTASK\r\n\
%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\r\n\
%R\t401\t100\t300\t200\tA10\tKazı İşleri\tTT_Task\tTK_NotStart\t16\t16\r\n\
%R\t402\t100\t300\t200\tA20\tTemel Betonu\tTT_Task\tTK_NotStart\t24\t24\r\n\
%R\t403\t100\t300\t200\tA30\tKolon Donatı\tTT_Task\tTK_NotStart\t16\t16\r\n\
%R\t901\t200\t301\t200\tU10\tUnrelated Peer Task\tTT_Task\tTK_NotStart\t8\t8\r\n\
%T\tTASKPRED\r\n\
%F\ttask_pred_id\ttask_id\tpred_task_id\tproj_id\tpred_proj_id\tpred_type\tlag_hr_cnt\r\n\
%R\t501\t402\t401\t100\t100\tPR_FS\t0\r\n\
%R\t502\t403\t402\t100\t100\tPR_FS\t0\r\n\
%E\r\n";
    encode_xer_text(text, XerEncoding::Windows1254).unwrap().0
}

#[test]
fn p6_h3_two_activity_preservation_patch_keeps_encoding_crlf_unrelated_project_and_dictionaries() {
    configure_test_signing_key();
    let dir = TempDir::new().unwrap();
    let ws = dir.path();

    ArtifactManifest::new("PRJ-H3", 1)
        .save_atomically(&ws.join("manifest.json"))
        .unwrap();

    let src_bytes = weekly_handoff_cp1254_crlf_xer();
    let src_sha = compute_xer_bytes_sha256(&src_bytes);
    fs::write(ws.join("handoff.xer"), &src_bytes).unwrap();

    let plan = XerPatchPlan {
        selected_p6_proj_id: "100".to_string(),
        source_encoding: XerEncoding::Windows1254,
        operations: vec![
            XerPatchOperation::PatchActivity {
                task_code: "A10".to_string(),
                new_name: Some("Kazı İşleri Güncel — Şantiye".to_string()),
                new_original_duration_hours: Some("24".to_string()),
                new_remaining_duration_hours: Some("24".to_string()),
                new_planned_start: None,
                new_planned_finish: None,
            },
            XerPatchOperation::PatchActivity {
                task_code: "A20".to_string(),
                new_name: None,
                new_original_duration_hours: Some("32".to_string()),
                new_remaining_duration_hours: Some("32".to_string()),
                new_planned_start: None,
                new_planned_finish: None,
            },
        ],
        destination_rel_path: "out/handoff_patched.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: true,
        expected_cemp_project_id: Some("PRJ-H3".to_string()),
        expected_cemp_project_revision: Some(1),
        recovery_kind: None,
    };

    let preview = preview_xer_patch(ws, "handoff.xer", &plan).unwrap();
    assert_eq!(preview.original_xer_sha256, src_sha);
    assert_eq!(preview.field_changes.len(), 5);
    assert_eq!(preview.impacted_activity_codes, vec!["A10", "A20"]);
    assert!(!preview.probable_schedule_impact_notes.is_empty());

    let apply_res = apply_xer_patch_transactional(
        ws,
        "handoff.xer",
        &preview.original_xer_sha256,
        &preview.approval_token,
        &plan,
        false,
    )
    .unwrap();

    assert_eq!(
        apply_res.verified_output_sha256,
        preview.projected_output_sha256
    );
    assert!(apply_res.readback_audit_valid);
    assert_eq!(apply_res.isolation_leak_count, 0);
    assert!(apply_res.manifest_registered);
    assert_eq!(
        apply_res.journal_state,
        PublicationJournalState::ManifestCommitted
    );

    // Original file hash completely untouched
    assert_eq!(
        compute_xer_bytes_sha256(&fs::read(ws.join("handoff.xer")).unwrap()),
        src_sha
    );

    // Output preserves CRLF and CP1254 encoding and leaves A30 + project 200 + dictionaries untouched
    let out_bytes = fs::read(ws.join("out/handoff_patched.xer")).unwrap();
    assert!(out_bytes.windows(2).any(|w| w == b"\r\n"));
    let read_opts = XerReadOptions {
        encoding: XerEncoding::Windows1254,
        ..Default::default()
    };
    let orig_doc = parse_xer_bytes(&src_bytes, &read_opts).unwrap();
    let out_doc = parse_xer_bytes(&out_bytes, &read_opts).unwrap();
    assert!(check_update_existing_isolation(&orig_doc, &out_doc, "100").is_empty());
    assert_eq!(
        out_doc.table("TASK").unwrap().rows.len(),
        orig_doc.table("TASK").unwrap().rows.len()
    );
    assert_eq!(
        out_doc.table("TASK").unwrap().rows[0]
            .get("task_name")
            .unwrap(),
        "Kazı İşleri Güncel — Şantiye"
    );
    assert_eq!(
        out_doc.table("TASK").unwrap().rows[2]
            .get("task_name")
            .unwrap(),
        "Kolon Donatı"
    );

    let manifest = ArtifactManifest::load_from_file(&ws.join("manifest.json")).unwrap();
    assert!(manifest.artifacts.iter().any(|a| {
        a.path == "out/handoff_patched.xer" && a.artifact_type == ArtifactType::ScheduleXer
    }));
}

#[test]
fn p6_h3_rejects_duplicate_ids_wrong_project_stale_inputs_unapproved_overwrite_and_rolls_back() {
    configure_test_signing_key();
    let dir = TempDir::new().unwrap();
    let ws = dir.path();

    ArtifactManifest::new("PRJ-H3-ERR", 1)
        .save_atomically(&ws.join("manifest.json"))
        .unwrap();

    let src_bytes = weekly_handoff_cp1254_crlf_xer();
    fs::write(ws.join("handoff.xer"), &src_bytes).unwrap();

    // 1. Wrong project rejected
    let wrong_proj = XerPatchPlan {
        selected_p6_proj_id: "999".to_string(),
        source_encoding: XerEncoding::Windows1254,
        operations: vec![],
        destination_rel_path: "out/bad.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: false,
        expected_cemp_project_id: None,
        expected_cemp_project_revision: None,
        recovery_kind: None,
    };
    assert_eq!(
        preview_xer_patch(ws, "handoff.xer", &wrong_proj)
            .unwrap_err()
            .code,
        "XER_PATCH_WRONG_PROJECT"
    );

    // 2. Duplicate activity IDs in source XER rejected
    let dup_xer = "ERMHDR\t25.12\t2026-11-01\tProject\tc\tc\td\tP6\tUSD\n\
%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t100\tDUP\n\
%T\tTASK\n%F\ttask_id\tproj_id\ttask_code\ttask_name\n\
%R\t1\t100\tA10\tFirst\n%R\t2\t100\tA10\tDuplicate\n%E\n";
    fs::write(ws.join("dup.xer"), dup_xer.as_bytes()).unwrap();
    let dup_plan = XerPatchPlan {
        selected_p6_proj_id: "100".to_string(),
        source_encoding: XerEncoding::Utf8,
        operations: vec![],
        destination_rel_path: "out/dup.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: false,
        expected_cemp_project_id: None,
        expected_cemp_project_revision: None,
        recovery_kind: None,
    };
    assert_eq!(
        preview_xer_patch(ws, "dup.xer", &dup_plan)
            .unwrap_err()
            .code,
        "XER_PATCH_DUPLICATE_ACTIVITY_ID"
    );

    // 3. Implicit delete & dangling relationship delete rejected
    let implicit_del = XerPatchPlan {
        selected_p6_proj_id: "100".to_string(),
        source_encoding: XerEncoding::Windows1254,
        operations: vec![XerPatchOperation::DeleteActivity {
            task_code: "A20".to_string(),
            explicit_delete_authorized: false,
        }],
        destination_rel_path: "out/del.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: false,
        expected_cemp_project_id: None,
        expected_cemp_project_revision: None,
        recovery_kind: None,
    };
    assert_eq!(
        preview_xer_patch(ws, "handoff.xer", &implicit_del)
            .unwrap_err()
            .code,
        "XER_PATCH_IMPLICIT_DELETE_REJECTED"
    );

    let dangling_del = XerPatchPlan {
        operations: vec![XerPatchOperation::DeleteActivity {
            task_code: "A20".to_string(),
            explicit_delete_authorized: true,
        }],
        ..implicit_del
    };
    assert_eq!(
        preview_xer_patch(ws, "handoff.xer", &dangling_del)
            .unwrap_err()
            .code,
        "XER_PATCH_DANGLING_REFERENCE"
    );

    // 4. Stale source, unapproved overwrite, and simulated partial commit rollback
    let valid_plan = XerPatchPlan {
        selected_p6_proj_id: "100".to_string(),
        source_encoding: XerEncoding::Windows1254,
        operations: vec![XerPatchOperation::PatchRelationship {
            pred_task_code: "A10".to_string(),
            succ_task_code: "A20".to_string(),
            relationship_type: RelationshipType::Fs,
            new_lag_hours: "4".to_string(),
        }],
        destination_rel_path: "out/rolled_back.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: true,
        expected_cemp_project_id: Some("PRJ-H3-ERR".to_string()),
        expected_cemp_project_revision: Some(1),
        recovery_kind: Some(PublicationRecoveryKind::NewArtifact),
    };
    let prev = preview_xer_patch(ws, "handoff.xer", &valid_plan).unwrap();

    // Simulated interruption triggers rollback and cleans staged output
    let rb_err = apply_xer_patch_transactional(
        ws,
        "handoff.xer",
        &prev.original_xer_sha256,
        &prev.approval_token,
        &valid_plan,
        true,
    )
    .unwrap_err();
    assert_eq!(rb_err.code, "XER_PATCH_INTERRUPTED_ROLLED_BACK");
    assert!(!ws.join("out/rolled_back.xer").exists());

    // Replaying consumed token fails closed with XER_PATCH_STALE_PREVIEW
    let replay_err = apply_xer_patch_transactional(
        ws,
        "handoff.xer",
        &prev.original_xer_sha256,
        &prev.approval_token,
        &valid_plan,
        false,
    )
    .unwrap_err();
    assert_eq!(replay_err.code, "XER_PATCH_STALE_PREVIEW");

    // Unapproved overwrite rejected even with fresh preview
    fs::create_dir_all(ws.join("out")).unwrap();
    fs::write(ws.join("out/rolled_back.xer"), b"existing").unwrap();
    let prev2 = preview_xer_patch(ws, "handoff.xer", &valid_plan).unwrap();
    let ow_err = apply_xer_patch_transactional(
        ws,
        "handoff.xer",
        &prev2.original_xer_sha256,
        &prev2.approval_token,
        &valid_plan,
        false,
    )
    .unwrap_err();
    assert_eq!(ow_err.code, "XER_PATCH_UNAPPROVED_OVERWRITE");

    // Stale source hash rejected
    let prev3 = preview_xer_patch(ws, "handoff.xer", &valid_plan).unwrap();
    let stale_err = apply_xer_patch_transactional(
        ws,
        "handoff.xer",
        &"0".repeat(64),
        &prev3.approval_token,
        &valid_plan,
        false,
    )
    .unwrap_err();
    assert_eq!(stale_err.code, "XER_PATCH_STALE_SOURCE");
}

#[test]
fn p6_h3_concurrent_racing_writers_serialize_cleanly_and_journal_reconciles() {
    configure_test_signing_key();
    let dir = TempDir::new().unwrap();
    let ws = Arc::new(dir.path().to_path_buf());
    fs::write(ws.join("handoff.xer"), weekly_handoff_cp1254_crlf_xer()).unwrap();

    let plan_a = XerPatchPlan {
        selected_p6_proj_id: "100".to_string(),
        source_encoding: XerEncoding::Windows1254,
        operations: vec![XerPatchOperation::PatchActivity {
            task_code: "A10".to_string(),
            new_name: Some("Writer A".to_string()),
            new_original_duration_hours: None,
            new_remaining_duration_hours: None,
            new_planned_start: None,
            new_planned_finish: None,
        }],
        destination_rel_path: "out/writer_a.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: false,
        expected_cemp_project_id: None,
        expected_cemp_project_revision: None,
        recovery_kind: None,
    };
    let plan_b = XerPatchPlan {
        destination_rel_path: "out/writer_b.xer".to_string(),
        operations: vec![XerPatchOperation::PatchActivity {
            task_code: "A20".to_string(),
            new_name: Some("Writer B".to_string()),
            new_original_duration_hours: None,
            new_remaining_duration_hours: None,
            new_planned_start: None,
            new_planned_finish: None,
        }],
        ..plan_a.clone()
    };

    let prev_a = preview_xer_patch(&ws, "handoff.xer", &plan_a).unwrap();
    let prev_b = preview_xer_patch(&ws, "handoff.xer", &plan_b).unwrap();

    let barrier = Arc::new(Barrier::new(2));
    let ws1 = Arc::clone(&ws);
    let b1 = Arc::clone(&barrier);
    let h1 = std::thread::spawn(move || {
        b1.wait();
        apply_xer_patch_transactional(
            &ws1,
            "handoff.xer",
            &prev_a.original_xer_sha256,
            &prev_a.approval_token,
            &plan_a,
            false,
        )
    });
    let ws2 = Arc::clone(&ws);
    let b2 = Arc::clone(&barrier);
    let h2 = std::thread::spawn(move || {
        b2.wait();
        apply_xer_patch_transactional(
            &ws2,
            "handoff.xer",
            &prev_b.original_xer_sha256,
            &prev_b.approval_token,
            &plan_b,
            false,
        )
    });

    let r1 = h1.join().unwrap().unwrap();
    let r2 = h2.join().unwrap().unwrap();
    assert_eq!(r1.journal_state, PublicationJournalState::ManifestCommitted);
    assert_eq!(r2.journal_state, PublicationJournalState::ManifestCommitted);

    // Reconcile a simulated interrupted Staged journal entry whose output matches on disk
    let mut journal = PublicationJournal::default();
    journal.entries.push(PublicationJournalEntry {
        operation_id: "xp-reconcile-1".to_string(),
        state: PublicationJournalState::Staged,
        recovery_kind: PublicationRecoveryKind::HostAppliedLater,
        source_xer_rel_path: "handoff.xer".to_string(),
        source_xer_sha256: r1.original_xer_sha256,
        canonical_patch_sha256: r1.canonical_patch_sha256,
        destination_rel_path: "out/writer_a.xer".to_string(),
        expected_output_sha256: r1.verified_output_sha256,
        backup_rel_path: None,
        project_id: None,
        project_revision: None,
        detail: None,
    });
    fs::write(
        ws.join(XER_PUBLISH_JOURNAL_REL_PATH),
        serde_json::to_vec_pretty(&journal).unwrap(),
    )
    .unwrap();
    let reconciled = reconcile_publication_journal(&ws).unwrap();
    assert_eq!(
        reconciled[0].state,
        PublicationJournalState::ReadbackVerified
    );
}

#[test]
fn pr13_xer_wbs_calendar_constraint_actuals_resources_and_pmxml_preservation_patch() {
    configure_test_signing_key();
    let dir = TempDir::new().unwrap();
    let ws = dir.path();

    // Rich XER with CALENDAR (2 calendars), PROJWBS, RSRC, TASK (actuals+constraints columns), TASKRSRC
    let rich_xer = "ERMHDR\t25.12\t2026-11-01\tProject\tadmin\tadmin\tdbx\tP6\tTRY\r\n\
%T\tCURRTYPE\r\n\
%F\tcurr_id\tcurr_short_name\tcurr_type\tbase_exch_rate\r\n\
%R\t1\tTRY\tTurkish Lira\t1\r\n\
%T\tPROJECT\r\n\
%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\tplan_start_date\r\n\
%R\t100\tPR13-MAIN\t200\t1\t2026-11-02 08:00\r\n\
%R\t200\tPEER-PROJ\t200\t1\t2026-11-02 08:00\r\n\
%T\tCALENDAR\r\n\
%F\tclndr_id\tdefault_flag\tclndr_name\tclndr_type\tday_hr_cnt\tweek_hr_cnt\tclndr_data\r\n\
%R\t200\tY\tStd 5d\tCA_Base\t8\t40\t(0||CalendarData()((0||DaysOfWeek()((0||1())(0||2()((0||0(s|08:00|f|17:00)())))(0||3()((0||0(s|08:00|f|17:00)())))(0||4()((0||0(s|08:00|f|17:00)())))(0||5()((0||0(s|08:00|f|17:00)())))(0||6()((0||0(s|08:00|f|17:00)())))(0||7())))(0||Exceptions()())))\r\n\
%R\t201\tN\tShift 6d\tCA_Base\t8\t48\t(0||CalendarData()((0||DaysOfWeek()((0||1())(0||2()((0||0(s|08:00|f|17:00)())))(0||3()((0||0(s|08:00|f|17:00)())))(0||4()((0||0(s|08:00|f|17:00)())))(0||5()((0||0(s|08:00|f|17:00)())))(0||6()((0||0(s|08:00|f|17:00)())))(0||7((0||0(s|08:00|f|17:00)())))))(0||Exceptions()())))\r\n\
%T\tPROJWBS\r\n\
%F\twbs_id\tproj_id\tparent_wbs_id\twbs_short_name\twbs_name\tseq_num\tproj_node_flag\tstatus_code\r\n\
%R\t300\t100\t\tROOT\tŞantiye Kök\t1\tY\tWS_Open\r\n\
%R\t301\t200\t\tP-ROOT\tPeer Root\t1\tY\tWS_Open\r\n\
%T\tRSRC\r\n\
%F\trsrc_id\trsrc_short_name\trsrc_name\trsrc_type\tcurr_id\r\n\
%R\t801\tCREW-1\tStructural Crew\tRT_Labor\t1\r\n\
%T\tTASK\r\n\
%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\tremain_drtn_hr_cnt\tphys_complete_pct\tact_start_date\tact_end_date\tcstr_type\tcstr_date\tcstr_type2\tcstr_date2\r\n\
%R\t401\t100\t300\t200\tA10\tKazı İşleri\tTT_Task\tTK_NotStart\t16\t16\t0\t\t\t\t\t\t\r\n\
%R\t901\t200\t301\t200\tU10\tPeer Task Unchanged\tTT_Task\tTK_NotStart\t8\t8\t0\t\t\t\t\t\t\r\n\
%T\tTASKRSRC\r\n\
%F\ttaskrsrc_id\ttask_id\tproj_id\trsrc_id\tacct_id\tcurr_id\ttarget_qty\tact_reg_qty\tremain_qty\ttarget_cost\tact_reg_cost\tremain_cost\r\n\
%R\t701\t401\t100\t801\t\t1\t10\t0\t10\t1000\t0\t1000\r\n\
%E\r\n";

    let xer_bytes = encode_xer_text(rich_xer, XerEncoding::Windows1254)
        .unwrap()
        .0;
    fs::write(ws.join("pr13.xer"), &xer_bytes).unwrap();
    let manifest_path = ws.join("manifest.json");
    ArtifactManifest::new("PR13-TEST", 1)
        .save_atomically(&manifest_path)
        .unwrap();

    let plan = XerPatchPlan {
        selected_p6_proj_id: "100".to_string(),
        source_encoding: XerEncoding::Windows1254,
        operations: vec![
            XerPatchOperation::CreateWbs {
                wbs_short_name: "SUB".to_string(),
                wbs_name: "Alt Yapı".to_string(),
                parent_wbs_short_name: "ROOT".to_string(),
                seq_num: Some(10),
            },
            XerPatchOperation::PatchWbs {
                wbs_short_name: "ROOT".to_string(),
                new_wbs_name: Some("Ana Şantiye".to_string()),
                new_parent_wbs_short_name: None,
                new_seq_num: Some(1),
            },
            XerPatchOperation::AssignActivityWbs {
                task_code: "A10".to_string(),
                wbs_short_name: "SUB".to_string(),
            },
            XerPatchOperation::AssignActivityCalendar {
                task_code: "A10".to_string(),
                calendar_id: "201".to_string(),
            },
            XerPatchOperation::SetActivityConstraint {
                task_code: "A10".to_string(),
                constraint_type: Some("CS_SNET".to_string()),
                constraint_date: Some("2026-11-05 08:00".to_string()),
                secondary: false,
            },
            XerPatchOperation::PatchActivityActuals {
                task_code: "A10".to_string(),
                status_code: Some("TK_Active".to_string()),
                actual_start_date: Some("2026-11-02 08:00".to_string()),
                actual_finish_date: None,
                remaining_duration_hours: Some("8".to_string()),
                physical_percent_complete: Some("50".to_string()),
            },
            XerPatchOperation::UpsertResourceAssignment {
                task_code: "A10".to_string(),
                resource_id: "801".to_string(),
                target_qty: Some("20".to_string()),
                actual_qty: Some("10".to_string()),
                remaining_qty: Some("10".to_string()),
                target_cost: Some("2500".to_string()),
                actual_cost: Some("1250".to_string()),
                remaining_cost: Some("1250".to_string()),
                cost_account_id: None,
            },
        ],
        destination_rel_path: "out/pr13_patched.xer".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: true,
        expected_cemp_project_id: Some("PR13-TEST".to_string()),
        expected_cemp_project_revision: Some(1),
        recovery_kind: None,
    };

    let prev = preview_xer_patch(ws, "pr13.xer", &plan).unwrap();
    assert!(!prev.field_changes.is_empty());
    let applied = apply_xer_patch_transactional(
        ws,
        "pr13.xer",
        &prev.original_xer_sha256,
        &prev.approval_token,
        &plan,
        false,
    )
    .unwrap();
    assert!(applied.readback_audit_valid);
    assert_eq!(applied.isolation_leak_count, 0);

    let out_bytes = fs::read(ws.join("out/pr13_patched.xer")).unwrap();
    let read_opts = XerReadOptions {
        encoding: XerEncoding::Windows1254,
        ..Default::default()
    };
    let orig_doc = parse_xer_bytes(&xer_bytes, &read_opts).unwrap();
    let out_doc = parse_xer_bytes(&out_bytes, &read_opts).unwrap();
    assert!(check_update_existing_isolation(&orig_doc, &out_doc, "100").is_empty());

    let task_a10 = out_doc
        .table("TASK")
        .unwrap()
        .rows
        .iter()
        .find(|r| r.get("task_code") == Some("A10"))
        .unwrap();
    assert_eq!(task_a10.get("clndr_id"), Some("201"));
    assert_eq!(task_a10.get("cstr_type"), Some("CS_SNET"));
    assert_eq!(task_a10.get("status_code"), Some("TK_Active"));
    assert_eq!(task_a10.get("phys_complete_pct"), Some("50"));

    let tr = out_doc.table("TASKRSRC").unwrap().rows.first().unwrap();
    assert_eq!(tr.get("target_cost"), Some("2500"));
    assert_eq!(tr.get("act_reg_cost"), Some("1250"));

    // Preservation-first PMXML patch preserving sibling <Project> subtree byte-for-byte
    let sibling_block = r#"  <Project>
    <ObjectId>200</ObjectId><Id>PEER-XML</Id><Name>Untouched Peer Project</Name>
    <CurrencyObjectId>1</CurrencyObjectId><DefaultCalendarObjectId>10</DefaultCalendarObjectId>
    <PlannedStartDate>2026-06-01T08:00:00</PlannedStartDate>
    <WBS><ObjectId>299</ObjectId><Code>P-ROOT</Code><Name>Peer Root</Name><SequenceNumber>1</SequenceNumber></WBS>
    <Activity><ObjectId>399</ObjectId><WBSObjectId>299</WBSObjectId><CalendarObjectId>10</CalendarObjectId><Id>P10</Id><Name>Peer Task</Name><Type>Task Dependent</Type><Status>Not Started</Status><PercentCompleteType>Duration</PercentCompleteType><PlannedDuration>8</PlannedDuration></Activity>
  </Project>"#;
    let pmxml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<APIBusinessObjects xmlns="http://xmlns.oracle.com/Primavera/P6/V25.12/API/BusinessObjects">
  <Currency><ObjectId>1</ObjectId><Id>USD</Id><Name>USD</Name><Symbol>$</Symbol></Currency>
  <Calendar><ObjectId>10</ObjectId><Name>Std5d</Name><Type>Global</Type><IsDefault>true</IsDefault></Calendar>
  <Project>
    <ObjectId>100</ObjectId><Id>PR13-XML</Id><Name>PMXML Target</Name>
    <CurrencyObjectId>1</CurrencyObjectId><DefaultCalendarObjectId>10</DefaultCalendarObjectId>
    <PlannedStartDate>2026-06-01T08:00:00</PlannedStartDate>
    <WBS><ObjectId>200</ObjectId><Code>ROOT</Code><Name>Root WBS</Name><SequenceNumber>1</SequenceNumber></WBS>
    <Activity>
      <ObjectId>300</ObjectId><WBSObjectId>200</WBSObjectId><CalendarObjectId>10</CalendarObjectId>
      <Id>A10</Id><Name>Initial Name</Name><Type>Task Dependent</Type><Status>Not Started</Status>
      <PercentCompleteType>Duration</PercentCompleteType><PlannedDuration>16</PlannedDuration><RemainingDuration>16</RemainingDuration>
    </Activity>
  </Project>
{sibling_block}
</APIBusinessObjects>"#
    );
    fs::write(ws.join("source.xml"), pmxml.as_bytes()).unwrap();

    let pmxml_plan = PmxmlPatchPlan {
        selected_project_id: "PR13-XML".to_string(),
        operations: vec![
            PmxmlPatchOperation::PatchWbs {
                object_id_or_code: "200".to_string(),
                new_name: Some("Updated Root WBS".to_string()),
                new_parent_object_id: None,
            },
            PmxmlPatchOperation::PatchActivity {
                object_id_or_code: "A10".to_string(),
                new_name: Some("Excavation &amp; Shoring".to_string()),
                new_planned_duration_hours: Some("24".to_string()),
                new_remaining_duration_hours: Some("24".to_string()),
                new_planned_start: None,
                new_planned_finish: None,
                new_actual_start: None,
                new_actual_finish: None,
                new_wbs_object_id: None,
                new_calendar_object_id: None,
                primary_constraint_type: Some("Start On or After".to_string()),
                primary_constraint_date: Some("2026-06-05T08:00:00".to_string()),
            },
        ],
        destination_rel_path: "out/patched.xml".to_string(),
        overwrite_authorized: false,
        require_manifest_registration: true,
        expected_cemp_project_id: Some("PR13-TEST".to_string()),
        expected_cemp_project_revision: Some(1),
    };
    let px_prev = preview_pmxml_patch(ws, "source.xml", &pmxml_plan).unwrap();
    assert_eq!(px_prev.preserved_sibling_projects, 1);
    let px_app = apply_pmxml_patch_transactional(
        ws,
        "source.xml",
        &px_prev.original_pmxml_sha256,
        true,
        &px_prev.approval_token,
        &pmxml_plan,
    )
    .unwrap();
    assert!(px_app.readback_valid);
    assert!(px_app.manifest_registered);
    let out_pmxml_text = fs::read_to_string(ws.join("out/patched.xml")).unwrap();
    assert!(out_pmxml_text.contains(sibling_block));
    assert!(out_pmxml_text.contains("<PlannedDuration>24</PlannedDuration>"));
    assert!(
        out_pmxml_text.contains("<PrimaryConstraintType>Start On or After</PrimaryConstraintType>")
    );

    // EPPM transport remains fail-closed if enabled=true without configured base_url
    struct NoopTransport;
    impl EppmRestTransport for NoopTransport {
        fn fetch_server_capabilities(
            &self,
            _creds: &EppmCredentials,
            _timeout_ms: u64,
        ) -> Result<cemp_primavera::EppmServerCapabilities, EppmAdapterError> {
            unreachable!()
        }
        fn fetch_projects_page(
            &self,
            _creds: &EppmCredentials,
            _cursor: Option<&str>,
            _page_size: usize,
        ) -> Result<cemp_primavera::EppmPage<cemp_primavera::EppmProjectSummary>, EppmAdapterError>
        {
            unreachable!()
        }
        fn fetch_wbs_page(
            &self,
            _creds: &EppmCredentials,
            _project_object_id: &str,
            _cursor: Option<&str>,
            _page_size: usize,
        ) -> Result<cemp_primavera::EppmPage<cemp_primavera::EppmWbsRecord>, EppmAdapterError>
        {
            unreachable!()
        }
        fn fetch_calendars_page(
            &self,
            _creds: &EppmCredentials,
            _project_object_id: &str,
            _cursor: Option<&str>,
            _page_size: usize,
        ) -> Result<cemp_primavera::EppmPage<cemp_primavera::EppmCalendarRecord>, EppmAdapterError>
        {
            unreachable!()
        }
        fn fetch_activities_page(
            &self,
            _creds: &EppmCredentials,
            _project_object_id: &str,
            _cursor: Option<&str>,
            _page_size: usize,
        ) -> Result<cemp_primavera::EppmPage<cemp_primavera::EppmActivityRecord>, EppmAdapterError>
        {
            unreachable!()
        }
        fn fetch_relationships_page(
            &self,
            _creds: &EppmCredentials,
            _project_object_id: &str,
            _cursor: Option<&str>,
            _page_size: usize,
        ) -> Result<
            cemp_primavera::EppmPage<cemp_primavera::EppmRelationshipRecord>,
            EppmAdapterError,
        > {
            unreachable!()
        }
        fn apply_scoped_write(
            &self,
            _creds: &EppmCredentials,
            _project_object_id: &str,
            _op: &cemp_primavera::EppmAllowedWriteOperation,
        ) -> Result<cemp_primavera::EppmWriteReceipt, EppmAdapterError> {
            unreachable!()
        }
        fn submit_job(
            &self,
            _creds: &EppmCredentials,
            _project_object_id: &str,
            _kind: cemp_primavera::EppmJobKind,
        ) -> Result<String, EppmAdapterError> {
            unreachable!()
        }
        fn poll_job(
            &self,
            _creds: &EppmCredentials,
            _job_id: &str,
        ) -> Result<cemp_primavera::EppmRemoteJobPollStatus, EppmAdapterError> {
            unreachable!()
        }
    }
    let no_url_client = EppmClient::new(
        EppmAdapterConfig {
            enabled: true,
            base_url: None,
            ..Default::default()
        },
        NoopTransport,
    );
    let err = no_url_client
        .capture_immutable_snapshot(&EppmCredentials::bearer("user", "tok"), "PROJ-100", 10)
        .unwrap_err();
    assert_eq!(err, EppmAdapterError::AdapterDisabled);
}
