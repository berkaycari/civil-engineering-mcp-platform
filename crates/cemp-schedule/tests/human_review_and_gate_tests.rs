//! Offline tests covering M7.3 kg/tonne validation compatibility, deterministic
//! canonical draft materialization, human review adjudication & audit preservation,
//! cryptographic approval staleness checks, and all 6 export gate states
//! (Sections 3, 15.5–15.8).

use cemp_schedule::{
    apply_human_review_to_batch, calculate_project_costs, calculate_schedule,
    check_schedule_export_eligibility, compute_bytes_sha256, materialize_extraction_draft,
    ActivityStatus, ActivityType, CalendarDate, CalendarException, CalendarExceptionKind,
    CalendarType, CurrencyCode, DurationUnit, EvidenceKind, EvidenceReference, ExactDecimal,
    ExportEligibilityStatus, ExternalCpmReferenceNote, ExtractedActivityDraft,
    ExtractedCalendarDraft, ExtractedCostAccountDraft, ExtractedDependencyDraft, ExtractedField,
    ExtractedProjectDraft, ExtractedResourceAssignmentDraft, ExtractedResourceDraft,
    ExtractionAlternative, ExtractionBatch, ExtractionId, ExtractionItemId, ExtractionLimits,
    ExtractionStatus, FieldReviewAction, FieldReviewDecision, HumanReviewError, HumanReviewId,
    HumanReviewRecord, LagCalendarBasis, MaterializationConfig, MaterializationStatus, ProjectId,
    ProposedDuration, ProposedMoney, RelationshipType, ResourceType, ResourceUnit, ReviewDecision,
    ReviewerId, ReviewerIdentity, ScheduleAuthorityStatus, ScheduleMode, SourceDocumentDescriptor,
    SourceDocumentId, TimeOfDay, TimeZoneId, TimestampUtc, WorkingInterval, WorkingWeek,
    CURRENT_REVIEW_POLICY_VERSION, EXTRACTION_BATCH_SCHEMA_VERSION, HUMAN_REVIEW_SCHEMA_VERSION,
};
use std::collections::BTreeMap;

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
        source_document_id: doc_id("doc-exam-02"),
        document_name: "schedule_table.pdf".to_string(),
        media_type: "application/pdf".to_string(),
        document_sha256: compute_bytes_sha256(bytes),
        bytes_independently_verified: true,
        page_count: Some(3),
        document_revision: Some("r1".to_string()),
        source_system: Some("exam_pdf".to_string()),
        created_at: None,
    }
}

fn ev(doc: &SourceDocumentDescriptor, page: u32, row: u32, excerpt: &str) -> EvidenceReference {
    EvidenceReference {
        source_document_id: doc.source_document_id.clone(),
        source_document_sha256: doc.document_sha256.clone(),
        pdf_page: Some(page),
        table_id: Some("tbl-main".to_string()),
        row_index: Some(row),
        column_id: Some("val".to_string()),
        column_label: Some("Value".to_string()),
        text_excerpt: Some(excerpt.to_string()),
        bounding_region: None,
        evidence_kind: EvidenceKind::TableCell,
    }
}

fn build_ready_batch_with_kg_vs_tonnes(doc: &SourceDocumentDescriptor) -> ExtractionBatch {
    let ww = WorkingWeek::five_day_mon_fri(vec![WorkingInterval::new(
        TimeOfDay::hm(8, 0).expect("08:00"),
        TimeOfDay::hm(17, 0).expect("17:00"),
    )]);

    let cal_item = item_id("cal-std");
    let ca_item = item_id("ca-steel");
    let res_item = item_id("res-steel");
    let act_a = item_id("act-a");
    let act_b = item_id("act-b");
    let dep_ab = item_id("dep-ab");
    let asn_a = item_id("asn-steel");

    ExtractionBatch {
        schema_version: EXTRACTION_BATCH_SCHEMA_VERSION.to_string(),
        extraction_id: ExtractionId::new("ext-gate-01").expect("valid extraction id"),
        extractor_name: "llm-extractor".to_string(),
        extractor_version: Some("1.0".to_string()),
        extracted_at: TimestampUtc::from_ymd_hms(2026, 3, 1, 9, 0, 0),
        source_documents: vec![doc.clone()],
        project: Some(ExtractedProjectDraft {
            extraction_item_id: item_id("proj-gate"),
            proposed_project_id: None,
            project_code: ExtractedField::explicit(
                "EX-202".to_string(),
                vec![ev(doc, 1, 1, "EX-202")],
            ),
            name: ExtractedField::explicit(
                "Concrete & Rebar Span".to_string(),
                vec![ev(doc, 1, 1, "Concrete & Rebar Span")],
            ),
            description: None,
            project_start: Some(ExtractedField::explicit(
                cemp_schedule::ScheduleDateTime::DateOnly(
                    CalendarDate::from_ymd(2026, 3, 2).expect("valid date"),
                ),
                vec![ev(doc, 1, 1, "2026-03-02")],
            )),
            planned_project_finish: None,
            data_date: None,
            default_calendar_item_id: Some(ExtractedField::explicit(
                cal_item.clone(),
                vec![ev(doc, 1, 1, "5d")],
            )),
            base_currency: ExtractedField::explicit(usd(), vec![ev(doc, 1, 1, "USD")]),
            time_zone: Some(ExtractedField::explicit(
                TimeZoneId::new("UTC").expect("UTC"),
                vec![ev(doc, 1, 1, "UTC")],
            )),
            schedule_mode: ExtractedField::explicit(
                ScheduleMode::ForwardFromStart,
                vec![ev(doc, 1, 1, "Forward")],
            ),
            exchange_rates: vec![],
            adapter_extensions: BTreeMap::new(),
        }),
        wbs_elements: vec![],
        calendars: vec![ExtractedCalendarDraft {
            extraction_item_id: cal_item.clone(),
            proposed_calendar_id: None,
            name: ExtractedField::explicit("5-Day".to_string(), vec![ev(doc, 1, 2, "5-Day")]),
            calendar_type: ExtractedField::explicit(
                CalendarType::Project,
                vec![ev(doc, 1, 2, "Project")],
            ),
            time_zone: ExtractedField::explicit(
                TimeZoneId::new("UTC").expect("UTC"),
                vec![ev(doc, 1, 2, "UTC")],
            ),
            default_working_week: ExtractedField::explicit(ww, vec![ev(doc, 1, 2, "08-17")]),
            holidays: vec![],
            exceptions: vec![],
            adapter_extensions: BTreeMap::new(),
        }],
        cost_accounts: vec![ExtractedCostAccountDraft {
            extraction_item_id: ca_item.clone(),
            proposed_cost_account_id: None,
            account_code: ExtractedField::explicit(
                "CA-01".to_string(),
                vec![ev(doc, 2, 1, "CA-01")],
            ),
            name: ExtractedField::explicit(
                "Structural".to_string(),
                vec![ev(doc, 2, 1, "Structural")],
            ),
            parent_cost_account_item_id: None,
            description: None,
            adapter_extensions: BTreeMap::new(),
        }],
        resources: vec![ExtractedResourceDraft {
            extraction_item_id: res_item.clone(),
            proposed_resource_id: None,
            resource_code: ExtractedField::explicit(
                "ST-01".to_string(),
                vec![ev(doc, 2, 1, "ST-01")],
            ),
            name: ExtractedField::explicit(
                "Structural Rebar".to_string(),
                vec![ev(doc, 2, 1, "Rebar")],
            ),
            resource_type: ExtractedField::explicit(
                ResourceType::Material,
                vec![ev(doc, 2, 1, "Material")],
            ),
            unit_of_measure: ExtractedField::explicit(
                ResourceUnit::Tonnes,
                vec![ev(doc, 2, 1, "Tonnes")],
            ),
            default_cost_per_unit: Some(ExtractedField::explicit(
                ProposedMoney::known(ExactDecimal::from_i64(900), usd()),
                vec![ev(doc, 2, 1, "900 USD/t")],
            )),
            calendar_item_id: None,
            cost_account_item_id: Some(ExtractedField::explicit(
                ca_item.clone(),
                vec![ev(doc, 2, 1, "CA-01")],
            )),
            adapter_extensions: BTreeMap::new(),
        }],
        activities: vec![
            ExtractedActivityDraft {
                extraction_item_id: act_a.clone(),
                proposed_activity_id: None,
                activity_code: ExtractedField::explicit(
                    "A100".to_string(),
                    vec![ev(doc, 1, 3, "A100")],
                ),
                name: ExtractedField::explicit(
                    "Fix Rebar".to_string(),
                    vec![ev(doc, 1, 3, "Fix Rebar")],
                ),
                description: None,
                wbs_item_id: None,
                activity_type: ExtractedField::explicit(
                    ActivityType::TaskDependent,
                    vec![ev(doc, 1, 3, "Task")],
                ),
                original_duration: ExtractedField::explicit(
                    ProposedDuration::new(ExactDecimal::from_i64(18), DurationUnit::Hours),
                    vec![ev(doc, 1, 3, "18h")],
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
                    vec![ev(doc, 1, 3, "5-Day")],
                )),
                cost_account_item_id: Some(ExtractedField::explicit(
                    ca_item.clone(),
                    vec![ev(doc, 1, 3, "CA-01")],
                )),
                budgeted_cost: None,
                actual_cost: None,
                remaining_cost: None,
                status: ExtractedField::explicit(
                    ActivityStatus::NotStarted,
                    vec![ev(doc, 1, 3, "NotStarted")],
                ),
                external_cpm_notes: vec![ExternalCpmReferenceNote {
                    activity_code: Some("A100".to_string()),
                    metric_name: "PDF_Early_Finish".to_string(),
                    reported_text: "Day 2 (must stay advisory only)".to_string(),
                    evidence: vec![ev(doc, 3, 1, "Day 2")],
                }],
                adapter_extensions: BTreeMap::new(),
            },
            ExtractedActivityDraft {
                extraction_item_id: act_b.clone(),
                proposed_activity_id: None,
                activity_code: ExtractedField::explicit(
                    "A200".to_string(),
                    vec![ev(doc, 1, 4, "A200")],
                ),
                name: ExtractedField::explicit(
                    "Cast Slab".to_string(),
                    vec![ev(doc, 1, 4, "Cast Slab")],
                ),
                description: None,
                wbs_item_id: None,
                activity_type: ExtractedField::explicit(
                    ActivityType::TaskDependent,
                    vec![ev(doc, 1, 4, "Task")],
                ),
                original_duration: ExtractedField::explicit(
                    ProposedDuration::new(ExactDecimal::from_i64(9), DurationUnit::Hours),
                    vec![ev(doc, 1, 4, "9h")],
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
                    vec![ev(doc, 1, 4, "5-Day")],
                )),
                cost_account_item_id: Some(ExtractedField::explicit(
                    ca_item.clone(),
                    vec![ev(doc, 1, 4, "CA-01")],
                )),
                budgeted_cost: Some(ExtractedField::explicit(
                    ProposedMoney::known(ExactDecimal::from_i64(1000), usd()),
                    vec![ev(doc, 1, 4, "1000 USD")],
                )),
                actual_cost: None,
                remaining_cost: None,
                status: ExtractedField::explicit(
                    ActivityStatus::NotStarted,
                    vec![ev(doc, 1, 4, "NotStarted")],
                ),
                external_cpm_notes: vec![],
                adapter_extensions: BTreeMap::new(),
            },
        ],
        dependencies: vec![ExtractedDependencyDraft {
            extraction_item_id: dep_ab,
            proposed_dependency_id: None,
            predecessor_activity_item_id: ExtractedField::explicit(
                act_a.clone(),
                vec![ev(doc, 1, 4, "A100")],
            ),
            successor_activity_item_id: ExtractedField::explicit(
                act_b,
                vec![ev(doc, 1, 4, "A200")],
            ),
            relationship_type: ExtractedField::explicit(
                RelationshipType::Fs,
                vec![ev(doc, 1, 4, "FS")],
            ),
            lag: ExtractedField::explicit(
                ProposedDuration::new(ExactDecimal::ZERO, DurationUnit::Hours),
                vec![ev(doc, 1, 4, "0")],
            ),
            lag_calendar_basis: ExtractedField::explicit(
                LagCalendarBasis::PredecessorCalendar,
                vec![ev(doc, 1, 4, "Pred")],
            ),
            lag_explicit_calendar_item_id: None,
            adapter_extensions: BTreeMap::new(),
        }],
        resource_assignments: vec![ExtractedResourceAssignmentDraft {
            extraction_item_id: asn_a,
            proposed_assignment_id: None,
            activity_item_id: ExtractedField::explicit(act_a, vec![ev(doc, 2, 1, "A100")]),
            resource_item_id: ExtractedField::explicit(res_item, vec![ev(doc, 2, 1, "ST-01")]),
            cost_account_item_id: Some(ExtractedField::explicit(
                ca_item,
                vec![ev(doc, 2, 1, "CA-01")],
            )),
            planned_quantity: ExtractedField::explicit(
                ExactDecimal::from_i64(2500),
                vec![ev(doc, 2, 1, "2500")],
            ),
            unit_of_measure: ExtractedField::explicit(
                ResourceUnit::Kilograms,
                vec![ev(doc, 2, 1, "kg")],
            ),
            unit_cost_override: None,
            actual_quantity: None,
            remaining_quantity: None,
            planned_cost: None,
            actual_cost: None,
            remaining_cost: None,
            adapter_extensions: BTreeMap::new(),
        }],
        constraints: vec![],
        external_cpm_notes: vec![],
        extractor_diagnostics: vec![],
    }
}

fn make_review(
    doc: &SourceDocumentDescriptor,
    batch: &ExtractionBatch,
    project_id: ProjectId,
    model_sha: String,
    decision: ReviewDecision,
    rationale: Option<&str>,
    field_decisions: Vec<FieldReviewDecision>,
) -> HumanReviewRecord {
    let mut doc_map = BTreeMap::new();
    doc_map.insert(doc.source_document_id.clone(), doc.document_sha256.clone());
    HumanReviewRecord {
        schema_version: HUMAN_REVIEW_SCHEMA_VERSION.to_string(),
        review_id: HumanReviewId::new("rev-001").expect("valid review id"),
        reviewer: ReviewerIdentity {
            reviewer_id: ReviewerId::new("eng-berkay").expect("valid reviewer"),
            display_name: "Berkay Engineer".to_string(),
            role: Some("Lead Planning Engineer".to_string()),
        },
        decision,
        reviewed_at: TimestampUtc::from_ymd_hms(2026, 3, 1, 14, 0, 0).expect("ts"),
        decision_rationale: rationale.map(|s| s.to_string()),
        review_policy_version: CURRENT_REVIEW_POLICY_VERSION.to_string(),
        bound_source_document_hashes: doc_map,
        bound_extraction_batch_sha256: batch.canonical_sha256().expect("batch hash"),
        bound_reviewed_model_sha256: model_sha,
        bound_project_id: project_id,
        bound_schedule_revision: 1,
        field_decisions,
    }
}

#[test]
fn compatibility_repair_kg_to_tonnes_passes_strict_validation_and_m72_m73_engines() {
    let raw_bytes = b"%PDF-1.7 kg-tonne schedule";
    let doc = sample_doc(raw_bytes);
    let batch = build_ready_batch_with_kg_vs_tonnes(&doc);
    let project_id = ProjectId::new("PRJ-KG-TONNE").expect("valid project id");
    let config = MaterializationConfig {
        project_id: project_id.clone(),
        revision_number: 1,
        model_version: Some("v1".to_string()),
        limits: ExtractionLimits::default(),
    };

    let mat = materialize_extraction_draft(&batch, None, &config);
    assert_eq!(mat.status, MaterializationStatus::MaterializedValid);
    let mut model = mat.model.expect("materialized model");

    // 1. Extraction NEVER populates calculation_results.
    assert!(model.calculation_results.is_none());
    assert_eq!(
        model.authority_status,
        ScheduleAuthorityStatus::ModelSchemaValidated
    );

    // 2. Provenance & advisory external CPM notes retained without polluting calculations.
    let prov = model.activities[0]
        .source_provenance
        .as_ref()
        .expect("activity provenance");
    assert_eq!(
        prov.source_document_sha256.as_deref(),
        Some(doc.document_sha256.as_str())
    );
    assert!(!prov.field_provenance.is_empty());
    assert_eq!(prov.external_reference_notes.len(), 1);

    // 3. M7.3 compatibility repair: Kilograms assignment against Tonnes resource passes validate_strict!
    assert!(model.validate_strict().is_ok());

    // 4. End-to-end M7.2 CPM + M7.3 Cost calculation works cleanly:
    // A100: 2500 kg * 900 USD/t * 0.001 = 2250 USD; A200: 1000 USD -> Total = 3250 USD.
    let cpm = calculate_schedule(&model).expect("M7.2 CPM succeeds");
    model.calculation_results = Some(cpm.result);
    let cost_out = calculate_project_costs(&model).expect("M7.3 cost succeeds");
    assert_eq!(
        cost_out
            .result
            .aggregation
            .project_totals
            .planned
            .known_totals_by_currency
            .get(&usd())
            .copied(),
        Some(ExactDecimal::from_i64(3250))
    );

    // Incompatible unit still fails validate_strict cleanly.
    let mut incompatible = model.clone();
    incompatible.resource_assignments[0].unit_of_measure = ResourceUnit::Hours;
    let err = incompatible.validate_strict().unwrap_err();
    let report = incompatible.validate();
    assert!(report
        .issues
        .iter()
        .any(|i| i.code == "RESOURCE_UNIT_MISMATCH"));
    assert!(!err.to_string().is_empty());
}

#[test]
fn incomplete_or_cyclic_extraction_cannot_materialize_and_never_invents_defaults() {
    let raw_bytes = b"%PDF-1.7 invalid exam";
    let doc = sample_doc(raw_bytes);
    let limits = ExtractionLimits::default();
    let project_id = ProjectId::new("PRJ-BLOCKED").expect("valid project id");
    let config = MaterializationConfig {
        project_id,
        revision_number: 1,
        model_version: None,
        limits: limits.clone(),
    };

    // Missing/illegible required duration must block materialization (no fabricated 0s/days).
    let mut incomplete = build_ready_batch_with_kg_vs_tonnes(&doc);
    incomplete.activities[0].original_duration =
        ExtractedField::missing("Duration column omitted on PDF page 1");
    let mat_incomplete = materialize_extraction_draft(&incomplete, None, &config);
    assert_eq!(
        mat_incomplete.status,
        MaterializationStatus::BlockedUnresolvedExtraction
    );
    assert!(mat_incomplete.model.is_none());

    // Cyclic dependencies parse as an extraction batch but fail canonical validate_strict.
    let mut cyclic = build_ready_batch_with_kg_vs_tonnes(&doc);
    cyclic.dependencies.push(ExtractedDependencyDraft {
        extraction_item_id: item_id("dep-cycle"),
        proposed_dependency_id: None,
        predecessor_activity_item_id: ExtractedField::explicit(
            item_id("act-b"),
            vec![ev(&doc, 1, 4, "A200")],
        ),
        successor_activity_item_id: ExtractedField::explicit(
            item_id("act-a"),
            vec![ev(&doc, 1, 4, "A100")],
        ),
        relationship_type: ExtractedField::explicit(
            RelationshipType::Fs,
            vec![ev(&doc, 1, 4, "FS")],
        ),
        lag: ExtractedField::explicit(
            ProposedDuration::new(ExactDecimal::ZERO, DurationUnit::Hours),
            vec![ev(&doc, 1, 4, "0")],
        ),
        lag_calendar_basis: ExtractedField::explicit(
            LagCalendarBasis::PredecessorCalendar,
            vec![ev(&doc, 1, 4, "Pred")],
        ),
        lag_explicit_calendar_item_id: None,
        adapter_extensions: BTreeMap::new(),
    });
    let mat_cyclic = materialize_extraction_draft(&cyclic, None, &config);
    assert_eq!(
        mat_cyclic.status,
        MaterializationStatus::BlockedInvalidScheduleModel
    );
    let cyclic_model = mat_cyclic
        .model
        .expect("invalid model retained for inspection");
    let gate = check_schedule_export_eligibility(&cyclic_model, Some(&cyclic), None, &limits);
    assert_eq!(
        gate.status,
        ExportEligibilityStatus::BlockedInvalidScheduleModel
    );
    assert!(!gate.is_eligible);
}

#[test]
fn human_review_resolution_preserves_original_proposals_and_enforces_rationales() {
    let raw_bytes = b"%PDF-1.7 ambiguous exam";
    let doc = sample_doc(raw_bytes);
    let limits = ExtractionLimits::default();
    let project_id = ProjectId::new("PRJ-REVIEW").expect("valid project id");

    let mut batch = build_ready_batch_with_kg_vs_tonnes(&doc);
    batch.activities[0].original_duration = ExtractedField::ambiguous(
        Some(ProposedDuration::new(
            ExactDecimal::from_i64(18),
            DurationUnit::Hours,
        )),
        vec![
            ExtractionAlternative {
                value: ProposedDuration::new(ExactDecimal::from_i64(18), DurationUnit::Hours),
                evidence: vec![ev(&doc, 1, 3, "2d @ 9h")],
                rationale: Some("Standard 9h shift".to_string()),
                confidence_bps: Some(7000),
            },
            ExtractionAlternative {
                value: ProposedDuration::new(ExactDecimal::from_i64(24), DurationUnit::Hours),
                evidence: vec![ev(&doc, 1, 3, "3d @ 8h")],
                rationale: Some("8h calendar note".to_string()),
                confidence_bps: Some(3000),
            },
        ],
        vec![ev(&doc, 1, 3, "18h / 24h")],
        "Duration ambiguity in table footnote",
    );
    batch.activities[1].budgeted_cost = Some(ExtractedField::conflicting(
        vec![
            ExtractionAlternative {
                value: ProposedMoney::known(ExactDecimal::from_i64(1000), usd()),
                evidence: vec![ev(&doc, 1, 4, "1000 USD")],
                rationale: Some("Page 1 summary".to_string()),
                confidence_bps: Some(5000),
            },
            ExtractionAlternative {
                value: ProposedMoney::known(ExactDecimal::from_i64(1200), usd()),
                evidence: vec![ev(&doc, 2, 4, "1200 USD")],
                rationale: Some("Page 2 breakdown".to_string()),
                confidence_bps: Some(5000),
            },
        ],
        vec![ev(&doc, 1, 4, "1000 vs 1200")],
        "Summary and appendix disagree",
    ));

    // Step A: Modifying/resolving conflict without rationale fails.
    let bad_rev = make_review(
        &doc,
        &batch,
        project_id.clone(),
        "0".repeat(64),
        ReviewDecision::ResolvedWithModification,
        Some("Resolved conflict"),
        vec![FieldReviewDecision {
            extraction_item_id: item_id("act-b"),
            field_path: "budgeted_cost".to_string(),
            action: FieldReviewAction::SelectAlternative {
                alternative_index: 1,
            },
            rationale: None, // Missing required conflict adjudication rationale
            reviewed_at: TimestampUtc::from_ymd_hms(2026, 3, 1, 14, 0, 1).expect("ts"),
            evidence_note: None,
        }],
    );
    assert!(matches!(
        apply_human_review_to_batch(&batch, &bad_rev, &limits),
        Err(HumanReviewError::MissingDecisionRationale(_))
    ));

    // Out-of-bounds alternative index fails.
    let mut bad_idx = bad_rev.clone();
    bad_idx.field_decisions[0].rationale = Some("Picked page 2 appendix".to_string());
    bad_idx.field_decisions[0].action = FieldReviewAction::SelectAlternative {
        alternative_index: 99,
    };
    assert!(matches!(
        apply_human_review_to_batch(&batch, &bad_idx, &limits),
        Err(HumanReviewError::InvalidAlternativeIndex { index: 99, .. })
    ));

    // Step B: Valid human resolution overriding duration (to 27h) + adjudicating conflicting cost.
    let good_resolution = make_review(
        &doc,
        &batch,
        project_id.clone(),
        "0".repeat(64),
        ReviewDecision::ResolvedWithModification,
        Some("Verified rebar duration and page 2 cost appendix with site lead"),
        vec![
            FieldReviewDecision {
                extraction_item_id: item_id("act-a"),
                field_path: "original_duration".to_string(),
                action: FieldReviewAction::OverrideValue {
                    replacement_value: serde_json::to_value(ProposedDuration::new(
                        ExactDecimal::from_i64(27),
                        DurationUnit::Hours,
                    ))
                    .expect("serialize ProposedDuration"),
                },
                rationale: Some("Confirmed 3 shifts of 9 hours".to_string()),
                reviewed_at: TimestampUtc::from_ymd_hms(2026, 3, 1, 14, 0, 2).expect("ts"),
                evidence_note: None,
            },
            FieldReviewDecision {
                extraction_item_id: item_id("act-b"),
                field_path: "budgeted_cost".to_string(),
                action: FieldReviewAction::SelectAlternative {
                    alternative_index: 1,
                },
                rationale: Some("Page 2 breakdown reflects updated ready-mix quote".to_string()),
                reviewed_at: TimestampUtc::from_ymd_hms(2026, 3, 1, 14, 0, 3).expect("ts"),
                evidence_note: None,
            },
        ],
    );

    let applied = apply_human_review_to_batch(&batch, &good_resolution, &limits)
        .expect("human review applied non-destructively");
    assert_eq!(applied.applied_changes.len(), 2);
    // Original batch stayed Ambiguous/Conflicting (non-destructive).
    assert_eq!(
        batch.activities[0].original_duration.status,
        ExtractionStatus::Ambiguous
    );
    assert_eq!(
        batch.activities[1].budgeted_cost.as_ref().unwrap().status,
        ExtractionStatus::Conflicting
    );

    // Resolved batch keeps original alternatives/evidence while promoting status to ResolvedByHuman.
    let res_dur = &applied.resolved_batch.activities[0].original_duration;
    assert_eq!(res_dur.status, ExtractionStatus::ResolvedByHuman);
    assert_eq!(
        res_dur
            .value
            .as_ref()
            .unwrap()
            .to_schedule_duration()
            .unwrap()
            .ticks(),
        27 * 3_600
    );
    assert_eq!(res_dur.alternatives.len(), 2);
    assert!(!res_dur.evidence.is_empty());

    // Materialize resolved batch and bind final review to the exact reviewed model SHA-256.
    let config = MaterializationConfig {
        project_id: project_id.clone(),
        revision_number: 1,
        model_version: None,
        limits: limits.clone(),
    };
    let mat = materialize_extraction_draft(&applied.resolved_batch, None, &config);
    assert_eq!(mat.status, MaterializationStatus::MaterializedValid);
    let mut model = mat.model.expect("materialized model");
    model.authority_status = ScheduleAuthorityStatus::HumanReviewed;
    let final_sha = model.canonical_sha256().expect("sha256");
    model.revision.model_sha256 = Some(final_sha.clone());

    let final_review = make_review(
        &doc,
        &applied.resolved_batch,
        project_id,
        final_sha,
        ReviewDecision::Approved,
        Some("Approved after resolution"),
        vec![],
    );

    let gate = check_schedule_export_eligibility(
        &model,
        Some(&applied.resolved_batch),
        Some(&final_review),
        &limits,
    );
    assert_eq!(gate.status, ExportEligibilityStatus::EligibleForExport);
    assert!(gate.is_eligible);
}

#[test]
fn export_eligibility_gate_detects_all_six_states_and_staleness_on_any_model_edit() {
    let raw_bytes = b"%PDF-1.7 approval binding gate";
    let doc = sample_doc(raw_bytes);
    let limits = ExtractionLimits::default();
    let batch = build_ready_batch_with_kg_vs_tonnes(&doc);
    let project_id = ProjectId::new("PRJ-GATE-01").expect("valid project id");
    let config = MaterializationConfig {
        project_id: project_id.clone(),
        revision_number: 1,
        model_version: None,
        limits: limits.clone(),
    };

    let mat = materialize_extraction_draft(&batch, None, &config);
    let mut model = mat.model.expect("valid model");
    model.authority_status = ScheduleAuthorityStatus::HumanReviewed;
    let model_sha = model.canonical_sha256().expect("sha256");
    model.revision.model_sha256 = Some(model_sha.clone());

    let valid_review = make_review(
        &doc,
        &batch,
        project_id.clone(),
        model_sha,
        ReviewDecision::Approved,
        Some("Reviewed and signed off"),
        vec![],
    );

    // 1. EligibleForExport
    let ok_gate =
        check_schedule_export_eligibility(&model, Some(&batch), Some(&valid_review), &limits);
    assert_eq!(ok_gate.status, ExportEligibilityStatus::EligibleForExport);
    assert!(ok_gate.is_eligible);

    // 2. BlockedMissingReview (no review, or Rejected decision)
    let missing_gate = check_schedule_export_eligibility(&model, Some(&batch), None, &limits);
    assert_eq!(
        missing_gate.status,
        ExportEligibilityStatus::BlockedMissingReview
    );
    let mut rejected = valid_review.clone();
    rejected.decision = ReviewDecision::Rejected;
    let rejected_gate =
        check_schedule_export_eligibility(&model, Some(&batch), Some(&rejected), &limits);
    assert_eq!(
        rejected_gate.status,
        ExportEligibilityStatus::BlockedMissingReview
    );

    // 3. BlockedUnresolvedExtraction
    let mut unresolved_batch = batch.clone();
    unresolved_batch.activities[0].name.status = ExtractionStatus::Inferred;
    let unresolved_gate = check_schedule_export_eligibility(
        &model,
        Some(&unresolved_batch),
        Some(&valid_review),
        &limits,
    );
    assert_eq!(
        unresolved_gate.status,
        ExportEligibilityStatus::BlockedUnresolvedExtraction
    );

    // 4. BlockedProvenanceMismatch (tampered document SHA between model/review/batch)
    let mut tampered_model = model.clone();
    tampered_model.activities[0]
        .source_provenance
        .as_mut()
        .unwrap()
        .source_document_sha256 = Some("f".repeat(64));
    let prov_gate = check_schedule_export_eligibility(
        &tampered_model,
        Some(&batch),
        Some(&valid_review),
        &limits,
    );
    assert_eq!(
        prov_gate.status,
        ExportEligibilityStatus::BlockedProvenanceMismatch
    );

    // 5. BlockedInvalidScheduleModel (self-dependency on model)
    let mut invalid_model = model.clone();
    invalid_model.dependencies[0].successor_activity_id = invalid_model.dependencies[0]
        .predecessor_activity_id
        .clone();
    let invalid_gate = check_schedule_export_eligibility(
        &invalid_model,
        Some(&batch),
        Some(&valid_review),
        &limits,
    );
    assert_eq!(
        invalid_gate.status,
        ExportEligibilityStatus::BlockedInvalidScheduleModel
    );

    // 6. BlockedStaleApproval upon EVERY post-approval edit:
    // (a) activity duration changed
    let mut edit_dur = model.clone();
    edit_dur.activities[0].original_duration =
        cemp_schedule::ScheduleDuration::from_hours(36).unwrap();
    assert_eq!(
        check_schedule_export_eligibility(&edit_dur, Some(&batch), Some(&valid_review), &limits)
            .status,
        ExportEligibilityStatus::BlockedStaleApproval
    );

    // (b) dependency lag changed
    let mut edit_lag = model.clone();
    edit_lag.dependencies[0].lag = cemp_schedule::SignedDuration::from_hours(8).unwrap();
    assert_eq!(
        check_schedule_export_eligibility(&edit_lag, Some(&batch), Some(&valid_review), &limits)
            .status,
        ExportEligibilityStatus::BlockedStaleApproval
    );

    // (c) activity budget changed
    let mut edit_budget = model.clone();
    edit_budget.activities[1].budgeted_cost = cemp_schedule::CostAmount::known(
        cemp_schedule::Money::new(ExactDecimal::from_i64(2500), usd()),
    );
    assert_eq!(
        check_schedule_export_eligibility(&edit_budget, Some(&batch), Some(&valid_review), &limits)
            .status,
        ExportEligibilityStatus::BlockedStaleApproval
    );

    // (d) calendar exception added
    let mut edit_cal = model.clone();
    edit_cal.calendars[0].exceptions.push(CalendarException {
        start_date: CalendarDate::from_ymd(2026, 3, 4).unwrap(),
        end_date: CalendarDate::from_ymd(2026, 3, 4).unwrap(),
        kind: CalendarExceptionKind::NonWorking,
        intervals: vec![],
        reason: Some("Site shutdown".to_string()),
    });
    assert_eq!(
        check_schedule_export_eligibility(&edit_cal, Some(&batch), Some(&valid_review), &limits)
            .status,
        ExportEligibilityStatus::BlockedStaleApproval
    );

    // (e) revision bumped without new review
    let mut edit_rev = model.clone();
    edit_rev.revision.schedule_revision = 2;
    assert_eq!(
        check_schedule_export_eligibility(&edit_rev, Some(&batch), Some(&valid_review), &limits)
            .status,
        ExportEligibilityStatus::BlockedStaleApproval
    );

    // (f) wrong project_id bound in review
    let mut wrong_proj_review = valid_review.clone();
    wrong_proj_review.bound_project_id = ProjectId::new("PRJ-OTHER").unwrap();
    assert_eq!(
        check_schedule_export_eligibility(&model, Some(&batch), Some(&wrong_proj_review), &limits)
            .status,
        ExportEligibilityStatus::BlockedStaleApproval
    );

    // Determinism check on HumanReviewRecord SHA-256 and JSON depth limit enforcement.
    assert_eq!(
        valid_review.canonical_sha256().unwrap(),
        valid_review.canonical_sha256().unwrap()
    );
    let deep_review = format!("{{\"nested\":{}}}", "[".repeat(40) + &"]".repeat(40));
    assert!(matches!(
        HumanReviewRecord::from_json_str(&deep_review, &limits),
        Err(HumanReviewError::JsonDepthExceeded { .. })
    ));
}
