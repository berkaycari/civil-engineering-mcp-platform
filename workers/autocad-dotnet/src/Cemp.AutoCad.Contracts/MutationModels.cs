using System.Text.Json;
using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

public static class MutationConstants
{
    public const int MaxBatchOperations = 1000;
    public const int MaxReassignHandlesPerBatch = 1000;
    public const int MaxLayerNameLength = 255;
    public const double MinGeometricCoordinate = -1e9;
    public const double MaxGeometricCoordinate = 1e9;
    public const double MinRadius = 1e-6;
    public const double MaxRadius = 1e9;
    public const double GeometricTolerance = 1e-9;
    public const int DefaultTokenLifetimeMinutes = 5;

    public static readonly char[] ForbiddenLayerCharacters = ['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', '='];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CreateLayerMutationDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("color_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? ColorIndex { get; set; }

    [JsonPropertyName("linetype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Linetype { get; set; }

    [JsonPropertyName("lineweight")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Lineweight { get; set; }

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(Name))
        {
            throw new ProtocolValidationException("ERR_INVALID_LAYER_NAME", "Layer name cannot be empty or whitespace.");
        }
        if (Name.Length > MutationConstants.MaxLayerNameLength)
        {
            throw new ProtocolValidationException("ERR_INVALID_LAYER_NAME", $"Layer name exceeds max length {MutationConstants.MaxLayerNameLength}.");
        }
        if (Name.IndexOfAny(MutationConstants.ForbiddenLayerCharacters) >= 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_LAYER_NAME", $"Layer name '{Name}' contains forbidden AutoCAD characters (<>/\\\":;?*|=).");
        }
        if (ColorIndex.HasValue && (ColorIndex.Value < 1 || ColorIndex.Value > 255))
        {
            throw new ProtocolValidationException("ERR_INVALID_COLOR_INDEX", $"AutoCAD Color Index (ACI) must be between 1 and 255; got {ColorIndex.Value}.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CreateLineMutationDto
{
    [JsonPropertyName("start")]
    public double[] Start { get; set; } = [];

    [JsonPropertyName("end")]
    public double[] End { get; set; } = [];

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    public void Validate()
    {
        if (Start is null || Start.Length < 2 || Start.Length > 3)
        {
            throw new ProtocolValidationException("ERR_INVALID_LINE_COORDINATES", "Line start coordinate must have 2 or 3 elements.");
        }
        if (End is null || End.Length < 2 || End.Length > 3)
        {
            throw new ProtocolValidationException("ERR_INVALID_LINE_COORDINATES", "Line end coordinate must have 2 or 3 elements.");
        }
        foreach (double v in Start)
        {
            if (double.IsNaN(v) || double.IsInfinity(v) || v < MutationConstants.MinGeometricCoordinate || v > MutationConstants.MaxGeometricCoordinate)
            {
                throw new ProtocolValidationException("ERR_INVALID_LINE_COORDINATES", $"Line start coordinate '{v}' is non-finite or out of range.");
            }
        }
        foreach (double v in End)
        {
            if (double.IsNaN(v) || double.IsInfinity(v) || v < MutationConstants.MinGeometricCoordinate || v > MutationConstants.MaxGeometricCoordinate)
            {
                throw new ProtocolValidationException("ERR_INVALID_LINE_COORDINATES", $"Line end coordinate '{v}' is non-finite or out of range.");
            }
        }
        double dx = End[0] - Start[0];
        double dy = End[1] - Start[1];
        double dz = (End.Length > 2 ? End[2] : 0.0) - (Start.Length > 2 ? Start[2] : 0.0);
        double distSq = dx * dx + dy * dy + dz * dz;
        if (distSq < MutationConstants.GeometricTolerance * MutationConstants.GeometricTolerance)
        {
            throw new ProtocolValidationException("ERR_DEGENERATE_LINE", "Line start and end points must be distinct; length is effectively zero.");
        }
        if (string.IsNullOrWhiteSpace(Layer))
        {
            throw new ProtocolValidationException("ERR_INVALID_LAYER_NAME", "Line layer cannot be empty.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CreateCircleMutationDto
{
    [JsonPropertyName("center")]
    public double[] Center { get; set; } = [];

    [JsonPropertyName("radius")]
    public double Radius { get; set; }

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    public void Validate()
    {
        if (Center is null || Center.Length < 2 || Center.Length > 3)
        {
            throw new ProtocolValidationException("ERR_INVALID_CIRCLE_CENTER", "Circle center coordinate must have 2 or 3 elements.");
        }
        foreach (double v in Center)
        {
            if (double.IsNaN(v) || double.IsInfinity(v) || v < MutationConstants.MinGeometricCoordinate || v > MutationConstants.MaxGeometricCoordinate)
            {
                throw new ProtocolValidationException("ERR_INVALID_CIRCLE_CENTER", $"Circle center coordinate '{v}' is non-finite or out of range.");
            }
        }
        if (double.IsNaN(Radius) || double.IsInfinity(Radius) || Radius < MutationConstants.MinRadius || Radius > MutationConstants.MaxRadius)
        {
            throw new ProtocolValidationException("ERR_INVALID_CIRCLE_RADIUS", $"Circle radius '{Radius}' must be positive, finite, and in range [{MutationConstants.MinRadius}, {MutationConstants.MaxRadius}].");
        }
        if (string.IsNullOrWhiteSpace(Layer))
        {
            throw new ProtocolValidationException("ERR_INVALID_LAYER_NAME", "Circle layer cannot be empty.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CreateArcMutationDto
{
    [JsonPropertyName("center")]
    public double[] Center { get; set; } = [];

    [JsonPropertyName("radius")]
    public double Radius { get; set; }

    [JsonPropertyName("start_angle_rad")]
    public double StartAngleRad { get; set; }

    [JsonPropertyName("end_angle_rad")]
    public double EndAngleRad { get; set; }

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    public void Validate()
    {
        if (Center is null || Center.Length < 2 || Center.Length > 3)
        {
            throw new ProtocolValidationException("ERR_INVALID_ARC_CENTER", "Arc center coordinate must have 2 or 3 elements.");
        }
        foreach (double v in Center)
        {
            if (double.IsNaN(v) || double.IsInfinity(v) || v < MutationConstants.MinGeometricCoordinate || v > MutationConstants.MaxGeometricCoordinate)
            {
                throw new ProtocolValidationException("ERR_INVALID_ARC_CENTER", $"Arc center coordinate '{v}' is non-finite or out of range.");
            }
        }
        if (double.IsNaN(Radius) || double.IsInfinity(Radius) || Radius < MutationConstants.MinRadius || Radius > MutationConstants.MaxRadius)
        {
            throw new ProtocolValidationException("ERR_INVALID_ARC_RADIUS", $"Arc radius '{Radius}' must be positive, finite, and in range [{MutationConstants.MinRadius}, {MutationConstants.MaxRadius}].");
        }
        if (double.IsNaN(StartAngleRad) || double.IsInfinity(StartAngleRad) || double.IsNaN(EndAngleRad) || double.IsInfinity(EndAngleRad))
        {
            throw new ProtocolValidationException("ERR_INVALID_ARC_ANGLES", "Arc angles must be finite.");
        }
        if (Math.Abs(StartAngleRad - EndAngleRad) < MutationConstants.GeometricTolerance)
        {
            throw new ProtocolValidationException("ERR_DEGENERATE_ARC", "Arc start_angle_rad and end_angle_rad cannot be identical; use a Circle instead.");
        }
        if (string.IsNullOrWhiteSpace(Layer))
        {
            throw new ProtocolValidationException("ERR_INVALID_LAYER_NAME", "Arc layer cannot be empty.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class PolylineVertexMutationDto
{
    [JsonPropertyName("x")]
    public double X { get; set; }

    [JsonPropertyName("y")]
    public double Y { get; set; }

    [JsonPropertyName("bulge")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Bulge { get; set; }

    public void Validate()
    {
        if (double.IsNaN(X) || double.IsInfinity(X) || X < MutationConstants.MinGeometricCoordinate || X > MutationConstants.MaxGeometricCoordinate)
        {
            throw new ProtocolValidationException("ERR_INVALID_VERTEX_COORDINATE", $"Polyline vertex X '{X}' is non-finite or out of range.");
        }
        if (double.IsNaN(Y) || double.IsInfinity(Y) || Y < MutationConstants.MinGeometricCoordinate || Y > MutationConstants.MaxGeometricCoordinate)
        {
            throw new ProtocolValidationException("ERR_INVALID_VERTEX_COORDINATE", $"Polyline vertex Y '{Y}' is non-finite or out of range.");
        }
        if (Bulge.HasValue && (double.IsNaN(Bulge.Value) || double.IsInfinity(Bulge.Value)))
        {
            throw new ProtocolValidationException("ERR_INVALID_VERTEX_BULGE", "Polyline vertex bulge must be finite.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CreatePolylineMutationDto
{
    [JsonPropertyName("vertices")]
    public List<PolylineVertexMutationDto> Vertices { get; set; } = [];

    [JsonPropertyName("is_closed")]
    public bool IsClosed { get; set; }

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    public void Validate()
    {
        if (Vertices is null || Vertices.Count < 2)
        {
            throw new ProtocolValidationException("ERR_INVALID_POLYLINE_VERTICES", "Polyline must have at least 2 vertices.");
        }
        foreach (PolylineVertexMutationDto v in Vertices)
        {
            v.Validate();
        }
        if (string.IsNullOrWhiteSpace(Layer))
        {
            throw new ProtocolValidationException("ERR_INVALID_LAYER_NAME", "Polyline layer cannot be empty.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ReassignLayerMutationDto
{
    [JsonPropertyName("handles")]
    public List<string> Handles { get; set; } = [];

    [JsonPropertyName("target_layer")]
    public string TargetLayer { get; set; } = "0";

    public void Validate()
    {
        if (Handles is null || Handles.Count == 0)
        {
            throw new ProtocolValidationException("ERR_EMPTY_HANDLES", "Handles list for layer reassignment cannot be empty.");
        }
        if (Handles.Count > MutationConstants.MaxReassignHandlesPerBatch)
        {
            throw new ProtocolValidationException("ERR_EXCESSIVE_HANDLES", $"Handles list ({Handles.Count}) exceeds maximum allowed ({MutationConstants.MaxReassignHandlesPerBatch}).");
        }
        foreach (string h in Handles)
        {
            if (string.IsNullOrWhiteSpace(h))
            {
                throw new ProtocolValidationException("ERR_INVALID_HANDLE", "Handle cannot be null or whitespace.");
            }
        }
        if (string.IsNullOrWhiteSpace(TargetLayer))
        {
            throw new ProtocolValidationException("ERR_INVALID_LAYER_NAME", "Target layer for reassignment cannot be empty.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DrawingMutationBatchDto
{
    [JsonPropertyName("layers")]
    public List<CreateLayerMutationDto> Layers { get; set; } = [];

    [JsonPropertyName("lines")]
    public List<CreateLineMutationDto> Lines { get; set; } = [];

    [JsonPropertyName("circles")]
    public List<CreateCircleMutationDto> Circles { get; set; } = [];

    [JsonPropertyName("arcs")]
    public List<CreateArcMutationDto> Arcs { get; set; } = [];

    [JsonPropertyName("polylines")]
    public List<CreatePolylineMutationDto> Polylines { get; set; } = [];

    [JsonPropertyName("layer_reassignments")]
    public List<ReassignLayerMutationDto> LayerReassignments { get; set; } = [];

    [JsonIgnore]
    public int TotalOperationsCount =>
        Layers.Count + Lines.Count + Circles.Count + Arcs.Count + Polylines.Count + LayerReassignments.Count;

    public void Validate()
    {
        if (TotalOperationsCount == 0)
        {
            throw new ProtocolValidationException("ERR_EMPTY_MUTATION_BATCH", "Drawing mutation batch must contain at least one operation.");
        }
        if (TotalOperationsCount > MutationConstants.MaxBatchOperations)
        {
            throw new ProtocolValidationException("ERR_BATCH_LIMIT_EXCEEDED", $"Mutation batch contains {TotalOperationsCount} operations, exceeding limit {MutationConstants.MaxBatchOperations}.");
        }

        foreach (CreateLayerMutationDto layer in Layers)
        {
            layer.Validate();
        }
        foreach (CreateLineMutationDto line in Lines)
        {
            line.Validate();
        }
        foreach (CreateCircleMutationDto circle in Circles)
        {
            circle.Validate();
        }
        foreach (CreateArcMutationDto arc in Arcs)
        {
            arc.Validate();
        }
        foreach (CreatePolylineMutationDto poly in Polylines)
        {
            poly.Validate();
        }
        int totalHandles = 0;
        foreach (ReassignLayerMutationDto reassign in LayerReassignments)
        {
            reassign.Validate();
            totalHandles += reassign.Handles.Count;
            if (totalHandles > MutationConstants.MaxReassignHandlesPerBatch)
            {
                throw new ProtocolValidationException("ERR_EXCESSIVE_HANDLES", $"Total handles across reassignments exceeds limit {MutationConstants.MaxReassignHandlesPerBatch}.");
            }
        }
    }
}

// -----------------------------------------------------------------------------
// Preview Workflow Request / Response DTOs
// -----------------------------------------------------------------------------

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DrawingPreviewRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentId { get; set; }

    [JsonPropertyName("project_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ProjectId { get; set; }

    [JsonPropertyName("project_revision")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ProjectRevision { get; set; }

    [JsonPropertyName("unit_override")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? UnitOverride { get; set; }

    [JsonPropertyName("batch")]
    public DrawingMutationBatchDto Batch { get; set; } = new();

    public void Validate()
    {
        Batch.Validate();
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DrawingPreviewResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("document_name")]
    public string DocumentName { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("dbmod")]
    public int Dbmod { get; set; }

    [JsonPropertyName("edit_counter")]
    public long EditCounter { get; set; }

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("token_expires_utc")]
    public string TokenExpiresUtc { get; set; } = string.Empty;

    [JsonPropertyName("planned_operations_count")]
    public int PlannedOperationsCount { get; set; }

    [JsonPropertyName("operations_summary")]
    public List<string> OperationsSummary { get; set; } = [];

    [JsonPropertyName("diff_summary")]
    public string DiffSummary { get; set; } = string.Empty;

    [JsonPropertyName("warnings")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Warnings { get; set; }
}

// -----------------------------------------------------------------------------
// Apply Workflow Request / Response DTOs
// -----------------------------------------------------------------------------

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DrawingApplyRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("project_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ProjectId { get; set; }

    [JsonPropertyName("project_revision")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ProjectRevision { get; set; }

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("approved")]
    public bool Approved { get; set; }

    [JsonPropertyName("approval_reference")]
    public string ApprovalReference { get; set; } = string.Empty;

    [JsonPropertyName("batch")]
    public DrawingMutationBatchDto Batch { get; set; } = new();

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(DocumentId))
        {
            throw new ProtocolValidationException("ERR_INVALID_DOCUMENT_ID", "document_id is required for apply_change.");
        }
        if (string.IsNullOrWhiteSpace(PreviewToken))
        {
            throw new ProtocolValidationException("ERR_MISSING_PREVIEW_TOKEN", "preview_token is required for apply_change.");
        }
        if (!Approved)
        {
            throw new ProtocolValidationException("APPROVAL_REQUIRED", "approved must be true to execute apply_change.");
        }
        if (string.IsNullOrWhiteSpace(ApprovalReference))
        {
            throw new ProtocolValidationException("APPROVAL_REQUIRED", "approval_reference cannot be empty when approved=true.");
        }
        Batch.Validate();
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ReadbackVerificationDto
{
    [JsonPropertyName("verified_created_count")]
    public int VerifiedCreatedCount { get; set; }

    [JsonPropertyName("verified_reassigned_count")]
    public int VerifiedReassignedCount { get; set; }

    [JsonPropertyName("geometry_verified")]
    public bool GeometryVerified { get; set; }

    [JsonPropertyName("details")]
    public List<string> Details { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DrawingApplyResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("transaction_state")]
    public string TransactionState { get; set; } = "committed";

    [JsonPropertyName("created_handles")]
    public Dictionary<string, string> CreatedHandles { get; set; } = [];

    [JsonPropertyName("reassigned_handles")]
    public List<string> ReassignedHandles { get; set; } = [];

    [JsonPropertyName("readback_verification")]
    public ReadbackVerificationDto ReadbackVerification { get; set; } = new();

    [JsonPropertyName("updated_drawing_state_digest")]
    public string UpdatedDrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("updated_dbmod")]
    public int UpdatedDbmod { get; set; }

    [JsonPropertyName("updated_edit_counter")]
    public long UpdatedEditCounter { get; set; }

    [JsonPropertyName("warnings")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Warnings { get; set; }
}

// -----------------------------------------------------------------------------
// Export DXF Copy Request / Response DTOs
// -----------------------------------------------------------------------------

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ExportDxfCopyRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentId { get; set; }

    [JsonPropertyName("target_path")]
    public string TargetPath { get; set; } = string.Empty;

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(TargetPath))
        {
            throw new ProtocolValidationException("ERR_INVALID_TARGET_PATH", "target_path cannot be empty.");
        }
        if (!TargetPath.EndsWith(".dxf", StringComparison.OrdinalIgnoreCase))
        {
            throw new ProtocolValidationException("ERR_INVALID_TARGET_PATH", "target_path must have a .dxf extension.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ExportDxfCopyResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("exported_path")]
    public string ExportedPath { get; set; } = string.Empty;

    [JsonPropertyName("file_size_bytes")]
    public long FileSizeBytes { get; set; }

    [JsonPropertyName("sha256_hex")]
    public string Sha256Hex { get; set; } = string.Empty;
}

