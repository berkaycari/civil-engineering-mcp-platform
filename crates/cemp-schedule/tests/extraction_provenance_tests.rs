//! Offline tests covering M7.4 source document hashing, field-level provenance,
//! 1-based page/row indexing, epistemic uncertainty statuses, security bounds, and
//! extraction batch canonical validation (Sections 15.1–15.4).

use cemp_schedule::{
    compute_bytes_sha256, validate_evidence_reference, validate_extraction_batch,
    validate_source_document, verify_source_document_bytes, ActivityStatus, ActivityType,
    BoundingRegion, CalendarType, ConstraintStrength, ConstraintType, CurrencyCode, DurationUnit,
    EvidenceKind, EvidenceReference, ExactDecimal, ExternalCpmReferenceNote,
    ExtractedActivityDraft, ExtractedCalendarDraft, ExtractedConstraintDraft,
    ExtractedConstraintScope, ExtractedCostAccountDraft, ExtractedDependencyDraft, ExtractedField,
    ExtractedProjectDraft, ExtractedResourceAssignmentDraft, ExtractedResourceDraft,
    ExtractedWbsDraft, ExtractionAlternative, ExtractionBatch, ExtractionError, ExtractionId,
    ExtractionItemId, ExtractionLimits, ExtractionProvenanceError, ExtractionStatus,
    LagCalendarBasis, ProposedDuration, ProposedMoney, RelationshipType, ResourceType,
    ResourceUnit, ScheduleMode, SourceDocumentDescriptor, SourceDocumentId, TimeOfDay, TimeZoneId,
    TimestampUtc, WorkingInterval, WorkingWeek, EXTRACTION_BATCH_SCHEMA_VERSION,
};

fn doc_id(s: &str) -> SourceDocumentId {
    SourceDocumentId::new(s).expect("valid SourceDocumentId")
}

fn item_id(s: &str) -> ExtractionItemId {
    ExtractionItemId::new(s).expect("valid ExtractionItemId")
}

fn usd() -> CurrencyCode {
    CurrencyCode::new("USD").expect("USD")
}

fn sample_doc(bytes: &[u8]) -> SourceDocumentDescriptor {
    SourceDocumentDescriptor {
        source_document_id: doc_id("doc-exam-01"),
        document_name: "cem_final_exam_schedule.pdf".to_string(),
        media_type: "application/pdf".to_string(),
        document_sha256: compute_bytes_sha256(bytes),
        bytes_independently_verified: true,
        page_count: Some(4),
        document_revision: Some("rev-A".to_string()),
        source_system: Some("university_pdf_exam".to_string()),
        created_at: None,
    }
}

fn table_ev(
    doc: &SourceDocumentDescriptor,
    page: u32,
    row: u32,
    col: &str,
    excerpt: &str,
) -> EvidenceReference {
    EvidenceReference {
        source_document_id: doc.source_document_id.clone(),
        source_document_sha256: doc.document_sha256.clone(),
        pdf_page: Some(page),
        table_id: Some("tbl-activities".to_string()),
        row_index: Some(row),
        column_id: Some(col.to_string()),
        column_label: Some(col.to_string()),
        text_excerpt: Some(excerpt.to_string()),
        bounding_region: Some(BoundingRegion {
            x: ExactDecimal::from_i64(72),
            y: ExactDecimal::from_i64(240),
            width: ExactDecimal::from_i64(180),
            height: ExactDecimal::from_i64(18),
            coordinate_space: Some("pdf_points_top_left".to_string()),
        }),
        evidence_kind: EvidenceKind::TableCell,
    }
}

fn build_explicit_exam_batch(doc: &SourceDocumentDescriptor) -> ExtractionBatch {
    let ev_proj = table_ev(doc, 1, 1, "Project", "Exam Bridge Retrofit");
    let ev_wbs = table_ev(doc, 1, 2, "WBS", "1.0 Substructure");
    let ev_cal = EvidenceReference {
        source_document_id: doc.source_document_id.clone(),
        source_document_sha256: doc.document_sha256.clone(),
        pdf_page: Some(1),
        table_id: None,
        row_index: None,
        column_id: None,
        column_label: None,
        text_excerpt: Some("5-day calendar Monday-Friday 08:00-17:00 UTC".to_string()),
        bounding_region: None,
        evidence_kind: EvidenceKind::DocumentText,
    };

    let cal_item = item_id("cal-5d");
    let wbs_item = item_id("wbs-1");
    let ca_item = item_id("ca-sub");
    let res_item = item_id("res-rebar");
    let act_a = item_id("act-a");
    let act_b = item_id("act-b");
    let dep_ab = item_id("dep-ab");
    let asn_a = item_id("asn-a");
    let con_b = item_id("con-b");

    let ww = WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
        TimeOfDay::hm(8, 0).expect("08:00"),
        TimeOfDay::hm(17, 0).expect("17:00"),
    )]);

    ExtractionBatch {
        schema_version: EXTRACTION_BATCH_SCHEMA_VERSION.to_string(),
        extraction_id: ExtractionId::new("ext-exam-2026-01").expect("valid extraction id"),
        extractor_name: "llm-document-reader".to_string(),
        extractor_version: Some("1.0.0".to_string()),
        extracted_at: TimestampUtc::from_ymd_hms(2026, 3, 1, 10, 0, 0),
        source_documents: vec![doc.clone()],
        project: Some(ExtractedProjectDraft {
            extraction_item_id: item_id("proj-01"),
            proposed_project_id: None,
            project_code: ExtractedField::explicit("EX-101".to_string(), vec![ev_proj.clone()]),
            name: ExtractedField::explicit(
                "Exam Bridge Retrofit".to_string(),
                vec![ev_proj.clone()],
            ),
            description: None,
            project_start: None,
            planned_project_finish: None,
            data_date: None,
            default_calendar_item_id: Some(ExtractedField::explicit(
                cal_item.clone(),
                vec![ev_cal.clone()],
            )),
            base_currency: ExtractedField::explicit(usd(), vec![ev_proj]),
            time_zone: Some(ExtractedField::explicit(
                TimeZoneId::new("UTC").expect("UTC"),
                vec![ev_cal.clone()],
            )),
            schedule_mode: ExtractedField::explicit(
                ScheduleMode::ForwardFromStart,
                vec![ev_cal.clone()],
            ),
            exchange_rates: vec![],
            adapter_extensions: Default::default(),
        }),
        wbs_elements: vec![ExtractedWbsDraft {
            extraction_item_id: wbs_item.clone(),
            proposed_wbs_id: None,
            wbs_code: ExtractedField::explicit("W1".to_string(), vec![ev_wbs.clone()]),
            name: ExtractedField::explicit("Substructure".to_string(), vec![ev_wbs.clone()]),
            parent_wbs_item_id: None,
            display_order: ExtractedField::explicit(1, vec![ev_wbs]),
            description: None,
            adapter_extensions: Default::default(),
        }],
        calendars: vec![ExtractedCalendarDraft {
            extraction_item_id: cal_item.clone(),
            proposed_calendar_id: None,
            name: ExtractedField::explicit("5-Day 9h".to_string(), vec![ev_cal.clone()]),
            calendar_type: ExtractedField::explicit(CalendarType::Project, vec![ev_cal.clone()]),
            time_zone: ExtractedField::explicit(
                TimeZoneId::new("UTC").expect("UTC"),
                vec![ev_cal.clone()],
            ),
            default_working_week: ExtractedField::explicit(ww, vec![ev_cal]),
            holidays: vec![],
            exceptions: vec![],
            adapter_extensions: Default::default(),
        }],
        resources: vec![ExtractedResourceDraft {
            extraction_item_id: res_item.clone(),
            proposed_resource_id: None,
            resource_code: ExtractedField::explicit(
                "MAT-REBAR".to_string(),
                vec![table_ev(doc, 2, 1, "Resource", "Rebar B500C")],
            ),
            name: ExtractedField::explicit(
                "Reinforcing Steel".to_string(),
                vec![table_ev(doc, 2, 1, "Name", "Reinforcing Steel")],
            ),
            resource_type: ExtractedField::explicit(
                ResourceType::Material,
                vec![table_ev(doc, 2, 1, "Type", "Material")],
            ),
            unit_of_measure: ExtractedField::explicit(
                ResourceUnit::Tonnes,
                vec![table_ev(doc, 2, 1, "UOM", "t")],
            ),
            default_cost_per_unit: Some(ExtractedField::explicit(
                ProposedMoney::known(ExactDecimal::from_i64(900), usd()),
                vec![table_ev(doc, 2, 1, "Rate", "900 USD/t")],
            )),
            calendar_item_id: None,
            cost_account_item_id: Some(ExtractedField::explicit(
                ca_item.clone(),
                vec![table_ev(doc, 2, 1, "CA", "CA-SUB")],
            )),
            adapter_extensions: Default::default(),
        }],
        cost_accounts: vec![ExtractedCostAccountDraft {
            extraction_item_id: ca_item.clone(),
            proposed_cost_account_id: None,
            account_code: ExtractedField::explicit(
                "CA-SUB".to_string(),
                vec![table_ev(doc, 2, 1, "Account", "CA-SUB")],
            ),
            name: ExtractedField::explicit(
                "Substructure Cost".to_string(),
                vec![table_ev(doc, 2, 1, "AccountName", "Substructure Cost")],
            ),
            parent_cost_account_item_id: None,
            description: None,
            adapter_extensions: Default::default(),
        }],
        activities: vec![
            ExtractedActivityDraft {
                extraction_item_id: act_a.clone(),
                proposed_activity_id: None,
                activity_code: ExtractedField::explicit(
                    "A10".to_string(),
                    vec![table_ev(doc, 1, 1, "Code", "A10")],
                ),
                name: ExtractedField::explicit(
                    "Excavate Footings".to_string(),
                    vec![table_ev(doc, 1, 1, "Name", "Excavate Footings")],
                ),
                description: None,
                wbs_item_id: Some(ExtractedField::explicit(
                    wbs_item.clone(),
                    vec![table_ev(doc, 1, 1, "WBS", "W1")],
                )),
                activity_type: ExtractedField::explicit(
                    ActivityType::TaskDependent,
                    vec![table_ev(doc, 1, 1, "Type", "Task")],
                ),
                original_duration: ExtractedField::explicit(
                    ProposedDuration::new(ExactDecimal::from_i64(24), DurationUnit::Hours),
                    vec![table_ev(doc, 1, 1, "Duration", "24h")],
                ),
                remaining_duration: None,
                actual_duration: None,
                planned_start: None,
                planned_finish: None,
                actual_start: None,
                actual_finish: None,
                percent_complete: None,
                percent_complete_type: None,
                calendar_item_id: Some(ExtractedField::explicit(
                    cal_item.clone(),
                    vec![table_ev(doc, 1, 1, "Cal", "5-Day")],
                )),
                cost_account_item_id: Some(ExtractedField::explicit(
                    ca_item.clone(),
                    vec![table_ev(doc, 1, 1, "CA", "CA-SUB")],
                )),
                budgeted_cost: Some(ExtractedField::explicit(
                    ProposedMoney::known(ExactDecimal::from_i64(4500), usd()),
                    vec![table_ev(doc, 1, 1, "Budget", "4500 USD")],
                )),
                actual_cost: None,
                remaining_cost: None,
                status: ExtractedField::explicit(
                    ActivityStatus::NotStarted,
                    vec![table_ev(doc, 1, 1, "Status", "Not Started")],
                ),
                external_cpm_notes: vec![ExternalCpmReferenceNote {
                    activity_code: Some("A10".to_string()),
                    metric_name: "PDF_Total_Float".to_string(),
                    reported_text: "0 days (printed answer key)".to_string(),
                    evidence: vec![table_ev(doc, 3, 1, "TF", "0")],
                }],
                adapter_extensions: Default::default(),
            },
            ExtractedActivityDraft {
                extraction_item_id: act_b.clone(),
                proposed_activity_id: None,
                activity_code: ExtractedField::explicit(
                    "A20".to_string(),
                    vec![table_ev(doc, 1, 2, "Code", "A20")],
                ),
                name: ExtractedField::explicit(
                    "Pour Concrete".to_string(),
                    vec![table_ev(doc, 1, 2, "Name", "Pour Concrete")],
                ),
                description: None,
                wbs_item_id: Some(ExtractedField::explicit(
                    wbs_item,
                    vec![table_ev(doc, 1, 2, "WBS", "W1")],
                )),
                activity_type: ExtractedField::explicit(
                    ActivityType::TaskDependent,
                    vec![table_ev(doc, 1, 2, "Type", "Task")],
                ),
                original_duration: ExtractedField::explicit(
                    ProposedDuration::new(ExactDecimal::from_i64(16), DurationUnit::Hours),
                    vec![table_ev(doc, 1, 2, "Duration", "16h")],
                ),
                remaining_duration: None,
                actual_duration: None,
                planned_start: None,
                planned_finish: None,
                actual_start: None,
                actual_finish: None,
                percent_complete: None,
                percent_complete_type: None,
                calendar_item_id: Some(ExtractedField::explicit(
                    cal_item,
                    vec![table_ev(doc, 1, 2, "Cal", "5-Day")],
                )),
                cost_account_item_id: Some(ExtractedField::explicit(
                    ca_item.clone(),
                    vec![table_ev(doc, 1, 2, "CA", "CA-SUB")],
                )),
                budgeted_cost: Some(ExtractedField::explicit(
                    ProposedMoney::known(ExactDecimal::from_i64(8000), usd()),
                    vec![table_ev(doc, 1, 2, "Budget", "8000 USD")],
                )),
                actual_cost: None,
                remaining_cost: None,
                status: ExtractedField::explicit(
                    ActivityStatus::NotStarted,
                    vec![table_ev(doc, 1, 2, "Status", "Not Started")],
                ),
                external_cpm_notes: vec![],
                adapter_extensions: Default::default(),
            },
        ],
        dependencies: vec![ExtractedDependencyDraft {
            extraction_item_id: dep_ab,
            proposed_dependency_id: None,
            predecessor_activity_item_id: ExtractedField::explicit(
                act_a.clone(),
                vec![table_ev(doc, 1, 2, "Pred", "A10")],
            ),
            successor_activity_item_id: ExtractedField::explicit(
                act_b.clone(),
                vec![table_ev(doc, 1, 2, "Code", "A20")],
            ),
            relationship_type: ExtractedField::explicit(
                RelationshipType::Fs,
                vec![table_ev(doc, 1, 2, "Rel", "FS +4h")],
            ),
            lag: ExtractedField::explicit(
                ProposedDuration::new(ExactDecimal::from_i64(4), DurationUnit::Hours),
                vec![table_ev(doc, 1, 2, "Lag", "+4h")],
            ),
            lag_calendar_basis: ExtractedField::explicit(
                LagCalendarBasis::PredecessorCalendar,
                vec![table_ev(doc, 1, 2, "LagCal", "Predecessor")],
            ),
            lag_explicit_calendar_item_id: None,
            adapter_extensions: Default::default(),
        }],
        resource_assignments: vec![ExtractedResourceAssignmentDraft {
            extraction_item_id: asn_a,
            proposed_assignment_id: None,
            activity_item_id: ExtractedField::explicit(
                act_a,
                vec![table_ev(doc, 2, 1, "Act", "A10")],
            ),
            resource_item_id: ExtractedField::explicit(
                res_item,
                vec![table_ev(doc, 2, 1, "Res", "MAT-REBAR")],
            ),
            cost_account_item_id: Some(ExtractedField::explicit(
                ca_item,
                vec![table_ev(doc, 2, 1, "CA", "CA-SUB")],
            )),
            planned_quantity: ExtractedField::explicit(
                ExactDecimal::from_i64(2500),
                vec![table_ev(doc, 2, 1, "Qty", "2500 kg")],
            ),
            unit_of_measure: ExtractedField::explicit(
                ResourceUnit::Kilograms,
                vec![table_ev(doc, 2, 1, "Unit", "kg")],
            ),
            unit_cost_override: None,
            actual_quantity: None,
            remaining_quantity: None,
            planned_cost: None,
            actual_cost: None,
            remaining_cost: None,
            adapter_extensions: Default::default(),
        }],
        constraints: vec![ExtractedConstraintDraft {
            extraction_item_id: con_b,
            proposed_constraint_id: None,
            scope: ExtractedField::explicit(
                ExtractedConstraintScope::Activity,
                vec![table_ev(doc, 1, 2, "Constraint", "A20")],
            ),
            activity_item_id: Some(ExtractedField::explicit(
                act_b,
                vec![table_ev(doc, 1, 2, "Constraint", "A20")],
            )),
            constraint_type: ExtractedField::explicit(
                ConstraintType::StartOnOrAfter,
                vec![table_ev(doc, 1, 2, "Constraint", "SNET")],
            ),
            strength: ExtractedField::explicit(
                ConstraintStrength::PreferredTarget,
                vec![table_ev(doc, 1, 2, "Constraint", "Soft")],
            ),
            constraint_date: None,
            rationale: Some(ExtractedField::explicit(
                "Formwork inspection window".to_string(),
                vec![table_ev(doc, 1, 2, "Note", "Inspection")],
            )),
            adapter_extensions: Default::default(),
        }],
        external_cpm_notes: vec![],
        extractor_diagnostics: vec![],
    }
}

#[test]
fn source_document_hash_byte_verification_and_security_checks() {
    let raw_bytes = b"%PDF-1.7\nMock construction schedule exam bytes\n%%EOF";
    let mut doc = sample_doc(raw_bytes);
    let limits = ExtractionLimits::default();

    assert!(verify_source_document_bytes(&doc, raw_bytes).is_ok());
    assert!(validate_source_document(&doc, &limits).is_ok());

    // Tampered document bytes fail cryptographic verification even when document_name is identical.
    let tampered_bytes = b"%PDF-1.7\nMock construction schedule EXAM ALTERED\n%%EOF";
    let err = verify_source_document_bytes(&doc, tampered_bytes).unwrap_err();
    assert!(matches!(
        err,
        ExtractionProvenanceError::DocumentBytesHashMismatch { .. }
    ));

    // Traversal/path names and control characters are rejected.
    for bad_name in [
        "../exam.pdf",
        "sub/exam.pdf",
        r"C:\exam.pdf",
        "exam\x07.pdf",
    ] {
        doc.document_name = bad_name.to_string();
        assert!(matches!(
            validate_source_document(&doc, &limits),
            Err(ExtractionProvenanceError::InvalidDocumentName { .. })
        ));
    }

    // Malformed SHA-256 hex rejected cleanly.
    doc.document_name = "exam.pdf".to_string();
    doc.document_sha256 = "ABC123".to_string();
    assert!(matches!(
        validate_source_document(&doc, &limits),
        Err(ExtractionProvenanceError::InvalidSha256 { .. })
    ));

    // Distinguishes declared hash without CEMP byte verification (warning, not claimed verified).
    doc.document_sha256 = compute_bytes_sha256(raw_bytes);
    doc.bytes_independently_verified = false;
    let batch = build_explicit_exam_batch(&doc);
    let report = validate_extraction_batch(&batch, &limits);
    assert!(report.is_valid());
    assert!(report
        .issues
        .iter()
        .any(|i| i.code == "SOURCE_BYTES_NOT_INDEPENDENTLY_VERIFIED"));
}

#[test]
fn field_provenance_enforces_one_based_indices_multi_evidence_and_hash_alignment() {
    let raw_bytes = b"%PDF-1.7 exam";
    let doc = sample_doc(raw_bytes);
    let limits = ExtractionLimits::default();

    let valid_ev = table_ev(&doc, 1, 1, "Duration", "3 days");
    assert!(validate_evidence_reference(&valid_ev, Some(&doc), &limits).is_ok());

    // 0-based page rejected.
    let mut bad_page = valid_ev.clone();
    bad_page.pdf_page = Some(0);
    assert!(matches!(
        validate_evidence_reference(&bad_page, Some(&doc), &limits),
        Err(ExtractionProvenanceError::InvalidPdfPage { pdf_page: 0, .. })
    ));

    // Page beyond declared page_count rejected.
    let mut out_of_range = valid_ev.clone();
    out_of_range.pdf_page = Some(99);
    assert!(matches!(
        validate_evidence_reference(&out_of_range, Some(&doc), &limits),
        Err(ExtractionProvenanceError::InvalidPdfPage { pdf_page: 99, .. })
    ));

    // 0-based row_index rejected.
    let mut bad_row = valid_ev.clone();
    bad_row.row_index = Some(0);
    assert!(matches!(
        validate_evidence_reference(&bad_row, Some(&doc), &limits),
        Err(ExtractionProvenanceError::InvalidRowIndex { row_index: 0 })
    ));

    // TableCell without table_id rejected.
    let mut missing_table = valid_ev.clone();
    missing_table.table_id = None;
    assert!(matches!(
        validate_evidence_reference(&missing_table, Some(&doc), &limits),
        Err(ExtractionProvenanceError::MissingRequiredLocation { .. })
    ));

    // Hash mismatch between descriptor and evidence rejected.
    let mut wrong_sha = valid_ev.clone();
    wrong_sha.source_document_sha256 = "0".repeat(64);
    assert!(matches!(
        validate_evidence_reference(&wrong_sha, Some(&doc), &limits),
        Err(ExtractionProvenanceError::EvidenceDocumentHashMismatch { .. })
    ));

    // Multi-evidence preserved deterministically in extraction field.
    let ev2 = table_ev(&doc, 2, 5, "DurationNotes", "Confirmed 3 days");
    let field = ExtractedField::explicit(
        ProposedDuration::new(ExactDecimal::from_i64(24), DurationUnit::Hours),
        vec![valid_ev, ev2],
    );
    assert_eq!(field.evidence.len(), 2);
}

#[test]
fn extraction_statuses_uncertainty_missing_currency_and_duration_precision_rules() {
    let raw_bytes = b"%PDF-1.7 exam uncertainty";
    let doc = sample_doc(raw_bytes);
    let limits = ExtractionLimits::default();

    // All 8 status variants serialize/deserialize cleanly and classify human-resolution rules.
    let statuses = [
        (ExtractionStatus::Explicit, false),
        (ExtractionStatus::Inferred, true),
        (ExtractionStatus::Ambiguous, true),
        (ExtractionStatus::Illegible, true),
        (ExtractionStatus::Missing, true),
        (ExtractionStatus::Conflicting, true),
        (ExtractionStatus::UserProvided, false),
        (ExtractionStatus::ResolvedByHuman, false),
    ];
    for (st, expected_needs_human) in statuses {
        assert_eq!(st.requires_human_resolution(), expected_needs_human);
        let round: ExtractionStatus =
            serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(round, st);
    }

    // Fractional seconds in ProposedDuration must fail deterministically (never silently truncate).
    let frac_dur =
        ProposedDuration::new(ExactDecimal::parse("1.25").unwrap(), DurationUnit::Seconds);
    assert!(frac_dur.to_schedule_duration().is_err());

    // Exact fractional hours yielding whole seconds (0.5h = 1800s) succeeds.
    let half_hour = ProposedDuration::new(ExactDecimal::parse("0.5").unwrap(), DurationUnit::Hours);
    assert_eq!(half_hour.to_schedule_duration().unwrap().ticks(), 1_800);

    // Build batch containing Ambiguous, Conflicting, Illegible, Inferred, Missing currency, Bad confidence.
    let mut batch = build_explicit_exam_batch(&doc);
    batch.activities[0].original_duration = ExtractedField::ambiguous(
        None,
        vec![
            ExtractionAlternative {
                value: ProposedDuration::new(ExactDecimal::from_i64(24), DurationUnit::Hours),
                evidence: vec![table_ev(&doc, 1, 1, "Dur", "3d")],
                rationale: Some("8h/day scan".to_string()),
                confidence_bps: Some(6000),
            },
            ExtractionAlternative {
                value: ProposedDuration::new(ExactDecimal::from_i64(30), DurationUnit::Hours),
                evidence: vec![table_ev(&doc, 1, 1, "Dur", "3d")],
                rationale: Some("10h/day scan".to_string()),
                confidence_bps: Some(4000),
            },
        ],
        vec![table_ev(&doc, 1, 1, "Dur", "3d")],
        "Workday hours unstated",
    )
    .with_confidence_bps(9500);

    batch.activities[1].name = ExtractedField::illegible(
        vec![table_ev(&doc, 1, 2, "Name", "[smudged ink]")],
        "Blurred scan region",
    );
    batch.activities[1].budgeted_cost = Some(ExtractedField::explicit(
        ProposedMoney::missing_currency(ExactDecimal::from_i64(8000)),
        vec![table_ev(&doc, 1, 2, "Budget", "8000")],
    ));
    batch.dependencies[0].relationship_type = ExtractedField::conflicting(
        vec![
            ExtractionAlternative {
                value: RelationshipType::Fs,
                evidence: vec![table_ev(&doc, 1, 2, "Table", "FS")],
                rationale: Some("Activity table".to_string()),
                confidence_bps: Some(5000),
            },
            ExtractionAlternative {
                value: RelationshipType::Ss,
                evidence: vec![table_ev(&doc, 3, 2, "Diagram", "SS")],
                rationale: Some("Network arrow".to_string()),
                confidence_bps: Some(5000),
            },
        ],
        vec![table_ev(&doc, 1, 2, "Rel", "FS vs SS")],
        "Table and precedence diagram disagree",
    );
    batch.activities[0].status = ExtractedField::inferred(
        ActivityStatus::NotStarted,
        vec![table_ev(&doc, 1, 1, "Note", "No progress column")],
        "Assumed NotStarted",
    )
    .with_confidence_bps(12_000); // Out of range (> 10000 bps)

    let report = validate_extraction_batch(&batch, &limits);
    assert!(!report.is_valid());
    assert!(report.unresolved_field_count >= 4);
    let codes: Vec<&str> = report.issues.iter().map(|i| i.code.as_str()).collect();
    assert!(codes.contains(&"AMBIGUOUS_FIELD"));
    assert!(codes.contains(&"ILLEGIBLE_FIELD"));
    assert!(codes.contains(&"CONFLICTING_FIELD"));
    assert!(codes.contains(&"UNRESOLVED_INFERRED_FIELD"));
    assert!(codes.contains(&"MISSING_CURRENCY"));
    assert!(codes.contains(&"INVALID_CONFIDENCE_BPS"));
}

#[test]
fn extraction_batch_determinism_security_bounds_and_forged_approval_rejection() {
    let raw_bytes = b"%PDF-1.7 deterministic exam";
    let doc = sample_doc(raw_bytes);
    let limits = ExtractionLimits::default();

    let batch_a = build_explicit_exam_batch(&doc);
    let report = validate_extraction_batch(&batch_a, &limits);
    assert!(report.is_valid(), "Unexpected issues: {:?}", report.issues);
    assert_eq!(report.unresolved_field_count, 0);

    // Determinism across entity orderings and differing extracted_at timestamps.
    let mut batch_b = batch_a.clone();
    batch_b.activities.reverse();
    batch_b.extracted_at = TimestampUtc::from_ymd_hms(2026, 3, 1, 12, 30, 0);
    assert_eq!(
        batch_a.canonical_sha256().unwrap(),
        batch_b.canonical_sha256().unwrap()
    );

    // Modifying an explicit value changes the batch canonical hash.
    let mut batch_c = batch_a.clone();
    batch_c.activities[0].name.value = Some("Altered Activity Name".to_string());
    assert_ne!(
        batch_a.canonical_sha256().unwrap(),
        batch_c.canonical_sha256().unwrap()
    );

    // Forged LLM self-approval key injected into ExtractionBatch JSON is rejected via deny_unknown_fields.
    let valid_json = serde_json::to_string(&batch_a).unwrap();
    let mut raw_obj: serde_json::Value = serde_json::from_str(&valid_json).unwrap();
    raw_obj
        .as_object_mut()
        .unwrap()
        .insert("approved".to_string(), serde_json::json!(true));
    let forged_json = serde_json::to_string(&raw_obj).unwrap();
    assert!(matches!(
        ExtractionBatch::from_json_str(&forged_json, &limits),
        Err(ExtractionError::Json(_))
    ));

    // Overly deep JSON nesting is rejected cleanly prior to deserialization.
    let deep = format!("{{\"a\":{}}}", "[".repeat(40) + &"]".repeat(40));
    assert!(matches!(
        ExtractionBatch::from_json_str(&deep, &limits),
        Err(ExtractionError::JsonDepthExceeded { .. })
    ));

    // Duplicate IDs and dangling references detected without panicking.
    let mut broken = batch_a.clone();
    broken.activities[1].extraction_item_id = broken.activities[0].extraction_item_id.clone();
    broken.dependencies[0].predecessor_activity_item_id.value = Some(item_id("act-does-not-exist"));
    broken.resource_assignments[0].unit_of_measure.value = Some(ResourceUnit::Hours); // Mismatch vs Tonnes
    let broken_report = validate_extraction_batch(&broken, &limits);
    assert!(!broken_report.is_valid());
    let codes: Vec<&str> = broken_report
        .issues
        .iter()
        .map(|i| i.code.as_str())
        .collect();
    assert!(codes.contains(&"DUPLICATE_EXTRACTION_ITEM_ID"));
    assert!(codes.contains(&"UNKNOWN_PREDECESSOR_ACTIVITY"));
    assert!(codes.contains(&"RESOURCE_UNIT_MISMATCH"));
}
