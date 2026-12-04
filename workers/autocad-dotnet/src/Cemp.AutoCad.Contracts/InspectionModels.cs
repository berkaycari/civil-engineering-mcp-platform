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

[JsonConverter(typeof(JsonStringEnumConverter))]
public enum DwgCoverageStatus
{
    NativeDecoded,
    DisplayGeometryOnly,
    KnownMetadataOnly,
    Unavailable,
    Unreadable,
    ExcludedByFilter
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class NestedOccurrenceDto
{
    [JsonPropertyName("document_hash")]
    public string DocumentHash { get; set; } = string.Empty;

    [JsonPropertyName("layout_name")]
    public string LayoutName { get; set; } = "Model";

    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("block_name")]
    public string BlockName { get; set; } = string.Empty;

    [JsonPropertyName("insert_path")]
    public string InsertPath { get; set; } = string.Empty;

    [JsonPropertyName("world_transform_4x4")]
    public double[] WorldTransform4x4 { get; set; } = new double[16];

    [JsonPropertyName("scale_xyz")]
    public double[] ScaleXyz { get; set; } = [1.0, 1.0, 1.0];

    [JsonPropertyName("rotation_rad")]
    public double RotationRad { get; set; }

    [JsonPropertyName("is_nonuniform_scale")]
    public bool IsNonuniformScale { get; set; }

    [JsonPropertyName("is_mirrored")]
    public bool IsMirrored { get; set; }

    [JsonPropertyName("coverage_status")]
    public DwgCoverageStatus CoverageStatus { get; set; } = DwgCoverageStatus.NativeDecoded;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class XrefDependencyStatusDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Path { get; set; }

    [JsonPropertyName("dependency_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DependencySha256 { get; set; }

    [JsonPropertyName("resolution_state")]
    public string ResolutionState { get; set; } = "Unresolved";

    [JsonPropertyName("recovery_route")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? RecoveryRoute { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class CoverageBucketDto
{
    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("reason")]
    public DwgCoverageStatus Reason { get; set; }

    [JsonPropertyName("count")]
    public int Count { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class MissingAssetDiagnosticDto
{
    [JsonPropertyName("location")]
    public string Location { get; set; } = string.Empty;

    [JsonPropertyName("asset_kind")]
    public string AssetKind { get; set; } = string.Empty;

    [JsonPropertyName("reason")]
    public string Reason { get; set; } = string.Empty;

    [JsonPropertyName("recovery_route")]
    public string RecoveryRoute { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DwgCoverageReportDto
{
    [JsonPropertyName("schema_version")]
    public string SchemaVersion { get; set; } = "cemp.dwg.coverage_report.v1";

    [JsonPropertyName("source_sha256")]
    public string SourceSha256 { get; set; } = string.Empty;

    [JsonPropertyName("insunits_code")]
    public int InsunitsCode { get; set; }

    [JsonPropertyName("insunits_name")]
    public string InsunitsName { get; set; } = "Undefined";

    [JsonPropertyName("spaces_walked")]
    public List<string> SpacesWalked { get; set; } = [];

    [JsonPropertyName("max_traversal_depth")]
    public int MaxTraversalDepth { get; set; } = 8;

    [JsonPropertyName("truncated_by_depth_or_budget")]
    public bool TruncatedByDepthOrBudget { get; set; }

    [JsonPropertyName("total_discovered")]
    public int TotalDiscovered { get; set; }

    [JsonPropertyName("reconciled_total")]
    public int ReconciledTotal { get; set; }

    [JsonPropertyName("counts_by_type_and_reason")]
    public List<CoverageBucketDto> CountsByTypeAndReason { get; set; } = [];

    [JsonPropertyName("nested_occurrences")]
    public List<NestedOccurrenceDto> NestedOccurrences { get; set; } = [];

    [JsonPropertyName("xref_dependencies")]
    public List<XrefDependencyStatusDto> XrefDependencies { get; set; } = [];

    [JsonPropertyName("missing_dependencies_and_proxies")]
    public List<MissingAssetDiagnosticDto> MissingDependenciesAndProxies { get; set; } = [];

    [JsonPropertyName("dynamic_block_properties")]
    public List<DynamicBlockPropertyDto> DynamicBlockProperties { get; set; } = [];

    [JsonPropertyName("geometry_3d_summaries")]
    public List<Geometry3dSummaryDto> Geometry3dSummaries { get; set; } = [];

    [JsonPropertyName("custom_object_capabilities")]
    public List<Civil3dCustomObjectCapabilityDto> CustomObjectCapabilities { get; set; } = [];

    [JsonPropertyName("answer_completeness")]
    public string AnswerCompleteness { get; set; } = "Exact";

    public bool Reconciles() => TotalDiscovered == ReconciledTotal && ReconciledTotal == CountsByTypeAndReason.Sum(b => b.Count);
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DynamicBlockPropertyDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("block_name")]
    public string BlockName { get; set; } = string.Empty;

    [JsonPropertyName("property_name")]
    public string PropertyName { get; set; } = string.Empty;

    [JsonPropertyName("value")]
    public string Value { get; set; } = string.Empty;

    [JsonPropertyName("unit_type")]
    public string UnitType { get; set; } = "NoUnits";

    [JsonPropertyName("read_only")]
    public bool ReadOnly { get; set; }

    [JsonPropertyName("allowed_values")]
    public List<string> AllowedValues { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class Geometry3dSummaryDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("dimensionality")]
    public string Dimensionality { get; set; } = "3D";

    [JsonPropertyName("coordinate_system")]
    public string CoordinateSystem { get; set; } = "WCS";

    [JsonPropertyName("bbox_min_xyz")]
    public double[] BboxMinXyz { get; set; } = [0.0, 0.0, 0.0];

    [JsonPropertyName("bbox_max_xyz")]
    public double[] BboxMaxXyz { get; set; } = [0.0, 0.0, 0.0];

    [JsonPropertyName("volume")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Volume { get; set; }

    [JsonPropertyName("surface_area")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? SurfaceArea { get; set; }

    [JsonPropertyName("tessellation_policy")]
    public string TessellationPolicy { get; set; } = "analytic_preserved";

    [JsonPropertyName("error_bound")]
    public double ErrorBound { get; set; }

    [JsonPropertyName("analytical_model_distinct")]
    public bool AnalyticalModelDistinct { get; set; } = true;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class Civil3dCustomObjectCapabilityDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("dxf_class_name")]
    public string DxfClassName { get; set; } = string.Empty;

    [JsonPropertyName("product_required")]
    public string ProductRequired { get; set; } = "Autodesk Civil 3D";

    [JsonPropertyName("enabler_available")]
    public bool EnablerAvailable { get; set; }

    [JsonPropertyName("representation_mode")]
    public string RepresentationMode { get; set; } = "UnavailableProxy";

    [JsonPropertyName("actionable_alternative")]
    public string ActionableAlternative { get; set; } = string.Empty;
}

