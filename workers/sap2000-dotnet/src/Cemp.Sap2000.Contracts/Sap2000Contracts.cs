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

    [JsonPropertyName("materials")]
    public required List<Sap2000MaterialDto> Materials { get; init; }

    [JsonPropertyName("frame_sections")]
    public required List<Sap2000FrameSectionDto> FrameSections { get; init; }

    [JsonPropertyName("area_sections")]
    public required List<Sap2000AreaSectionDto> AreaSections { get; init; }

    [JsonPropertyName("load_patterns")]
    public required List<Sap2000LoadPatternDto> LoadPatterns { get; init; }

    [JsonPropertyName("load_cases")]
    public required List<Sap2000LoadCaseDto> LoadCases { get; init; }

    [JsonPropertyName("load_combos")]
    public required List<Sap2000LoadComboDto> LoadCombos { get; init; }

    [JsonPropertyName("mass_sources")]
    public required List<Sap2000MassSourceDto> MassSources { get; init; }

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

    [JsonPropertyName("modal_period_rows")]
    public List<Sap2000RawModalPeriodRowDto>? ModalPeriodRows { get; init; }

    [JsonPropertyName("mode_shape_rows")]
    public List<Sap2000RawModeShapeRowDto>? ModeShapeRows { get; init; }

    [JsonPropertyName("joint_acc_abs_rows")]
    public List<Sap2000RawJointAccAbsRowDto>? JointAccAbsRows { get; init; }

    [JsonPropertyName("database_tables_cross_check")]
    public Sap2000ResultsDatabaseCrossCheckDto? DatabaseTablesCrossCheck { get; init; }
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

    [JsonPropertyName("merge_tol_m")]
    public double MergeTolM { get; init; } = 1.0e-4;

    [JsonPropertyName("materials")]
    public List<Sap2000MaterialDto> Materials { get; init; } = [];

    [JsonPropertyName("frame_sections")]
    public List<Sap2000FrameSectionDto> FrameSections { get; init; } = [];

    [JsonPropertyName("area_sections")]
    public List<Sap2000AreaSectionDto> AreaSections { get; init; } = [];

    [JsonPropertyName("joints")]
    public List<Sap2000JointDto> Joints { get; init; } = [];

    [JsonPropertyName("frames")]
    public List<Sap2000FrameDto> Frames { get; init; } = [];

    [JsonPropertyName("areas")]
    public List<Sap2000AreaDto> Areas { get; init; } = [];

    [JsonPropertyName("load_patterns")]
    public List<Sap2000LoadPatternDto> LoadPatterns { get; init; } = [];

    [JsonPropertyName("nodal_forces")]
    public List<Sap2000BuildNodalForceDto> NodalForces { get; init; } = [];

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

    [JsonPropertyName("modal_case_count")]
    public int ModalCaseCount { get; init; }

    [JsonPropertyName("th_case_count")]
    public int ThCaseCount { get; init; }

    [JsonPropertyName("rs_case_count")]
    public int RsCaseCount { get; init; }

    [JsonPropertyName("merge_tol_m")]
    public double MergeTolM { get; init; }
}
