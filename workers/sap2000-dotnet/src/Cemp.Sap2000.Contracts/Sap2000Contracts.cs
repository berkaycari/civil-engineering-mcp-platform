using System.Text.Json;
using System.Text.Json.Serialization;

namespace Cemp.Sap2000.Contracts;

public static class Sap2000ProtocolConstants
{
    public const string WorkerId = "cemp-sap2000-worker";
    public const string IpcProtocolId = "cemp.worker.ipc";
    public const int IpcMajor = 1;
    public const int IpcMinor = 1;
    public const string FeatureArtifactTransportV1 = "cemp.artifact_transport.v1";
    public const int DefaultMaxFrameBytes = 1024 * 1024;
    public const int HardMaxFrameBytes = 16 * 1024 * 1024;
    public const int DefaultMaxTransportArtifactBytes = 64 * 1024 * 1024;

    public const string CapHealth = "cemp.sap2000.health.v1";
    public const string CapModelInspect = "cemp.sap2000.model.inspect.v1";
    public const string CapAnalysisPreview = "cemp.sap2000.analysis.preview.v1";
    public const string CapAnalysisRun = "cemp.sap2000.analysis.run.v1";
    public const string CapAnalysisReconcile = "cemp.sap2000.analysis.reconcile.v1";
    public const string CapResultsPreview = "cemp.sap2000.results.preview.v1";
    public const string CapResultsExtract = "cemp.sap2000.results.extract.v1";
    public const string CapModelPreview = "cemp.sap2000.model.preview.v1";
    public const string CapModelApply = "cemp.sap2000.model.apply.v1";
    public const string CapTableQuery = "cemp.sap2000.table.query.v1";
    public const string CapPreservingEditApply = "cemp.sap2000.preserving_edit.apply.v1";
    public const string CapDesignRun = "cemp.sap2000.design.run.v1";
    public const string CapVariantRun = "cemp.sap2000.variant.run.v1";

    public static readonly JsonSerializerOptions StrictJsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        NumberHandling = JsonNumberHandling.Strict,
        WriteIndented = false,
    };
}

public sealed record ProtocolVersion(
    [property: JsonPropertyName("protocol_id")] string ProtocolId,
    [property: JsonPropertyName("major")] int Major,
    [property: JsonPropertyName("minor")] int Minor,
    [property: JsonPropertyName("patch")] int Patch
);

public sealed record ProtocolVersionRange(
    [property: JsonPropertyName("protocol_id")] string ProtocolId,
    [property: JsonPropertyName("major")] int Major,
    [property: JsonPropertyName("min_minor")] int MinMinor,
    [property: JsonPropertyName("max_minor")] int MaxMinor
);

public sealed record ArtifactRefDto(
    [property: JsonPropertyName("artifact_id")] string ArtifactId,
    [property: JsonPropertyName("media_type")] string MediaType,
    [property: JsonPropertyName("relative_path")] string RelativePath,
    [property: JsonPropertyName("byte_length")] long ByteLength,
    [property: JsonPropertyName("sha256")] string Sha256,
    [property: JsonPropertyName("direction")] string Direction,
    [property: JsonPropertyName("request_operation_id")] string RequestOperationId
);

public sealed record OutputArtifactSlotDto(
    [property: JsonPropertyName("artifact_id")] string ArtifactId,
    [property: JsonPropertyName("media_type")] string MediaType,
    [property: JsonPropertyName("relative_path")] string RelativePath,
    [property: JsonPropertyName("max_byte_length")] long MaxByteLength
);

public sealed record Sap2000HealthRequest
{
    [JsonPropertyName("include_com_probe")]
    public bool IncludeComProbe { get; init; } = true;

    [JsonPropertyName("attach_to_running")]
    public bool AttachToRunning { get; init; } = false;

    [JsonPropertyName("process_id")]
    public int? ProcessId { get; init; }

    [JsonPropertyName("verify_oapi_version")]
    public bool VerifyOapiVersion { get; init; } = true;
}

public sealed record Sap2000HealthResponse
{
    [JsonPropertyName("worker_id")]
    public required string WorkerId { get; init; }

    [JsonPropertyName("sap2000_installed")]
    public required bool Sap2000Installed { get; init; }

    [JsonPropertyName("com_prog_id")]
    public required string ComProgId { get; init; }

    [JsonPropertyName("status")]
    public required string Status { get; init; }

    [JsonPropertyName("detail")]
    public required string Detail { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }

    [JsonPropertyName("sap2000_exe_path")]
    public string? Sap2000ExePath { get; init; }

    [JsonPropertyName("sap2000_version")]
    public string? Sap2000Version { get; init; }

    [JsonPropertyName("oapi_version")]
    public double? OapiVersion { get; init; }

    [JsonPropertyName("program_level")]
    public string? ProgramLevel { get; init; }

    [JsonPropertyName("session_ownership")]
    public string? SessionOwnership { get; init; }

    [JsonPropertyName("compatibility_status")]
    public string? CompatibilityStatus { get; init; }

    [JsonPropertyName("running_process_count")]
    public int? RunningProcessCount { get; init; }

    [JsonPropertyName("active_model_file")]
    public string? ActiveModelFile { get; init; }

    [JsonPropertyName("process_start_utc")]
    public string? ProcessStartUtc { get; init; }

    [JsonPropertyName("session_quarantined")]
    public bool? SessionQuarantined { get; init; }

    [JsonPropertyName("state_restored")]
    public bool? StateRestored { get; init; }
}

public sealed record Sap2000ModelInspectRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("unit_preset")]
    public string UnitPreset { get; init; } = "kn_meter_c";

    [JsonPropertyName("attach_to_running")]
    public bool AttachToRunning { get; init; } = false;

    [JsonPropertyName("process_id")]
    public int? ProcessId { get; init; }

    [JsonPropertyName("include_model_data")]
    public bool IncludeModelData { get; init; } = true;
}

public sealed record Sap2000ModelInspectResponse
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("unit_preset")]
    public required string UnitPreset { get; init; }

    [JsonPropertyName("sap2000_eunits_code")]
    public required int Sap2000EUnitsCode { get; init; }

    [JsonPropertyName("joint_count")]
    public required int JointCount { get; init; }

    [JsonPropertyName("frame_count")]
    public required int FrameCount { get; init; }

    [JsonPropertyName("area_count")]
    public required int AreaCount { get; init; }

    [JsonPropertyName("link_count")]
    public int LinkCount { get; init; }

    [JsonPropertyName("restraint_count")]
    public int RestraintCount { get; init; }

    [JsonPropertyName("load_patterns")]
    public required List<string> LoadPatterns { get; init; }

    [JsonPropertyName("load_cases")]
    public required List<string> LoadCases { get; init; }

    [JsonPropertyName("load_combos")]
    public required List<string> LoadCombos { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }

    [JsonPropertyName("program_name")]
    public string? ProgramName { get; init; }

    [JsonPropertyName("program_version")]
    public string? ProgramVersion { get; init; }

    [JsonPropertyName("program_level")]
    public string? ProgramLevel { get; init; }

    [JsonPropertyName("oapi_version")]
    public double? OapiVersion { get; init; }

    [JsonPropertyName("session_ownership")]
    public string? SessionOwnership { get; init; }

    [JsonPropertyName("database_eunits_code")]
    public int? DatabaseEUnitsCode { get; init; }

    [JsonPropertyName("present_eunits_code")]
    public int? PresentEUnitsCode { get; init; }

    [JsonPropertyName("is_locked")]
    public bool? IsLocked { get; init; }

    [JsonPropertyName("coord_system")]
    public string? CoordSystem { get; init; }

    [JsonPropertyName("sdb_sha256_before")]
    public string? SdbSha256Before { get; init; }

    [JsonPropertyName("sdb_sha256_after")]
    public string? SdbSha256After { get; init; }

    [JsonPropertyName("model_snapshot")]
    public Sap2000ExtractedSnapshot? ModelSnapshot { get; init; }

    [JsonPropertyName("process_start_utc")]
    public string? ProcessStartUtc { get; init; }

    [JsonPropertyName("session_quarantined")]
    public bool? SessionQuarantined { get; init; }

    [JsonPropertyName("state_restored")]
    public bool? StateRestored { get; init; }
}

public sealed record Sap2000JointDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("x")]
    public required double X { get; init; }

    [JsonPropertyName("y")]
    public required double Y { get; init; }

    [JsonPropertyName("z")]
    public required double Z { get; init; }

    [JsonPropertyName("restraint")]
    public required bool[] Restraint { get; init; }

    [JsonPropertyName("spring")]
    public required double[] Spring { get; init; }

    [JsonPropertyName("mass")]
    public required double[] Mass { get; init; }

    [JsonPropertyName("local_axes_deg")]
    public required double[] LocalAxesDeg { get; init; }

    [JsonPropertyName("local_axes_advanced")]
    public bool LocalAxesAdvanced { get; init; }
}

public sealed record Sap2000FrameDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("point1")]
    public required string Point1 { get; init; }

    [JsonPropertyName("point2")]
    public required string Point2 { get; init; }

    [JsonPropertyName("section_name")]
    public required string SectionName { get; init; }

    [JsonPropertyName("auto_select_list")]
    public string? AutoSelectList { get; init; }

    [JsonPropertyName("frame_type")]
    public string? FrameType { get; init; }

    [JsonPropertyName("release_i")]
    public required bool[] ReleaseI { get; init; }

    [JsonPropertyName("release_j")]
    public required bool[] ReleaseJ { get; init; }

    [JsonPropertyName("release_start_stiffness")]
    public required double[] ReleaseStartStiffness { get; init; }

    [JsonPropertyName("release_end_stiffness")]
    public required double[] ReleaseEndStiffness { get; init; }

    [JsonPropertyName("local_axis_angle_deg")]
    public required double LocalAxisAngleDeg { get; init; }

    [JsonPropertyName("local_axes_advanced")]
    public bool LocalAxesAdvanced { get; init; }
}

public sealed record Sap2000AreaDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("point_names")]
    public required List<string> PointNames { get; init; }

    [JsonPropertyName("property_name")]
    public required string PropertyName { get; init; }

    [JsonPropertyName("local_axis_angle_deg")]
    public required double LocalAxisAngleDeg { get; init; }

    [JsonPropertyName("local_axes_advanced")]
    public bool LocalAxesAdvanced { get; init; }
}

public sealed record Sap2000MaterialDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("mat_type")]
    public required string MatType { get; init; }

    [JsonPropertyName("sym_type")]
    public required int SymType { get; init; }

    [JsonPropertyName("unit_weight")]
    public required double UnitWeight { get; init; }

    [JsonPropertyName("mass_density")]
    public required double MassDensity { get; init; }

    [JsonPropertyName("e")]
    public double? E { get; init; }

    [JsonPropertyName("nu")]
    public double? Nu { get; init; }

    [JsonPropertyName("alpha")]
    public double? Alpha { get; init; }

    [JsonPropertyName("g")]
    public double? G { get; init; }

    [JsonPropertyName("e_ortho")]
    public double[]? EOrtho { get; init; }

    [JsonPropertyName("nu_ortho")]
    public double[]? NuOrtho { get; init; }

    [JsonPropertyName("alpha_ortho")]
    public double[]? AlphaOrtho { get; init; }

    [JsonPropertyName("g_ortho")]
    public double[]? GOrtho { get; init; }

    [JsonPropertyName("is_referenced")]
    public bool? IsReferenced { get; init; }

    [JsonPropertyName("assigned_element_count")]
    public int? AssignedElementCount { get; init; }
}

public sealed record Sap2000FrameSectionDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("prop_type")]
    public required string PropType { get; init; }

    [JsonPropertyName("material_name")]
    public string? MaterialName { get; init; }

    [JsonPropertyName("area")]
    public required double Area { get; init; }

    [JsonPropertyName("as2")]
    public required double As2 { get; init; }

    [JsonPropertyName("as3")]
    public required double As3 { get; init; }

    [JsonPropertyName("torsion")]
    public required double Torsion { get; init; }

    [JsonPropertyName("i22")]
    public required double I22 { get; init; }

    [JsonPropertyName("i33")]
    public required double I33 { get; init; }

    [JsonPropertyName("depth_m")]
    public double? DepthM { get; init; }

    [JsonPropertyName("breadth_m")]
    public double? BreadthM { get; init; }

    [JsonPropertyName("is_referenced")]
    public bool? IsReferenced { get; init; }

    [JsonPropertyName("assigned_element_count")]
    public int? AssignedElementCount { get; init; }
}

public sealed record Sap2000AreaSectionDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("prop_type_code")]
    public required int PropTypeCode { get; init; }

    [JsonPropertyName("shell_type_code")]
    public required int ShellTypeCode { get; init; }

    [JsonPropertyName("include_drilling_dof")]
    public required bool IncludeDrillingDof { get; init; }

    [JsonPropertyName("material_name")]
    public required string MaterialName { get; init; }

    [JsonPropertyName("mat_angle_deg")]
    public required double MatAngleDeg { get; init; }

    [JsonPropertyName("thickness")]
    public required double Thickness { get; init; }

    [JsonPropertyName("bending_thickness")]
    public required double BendingThickness { get; init; }

    [JsonPropertyName("is_referenced")]
    public bool? IsReferenced { get; init; }

    [JsonPropertyName("assigned_element_count")]
    public int? AssignedElementCount { get; init; }
}

public sealed record Sap2000DiaphragmGroupDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("tower")]
    public string? Tower { get; init; }

    [JsonPropertyName("axis")]
    public string Axis { get; init; } = "Z";

    [JsonPropertyName("joint_names")]
    public List<string> JointNames { get; init; } = [];

    [JsonPropertyName("semi_rigid")]
    public bool SemiRigid { get; init; }
}

public sealed record Sap2000LinkPropertyDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("prop_type")]
    public required string PropType { get; init; }

    [JsonPropertyName("dof")]
    public required bool[] Dof { get; init; }

    [JsonPropertyName("fixed")]
    public required bool[] Fixed { get; init; }

    [JsonPropertyName("ke")]
    public required double[] Ke { get; init; }

    [JsonPropertyName("ce")]
    public required double[] Ce { get; init; }

    [JsonPropertyName("dj2")]
    public double Dj2 { get; init; }

    [JsonPropertyName("dj3")]
    public double Dj3 { get; init; }

    [JsonPropertyName("ke_coupled")]
    public bool KeCoupled { get; init; }

    [JsonPropertyName("ce_coupled")]
    public bool CeCoupled { get; init; }

    [JsonPropertyName("is_referenced")]
    public bool? IsReferenced { get; init; }

    [JsonPropertyName("assigned_element_count")]
    public int? AssignedElementCount { get; init; }
}

public sealed record Sap2000LinkDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("point1")]
    public required string Point1 { get; init; }

    [JsonPropertyName("point2")]
    public required string Point2 { get; init; }

    [JsonPropertyName("property_name")]
    public required string PropertyName { get; init; }

    [JsonPropertyName("is_single_joint")]
    public bool IsSingleJoint { get; init; }

    [JsonPropertyName("local_axis_angle_deg")]
    public double LocalAxisAngleDeg { get; init; }

    [JsonPropertyName("local_axes_advanced")]
    public bool LocalAxesAdvanced { get; init; }
}

public sealed record Sap2000RawThCaseDetailDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("is_direct_history")]
    public bool IsDirectHistory { get; init; }

    [JsonPropertyName("modal_case_name")]
    public string? ModalCaseName { get; init; }

    [JsonPropertyName("th_func_name")]
    public required string ThFuncName { get; init; }

    [JsonPropertyName("direction_dof")]
    public required string DirectionDof { get; init; }

    [JsonPropertyName("scale_factor")]
    public double ScaleFactor { get; init; }

    [JsonPropertyName("num_steps")]
    public int NumSteps { get; init; }

    [JsonPropertyName("step_size_s")]
    public double StepSizeS { get; init; }

    [JsonPropertyName("damping_ratio")]
    public double DampingRatio { get; init; }

    [JsonPropertyName("rayleigh_alpha")]
    public double? RayleighAlpha { get; init; }

    [JsonPropertyName("rayleigh_beta")]
    public double? RayleighBeta { get; init; }
}

public sealed record Sap2000RawRsCaseDetailDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("modal_case_name")]
    public string? ModalCaseName { get; init; }

    [JsonPropertyName("rs_func_name")]
    public required string RsFuncName { get; init; }

    [JsonPropertyName("direction_dof")]
    public required string DirectionDof { get; init; }

    [JsonPropertyName("scale_factor")]
    public double ScaleFactor { get; init; }

    [JsonPropertyName("damping_ratio")]
    public double DampingRatio { get; init; }
}

public sealed record Sap2000LogSummaryDto
{
    [JsonPropertyName("log_file")]
    public string? LogFile { get; init; }

    [JsonPropertyName("log_sha256")]
    public string? LogSha256 { get; init; }

    [JsonPropertyName("equilibrium_equations")]
    public ulong? EquilibriumEquations { get; init; }

    [JsonPropertyName("negative_eigenvalues")]
    public ulong? NegativeEigenvalues { get; init; }

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; init; } = [];

    [JsonPropertyName("errors")]
    public List<string> Errors { get; init; } = [];

    [JsonPropertyName("mechanisms")]
    public List<string> Mechanisms { get; init; } = [];
}

public sealed record Sap2000LoadPatternDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("pattern_type")]
    public required string PatternType { get; init; }

    [JsonPropertyName("self_weight_multiplier")]
    public required double SelfWeightMultiplier { get; init; }
}

public sealed record Sap2000LoadCaseDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("case_type")]
    public required string CaseType { get; init; }

    [JsonPropertyName("sub_type")]
    public required int SubType { get; init; }
}

public sealed record Sap2000LoadComboItemDto
{
    [JsonPropertyName("cname_type")]
    public required string CNameType { get; init; }

    [JsonPropertyName("cname")]
    public required string CName { get; init; }

    [JsonPropertyName("scale_factor")]
    public required double ScaleFactor { get; init; }
}

public sealed record Sap2000LoadComboDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("combo_type_code")]
    public required int ComboTypeCode { get; init; }

    [JsonPropertyName("items")]
    public required List<Sap2000LoadComboItemDto> Items { get; init; }
}

public sealed record Sap2000MassSourceLoadDto
{
    [JsonPropertyName("load_pattern")]
    public required string LoadPattern { get; init; }

    [JsonPropertyName("scale_factor")]
    public required double ScaleFactor { get; init; }
}

public sealed record Sap2000MassSourceDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("mass_from_elements")]
    public required bool MassFromElements { get; init; }

    [JsonPropertyName("mass_from_masses")]
    public required bool MassFromMasses { get; init; }

    [JsonPropertyName("mass_from_loads")]
    public required bool MassFromLoads { get; init; }

    [JsonPropertyName("is_default")]
    public required bool IsDefault { get; init; }

    [JsonPropertyName("loads")]
    public required List<Sap2000MassSourceLoadDto> Loads { get; init; }
}

public sealed record Sap2000DatabaseTablesCrossCheckDto
{
    [JsonPropertyName("joint_coordinates_table_available")]
    public required bool JointCoordinatesTableAvailable { get; init; }

    [JsonPropertyName("joint_coordinates_row_count")]
    public required int JointCoordinatesRowCount { get; init; }

    [JsonPropertyName("matches_oapi_joint_count")]
    public required bool MatchesOapiJointCount { get; init; }

    [JsonPropertyName("detail")]
    public required string Detail { get; init; }
}

public sealed record Sap2000RawUnsupportedNoticeDto
{
    [JsonPropertyName("kind")]
    public required string Kind { get; init; }

    [JsonPropertyName("entity_id")]
    public string? EntityId { get; init; }

    [JsonPropertyName("name")]
    public string? Name { get; init; }

    [JsonPropertyName("reason")]
    public required string Reason { get; init; }
}

public sealed record Sap2000ExtractedSnapshot
{
    [JsonPropertyName("database_eunits_code")]
    public required int DatabaseEUnitsCode { get; init; }

    [JsonPropertyName("present_eunits_code")]
    public required int PresentEUnitsCode { get; init; }

    [JsonPropertyName("coord_system")]
    public required string CoordSystem { get; init; }

    [JsonPropertyName("joints")]
    public required List<Sap2000JointDto> Joints { get; init; }

    [JsonPropertyName("frames")]
    public required List<Sap2000FrameDto> Frames { get; init; }

    [JsonPropertyName("areas")]
    public required List<Sap2000AreaDto> Areas { get; init; }

    [JsonPropertyName("links")]
    public List<Sap2000LinkDto> Links { get; init; } = [];

    [JsonPropertyName("materials")]
    public required List<Sap2000MaterialDto> Materials { get; init; }

    [JsonPropertyName("frame_sections")]
    public required List<Sap2000FrameSectionDto> FrameSections { get; init; }

    [JsonPropertyName("area_sections")]
    public required List<Sap2000AreaSectionDto> AreaSections { get; init; }

    [JsonPropertyName("link_properties")]
    public List<Sap2000LinkPropertyDto> LinkProperties { get; init; } = [];

    [JsonPropertyName("diaphragm_groups")]
    public List<Sap2000DiaphragmGroupDto> DiaphragmGroups { get; init; } = [];

    [JsonPropertyName("load_patterns")]
    public required List<Sap2000LoadPatternDto> LoadPatterns { get; init; }

    [JsonPropertyName("load_cases")]
    public required List<Sap2000LoadCaseDto> LoadCases { get; init; }

    [JsonPropertyName("load_combos")]
    public required List<Sap2000LoadComboDto> LoadCombos { get; init; }

    [JsonPropertyName("mass_sources")]
    public required List<Sap2000MassSourceDto> MassSources { get; init; }

    [JsonPropertyName("th_functions")]
    public List<Sap2000BuildThFuncDto> ThFunctions { get; init; } = [];

    [JsonPropertyName("th_case_details")]
    public List<Sap2000RawThCaseDetailDto> ThCaseDetails { get; init; } = [];

    [JsonPropertyName("rs_case_details")]
    public List<Sap2000RawRsCaseDetailDto> RsCaseDetails { get; init; } = [];

    [JsonPropertyName("database_tables_cross_check")]
    public Sap2000DatabaseTablesCrossCheckDto? DatabaseTablesCrossCheck { get; init; }

    [JsonPropertyName("unsupported_notices")]
    public required List<Sap2000RawUnsupportedNoticeDto> UnsupportedNotices { get; init; }
}

public sealed record Sap2000AnalysisRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("load_cases")]
    public List<string>? LoadCases { get; init; }

    [JsonPropertyName("dry_run")]
    public bool DryRun { get; init; } = true;

    [JsonPropertyName("attach_to_running")]
    public bool AttachToRunning { get; init; } = false;

    [JsonPropertyName("process_id")]
    public int? ProcessId { get; init; }

    [JsonPropertyName("allow_unlock_before_run")]
    public bool AllowUnlockBeforeRun { get; init; } = false;
}

public sealed record Sap2000CaseStatusDto
{
    [JsonPropertyName("case_name")]
    public required string CaseName { get; init; }

    [JsonPropertyName("status_code")]
    public required int StatusCode { get; init; }

    [JsonPropertyName("status_label")]
    public required string StatusLabel { get; init; }

    [JsonPropertyName("run_flag")]
    public required bool RunFlag { get; init; }
}

public sealed record Sap2000SolverOptionDto
{
    [JsonPropertyName("solver_type")]
    public required int SolverType { get; init; }

    [JsonPropertyName("solver_process_type")]
    public required int SolverProcessType { get; init; }

    [JsonPropertyName("number_parallel_runs")]
    public required int NumberParallelRuns { get; init; }

    [JsonPropertyName("number_analysis_threads")]
    public required int NumberAnalysisThreads { get; init; }

    [JsonPropertyName("stiff_case")]
    public string? StiffCase { get; init; }
}

public sealed record Sap2000AnalysisResponse
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("analysis_status")]
    public required string AnalysisStatus { get; init; }

    [JsonPropertyName("cases_executed")]
    public required List<string> CasesExecuted { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }

    [JsonPropertyName("case_statuses")]
    public List<Sap2000CaseStatusDto>? CaseStatuses { get; init; }

    [JsonPropertyName("is_locked")]
    public bool? IsLocked { get; init; }

    [JsonPropertyName("sdb_sha256_before")]
    public string? SdbSha256Before { get; init; }

    [JsonPropertyName("sdb_sha256_after")]
    public string? SdbSha256After { get; init; }

    [JsonPropertyName("solver_option")]
    public Sap2000SolverOptionDto? SolverOption { get; init; }

    [JsonPropertyName("program_version")]
    public string? ProgramVersion { get; init; }

    [JsonPropertyName("oapi_version")]
    public double? OapiVersion { get; init; }

    [JsonPropertyName("session_ownership")]
    public string? SessionOwnership { get; init; }

    [JsonPropertyName("log_file")]
    public string? LogFile { get; init; }

    [JsonPropertyName("log_sha256")]
    public string? LogSha256 { get; init; }

    [JsonPropertyName("log_summary")]
    public Sap2000LogSummaryDto? LogSummary { get; init; }
}

public sealed record Sap2000AnalysisReconcileRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("target_cases")]
    public List<string>? TargetCases { get; init; }

    [JsonPropertyName("attach_to_running")]
    public bool AttachToRunning { get; init; } = false;

    [JsonPropertyName("process_id")]
    public int? ProcessId { get; init; }
}

public sealed record Sap2000AnalysisReconcileResponse
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("reconciled_outcome")]
    public required string ReconciledOutcome { get; init; }

    [JsonPropertyName("is_locked")]
    public required bool IsLocked { get; init; }

    [JsonPropertyName("all_target_cases_finished")]
    public required bool AllTargetCasesFinished { get; init; }

    [JsonPropertyName("case_statuses")]
    public required List<Sap2000CaseStatusDto> CaseStatuses { get; init; }

    [JsonPropertyName("sdb_sha256_current")]
    public string? SdbSha256Current { get; init; }

    [JsonPropertyName("detail")]
    public required string Detail { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }
}

public sealed record Sap2000ResultsExtractRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("load_cases")]
    public List<string>? LoadCases { get; init; }

    [JsonPropertyName("load_combos")]
    public List<string>? LoadCombos { get; init; }

    [JsonPropertyName("unit_preset")]
    public string UnitPreset { get; init; } = "kn_meter_c";

    [JsonPropertyName("include_mode_shapes")]
    public bool IncludeModeShapes { get; init; } = false;

    [JsonPropertyName("include_database_tables_cross_check")]
    public bool IncludeDatabaseTablesCrossCheck { get; init; } = true;

    [JsonPropertyName("include_element_forces")]
    public bool IncludeElementForces { get; init; } = true;

    [JsonPropertyName("expected_sdb_sha256")]
    public string? ExpectedSdbSha256 { get; init; }

    [JsonPropertyName("target_group")]
    public string? TargetGroup { get; init; }

    [JsonPropertyName("dry_run")]
    public bool DryRun { get; init; } = false;

    [JsonPropertyName("attach_to_running")]
    public bool AttachToRunning { get; init; } = false;

    [JsonPropertyName("process_id")]
    public int? ProcessId { get; init; }

    [JsonPropertyName("detail_level")]
    public string DetailLevel { get; init; } = "full";

    [JsonPropertyName("raw_output_path")]
    public string? RawOutputPath { get; init; }

    [JsonPropertyName("top_critical_count")]
    public int TopCriticalCount { get; init; } = 10;

    [JsonPropertyName("tower_definitions")]
    public List<Sap2000TowerEnvelopeSpecDto>? TowerDefinitions { get; init; }
}

public sealed record Sap2000TowerEnvelopeSpecDto
{
    [JsonPropertyName("tower")]
    public required string Tower { get; init; }

    [JsonPropertyName("group_name")]
    public string? GroupName { get; init; }

    [JsonPropertyName("joint_names")]
    public List<string> JointNames { get; init; } = [];
}

public sealed record Sap2000JointDisplacementDto(
    [property: JsonPropertyName("joint_id")] string JointId,
    [property: JsonPropertyName("load_combo")] string LoadCombo,
    [property: JsonPropertyName("u1_m")] double U1Meters,
    [property: JsonPropertyName("u2_m")] double U2Meters,
    [property: JsonPropertyName("u3_m")] double U3Meters
);

public sealed record Sap2000FrameForceDto(
    [property: JsonPropertyName("frame_id")] string FrameId,
    [property: JsonPropertyName("load_combo")] string LoadCombo,
    [property: JsonPropertyName("p_kn")] double AxialKn,
    [property: JsonPropertyName("v2_kn")] double Shear2Kn,
    [property: JsonPropertyName("m3_knm")] double Moment3Knm
);

public sealed record Sap2000RawJointDisplRowDto
{
    [JsonPropertyName("joint_name")]
    public required string JointName { get; init; }
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }
    [JsonPropertyName("step_type")]
    public string? StepType { get; init; }
    [JsonPropertyName("step_num")]
    public double StepNum { get; init; }
    [JsonPropertyName("u1")]
    public double U1 { get; init; }
    [JsonPropertyName("u2")]
    public double U2 { get; init; }
    [JsonPropertyName("u3")]
    public double U3 { get; init; }
    [JsonPropertyName("r1")]
    public double R1 { get; init; }
    [JsonPropertyName("r2")]
    public double R2 { get; init; }
    [JsonPropertyName("r3")]
    public double R3 { get; init; }
}

public sealed record Sap2000RawJointReactRowDto
{
    [JsonPropertyName("joint_name")]
    public required string JointName { get; init; }
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }
    [JsonPropertyName("step_type")]
    public string? StepType { get; init; }
    [JsonPropertyName("step_num")]
    public double StepNum { get; init; }
    [JsonPropertyName("f1")]
    public double F1 { get; init; }
    [JsonPropertyName("f2")]
    public double F2 { get; init; }
    [JsonPropertyName("f3")]
    public double F3 { get; init; }
    [JsonPropertyName("m1")]
    public double M1 { get; init; }
    [JsonPropertyName("m2")]
    public double M2 { get; init; }
    [JsonPropertyName("m3")]
    public double M3 { get; init; }
}

public sealed record Sap2000RawBaseReactRowDto
{
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }
    [JsonPropertyName("step_type")]
    public string? StepType { get; init; }
    [JsonPropertyName("step_num")]
    public double StepNum { get; init; }
    [JsonPropertyName("fx")]
    public double Fx { get; init; }
    [JsonPropertyName("fy")]
    public double Fy { get; init; }
    [JsonPropertyName("fz")]
    public double Fz { get; init; }
    [JsonPropertyName("mx")]
    public double Mx { get; init; }
    [JsonPropertyName("my")]
    public double My { get; init; }
    [JsonPropertyName("mz")]
    public double Mz { get; init; }
}

public sealed record Sap2000RawFrameForceRowDto
{
    [JsonPropertyName("frame_name")]
    public required string FrameName { get; init; }
    [JsonPropertyName("station")]
    public double Station { get; init; }
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }
    [JsonPropertyName("step_type")]
    public string? StepType { get; init; }
    [JsonPropertyName("step_num")]
    public double StepNum { get; init; }
    [JsonPropertyName("p")]
    public double P { get; init; }
    [JsonPropertyName("v2")]
    public double V2 { get; init; }
    [JsonPropertyName("v3")]
    public double V3 { get; init; }
    [JsonPropertyName("t")]
    public double T { get; init; }
    [JsonPropertyName("m2")]
    public double M2 { get; init; }
    [JsonPropertyName("m3")]
    public double M3 { get; init; }
}

public sealed record Sap2000RawAreaForceShellRowDto
{
    [JsonPropertyName("area_name")]
    public required string AreaName { get; init; }
    [JsonPropertyName("point_elm")]
    public required string PointElm { get; init; }
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }
    [JsonPropertyName("step_type")]
    public string? StepType { get; init; }
    [JsonPropertyName("step_num")]
    public double StepNum { get; init; }
    [JsonPropertyName("f11")]
    public double F11 { get; init; }
    [JsonPropertyName("f22")]
    public double F22 { get; init; }
    [JsonPropertyName("f12")]
    public double F12 { get; init; }
    [JsonPropertyName("m11")]
    public double M11 { get; init; }
    [JsonPropertyName("m22")]
    public double M22 { get; init; }
    [JsonPropertyName("m12")]
    public double M12 { get; init; }
    [JsonPropertyName("v13")]
    public double V13 { get; init; }
    [JsonPropertyName("v23")]
    public double V23 { get; init; }
}

public sealed record Sap2000RawModalPeriodRowDto
{
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }
    [JsonPropertyName("mode_num")]
    public int ModeNum { get; init; }
    [JsonPropertyName("period_s")]
    public double PeriodS { get; init; }
    [JsonPropertyName("frequency_hz")]
    public double FrequencyHz { get; init; }
    [JsonPropertyName("circ_freq_rad_s")]
    public double CircFreqRadS { get; init; }
    [JsonPropertyName("eigen_value")]
    public double EigenValue { get; init; }
    [JsonPropertyName("ux")]
    public double Ux { get; init; }
    [JsonPropertyName("uy")]
    public double Uy { get; init; }
    [JsonPropertyName("uz")]
    public double Uz { get; init; }
    [JsonPropertyName("sum_ux")]
    public double SumUx { get; init; }
    [JsonPropertyName("sum_uy")]
    public double SumUy { get; init; }
    [JsonPropertyName("sum_uz")]
    public double SumUz { get; init; }
    [JsonPropertyName("rx")]
    public double Rx { get; init; }
    [JsonPropertyName("ry")]
    public double Ry { get; init; }
    [JsonPropertyName("rz")]
    public double Rz { get; init; }
    [JsonPropertyName("sum_rx")]
    public double SumRx { get; init; }
    [JsonPropertyName("sum_ry")]
    public double SumRy { get; init; }
    [JsonPropertyName("sum_rz")]
    public double SumRz { get; init; }
}

public sealed record Sap2000RawModeShapeRowDto
{
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }
    [JsonPropertyName("mode_num")]
    public int ModeNum { get; init; }
    [JsonPropertyName("joint_name")]
    public required string JointName { get; init; }
    [JsonPropertyName("u1")]
    public double U1 { get; init; }
    [JsonPropertyName("u2")]
    public double U2 { get; init; }
    [JsonPropertyName("u3")]
    public double U3 { get; init; }
    [JsonPropertyName("r1")]
    public double R1 { get; init; }
    [JsonPropertyName("r2")]
    public double R2 { get; init; }
    [JsonPropertyName("r3")]
    public double R3 { get; init; }
}

public sealed record Sap2000ResultsDatabaseCrossCheckDto
{
    [JsonPropertyName("joint_displ_table_available")]
    public bool JointDisplTableAvailable { get; init; }
    [JsonPropertyName("joint_displ_table_rows")]
    public int JointDisplTableRows { get; init; }
    [JsonPropertyName("oapi_joint_displ_rows")]
    public int OapiJointDisplRows { get; init; }
    [JsonPropertyName("max_abs_diff")]
    public double? MaxAbsDiff { get; init; }
    [JsonPropertyName("matches_within_tolerance")]
    public bool MatchesWithinTolerance { get; init; }
    [JsonPropertyName("detail")]
    public required string Detail { get; init; }
}

public sealed record Sap2000ResultsExtractResponse
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("unit_system")]
    public required string UnitSystem { get; init; }

    [JsonPropertyName("joint_displacements")]
    public required List<Sap2000JointDisplacementDto> JointDisplacements { get; init; }

    [JsonPropertyName("frame_forces")]
    public required List<Sap2000FrameForceDto> FrameForces { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }

    [JsonPropertyName("present_eunits_code")]
    public int? PresentEUnitsCode { get; init; }

    [JsonPropertyName("is_locked")]
    public bool? IsLocked { get; init; }

    [JsonPropertyName("sdb_sha256")]
    public string? SdbSha256 { get; init; }

    [JsonPropertyName("program_version")]
    public string? ProgramVersion { get; init; }

    [JsonPropertyName("oapi_version")]
    public double? OapiVersion { get; init; }

    [JsonPropertyName("preview_only")]
    public bool? PreviewOnly { get; init; }

    [JsonPropertyName("selected_cases")]
    public List<string>? SelectedCases { get; init; }

    [JsonPropertyName("selected_combos")]
    public List<string>? SelectedCombos { get; init; }

    [JsonPropertyName("available_finished_cases")]
    public List<string>? AvailableFinishedCases { get; init; }

    [JsonPropertyName("available_combos")]
    public List<string>? AvailableCombos { get; init; }

    [JsonPropertyName("joint_displ_rows")]
    public List<Sap2000RawJointDisplRowDto>? JointDisplRows { get; init; }

    [JsonPropertyName("joint_react_rows")]
    public List<Sap2000RawJointReactRowDto>? JointReactRows { get; init; }

    [JsonPropertyName("base_react_rows")]
    public List<Sap2000RawBaseReactRowDto>? BaseReactRows { get; init; }

    [JsonPropertyName("frame_force_rows")]
    public List<Sap2000RawFrameForceRowDto>? FrameForceRows { get; init; }

    [JsonPropertyName("area_force_rows")]
    public List<Sap2000RawAreaForceShellRowDto>? AreaForceRows { get; init; }

    [JsonPropertyName("link_force_rows")]
    public List<Sap2000RawLinkForceRowDto>? LinkForceRows { get; init; }

    [JsonPropertyName("modal_period_rows")]
    public List<Sap2000RawModalPeriodRowDto>? ModalPeriodRows { get; init; }

    [JsonPropertyName("additional_case_results")]
    public AdditionalCaseResults? AdditionalCaseResults { get; init; }

    [JsonPropertyName("mode_shape_rows")]
    public List<Sap2000RawModeShapeRowDto>? ModeShapeRows { get; init; }

    [JsonPropertyName("joint_acc_abs_rows")]
    public List<Sap2000RawJointAccAbsRowDto>? JointAccAbsRows { get; init; }

    [JsonPropertyName("database_tables_cross_check")]
    public Sap2000ResultsDatabaseCrossCheckDto? DatabaseTablesCrossCheck { get; init; }

    [JsonPropertyName("detail_level")]
    public string? DetailLevel { get; init; }

    [JsonPropertyName("element_forces_included")]
    public bool ElementForcesIncluded { get; init; } = true;

    [JsonPropertyName("omitted_sections")]
    public List<string> OmittedSections { get; init; } = [];

    [JsonPropertyName("log_summary")]
    public Sap2000LogSummaryDto? LogSummary { get; init; }

    [JsonPropertyName("raw_output_file")]
    public Sap2000RawOutputFileRefDto? RawOutputFile { get; init; }

    [JsonPropertyName("analysis_summary")]
    public Sap2000CompactAnalysisSummaryDto? AnalysisSummary { get; init; }
}

public sealed record Sap2000RawLinkForceRowDto
{
    [JsonPropertyName("link_name")]
    public required string LinkName { get; init; }

    [JsonPropertyName("point_elm")]
    public string PointElm { get; init; } = "";

    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }

    [JsonPropertyName("step_type")]
    public string? StepType { get; init; }

    [JsonPropertyName("step_num")]
    public double StepNum { get; init; }

    [JsonPropertyName("p")]
    public double P { get; init; }

    [JsonPropertyName("v2")]
    public double V2 { get; init; }

    [JsonPropertyName("v3")]
    public double V3 { get; init; }

    [JsonPropertyName("t")]
    public double T { get; init; }

    [JsonPropertyName("m2")]
    public double M2 { get; init; }

    [JsonPropertyName("m3")]
    public double M3 { get; init; }
}

public sealed record Sap2000SummaryCaseStatusDto
{
    [JsonPropertyName("case_name")]
    public required string CaseName { get; init; }

    [JsonPropertyName("status_code")]
    public int StatusCode { get; init; }

    [JsonPropertyName("status_label")]
    public required string StatusLabel { get; init; }

    [JsonPropertyName("run_flag")]
    public bool RunFlag { get; init; }
}

public sealed record Sap2000MassSummaryDto
{
    [JsonPropertyName("total_structure_mass_kg")]
    public double TotalStructureMassKg { get; init; }

    [JsonPropertyName("total_added_nodal_mass_kg")]
    public double TotalAddedNodalMassKg { get; init; }

    [JsonPropertyName("total_mass_kg")]
    public double TotalMassKg { get; init; }

    [JsonPropertyName("center_of_mass_m")]
    public double[]? CenterOfMassM { get; init; }

    [JsonPropertyName("source")]
    public required string Source { get; init; }
}

public sealed record Sap2000SolverEquilibriumSummaryDto
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("sdb_sha256")]
    public string? SdbSha256 { get; init; }

    [JsonPropertyName("log_file")]
    public string? LogFile { get; init; }

    [JsonPropertyName("log_sha256")]
    public string? LogSha256 { get; init; }

    [JsonPropertyName("equilibrium_equations")]
    public ulong? EquilibriumEquations { get; init; }

    [JsonPropertyName("negative_stiffness_eigenvalues")]
    public ulong? NegativeStiffnessEigenvalues { get; init; }

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; init; } = [];

    [JsonPropertyName("errors")]
    public List<string> Errors { get; init; } = [];

    [JsonPropertyName("mechanisms")]
    public List<string> Mechanisms { get; init; } = [];

    [JsonPropertyName("cases")]
    public List<Sap2000SummaryCaseStatusDto> Cases { get; init; } = [];

    [JsonPropertyName("mass_sources")]
    public List<Sap2000MassSourceDto> MassSources { get; init; } = [];

    [JsonPropertyName("mass_summary")]
    public Sap2000MassSummaryDto? MassSummary { get; init; }
}

public sealed record Sap2000StaticEquilibriumEntryDto
{
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }

    [JsonPropertyName("computed_weight_n")]
    public double? ComputedWeightN { get; init; }

    [JsonPropertyName("base_reaction_fx_n")]
    public double BaseReactionFxN { get; init; }

    [JsonPropertyName("base_reaction_fy_n")]
    public double BaseReactionFyN { get; init; }

    [JsonPropertyName("base_reaction_fz_n")]
    public double BaseReactionFzN { get; init; }

    [JsonPropertyName("base_reaction_mx_nm")]
    public double BaseReactionMxNm { get; init; }

    [JsonPropertyName("base_reaction_my_nm")]
    public double BaseReactionMyNm { get; init; }

    [JsonPropertyName("base_reaction_mz_nm")]
    public double BaseReactionMzNm { get; init; }

    [JsonPropertyName("sum_joint_reaction_fz_n")]
    public double? SumJointReactionFzN { get; init; }

    [JsonPropertyName("relative_equilibrium_error")]
    public double? RelativeEquilibriumError { get; init; }
}

public sealed record Sap2000ModalSummaryRowDto
{
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }

    [JsonPropertyName("mode")]
    public int Mode { get; init; }

    [JsonPropertyName("period_s")]
    public double PeriodS { get; init; }

    [JsonPropertyName("frequency_hz")]
    public double FrequencyHz { get; init; }

    [JsonPropertyName("eigenvalue_rad2_s2")]
    public double EigenvalueRad2S2 { get; init; }

    [JsonPropertyName("ux")]
    public double Ux { get; init; }

    [JsonPropertyName("uy")]
    public double Uy { get; init; }

    [JsonPropertyName("uz")]
    public double Uz { get; init; }

    [JsonPropertyName("rx")]
    public double Rx { get; init; }

    [JsonPropertyName("ry")]
    public double Ry { get; init; }

    [JsonPropertyName("rz")]
    public double Rz { get; init; }

    [JsonPropertyName("sum_ux")]
    public double SumUx { get; init; }

    [JsonPropertyName("sum_uy")]
    public double SumUy { get; init; }

    [JsonPropertyName("sum_uz")]
    public double SumUz { get; init; }

    [JsonPropertyName("sum_rx")]
    public double SumRx { get; init; }

    [JsonPropertyName("sum_ry")]
    public double SumRy { get; init; }

    [JsonPropertyName("sum_rz")]
    public double SumRz { get; init; }
}

public sealed record Sap2000StoryTowerEnvelopeRowDto
{
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }

    [JsonPropertyName("tower")]
    public required string Tower { get; init; }

    [JsonPropertyName("z_m")]
    public double ZM { get; init; }

    [JsonPropertyName("z_mm")]
    public double ZMm { get; init; }

    [JsonPropertyName("story_height_m")]
    public double? StoryHeightM { get; init; }

    [JsonPropertyName("joint_count")]
    public int JointCount { get; init; }

    [JsonPropertyName("max_abs_ux_m")]
    public double MaxAbsUxM { get; init; }

    [JsonPropertyName("max_abs_uy_m")]
    public double MaxAbsUyM { get; init; }

    [JsonPropertyName("max_abs_uz_m")]
    public double MaxAbsUzM { get; init; }

    [JsonPropertyName("max_abs_ux_mm")]
    public double MaxAbsUxMm { get; init; }

    [JsonPropertyName("max_abs_uy_mm")]
    public double MaxAbsUyMm { get; init; }

    [JsonPropertyName("max_abs_uz_mm")]
    public double MaxAbsUzMm { get; init; }

    [JsonPropertyName("controlling_joint_ux")]
    public string? ControllingJointUx { get; init; }

    [JsonPropertyName("controlling_joint_uy")]
    public string? ControllingJointUy { get; init; }

    [JsonPropertyName("drift_x_m")]
    public double? DriftXM { get; init; }

    [JsonPropertyName("drift_y_m")]
    public double? DriftYM { get; init; }

    [JsonPropertyName("drift_ratio_x")]
    public double? DriftRatioX { get; init; }

    [JsonPropertyName("drift_ratio_y")]
    public double? DriftRatioY { get; init; }

    [JsonPropertyName("drift_ratio")]
    public double? DriftRatio { get; init; }

    [JsonPropertyName("torsional_irregularity_eta_x")]
    public double? TorsionalIrregularityEtaX { get; init; }

    [JsonPropertyName("torsional_irregularity_eta_y")]
    public double? TorsionalIrregularityEtaY { get; init; }

    [JsonPropertyName("max_abs_acc_x_g")]
    public double? MaxAbsAccXG { get; init; }

    [JsonPropertyName("max_abs_acc_y_g")]
    public double? MaxAbsAccYG { get; init; }

    [JsonPropertyName("max_abs_acc_z_g")]
    public double? MaxAbsAccZG { get; init; }

    [JsonPropertyName("max_abs_acc_x_mm_s2")]
    public double? MaxAbsAccXMmS2 { get; init; }

    [JsonPropertyName("max_abs_acc_y_mm_s2")]
    public double? MaxAbsAccYMmS2 { get; init; }

    [JsonPropertyName("max_abs_acc_z_mm_s2")]
    public double? MaxAbsAccZMmS2 { get; init; }

    [JsonPropertyName("is_roof")]
    public bool IsRoof { get; init; }
}

public sealed record Sap2000TimeHistoryCaseEnvelopeDto
{
    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }

    [JsonPropertyName("max_base_shear_x_n")]
    public double MaxBaseShearXN { get; init; }

    [JsonPropertyName("max_base_shear_y_n")]
    public double MaxBaseShearYN { get; init; }

    [JsonPropertyName("max_base_axial_z_n")]
    public double MaxBaseAxialZN { get; init; }

    [JsonPropertyName("peak_time_base_shear_x_s")]
    public double? PeakTimeBaseShearXS { get; init; }

    [JsonPropertyName("peak_time_base_shear_y_s")]
    public double? PeakTimeBaseShearYS { get; init; }

    [JsonPropertyName("max_story_drift_ratio_x")]
    public double? MaxStoryDriftRatioX { get; init; }

    [JsonPropertyName("max_story_drift_ratio_y")]
    public double? MaxStoryDriftRatioY { get; init; }

    [JsonPropertyName("max_story_drift_ratio")]
    public double? MaxStoryDriftRatio { get; init; }

    [JsonPropertyName("controlling_drift_story_z_m")]
    public double? ControllingDriftStoryZM { get; init; }

    [JsonPropertyName("controlling_drift_tower")]
    public string? ControllingDriftTower { get; init; }

    [JsonPropertyName("max_roof_abs_acc_x_g")]
    public double? MaxRoofAbsAccXG { get; init; }

    [JsonPropertyName("max_roof_abs_acc_y_g")]
    public double? MaxRoofAbsAccYG { get; init; }

    [JsonPropertyName("max_roof_abs_acc_x_mm_s2")]
    public double? MaxRoofAbsAccXMmS2 { get; init; }

    [JsonPropertyName("max_roof_abs_acc_y_mm_s2")]
    public double? MaxRoofAbsAccYMmS2 { get; init; }

    [JsonPropertyName("max_roof_disp_x_mm")]
    public double? MaxRoofDispXMm { get; init; }

    [JsonPropertyName("max_roof_disp_y_mm")]
    public double? MaxRoofDispYMm { get; init; }
}

public sealed record Sap2000CriticalForcePeakDto
{
    [JsonPropertyName("element_id")]
    public required string ElementId { get; init; }

    [JsonPropertyName("element_kind")]
    public required string ElementKind { get; init; }

    [JsonPropertyName("component")]
    public required string Component { get; init; }

    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }

    [JsonPropertyName("station_m")]
    public double? StationM { get; init; }

    [JsonPropertyName("step_num")]
    public double? StepNum { get; init; }

    [JsonPropertyName("value")]
    public double Value { get; init; }

    [JsonPropertyName("abs_value")]
    public double AbsValue { get; init; }

    [JsonPropertyName("unit")]
    public required string Unit { get; init; }
}

public sealed record Sap2000CriticalElementEnvelopesDto
{
    [JsonPropertyName("included")]
    public bool Included { get; init; } = true;

    [JsonPropertyName("omitted_reason")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OmittedReason { get; init; }

    [JsonPropertyName("frames")]
    public List<Sap2000CriticalForcePeakDto> Frames { get; init; } = [];

    [JsonPropertyName("links")]
    public List<Sap2000CriticalForcePeakDto> Links { get; init; } = [];

    [JsonPropertyName("areas")]
    public List<Sap2000CriticalForcePeakDto> Areas { get; init; } = [];
}

public sealed record Sap2000RawOutputFileRefDto
{
    [JsonPropertyName("path")]
    public required string Path { get; init; }

    [JsonPropertyName("sha256")]
    public required string Sha256 { get; init; }

    [JsonPropertyName("byte_length")]
    public ulong ByteLength { get; init; }

    [JsonPropertyName("row_counts")]
    public Dictionary<string, int> RowCounts { get; init; } = [];
}

public sealed record Sap2000CompactAnalysisSummaryDto
{
    [JsonPropertyName("schema_version")]
    public string SchemaVersion { get; init; } = "cemp.sap2000.analysis_summary.v1";

    [JsonPropertyName("detail_level")]
    public string DetailLevel { get; init; } = "summary";

    [JsonPropertyName("element_forces_included")]
    public bool ElementForcesIncluded { get; init; } = true;

    [JsonPropertyName("omitted_sections")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? OmittedSections { get; init; }

    [JsonPropertyName("solver_and_equilibrium")]
    public required Sap2000SolverEquilibriumSummaryDto SolverAndEquilibrium { get; init; }

    [JsonPropertyName("self_weight_equilibrium")]
    public List<Sap2000StaticEquilibriumEntryDto> SelfWeightEquilibrium { get; init; } = [];

    [JsonPropertyName("modal_table")]
    public List<Sap2000ModalSummaryRowDto> ModalTable { get; init; } = [];

    [JsonPropertyName("story_tower_envelopes")]
    public List<Sap2000StoryTowerEnvelopeRowDto> StoryTowerEnvelopes { get; init; } = [];

    [JsonPropertyName("time_history_envelopes")]
    public List<Sap2000TimeHistoryCaseEnvelopeDto> TimeHistoryEnvelopes { get; init; } = [];

    [JsonPropertyName("critical_element_envelopes")]
    public Sap2000CriticalElementEnvelopesDto CriticalElementEnvelopes { get; init; } = new();

    [JsonPropertyName("raw_output_file")]
    public Sap2000RawOutputFileRefDto? RawOutputFile { get; init; }
}

public sealed record Sap2000RawJointAccAbsRowDto
{
    [JsonPropertyName("joint_name")]
    public required string JointName { get; init; }

    [JsonPropertyName("load_case")]
    public required string LoadCase { get; init; }

    [JsonPropertyName("step_type")]
    public string? StepType { get; init; }

    [JsonPropertyName("step_num")]
    public double StepNum { get; init; }

    [JsonPropertyName("u1")]
    public double U1 { get; init; }

    [JsonPropertyName("u2")]
    public double U2 { get; init; }

    [JsonPropertyName("u3")]
    public double U3 { get; init; }

    [JsonPropertyName("r1")]
    public double R1 { get; init; }

    [JsonPropertyName("r2")]
    public double R2 { get; init; }

    [JsonPropertyName("r3")]
    public double R3 { get; init; }
}

public sealed record Sap2000BuildThFuncDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("times_s")]
    public required List<double> TimesS { get; init; }

    [JsonPropertyName("values_mps2")]
    public required List<double> ValuesMps2 { get; init; }
}

public sealed record Sap2000BuildModalCaseDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("max_modes")]
    public int MaxModes { get; init; } = 12;

    [JsonPropertyName("mass_source_name")]
    public string? MassSourceName { get; init; }
}

public sealed record Sap2000BuildThCaseDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("is_direct_history")]
    public bool IsDirectHistory { get; init; }

    [JsonPropertyName("modal_case_name")]
    public string? ModalCaseName { get; init; }

    [JsonPropertyName("th_func_name")]
    public required string ThFuncName { get; init; }

    [JsonPropertyName("direction_dof")]
    public required string DirectionDof { get; init; } // "U1", "U2", "U3"

    [JsonPropertyName("scale_factor")]
    public double ScaleFactor { get; init; } = 1.0;

    [JsonPropertyName("num_steps")]
    public int NumSteps { get; init; }

    [JsonPropertyName("step_size_s")]
    public double StepSizeS { get; init; }

    [JsonPropertyName("damping_ratio")]
    public double DampingRatio { get; init; } = 0.02;

    [JsonPropertyName("rayleigh_alpha")]
    public double? RayleighAlpha { get; init; }

    [JsonPropertyName("rayleigh_beta")]
    public double? RayleighBeta { get; init; }
}

public sealed record Sap2000BuildNodalForceDto
{
    [JsonPropertyName("joint_name")]
    public required string JointName { get; init; }

    [JsonPropertyName("load_pattern")]
    public required string LoadPattern { get; init; }

    [JsonPropertyName("fx_n")]
    public double FxN { get; init; }

    [JsonPropertyName("fy_n")]
    public double FyN { get; init; }

    [JsonPropertyName("fz_n")]
    public double FzN { get; init; }
}

public sealed record Sap2000BuildGroupAssignDto
{
    [JsonPropertyName("group_name")]
    public required string GroupName { get; init; }

    [JsonPropertyName("joint_names")]
    public List<string> JointNames { get; init; } = [];
}

public sealed record Sap2000BuildRsFuncDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("periods_s")]
    public List<double> PeriodsS { get; init; } = [];

    [JsonPropertyName("values_g")]
    public List<double> ValuesG { get; init; } = [];

    [JsonPropertyName("func_damp")]
    public double FuncDamp { get; init; } = 0.02;
}

public sealed record Sap2000BuildRsCaseDto
{
    [JsonPropertyName("name")]
    public required string Name { get; init; }

    [JsonPropertyName("modal_case_name")]
    public string? ModalCaseName { get; init; }

    [JsonPropertyName("rs_func_name")]
    public required string RsFuncName { get; init; }

    [JsonPropertyName("direction_dof")]
    public required string DirectionDof { get; init; } // "U1", "U2", "U3"

    [JsonPropertyName("scale_factor")]
    public double ScaleFactor { get; init; } = 9.80665;

    [JsonPropertyName("modal_comb_type")]
    public int ModalCombType { get; init; } = 1; // 1=CQC, 2=SRSS

    [JsonPropertyName("damping_ratio")]
    public double DampingRatio { get; init; } = 0.02;

    [JsonPropertyName("dir_comb_type")]
    public int DirCombType { get; init; } = 1; // 1=SRSS, 2=ABS
}

public sealed record Sap2000ModelBuildSpecDto
{
    [JsonPropertyName("suppress_automatic_element_mass")]
    public bool SuppressAutomaticElementMass { get; init; }

    [JsonPropertyName("rigid_body_joint_groups")]
    public List<List<string>> RigidBodyJointGroups { get; init; } = [];

    [JsonPropertyName("diaphragm_groups")]
    public List<Sap2000DiaphragmGroupDto> DiaphragmGroups { get; init; } = [];

    [JsonPropertyName("merge_tol_m")]
    public double MergeTolM { get; init; } = 1.0e-4;

    [JsonPropertyName("materials")]
    public List<Sap2000MaterialDto> Materials { get; init; } = [];

    [JsonPropertyName("frame_sections")]
    public List<Sap2000FrameSectionDto> FrameSections { get; init; } = [];

    [JsonPropertyName("area_sections")]
    public List<Sap2000AreaSectionDto> AreaSections { get; init; } = [];

    [JsonPropertyName("link_properties")]
    public List<Sap2000LinkPropertyDto> LinkProperties { get; init; } = [];

    [JsonPropertyName("joints")]
    public List<Sap2000JointDto> Joints { get; init; } = [];

    [JsonPropertyName("frames")]
    public List<Sap2000FrameDto> Frames { get; init; } = [];

    [JsonPropertyName("areas")]
    public List<Sap2000AreaDto> Areas { get; init; } = [];

    [JsonPropertyName("links")]
    public List<Sap2000LinkDto> Links { get; init; } = [];

    [JsonPropertyName("load_patterns")]
    public List<Sap2000LoadPatternDto> LoadPatterns { get; init; } = [];

    [JsonPropertyName("nodal_forces")]
    public List<Sap2000BuildNodalForceDto> NodalForces { get; init; } = [];

    [JsonPropertyName("frame_distributed_loads")]
    public List<Sap2000BuildFrameDistributedLoadDto> FrameDistributedLoads { get; init; } = [];

    [JsonPropertyName("frame_point_loads")]
    public List<Sap2000BuildFramePointLoadDto> FramePointLoads { get; init; } = [];

    [JsonPropertyName("area_uniform_loads")]
    public List<Sap2000BuildAreaUniformLoadDto> AreaUniformLoads { get; init; } = [];

    [JsonPropertyName("mass_sources")]
    public List<Sap2000MassSourceDto> MassSources { get; init; } = [];

    [JsonPropertyName("load_combos")]
    public List<Sap2000LoadComboDto> LoadCombos { get; init; } = [];

    [JsonPropertyName("modal_cases")]
    public List<Sap2000BuildModalCaseDto> ModalCases { get; init; } = [];

    [JsonPropertyName("th_functions")]
    public List<Sap2000BuildThFuncDto> ThFunctions { get; init; } = [];

    [JsonPropertyName("th_cases")]
    public List<Sap2000BuildThCaseDto> ThCases { get; init; } = [];

    [JsonPropertyName("groups")]
    public List<Sap2000BuildGroupAssignDto> Groups { get; init; } = [];

    [JsonPropertyName("rs_functions")]
    public List<Sap2000BuildRsFuncDto> RsFunctions { get; init; } = [];

    [JsonPropertyName("rs_cases")]
    public List<Sap2000BuildRsCaseDto> RsCases { get; init; } = [];

    [JsonPropertyName("filtered_non_structural_contours")]
    public List<string> FilteredNonStructuralContours { get; init; } = [];
}

public sealed record Sap2000ModelApplyRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("spec")]
    public required Sap2000ModelBuildSpecDto Spec { get; init; }

    [JsonPropertyName("dry_run")]
    public bool DryRun { get; init; } = false;

    [JsonPropertyName("overwrite")]
    public bool Overwrite { get; init; } = false;
}

public sealed record Sap2000ModelApplyResponse
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }

    [JsonPropertyName("program_version")]
    public string? ProgramVersion { get; init; }

    [JsonPropertyName("oapi_version")]
    public double? OapiVersion { get; init; }

    [JsonPropertyName("sdb_sha256_after")]
    public string? SdbSha256After { get; init; }

    [JsonPropertyName("joint_count")]
    public int JointCount { get; init; }

    [JsonPropertyName("frame_count")]
    public int FrameCount { get; init; }

    [JsonPropertyName("area_count")]
    public int AreaCount { get; init; }

    [JsonPropertyName("link_count")]
    public int LinkCount { get; init; }

    [JsonPropertyName("diaphragm_group_count")]
    public int DiaphragmGroupCount { get; init; }

    [JsonPropertyName("modal_case_count")]
    public int ModalCaseCount { get; init; }

    [JsonPropertyName("th_case_count")]
    public int ThCaseCount { get; init; }

    [JsonPropertyName("rs_case_count")]
    public int RsCaseCount { get; init; }

    [JsonPropertyName("merge_tol_m")]
    public double MergeTolM { get; init; }
}

public sealed record Sap2000TableQueryRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("table_key")]
    public required string TableKey { get; init; }

    [JsonPropertyName("group_name")]
    public string GroupName { get; init; } = "All";

    [JsonPropertyName("offset")]
    public int Offset { get; init; } = 0;

    [JsonPropertyName("page_size")]
    public int PageSize { get; init; } = 100;
}

public sealed record Sap2000TableQueryResponse
{
    [JsonPropertyName("table_key")]
    public required string TableKey { get; init; }

    [JsonPropertyName("field_keys")]
    public required List<string> FieldKeys { get; init; }

    [JsonPropertyName("rows")]
    public required List<List<string>> Rows { get; init; }

    [JsonPropertyName("total_rows")]
    public int TotalRows { get; init; }

    [JsonPropertyName("returned_rows")]
    public int ReturnedRows { get; init; }

    [JsonPropertyName("status")]
    public required string Status { get; init; }
}

public sealed record Sap2000BuildFrameDistributedLoadDto
{
    [JsonPropertyName("frame_name")]
    public required string FrameName { get; init; }

    [JsonPropertyName("load_pattern")]
    public required string LoadPattern { get; init; }

    [JsonPropertyName("load_type_code")]
    public int LoadTypeCode { get; init; } = 1;

    [JsonPropertyName("dir_code")]
    public int DirCode { get; init; } = 6;

    [JsonPropertyName("dist1")]
    public double Dist1 { get; init; } = 0.0;

    [JsonPropertyName("dist2")]
    public double Dist2 { get; init; } = 1.0;

    [JsonPropertyName("val1_n_per_m")]
    public double Val1NPerM { get; init; }

    [JsonPropertyName("val2_n_per_m")]
    public double Val2NPerM { get; init; }

    [JsonPropertyName("coord_sys")]
    public string CoordSys { get; init; } = "Global";

    [JsonPropertyName("is_rel_dist")]
    public bool IsRelDist { get; init; } = true;

    [JsonPropertyName("replace")]
    public bool Replace { get; init; } = false;
}

public sealed record Sap2000BuildFramePointLoadDto
{
    [JsonPropertyName("frame_name")]
    public required string FrameName { get; init; }

    [JsonPropertyName("load_pattern")]
    public required string LoadPattern { get; init; }

    [JsonPropertyName("load_type_code")]
    public int LoadTypeCode { get; init; } = 1;

    [JsonPropertyName("dir_code")]
    public int DirCode { get; init; } = 6;

    [JsonPropertyName("dist")]
    public double Dist { get; init; } = 0.5;

    [JsonPropertyName("val_n")]
    public double ValN { get; init; }

    [JsonPropertyName("coord_sys")]
    public string CoordSys { get; init; } = "Global";

    [JsonPropertyName("is_rel_dist")]
    public bool IsRelDist { get; init; } = true;

    [JsonPropertyName("replace")]
    public bool Replace { get; init; } = false;
}

public sealed record Sap2000BuildAreaUniformLoadDto
{
    [JsonPropertyName("area_name")]
    public required string AreaName { get; init; }

    [JsonPropertyName("load_pattern")]
    public required string LoadPattern { get; init; }

    [JsonPropertyName("value_n_per_m2")]
    public double ValueNPerM2 { get; init; }

    [JsonPropertyName("dir_code")]
    public int DirCode { get; init; } = 6;

    [JsonPropertyName("coord_sys")]
    public string CoordSys { get; init; } = "Global";

    [JsonPropertyName("replace")]
    public bool Replace { get; init; } = false;
}

public sealed record Sap2000TableQueryIpcRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("table_key")]
    public required string TableKey { get; init; }

    [JsonPropertyName("field_keys")]
    public List<string> FieldKeys { get; init; } = [];

    [JsonPropertyName("group_name")]
    public string GroupName { get; init; } = "All";

    [JsonPropertyName("unit_preset")]
    public string UnitPreset { get; init; } = "kn_meter_c";

    [JsonPropertyName("offset")]
    public int Offset { get; init; } = 0;

    [JsonPropertyName("limit")]
    public int Limit { get; init; } = 100;

    [JsonPropertyName("max_rows_budget")]
    public int? MaxRowsBudget { get; init; }

    [JsonPropertyName("csv_output_path")]
    public string? CsvOutputPath { get; init; }
}

public sealed record Sap2000TableQueryIpcResponse
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("sdb_sha256")]
    public required string SdbSha256 { get; init; }

    [JsonPropertyName("table_key")]
    public required string TableKey { get; init; }

    [JsonPropertyName("unit_preset")]
    public required string UnitPreset { get; init; }

    [JsonPropertyName("field_keys")]
    public required List<string> FieldKeys { get; init; }

    [JsonPropertyName("total_rows")]
    public required int TotalRows { get; init; }

    [JsonPropertyName("offset")]
    public required int Offset { get; init; }

    [JsonPropertyName("has_more")]
    public required bool HasMore { get; init; }

    [JsonPropertyName("truncated")]
    public bool Truncated { get; init; }

    [JsonPropertyName("next_offset")]
    public int? NextOffset { get; init; }

    [JsonPropertyName("native_allocation_ceiling_rows")]
    public int NativeAllocationCeilingRows { get; init; } = 50_000;

    [JsonPropertyName("rows")]
    public required List<Dictionary<string, string>> Rows { get; init; }

    [JsonPropertyName("csv_output_path")]
    public string? CsvOutputPath { get; init; }

    [JsonPropertyName("csv_sha256")]
    public string? CsvSha256 { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("row_source")]
    public required string RowSource { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }
}

public sealed record Sap2000PreservingEditOpDto
{
    [JsonPropertyName("table_key")]
    public required string TableKey { get; init; }

    [JsonPropertyName("object_name")]
    public required string ObjectName { get; init; }

    [JsonPropertyName("field_key")]
    public required string FieldKey { get; init; }

    [JsonPropertyName("new_value")]
    public required string NewValue { get; init; }
}

public sealed record Sap2000PreservingEditIpcRequest
{
    [JsonPropertyName("source_model_file")]
    public required string SourceModelFile { get; init; }

    [JsonPropertyName("target_model_file")]
    public required string TargetModelFile { get; init; }

    [JsonPropertyName("expected_source_sha256")]
    public required string ExpectedSourceSha256 { get; init; }

    [JsonPropertyName("unit_preset")]
    public string UnitPreset { get; init; } = "kn_meter_c";

    [JsonPropertyName("allow_overwrite_target")]
    public bool AllowOverwriteTarget { get; init; } = false;

    [JsonPropertyName("approval_token")]
    public string? ApprovalToken { get; init; }

    [JsonPropertyName("edits")]
    public required List<Sap2000PreservingEditOpDto> Edits { get; init; }
}

public sealed record Sap2000PreservingEditIpcResponse
{
    [JsonPropertyName("source_model_file")]
    public required string SourceModelFile { get; init; }

    [JsonPropertyName("target_model_file")]
    public required string TargetModelFile { get; init; }

    [JsonPropertyName("source_sha256_before")]
    public required string SourceSha256Before { get; init; }

    [JsonPropertyName("source_sha256_after")]
    public required string SourceSha256After { get; init; }

    [JsonPropertyName("target_sha256_after")]
    public required string TargetSha256After { get; init; }

    [JsonPropertyName("source_preserved_unchanged")]
    public required bool SourcePreservedUnchanged { get; init; }

    [JsonPropertyName("staged_working_copy_used")]
    public bool StagedWorkingCopyUsed { get; init; } = true;

    [JsonPropertyName("applied_count")]
    public required int AppliedCount { get; init; }

    [JsonPropertyName("requested_count")]
    public int RequestedCount { get; init; }

    [JsonPropertyName("rejected_count")]
    public int RejectedCount { get; init; }

    [JsonPropertyName("reopened_tables_verified")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? ReopenedTablesVerified { get; init; }

    [JsonPropertyName("results_invalidated")]
    public required bool ResultsInvalidated { get; init; }

    [JsonPropertyName("readback_rows")]
    public required List<Dictionary<string, string>> ReadbackRows { get; init; }

    [JsonPropertyName("import_warnings")]
    public required List<string> ImportWarnings { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }
}

public sealed record Sap2000DesignRunIpcRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("design_kind")]
    public required string DesignKind { get; init; }

    [JsonPropertyName("code_name")]
    public required string CodeName { get; init; }

    [JsonPropertyName("combo_names")]
    public List<string> ComboNames { get; init; } = [];

    [JsonPropertyName("unit_preset")]
    public string UnitPreset { get; init; } = "kn_meter_c";

    [JsonPropertyName("expected_analysis_sha256")]
    public string? ExpectedAnalysisSha256 { get; init; }

    [JsonPropertyName("expected_model_sha256")]
    public string? ExpectedModelSha256 { get; init; }

    [JsonPropertyName("completed_cases")]
    public List<string> CompletedCases { get; init; } = [];
}

public sealed record Sap2000DesignSummaryRowDto
{
    [JsonPropertyName("frame_name")]
    public required string FrameName { get; init; }

    [JsonPropertyName("ratio")]
    public required double Ratio { get; init; }

    [JsonPropertyName("governing_combo")]
    public required string GoverningCombo { get; init; }

    [JsonPropertyName("status")]
    public required string Status { get; init; }

    [JsonPropertyName("location")]
    public required string Location { get; init; }
}

public sealed record Sap2000DesignRunIpcResponse
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("design_kind")]
    public required string DesignKind { get; init; }

    [JsonPropertyName("code_name")]
    public required string CodeName { get; init; }

    [JsonPropertyName("unit_preset")]
    public string UnitPreset { get; init; } = "kn_meter_c";

    [JsonPropertyName("sdb_sha256")]
    public required string SdbSha256 { get; init; }

    [JsonPropertyName("execution_status")]
    public string ExecutionStatus { get; init; } = "executed";

    [JsonPropertyName("readback_status")]
    public string ReadbackStatus { get; init; } = "verified";

    [JsonPropertyName("applied_combos")]
    public List<string> AppliedCombos { get; init; } = [];

    [JsonPropertyName("total_summary_rows")]
    public int TotalSummaryRows { get; init; }

    [JsonPropertyName("truncated")]
    public bool Truncated { get; init; }

    [JsonPropertyName("diagnostics")]
    public List<string> Diagnostics { get; init; } = [];

    [JsonPropertyName("governing_member")]
    public string? GoverningMember { get; init; }

    [JsonPropertyName("governing_ratio")]
    public double? GoverningRatio { get; init; }

    [JsonPropertyName("governing_combo")]
    public string? GoverningCombo { get; init; }

    [JsonPropertyName("summary_rows")]
    public required List<Sap2000DesignSummaryRowDto> SummaryRows { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("evidence_source")]
    public required string EvidenceSource { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }
}

public sealed record Sap2000VariantSpecDto
{
    [JsonPropertyName("variant_id")]
    public required string VariantId { get; init; }

    [JsonPropertyName("target_model_file")]
    public required string TargetModelFile { get; init; }

    [JsonPropertyName("edits")]
    public required List<Sap2000PreservingEditOpDto> Edits { get; init; }

    [JsonPropertyName("cases_to_run")]
    public List<string> CasesToRun { get; init; } = [];
}

public sealed record Sap2000VariantRunIpcRequest
{
    [JsonPropertyName("baseline_model_file")]
    public required string BaselineModelFile { get; init; }

    [JsonPropertyName("expected_baseline_sha256")]
    public required string ExpectedBaselineSha256 { get; init; }

    [JsonPropertyName("unit_preset")]
    public string UnitPreset { get; init; } = "kn_meter_c";

    [JsonPropertyName("variants")]
    public required List<Sap2000VariantSpecDto> Variants { get; init; }
}

public sealed record Sap2000VariantOutcomeDto
{
    [JsonPropertyName("variant_id")]
    public required string VariantId { get; init; }

    [JsonPropertyName("target_model_file")]
    public required string TargetModelFile { get; init; }

    [JsonPropertyName("target_sha256")]
    public required string TargetSha256 { get; init; }

    [JsonPropertyName("solve_status")]
    public required string SolveStatus { get; init; }

    [JsonPropertyName("completed_cases")]
    public required List<string> CompletedCases { get; init; }

    [JsonPropertyName("max_displacement_m")]
    public required double MaxDisplacementM { get; init; }

    [JsonPropertyName("fundamental_period_s")]
    public required double FundamentalPeriodS { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }
}

public sealed record Sap2000VariantRunIpcResponse
{
    [JsonPropertyName("baseline_model_file")]
    public required string BaselineModelFile { get; init; }

    [JsonPropertyName("baseline_sha256_before")]
    public required string BaselineSha256Before { get; init; }

    [JsonPropertyName("baseline_sha256_after")]
    public required string BaselineSha256After { get; init; }

    [JsonPropertyName("baseline_preserved_unchanged")]
    public required bool BaselinePreservedUnchanged { get; init; }

    [JsonPropertyName("outcomes")]
    public required List<Sap2000VariantOutcomeDto> Outcomes { get; init; }

    [JsonPropertyName("is_mock_data")]
    public required bool IsMockData { get; init; }

    [JsonPropertyName("evidence_source")]
    public required string EvidenceSource { get; init; }

    [JsonPropertyName("verification_level")]
    public required string VerificationLevel { get; init; }
}
