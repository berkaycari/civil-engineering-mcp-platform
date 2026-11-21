using System.Text.Json;
using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

public static class WorkerProtocolConstants
{
    public const string ProtocolId = "cemp.worker.ipc";
    public const ushort CurrentMajor = 1;
    public const ushort CurrentMinor = 1;
    public const string FeatureArtifactTransportV1 = "cemp.artifact_transport.v1";
    public const ulong DefaultMaxTransportArtifactBytes = 64UL * 1024UL * 1024UL;
    public const int DefaultMaxFrameBytes = 1024 * 1024;
    public const int MaxAllowedFrameBytes = 16 * 1024 * 1024;
    public const int MaxIdentifierLength = 128;
    public const string WorkerId = "cemp-autocad";

    public const string CapInstanceList = "autocad.instance.list";
    public const string CapDocumentList = "autocad.document.list";
    public const string CapDrawingInspect = "autocad.drawing.inspect";
    public const string CapDrawingPreviewChange = "autocad.drawing.preview_change";
    public const string CapDrawingApplyChange = "autocad.drawing.apply_change";
    public const string CapDrawingExportDxfCopy = "autocad.drawing.export_dxf_copy";
    public const string CapDrawingQueryEntities = "autocad.drawing.query_entities";
    public const string CapAnnotationsAndBlocksInspect = "autocad.drawing.annotations_and_blocks_inspect";
    public const string CapDrawingEditPreview = "autocad.drawing.edit_preview";
    public const string CapDrawingEditApply = "autocad.drawing.edit_apply";
    public const string CapDocumentLifecyclePreview = "autocad.document.preview";
    public const string CapDocumentLifecycleApply = "autocad.document.apply";
    public const string CapDrawingMeasureAndAnalyze = "autocad.drawing.measure_and_analyze";
    public const string CapDrawingQaAndCompare = "autocad.drawing.qa_and_compare";
    public const string CapLayerStylePreview = "autocad.layer_style.preview";
    public const string CapLayerStyleApply = "autocad.layer_style.apply";
    public const string CapBlockXrefPreview = "autocad.block_xref.preview";
    public const string CapBlockXrefApply = "autocad.block_xref.apply";
    public const string CapSelectAndFilter = "autocad.drawing.select_and_filter";
    public const string CapLayoutViewportPreview = "autocad.layout_viewport.preview";
    public const string CapLayoutViewportApply = "autocad.layout_viewport.apply";

    public static bool IsValidIdentifier(string? value)
    {
        if (string.IsNullOrEmpty(value) || value.Length > MaxIdentifierLength)
        {
            return false;
        }

        foreach (char c in value)
        {
            bool valid = (c >= 'a' && c <= 'z')
                || (c >= 'A' && c <= 'Z')
                || (c >= '0' && c <= '9')
                || c is '.' or '_' or '-' or ':';
            if (!valid)
            {
                return false;
            }
        }

        return true;
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ProtocolVersion
{
    [JsonPropertyName("protocol_id")]
    public string ProtocolId { get; set; } = WorkerProtocolConstants.ProtocolId;

    [JsonPropertyName("major")]
    public ushort Major { get; set; } = WorkerProtocolConstants.CurrentMajor;

    [JsonPropertyName("minor")]
    public ushort Minor { get; set; } = WorkerProtocolConstants.CurrentMinor;

    [JsonPropertyName("patch")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public ushort? Patch { get; set; } = 0;

    [JsonPropertyName("revision_meta")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? RevisionMeta { get; set; }

    public static ProtocolVersion Current() => new()
    {
        ProtocolId = WorkerProtocolConstants.ProtocolId,
        Major = WorkerProtocolConstants.CurrentMajor,
        Minor = WorkerProtocolConstants.CurrentMinor,
        Patch = 0
    };

    public void Validate()
    {
        if (ProtocolId != WorkerProtocolConstants.ProtocolId)
        {
            throw new ProtocolValidationException("ERR_INVALID_PROTOCOL_ID", $"Invalid protocol_id '{ProtocolId}'");
        }
        if (Major == 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_MAJOR", "Major version cannot be 0");
        }
        if (RevisionMeta is not null && (string.IsNullOrWhiteSpace(RevisionMeta) || RevisionMeta.Length > WorkerProtocolConstants.MaxIdentifierLength))
        {
            throw new ProtocolValidationException("ERR_INVALID_REVISION_META", "Invalid revision_meta");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ProtocolVersionRange
{
    [JsonPropertyName("protocol_id")]
    public string ProtocolId { get; set; } = WorkerProtocolConstants.ProtocolId;

    [JsonPropertyName("major")]
    public ushort Major { get; set; } = WorkerProtocolConstants.CurrentMajor;

    [JsonPropertyName("min_minor")]
    public ushort MinMinor { get; set; } = 0;

    [JsonPropertyName("max_minor")]
    public ushort MaxMinor { get; set; } = WorkerProtocolConstants.CurrentMinor;

    public void Validate()
    {
        if (ProtocolId != WorkerProtocolConstants.ProtocolId)
        {
            throw new ProtocolValidationException("ERR_INVALID_PROTOCOL_ID", $"Invalid protocol_id '{ProtocolId}'");
        }
        if (Major == 0 || MinMinor > MaxMinor)
        {
            throw new ProtocolValidationException("ERR_INVALID_VERSION_RANGE", "Invalid protocol version range");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class PlatformConstraint
{
    [JsonPropertyName("os")]
    public string Os { get; set; } = "windows";

    [JsonPropertyName("arch")]
    public string Arch { get; set; } = "x86_64";
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTargetVariant
{
    [JsonPropertyName("version_hint")]
    public string? VersionHint { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ApplicationTargetDto
{
    [JsonPropertyName("AutoCad")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadTargetVariant? AutoCad { get; set; }

    public static ApplicationTargetDto ForAutoCad(string? versionHint = null) => new()
    {
        AutoCad = new AutoCadTargetVariant { VersionHint = versionHint }
    };
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class WorkerStartupRequirementsDto
{
    [JsonPropertyName("requires_installed_application")]
    public bool RequiresInstalledApplication { get; set; } = true;

    [JsonPropertyName("required_runtime_version")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? RequiredRuntimeVersion { get; set; } = ".NET 10.0";

    [JsonPropertyName("single_flight_only")]
    public bool SingleFlightOnly { get; set; } = true;

    [JsonPropertyName("max_frame_bytes")]
    public int MaxFrameBytes { get; set; } = WorkerProtocolConstants.DefaultMaxFrameBytes;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class WorkerHealthStatusDto
{
    [JsonPropertyName("state")]
    public string State { get; set; } = "degraded";

    [JsonPropertyName("detail")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Detail { get; set; }

    [JsonPropertyName("reason")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Reason { get; set; }

    public static WorkerHealthStatusDto Healthy(string? detail = null) => new()
    {
        State = "healthy",
        Detail = detail
    };

    public static WorkerHealthStatusDto Degraded(string reason) => new()
    {
        State = "degraded",
        Reason = reason
    };

    public static WorkerHealthStatusDto Unavailable(string reason) => new()
    {
        State = "unavailable",
        Reason = reason
    };
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CapabilityContractDto
{
    [JsonPropertyName("id")]
    public string Id { get; set; } = string.Empty;

    [JsonPropertyName("description")]
    public string Description { get; set; } = string.Empty;

    [JsonPropertyName("required_permission")]
    public string RequiredPermission { get; set; } = "ReadOnly";

    [JsonPropertyName("requires_approval")]
    public bool RequiresApproval { get; set; }

    [JsonPropertyName("supports_preview")]
    public bool SupportsPreview { get; set; }

    [JsonPropertyName("input_schema_id")]
    public string InputSchemaId { get; set; } = string.Empty;

    [JsonPropertyName("output_schema_id")]
    public string OutputSchemaId { get; set; } = string.Empty;

    [JsonPropertyName("idempotency")]
    public string Idempotency { get; set; } = "idempotent_read_only";

    [JsonPropertyName("retry_policy")]
    public string RetryPolicy { get; set; } = "safe_read_only_retry";

    [JsonPropertyName("platform_constraints")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<PlatformConstraint>? PlatformConstraints { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class WorkerDescriptorDto
{
    [JsonPropertyName("worker_id")]
    public string WorkerId { get; set; } = WorkerProtocolConstants.WorkerId;

    [JsonPropertyName("display_name")]
    public string DisplayName { get; set; } = "CEMP AutoCAD .NET Worker Shim";

    [JsonPropertyName("implementation_version")]
    public string ImplementationVersion { get; set; } = "0.1.0";

    [JsonPropertyName("runtime")]
    public string Runtime { get; set; } = "DotNet";

    [JsonPropertyName("target")]
    public ApplicationTargetDto Target { get; set; } = ApplicationTargetDto.ForAutoCad();

    [JsonPropertyName("supported_platforms")]
    public List<PlatformConstraint> SupportedPlatforms { get; set; } =
    [
        new PlatformConstraint { Os = "windows", Arch = "x86_64" }
    ];

    [JsonPropertyName("protocol_range")]
    public ProtocolVersionRange ProtocolRange { get; set; } = new();

    [JsonPropertyName("startup_requirements")]
    public WorkerStartupRequirementsDto StartupRequirements { get; set; } = new();

    [JsonPropertyName("capabilities")]
    public List<CapabilityContractDto> Capabilities { get; set; } = [];

    [JsonPropertyName("health")]
    public WorkerHealthStatusDto Health { get; set; } = WorkerHealthStatusDto.Degraded("No AutoCAD instance attached");
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class HostHandshakePayload
{
    [JsonPropertyName("expected_worker_id")]
    public string ExpectedWorkerId { get; set; } = string.Empty;

    [JsonPropertyName("host_protocol_range")]
    public ProtocolVersionRange HostProtocolRange { get; set; } = new();

    [JsonPropertyName("supported_features")]
    public List<string>? SupportedFeatures { get; set; }

    [JsonPropertyName("max_frame_bytes")]
    public int MaxFrameBytes { get; set; } = WorkerProtocolConstants.DefaultMaxFrameBytes;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class WorkerHelloPayload
{
    [JsonPropertyName("descriptor")]
    public WorkerDescriptorDto Descriptor { get; set; } = new();

    [JsonPropertyName("required_features")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? RequiredFeatures { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class HostHandshakeResponsePayload
{
    [JsonPropertyName("worker_id")]
    public string WorkerId { get; set; } = string.Empty;

    [JsonPropertyName("negotiated_version")]
    public ProtocolVersion NegotiatedVersion { get; set; } = ProtocolVersion.Current();

    [JsonPropertyName("effective_capabilities")]
    public List<string> EffectiveCapabilities { get; set; } = [];

    [JsonPropertyName("max_frame_bytes")]
    public int MaxFrameBytes { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class HandshakeRejectionPayload
{
    [JsonPropertyName("reason_code")]
    public string ReasonCode { get; set; } = string.Empty;

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class HealthQueryPayload
{
    [JsonPropertyName("include_diagnostics")]
    public bool IncludeDiagnostics { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class HealthResponsePayload
{
    [JsonPropertyName("worker_id")]
    public string WorkerId { get; set; } = WorkerProtocolConstants.WorkerId;

    [JsonPropertyName("health")]
    public WorkerHealthStatusDto Health { get; set; } = WorkerHealthStatusDto.Degraded("No AutoCAD instance attached");

    [JsonPropertyName("active_operations")]
    public int ActiveOperations { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class OperationContextDto
{
    [JsonPropertyName("project_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ProjectId { get; set; }

    [JsonPropertyName("expected_revision")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public ulong? ExpectedRevision { get; set; }

    [JsonPropertyName("preview_token")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PreviewToken { get; set; }

    [JsonPropertyName("target_artifact_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetArtifactPath { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class PermissionContextDto
{
    [JsonPropertyName("granted_scope")]
    public string GrantedScope { get; set; } = "ReadOnly";

    [JsonPropertyName("approved")]
    public bool Approved { get; set; }

    [JsonPropertyName("approval_reference")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ApprovalReference { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class OperationDeadlineDto
{
    [JsonPropertyName("timeout_ms")]
    public ulong TimeoutMs { get; set; }

    [JsonPropertyName("cancellation_grace_ms")]
    public ulong CancellationGraceMs { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class StructuredWorkerErrorDto
{
    [JsonPropertyName("code")]
    public string Code { get; set; } = string.Empty;

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;

    [JsonPropertyName("retryable")]
    public bool Retryable { get; set; }

    [JsonPropertyName("details")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public JsonElement? Details { get; set; }

    public static StructuredWorkerErrorDto Create(string code, string message, bool retryable = false) => new()
    {
        Code = code,
        Message = message,
        Retryable = retryable
    };
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ArtifactFileRefDto
{
    [JsonPropertyName("artifact_id")]
    public string ArtifactId { get; set; } = string.Empty;

    [JsonPropertyName("media_type")]
    public string MediaType { get; set; } = "application/json";

    [JsonPropertyName("relative_path")]
    public string RelativePath { get; set; } = string.Empty;

    [JsonPropertyName("byte_length")]
    public ulong ByteLength { get; set; }

    [JsonPropertyName("sha256")]
    public string Sha256 { get; set; } = string.Empty;

    [JsonPropertyName("direction")]
    public string Direction { get; set; } = "worker_output_to_host";

    [JsonPropertyName("request_operation_id")]
    public string RequestOperationId { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AuthorizedOutputSlotDto
{
    [JsonPropertyName("artifact_id")]
    public string ArtifactId { get; set; } = string.Empty;

    [JsonPropertyName("media_type")]
    public string MediaType { get; set; } = "application/json";

    [JsonPropertyName("relative_path")]
    public string RelativePath { get; set; } = string.Empty;

    [JsonPropertyName("max_byte_length")]
    public ulong MaxByteLength { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class VersionedOperationRequestDto
{
    [JsonPropertyName("capability_id")]
    public string CapabilityId { get; set; } = string.Empty;

    [JsonPropertyName("operation_context")]
    public OperationContextDto OperationContext { get; set; } = new();

    [JsonPropertyName("permission_context")]
    public PermissionContextDto PermissionContext { get; set; } = new();

    [JsonPropertyName("deadline")]
    public OperationDeadlineDto Deadline { get; set; } = new();

    [JsonPropertyName("payload")]
    public JsonElement Payload { get; set; }

    [JsonPropertyName("artifact_root")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ArtifactRoot { get; set; }

    [JsonPropertyName("input_artifacts")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<ArtifactFileRefDto>? InputArtifacts { get; set; }

    [JsonPropertyName("output_slots")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AuthorizedOutputSlotDto>? OutputSlots { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class VersionedOperationResponseDto
{
    [JsonPropertyName("capability_id")]
    public string CapabilityId { get; set; } = string.Empty;

    [JsonPropertyName("state")]
    public string State { get; set; } = "succeeded";

    [JsonPropertyName("data")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public JsonElement? Data { get; set; }

    [JsonPropertyName("error")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public StructuredWorkerErrorDto? Error { get; set; }

    [JsonPropertyName("warnings")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Warnings { get; set; }

    [JsonPropertyName("verification_level")]
    public string VerificationLevel { get; set; } = "ContractVerified";

    [JsonPropertyName("evidence_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? EvidenceSha256 { get; set; }

    [JsonPropertyName("output_artifacts")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<ArtifactFileRefDto>? OutputArtifacts { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class OperationProgressPayload
{
    [JsonPropertyName("capability_id")]
    public string CapabilityId { get; set; } = string.Empty;

    [JsonPropertyName("state")]
    public string State { get; set; } = "running";

    [JsonPropertyName("percent_complete")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public byte? PercentComplete { get; set; }

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CancellationRequestPayload
{
    [JsonPropertyName("reason")]
    public string Reason { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CancellationAckPayload
{
    [JsonPropertyName("state")]
    public string State { get; set; } = "cancelled";

    [JsonPropertyName("external_side_effects_possible")]
    public bool ExternalSideEffectsPossible { get; set; }

    [JsonPropertyName("detail")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Detail { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class OperationStatusQueryPayload
{
    [JsonPropertyName("capability_id")]
    public string CapabilityId { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class OperationStatusResponsePayload
{
    [JsonPropertyName("capability_id")]
    public string CapabilityId { get; set; } = string.Empty;

    [JsonPropertyName("state")]
    public string State { get; set; } = "succeeded";

    [JsonPropertyName("verification_level")]
    public string VerificationLevel { get; set; } = "ContractVerified";

    [JsonPropertyName("evidence_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? EvidenceSha256 { get; set; }

    [JsonPropertyName("detail")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Detail { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ShutdownRequestPayload
{
    [JsonPropertyName("reason")]
    public string Reason { get; set; } = string.Empty;

    [JsonPropertyName("grace_period_ms")]
    public ulong GracePeriodMs { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ShutdownAckPayload
{
    [JsonPropertyName("worker_id")]
    public string WorkerId { get; set; } = WorkerProtocolConstants.WorkerId;

    [JsonPropertyName("clean_exit")]
    public bool CleanExit { get; set; } = true;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class WorkerMessageDto
{
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = string.Empty;

    [JsonPropertyName("body")]
    public JsonElement Body { get; set; }

    public static WorkerMessageDto Create<T>(string kind, T body)
    {
        return new WorkerMessageDto
        {
            Kind = kind,
            Body = JsonSerializer.SerializeToElement(body, JsonFraming.DefaultOptions)
        };
    }

    public bool RequiresOperationId() => Kind is
        "operation_request" or
        "operation_response" or
        "operation_progress" or
        "cancellation_request" or
        "cancellation_ack" or
        "operation_status_query" or
        "operation_status_response";
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class WorkerMessageEnvelopeDto
{
    [JsonPropertyName("protocol_version")]
    public ProtocolVersion ProtocolVersion { get; set; } = ProtocolVersion.Current();

    [JsonPropertyName("correlation_id")]
    public string CorrelationId { get; set; } = string.Empty;

    [JsonPropertyName("operation_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OperationId { get; set; }

    [JsonPropertyName("timestamp_utc")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TimestampUtc { get; set; }

    [JsonPropertyName("required_extensions")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? RequiredExtensions { get; set; }

    [JsonPropertyName("extensions")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, JsonElement>? Extensions { get; set; }

    [JsonPropertyName("message")]
    public WorkerMessageDto Message { get; set; } = new();

    public void Validate()
    {
        ProtocolVersion.Validate();
        if (!WorkerProtocolConstants.IsValidIdentifier(CorrelationId))
        {
            throw new ProtocolValidationException("ERR_INVALID_CORRELATION_ID", $"Invalid correlation_id '{CorrelationId}'");
        }

        if (OperationId is not null)
        {
            if (!WorkerProtocolConstants.IsValidIdentifier(OperationId))
            {
                throw new ProtocolValidationException("ERR_INVALID_OPERATION_ID", $"Invalid operation_id '{OperationId}'");
            }
            if (OperationId == CorrelationId)
            {
                throw new ProtocolValidationException("ERR_IDENTICAL_IDS", "operation_id and correlation_id must be distinct");
            }
        }
        else if (Message.RequiresOperationId())
        {
            throw new ProtocolValidationException("ERR_MISSING_OPERATION_ID", $"Missing operation_id for '{Message.Kind}'");
        }

        if (RequiredExtensions is { Count: > 0 })
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_EXTENSION", $"Unsupported required extension '{RequiredExtensions[0]}'");
        }
    }
}

public sealed class ProtocolValidationException : Exception
{
    public string ErrorCode { get; }

    public ProtocolValidationException(string errorCode, string message)
        : base(message)
    {
        ErrorCode = errorCode;
    }
}
