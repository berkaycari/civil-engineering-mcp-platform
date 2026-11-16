using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

public static class InspectionConstants
{
    public const int DefaultPageSize = 500;
    public const int MaxPageSize = 2000;
    public const int MaxEntityCap = 10000;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DrawingInspectRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentId { get; set; }

    [JsonPropertyName("page_size")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? PageSize { get; set; }

    [JsonPropertyName("continuation_token")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ContinuationToken { get; set; }

    [JsonPropertyName("entity_cap")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? EntityCap { get; set; }

    [JsonPropertyName("unit_override")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? UnitOverride { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerSummary
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("is_off")]
    public bool IsOff { get; set; }

    [JsonPropertyName("is_frozen")]
    public bool IsFrozen { get; set; }

    [JsonPropertyName("is_locked")]
    public bool IsLocked { get; set; }

    [JsonPropertyName("color_index")]
    public short ColorIndex { get; set; }

    [JsonPropertyName("linetype")]
    public string Linetype { get; set; } = "Continuous";

    [JsonPropertyName("lineweight")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Lineweight { get; set; }

    [JsonPropertyName("is_plotted")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsPlotted { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawLineEntityDto
{
    [JsonPropertyName("start")]
    public double[] Start { get; set; } = [];

    [JsonPropertyName("end")]
    public double[] End { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawCircleEntityDto
{
    [JsonPropertyName("center")]
    public double[] Center { get; set; } = [];

    [JsonPropertyName("radius")]
    public double Radius { get; set; }

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawArcEntityDto
{
    [JsonPropertyName("center")]
    public double[] Center { get; set; } = [];

    [JsonPropertyName("radius")]
    public double Radius { get; set; }

    [JsonPropertyName("start_angle_rad")]
    public double StartAngleRad { get; set; }

    [JsonPropertyName("end_angle_rad")]
    public double EndAngleRad { get; set; }

    [JsonPropertyName("start_point")]
    public double[] StartPoint { get; set; } = [];

    [JsonPropertyName("end_point")]
    public double[] EndPoint { get; set; } = [];

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawPolylineVertexDto
{
    [JsonPropertyName("x")]
    public double X { get; set; }

    [JsonPropertyName("y")]
    public double Y { get; set; }

    [JsonPropertyName("bulge")]
    public double Bulge { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawPolylineEntityDto
{
    [JsonPropertyName("vertices")]
    public List<RawPolylineVertexDto> Vertices { get; set; } = [];

    [JsonPropertyName("is_closed")]
    public bool IsClosed { get; set; }

    [JsonPropertyName("elevation")]
    public double Elevation { get; set; }

    [JsonPropertyName("constant_width")]
    public double ConstantWidth { get; set; }

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawAutoCadEntityDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("type")]
    public string Type { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    [JsonPropertyName("color_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public short? ColorIndex { get; set; }

    [JsonPropertyName("coordinate_space")]
    public string CoordinateSpace { get; set; } = "WCS";

    [JsonPropertyName("line")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawLineEntityDto? Line { get; set; }

    [JsonPropertyName("circle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawCircleEntityDto? Circle { get; set; }

    [JsonPropertyName("arc")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawArcEntityDto? Arc { get; set; }

    [JsonPropertyName("polyline")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawPolylineEntityDto? Polyline { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class UnsupportedEntityDiagnosticDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("type")]
    public string Type { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    [JsonPropertyName("reason_code")]
    public string ReasonCode { get; set; } = string.Empty;

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class InspectionEntityCounts
{
    [JsonPropertyName("total_entities")]
    public int TotalEntities { get; set; }

    [JsonPropertyName("supported_entities")]
    public int SupportedEntities { get; set; }

    [JsonPropertyName("unsupported_entities")]
    public int UnsupportedEntities { get; set; }

    [JsonPropertyName("skipped_entities")]
    public int SkippedEntities { get; set; }

    [JsonPropertyName("counts_by_type")]
    public Dictionary<string, int> CountsByType { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    public bool Reconciles() => TotalEntities == SupportedEntities + UnsupportedEntities + SkippedEntities;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DrawingInspectResponse
{
    [JsonPropertyName("product_name")]
    public string ProductName { get; set; } = string.Empty;

    [JsonPropertyName("product_version")]
    public string ProductVersion { get; set; } = string.Empty;

    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("document_name")]
    public string DocumentName { get; set; } = string.Empty;

    [JsonPropertyName("document_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentPath { get; set; }

    [JsonPropertyName("is_active")]
    public bool IsActive { get; set; }

    [JsonPropertyName("is_read_only")]
    public bool IsReadOnly { get; set; }

    [JsonPropertyName("insunits_code")]
    public int InsunitsCode { get; set; }

    [JsonPropertyName("insunits_name")]
    public string InsunitsName { get; set; } = "Undefined";

    [JsonPropertyName("unit_source")]
    public string UnitSource { get; set; } = "INSUNITS";

    [JsonPropertyName("coordinate_system")]
    public string CoordinateSystem { get; set; } = "WCS";

    [JsonPropertyName("dbmod")]
    public int Dbmod { get; set; }

    [JsonPropertyName("edit_counter")]
    public long EditCounter { get; set; }

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("layers")]
    public List<AutoCadLayerSummary> Layers { get; set; } = [];

    [JsonPropertyName("counts")]
    public InspectionEntityCounts Counts { get; set; } = new();

    [JsonPropertyName("entities")]
    public List<RawAutoCadEntityDto> Entities { get; set; } = [];

    [JsonPropertyName("unsupported_entities")]
    public List<UnsupportedEntityDiagnosticDto> UnsupportedEntities { get; set; } = [];

    [JsonPropertyName("has_more")]
    public bool HasMore { get; set; }

    [JsonPropertyName("continuation_token")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ContinuationToken { get; set; }
}

