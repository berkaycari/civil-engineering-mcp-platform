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

    public static readonly HashSet<string> AllowedOps = new(StringComparer.Ordinal)
    {
        "create_layer", "set_layer_properties", "create_line", "create_circle", "create_arc", "create_lwpolyline",
        "insert_block", "create_text", "create_mtext", "create_dimension",
        "move", "copy", "rotate", "scale", "mirror", "offset", "erase", "set_properties"
    };

    public static readonly HashSet<string> AllowedDimensionSubtypes = new(StringComparer.OrdinalIgnoreCase)
    {
        "linear_or_aligned", "aligned", "rotated", "radial", "diameter"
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

        if (Radius.HasValue && (!double.IsFinite(Radius.Value) || Radius.Value <= 0.0))
        {
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "radius must be finite and > 0.");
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
        if (Vertices is not null)
        {
            foreach (var v in Vertices) v.Validate();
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

    public static readonly HashSet<string> AllowedActions = new(StringComparer.Ordinal)
    {
        "open", "save", "save_as", "configure_layout", "plot_pdf", "purge", "audit", "inspect_xrefs"
    };

    public void Validate()
    {
        if (!AllowedActions.Contains(Action))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_DOC_ACTION", $"Unsupported document action '{Action}'.");
        }
        if (Action is "open" or "save_as" or "plot_pdf" && string.IsNullOrWhiteSpace(FilePath))
        {
            throw new ProtocolValidationException("ERR_MISSING_FILE_PATH", $"Action '{Action}' requires file_path.");
        }
        if (Action == "configure_layout" && (Layout is null || string.IsNullOrWhiteSpace(Layout.LayoutName)))
        {
            throw new ProtocolValidationException("ERR_MISSING_LAYOUT_CONFIG", "configure_layout requires layout.layout_name.");
        }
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

    [JsonPropertyName("summary")]
    public string Summary { get; set; } = string.Empty;
}
