using System.Text.Json;
using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

public static class BridgeProtocolConstants
{
    public const string ProtocolId = "cemp.autocad.bridge.v1";
    public const string PluginVersion = "0.1.0";
    public const int DefaultMaxBridgeFrameBytes = 1024 * 1024;
    public const int MaxAllowedBridgeFrameBytes = 16 * 1024 * 1024;

    public const string CmdPing = "bridge.ping";
    public const string CmdDocumentList = "autocad.document.list";
    public const string CmdDrawingInspect = "autocad.drawing.inspect";
    public const string CmdDrawingPreviewChange = "autocad.drawing.preview_change";
    public const string CmdDrawingApplyChange = "autocad.drawing.apply_change";
    public const string CmdDrawingExportDxfCopy = "autocad.drawing.export_dxf_copy";
    public const string CmdDrawingQueryEntities = "autocad.drawing.query_entities";
    public const string CmdAnnotationsAndBlocksInspect = "autocad.drawing.annotations_and_blocks_inspect";
    public const string CmdDrawingEditPreview = "autocad.drawing.edit_preview";
    public const string CmdDrawingEditApply = "autocad.drawing.edit_apply";
    public const string CmdDocumentLifecyclePreview = "autocad.document.preview";
    public const string CmdDocumentLifecycleApply = "autocad.document.apply";
    public const string CmdMeasureAndAnalyze = "autocad.drawing.measure_and_analyze";
    public const string CmdQaAndCompare = "autocad.drawing.qa_and_compare";
    public const string CmdLayerStylePreview = "autocad.layer_style.preview";
    public const string CmdLayerStyleApply = "autocad.layer_style.apply";
    public const string CmdBlockXrefPreview = "autocad.block_xref.preview";
    public const string CmdBlockXrefApply = "autocad.block_xref.apply";
    public const string CmdSelectAndFilter = "autocad.drawing.select_and_filter";
    public const string CmdLayoutViewportPreview = "autocad.layout_viewport.preview";
    public const string CmdLayoutViewportApply = "autocad.layout_viewport.apply";
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadInstanceRecord
{
    [JsonPropertyName("schema_version")]
    public string SchemaVersion { get; set; } = "1.0";

    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("pid")]
    public int Pid { get; set; }

    [JsonPropertyName("process_start_time_utc_filetime")]
    public long ProcessStartTimeUtcFileTime { get; set; }

    [JsonPropertyName("process_start_time_utc")]
    public string ProcessStartTimeUtc { get; set; } = string.Empty;

    [JsonPropertyName("executable_path")]
    public string ExecutablePath { get; set; } = string.Empty;

    [JsonPropertyName("product_name")]
    public string ProductName { get; set; } = "AutoCAD 2027";

    [JsonPropertyName("product_series")]
    public string ProductSeries { get; set; } = "R26.0";

    [JsonPropertyName("product_version")]
    public string ProductVersion { get; set; } = string.Empty;

    [JsonPropertyName("hosted_runtime")]
    public string HostedRuntime { get; set; } = string.Empty;

    [JsonPropertyName("plugin_version")]
    public string PluginVersion { get; set; } = BridgeProtocolConstants.PluginVersion;

    [JsonPropertyName("bridge_protocol_version")]
    public string BridgeProtocolVersion { get; set; } = BridgeProtocolConstants.ProtocolId;

    [JsonPropertyName("pipe_name")]
    public string PipeName { get; set; } = string.Empty;

    [JsonPropertyName("handshake_nonce_hex")]
    public string HandshakeNonceHex { get; set; } = string.Empty;

    public void ValidateSyntax()
    {
        if (SchemaVersion != "1.0")
        {
            throw new ProtocolValidationException("ERR_INVALID_INSTANCE_SCHEMA", $"Unsupported instance record schema '{SchemaVersion}'");
        }
        if (!WorkerProtocolConstants.IsValidIdentifier(InstanceId))
        {
            throw new ProtocolValidationException("ERR_INVALID_INSTANCE_ID", $"Invalid instance_id '{InstanceId}'");
        }
        if (Pid <= 0 || ProcessStartTimeUtcFileTime <= 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_INSTANCE_PID", "Invalid PID or start time in instance record");
        }
        if (string.IsNullOrWhiteSpace(PipeName) || PipeName.Contains('\\') || PipeName.Contains('/'))
        {
            throw new ProtocolValidationException("ERR_INVALID_PIPE_NAME", "PipeName must be a bare local pipe identifier without path separators");
        }
        if (string.IsNullOrWhiteSpace(HandshakeNonceHex) || HandshakeNonceHex.Length != 64)
        {
            throw new ProtocolValidationException("ERR_INVALID_NONCE", "HandshakeNonceHex must be a 64-character hex string (32 bytes)");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DiscoveredInstanceSummary
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("pid")]
    public int Pid { get; set; }

    [JsonPropertyName("process_start_time_utc")]
    public string ProcessStartTimeUtc { get; set; } = string.Empty;

    [JsonPropertyName("executable_path")]
    public string ExecutablePath { get; set; } = string.Empty;

    [JsonPropertyName("product_name")]
    public string ProductName { get; set; } = string.Empty;

    [JsonPropertyName("product_series")]
    public string ProductSeries { get; set; } = string.Empty;

    [JsonPropertyName("product_version")]
    public string ProductVersion { get; set; } = string.Empty;

    [JsonPropertyName("hosted_runtime")]
    public string HostedRuntime { get; set; } = string.Empty;

    [JsonPropertyName("plugin_version")]
    public string PluginVersion { get; set; } = string.Empty;

    [JsonPropertyName("bridge_reachable")]
    public bool BridgeReachable { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class SkippedInstanceDiagnostic
{
    [JsonPropertyName("record_file")]
    public string RecordFile { get; set; } = string.Empty;

    [JsonPropertyName("reason_code")]
    public string ReasonCode { get; set; } = string.Empty;

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class InstanceListRequest
{
    [JsonPropertyName("include_unreachable")]
    public bool IncludeUnreachable { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class InstanceListResponse
{
    [JsonPropertyName("instances")]
    public List<DiscoveredInstanceSummary> Instances { get; set; } = [];

    [JsonPropertyName("skipped_records")]
    public List<SkippedInstanceDiagnostic> SkippedRecords { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DocumentListRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDocumentSummary
{
    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("full_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? FullPath { get; set; }

    [JsonPropertyName("is_active")]
    public bool IsActive { get; set; }

    [JsonPropertyName("is_read_only")]
    public bool IsReadOnly { get; set; }

    [JsonPropertyName("insunits_code")]
    public int InsunitsCode { get; set; }

    [JsonPropertyName("insunits_name")]
    public string InsunitsName { get; set; } = "Undefined";

    [JsonPropertyName("dbmod")]
    public int Dbmod { get; set; }

    [JsonPropertyName("edit_counter")]
    public long EditCounter { get; set; }

    [JsonPropertyName("is_quiescent")]
    public bool IsQuiescent { get; set; }

    [JsonPropertyName("command_in_progress")]
    public string CommandInProgress { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DocumentListResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("active_document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ActiveDocumentId { get; set; }

    [JsonPropertyName("documents")]
    public List<AutoCadDocumentSummary> Documents { get; set; } = [];
}

// -----------------------------------------------------------------------------
// Named Pipe Bridge Wire Frames (Worker Shim <-> In-Process Plugin)
// -----------------------------------------------------------------------------

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class BridgeHandshakeRequest
{
    [JsonPropertyName("protocol_id")]
    public string ProtocolId { get; set; } = BridgeProtocolConstants.ProtocolId;

    [JsonPropertyName("correlation_id")]
    public string CorrelationId { get; set; } = string.Empty;

    [JsonPropertyName("handshake_nonce_hex")]
    public string HandshakeNonceHex { get; set; } = string.Empty;

    [JsonPropertyName("worker_pid")]
    public int WorkerPid { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class BridgeHandshakeResponse
{
    [JsonPropertyName("protocol_id")]
    public string ProtocolId { get; set; } = BridgeProtocolConstants.ProtocolId;

    [JsonPropertyName("correlation_id")]
    public string CorrelationId { get; set; } = string.Empty;

    [JsonPropertyName("accepted")]
    public bool Accepted { get; set; }

    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("plugin_version")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PluginVersion { get; set; }

    [JsonPropertyName("error_code")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ErrorCode { get; set; }

    [JsonPropertyName("error_message")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ErrorMessage { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class BridgeCommandRequest
{
    [JsonPropertyName("protocol_id")]
    public string ProtocolId { get; set; } = BridgeProtocolConstants.ProtocolId;

    [JsonPropertyName("correlation_id")]
    public string CorrelationId { get; set; } = string.Empty;

    [JsonPropertyName("operation_id")]
    public string OperationId { get; set; } = string.Empty;

    [JsonPropertyName("command")]
    public string Command { get; set; } = string.Empty;

    [JsonPropertyName("timeout_ms")]
    public ulong TimeoutMs { get; set; } = 5000;

    [JsonPropertyName("payload")]
    public JsonElement Payload { get; set; }

    public void Validate()
    {
        if (ProtocolId != BridgeProtocolConstants.ProtocolId)
        {
            throw new ProtocolValidationException("ERR_BRIDGE_PROTOCOL_MISMATCH", $"Expected '{BridgeProtocolConstants.ProtocolId}', got '{ProtocolId}'");
        }
        if (!WorkerProtocolConstants.IsValidIdentifier(CorrelationId))
        {
            throw new ProtocolValidationException("ERR_INVALID_CORRELATION_ID", "Invalid correlation_id");
        }
        if (!WorkerProtocolConstants.IsValidIdentifier(OperationId))
        {
            throw new ProtocolValidationException("ERR_INVALID_OPERATION_ID", "Invalid operation_id");
        }
        if (OperationId == CorrelationId)
        {
            throw new ProtocolValidationException("ERR_IDENTICAL_IDS", "operation_id and correlation_id must be distinct");
        }
        if (TimeoutMs == 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_TIMEOUT", "timeout_ms must be > 0");
        }
        if (Command is not (BridgeProtocolConstants.CmdPing
            or BridgeProtocolConstants.CmdDocumentList
            or BridgeProtocolConstants.CmdDrawingInspect
            or BridgeProtocolConstants.CmdDrawingPreviewChange
            or BridgeProtocolConstants.CmdDrawingApplyChange
            or BridgeProtocolConstants.CmdDrawingExportDxfCopy
            or BridgeProtocolConstants.CmdDrawingQueryEntities
            or BridgeProtocolConstants.CmdAnnotationsAndBlocksInspect
            or BridgeProtocolConstants.CmdDrawingEditPreview
            or BridgeProtocolConstants.CmdDrawingEditApply
            or BridgeProtocolConstants.CmdDocumentLifecyclePreview
            or BridgeProtocolConstants.CmdDocumentLifecycleApply
            or BridgeProtocolConstants.CmdMeasureAndAnalyze
            or BridgeProtocolConstants.CmdQaAndCompare
            or BridgeProtocolConstants.CmdLayerStylePreview
            or BridgeProtocolConstants.CmdLayerStyleApply
            or BridgeProtocolConstants.CmdBlockXrefPreview
            or BridgeProtocolConstants.CmdBlockXrefApply
            or BridgeProtocolConstants.CmdSelectAndFilter
            or BridgeProtocolConstants.CmdLayoutViewportPreview
            or BridgeProtocolConstants.CmdLayoutViewportApply))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_BRIDGE_COMMAND", $"Unsupported or forbidden bridge command '{Command}'");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class BridgeCommandResponse
{
    [JsonPropertyName("protocol_id")]
    public string ProtocolId { get; set; } = BridgeProtocolConstants.ProtocolId;

    [JsonPropertyName("correlation_id")]
    public string CorrelationId { get; set; } = string.Empty;

    [JsonPropertyName("operation_id")]
    public string OperationId { get; set; } = string.Empty;

    [JsonPropertyName("command")]
    public string Command { get; set; } = string.Empty;

    [JsonPropertyName("succeeded")]
    public bool Succeeded { get; set; }

    [JsonPropertyName("data")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public JsonElement? Data { get; set; }

    [JsonPropertyName("error")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public StructuredWorkerErrorDto? Error { get; set; }

    [JsonPropertyName("warnings")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Warnings { get; set; }

    [JsonPropertyName("executed_thread_id")]
    public int ExecutedThreadId { get; set; }
}
