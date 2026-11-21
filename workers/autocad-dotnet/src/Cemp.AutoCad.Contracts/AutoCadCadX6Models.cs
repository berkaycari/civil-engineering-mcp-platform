using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadQaCoverageLaneDto
{
    [JsonPropertyName("lane")]
    public string Lane { get; set; } = string.Empty;

    [JsonPropertyName("status")]
    public string Status { get; set; } = string.Empty;

    [JsonPropertyName("inspected_count")]
    public int InspectedCount { get; set; }

    [JsonPropertyName("issue_count")]
    public int IssueCount { get; set; }

    [JsonPropertyName("reason")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Reason { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadQaPreflightIssueDto
{
    [JsonPropertyName("lane")]
    public string Lane { get; set; } = string.Empty;

    [JsonPropertyName("severity")]
    public string Severity { get; set; } = string.Empty;

    [JsonPropertyName("code")]
    public string Code { get; set; } = string.Empty;

    [JsonPropertyName("handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Handle { get; set; }

    [JsonPropertyName("layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Layer { get; set; }

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadPreflightReportDto
{
    [JsonPropertyName("insunits_raw")]
    public string InsunitsRaw { get; set; } = string.Empty;

    [JsonPropertyName("total_modelspace_entities")]
    public int TotalModelspaceEntities { get; set; }

    [JsonPropertyName("total_paperspace_entities")]
    public int TotalPaperspaceEntities { get; set; }

    [JsonPropertyName("block_definition_count")]
    public int BlockDefinitionCount { get; set; }

    [JsonPropertyName("unresolved_xref_count")]
    public int UnresolvedXrefCount { get; set; }

    [JsonPropertyName("cyclic_block_count")]
    public int CyclicBlockCount { get; set; }

    [JsonPropertyName("unsupported_blocking_count")]
    public int UnsupportedBlockingCount { get; set; }

    [JsonPropertyName("proxy_or_raw_preserved_count")]
    public int ProxyOrRawPreservedCount { get; set; }

    [JsonPropertyName("unlocked_viewport_count")]
    public int UnlockedViewportCount { get; set; }

    [JsonPropertyName("empty_viewport_count")]
    public int EmptyViewportCount { get; set; }

    [JsonPropertyName("spatial_outlier_count")]
    public int SpatialOutlierCount { get; set; }

    [JsonPropertyName("missing_titleblock_tags")]
    public List<string> MissingTitleblockTags { get; set; } = [];

    [JsonPropertyName("qa_coverage")]
    public List<AutoCadQaCoverageLaneDto> QaCoverage { get; set; } = [];

    [JsonPropertyName("issues")]
    public List<AutoCadQaPreflightIssueDto> Issues { get; set; } = [];

    [JsonPropertyName("is_ready")]
    public bool IsReady { get; set; }

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadByLayerViolationDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = string.Empty;

    [JsonPropertyName("rule")]
    public string Rule { get; set; } = string.Empty;

    [JsonPropertyName("actual_value")]
    public string ActualValue { get; set; } = string.Empty;

    [JsonPropertyName("expected_value")]
    public string ExpectedValue { get; set; } = string.Empty;

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadStandardsAuditReportDto
{
    [JsonPropertyName("checked_layer_count")]
    public int CheckedLayerCount { get; set; }

    [JsonPropertyName("checked_entity_count")]
    public int CheckedEntityCount { get; set; }

    [JsonPropertyName("noncompliant_layer_names")]
    public List<string> NoncompliantLayerNames { get; set; } = [];

    [JsonPropertyName("layer_zero_geometry_handles")]
    public List<string> LayerZeroGeometryHandles { get; set; } = [];

    [JsonPropertyName("defpoints_violation_handles")]
    public List<string> DefpointsViolationHandles { get; set; } = [];

    [JsonPropertyName("bylayer_color_violation_count")]
    public int BylayerColorViolationCount { get; set; }

    [JsonPropertyName("bylayer_linetype_violation_count")]
    public int BylayerLinetypeViolationCount { get; set; }

    [JsonPropertyName("bylayer_lineweight_violation_count")]
    public int BylayerLineweightViolationCount { get; set; }

    [JsonPropertyName("text_style_or_height_violation_count")]
    public int TextStyleOrHeightViolationCount { get; set; }

    [JsonPropertyName("dim_style_violation_count")]
    public int DimStyleViolationCount { get; set; }

    [JsonPropertyName("violations")]
    public List<AutoCadByLayerViolationDto> Violations { get; set; } = [];

    [JsonPropertyName("qa_coverage")]
    public List<AutoCadQaCoverageLaneDto> QaCoverage { get; set; } = [];

    [JsonPropertyName("is_clean")]
    public bool IsClean { get; set; }

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDimensionTruthFindingDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = string.Empty;

    [JsonPropertyName("dimension_style")]
    public string DimensionStyle { get; set; } = string.Empty;

    [JsonPropertyName("subtype")]
    public string Subtype { get; set; } = string.Empty;

    [JsonPropertyName("measurement_unit")]
    public string MeasurementUnit { get; set; } = string.Empty;

    [JsonPropertyName("actual_measurement")]
    public double ActualMeasurement { get; set; }

    [JsonPropertyName("computed_measurement")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ComputedMeasurement { get; set; }

    [JsonPropertyName("effective_dimlfac")]
    public double EffectiveDimlfac { get; set; }

    [JsonPropertyName("override_text")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OverrideText { get; set; }

    [JsonPropertyName("parsed_override_number")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ParsedOverrideNumber { get; set; }

    [JsonPropertyName("issues")]
    public List<string> Issues { get; set; } = [];

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDimensionTruthAuditReportDto
{
    [JsonPropertyName("expected_dimlfac")]
    public double ExpectedDimlfac { get; set; }

    [JsonPropertyName("total_dimensions_checked")]
    public int TotalDimensionsChecked { get; set; }

    [JsonPropertyName("stale_block_count")]
    public int StaleBlockCount { get; set; }

    [JsonPropertyName("dimlfac_tampered_count")]
    public int DimlfacTamperedCount { get; set; }

    [JsonPropertyName("overridden_text_count")]
    public int OverriddenTextCount { get; set; }

    [JsonPropertyName("numeric_disagreement_count")]
    public int NumericDisagreementCount { get; set; }

    [JsonPropertyName("findings")]
    public List<AutoCadDimensionTruthFindingDto> Findings { get; set; } = [];

    [JsonPropertyName("is_clean")]
    public bool IsClean { get; set; }

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTextDiffEntryDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("before_text")]
    public string BeforeText { get; set; } = string.Empty;

    [JsonPropertyName("after_text")]
    public string AfterText { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDimensionDeltaDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("measurement_unit")]
    public string MeasurementUnit { get; set; } = string.Empty;

    [JsonPropertyName("before_measurement")]
    public double BeforeMeasurement { get; set; }

    [JsonPropertyName("after_measurement")]
    public double AfterMeasurement { get; set; }

    [JsonPropertyName("delta")]
    public double Delta { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadEntityRevisionDiffDto
{
    [JsonPropertyName("status")]
    public string Status { get; set; } = string.Empty;

    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("matched_target_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? MatchedTargetHandle { get; set; }

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("before_layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? BeforeLayer { get; set; }

    [JsonPropertyName("after_layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AfterLayer { get; set; }

    [JsonPropertyName("changed_fields")]
    public List<string> ChangedFields { get; set; } = [];

    [JsonPropertyName("before_bbox_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? BeforeBboxM { get; set; }

    [JsonPropertyName("after_bbox_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? AfterBboxM { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadRevisionDiffReportDto
{
    [JsonPropertyName("baseline_sha256")]
    public string BaselineSha256 { get; set; } = string.Empty;

    [JsonPropertyName("target_sha256")]
    public string TargetSha256 { get; set; } = string.Empty;

    [JsonPropertyName("identical")]
    public bool Identical { get; set; }

    [JsonPropertyName("baseline_entity_count")]
    public int BaselineEntityCount { get; set; }

    [JsonPropertyName("target_entity_count")]
    public int TargetEntityCount { get; set; }

    [JsonPropertyName("added_count")]
    public int AddedCount { get; set; }

    [JsonPropertyName("removed_count")]
    public int RemovedCount { get; set; }

    [JsonPropertyName("geometry_modified_count")]
    public int GeometryModifiedCount { get; set; }

    [JsonPropertyName("property_modified_count")]
    public int PropertyModifiedCount { get; set; }

    [JsonPropertyName("unchanged_count")]
    public int UnchangedCount { get; set; }

    [JsonPropertyName("text_changes")]
    public List<AutoCadTextDiffEntryDto> TextChanges { get; set; } = [];

    [JsonPropertyName("dimension_measurement_deltas")]
    public List<AutoCadDimensionDeltaDto> DimensionMeasurementDeltas { get; set; } = [];

    [JsonPropertyName("changed_bounding_boxes_m")]
    public List<double[]> ChangedBoundingBoxesM { get; set; } = [];

    [JsonPropertyName("entity_diffs")]
    public List<AutoCadEntityRevisionDiffDto> EntityDiffs { get; set; } = [];

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadCheckpointEntryDto
{
    [JsonPropertyName("checkpoint_id")]
    public string CheckpointId { get; set; } = string.Empty;

    [JsonPropertyName("doc_id")]
    public string DocId { get; set; } = string.Empty;

    [JsonPropertyName("label")]
    public string Label { get; set; } = string.Empty;

    [JsonPropertyName("note")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Note { get; set; }

    [JsonPropertyName("created_unix_ms")]
    public ulong CreatedUnixMs { get; set; }

    [JsonPropertyName("source_file_path")]
    public string SourceFilePath { get; set; } = string.Empty;

    [JsonPropertyName("snapshot_file_path")]
    public string SnapshotFilePath { get; set; } = string.Empty;

    [JsonPropertyName("snapshot_sha256")]
    public string SnapshotSha256 { get; set; } = string.Empty;

    [JsonPropertyName("byte_size")]
    public long ByteSize { get; set; }

    [JsonPropertyName("is_pre_restore_backup")]
    public bool IsPreRestoreBackup { get; set; }

    [JsonPropertyName("integrity_verified")]
    public bool IntegrityVerified { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadCheckpointManageResultDto
{
    [JsonPropertyName("checkpoint_action")]
    public string CheckpointAction { get; set; } = string.Empty;

    [JsonPropertyName("doc_id")]
    public string DocId { get; set; } = string.Empty;

    [JsonPropertyName("checkpoint_root_dir")]
    public string CheckpointRootDir { get; set; } = string.Empty;

    [JsonPropertyName("checkpoint_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? CheckpointId { get; set; }

    [JsonPropertyName("snapshot_file_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SnapshotFilePath { get; set; }

    [JsonPropertyName("snapshot_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SnapshotSha256 { get; set; }

    [JsonPropertyName("pre_restore_backup_checkpoint_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PreRestoreBackupCheckpointId { get; set; }

    [JsonPropertyName("pre_restore_backup_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PreRestoreBackupSha256 { get; set; }

    [JsonPropertyName("restored_target_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? RestoredTargetPath { get; set; }

    [JsonPropertyName("checkpoints")]
    public List<AutoCadCheckpointEntryDto> Checkpoints { get; set; } = [];
}

public static class CadX6ValidationHelper
{
    public static readonly IReadOnlyList<string> CheckpointActions =
    [
        "create",
        "list",
        "restore_as_copy",
        "restore_in_place",
    ];

    public static string SanitizeCheckpointSlug(string? raw, string fieldName)
    {
        if (string.IsNullOrWhiteSpace(raw)
            || raw.Contains("..", StringComparison.Ordinal)
            || raw.Contains('/')
            || raw.Contains('\\')
            || raw.Contains(':'))
        {
            throw new ProtocolValidationException(
                "ERR_UNSAFE_PATH_SEGMENT",
                $"Invalid {fieldName} '{raw}'. Path separators, ':', and '..' are forbidden.");
        }

        string trimmed = raw.Trim();
        char[] buf = trimmed.Select(c => char.IsAsciiLetterOrDigit(c) || c == '-' || c == '_' ? c : '_').ToArray();
        string slug = new(buf);
        if (string.IsNullOrWhiteSpace(slug.Trim('_')))
        {
            throw new ProtocolValidationException("ERR_INVALID_SEGMENT", $"{fieldName} produces an empty identifier.");
        }
        return slug;
    }

    public static string EnsureCleanRelativePath(string? raw, string fieldName)
    {
        if (string.IsNullOrWhiteSpace(raw) || Path.IsPathRooted(raw))
        {
            throw new ProtocolValidationException("ERR_WORKSPACE_PATH", $"{fieldName} must be a clean workspace-relative path.");
        }
        string[] segs = raw.Replace('\\', '/').Split('/', StringSplitOptions.RemoveEmptyEntries);
        if (segs.Length == 0 || segs.Any(s => s == "." || s == ".." || s.Contains(':')))
        {
            throw new ProtocolValidationException("ERR_WORKSPACE_PATH", $"{fieldName} contains unsafe path segments.");
        }
        return Path.Combine(segs);
    }

    public static void ValidateDocumentCheckpointManage(AutoCadDocumentLifecycleRequest req)
    {
        if (req.Action != "checkpoint_manage") return;
        string? cpAct = req.CheckpointAction?.Trim();
        if (string.IsNullOrWhiteSpace(cpAct) || !CheckpointActions.Contains(cpAct))
        {
            throw new ProtocolValidationException(
                "ERR_INVALID_CHECKPOINT_ACTION",
                $"checkpoint_manage requires checkpoint_action in [create, list, restore_as_copy, restore_in_place], got '{req.CheckpointAction}'.");
        }
        if (!string.IsNullOrWhiteSpace(req.DocId))
        {
            SanitizeCheckpointSlug(req.DocId, "doc_id");
        }
        if (!string.IsNullOrWhiteSpace(req.CheckpointId))
        {
            SanitizeCheckpointSlug(req.CheckpointId, "checkpoint_id");
        }
        if (cpAct is "restore_as_copy" or "restore_in_place" && string.IsNullOrWhiteSpace(req.CheckpointId))
        {
            throw new ProtocolValidationException("ERR_MISSING_CHECKPOINT_ID", $"{cpAct} requires checkpoint_id.");
        }
        if (cpAct == "restore_as_copy" && string.IsNullOrWhiteSpace(req.RestoreTargetPath))
        {
            throw new ProtocolValidationException("ERR_MISSING_RESTORE_TARGET", "restore_as_copy requires restore_target_path.");
        }
        if (!string.IsNullOrWhiteSpace(req.RestoreTargetPath))
        {
            if (req.RestoreTargetPath.Split(['/', '\\']).Any(s => s == ".."))
            {
                throw new ProtocolValidationException("ERR_WORKSPACE_PATH", "restore_target_path cannot contain '..' segments.");
            }
        }
    }
}
