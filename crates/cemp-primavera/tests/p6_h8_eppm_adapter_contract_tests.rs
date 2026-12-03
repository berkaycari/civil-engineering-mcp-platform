//! P6-H8 Optional Connected Primavera P6 EPPM Adapter Contract Tests.

use cemp_primavera::{
    parse_xer_bytes, EppmActivityRecord, EppmAdapterConfig, EppmAdapterError,
    EppmAllowedWriteOperation, EppmCalendarRecord, EppmClient, EppmCredentials,
    EppmJobJournalState, EppmJobKind, EppmPage, EppmProjectSummary, EppmRelationshipRecord,
    EppmRemoteJobPollStatus, EppmRestTransport, EppmServerCapabilities, EppmWbsRecord,
    EppmWriteReceipt, PrimaveraTargetDeployment,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering},
    Mutex,
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        static CTR: AtomicU64 = AtomicU64::new(1);
        let id = CTR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("cemp_p6h8_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp ws");
        Self { path }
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
    cemp_project::security::set_test_approval_signing_key(Some(vec![0x77u8; 32]))
        .expect("set test signing key");
    #[cfg(not(debug_assertions))]
    if std::env::var_os("CEMP_APPROVAL_KEY").is_none() {
        std::env::set_var(
            "CEMP_APPROVAL_KEY",
            "7777777777777777777777777777777777777777777777777777777777777777",
        );
    }
}

struct MockEppmState {
    fingerprint: String,
    activities: Vec<EppmActivityRecord>,
    relationships: Vec<EppmRelationshipRecord>,
    poll_count: usize,
    fail_second_write: bool,
    tamper_readback: bool,
    deny_write_permission: bool,
    job_settles_on_poll: usize,
}

struct MockEppmTransport {
    state: Mutex<MockEppmState>,
    transient_failures_remaining: AtomicUsize,
}

impl MockEppmTransport {
    fn new() -> Self {
        Self {
            state: Mutex::new(MockEppmState {
                fingerprint: "fp-rev-1".to_string(),
                activities: vec![
                    EppmActivityRecord {
                        object_id: "ACT-OBJ-1".to_string(),
                        project_object_id: "PROJ-100".to_string(),
                        wbs_object_id: Some("WBS-1".to_string()),
                        activity_id: "A100".to_string(),
                        name: "Excavation".to_string(),
                        status: "Not Started".to_string(),
                        original_duration_hours: 16,
                        remaining_duration_hours: 16,
                        fingerprint: "act-fp-1".to_string(),
                    },
                    EppmActivityRecord {
                        object_id: "ACT-OBJ-2".to_string(),
                        project_object_id: "PROJ-100".to_string(),
                        wbs_object_id: Some("WBS-1".to_string()),
                        activity_id: "A200".to_string(),
                        name: "Concrete".to_string(),
                        status: "Not Started".to_string(),
                        original_duration_hours: 24,
                        remaining_duration_hours: 24,
                        fingerprint: "act-fp-2".to_string(),
                    },
                ],
                relationships: vec![EppmRelationshipRecord {
                    object_id: "REL-OBJ-1".to_string(),
                    project_object_id: "PROJ-100".to_string(),
                    predecessor_object_id: "ACT-OBJ-1".to_string(),
                    successor_object_id: "ACT-OBJ-2".to_string(),
                    rel_type: "FS".to_string(),
                    lag_hours: 0,
                }],
                poll_count: 0,
                fail_second_write: false,
                tamper_readback: false,
                deny_write_permission: false,
                job_settles_on_poll: 2,
            }),
            transient_failures_remaining: AtomicUsize::new(1),
        }
    }
}

impl EppmRestTransport for MockEppmTransport {
    fn fetch_server_capabilities(
        &self,
        _creds: &EppmCredentials,
        _timeout_ms: u64,
    ) -> Result<EppmServerCapabilities, EppmAdapterError> {
        if self.transient_failures_remaining.load(Ordering::SeqCst) > 0 {
            self.transient_failures_remaining
                .fetch_sub(1, Ordering::SeqCst);
            return Err(EppmAdapterError::TransientFailure(
                "simulated transient 503".to_string(),
            ));
        }
        let mut ops = BTreeSet::new();
        ops.extend([
            "read.project".to_string(),
            "read.activity".to_string(),
            "job.schedule".to_string(),
        ]);
        Ok(EppmServerCapabilities {
            server_version: "23.12.4".to_string(),
            deployment_target: PrimaveraTargetDeployment::P6EppmRest,
            read_only_verified: true,
            supported_operations: ops,
        })
    }

    fn fetch_projects_page(
        &self,
        _creds: &EppmCredentials,
        cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmProjectSummary>, EppmAdapterError> {
        let st = self.state.lock().unwrap();
        if cursor.is_none() {
            Ok(EppmPage {
                items: vec![
                    EppmProjectSummary {
                        object_id: "PROJ-100".to_string(),
                        id: "ISO-100".to_string(),
                        name: "Isolated Test Project".to_string(),
                        last_update_fingerprint: st.fingerprint.clone(),
                    },
                    EppmProjectSummary {
                        object_id: "PROJ-999-FORBIDDEN".to_string(),
                        id: "OTHER-999".to_string(),
                        name: "Restricted Tenant Project".to_string(),
                        last_update_fingerprint: "fp-other".to_string(),
                    },
                ],
                has_more: false,
                next_cursor: None,
            })
        } else {
            Ok(EppmPage {
                items: Vec::new(),
                has_more: false,
                next_cursor: None,
            })
        }
    }

    fn fetch_wbs_page(
        &self,
        _creds: &EppmCredentials,
        project_object_id: &str,
        _cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmWbsRecord>, EppmAdapterError> {
        Ok(EppmPage {
            items: vec![EppmWbsRecord {
                object_id: "WBS-1".to_string(),
                project_object_id: project_object_id.to_string(),
                parent_object_id: None,
                code: "1".to_string(),
                name: "Substructure".to_string(),
            }],
            has_more: false,
            next_cursor: None,
        })
    }

    fn fetch_activities_page(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        cursor: Option<&str>,
        page_size: usize,
    ) -> Result<EppmPage<EppmActivityRecord>, EppmAdapterError> {
        let st = self.state.lock().unwrap();
        let start = cursor.and_then(|c| c.parse::<usize>().ok()).unwrap_or(0);
        let end = (start + page_size).min(st.activities.len());
        let has_more = end < st.activities.len();
        Ok(EppmPage {
            items: st.activities[start..end].to_vec(),
            has_more,
            next_cursor: has_more.then(|| end.to_string()),
        })
    }

    fn fetch_relationships_page(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        _cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmRelationshipRecord>, EppmAdapterError> {
        let st = self.state.lock().unwrap();
        Ok(EppmPage {
            items: st.relationships.clone(),
            has_more: false,
            next_cursor: None,
        })
    }

    fn fetch_calendars_page(
        &self,
        _creds: &EppmCredentials,
        _project_object_id: &str,
        _cursor: Option<&str>,
        _page_size: usize,
    ) -> Result<EppmPage<EppmCalendarRecord>, EppmAdapterError> {
        Ok(EppmPage {
            items: vec![EppmCalendarRecord {
                object_id: "CAL-1".to_string(),
                name: "Standard 5x8".to_string(),
                calendar_type: "Global".to_string(),
                hours_per_day: 8,
            }],
            has_more: false,
            next_cursor: None,
        })
    }

    fn apply_scoped_write(
        &self,
        creds: &EppmCredentials,
        _project_object_id: &str,
        op: &EppmAllowedWriteOperation,
    ) -> Result<EppmWriteReceipt, EppmAdapterError> {
        let mut st = self.state.lock().unwrap();
        if st.deny_write_permission {
            return Err(EppmAdapterError::PermissionDenied {
                principal: creds.principal.clone(),
                scope: "project:PROJ-100:write".to_string(),
            });
        }
        match op {
            EppmAllowedWriteOperation::UpdateActivityDuration {
                activity_object_id,
                original_duration_hours,
                remaining_duration_hours,
            } => {
                let tamper = st.tamper_readback;
                if let Some(act) = st
                    .activities
                    .iter_mut()
                    .find(|a| &a.object_id == activity_object_id)
                {
                    if !tamper {
                        act.original_duration_hours = *original_duration_hours;
                        act.remaining_duration_hours = *remaining_duration_hours;
                    }
                    st.fingerprint = "fp-rev-2".to_string();
                    return Ok(EppmWriteReceipt {
                        target_object_id: activity_object_id.clone(),
                        updated_fingerprint: st.fingerprint.clone(),
                    });
                }
            }
            EppmAllowedWriteOperation::UpdateRelationshipLag {
                relationship_object_id,
                lag_hours,
            } => {
                if st.fail_second_write {
                    return Err(EppmAdapterError::TransientFailure(
                        "partial batch write failed on relationship".to_string(),
                    ));
                }
                if let Some(rel) = st
                    .relationships
                    .iter_mut()
                    .find(|r| &r.object_id == relationship_object_id)
                {
                    rel.lag_hours = *lag_hours;
                    st.fingerprint = "fp-rev-3".to_string();
                    return Ok(EppmWriteReceipt {
                        target_object_id: relationship_object_id.clone(),
                        updated_fingerprint: st.fingerprint.clone(),
                    });
                }
            }
            _ => {}
        }
        Err(EppmAdapterError::TransientFailure(
            "unknown object".to_string(),
        ))
    }

    fn submit_job(
        &self,
        _creds: &EppmCredentials,
        project_object_id: &str,
        job_kind: EppmJobKind,
    ) -> Result<String, EppmAdapterError> {
        Ok(format!("JOB-{project_object_id}-{job_kind:?}"))
    }

    fn poll_job(
        &self,
        _creds: &EppmCredentials,
        _job_id: &str,
    ) -> Result<EppmRemoteJobPollStatus, EppmAdapterError> {
        let mut st = self.state.lock().unwrap();
        st.poll_count += 1;
        if st.poll_count < st.job_settles_on_poll {
            Ok(EppmRemoteJobPollStatus::Running)
        } else {
            Ok(EppmRemoteJobPollStatus::Completed {
                summary: "EPPM ScheduleProject succeeded cleanly".to_string(),
            })
        }
    }
}

#[test]
fn p6_h8_disabled_by_default_and_file_workflows_continue_uninterrupted() {
    let client = EppmClient::new(EppmAdapterConfig::default(), MockEppmTransport::new());
    let creds = EppmCredentials::bearer("p6-bot", "super-secret-eppm-token-xyz");

    // Credentials never leak into Debug formatting
    let dbg = format!("{creds:?}");
    assert!(!dbg.contains("super-secret-eppm-token-xyz"));
    assert!(dbg.contains("<redacted>"));

    let err = client
        .capture_immutable_snapshot(&creds, "PROJ-100", 10)
        .expect_err("default disabled config must fail closed");
    assert_eq!(err, EppmAdapterError::AdapterDisabled);

    // Offline file exchange XER parsing works independently with EPPM disabled
    let xer = b"ERMHDR\t23.12\t2026-06-01\tProject\tcemp\tTestDB\tUSD\n%E\n";
    assert!(parse_xer_bytes(xer, &Default::default()).is_ok());
}

#[test]
fn p6_h8_reads_tenant_isolation_paging_scoped_writes_readback_and_job_reconciliation() {
    configure_test_signing_key();
    let ws = TempDir::new();
    let creds = EppmCredentials::bearer("p6-service-account", "token-secret-123");
    let bad_creds = EppmCredentials::bearer("p6-service-account", "");

    let mut allowed = BTreeSet::new();
    allowed.insert("PROJ-100".to_string());

    let cfg = EppmAdapterConfig {
        enabled: true,
        target: PrimaveraTargetDeployment::P6EppmRest,
        base_url: Some("https://eppm.example.invalid/p6api/restapi".to_string()),
        api_version: Some("23.12".to_string()),
        allowed_project_object_ids: allowed,
        timeout_ms: 5_000,
        max_retries: 2,
        max_page_size: 2,
        allow_scoped_writes: true,
        allow_job_execution: true,
        deployment_status_note: "Mock isolated test".to_string(),
    };

    let client = EppmClient::new(cfg, MockEppmTransport::new());

    // 1. Auth check
    assert!(matches!(
        client.capture_immutable_snapshot(&bad_creds, "PROJ-100", 1),
        Err(EppmAdapterError::AuthenticationFailed { .. })
    ));

    // 2. Tenant isolation check
    assert!(matches!(
        client.capture_immutable_snapshot(&creds, "PROJ-999-FORBIDDEN", 1),
        Err(EppmAdapterError::TenantScopeViolation { .. })
    ));

    // 3. Pagination bound check
    assert!(matches!(
        client.capture_immutable_snapshot(&creds, "PROJ-100", 10),
        Err(EppmAdapterError::PaginationLimitExceeded { .. })
    ));

    // 4. Paginated read with retry produces immutable SHA-256 snapshot with zero secrets
    let snap = client
        .capture_immutable_snapshot(&creds, "PROJ-100", 1)
        .unwrap();
    assert_eq!(snap.activities.len(), 2);
    assert_eq!(snap.relationships.len(), 1);
    assert_eq!(snap.source_fingerprint, "fp-rev-1");
    let snap_json = serde_json::to_string(&snap).unwrap();
    assert!(!snap_json.contains("token-secret-123"));

    // 5. Forbidden direct DB write and arbitrary passthrough rejected
    assert_eq!(
        client
            .preview_scoped_write(
                &creds,
                "PROJ-100",
                vec![EppmAllowedWriteOperation::ForbiddenDirectDatabaseWrite {
                    sql_or_table: "UPDATE TASK SET target_drtn_hr_cnt=99".to_string(),
                }],
            )
            .unwrap_err(),
        EppmAdapterError::DirectDatabaseWriteForbidden
    );
    assert_eq!(
        client
            .preview_scoped_write(
                &creds,
                "PROJ-100",
                vec![EppmAllowedWriteOperation::ForbiddenArbitraryPassthrough {
                    method: "DELETE".to_string(),
                    endpoint: "/project/all".to_string(),
                }],
            )
            .unwrap_err(),
        EppmAdapterError::ArbitraryPassthroughForbidden
    );

    // 6. Preview -> Stale fingerprint rejected cleanly -> Fresh preview + apply + independent readback
    let ops = vec![
        EppmAllowedWriteOperation::UpdateActivityDuration {
            activity_object_id: "ACT-OBJ-1".to_string(),
            original_duration_hours: 32,
            remaining_duration_hours: 32,
        },
        EppmAllowedWriteOperation::UpdateRelationshipLag {
            relationship_object_id: "REL-OBJ-1".to_string(),
            lag_hours: 8,
        },
    ];
    let stale_preview = client
        .preview_scoped_write(&creds, "PROJ-100", ops.clone())
        .unwrap();
    {
        let mut st = client.transport().state.lock().unwrap();
        st.fingerprint = "fp-concurrent-remote-edit".to_string();
    }
    assert!(matches!(
        client.apply_scoped_write_with_readback(
            ws.path(),
            &creds,
            &stale_preview,
            &stale_preview.approval_token
        ),
        Err(EppmAdapterError::StaleSourceFingerprint { .. })
    ));

    let preview = client
        .preview_scoped_write(&creds, "PROJ-100", ops)
        .unwrap();
    let applied = client
        .apply_scoped_write_with_readback(ws.path(), &creds, &preview, &preview.approval_token)
        .unwrap();
    assert_eq!(applied.applied_count, 2);
    assert!(applied.independent_readback_verified);

    // 7. Job timeout -> persisted UncertainRequiresReconciliation -> blocks blind retry -> reconcile resolves
    let j_path = "eppm_jobs/schedule_job.json";
    {
        let mut st = client.transport().state.lock().unwrap();
        st.job_settles_on_poll = 3;
    }
    let uncertain_err = client
        .execute_eppm_job(
            ws.path(),
            &creds,
            "PROJ-100",
            EppmJobKind::ScheduleProject,
            1,
            j_path,
        )
        .expect_err("1 poll attempt must stop as UncertainRequiresReconciliation");
    assert!(matches!(
        uncertain_err,
        EppmAdapterError::JobOutcomeUncertain { .. }
    ));

    // Blind resubmission refused while journal stays UncertainRequiresReconciliation
    let retry_blocked = client
        .execute_eppm_job(
            ws.path(),
            &creds,
            "PROJ-100",
            EppmJobKind::ScheduleProject,
            2,
            j_path,
        )
        .expect_err("blind retry before reconciliation must fail");
    assert!(matches!(
        retry_blocked,
        EppmAdapterError::JobOutcomeUncertain { .. }
    ));

    // Reconcile polls twice more and settles cleanly to Completed
    let still_running = client.reconcile_eppm_job(ws.path(), &creds, j_path);
    assert!(matches!(
        still_running,
        Err(EppmAdapterError::JobOutcomeUncertain { .. })
    ));
    let settled = client
        .reconcile_eppm_job(ws.path(), &creds, j_path)
        .unwrap();
    assert_eq!(settled.state, EppmJobJournalState::Completed);
}
