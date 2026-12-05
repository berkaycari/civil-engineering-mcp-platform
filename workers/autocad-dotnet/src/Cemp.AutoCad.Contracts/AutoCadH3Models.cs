using System.Text.Json;
using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBboxFilterDto
{
    [JsonPropertyName("min_x")]
    public double MinX { get; set; }

    [JsonPropertyName("min_y")]
    public double MinY { get; set; }

    [JsonPropertyName("max_x")]
    public double MaxX { get; set; }

    [JsonPropertyName("max_y")]
    public double MaxY { get; set; }

    [JsonPropertyName("min_z")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MinZ { get; set; }

    [JsonPropertyName("max_z")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxZ { get; set; }

    public void Validate()
    {
        if (!double.IsFinite(MinX) || !double.IsFinite(MinY) || !double.IsFinite(MaxX) || !double.IsFinite(MaxY))
        {
            throw new ProtocolValidationException("ERR_INVALID_BBOX", "Bounding box coordinates must be finite numbers.");
        }
        if (MinX > MaxX || MinY > MaxY)
        {
            throw new ProtocolValidationException("ERR_INVALID_BBOX", "Bounding box min_x/min_y cannot exceed max_x/max_y.");
        }
        if (MinZ.HasValue && MaxZ.HasValue)
        {
            if (!double.IsFinite(MinZ.Value) || !double.IsFinite(MaxZ.Value) || MinZ.Value > MaxZ.Value)
            {
                throw new ProtocolValidationException("ERR_INVALID_BBOX", "Bounding box min_z/max_z must be finite and min_z <= max_z.");
            }
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadQueryEntitiesRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentId { get; set; }

    [JsonPropertyName("layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Layer { get; set; }

    [JsonPropertyName("layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Layers { get; set; }

    [JsonPropertyName("entity_types")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? EntityTypes { get; set; }

    [JsonPropertyName("handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Handles { get; set; }

    [JsonPropertyName("bbox")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadBboxFilterDto? Bbox { get; set; }

    [JsonPropertyName("text_contains")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TextContains { get; set; }

    [JsonPropertyName("block_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? BlockName { get; set; }

    [JsonPropertyName("offset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Offset { get; set; }

    [JsonPropertyName("limit")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Limit { get; set; }

    [JsonPropertyName("expected_drawing_state_digest")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ExpectedDrawingStateDigest { get; set; }

    [JsonPropertyName("unit_override")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? UnitOverride { get; set; }

    public (int Offset, int Limit) Validate()
    {
        int offset = Offset.GetValueOrDefault(0);
        int limit = Limit.GetValueOrDefault(200);
        if (offset < 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_OFFSET", "offset cannot be negative.");
        }
        if (limit <= 0 || limit > InspectionConstants.MaxPageSize)
        {
            throw new ProtocolValidationException("ERR_INVALID_LIMIT", $"limit must be in 1..={InspectionConstants.MaxPageSize}.");
        }
        Bbox?.Validate();
        return (offset, limit);
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawTextEntityDto
{
    [JsonPropertyName("value")]
    public string Value { get; set; } = string.Empty;

    [JsonPropertyName("location")]
    public double[] Location { get; set; } = [];

    [JsonPropertyName("alignment_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? AlignmentPoint { get; set; }

    [JsonPropertyName("height")]
    public double Height { get; set; }

    [JsonPropertyName("rotation_deg")]
    public double RotationDeg { get; set; }

    [JsonPropertyName("style")]
    public string Style { get; set; } = "STANDARD";

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawMTextEntityDto
{
    [JsonPropertyName("raw_text")]
    public string RawText { get; set; } = string.Empty;

    [JsonPropertyName("plain_text")]
    public string PlainText { get; set; } = string.Empty;

    [JsonPropertyName("location")]
    public double[] Location { get; set; } = [];

    [JsonPropertyName("height")]
    public double Height { get; set; }

    [JsonPropertyName("width")]
    public double Width { get; set; }

    [JsonPropertyName("rotation_rad")]
    public double RotationRad { get; set; }

    [JsonPropertyName("attachment")]
    public string Attachment { get; set; } = string.Empty;

    [JsonPropertyName("style")]
    public string Style { get; set; } = "STANDARD";

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawAttributeDto
{
    [JsonPropertyName("tag")]
    public string Tag { get; set; } = string.Empty;

    [JsonPropertyName("value")]
    public string Value { get; set; } = string.Empty;

    [JsonPropertyName("location")]
    public double[] Location { get; set; } = [];

    [JsonPropertyName("height")]
    public double Height { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawBlockInsertDto
{
    [JsonPropertyName("block_name")]
    public string BlockName { get; set; } = string.Empty;

    [JsonPropertyName("insertion_point")]
    public double[] InsertionPoint { get; set; } = [];

    [JsonPropertyName("scale")]
    public double[] Scale { get; set; } = [1.0, 1.0, 1.0];

    [JsonPropertyName("rotation_deg")]
    public double RotationDeg { get; set; }

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];

    [JsonPropertyName("attributes")]
    public List<RawAttributeDto> Attributes { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawDimensionEntityDto
{
    [JsonPropertyName("subtype")]
    public string Subtype { get; set; } = "linear_or_aligned";

    [JsonPropertyName("actual_measurement")]
    public double ActualMeasurement { get; set; }

    [JsonPropertyName("override_text")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OverrideText { get; set; }

    [JsonPropertyName("is_text_overridden")]
    public bool IsTextOverridden { get; set; }

    [JsonPropertyName("text_position")]
    public double[] TextPosition { get; set; } = [];

    [JsonPropertyName("definition_points")]
    public List<double[]> DefinitionPoints { get; set; } = [];

    [JsonPropertyName("dimension_style")]
    public string DimensionStyle { get; set; } = "STANDARD";

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawHatchEntityDto
{
    [JsonPropertyName("pattern_name")]
    public string PatternName { get; set; } = string.Empty;

    [JsonPropertyName("solid_fill")]
    public bool SolidFill { get; set; }

    [JsonPropertyName("associative")]
    public bool Associative { get; set; }

    [JsonPropertyName("pattern_angle_deg")]
    public double PatternAngleDeg { get; set; }

    [JsonPropertyName("pattern_scale")]
    public double PatternScale { get; set; }

    [JsonPropertyName("elevation")]
    public double Elevation { get; set; }

    [JsonPropertyName("loop_count")]
    public int LoopCount { get; set; }

    [JsonPropertyName("area")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Area { get; set; }

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawSplineEntityDto
{
    [JsonPropertyName("degree")]
    public int Degree { get; set; }

    [JsonPropertyName("is_closed")]
    public bool IsClosed { get; set; }

    [JsonPropertyName("is_periodic")]
    public bool IsPeriodic { get; set; }

    [JsonPropertyName("is_rational")]
    public bool IsRational { get; set; }

    [JsonPropertyName("control_points")]
    public List<double[]> ControlPoints { get; set; } = [];

    [JsonPropertyName("fit_points")]
    public List<double[]> FitPoints { get; set; } = [];

    [JsonPropertyName("knots")]
    public List<double> Knots { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawEllipseEntityDto
{
    [JsonPropertyName("center")]
    public double[] Center { get; set; } = [];

    [JsonPropertyName("major_axis")]
    public double[] MajorAxis { get; set; } = [];

    [JsonPropertyName("radius_ratio")]
    public double RadiusRatio { get; set; }

    [JsonPropertyName("start_angle")]
    public double StartAngle { get; set; }

    [JsonPropertyName("end_angle")]
    public double EndAngle { get; set; }

    [JsonPropertyName("is_closed")]
    public bool IsClosed { get; set; }

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawFace3dEntityDto
{
    [JsonPropertyName("corners")]
    public List<double[]> Corners { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawPolyline3dEntityDto
{
    [JsonPropertyName("vertices")]
    public List<double[]> Vertices { get; set; } = [];

    [JsonPropertyName("is_closed")]
    public bool IsClosed { get; set; }

    [JsonPropertyName("poly_type")]
    public string PolyType { get; set; } = "3d_polyline";
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawRayXlineEntityDto
{
    [JsonPropertyName("base_point")]
    public double[] BasePoint { get; set; } = [];

    [JsonPropertyName("direction_vector")]
    public double[] DirectionVector { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawSolid2dEntityDto
{
    [JsonPropertyName("corners")]
    public List<double[]> Corners { get; set; } = [];

    [JsonPropertyName("thickness")]
    public double Thickness { get; set; }

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class RawRegion2dEntityDto
{
    [JsonPropertyName("area")]
    public double Area { get; set; }

    [JsonPropertyName("perimeter")]
    public double Perimeter { get; set; }

    [JsonPropertyName("normal")]
    public double[] Normal { get; set; } = [0.0, 0.0, 1.0];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadRichEntityDto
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

    [JsonPropertyName("bbox_min")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? BboxMin { get; set; }

    [JsonPropertyName("bbox_max")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? BboxMax { get; set; }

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

    [JsonPropertyName("polyline3d")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawPolyline3dEntityDto? Polyline3d { get; set; }

    [JsonPropertyName("text")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawTextEntityDto? Text { get; set; }

    [JsonPropertyName("mtext")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawMTextEntityDto? MText { get; set; }

    [JsonPropertyName("insert")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawBlockInsertDto? Insert { get; set; }

    [JsonPropertyName("dimension")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawDimensionEntityDto? Dimension { get; set; }

    [JsonPropertyName("hatch")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawHatchEntityDto? Hatch { get; set; }

    [JsonPropertyName("spline")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawSplineEntityDto? Spline { get; set; }

    [JsonPropertyName("ellipse")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawEllipseEntityDto? Ellipse { get; set; }

    [JsonPropertyName("face3d")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawFace3dEntityDto? Face3d { get; set; }

    [JsonPropertyName("point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Point { get; set; }

    [JsonPropertyName("ray")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawRayXlineEntityDto? Ray { get; set; }

    [JsonPropertyName("xline")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawRayXlineEntityDto? Xline { get; set; }

    [JsonPropertyName("solid2d")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawSolid2dEntityDto? Solid2d { get; set; }

    [JsonPropertyName("region2d")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public RawRegion2dEntityDto? Region2d { get; set; }

    [JsonPropertyName("unsupported_reason")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? UnsupportedReason { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadQueryEntitiesResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("document_name")]
    public string DocumentName { get; set; } = string.Empty;

    [JsonPropertyName("document_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentPath { get; set; }

    [JsonPropertyName("insunits_code")]
    public int InsunitsCode { get; set; }

    [JsonPropertyName("insunits_name")]
    public string InsunitsName { get; set; } = "Undefined";

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("dbmod")]
    public int Dbmod { get; set; }

    [JsonPropertyName("edit_counter")]
    public long EditCounter { get; set; }

    [JsonPropertyName("total_entities")]
    public int TotalEntities { get; set; }

    [JsonPropertyName("total_matched")]
    public int TotalMatched { get; set; }

    [JsonPropertyName("offset")]
    public int Offset { get; set; }

    [JsonPropertyName("limit")]
    public int Limit { get; set; }

    [JsonPropertyName("has_more")]
    public bool HasMore { get; set; }

    [JsonPropertyName("next_offset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? NextOffset { get; set; }

    [JsonPropertyName("counts_by_type")]
    public Dictionary<string, int> CountsByType { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    [JsonPropertyName("matched_counts_by_type")]
    public Dictionary<string, int> MatchedCountsByType { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    [JsonPropertyName("entities")]
    public List<AutoCadRichEntityDto> Entities { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAttdefDto
{
    [JsonPropertyName("tag")]
    public string Tag { get; set; } = string.Empty;

    [JsonPropertyName("prompt")]
    public string Prompt { get; set; } = string.Empty;

    [JsonPropertyName("default_value")]
    public string DefaultValue { get; set; } = string.Empty;

    [JsonPropertyName("location")]
    public double[] Location { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBlockDefinitionDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("is_anonymous")]
    public bool IsAnonymous { get; set; }

    [JsonPropertyName("is_xref")]
    public bool IsXref { get; set; }

    [JsonPropertyName("xref_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? XrefPath { get; set; }

    [JsonPropertyName("entity_count")]
    public int EntityCount { get; set; }

    [JsonPropertyName("counts_by_type")]
    public Dictionary<string, int> CountsByType { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    [JsonPropertyName("attribute_definitions")]
    public List<AutoCadAttdefDto> AttributeDefinitions { get; set; } = [];

    [JsonPropertyName("nested_block_names")]
    public List<string> NestedBlockNames { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayoutInfoDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("tab_order")]
    public int TabOrder { get; set; }

    [JsonPropertyName("is_model_type")]
    public bool IsModelType { get; set; }

    [JsonPropertyName("canonical_media_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? CanonicalMediaName { get; set; }

    [JsonPropertyName("plot_configuration_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PlotConfigurationName { get; set; }

    [JsonPropertyName("viewport_count")]
    public int ViewportCount { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadXrefInfoDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("path")]
    public string Path { get; set; } = string.Empty;

    [JsonPropertyName("status")]
    public string Status { get; set; } = "unknown";

    [JsonPropertyName("is_resolved")]
    public bool IsResolved { get; set; }

    [JsonPropertyName("is_nested")]
    public bool IsNested { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAnnotationsAndBlocksRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentId { get; set; }

    [JsonPropertyName("block_offset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? BlockOffset { get; set; }

    [JsonPropertyName("block_limit")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? BlockLimit { get; set; }

    [JsonPropertyName("layer_offset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? LayerOffset { get; set; }

    [JsonPropertyName("layer_limit")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? LayerLimit { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAnnotationsAndBlocksResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("document_name")]
    public string DocumentName { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("total_layers")]
    public int TotalLayers { get; set; }

    [JsonPropertyName("layers")]
    public List<AutoCadLayerSummary> Layers { get; set; } = [];

    [JsonPropertyName("total_blocks")]
    public int TotalBlocks { get; set; }

    [JsonPropertyName("blocks")]
    public List<AutoCadBlockDefinitionDto> Blocks { get; set; } = [];

    [JsonPropertyName("cyclic_block_references")]
    public List<List<string>> CyclicBlockReferences { get; set; } = [];

    [JsonPropertyName("annotation_counts_by_type")]
    public Dictionary<string, int> AnnotationCountsByType { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    [JsonPropertyName("layouts")]
    public List<AutoCadLayoutInfoDto> Layouts { get; set; } = [];

    [JsonPropertyName("xrefs")]
    public List<AutoCadXrefInfoDto> Xrefs { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadEditOpDto
{
    [JsonPropertyName("op")]
    public string Op { get; set; } = string.Empty;

    [JsonPropertyName("name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Name { get; set; }

    [JsonPropertyName("layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Layer { get; set; }

    [JsonPropertyName("target_layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetLayer { get; set; }

    [JsonPropertyName("color_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public short? ColorIndex { get; set; }

    [JsonPropertyName("linetype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Linetype { get; set; }

    [JsonPropertyName("lineweight")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Lineweight { get; set; }

    [JsonPropertyName("is_frozen")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsFrozen { get; set; }

    [JsonPropertyName("is_locked")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsLocked { get; set; }

    [JsonPropertyName("is_off")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsOff { get; set; }

    [JsonPropertyName("handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Handles { get; set; }

    [JsonPropertyName("start")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Start { get; set; }

    [JsonPropertyName("end")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? End { get; set; }

    [JsonPropertyName("center")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Center { get; set; }

    [JsonPropertyName("radius")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Radius { get; set; }

    [JsonPropertyName("start_angle_rad")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? StartAngleRad { get; set; }

    [JsonPropertyName("end_angle_rad")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? EndAngleRad { get; set; }

    [JsonPropertyName("vertices")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<PolylineVertexMutationDto>? Vertices { get; set; }

    [JsonPropertyName("is_closed")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsClosed { get; set; }

    [JsonPropertyName("block_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? BlockName { get; set; }

    [JsonPropertyName("insertion_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? InsertionPoint { get; set; }

    [JsonPropertyName("scale")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Scale { get; set; }

    [JsonPropertyName("rotation_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? RotationDeg { get; set; }

    [JsonPropertyName("attributes")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, string>? Attributes { get; set; }

    [JsonPropertyName("text_value")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TextValue { get; set; }

    [JsonPropertyName("text_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? TextHeight { get; set; }

    [JsonPropertyName("dimension_subtype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DimensionSubtype { get; set; }

    [JsonPropertyName("delta")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Delta { get; set; }

    [JsonPropertyName("base_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? BasePoint { get; set; }

    [JsonPropertyName("angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? AngleDeg { get; set; }

    [JsonPropertyName("factor")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Factor { get; set; }

    [JsonPropertyName("axis_p1")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? AxisP1 { get; set; }

    [JsonPropertyName("axis_p2")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? AxisP2 { get; set; }

    [JsonPropertyName("erase_source")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? EraseSource { get; set; }

    [JsonPropertyName("offset_distance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? OffsetDistance { get; set; }

    // CAD-X1 (16 new 2D creation, editing & topology ops)
    [JsonPropertyName("sub_kind")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SubKind { get; set; }

    [JsonPropertyName("sub_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SubAction { get; set; }

    [JsonPropertyName("points")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? Points { get; set; }

    [JsonPropertyName("along_curve_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AlongCurveHandle { get; set; }

    [JsonPropertyName("equal_segments")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? EqualSegments { get; set; }

    [JsonPropertyName("spacing")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Spacing { get; set; }

    [JsonPropertyName("align_block_to_tangent")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? AlignBlockToTangent { get; set; }

    [JsonPropertyName("major_axis")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? MajorAxis { get; set; }

    [JsonPropertyName("radius_ratio")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? RadiusRatio { get; set; }

    [JsonPropertyName("fit_points")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? FitPoints { get; set; }

    [JsonPropertyName("control_points")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? ControlPoints { get; set; }

    [JsonPropertyName("knots")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double>? Knots { get; set; }

    [JsonPropertyName("degree")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Degree { get; set; }

    [JsonPropertyName("start_tangent")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? StartTangent { get; set; }

    [JsonPropertyName("end_tangent")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? EndTangent { get; set; }

    [JsonPropertyName("direction_vector")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? DirectionVector { get; set; }

    [JsonPropertyName("inner_diameter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? InnerDiameter { get; set; }

    [JsonPropertyName("outer_diameter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? OuterDiameter { get; set; }

    [JsonPropertyName("corners")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? Corners { get; set; }

    [JsonPropertyName("outer_curve_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? OuterCurveHandles { get; set; }

    [JsonPropertyName("inner_hole_curve_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? InnerHoleCurveHandles { get; set; }

    [JsonPropertyName("keep_source_curves")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? KeepSourceCurves { get; set; }

    [JsonPropertyName("cutting_edge_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? CuttingEdgeHandles { get; set; }

    [JsonPropertyName("boundary_edge_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? BoundaryEdgeHandles { get; set; }

    [JsonPropertyName("pick_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? PickPoint { get; set; }

    [JsonPropertyName("end_selector")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? EndSelector { get; set; }

    [JsonPropertyName("second_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SecondHandle { get; set; }

    [JsonPropertyName("trim_inputs")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? TrimInputs { get; set; }

    [JsonPropertyName("first_pick_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? FirstPickPoint { get; set; }

    [JsonPropertyName("second_pick_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? SecondPickPoint { get; set; }

    [JsonPropertyName("distance_1")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Distance1 { get; set; }

    [JsonPropertyName("distance_2")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Distance2 { get; set; }

    [JsonPropertyName("fuzz_tolerance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? FuzzTolerance { get; set; }

    [JsonPropertyName("point_1")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Point1 { get; set; }

    [JsonPropertyName("point_2")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Point2 { get; set; }

    [JsonPropertyName("convert_attributes_to_text")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ConvertAttributesToText { get; set; }

    [JsonPropertyName("vertex_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? VertexIndex { get; set; }

    [JsonPropertyName("bulge")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Bulge { get; set; }

    [JsonPropertyName("constant_width")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ConstantWidth { get; set; }

    [JsonPropertyName("simplify_tolerance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? SimplifyTolerance { get; set; }

    [JsonPropertyName("array_kind")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ArrayKind { get; set; }

    [JsonPropertyName("rows")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Rows { get; set; }

    [JsonPropertyName("columns")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Columns { get; set; }

    [JsonPropertyName("row_spacing")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? RowSpacing { get; set; }

    [JsonPropertyName("column_spacing")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ColumnSpacing { get; set; }

    [JsonPropertyName("grid_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? GridAngleDeg { get; set; }

    [JsonPropertyName("item_count")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? ItemCount { get; set; }

    [JsonPropertyName("fill_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? FillAngleDeg { get; set; }

    [JsonPropertyName("rotate_items")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? RotateItems { get; set; }

    [JsonPropertyName("tolerance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Tolerance { get; set; }

    [JsonPropertyName("merge_collinear_overlaps")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? MergeCollinearOverlaps { get; set; }

    [JsonPropertyName("snap_micro_gaps")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? SnapMicroGaps { get; set; }

    [JsonPropertyName("max_snap_gap")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxSnapGap { get; set; }

    // CAD-X3 Selection/Bulk, Wipeout/Revcloud, Text, Extended Dim, Leader, Table, Hatch, Boundary, DrawOrder fields
    [JsonPropertyName("where_filter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadSelectionFilterDto? WhereFilter { get; set; }

    [JsonPropertyName("expected_match_count")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? ExpectedMatchCount { get; set; }

    [JsonPropertyName("expected_resolved_handles_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ExpectedResolvedHandlesSha256 { get; set; }

    [JsonPropertyName("set_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadModifyWhereActionDto? SetAction { get; set; }

    [JsonPropertyName("show_frame")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ShowFrame { get; set; }

    [JsonPropertyName("send_behind_target_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? SendBehindTargetHandles { get; set; }

    [JsonPropertyName("boundary_vertices")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? BoundaryVertices { get; set; }

    [JsonPropertyName("arc_chord_length")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ArcChordLength { get; set; }

    [JsonPropertyName("revision_tag_text")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? RevisionTagText { get; set; }

    [JsonPropertyName("tag_position")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? TagPosition { get; set; }

    [JsonPropertyName("find_pattern")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? FindPattern { get; set; }

    [JsonPropertyName("replace_with")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ReplaceWith { get; set; }

    [JsonPropertyName("is_regex")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsRegex { get; set; }

    [JsonPropertyName("case_sensitive")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? CaseSensitive { get; set; }

    [JsonPropertyName("strip_mtext_inline_formatting")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? StripMtextInlineFormatting { get; set; }

    [JsonPropertyName("trim_whitespace")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? TrimWhitespace { get; set; }

    [JsonPropertyName("allow_dimension_prefix_suffix")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? AllowDimensionPrefixSuffix { get; set; }

    [JsonPropertyName("layer_filter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? LayerFilter { get; set; }

    [JsonPropertyName("scopes")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Scopes { get; set; }

    [JsonPropertyName("text_style")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TextStyle { get; set; }

    [JsonPropertyName("width")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Width { get; set; }

    [JsonPropertyName("justification_or_attachment")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? JustificationOrAttachment { get; set; }

    [JsonPropertyName("background_mask_enabled")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? BackgroundMaskEnabled { get; set; }

    [JsonPropertyName("background_scale_factor")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? BackgroundScaleFactor { get; set; }

    [JsonPropertyName("background_aci_color")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public short? BackgroundAciColor { get; set; }

    [JsonPropertyName("vertex_or_origin")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? VertexOrOrigin { get; set; }

    [JsonPropertyName("line_2_start")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Line2Start { get; set; }

    [JsonPropertyName("line_2_end")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Line2End { get; set; }

    [JsonPropertyName("arc_line_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? ArcLinePoint { get; set; }

    [JsonPropertyName("dim_style")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DimStyle { get; set; }

    [JsonPropertyName("dim_chain_mode")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DimChainMode { get; set; }

    [JsonPropertyName("target_polyline_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetPolylineHandle { get; set; }

    [JsonPropertyName("offset_direction_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? OffsetDirectionAngleDeg { get; set; }

    [JsonPropertyName("first_line_offset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? FirstLineOffset { get; set; }

    [JsonPropertyName("stack_spacing")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? StackSpacing { get; set; }

    [JsonPropertyName("arrow_points")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? ArrowPoints { get; set; }

    [JsonPropertyName("landing_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? LandingPoint { get; set; }

    [JsonPropertyName("dogleg_length")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? DoglegLength { get; set; }

    [JsonPropertyName("text_frame_box")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? TextFrameBox { get; set; }

    [JsonPropertyName("content_block_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ContentBlockName { get; set; }

    [JsonPropertyName("mleader_style")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? MleaderStyle { get; set; }

    [JsonPropertyName("handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Handle { get; set; }

    [JsonPropertyName("add_arrow_points")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? AddArrowPoints { get; set; }

    [JsonPropertyName("remove_leader_line_indices")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<int>? RemoveLeaderLineIndices { get; set; }

    [JsonPropertyName("title")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Title { get; set; }

    [JsonPropertyName("headers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Headers { get; set; }

    [JsonPropertyName("table_rows")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<List<string>>? TableRows { get; set; }

    [JsonPropertyName("column_widths")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double>? ColumnWidths { get; set; }

    [JsonPropertyName("row_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? RowHeight { get; set; }

    [JsonPropertyName("table_style")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TableStyle { get; set; }

    [JsonPropertyName("merged_ranges")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadTableMergeRangeDto>? MergedRanges { get; set; }

    [JsonPropertyName("cell_patches")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadTableCellPatchDto>? CellPatches { get; set; }

    [JsonPropertyName("insert_rows_at_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? InsertRowsAtIndex { get; set; }

    [JsonPropertyName("insert_rows_count")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? InsertRowsCount { get; set; }

    [JsonPropertyName("insert_rows_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? InsertRowsHeight { get; set; }

    [JsonPropertyName("delete_rows_at_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? DeleteRowsAtIndex { get; set; }

    [JsonPropertyName("delete_rows_count")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? DeleteRowsCount { get; set; }

    [JsonPropertyName("outer_boundary_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? OuterBoundaryHandles { get; set; }

    [JsonPropertyName("inner_island_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? InnerIslandHandles { get; set; }

    [JsonPropertyName("pattern_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PatternName { get; set; }

    [JsonPropertyName("pattern_scale")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? PatternScale { get; set; }

    [JsonPropertyName("pattern_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? PatternAngleDeg { get; set; }

    [JsonPropertyName("associative")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Associative { get; set; }

    [JsonPropertyName("hatch_style")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? HatchStyle { get; set; }

    [JsonPropertyName("origin_pt")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? OriginPt { get; set; }

    [JsonPropertyName("loop_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? LoopIndex { get; set; }

    [JsonPropertyName("reassociate_hatch")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ReassociateHatch { get; set; }

    [JsonPropertyName("seed_points")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? SeedPoints { get; set; }

    [JsonPropertyName("detect_islands")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? DetectIslands { get; set; }

    [JsonPropertyName("reference_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ReferenceHandle { get; set; }

    [JsonPropertyName("wipeout_frame_mode")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? WipeoutFrameMode { get; set; }

    // PR-10 bounded 3D extruded solid authoring
    [JsonPropertyName("coordinate_system")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? CoordinateSystem { get; set; }

    [JsonPropertyName("base_elevation_z")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? BaseElevationZ { get; set; }

    [JsonPropertyName("extrusion_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ExtrusionHeight { get; set; }

    [JsonPropertyName("taper_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? TaperAngleDeg { get; set; }

    public static readonly HashSet<string> AllowedOps = new(StringComparer.Ordinal)
    {
        "create_layer", "set_layer_properties", "create_line", "create_circle", "create_arc", "create_lwpolyline",
        "insert_block", "create_text", "create_mtext", "create_dimension",
        "move", "copy", "rotate", "scale", "mirror", "offset", "erase", "set_properties",
        "create_point_or_divide", "create_ellipse", "create_spline", "create_ray_or_xline",
        "create_donut_or_solid2d", "create_region_2d",
        "trim_curves", "extend_curves", "fillet_curves", "chamfer_curves", "join_curves",
        "break_or_split_curve", "explode_entities", "polyline_edit_vertices",
        "array_entities", "overkill_and_snap_endpoints",
        "modify_where", "create_wipeout", "create_revision_cloud",
        "text_replace_and_normalize", "text_edit_and_mask",
        "create_dimension_extended", "create_dimension_chain_or_baseline",
        "create_leader_or_mleader", "edit_mleader",
        "create_table", "edit_table_cells",
        "create_hatch", "edit_hatch", "hatch_boundary_reconstruct_or_edit",
        "boundary_trace", "manage_draw_order_and_frames",
        "create_extruded_solid_3d"
    };

    public static readonly HashSet<string> AllowedDimensionSubtypes = new(StringComparer.OrdinalIgnoreCase)
    {
        "linear_or_aligned", "aligned", "rotated", "radial", "diameter",
        "angular_3point", "angular_2line", "ordinate_x", "ordinate_y", "arc_length"
    };

    public void Validate()
    {
        if (!AllowedOps.Contains(Op))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_EDIT_OP", $"Unsupported edit operation '{Op}'.");
        }

        ValidateFiniteArray(Start, "start");
        ValidateFiniteArray(End, "end");
        ValidateFiniteArray(Center, "center");
        ValidateFiniteArray(InsertionPoint, "insertion_point");
        ValidateFiniteArray(Scale, "scale");
        ValidateFiniteArray(Delta, "delta");
        ValidateFiniteArray(BasePoint, "base_point");
        ValidateFiniteArray(AxisP1, "axis_p1");
        ValidateFiniteArray(AxisP2, "axis_p2");
        ValidateFiniteArray(MajorAxis, "major_axis");
        ValidateFiniteArray(StartTangent, "start_tangent");
        ValidateFiniteArray(EndTangent, "end_tangent");
        ValidateFiniteArray(DirectionVector, "direction_vector");
        ValidateFiniteArray(PickPoint, "pick_point");
        ValidateFiniteArray(FirstPickPoint, "first_pick_point");
        ValidateFiniteArray(SecondPickPoint, "second_pick_point");
        ValidateFiniteArray(Point1, "point_1");
        ValidateFiniteArray(Point2, "point_2");
        if (Points is not null) foreach (var p in Points) ValidateFiniteArray(p, "points[]");
        if (FitPoints is not null) foreach (var p in FitPoints) ValidateFiniteArray(p, "fit_points[]");
        if (ControlPoints is not null) foreach (var p in ControlPoints) ValidateFiniteArray(p, "control_points[]");
        if (Corners is not null) foreach (var p in Corners) ValidateFiniteArray(p, "corners[]");
        ValidateFiniteArray(TagPosition, "tag_position");
        ValidateFiniteArray(VertexOrOrigin, "vertex_or_origin");
        ValidateFiniteArray(Line2Start, "line_2_start");
        ValidateFiniteArray(Line2End, "line_2_end");
        ValidateFiniteArray(ArcLinePoint, "arc_line_point");
        ValidateFiniteArray(LandingPoint, "landing_point");
        ValidateFiniteArray(OriginPt, "origin_pt");
        if (BoundaryVertices is not null) foreach (var p in BoundaryVertices) ValidateFiniteArray(p, "boundary_vertices[]");
        if (ArrowPoints is not null) foreach (var p in ArrowPoints) ValidateFiniteArray(p, "arrow_points[]");
        if (AddArrowPoints is not null) foreach (var p in AddArrowPoints) ValidateFiniteArray(p, "add_arrow_points[]");
        if (SeedPoints is not null) foreach (var p in SeedPoints) ValidateFiniteArray(p, "seed_points[]");

        if (Radius.HasValue)
        {
            bool allowZero = Op == "fillet_curves";
            if (!double.IsFinite(Radius.Value) || (allowZero ? Radius.Value < 0.0 : Radius.Value <= 0.0))
            {
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", allowZero ? "fillet radius must be finite and >= 0." : "radius must be finite and > 0.");
            }
        }
        if (Factor.HasValue && (!double.IsFinite(Factor.Value) || Factor.Value <= 0.0))
        {
            throw new ProtocolValidationException("ERR_INVALID_SCALE", "factor must be finite and > 0.");
        }
        if (AngleDeg.HasValue && !double.IsFinite(AngleDeg.Value))
        {
            throw new ProtocolValidationException("ERR_INVALID_ANGLE", "angle_deg must be finite.");
        }
        if (TextHeight.HasValue && (!double.IsFinite(TextHeight.Value) || TextHeight.Value <= 0.0))
        {
            throw new ProtocolValidationException("ERR_INVALID_TEXT_HEIGHT", "text_height must be finite and > 0.");
        }
        if (OffsetDistance.HasValue && (!double.IsFinite(OffsetDistance.Value) || Math.Abs(OffsetDistance.Value) <= 1e-9))
        {
            throw new ProtocolValidationException("ERR_INVALID_OFFSET", "offset_distance must be finite and non-zero.");
        }
        if (Handles is not null && (Handles.Count == 0 || Handles.Any(string.IsNullOrWhiteSpace)))
        {
            throw new ProtocolValidationException("ERR_INVALID_HANDLE", "handles list cannot contain empty values.");
        }
        if (ColorIndex.HasValue && (ColorIndex.Value < 1 || ColorIndex.Value > 255))
        {
            throw new ProtocolValidationException("ERR_INVALID_COLOR", "color_index must be in 1..=255.");
        }
        if (Lineweight.HasValue && Lineweight.Value is not (-3 or -2 or -1 or 0 or 5 or 9 or 13 or 15 or 18 or 20 or 25 or 30 or 35 or 40 or 50 or 53 or 60 or 70 or 80 or 90 or 100 or 106 or 120 or 140 or 158 or 200 or 211))
        {
            throw new ProtocolValidationException("ERR_INVALID_LINEWEIGHT", $"Invalid AutoCAD lineweight {Lineweight.Value}.");
        }
        if (Op is "create_layer" or "set_layer_properties" && string.IsNullOrWhiteSpace(Name))
        {
            throw new ProtocolValidationException("ERR_MISSING_LAYER_NAME", $"{Op} requires name.");
        }
        if (Linetype is not null && string.IsNullOrWhiteSpace(Linetype))
        {
            throw new ProtocolValidationException("ERR_INVALID_LINETYPE", "linetype cannot be empty or whitespace.");
        }
        if (Op == "create_dimension")
        {
            if (!string.IsNullOrWhiteSpace(DimensionSubtype) && !AllowedDimensionSubtypes.Contains(DimensionSubtype!))
            {
                throw new ProtocolValidationException("ERR_UNSUPPORTED_DIMENSION_SUBTYPE", $"Unsupported dimension_subtype '{DimensionSubtype}'.");
            }
            if (Start is null || End is null)
            {
                throw new ProtocolValidationException("ERR_INVALID_DIMENSION_GEOMETRY", "create_dimension requires distinct start and end points.");
            }
            double dz = (End.Length > 2 ? End[2] : 0.0) - (Start.Length > 2 ? Start[2] : 0.0);
            double dist = Math.Sqrt(Math.Pow(End[0] - Start[0], 2) + Math.Pow(End[1] - Start[1], 2) + dz * dz);
            if (!double.IsFinite(dist) || dist <= 1e-9)
            {
                throw new ProtocolValidationException("ERR_INVALID_DIMENSION_GEOMETRY", "create_dimension requires start and end points with non-zero distance.");
            }
        }
        ValidateCadX1Op();
        CadX3ValidationHelper.ValidateCadX3Op(this);
        if (Op == "create_extruded_solid_3d")
        {
            if (Points is null || Points.Count < 3)
                throw new ProtocolValidationException("ERR_INVALID_SOLID_PROFILE", "create_extruded_solid_3d requires points with >= 3 vertices.");
            if (!ExtrusionHeight.HasValue || !double.IsFinite(ExtrusionHeight.Value) || ExtrusionHeight.Value <= 1e-6 || ExtrusionHeight.Value > 1000.0)
                throw new ProtocolValidationException("ERR_INVALID_EXTRUSION_HEIGHT", "extrusion_height must be finite in (1e-6, 1000.0].");
            if (BaseElevationZ.HasValue && !double.IsFinite(BaseElevationZ.Value))
                throw new ProtocolValidationException("ERR_INVALID_ELEVATION", "base_elevation_z must be finite.");
            if (TaperAngleDeg.HasValue && (!double.IsFinite(TaperAngleDeg.Value) || Math.Abs(TaperAngleDeg.Value) > 45.0))
                throw new ProtocolValidationException("ERR_INVALID_TAPER_ANGLE", "taper_angle_deg must be finite in [-45, 45].");
            if (!string.IsNullOrWhiteSpace(CoordinateSystem) && !CoordinateSystem.Trim().Equals("WCS", StringComparison.OrdinalIgnoreCase) && !CoordinateSystem.Trim().Equals("UCS", StringComparison.OrdinalIgnoreCase))
                throw new ProtocolValidationException("ERR_INVALID_COORDINATE_SYSTEM", "coordinate_system must be 'WCS' or 'UCS'.");
        }
        if (Vertices is not null)
        {
            foreach (var v in Vertices) v.Validate();
        }
    }

    private void ValidateCadX1Op()
    {
        switch (Op)
        {
            case "create_point_or_divide":
                if (Points is { Count: > 0 }) break;
                if (string.IsNullOrWhiteSpace(AlongCurveHandle)
                    || !((EqualSegments is >= 2) || (Spacing.HasValue && double.IsFinite(Spacing.Value) && Spacing.Value > 0.0)))
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_point_or_divide requires non-empty points or along_curve_handle with equal_segments>=2 or spacing>0.");
                }
                break;
            case "create_ellipse":
                if (Center is null || MajorAxis is null || !RadiusRatio.HasValue || !double.IsFinite(RadiusRatio.Value) || RadiusRatio.Value <= 0.0 || RadiusRatio.Value > 1.0)
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_ellipse requires center, major_axis, and 0 < radius_ratio <= 1.");
                }
                if (Math.Sqrt(MajorAxis[0] * MajorAxis[0] + MajorAxis[1] * MajorAxis[1]) <= 1e-9)
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_ellipse requires non-zero XY major_axis.");
                }
                break;
            case "create_spline":
                if ((FitPoints?.Count ?? 0) < 2 && (ControlPoints?.Count ?? 0) < 2)
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_spline requires at least 2 fit_points or control_points.");
                }
                if (Degree.HasValue && (Degree.Value < 1 || Degree.Value > 11))
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_spline degree must be in 1..=11.");
                }
                break;
            case "create_ray_or_xline":
                if (SubKind is not ("ray" or "xline") || BasePoint is null || (DirectionVector is null && !AngleDeg.HasValue))
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_ray_or_xline requires sub_kind ('ray'|'xline'), base_point, and direction_vector or angle_deg.");
                }
                if (DirectionVector is not null && Math.Sqrt(DirectionVector[0] * DirectionVector[0] + DirectionVector[1] * DirectionVector[1]) <= 1e-9)
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_ray_or_xline direction_vector must be non-zero in XY.");
                }
                break;
            case "create_donut_or_solid2d":
                if (SubKind == "donut")
                {
                    double inner = InnerDiameter ?? 0.0, outer = OuterDiameter ?? 0.0;
                    if (Center is null || !double.IsFinite(inner) || !double.IsFinite(outer) || inner < 0.0 || outer <= 0.0 || inner >= outer)
                    {
                        throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "donut requires center and 0 <= inner_diameter < outer_diameter.");
                    }
                }
                else if (SubKind == "solid2d")
                {
                    if (Corners is null || Corners.Count < 3 || Corners.Count > 4)
                    {
                        throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "solid2d requires 3 or 4 corners.");
                    }
                }
                else
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_donut_or_solid2d sub_kind must be 'donut' or 'solid2d'.");
                }
                break;
            case "create_region_2d":
                if (OuterCurveHandles is null || OuterCurveHandles.Count == 0 || OuterCurveHandles.Any(string.IsNullOrWhiteSpace))
                {
                    throw new ProtocolValidationException("ERR_INVALID_HANDLE", "create_region_2d requires non-empty outer_curve_handles.");
                }
                break;
            case "trim_curves":
                if (Handles is null || CuttingEdgeHandles is null || CuttingEdgeHandles.Count == 0 || PickPoint is null)
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "trim_curves requires handles, cutting_edge_handles, and pick_point.");
                }
                break;
            case "extend_curves":
                if (Handles is null || BoundaryEdgeHandles is null || BoundaryEdgeHandles.Count == 0)
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "extend_curves requires handles and boundary_edge_handles.");
                }
                break;
            case "fillet_curves":
                if (Handles is null || !Radius.HasValue || Radius.Value < 0.0)
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "fillet_curves requires handles and finite radius >= 0.");
                }
                break;
            case "chamfer_curves":
                if (Handles is null || !Distance1.HasValue || !Distance2.HasValue || !double.IsFinite(Distance1.Value) || !double.IsFinite(Distance2.Value) || Distance1.Value < 0.0 || Distance2.Value < 0.0)
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "chamfer_curves requires handles, distance_1 >= 0, and distance_2 >= 0.");
                }
                break;
            case "join_curves":
                if (Handles is null) throw new ProtocolValidationException("ERR_INVALID_HANDLE", "join_curves requires handles.");
                if (FuzzTolerance.HasValue && (!double.IsFinite(FuzzTolerance.Value) || FuzzTolerance.Value < 0.0))
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "fuzz_tolerance must be >= 0.");
                }
                break;
            case "break_or_split_curve":
                if (Handles is null || Point1 is null) throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "break_or_split_curve requires handles and point_1.");
                break;
            case "explode_entities":
                if (Handles is null) throw new ProtocolValidationException("ERR_INVALID_HANDLE", "explode_entities requires handles.");
                break;
            case "polyline_edit_vertices":
                if (Handles is null || SubAction is not ("replace_vertices" or "insert_vertex" or "remove_vertex" or "move_vertex" or "set_closed" or "reverse" or "simplify" or "set_constant_width"))
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "polyline_edit_vertices requires valid handles and sub_action.");
                }
                break;
            case "array_entities":
                if (Handles is null) throw new ProtocolValidationException("ERR_INVALID_HANDLE", "array_entities requires handles.");
                if (ArrayKind == "rectangular")
                {
                    int r = Rows ?? 1, c = Columns ?? 1;
                    if (r <= 0 || c <= 0 || r * c < 2 || r * c > 5000) throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "rectangular array requires 2 <= rows * columns <= 5000.");
                }
                else if (ArrayKind == "polar")
                {
                    if (Center is null || ItemCount is not (>= 2 and <= 5000)) throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "polar array requires center and 2 <= item_count <= 5000.");
                }
                else
                {
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "array_kind must be 'rectangular' or 'polar'.");
                }
                break;
            case "overkill_and_snap_endpoints":
                if (Tolerance.HasValue && (!double.IsFinite(Tolerance.Value) || Tolerance.Value <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "tolerance must be > 0.");
                if (MaxSnapGap.HasValue && (!double.IsFinite(MaxSnapGap.Value) || MaxSnapGap.Value <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "max_snap_gap must be > 0.");
                break;
        }
    }

    private static void ValidateFiniteArray(double[]? arr, string field)
    {
        if (arr is null) return;
        if (arr.Length < 2 || arr.Length > 3 || arr.Any(v => !double.IsFinite(v)))
        {
            throw new ProtocolValidationException("ERR_INVALID_COORDINATE", $"{field} must contain 2 or 3 finite numbers.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadEditPreviewRequest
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

    [JsonPropertyName("chunk_size")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? ChunkSize { get; set; }

    [JsonPropertyName("operations")]
    public List<AutoCadEditOpDto> Operations { get; set; } = [];

    public int Validate()
    {
        if (Operations.Count == 0 || Operations.Count > 25000)
        {
            throw new ProtocolValidationException("ERR_INVALID_BATCH_COUNT", $"operations count must be 1..=25000, got {Operations.Count}.");
        }
        int cs = ChunkSize.GetValueOrDefault(500);
        if (cs <= 0 || cs > MutationConstants.MaxBatchOperations)
        {
            throw new ProtocolValidationException("ERR_INVALID_CHUNK_SIZE", $"chunk_size must be 1..={MutationConstants.MaxBatchOperations}.");
        }
        foreach (var op in Operations) op.Validate();
        return cs;
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadEditPreviewResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("document_name")]
    public string DocumentName { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("plan_sha256")]
    public string PlanSha256 { get; set; } = string.Empty;

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("token_expires_utc")]
    public string TokenExpiresUtc { get; set; } = string.Empty;

    [JsonPropertyName("total_operations")]
    public int TotalOperations { get; set; }

    [JsonPropertyName("chunk_size")]
    public int ChunkSize { get; set; }

    [JsonPropertyName("planned_chunk_count")]
    public int PlannedChunkCount { get; set; }

    [JsonPropertyName("globally_atomic")]
    public bool GloballyAtomic { get; set; }

    [JsonPropertyName("diff_summary")]
    public string DiffSummary { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadEditApplyRequest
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

    [JsonPropertyName("chunk_size")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? ChunkSize { get; set; }

    [JsonPropertyName("expected_drawing_state_digest")]
    public string ExpectedDrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("approved")]
    public bool Approved { get; set; }

    [JsonPropertyName("approval_reference")]
    public string ApprovalReference { get; set; } = string.Empty;

    [JsonPropertyName("fail_on_chunk_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? FailOnChunkIndex { get; set; }

    [JsonPropertyName("inject_readback_mismatch_target")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InjectReadbackMismatchTarget { get; set; }

    [JsonPropertyName("operations")]
    public List<AutoCadEditOpDto> Operations { get; set; } = [];

    public int Validate()
    {
        if (string.IsNullOrWhiteSpace(DocumentId))
            throw new ProtocolValidationException("ERR_MISSING_DOCUMENT_ID", "document_id is required.");
        if (!Approved)
            throw new ProtocolValidationException("APPROVAL_REQUIRED", "approved=true is required.");
        if (string.IsNullOrWhiteSpace(ApprovalReference))
            throw new ProtocolValidationException("APPROVAL_REFERENCE_MISSING", "approval_reference is required.");
        if (string.IsNullOrWhiteSpace(PreviewToken))
            throw new ProtocolValidationException("PREVIEW_TOKEN_REQUIRED", "preview_token is required.");
        if (Operations.Count == 0 || Operations.Count > 25000)
            throw new ProtocolValidationException("ERR_INVALID_BATCH_COUNT", $"operations count must be 1..=25000.");
        int cs = ChunkSize.GetValueOrDefault(500);
        if (cs <= 0 || cs > MutationConstants.MaxBatchOperations)
            throw new ProtocolValidationException("ERR_INVALID_CHUNK_SIZE", $"chunk_size must be 1..={MutationConstants.MaxBatchOperations}.");
        foreach (var op in Operations) op.Validate();
        return cs;
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadEditChunkRecordDto
{
    [JsonPropertyName("chunk_index")]
    public int ChunkIndex { get; set; }

    [JsonPropertyName("op_start")]
    public int OpStart { get; set; }

    [JsonPropertyName("op_end_exclusive")]
    public int OpEndExclusive { get; set; }

    [JsonPropertyName("status")]
    public string Status { get; set; } = "committed";

    [JsonPropertyName("created_handles")]
    public List<string> CreatedHandles { get; set; } = [];

    [JsonPropertyName("modified_handles")]
    public List<string> ModifiedHandles { get; set; } = [];

    [JsonPropertyName("erased_handles")]
    public List<string> ErasedHandles { get; set; } = [];

    [JsonPropertyName("error")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Error { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class ReadbackMismatchDto
{
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = string.Empty;

    [JsonPropertyName("target")]
    public string Target { get; set; } = string.Empty;

    [JsonPropertyName("field")]
    public string Field { get; set; } = string.Empty;

    [JsonPropertyName("expected")]
    public string Expected { get; set; } = string.Empty;

    [JsonPropertyName("actual")]
    public string Actual { get; set; } = string.Empty;

    [JsonPropertyName("message")]
    public string Message { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadEditApplyResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("transaction_state")]
    public string TransactionState { get; set; } = "committed";

    [JsonPropertyName("globally_atomic")]
    public bool GloballyAtomic { get; set; } = true;

    [JsonPropertyName("reconciliation_required")]
    public bool ReconciliationRequired { get; set; }

    [JsonPropertyName("readback_verified")]
    public bool ReadbackVerified { get; set; }

    [JsonPropertyName("readback_mismatches")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<ReadbackMismatchDto>? ReadbackMismatches { get; set; }

    [JsonPropertyName("verification_summary")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? VerificationSummary { get; set; }

    [JsonPropertyName("chunk_count")]
    public int ChunkCount { get; set; }

    [JsonPropertyName("created_handles")]
    public List<string> CreatedHandles { get; set; } = [];

    [JsonPropertyName("modified_handles")]
    public List<string> ModifiedHandles { get; set; } = [];

    [JsonPropertyName("erased_handles")]
    public List<string> ErasedHandles { get; set; } = [];

    [JsonPropertyName("updated_drawing_state_digest")]
    public string UpdatedDrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("chunks")]
    public List<AutoCadEditChunkRecordDto> Chunks { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayoutConfigDto
{
    [JsonPropertyName("layout_name")]
    public string LayoutName { get; set; } = string.Empty;

    [JsonPropertyName("activate")]
    public bool Activate { get; set; } = true;

    [JsonPropertyName("plot_device")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PlotDevice { get; set; }

    [JsonPropertyName("canonical_media_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? CanonicalMediaName { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDocumentLifecycleRequest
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

    [JsonPropertyName("action")]
    public string Action { get; set; } = string.Empty;

    [JsonPropertyName("file_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? FilePath { get; set; }

    [JsonPropertyName("read_only")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ReadOnly { get; set; }

    [JsonPropertyName("layout")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadLayoutConfigDto? Layout { get; set; }

    [JsonPropertyName("fix_errors")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? FixErrors { get; set; }

    // CAD-X2 (#01-#07) extended document settings, sysvars, template & recovery fields
    [JsonPropertyName("title")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Title { get; set; }

    [JsonPropertyName("subject")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Subject { get; set; }

    [JsonPropertyName("author")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Author { get; set; }

    [JsonPropertyName("keywords")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Keywords { get; set; }

    [JsonPropertyName("comments")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Comments { get; set; }

    [JsonPropertyName("last_saved_by")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? LastSavedBy { get; set; }

    [JsonPropertyName("revision_number")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? RevisionNumber { get; set; }

    [JsonPropertyName("hyperlink_base")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? HyperlinkBase { get; set; }

    [JsonPropertyName("custom_properties_upsert")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, string>? CustomPropertiesUpsert { get; set; }

    [JsonPropertyName("custom_properties_remove")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? CustomPropertiesRemove { get; set; }

    [JsonPropertyName("insunits")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Insunits { get; set; }

    [JsonPropertyName("measurement_system")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? MeasurementSystem { get; set; }

    [JsonPropertyName("linear_display_format")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? LinearDisplayFormat { get; set; }

    [JsonPropertyName("linear_precision")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? LinearPrecision { get; set; }

    [JsonPropertyName("angular_display_format")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? AngularDisplayFormat { get; set; }

    [JsonPropertyName("angular_precision")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? AngularPrecision { get; set; }

    [JsonPropertyName("limits_min")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? LimitsMin { get; set; }

    [JsonPropertyName("limits_max")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? LimitsMax { get; set; }

    [JsonPropertyName("limcheck")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Limcheck { get; set; }

    [JsonPropertyName("variable_names")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? VariableNames { get; set; }

    [JsonPropertyName("sysvar_updates")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, JsonElement>? SysvarUpdates { get; set; }

    [JsonPropertyName("include_per_layer_extents")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IncludePerLayerExtents { get; set; }

    [JsonPropertyName("outlier_iqr_multiplier")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? OutlierIqrMultiplier { get; set; }

    [JsonPropertyName("template_file_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TemplateFilePath { get; set; }

    [JsonPropertyName("source_file_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SourceFilePath { get; set; }

    [JsonPropertyName("preset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Preset { get; set; }

    [JsonPropertyName("open_after_create")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? OpenAfterCreate { get; set; }

    [JsonPropertyName("overwrite")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Overwrite { get; set; }

    [JsonPropertyName("purge_unreferenced")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? PurgeUnreferenced { get; set; }

    [JsonPropertyName("view_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ViewAction { get; set; }

    [JsonPropertyName("view_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ViewName { get; set; }

    [JsonPropertyName("view_center")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? ViewCenter { get; set; }

    [JsonPropertyName("view_width")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ViewWidth { get; set; }

    [JsonPropertyName("view_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ViewHeight { get; set; }

    [JsonPropertyName("view_bbox")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? ViewBbox { get; set; }

    [JsonPropertyName("associated_layer_state")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AssociatedLayerState { get; set; }

    [JsonPropertyName("checkpoint_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? CheckpointAction { get; set; }

    [JsonPropertyName("doc_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocId { get; set; }

    [JsonPropertyName("checkpoint_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? CheckpointId { get; set; }

    [JsonPropertyName("label")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Label { get; set; }

    [JsonPropertyName("note")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Note { get; set; }

    [JsonPropertyName("restore_target_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? RestoreTargetPath { get; set; }

    [JsonPropertyName("workspace_root")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? WorkspaceRoot { get; set; }

    public static readonly HashSet<string> AllowedActions = new(StringComparer.Ordinal)
    {
        "open", "save", "save_as", "configure_layout", "plot_pdf", "purge", "audit", "inspect_xrefs",
        "summary_info_inspect", "summary_info_set", "units_and_limits_configure",
        "sysvars_inspect_and_set", "extents_and_limits_inspect",
        "create_from_template", "recover_and_verify", "named_view_manage", "checkpoint_manage"
    };

    public void Validate()
    {
        if (!AllowedActions.Contains(Action))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_DOC_ACTION", $"Unsupported document action '{Action}'.");
        }
        if (Action is "open" or "save_as" or "plot_pdf" or "create_from_template" or "recover_and_verify"
            && string.IsNullOrWhiteSpace(FilePath))
        {
            throw new ProtocolValidationException("ERR_MISSING_FILE_PATH", $"Action '{Action}' requires file_path.");
        }
        if (Action == "recover_and_verify")
        {
            if (string.IsNullOrWhiteSpace(SourceFilePath))
            {
                throw new ProtocolValidationException("ERR_MISSING_SOURCE_PATH", "recover_and_verify requires source_file_path.");
            }
            if (string.Equals(SourceFilePath.Trim(), FilePath!.Trim(), StringComparison.OrdinalIgnoreCase))
            {
                throw new ProtocolValidationException("ERR_PROTECTED_SOURCE_FILE", "recovered output file_path must differ from source_file_path.");
            }
        }
        if (Action == "configure_layout" && (Layout is null || string.IsNullOrWhiteSpace(Layout.LayoutName)))
        {
            throw new ProtocolValidationException("ERR_MISSING_LAYOUT_CONFIG", "configure_layout requires layout.layout_name.");
        }
        if (Action == "named_view_manage")
        {
            if (ViewAction is not ("list" or "save" or "restore_to_active_view" or "delete"))
            {
                throw new ProtocolValidationException("ERR_INVALID_VIEW_ACTION", $"named_view_manage requires view_action in [list, save, restore_to_active_view, delete], got '{ViewAction}'.");
            }
            if (ViewAction != "list")
            {
                CadX4ValidationHelper.ValidateSymbolName(ViewName, "view_name");
            }
            if (ViewAction == "save")
            {
                if (ViewBbox is not null)
                {
                    CadX4ValidationHelper.ValidateFiniteArray(ViewBbox, 4, "view_bbox");
                    if (ViewBbox[2] <= ViewBbox[0] || ViewBbox[3] <= ViewBbox[1])
                    {
                        throw new ProtocolValidationException("ERR_INVALID_BBOX", "view_bbox requires maxX > minX and maxY > minY.");
                    }
                }
                else if (ViewCenter is not null || ViewWidth is not null || ViewHeight is not null)
                {
                    CadX4ValidationHelper.ValidateFiniteArray(ViewCenter, 2, "view_center");
                    CadX4ValidationHelper.ValidateFinitePositive(ViewWidth, "view_width");
                    CadX4ValidationHelper.ValidateFinitePositive(ViewHeight, "view_height");
                }
                else
                {
                    throw new ProtocolValidationException("ERR_MISSING_VIEW_EXTENTS", "named_view_manage save requires view_bbox or (view_center + view_width + view_height).");
                }
            }
        }
        CadX2ValidationHelper.ValidateDocumentLifecycleCadX2(this);
        CadX6ValidationHelper.ValidateDocumentCheckpointManage(this);
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDocumentPreviewResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("action")]
    public string Action { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("plan_sha256")]
    public string PlanSha256 { get; set; } = string.Empty;

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("token_expires_utc")]
    public string TokenExpiresUtc { get; set; } = string.Empty;

    [JsonPropertyName("purge_candidate_count")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? PurgeCandidateCount { get; set; }

    [JsonPropertyName("xrefs")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadXrefInfoDto>? Xrefs { get; set; }

    [JsonPropertyName("summary_info")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadSummaryInfoDto? SummaryInfo { get; set; }

    [JsonPropertyName("units_config")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadUnitsConfigDto? UnitsConfig { get; set; }

    [JsonPropertyName("sysvars")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, AutoCadSysVarValueDto>? SysVars { get; set; }

    [JsonPropertyName("extents_report")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadExtentsReportDto? ExtentsReport { get; set; }

    [JsonPropertyName("named_views")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadNamedView2dDto>? NamedViews { get; set; }

    [JsonPropertyName("target_view_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetViewName { get; set; }

    [JsonPropertyName("checkpoint_manage_result")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadCheckpointManageResultDto? CheckpointManageResult { get; set; }

    [JsonPropertyName("checkpoints")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadCheckpointEntryDto>? Checkpoints { get; set; }

    [JsonPropertyName("warnings")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Warnings { get; set; }

    [JsonPropertyName("summary")]
    public string Summary { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDocumentApplyRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("expected_drawing_state_digest")]
    public string ExpectedDrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("approved")]
    public bool Approved { get; set; }

    [JsonPropertyName("approval_reference")]
    public string ApprovalReference { get; set; } = string.Empty;

    [JsonPropertyName("request")]
    public AutoCadDocumentLifecycleRequest Request { get; set; } = new();

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(DocumentId))
            throw new ProtocolValidationException("ERR_MISSING_DOCUMENT_ID", "document_id is required.");
        if (!Approved)
            throw new ProtocolValidationException("APPROVAL_REQUIRED", "approved=true is required.");
        if (string.IsNullOrWhiteSpace(ApprovalReference))
            throw new ProtocolValidationException("APPROVAL_REFERENCE_MISSING", "approval_reference is required.");
        if (string.IsNullOrWhiteSpace(PreviewToken))
            throw new ProtocolValidationException("PREVIEW_TOKEN_REQUIRED", "preview_token is required.");
        Request.Validate();
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDocumentApplyResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("action")]
    public string Action { get; set; } = string.Empty;

    [JsonPropertyName("succeeded")]
    public bool Succeeded { get; set; }

    [JsonPropertyName("output_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OutputPath { get; set; }

    [JsonPropertyName("backup_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? BackupPath { get; set; }

    [JsonPropertyName("output_size_bytes")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public long? OutputSizeBytes { get; set; }

    [JsonPropertyName("output_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OutputSha256 { get; set; }

    [JsonPropertyName("purged_count")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? PurgedCount { get; set; }

    [JsonPropertyName("audit_errors_found")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? AuditErrorsFound { get; set; }

    [JsonPropertyName("audit_errors_fixed")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? AuditErrorsFixed { get; set; }

    [JsonPropertyName("audit_status")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditStatus { get; set; }

    [JsonPropertyName("audit_fix_errors_enabled")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? AuditFixErrorsEnabled { get; set; }

    [JsonPropertyName("audit_evidence_source")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditEvidenceSource { get; set; }

    [JsonPropertyName("audit_parse_status")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditParseStatus { get; set; }

    [JsonPropertyName("audit_execution_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditExecutionId { get; set; }

    [JsonPropertyName("audit_started_at_utc")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditStartedAtUtc { get; set; }

    [JsonPropertyName("audit_completed_at_utc")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditCompletedAtUtc { get; set; }

    [JsonPropertyName("audit_evidence_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditEvidenceSha256 { get; set; }

    [JsonPropertyName("audit_evidence_write_time_utc")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditEvidenceWriteTimeUtc { get; set; }

    [JsonPropertyName("audit_freshness_status")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AuditFreshnessStatus { get; set; }

    [JsonPropertyName("xrefs")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadXrefInfoDto>? Xrefs { get; set; }

    [JsonPropertyName("summary_info")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadSummaryInfoDto? SummaryInfo { get; set; }

    [JsonPropertyName("units_config")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadUnitsConfigDto? UnitsConfig { get; set; }

    [JsonPropertyName("sysvars")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, AutoCadSysVarValueDto>? SysVars { get; set; }

    [JsonPropertyName("extents_report")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadExtentsReportDto? ExtentsReport { get; set; }

    [JsonPropertyName("source_sha256")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SourceSha256 { get; set; }

    [JsonPropertyName("source_file_untouched")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? SourceFileUntouched { get; set; }

    [JsonPropertyName("entities_recovered")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? EntitiesRecovered { get; set; }

    [JsonPropertyName("updated_drawing_state_digest")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? UpdatedDrawingStateDigest { get; set; }

    [JsonPropertyName("readback_verified")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ReadbackVerified { get; set; }

    [JsonPropertyName("named_views")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadNamedView2dDto>? NamedViews { get; set; }

    [JsonPropertyName("target_view_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetViewName { get; set; }

    [JsonPropertyName("checkpoint_manage_result")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadCheckpointManageResultDto? CheckpointManageResult { get; set; }

    [JsonPropertyName("checkpoints")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadCheckpointEntryDto>? Checkpoints { get; set; }

    [JsonPropertyName("warnings")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Warnings { get; set; }

    [JsonPropertyName("summary")]
    public string Summary { get; set; } = string.Empty;
}

// ============================================================================
// CAD-X1 Measure / Analyze (#76) & Spatial Topology QA (#82) Contracts
// ============================================================================

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadMeasureAndAnalyzeRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentId { get; set; }

    [JsonPropertyName("action")]
    public string Action { get; set; } = "compute_intersections_and_osnaps";

    [JsonPropertyName("handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Handles { get; set; }

    [JsonPropertyName("layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Layer { get; set; }

    [JsonPropertyName("extend_mode")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ExtendMode { get; set; }

    [JsonPropertyName("osnap_kinds")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? OsnapKinds { get; set; }

    [JsonPropertyName("reference_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? ReferencePoint { get; set; }

    [JsonPropertyName("tolerance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? Tolerance { get; set; }

    // CAD-X2 (#44) Block BOM / Attribute Extraction fields
    [JsonPropertyName("block_names")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? BlockNames { get; set; }

    [JsonPropertyName("layer_filter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? LayerFilter { get; set; }

    [JsonPropertyName("include_nested_blocks")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IncludeNestedBlocks { get; set; }

    [JsonPropertyName("group_by_attribute_tags")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? GroupByAttributeTags { get; set; }

    [JsonPropertyName("space")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Space { get; set; }

    // CAD-X3 (#57) Table extraction fields
    [JsonPropertyName("table_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TableHandle { get; set; }

    [JsonPropertyName("grid_window_min")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? GridWindowMin { get; set; }

    [JsonPropertyName("grid_window_max")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? GridWindowMax { get; set; }

    [JsonPropertyName("header_row_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? HeaderRowIndex { get; set; }

    [JsonPropertyName("target_table_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetTableId { get; set; }

    [JsonPropertyName("column_unit_overrides")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, string>? ColumnUnitOverrides { get; set; }

    // CAD-X5 (#71-#75, #77, #78) engineering measurement, takeoff & crosscheck fields
    [JsonPropertyName("include_segment_breakdown")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IncludeSegmentBreakdown { get; set; }

    [JsonPropertyName("outer_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? OuterHandles { get; set; }

    [JsonPropertyName("inner_hole_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? InnerHoleHandles { get; set; }

    [JsonPropertyName("ad_hoc_polygon")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? AdHocPolygon { get; set; }

    [JsonPropertyName("thickness_m_for_volume")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ThicknessMForVolume { get; set; }

    [JsonPropertyName("point_1")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Point1 { get; set; }

    [JsonPropertyName("point_2")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Point2 { get; set; }

    [JsonPropertyName("handle_a")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? HandleA { get; set; }

    [JsonPropertyName("handle_b")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? HandleB { get; set; }

    [JsonPropertyName("segment_index_a")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? SegmentIndexA { get; set; }

    [JsonPropertyName("segment_index_b")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? SegmentIndexB { get; set; }

    [JsonPropertyName("angular_tol_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? AngularTolDeg { get; set; }

    [JsonPropertyName("outer_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OuterHandle { get; set; }

    [JsonPropertyName("inner_void_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? InnerVoidHandles { get; set; }

    [JsonPropertyName("bbox_min")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? BboxMin { get; set; }

    [JsonPropertyName("bbox_max")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? BboxMax { get; set; }

    [JsonPropertyName("include_hatches_in_area")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IncludeHatchesInArea { get; set; }

    [JsonPropertyName("annotation_layer_filter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? AnnotationLayerFilter { get; set; }

    [JsonPropertyName("geometry_layer_filter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? GeometryLayerFilter { get; set; }

    [JsonPropertyName("area_rel_tolerance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? AreaRelTolerance { get; set; }

    [JsonPropertyName("length_abs_tolerance_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? LengthAbsToleranceM { get; set; }

    [JsonPropertyName("max_search_radius_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxSearchRadiusM { get; set; }

    public static readonly HashSet<string> AllowedActions = new(StringComparer.Ordinal)
    {
        "compute_intersections_and_osnaps",
        "block_attribute_extract_bom",
        "table_extract_to_engineering_table",
        "measure_curves",
        "measure_area_and_perimeter",
        "measure_distance",
        "measure_angle_and_curvature",
        "measure_section_properties_2d",
        "layer_and_entity_quantity_summary",
        "dimension_and_text_quantity_crosscheck"
    };

    public void Validate()
    {
        if (!AllowedActions.Contains(Action))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_MEASURE_ACTION", $"Unsupported measure action '{Action}'.");
        }
        CadX2ValidationHelper.ValidateFiniteArray(GridWindowMin, "grid_window_min");
        CadX2ValidationHelper.ValidateFiniteArray(GridWindowMax, "grid_window_max");
        CadX5ValidationHelper.ValidateFinite2dPoint(Point1, "point_1");
        CadX5ValidationHelper.ValidateFinite2dPoint(Point2, "point_2");
        CadX5ValidationHelper.ValidateFinite2dPoint(BboxMin, "bbox_min");
        CadX5ValidationHelper.ValidateFinite2dPoint(BboxMax, "bbox_max");
        if (Action == "table_extract_to_engineering_table")
        {
            if (string.IsNullOrWhiteSpace(TableHandle) && (GridWindowMin is null || GridWindowMax is null))
            {
                throw new ProtocolValidationException("ERR_INVALID_TABLE_EXTRACT", "table_extract_to_engineering_table requires table_handle or grid_window_min/grid_window_max.");
            }
            if (GridWindowMin is not null && GridWindowMax is not null && (GridWindowMin[0] >= GridWindowMax[0] || GridWindowMin[1] >= GridWindowMax[1]))
            {
                throw new ProtocolValidationException("ERR_INVALID_TABLE_EXTRACT", "grid_window_min must be strictly less than grid_window_max in X and Y.");
            }
            if (HeaderRowIndex is < 0)
            {
                throw new ProtocolValidationException("ERR_INVALID_TABLE_EXTRACT", "header_row_index cannot be negative.");
            }
        }
        if (Action == "measure_curves")
        {
            if (Handles is null || Handles.Count == 0 || Handles.Any(string.IsNullOrWhiteSpace))
            {
                throw new ProtocolValidationException("ERR_INVALID_HANDLE", "measure_curves requires a non-empty list of entity handles.");
            }
        }
        if (Action == "measure_area_and_perimeter")
        {
            bool hasOuter = OuterHandles is { Count: > 0 } && OuterHandles.All(h => !string.IsNullOrWhiteSpace(h));
            bool hasPoly = AdHocPolygon is { Count: >= 3 };
            if (!hasOuter && !hasPoly)
            {
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "measure_area_and_perimeter requires outer_handles or ad_hoc_polygon (>= 3 points).");
            }
            if (AdHocPolygon is not null && AdHocPolygon.Any(p => p.Length < 2 || p.Any(v => !double.IsFinite(v))))
            {
                throw new ProtocolValidationException("ERR_INVALID_COORDINATE", "ad_hoc_polygon points must contain finite XY coordinates.");
            }
            if (ThicknessMForVolume.HasValue && (!double.IsFinite(ThicknessMForVolume.Value) || ThicknessMForVolume.Value <= 0.0))
            {
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "thickness_m_for_volume must be finite and > 0.");
            }
        }
        if (Action == "measure_distance")
        {
            int operands = (Point1 is not null ? 1 : 0) + (Point2 is not null ? 1 : 0) + (!string.IsNullOrWhiteSpace(HandleA) ? 1 : 0) + (!string.IsNullOrWhiteSpace(HandleB) ? 1 : 0);
            if (operands != 2)
            {
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "measure_distance requires exactly two operands among point_1, point_2, handle_a, and handle_b.");
            }
        }
        if (Action == "measure_angle_and_curvature")
        {
            if (string.IsNullOrWhiteSpace(HandleA))
            {
                throw new ProtocolValidationException("ERR_INVALID_HANDLE", "measure_angle_and_curvature requires handle_a.");
            }
            if (AngularTolDeg.HasValue && (!double.IsFinite(AngularTolDeg.Value) || AngularTolDeg.Value <= 0.0))
            {
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "angular_tol_deg must be finite and > 0.");
            }
        }
        if (Action == "measure_section_properties_2d")
        {
            if (string.IsNullOrWhiteSpace(OuterHandle))
            {
                throw new ProtocolValidationException("ERR_INVALID_HANDLE", "measure_section_properties_2d requires outer_handle.");
            }
        }
        if (Action == "layer_and_entity_quantity_summary" && BboxMin is not null && BboxMax is not null && (BboxMin[0] > BboxMax[0] || BboxMin[1] > BboxMax[1]))
        {
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "bbox_min cannot exceed bbox_max.");
        }
        if (Action == "dimension_and_text_quantity_crosscheck")
        {
            if (AreaRelTolerance.HasValue && (!double.IsFinite(AreaRelTolerance.Value) || AreaRelTolerance.Value <= 0.0))
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "area_rel_tolerance must be finite and > 0.");
            if (LengthAbsToleranceM.HasValue && (!double.IsFinite(LengthAbsToleranceM.Value) || LengthAbsToleranceM.Value <= 0.0))
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "length_abs_tolerance_m must be finite and > 0.");
            if (MaxSearchRadiusM.HasValue && (!double.IsFinite(MaxSearchRadiusM.Value) || MaxSearchRadiusM.Value <= 0.0))
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "max_search_radius_m must be finite and > 0.");
        }
        if (Handles is not null && Handles.Any(string.IsNullOrWhiteSpace))
        {
            throw new ProtocolValidationException("ERR_INVALID_HANDLE", "handles cannot contain empty strings.");
        }
        if (ExtendMode is not null && ExtendMode is not ("none" or "extend_first" or "extend_both"))
        {
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "extend_mode must be 'none', 'extend_first', or 'extend_both'.");
        }
        if (ReferencePoint is not null && (ReferencePoint.Length < 2 || ReferencePoint.Length > 3 || ReferencePoint.Any(v => !double.IsFinite(v))))
        {
            throw new ProtocolValidationException("ERR_INVALID_COORDINATE", "reference_point must have 2 or 3 finite numbers.");
        }
        if (Tolerance.HasValue && (!double.IsFinite(Tolerance.Value) || Tolerance.Value <= 0.0))
        {
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "tolerance must be finite and > 0.");
        }
        if (Space is not null && Space is not ("Model" or "PaperSpace" or "AllLayouts"))
        {
            throw new ProtocolValidationException("ERR_INVALID_SPACE", "space must be 'Model', 'PaperSpace', or 'AllLayouts'.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadCurveIntersectionDto
{
    [JsonPropertyName("handle_a")]
    public string HandleA { get; set; } = string.Empty;

    [JsonPropertyName("handle_b")]
    public string HandleB { get; set; } = string.Empty;

    [JsonPropertyName("kind")]
    public string Kind { get; set; } = "on_both_operands";

    [JsonPropertyName("point")]
    public double[] Point { get; set; } = [];

    [JsonPropertyName("param_a")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ParamA { get; set; }

    [JsonPropertyName("param_b")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ParamB { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadOsnapPointDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("osnap_kind")]
    public string OsnapKind { get; set; } = string.Empty;

    [JsonPropertyName("point")]
    public double[] Point { get; set; } = [];

    [JsonPropertyName("tangent_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? TangentDeg { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadMeasureAndAnalyzeResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("insunits_code")]
    public int InsunitsCode { get; set; }

    [JsonPropertyName("action")]
    public string Action { get; set; } = "compute_intersections_and_osnaps";

    [JsonPropertyName("analyzed_handles")]
    public List<string> AnalyzedHandles { get; set; } = [];

    [JsonPropertyName("pairwise_intersections")]
    public List<AutoCadCurveIntersectionDto> PairwiseIntersections { get; set; } = [];

    [JsonPropertyName("osnap_points")]
    public List<AutoCadOsnapPointDto> OsnapPoints { get; set; } = [];

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];

    // CAD-X2 (#44) Block BOM / Attribute Extraction outputs
    [JsonPropertyName("total_instances")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? TotalInstances { get; set; }

    [JsonPropertyName("instances")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadExtractedBlockInstanceDto>? Instances { get; set; }

    [JsonPropertyName("aggregated_bom_rows")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadBomGroupRowDto>? AggregatedBomRows { get; set; }

    // CAD-X3 (#57) Table extraction outputs
    [JsonPropertyName("extraction_mode")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ExtractionMode { get; set; }

    [JsonPropertyName("table_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TableHandle { get; set; }

    [JsonPropertyName("table_title")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TableTitle { get; set; }

    [JsonPropertyName("num_rows")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? NumRows { get; set; }

    [JsonPropertyName("num_columns")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? NumColumns { get; set; }

    [JsonPropertyName("headers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Headers { get; set; }

    [JsonPropertyName("raw_cells")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<List<string>>? RawCells { get; set; }

    [JsonPropertyName("unassigned_texts")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? UnassignedTexts { get; set; }

    [JsonPropertyName("engineering_table")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public JsonElement? EngineeringTable { get; set; }

    // CAD-X5 (#71-#75, #77, #78) outputs
    [JsonPropertyName("curve_measurements")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadCurveMeasurementDto>? CurveMeasurements { get; set; }

    [JsonPropertyName("total_length_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? TotalLengthM { get; set; }

    [JsonPropertyName("display_unit_totals")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, double>? DisplayUnitTotals { get; set; }

    [JsonPropertyName("area_and_perimeter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadAreaAndPerimeterReportDto? AreaAndPerimeter { get; set; }

    [JsonPropertyName("distance_measurement")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadDistanceMeasurementDto? DistanceMeasurement { get; set; }

    [JsonPropertyName("angle_and_curvature")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadAngleAndCurvatureReportDto? AngleAndCurvature { get; set; }

    [JsonPropertyName("section_properties_2d")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadSectionProperties2dDto? SectionProperties2d { get; set; }

    [JsonPropertyName("layer_quantity_summary")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadLayerQuantitySummaryDto? LayerQuantitySummary { get; set; }

    [JsonPropertyName("annotation_crosscheck")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadAnnotationCrosscheckReportDto? AnnotationCrosscheck { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadQaAndCompareRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentId { get; set; }

    [JsonPropertyName("action")]
    public string Action { get; set; } = "topology_gaps_overlaps_and_collisions";

    [JsonPropertyName("layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Layer { get; set; }

    [JsonPropertyName("duplicate_tolerance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? DuplicateTolerance { get; set; }

    [JsonPropertyName("gap_min_tolerance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? GapMinTolerance { get; set; }

    [JsonPropertyName("gap_max_threshold")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? GapMaxThreshold { get; set; }

    [JsonPropertyName("overshoot_max_length")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? OvershootMaxLength { get; set; }

    [JsonPropertyName("check_annotation_collisions")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? CheckAnnotationCollisions { get; set; }

    [JsonPropertyName("limit")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Limit { get; set; }

    // CAD-X2 (#12) Layer usage & orphan audit filter
    [JsonPropertyName("include_empty_only")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IncludeEmptyOnly { get; set; }

    // CAD-X3 (#62) Boundary closure & island validation inputs
    [JsonPropertyName("outer_boundary_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? OuterBoundaryHandles { get; set; }

    [JsonPropertyName("inner_island_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? InnerIslandHandles { get; set; }

    [JsonPropertyName("layer_filter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? LayerFilter { get; set; }

    [JsonPropertyName("max_gap_search_distance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxGapSearchDistance { get; set; }

    [JsonPropertyName("required_titleblock_tags")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? RequiredTitleblockTags { get; set; }

    [JsonPropertyName("titleblock_block_pattern")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TitleblockBlockPattern { get; set; }

    [JsonPropertyName("allowed_layer_regex")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AllowedLayerRegex { get; set; }

    [JsonPropertyName("require_bylayer_color")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? RequireBylayerColor { get; set; }

    [JsonPropertyName("require_bylayer_linetype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? RequireBylayerLinetype { get; set; }

    [JsonPropertyName("require_bylayer_lineweight")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? RequireBylayerLineweight { get; set; }

    [JsonPropertyName("allowed_text_styles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? AllowedTextStyles { get; set; }

    [JsonPropertyName("allowed_dim_styles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? AllowedDimStyles { get; set; }

    [JsonPropertyName("allowed_text_heights")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double>? AllowedTextHeights { get; set; }

    [JsonPropertyName("flag_layer_zero_geometry")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? FlagLayerZeroGeometry { get; set; }

    [JsonPropertyName("flag_defpoints_geometry")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? FlagDefpointsGeometry { get; set; }

    [JsonPropertyName("expected_dimlfac")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ExpectedDimlfac { get; set; }

    [JsonPropertyName("measurement_tolerance")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MeasurementTolerance { get; set; }

    [JsonPropertyName("flag_any_text_override")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? FlagAnyTextOverride { get; set; }

    [JsonPropertyName("baseline_file_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? BaselineFilePath { get; set; }

    [JsonPropertyName("target_file_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetFilePath { get; set; }

    [JsonPropertyName("include_unchanged")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IncludeUnchanged { get; set; }

    public int Validate()
    {
        if (Action is not (
            "topology_gaps_overlaps_and_collisions"
            or "layer_usage_and_orphan_audit"
            or "boundary_validate_closure_and_islands"
            or "drawing_preflight_and_completeness"
            or "standards_and_bylayer_audit"
            or "dimension_measurement_truth_audit"
            or "drawing_diff_revisions"))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_QA_ACTION", $"Unsupported QA action '{Action}'.");
        }
        if (MaxGapSearchDistance.HasValue && (!double.IsFinite(MaxGapSearchDistance.Value) || MaxGapSearchDistance.Value <= 0.0))
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "max_gap_search_distance must be finite and > 0.");
        if (!string.IsNullOrWhiteSpace(AllowedLayerRegex))
        {
            try { _ = new System.Text.RegularExpressions.Regex(AllowedLayerRegex); }
            catch (ArgumentException ex)
            {
                throw new ProtocolValidationException("ERR_INVALID_REGEX", $"Invalid allowed_layer_regex '{AllowedLayerRegex}': {ex.Message}");
            }
        }
        if (ExpectedDimlfac.HasValue && (!double.IsFinite(ExpectedDimlfac.Value) || ExpectedDimlfac.Value <= 0.0))
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "expected_dimlfac must be finite and > 0.");
        if (MeasurementTolerance.HasValue && (!double.IsFinite(MeasurementTolerance.Value) || MeasurementTolerance.Value <= 0.0))
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "measurement_tolerance must be finite and > 0.");
        if (Action == "drawing_diff_revisions")
        {
            if (string.IsNullOrWhiteSpace(BaselineFilePath))
                throw new ProtocolValidationException("ERR_MISSING_BASELINE_PATH", "drawing_diff_revisions requires baseline_file_path.");
            if (BaselineFilePath.Split(['/', '\\']).Any(s => s == ".."))
                throw new ProtocolValidationException("ERR_WORKSPACE_PATH", "baseline_file_path cannot contain '..' segments.");
            if (!string.IsNullOrWhiteSpace(TargetFilePath) && TargetFilePath.Split(['/', '\\']).Any(s => s == ".."))
                throw new ProtocolValidationException("ERR_WORKSPACE_PATH", "target_file_path cannot contain '..' segments.");
        }
        int limit = Limit.GetValueOrDefault(200);
        if (limit <= 0 || limit > InspectionConstants.MaxPageSize)
        {
            throw new ProtocolValidationException("ERR_INVALID_LIMIT", $"limit must be in 1..={InspectionConstants.MaxPageSize}.");
        }
        if (DuplicateTolerance.HasValue && (!double.IsFinite(DuplicateTolerance.Value) || DuplicateTolerance.Value <= 0.0))
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "duplicate_tolerance must be finite and > 0.");
        if (GapMinTolerance.HasValue && (!double.IsFinite(GapMinTolerance.Value) || GapMinTolerance.Value < 0.0))
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "gap_min_tolerance must be finite and >= 0.");
        if (GapMaxThreshold.HasValue && (!double.IsFinite(GapMaxThreshold.Value) || GapMaxThreshold.Value <= 0.0))
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "gap_max_threshold must be finite and > 0.");
        if (OvershootMaxLength.HasValue && (!double.IsFinite(OvershootMaxLength.Value) || OvershootMaxLength.Value < 0.0))
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "overshoot_max_length must be finite and >= 0.");
        return limit;
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTopologyDuplicateDto
{
    [JsonPropertyName("handle_a")]
    public string HandleA { get; set; } = string.Empty;

    [JsonPropertyName("handle_b")]
    public string HandleB { get; set; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = string.Empty;

    [JsonPropertyName("overlap_length")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? OverlapLength { get; set; }

    [JsonPropertyName("detail")]
    public string Detail { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTopologyNearGapDto
{
    [JsonPropertyName("handle_a")]
    public string HandleA { get; set; } = string.Empty;

    [JsonPropertyName("handle_b")]
    public string HandleB { get; set; } = string.Empty;

    [JsonPropertyName("point_a")]
    public double[] PointA { get; set; } = [];

    [JsonPropertyName("point_b")]
    public double[] PointB { get; set; } = [];

    [JsonPropertyName("gap_distance")]
    public double GapDistance { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTopologyOvershootDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("cutting_handle")]
    public string CuttingHandle { get; set; } = string.Empty;

    [JsonPropertyName("free_endpoint")]
    public double[] FreeEndpoint { get; set; } = [];

    [JsonPropertyName("intersection_point")]
    public double[] IntersectionPoint { get; set; } = [];

    [JsonPropertyName("tail_length")]
    public double TailLength { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTopologyCollisionDto
{
    [JsonPropertyName("handle_a")]
    public string HandleA { get; set; } = string.Empty;

    [JsonPropertyName("handle_b")]
    public string HandleB { get; set; } = string.Empty;

    [JsonPropertyName("type_a")]
    public string TypeA { get; set; } = string.Empty;

    [JsonPropertyName("type_b")]
    public string TypeB { get; set; } = string.Empty;

    [JsonPropertyName("overlap_min")]
    public double[] OverlapMin { get; set; } = [];

    [JsonPropertyName("overlap_max")]
    public double[] OverlapMax { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadQaAndCompareResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("insunits_code")]
    public int InsunitsCode { get; set; }

    [JsonPropertyName("action")]
    public string Action { get; set; } = "topology_gaps_overlaps_and_collisions";

    [JsonPropertyName("evaluated_entities")]
    public int EvaluatedEntities { get; set; }

    [JsonPropertyName("skipped_unsupported_entities")]
    public int SkippedUnsupportedEntities { get; set; }

    [JsonPropertyName("duplicate_pairs")]
    public List<AutoCadTopologyDuplicateDto> DuplicatePairs { get; set; } = [];

    [JsonPropertyName("collinear_overlap_pairs")]
    public List<AutoCadTopologyDuplicateDto> CollinearOverlapPairs { get; set; } = [];

    [JsonPropertyName("near_gap_pairs")]
    public List<AutoCadTopologyNearGapDto> NearGapPairs { get; set; } = [];

    [JsonPropertyName("dangling_overshoots")]
    public List<AutoCadTopologyOvershootDto> DanglingOvershoots { get; set; } = [];

    [JsonPropertyName("annotation_collisions")]
    public List<AutoCadTopologyCollisionDto> AnnotationCollisions { get; set; } = [];

    [JsonPropertyName("total_findings")]
    public int TotalFindings { get; set; }

    [JsonPropertyName("is_clean")]
    public bool IsClean { get; set; }

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];

    // CAD-X2 (#12) Layer usage & orphan audit outputs
    [JsonPropertyName("total_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? TotalLayers { get; set; }

    [JsonPropertyName("total_modelspace_entities")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? TotalModelspaceEntities { get; set; }

    [JsonPropertyName("empty_purgeable_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? EmptyPurgeableLayers { get; set; }

    [JsonPropertyName("empty_block_referenced_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, List<string>>? EmptyBlockReferencedLayers { get; set; }

    [JsonPropertyName("layer_usage")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadLayerUsageRecordDto>? LayerUsage { get; set; }

    // CAD-X3 (#62) Boundary closure & island validation outputs
    [JsonPropertyName("all_boundaries_valid")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? AllBoundariesValid { get; set; }

    [JsonPropertyName("valid_closed_loops_count")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? ValidClosedLoopsCount { get; set; }

    [JsonPropertyName("open_gap_diagnostics")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadBoundaryGapDiagnosticDto>? OpenGapDiagnostics { get; set; }

    [JsonPropertyName("self_intersections")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadSelfIntersectionDiagnosticDto>? SelfIntersections { get; set; }

    [JsonPropertyName("island_containment_errors")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? IslandContainmentErrors { get; set; }

    [JsonPropertyName("net_valid_area")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? NetValidArea { get; set; }

    [JsonPropertyName("preflight_report")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadPreflightReportDto? PreflightReport { get; set; }

    [JsonPropertyName("standards_audit_report")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadStandardsAuditReportDto? StandardsAuditReport { get; set; }

    [JsonPropertyName("dimension_truth_report")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadDimensionTruthAuditReportDto? DimensionTruthReport { get; set; }

    [JsonPropertyName("revision_diff_report")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadRevisionDiffReportDto? RevisionDiffReport { get; set; }
}
