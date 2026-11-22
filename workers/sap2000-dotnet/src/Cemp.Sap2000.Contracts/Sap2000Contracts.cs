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
    public const string CapAnalysisPreview = "cemp.sap2000.analysis.run.v1";
    public const string CapResultsExtract = "cemp.sap2000.results.extract.v1";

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
}

public sealed record Sap2000AnalysisRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("load_cases")]
    public List<string>? LoadCases { get; init; }

    [JsonPropertyName("dry_run")]
    public bool DryRun { get; init; } = true;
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
}

public sealed record Sap2000ResultsExtractRequest
{
    [JsonPropertyName("model_file")]
    public required string ModelFile { get; init; }

    [JsonPropertyName("load_combos")]
    public List<string>? LoadCombos { get; init; }

    [JsonPropertyName("unit_preset")]
    public string UnitPreset { get; init; } = "kn_meter_c";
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
}
