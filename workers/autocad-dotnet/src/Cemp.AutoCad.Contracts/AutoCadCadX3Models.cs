using System.Text.RegularExpressions;
using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadSelectionFilterDto
{
    [JsonPropertyName("mode")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Mode { get; set; }

    [JsonPropertyName("min_pt")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? MinPt { get; set; }

    [JsonPropertyName("max_pt")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? MaxPt { get; set; }

    [JsonPropertyName("polygon_vertices")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? PolygonVertices { get; set; }

    [JsonPropertyName("is_fence")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsFence { get; set; }

    [JsonPropertyName("layer_glob")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? LayerGlob { get; set; }

    [JsonPropertyName("layer_filter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? LayerFilter { get; set; }

    [JsonPropertyName("entity_types")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? EntityTypes { get; set; }

    [JsonPropertyName("exclude_locked_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ExcludeLockedLayers { get; set; }

    [JsonPropertyName("color_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public short? ColorIndex { get; set; }

    [JsonPropertyName("is_color_bylayer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsColorBylayer { get; set; }

    [JsonPropertyName("linetype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Linetype { get; set; }

    [JsonPropertyName("is_linetype_bylayer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsLinetypeBylayer { get; set; }

    [JsonPropertyName("lineweight")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Lineweight { get; set; }

    [JsonPropertyName("is_lineweight_bylayer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsLineweightBylayer { get; set; }

    [JsonPropertyName("has_any_bylayer_override")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? HasAnyBylayerOverride { get; set; }

    [JsonPropertyName("is_closed")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsClosed { get; set; }

    [JsonPropertyName("visible")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Visible { get; set; }

    [JsonPropertyName("text_regex")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TextRegex { get; set; }

    [JsonPropertyName("text_style")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TextStyle { get; set; }

    [JsonPropertyName("min_text_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MinTextHeight { get; set; }

    [JsonPropertyName("max_text_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxTextHeight { get; set; }

    [JsonPropertyName("dimension_subtype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DimensionSubtype { get; set; }

    [JsonPropertyName("min_dimension_measurement")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MinDimensionMeasurement { get; set; }

    [JsonPropertyName("max_dimension_measurement")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxDimensionMeasurement { get; set; }

    [JsonPropertyName("is_dimension_overridden")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsDimensionOverridden { get; set; }

    [JsonPropertyName("block_name_glob")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? BlockNameGlob { get; set; }

    [JsonPropertyName("attribute_predicates")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, string>? AttributePredicates { get; set; }

    [JsonPropertyName("space")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Space { get; set; }

    public void Validate() => CadX3ValidationHelper.ValidateSelectionFilter(Mode ?? "by_visual_properties", this);
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadSelectAndFilterRequest
{
    [JsonPropertyName("instance_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? InstanceId { get; set; }

    [JsonPropertyName("document_id")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DocumentId { get; set; }

    [JsonPropertyName("mode")]
    public string Mode { get; set; } = "window";

    [JsonPropertyName("min_pt")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? MinPt { get; set; }

    [JsonPropertyName("max_pt")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? MaxPt { get; set; }

    [JsonPropertyName("polygon_vertices")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<double[]>? PolygonVertices { get; set; }

    [JsonPropertyName("is_fence")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsFence { get; set; }

    [JsonPropertyName("layer_glob")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? LayerGlob { get; set; }

    [JsonPropertyName("layer_filter")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? LayerFilter { get; set; }

    [JsonPropertyName("entity_types")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? EntityTypes { get; set; }

    [JsonPropertyName("exclude_locked_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ExcludeLockedLayers { get; set; }

    [JsonPropertyName("color_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public short? ColorIndex { get; set; }

    [JsonPropertyName("is_color_bylayer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsColorBylayer { get; set; }

    [JsonPropertyName("linetype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Linetype { get; set; }

    [JsonPropertyName("is_linetype_bylayer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsLinetypeBylayer { get; set; }

    [JsonPropertyName("lineweight")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Lineweight { get; set; }

    [JsonPropertyName("is_lineweight_bylayer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsLineweightBylayer { get; set; }

    [JsonPropertyName("has_any_bylayer_override")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? HasAnyBylayerOverride { get; set; }

    [JsonPropertyName("is_closed")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsClosed { get; set; }

    [JsonPropertyName("visible")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Visible { get; set; }

    [JsonPropertyName("text_regex")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TextRegex { get; set; }

    [JsonPropertyName("text_style")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TextStyle { get; set; }

    [JsonPropertyName("min_text_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MinTextHeight { get; set; }

    [JsonPropertyName("max_text_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxTextHeight { get; set; }

    [JsonPropertyName("dimension_subtype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DimensionSubtype { get; set; }

    [JsonPropertyName("min_dimension_measurement")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MinDimensionMeasurement { get; set; }

    [JsonPropertyName("max_dimension_measurement")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxDimensionMeasurement { get; set; }

    [JsonPropertyName("is_dimension_overridden")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsDimensionOverridden { get; set; }

    [JsonPropertyName("block_name_glob")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? BlockNameGlob { get; set; }

    [JsonPropertyName("attribute_predicates")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, string>? AttributePredicates { get; set; }

    [JsonPropertyName("space")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Space { get; set; }

    // text_find (#48) parameters
    [JsonPropertyName("pattern")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Pattern { get; set; }

    [JsonPropertyName("is_regex")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsRegex { get; set; }

    [JsonPropertyName("case_sensitive")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? CaseSensitive { get; set; }

    [JsonPropertyName("whole_word")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? WholeWord { get; set; }

    [JsonPropertyName("scopes")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Scopes { get; set; }

    [JsonPropertyName("spaces")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? Spaces { get; set; }

    [JsonPropertyName("offset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Offset { get; set; }

    [JsonPropertyName("limit")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Limit { get; set; }

    public AutoCadSelectionFilterDto ToFilterDto() => new()
    {
        Mode = Mode,
        MinPt = MinPt,
        MaxPt = MaxPt,
        PolygonVertices = PolygonVertices,
        IsFence = IsFence,
        LayerGlob = LayerGlob,
        LayerFilter = LayerFilter,
        EntityTypes = EntityTypes,
        ExcludeLockedLayers = ExcludeLockedLayers,
        ColorIndex = ColorIndex,
        IsColorBylayer = IsColorBylayer,
        Linetype = Linetype,
        IsLinetypeBylayer = IsLinetypeBylayer,
        Lineweight = Lineweight,
        IsLineweightBylayer = IsLineweightBylayer,
        HasAnyBylayerOverride = HasAnyBylayerOverride,
        IsClosed = IsClosed,
        Visible = Visible,
        TextRegex = TextRegex,
        TextStyle = TextStyle,
        MinTextHeight = MinTextHeight,
        MaxTextHeight = MaxTextHeight,
        DimensionSubtype = DimensionSubtype,
        MinDimensionMeasurement = MinDimensionMeasurement,
        MaxDimensionMeasurement = MaxDimensionMeasurement,
        IsDimensionOverridden = IsDimensionOverridden,
        BlockNameGlob = BlockNameGlob,
        AttributePredicates = AttributePredicates,
        Space = Space,
    };

    public (int Offset, int Limit) Validate()
    {
        var f = ToFilterDto();
        CadX3ValidationHelper.ValidateSelectionFilter(Mode, f);
        if (Mode == "text_find")
        {
            if (string.IsNullOrEmpty(Pattern))
            {
                throw new ProtocolValidationException("ERR_MISSING_PATTERN", "text_find requires a non-empty pattern.");
            }
            if (IsRegex == true)
            {
                try { _ = new Regex(Pattern); }
                catch (ArgumentException ex)
                {
                    throw new ProtocolValidationException("ERR_INVALID_REGEX", $"Invalid pattern regex '{Pattern}': {ex.Message}");
                }
            }
        }
        int offset = Offset.GetValueOrDefault(0);
        int limit = Limit.GetValueOrDefault(200);
        if (offset < 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_OFFSET", "offset must be >= 0.");
        }
        if (limit <= 0 || limit > InspectionConstants.MaxPageSize)
        {
            throw new ProtocolValidationException("ERR_INVALID_LIMIT", $"limit must be in 1..={InspectionConstants.MaxPageSize}.");
        }
        return (offset, limit);
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadFenceHitDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("distance_along_fence")]
    public double DistanceAlongFence { get; set; }

    [JsonPropertyName("intersection_point")]
    public double[] IntersectionPoint { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTextMatchRecordDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("space")]
    public string Space { get; set; } = "Model";

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    [JsonPropertyName("attribute_tag_or_cell")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AttributeTagOrCell { get; set; }

    [JsonPropertyName("matched_text")]
    public string MatchedText { get; set; } = string.Empty;

    [JsonPropertyName("full_text")]
    public string FullText { get; set; } = string.Empty;

    [JsonPropertyName("location")]
    public double[] Location { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadSelectAndFilterResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("insunits_code")]
    public int InsunitsCode { get; set; }

    [JsonPropertyName("mode")]
    public string Mode { get; set; } = string.Empty;

    [JsonPropertyName("matched_count")]
    public int MatchedCount { get; set; }

    [JsonPropertyName("matched_handles")]
    public List<string> MatchedHandles { get; set; } = [];

    [JsonPropertyName("selection_digest")]
    public string SelectionDigest { get; set; } = string.Empty;

    [JsonPropertyName("counts_by_type")]
    public Dictionary<string, int> CountsByType { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    [JsonPropertyName("enclosed_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? EnclosedHandles { get; set; }

    [JsonPropertyName("crossing_boundary_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? CrossingBoundaryHandles { get; set; }

    [JsonPropertyName("polygon_area")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? PolygonArea { get; set; }

    [JsonPropertyName("fence_intersections")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadFenceHitDto>? FenceIntersections { get; set; }

    [JsonPropertyName("override_summary_by_layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, int>? OverrideSummaryByLayer { get; set; }

    [JsonPropertyName("total_matches")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? TotalMatches { get; set; }

    [JsonPropertyName("matches")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadTextMatchRecordDto>? Matches { get; set; }

    [JsonPropertyName("entities")]
    public List<AutoCadRichEntityDto> Entities { get; set; } = [];

    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadModifyWhereActionDto
{
    [JsonPropertyName("target_layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetLayer { get; set; }

    [JsonPropertyName("color_index")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public short? ColorIndex { get; set; }

    [JsonPropertyName("reset_bylayer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ResetBylayer { get; set; }

    [JsonPropertyName("linetype")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Linetype { get; set; }

    [JsonPropertyName("lineweight")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? Lineweight { get; set; }

    [JsonPropertyName("erase")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Erase { get; set; }

    public void Validate()
    {
        if (ColorIndex.HasValue && (ColorIndex.Value < 1 || ColorIndex.Value > 256))
        {
            throw new ProtocolValidationException("ERR_INVALID_COLOR", "modify_where color_index must be in 1..=256 (256=ByLayer).");
        }
        if (Lineweight.HasValue && Lineweight.Value is not (-3 or -2 or -1 or 0 or 5 or 9 or 13 or 15 or 18 or 20 or 25 or 30 or 35 or 40 or 50 or 53 or 60 or 70 or 80 or 90 or 100 or 106 or 120 or 140 or 158 or 200 or 211))
        {
            throw new ProtocolValidationException("ERR_INVALID_LINEWEIGHT", $"Invalid AutoCAD lineweight {Lineweight.Value}.");
        }
        if (Erase != true
            && string.IsNullOrWhiteSpace(TargetLayer)
            && !ColorIndex.HasValue
            && ResetBylayer != true
            && string.IsNullOrWhiteSpace(Linetype)
            && !Lineweight.HasValue)
        {
            throw new ProtocolValidationException("ERR_EMPTY_MODIFY_WHERE_ACTION", "modify_where set_action must specify at least one mutation (target_layer, color_index, reset_bylayer, linetype, lineweight, or erase).");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTableCellPatchDto
{
    [JsonPropertyName("row")]
    public int Row { get; set; }

    [JsonPropertyName("col")]
    public int Col { get; set; }

    [JsonPropertyName("value")]
    public string Value { get; set; } = string.Empty;

    [JsonPropertyName("text_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? TextHeight { get; set; }

    public void Validate()
    {
        if (Row < 0 || Col < 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_TABLE_CELL", "cell_patches row and col must be >= 0.");
        }
        if (TextHeight.HasValue && (!double.IsFinite(TextHeight.Value) || TextHeight.Value <= 0.0))
        {
            throw new ProtocolValidationException("ERR_INVALID_TEXT_HEIGHT", "cell_patches text_height must be finite and > 0.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTableMergeRangeDto
{
    [JsonPropertyName("top_row")]
    public int TopRow { get; set; }

    [JsonPropertyName("left_col")]
    public int LeftCol { get; set; }

    [JsonPropertyName("bottom_row")]
    public int BottomRow { get; set; }

    [JsonPropertyName("right_col")]
    public int RightCol { get; set; }

    public void Validate()
    {
        if (TopRow < 0 || LeftCol < 0 || BottomRow < TopRow || RightCol < LeftCol)
        {
            throw new ProtocolValidationException("ERR_INVALID_TABLE_MERGE", "merged_ranges requires 0 <= top_row <= bottom_row and 0 <= left_col <= right_col.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBoundaryGapDiagnosticDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("gap_start")]
    public double[] GapStart { get; set; } = [];

    [JsonPropertyName("gap_end")]
    public double[] GapEnd { get; set; } = [];

    [JsonPropertyName("gap_distance")]
    public double GapDistance { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadSelfIntersectionDiagnosticDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("point")]
    public double[] Point { get; set; } = [];

    [JsonPropertyName("detail")]
    public string Detail { get; set; } = string.Empty;
}

public static class CadX3ValidationHelper
{
    public static readonly HashSet<string> AllowedSelectionModes = new(StringComparer.Ordinal)
    {
        "window", "crossing_window", "window_polygon", "crossing_polygon",
        "by_visual_properties", "by_annotation_predicates", "text_find"
    };

    public static readonly HashSet<string> AllowedExtendedDimensionSubtypes = new(StringComparer.OrdinalIgnoreCase)
    {
        "angular_3point", "angular_2line", "ordinate_x", "ordinate_y", "arc_length"
    };

    public static readonly HashSet<string> AllowedDimChainModes = new(StringComparer.Ordinal)
    {
        "chain", "baseline", "chain_with_overall", "polyline_exterior_auto"
    };

    public static readonly HashSet<string> AllowedHatchStyles = new(StringComparer.OrdinalIgnoreCase)
    {
        "Normal", "Outer", "Ignore"
    };

    public static readonly HashSet<string> AllowedHatchBoundaryActions = new(StringComparer.Ordinal)
    {
        "reconstruct_boundary_entities", "add_island_loops", "remove_loop_at_index"
    };

    public static readonly HashSet<string> AllowedDrawOrderActions = new(StringComparer.Ordinal)
    {
        "move_to_top", "move_to_bottom", "move_above", "move_below",
        "standardize_hatches_back_annotations_front", "set_wipeout_frame"
    };

    public static void ValidateSelectionFilter(string mode, AutoCadSelectionFilterDto f)
    {
        if (!AllowedSelectionModes.Contains(mode))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_SELECTION_MODE", $"Unsupported selection mode '{mode}'.");
        }
        CadX2ValidationHelper.ValidateFiniteArray(f.MinPt, "min_pt");
        CadX2ValidationHelper.ValidateFiniteArray(f.MaxPt, "max_pt");
        if (f.PolygonVertices is not null)
        {
            foreach (var v in f.PolygonVertices) CadX2ValidationHelper.ValidateFiniteArray(v, "polygon_vertices[]");
        }
        if (mode is "window" or "crossing_window")
        {
            if (f.MinPt is null || f.MaxPt is null)
            {
                throw new ProtocolValidationException("ERR_INVALID_SELECTION_BOUNDS", $"{mode} requires both min_pt and max_pt diagonal corners.");
            }
            if (f.MinPt[0] >= f.MaxPt[0] || f.MinPt[1] >= f.MaxPt[1])
            {
                throw new ProtocolValidationException("ERR_INVALID_SELECTION_BOUNDS", $"{mode} requires non-degenerate window bounds where min_pt < max_pt in X and Y.");
            }
        }
        if (mode is "window_polygon" or "crossing_polygon")
        {
            bool isFence = f.IsFence == true && mode == "crossing_polygon";
            int minVerts = isFence ? 2 : 3;
            if (f.PolygonVertices is null || f.PolygonVertices.Count < minVerts)
            {
                throw new ProtocolValidationException("ERR_INVALID_SELECTION_BOUNDS", $"{mode} requires at least {minVerts} polygon_vertices.");
            }
        }
        if (f.TextRegex is not null)
        {
            try { _ = new Regex(f.TextRegex); }
            catch (ArgumentException ex)
            {
                throw new ProtocolValidationException("ERR_INVALID_REGEX", $"Invalid text_regex '{f.TextRegex}': {ex.Message}");
            }
        }
        if (f.Space is not null && f.Space is not ("Model" or "PaperSpace" or "AllLayouts"))
        {
            throw new ProtocolValidationException("ERR_INVALID_SPACE", "space must be 'Model', 'PaperSpace', or 'AllLayouts'.");
        }
    }

    public static void ValidateCadX3Op(AutoCadEditOpDto op)
    {
        switch (op.Op)
        {
            case "modify_where":
                if (op.WhereFilter is null)
                    throw new ProtocolValidationException("ERR_MISSING_FILTER", "modify_where requires where_filter.");
                op.WhereFilter.Validate();
                if (op.SetAction is null)
                    throw new ProtocolValidationException("ERR_MISSING_ACTION", "modify_where requires set_action.");
                op.SetAction.Validate();
                if (op.ExpectedMatchCount is < 0)
                    throw new ProtocolValidationException("ERR_INVALID_COUNT", "expected_match_count cannot be negative.");
                break;

            case "create_wipeout":
            {
                int count = op.BoundaryVertices?.Count ?? op.Points?.Count ?? op.Vertices?.Count ?? 0;
                if (count < 3)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_wipeout requires at least 3 boundary vertices.");
                if (string.IsNullOrWhiteSpace(op.Layer))
                    throw new ProtocolValidationException("ERR_MISSING_LAYER", "create_wipeout requires layer.");
                break;
            }

            case "create_revision_cloud":
            {
                int count = op.BoundaryVertices?.Count ?? op.Points?.Count ?? op.Vertices?.Count ?? 0;
                if (count < 3)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_revision_cloud requires at least 3 boundary vertices.");
                if (!op.ArcChordLength.HasValue || !double.IsFinite(op.ArcChordLength.Value) || op.ArcChordLength.Value <= 0.0)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_revision_cloud requires arc_chord_length > 0.");
                if (string.IsNullOrWhiteSpace(op.Layer))
                    throw new ProtocolValidationException("ERR_MISSING_LAYER", "create_revision_cloud requires layer.");
                break;
            }

            case "text_replace_and_normalize":
                if (op.FindPattern is not null && op.IsRegex == true)
                {
                    try { _ = new Regex(op.FindPattern); }
                    catch (ArgumentException ex)
                    {
                        throw new ProtocolValidationException("ERR_INVALID_REGEX", $"Invalid find_pattern regex: {ex.Message}");
                    }
                }
                if (string.IsNullOrEmpty(op.FindPattern) && op.StripMtextInlineFormatting != true && op.TrimWhitespace != true)
                    throw new ProtocolValidationException("ERR_INVALID_TEXT_OP", "text_replace_and_normalize requires find_pattern, strip_mtext_inline_formatting=true, or trim_whitespace=true.");
                break;

            case "text_edit_and_mask":
                if (op.Handles is not { Count: >= 1 })
                    throw new ProtocolValidationException("ERR_MISSING_HANDLE", "text_edit_and_mask requires at least one handle.");
                if (op.Width.HasValue && (!double.IsFinite(op.Width.Value) || op.Width.Value < 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "text_edit_and_mask width must be >= 0.");
                if (op.BackgroundScaleFactor.HasValue && (!double.IsFinite(op.BackgroundScaleFactor.Value) || op.BackgroundScaleFactor.Value < 1.0 || op.BackgroundScaleFactor.Value > 5.0))
                    throw new ProtocolValidationException("ERR_INVALID_SCALE", "background_scale_factor must be in [1.0, 5.0].");
                break;

            case "create_dimension_extended":
                if (string.IsNullOrWhiteSpace(op.DimensionSubtype) || !AllowedExtendedDimensionSubtypes.Contains(op.DimensionSubtype!))
                    throw new ProtocolValidationException("ERR_UNSUPPORTED_DIMENSION_SUBTYPE", $"create_dimension_extended requires dimension_subtype in {{angular_3point, angular_2line, ordinate_x, ordinate_y, arc_length}}.");
                if (op.Point1 is null || op.ArcLinePoint is null)
                    throw new ProtocolValidationException("ERR_INVALID_DIMENSION_GEOMETRY", "create_dimension_extended requires point_1 and arc_line_point.");
                if (string.Equals(op.DimensionSubtype, "angular_3point", StringComparison.OrdinalIgnoreCase) && (op.VertexOrOrigin is null || op.Point2 is null))
                    throw new ProtocolValidationException("ERR_INVALID_DIMENSION_GEOMETRY", "angular_3point requires vertex_or_origin, point_1, and point_2.");
                if (string.Equals(op.DimensionSubtype, "angular_2line", StringComparison.OrdinalIgnoreCase) && (op.Point2 is null || op.Line2Start is null || op.Line2End is null))
                    throw new ProtocolValidationException("ERR_INVALID_DIMENSION_GEOMETRY", "angular_2line requires point_1, point_2, line_2_start, and line_2_end.");
                if (string.Equals(op.DimensionSubtype, "arc_length", StringComparison.OrdinalIgnoreCase) && (op.VertexOrOrigin is null || op.Point2 is null))
                    throw new ProtocolValidationException("ERR_INVALID_DIMENSION_GEOMETRY", "arc_length requires vertex_or_origin (arc center), point_1, and point_2.");
                if (string.IsNullOrWhiteSpace(op.Layer))
                    throw new ProtocolValidationException("ERR_MISSING_LAYER", "create_dimension_extended requires layer.");
                break;

            case "create_dimension_chain_or_baseline":
                if (string.IsNullOrWhiteSpace(op.DimChainMode) || !AllowedDimChainModes.Contains(op.DimChainMode!))
                    throw new ProtocolValidationException("ERR_INVALID_DIMENSION_MODE", "dim_chain_mode must be 'chain', 'baseline', 'chain_with_overall', or 'polyline_exterior_auto'.");
                if (op.DimChainMode == "polyline_exterior_auto")
                {
                    if (string.IsNullOrWhiteSpace(op.TargetPolylineHandle))
                        throw new ProtocolValidationException("ERR_MISSING_HANDLE", "polyline_exterior_auto requires target_polyline_handle.");
                }
                else if (op.Points is not { Count: >= 2 })
                {
                    throw new ProtocolValidationException("ERR_INVALID_DIMENSION_GEOMETRY", $"{op.DimChainMode} requires at least 2 points.");
                }
                if (!op.OffsetDirectionAngleDeg.HasValue || !double.IsFinite(op.OffsetDirectionAngleDeg.Value)
                    || !op.FirstLineOffset.HasValue || !double.IsFinite(op.FirstLineOffset.Value)
                    || !op.StackSpacing.HasValue || !double.IsFinite(op.StackSpacing.Value) || op.StackSpacing.Value <= 0.0)
                    throw new ProtocolValidationException("ERR_INVALID_DIMENSION_GEOMETRY", "create_dimension_chain_or_baseline requires finite offset_direction_angle_deg, first_line_offset, and stack_spacing > 0.");
                if (string.IsNullOrWhiteSpace(op.Layer))
                    throw new ProtocolValidationException("ERR_MISSING_LAYER", "create_dimension_chain_or_baseline requires layer.");
                break;

            case "create_leader_or_mleader":
                if (op.SubKind is not ("leader" or "mleader"))
                    throw new ProtocolValidationException("ERR_INVALID_LEADER", "create_leader_or_mleader requires sub_kind='leader' or 'mleader'.");
                if (op.ArrowPoints is not { Count: >= 1 } || op.LandingPoint is null)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_leader_or_mleader requires non-empty arrow_points and landing_point.");
                if (op.DoglegLength.HasValue && (!double.IsFinite(op.DoglegLength.Value) || op.DoglegLength.Value < 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "dogleg_length must be >= 0.");
                if (string.IsNullOrWhiteSpace(op.Layer))
                    throw new ProtocolValidationException("ERR_MISSING_LAYER", "create_leader_or_mleader requires layer.");
                break;

            case "edit_mleader":
                if (string.IsNullOrWhiteSpace(op.Handle))
                    throw new ProtocolValidationException("ERR_MISSING_HANDLE", "edit_mleader requires handle.");
                break;

            case "create_table":
                if (op.InsertionPoint is null)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "create_table requires insertion_point.");
                if (op.Headers is not { Count: >= 1 } || op.ColumnWidths is null || op.ColumnWidths.Count != op.Headers.Count || op.ColumnWidths.Any(w => !double.IsFinite(w) || w <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_TABLE", "create_table requires non-empty headers and matching positive column_widths.");
                if (op.TableRows is null)
                    throw new ProtocolValidationException("ERR_INVALID_TABLE", "create_table requires table_rows.");
                if (!op.RowHeight.HasValue || !double.IsFinite(op.RowHeight.Value) || op.RowHeight.Value <= 0.0
                    || !op.TextHeight.HasValue || !double.IsFinite(op.TextHeight.Value) || op.TextHeight.Value <= 0.0)
                    throw new ProtocolValidationException("ERR_INVALID_TABLE", "create_table requires row_height > 0 and text_height > 0.");
                if (op.MergedRanges is not null) foreach (var m in op.MergedRanges) m.Validate();
                if (string.IsNullOrWhiteSpace(op.Layer))
                    throw new ProtocolValidationException("ERR_MISSING_LAYER", "create_table requires layer.");
                break;

            case "edit_table_cells":
                if (string.IsNullOrWhiteSpace(op.Handle))
                    throw new ProtocolValidationException("ERR_MISSING_HANDLE", "edit_table_cells requires handle.");
                if (op.CellPatches is not null) foreach (var cp in op.CellPatches) cp.Validate();
                if (op.MergedRanges is not null) foreach (var m in op.MergedRanges) m.Validate();
                if (op.InsertRowsHeight.HasValue && (!double.IsFinite(op.InsertRowsHeight.Value) || op.InsertRowsHeight.Value <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_TABLE", "insert_rows_height must be > 0.");
                break;

            case "create_hatch":
                if (op.OuterBoundaryHandles is not { Count: >= 1 } || string.IsNullOrWhiteSpace(op.PatternName))
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "create_hatch requires outer_boundary_handles and pattern_name.");
                if (op.PatternScale.HasValue && (!double.IsFinite(op.PatternScale.Value) || op.PatternScale.Value <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "pattern_scale must be finite and > 0.");
                if (op.PatternAngleDeg.HasValue && !double.IsFinite(op.PatternAngleDeg.Value))
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "pattern_angle_deg must be finite.");
                if (op.HatchStyle is not null && !AllowedHatchStyles.Contains(op.HatchStyle))
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "hatch_style must be Normal, Outer, or Ignore.");
                if (string.IsNullOrWhiteSpace(op.Layer))
                    throw new ProtocolValidationException("ERR_MISSING_LAYER", "create_hatch requires layer.");
                break;

            case "edit_hatch":
                if (op.Handles is not { Count: >= 1 })
                    throw new ProtocolValidationException("ERR_MISSING_HANDLE", "edit_hatch requires at least one handle.");
                if (op.PatternScale.HasValue && (!double.IsFinite(op.PatternScale.Value) || op.PatternScale.Value <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "pattern_scale must be finite and > 0.");
                if (op.PatternAngleDeg.HasValue && !double.IsFinite(op.PatternAngleDeg.Value))
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "pattern_angle_deg must be finite.");
                if (op.HatchStyle is not null && !AllowedHatchStyles.Contains(op.HatchStyle))
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "hatch_style must be Normal, Outer, or Ignore.");
                break;

            case "hatch_boundary_reconstruct_or_edit":
                if (string.IsNullOrWhiteSpace(op.Handle) || string.IsNullOrWhiteSpace(op.SubAction) || !AllowedHatchBoundaryActions.Contains(op.SubAction!))
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "hatch_boundary_reconstruct_or_edit requires handle and valid sub_action.");
                if (op.SubAction == "add_island_loops" && op.InnerIslandHandles is not { Count: >= 1 })
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "add_island_loops requires non-empty inner_island_handles.");
                if (op.SubAction == "remove_loop_at_index" && op.LoopIndex is not >= 0)
                    throw new ProtocolValidationException("ERR_INVALID_HATCH", "remove_loop_at_index requires loop_index >= 0.");
                break;

            case "boundary_trace":
                if (op.SeedPoints is not { Count: >= 1 })
                    throw new ProtocolValidationException("ERR_INVALID_BOUNDARY", "boundary_trace requires at least 1 seed_point.");
                if (string.IsNullOrWhiteSpace(op.TargetLayer) && string.IsNullOrWhiteSpace(op.Layer))
                    throw new ProtocolValidationException("ERR_MISSING_LAYER", "boundary_trace requires target_layer or layer.");
                break;

            case "manage_draw_order_and_frames":
                if (string.IsNullOrWhiteSpace(op.SubAction) || !AllowedDrawOrderActions.Contains(op.SubAction!))
                    throw new ProtocolValidationException("ERR_INVALID_DRAW_ORDER", "manage_draw_order_and_frames requires valid sub_action.");
                if (op.SubAction is "move_above" or "move_below" && string.IsNullOrWhiteSpace(op.ReferenceHandle))
                    throw new ProtocolValidationException("ERR_MISSING_HANDLE", $"{op.SubAction} requires reference_handle.");
                if (op.SubAction == "set_wipeout_frame" && op.WipeoutFrameMode is not (0 or 1 or 2))
                    throw new ProtocolValidationException("ERR_INVALID_WIPEOUT_FRAME", "set_wipeout_frame requires wipeout_frame_mode in {0, 1, 2}.");
                break;
        }
    }
}
