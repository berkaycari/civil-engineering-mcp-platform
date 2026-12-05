using System.Text.Json;
using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

public static class CadX2ValidationHelper
{
    public static readonly IReadOnlyDictionary<string, (string ExpectedType, double? Min, double? Max, string Description)> AllowedDraftingSysVars =
        new Dictionary<string, (string, double?, double?, string)>(StringComparer.OrdinalIgnoreCase)
        {
            ["LTSCALE"] = ("double", 1e-6, 1e6, "Global linetype scale factor"),
            ["CELTSCALE"] = ("double", 1e-6, 1e6, "Current entity linetype scale factor"),
            ["PSLTSCALE"] = ("int", 0, 1, "Paper space linetype scaling (0 or 1)"),
            ["MSLTSCALE"] = ("int", 0, 1, "Model space annotative linetype scaling (0 or 1)"),
            ["DIMSCALE"] = ("double", 0.0, 1e6, "Overall dimension scale factor"),
            ["ANNOALLVISIBLE"] = ("int", 0, 1, "Display all annotative scales (0 or 1)"),
            ["CANNOSCALE"] = ("string", null, null, "Current annotation scale name"),
            ["TEXTSIZE"] = ("double", 1e-6, 1e6, "Default text height for new DBText"),
            ["MIRRTEXT"] = ("int", 0, 1, "Mirror text direction flag (0=keep readable, 1=mirror)"),
            ["PDMODE"] = ("int", 0, 100, "Point display mode"),
            ["PDSIZE"] = ("double", -1e6, 1e6, "Point display size"),
            ["FILLMODE"] = ("int", 0, 1, "Solid/hatch/wide-polyline fill display mode (0 or 1)"),
            ["LWDISPLAY"] = ("int", 0, 1, "Lineweight display toggle (0 or 1)"),
            ["PLINEWID"] = ("double", 0.0, 1e6, "Default polyline width"),
            ["ORTHOMODE"] = ("int", 0, 1, "Ortho cursor constraint toggle (0 or 1)"),
            ["OSMODE"] = ("int", 0, 32767, "Running object snap bitmask")
        };

    public static readonly HashSet<string> AllowedInsunitsNames = new(StringComparer.OrdinalIgnoreCase)
    {
        "Unitless", "Inches", "Feet", "Miles", "Millimeters", "Centimeters", "Meters", "Kilometers"
    };

    private static readonly char[] ForbiddenSymbolChars = ['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', ',', '='];

    public static void ValidateSymbolName(string? name, string fieldName)
    {
        if (string.IsNullOrWhiteSpace(name))
        {
            throw new ProtocolValidationException("ERR_INVALID_SYMBOL_NAME", $"{fieldName} cannot be empty.");
        }
        if (name.Length > 255 || name.IndexOfAny(ForbiddenSymbolChars) >= 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_SYMBOL_NAME", $"Symbol name '{name}' contains forbidden AutoCAD symbol characters.");
        }
    }

    public static void ValidateFiniteArray(double[]? arr, string fieldName, int minLen = 2)
    {
        if (arr is null) return;
        if (arr.Length < minLen || arr.Length > 3 || arr.Any(v => !double.IsFinite(v)))
        {
            throw new ProtocolValidationException("ERR_INVALID_COORDINATE", $"Field '{fieldName}' must have {minLen}..3 finite coordinates.");
        }
    }

    public static void ValidateDocumentLifecycleCadX2(AutoCadDocumentLifecycleRequest req)
    {
        if (req.CustomPropertiesUpsert is not null)
        {
            foreach (var kv in req.CustomPropertiesUpsert)
            {
                if (string.IsNullOrWhiteSpace(kv.Key) || kv.Key.Length > 255 || kv.Value.Length > 1024)
                {
                    throw new ProtocolValidationException("ERR_INVALID_SUMMARY_PROPERTY", "Custom summary property keys (1..=255) and values (<=1024) must be valid bounded strings.");
                }
            }
        }
        if (req.Insunits is not null && !AllowedInsunitsNames.Contains(req.Insunits))
        {
            throw new ProtocolValidationException("ERR_INVALID_UNITS", $"Unsupported insunits '{req.Insunits}'.");
        }
        if (req.MeasurementSystem is not null && req.MeasurementSystem is not ("Metric" or "Imperial"))
        {
            throw new ProtocolValidationException("ERR_INVALID_UNITS", "measurement_system must be 'Metric' or 'Imperial'.");
        }
        if (req.LinearDisplayFormat is < 1 or > 5)
        {
            throw new ProtocolValidationException("ERR_INVALID_UNITS", "linear_display_format must be in 1..=5.");
        }
        if (req.LinearPrecision is < 0 or > 8)
        {
            throw new ProtocolValidationException("ERR_INVALID_UNITS", "linear_precision must be in 0..=8.");
        }
        if (req.AngularDisplayFormat is < 0 or > 4)
        {
            throw new ProtocolValidationException("ERR_INVALID_UNITS", "angular_display_format must be in 0..=4.");
        }
        if (req.AngularPrecision is < 0 or > 8)
        {
            throw new ProtocolValidationException("ERR_INVALID_UNITS", "angular_precision must be in 0..=8.");
        }
        ValidateFiniteArray(req.LimitsMin, "limits_min");
        ValidateFiniteArray(req.LimitsMax, "limits_max");
        if (req.LimitsMin is not null && req.LimitsMax is not null
            && (req.LimitsMin[0] >= req.LimitsMax[0] || req.LimitsMin[1] >= req.LimitsMax[1]))
        {
            throw new ProtocolValidationException("ERR_INVALID_LIMITS", "limits_min must be strictly less than limits_max in X and Y.");
        }
        if (req.OutlierIqrMultiplier.HasValue && (!double.IsFinite(req.OutlierIqrMultiplier.Value) || req.OutlierIqrMultiplier.Value <= 0.0))
        {
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "outlier_iqr_multiplier must be finite and > 0.");
        }
        if (req.VariableNames is not null)
        {
            foreach (string v in req.VariableNames)
            {
                if (!AllowedDraftingSysVars.ContainsKey(v))
                {
                    throw new ProtocolValidationException("ERR_FORBIDDEN_SYSVAR", $"System variable '{v}' is not in the CEMP safe drafting whitelist.");
                }
            }
        }
        if (req.SysvarUpdates is not null)
        {
            foreach (var kv in req.SysvarUpdates)
            {
                if (!AllowedDraftingSysVars.TryGetValue(kv.Key, out var spec))
                {
                    throw new ProtocolValidationException("ERR_FORBIDDEN_SYSVAR", $"System variable '{kv.Key}' is forbidden or non-whitelisted.");
                }
                if (spec.ExpectedType == "string")
                {
                    if (kv.Value.ValueKind != JsonValueKind.String || string.IsNullOrWhiteSpace(kv.Value.GetString()))
                    {
                        throw new ProtocolValidationException("ERR_INVALID_SYSVAR_VALUE", $"SysVar '{kv.Key}' requires a non-empty string value.");
                    }
                }
                else
                {
                    if (kv.Value.ValueKind != JsonValueKind.Number || !kv.Value.TryGetDouble(out double num) || !double.IsFinite(num))
                    {
                        throw new ProtocolValidationException("ERR_INVALID_SYSVAR_VALUE", $"SysVar '{kv.Key}' requires a finite numeric value.");
                    }
                    if (spec.ExpectedType == "int" && Math.Abs(num - Math.Round(num)) > 1e-9)
                    {
                        throw new ProtocolValidationException("ERR_INVALID_SYSVAR_VALUE", $"SysVar '{kv.Key}' requires an integer value.");
                    }
                    if (spec.Min.HasValue && num < spec.Min.Value || spec.Max.HasValue && num > spec.Max.Value)
                    {
                        throw new ProtocolValidationException("ERR_INVALID_SYSVAR_VALUE", $"SysVar '{kv.Key}' value {num} outside allowed range [{spec.Min}, {spec.Max}].");
                    }
                }
            }
        }
        if (req.Action == "sysvars_inspect_and_set"
            && (req.VariableNames is null || req.VariableNames.Count == 0)
            && (req.SysvarUpdates is null || req.SysvarUpdates.Count == 0))
        {
            throw new ProtocolValidationException("ERR_INVALID_SYSVAR_REQUEST", "sysvars_inspect_and_set requires variable_names or sysvar_updates.");
        }
        if (req.Preset is not null && req.Preset is not ("SI_MM_STRUCTURAL" or "SI_M_CIVIL"))
        {
            throw new ProtocolValidationException("ERR_INVALID_PRESET", "preset must be 'SI_MM_STRUCTURAL' or 'SI_M_CIVIL'.");
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadSummaryInfoDto
{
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

    [JsonPropertyName("custom_properties")]
    public Dictionary<string, string> CustomProperties { get; set; } = new(StringComparer.Ordinal);

    [JsonPropertyName("tdcreate_utc")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TdcreateUtc { get; set; }

    [JsonPropertyName("tdupdate_utc")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TdupdateUtc { get; set; }

    [JsonPropertyName("total_editing_time_minutes")]
    public double TotalEditingTimeMinutes { get; set; }

    [JsonPropertyName("dwg_version")]
    public string DwgVersion { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadUnitsConfigDto
{
    [JsonPropertyName("insunits_code")]
    public int InsunitsCode { get; set; }

    [JsonPropertyName("insunits_name")]
    public string InsunitsName { get; set; } = string.Empty;

    [JsonPropertyName("measurement_system")]
    public string MeasurementSystem { get; set; } = "Metric";

    [JsonPropertyName("linear_display_format")]
    public int LinearDisplayFormat { get; set; }

    [JsonPropertyName("linear_precision")]
    public int LinearPrecision { get; set; }

    [JsonPropertyName("angular_display_format")]
    public int AngularDisplayFormat { get; set; }

    [JsonPropertyName("angular_precision")]
    public int AngularPrecision { get; set; }

    [JsonPropertyName("limits_min")]
    public double[] LimitsMin { get; set; } = [0.0, 0.0];

    [JsonPropertyName("limits_max")]
    public double[] LimitsMax { get; set; } = [0.0, 0.0];

    [JsonPropertyName("limcheck")]
    public bool Limcheck { get; set; }

    [JsonPropertyName("existing_entity_count")]
    public int ExistingEntityCount { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadSysVarValueDto
{
    [JsonPropertyName("value")]
    public JsonElement Value { get; set; }

    [JsonPropertyName("expected_type")]
    public string ExpectedType { get; set; } = string.Empty;

    [JsonPropertyName("min_value")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MinValue { get; set; }

    [JsonPropertyName("max_value")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MaxValue { get; set; }

    [JsonPropertyName("description")]
    public string Description { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBbox2Dto
{
    [JsonPropertyName("min_x")]
    public double MinX { get; set; }

    [JsonPropertyName("min_y")]
    public double MinY { get; set; }

    [JsonPropertyName("max_x")]
    public double MaxX { get; set; }

    [JsonPropertyName("max_y")]
    public double MaxY { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadOutlierEntityDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = string.Empty;

    [JsonPropertyName("distance_from_core")]
    public double DistanceFromCore { get; set; }

    [JsonPropertyName("bbox")]
    public AutoCadBbox2Dto Bbox { get; set; } = new();
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadExtentsReportDto
{
    [JsonPropertyName("evaluated_entities")]
    public int EvaluatedEntities { get; set; }

    [JsonPropertyName("total_extents")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadBbox2Dto? TotalExtents { get; set; }

    [JsonPropertyName("core_cluster_extents")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadBbox2Dto? CoreClusterExtents { get; set; }

    [JsonPropertyName("configured_limits")]
    public AutoCadBbox2Dto ConfiguredLimits { get; set; } = new();

    [JsonPropertyName("outlier_entities")]
    public List<AutoCadOutlierEntityDto> OutlierEntities { get; set; } = [];

    [JsonPropertyName("per_layer_extents")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, AutoCadBbox2Dto>? PerLayerExtents { get; set; }
}

// ============================================================================
// CAD-X2 Layer & Style Governance Contracts (#08-#11, #13-#15)
// ============================================================================

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLinetypeInfoDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("description")]
    public string Description { get; set; } = string.Empty;

    [JsonPropertyName("pattern_length")]
    public double PatternLength { get; set; }

    [JsonPropertyName("num_dashes")]
    public int NumDashes { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadTextStyleInfoDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("font_file")]
    public string FontFile { get; set; } = string.Empty;

    [JsonPropertyName("fixed_height")]
    public double FixedHeight { get; set; }

    [JsonPropertyName("width_factor")]
    public double WidthFactor { get; set; }

    [JsonPropertyName("oblique_angle_deg")]
    public double ObliqueAngleDeg { get; set; }

    [JsonPropertyName("is_active")]
    public bool IsActive { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDimStyleInfoDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("overall_scale")]
    public double OverallScale { get; set; }

    [JsonPropertyName("text_height")]
    public double TextHeight { get; set; }

    [JsonPropertyName("arrow_size")]
    public double ArrowSize { get; set; }

    [JsonPropertyName("linear_scale_factor")]
    public double LinearScaleFactor { get; set; }

    [JsonPropertyName("decimal_places")]
    public int DecimalPlaces { get; set; }

    [JsonPropertyName("text_style_name")]
    public string TextStyleName { get; set; } = string.Empty;

    [JsonPropertyName("is_active")]
    public bool IsActive { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerStateDiffDto
{
    [JsonPropertyName("layer_name")]
    public string LayerName { get; set; } = string.Empty;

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
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerStyleOpDto
{
    [JsonPropertyName("op")]
    public string Op { get; set; } = string.Empty;

    [JsonPropertyName("old_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OldName { get; set; }

    [JsonPropertyName("new_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? NewName { get; set; }

    [JsonPropertyName("source_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? SourceLayers { get; set; }

    [JsonPropertyName("target_layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetLayer { get; set; }

    [JsonPropertyName("delete_merged_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? DeleteMergedLayers { get; set; }

    [JsonPropertyName("skip_locked_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? SkipLockedLayers { get; set; }

    [JsonPropertyName("sub_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SubAction { get; set; }

    [JsonPropertyName("source_layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SourceLayer { get; set; }

    [JsonPropertyName("make_current")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? MakeCurrent { get; set; }

    [JsonPropertyName("state_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StateAction { get; set; }

    [JsonPropertyName("state_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StateName { get; set; }

    [JsonPropertyName("mask_flags")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? MaskFlags { get; set; }

    [JsonPropertyName("linetypes_to_load")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? LinetypesToLoad { get; set; }

    [JsonPropertyName("source_lin_file")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SourceLinFile { get; set; }

    [JsonPropertyName("list_only")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ListOnly { get; set; }

    [JsonPropertyName("style_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StyleAction { get; set; }

    [JsonPropertyName("style_kind")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StyleKind { get; set; }

    [JsonPropertyName("style_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StyleName { get; set; }

    [JsonPropertyName("font_file_or_family")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? FontFileOrFamily { get; set; }

    [JsonPropertyName("fixed_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? FixedHeight { get; set; }

    [JsonPropertyName("width_factor")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? WidthFactor { get; set; }

    [JsonPropertyName("oblique_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ObliqueAngleDeg { get; set; }

    [JsonPropertyName("set_active")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? SetActive { get; set; }

    [JsonPropertyName("text_style_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TextStyleName { get; set; }

    [JsonPropertyName("overall_scale")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? OverallScale { get; set; }

    [JsonPropertyName("text_height")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? TextHeight { get; set; }

    [JsonPropertyName("arrow_size")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ArrowSize { get; set; }

    [JsonPropertyName("linear_scale_factor")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? LinearScaleFactor { get; set; }

    [JsonPropertyName("decimal_places")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? DecimalPlaces { get; set; }

    [JsonPropertyName("arrow_type")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ArrowType { get; set; }

    [JsonPropertyName("recompute_referencing_dimensions")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? RecomputeReferencingDimensions { get; set; }

    public static readonly HashSet<string> AllowedOps = new(StringComparer.Ordinal)
    {
        "layer_rename", "layer_merge", "layer_clone_and_set_current",
        "layer_state_manage", "linetype_load_and_list",
        "textstyle_manage", "dimstyle_and_tablestyle_manage"
    };

    public void Validate()
    {
        if (!AllowedOps.Contains(Op))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_LAYER_STYLE_OP", $"Unsupported layer/style operation '{Op}'.");
        }
        switch (Op)
        {
            case "layer_rename":
                CadX2ValidationHelper.ValidateSymbolName(OldName, "old_name");
                CadX2ValidationHelper.ValidateSymbolName(NewName, "new_name");
                if (OldName!.Equals("0", StringComparison.OrdinalIgnoreCase) || OldName.Equals("DEFPOINTS", StringComparison.OrdinalIgnoreCase))
                {
                    throw new ProtocolValidationException("ERR_PROTECTED_LAYER", $"Layer '{OldName}' cannot be renamed.");
                }
                break;
            case "layer_merge":
                if (SourceLayers is null || SourceLayers.Count == 0)
                    throw new ProtocolValidationException("ERR_INVALID_LAYER", "layer_merge requires non-empty source_layers.");
                CadX2ValidationHelper.ValidateSymbolName(TargetLayer, "target_layer");
                foreach (string s in SourceLayers)
                {
                    CadX2ValidationHelper.ValidateSymbolName(s, "source_layers[]");
                    if (s.Equals("0", StringComparison.OrdinalIgnoreCase) || s.Equals("DEFPOINTS", StringComparison.OrdinalIgnoreCase))
                        throw new ProtocolValidationException("ERR_PROTECTED_LAYER", $"Layer '{s}' cannot be merged.");
                    if (s.Equals(TargetLayer, StringComparison.OrdinalIgnoreCase))
                        throw new ProtocolValidationException("ERR_INVALID_LAYER", "source_layers cannot contain target_layer.");
                }
                break;
            case "layer_clone_and_set_current":
                if (SubAction is not ("clone_layer" or "set_current" or "delete_empty"))
                    throw new ProtocolValidationException("ERR_INVALID_LAYER", "sub_action must be 'clone_layer', 'set_current', or 'delete_empty'.");
                CadX2ValidationHelper.ValidateSymbolName(TargetLayer, "target_layer");
                if (SubAction == "clone_layer")
                    CadX2ValidationHelper.ValidateSymbolName(SourceLayer, "source_layer");
                if (SubAction == "delete_empty" && (TargetLayer!.Equals("0", StringComparison.OrdinalIgnoreCase) || TargetLayer.Equals("DEFPOINTS", StringComparison.OrdinalIgnoreCase)))
                    throw new ProtocolValidationException("ERR_PROTECTED_LAYER", $"Layer '{TargetLayer}' cannot be deleted.");
                break;
            case "layer_state_manage":
                if (StateAction is not ("list" or "save" or "restore" or "delete"))
                    throw new ProtocolValidationException("ERR_INVALID_LAYER_STATE", "state_action must be 'list', 'save', 'restore', or 'delete'.");
                if (StateAction != "list")
                    CadX2ValidationHelper.ValidateSymbolName(StateName, "state_name");
                break;
            case "linetype_load_and_list":
                if (ListOnly != true && (LinetypesToLoad is null || LinetypesToLoad.Count == 0))
                    throw new ProtocolValidationException("ERR_INVALID_LINETYPE", "linetype_load_and_list requires linetypes_to_load or list_only=true.");
                break;
            case "textstyle_manage":
                if (StyleAction is not ("list" or "create_or_update" or "set_current"))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "style_action must be 'list', 'create_or_update', or 'set_current'.");
                if (StyleAction != "list")
                    CadX2ValidationHelper.ValidateSymbolName(StyleName, "style_name");
                if (FixedHeight.HasValue && (!double.IsFinite(FixedHeight.Value) || FixedHeight.Value < 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "fixed_height must be finite and >= 0.");
                if (WidthFactor.HasValue && (!double.IsFinite(WidthFactor.Value) || WidthFactor.Value < 0.1 || WidthFactor.Value > 10.0))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "width_factor must be finite and in 0.1..=10.0.");
                if (ObliqueAngleDeg.HasValue && !double.IsFinite(ObliqueAngleDeg.Value))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "oblique_angle_deg must be finite.");
                break;
            case "dimstyle_and_tablestyle_manage":
                if (StyleKind is not ("dimstyle" or "mleaderstyle" or "tablestyle"))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "style_kind must be 'dimstyle', 'mleaderstyle', or 'tablestyle'.");
                if (StyleAction is not ("list" or "create_or_update" or "set_current"))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "style_action must be 'list', 'create_or_update', or 'set_current'.");
                if (StyleAction != "list")
                    CadX2ValidationHelper.ValidateSymbolName(StyleName, "style_name");
                if (OverallScale.HasValue && (!double.IsFinite(OverallScale.Value) || OverallScale.Value <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "overall_scale must be finite and > 0.");
                if (TextHeight.HasValue && (!double.IsFinite(TextHeight.Value) || TextHeight.Value <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "text_height must be finite and > 0.");
                if (ArrowSize.HasValue && (!double.IsFinite(ArrowSize.Value) || ArrowSize.Value < 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "arrow_size must be finite and >= 0.");
                if (LinearScaleFactor.HasValue && (!double.IsFinite(LinearScaleFactor.Value) || LinearScaleFactor.Value <= 0.0))
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "linear_scale_factor must be finite and > 0.");
                if (DecimalPlaces is < 0 or > 8)
                    throw new ProtocolValidationException("ERR_INVALID_STYLE", "decimal_places must be in 0..=8.");
                break;
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerStylePreviewRequest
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

    [JsonPropertyName("operations")]
    public List<AutoCadLayerStyleOpDto> Operations { get; set; } = [];

    public void Validate()
    {
        if (Operations.Count == 0 || Operations.Count > 100)
            throw new ProtocolValidationException("ERR_INVALID_BATCH_SIZE", "Layer/style operations must be in 1..=100.");
        foreach (var op in Operations) op.Validate();
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerStylePreviewResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("plan_sha256")]
    public string PlanSha256 { get; set; } = string.Empty;

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("token_expires_utc")]
    public string TokenExpiresUtc { get; set; } = string.Empty;

    [JsonPropertyName("planned_operations")]
    public int PlannedOperations { get; set; }

    [JsonPropertyName("diff_summary")]
    public string DiffSummary { get; set; } = string.Empty;

    [JsonPropertyName("preview_details")]
    public List<string> PreviewDetails { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerStyleApplyRequest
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

    [JsonPropertyName("expected_drawing_state_digest")]
    public string ExpectedDrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("approved")]
    public bool Approved { get; set; }

    [JsonPropertyName("approval_reference")]
    public string ApprovalReference { get; set; } = string.Empty;

    [JsonPropertyName("operations")]
    public List<AutoCadLayerStyleOpDto> Operations { get; set; } = [];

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
        if (Operations.Count == 0 || Operations.Count > 100)
            throw new ProtocolValidationException("ERR_INVALID_BATCH_SIZE", "Layer/style operations must be in 1..=100.");
        foreach (var op in Operations) op.Validate();
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerStyleApplyResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("transaction_state")]
    public string TransactionState { get; set; } = "committed";

    [JsonPropertyName("readback_verified")]
    public bool ReadbackVerified { get; set; }

    [JsonPropertyName("active_clayer")]
    public string ActiveClayer { get; set; } = "0";

    [JsonPropertyName("active_textstyle")]
    public string ActiveTextstyle { get; set; } = "Standard";

    [JsonPropertyName("active_dimstyle")]
    public string ActiveDimstyle { get; set; } = "Standard";

    [JsonPropertyName("loaded_linetypes")]
    public List<string> LoadedLinetypes { get; set; } = [];

    [JsonPropertyName("all_linetypes")]
    public List<AutoCadLinetypeInfoDto> AllLinetypes { get; set; } = [];

    [JsonPropertyName("textstyles")]
    public List<AutoCadTextStyleInfoDto> Textstyles { get; set; } = [];

    [JsonPropertyName("dimstyles")]
    public List<AutoCadDimStyleInfoDto> Dimstyles { get; set; } = [];

    [JsonPropertyName("mleaderstyles")]
    public List<string> Mleaderstyles { get; set; } = [];

    [JsonPropertyName("tablestyles")]
    public List<string> Tablestyles { get; set; } = [];

    [JsonPropertyName("saved_layer_states")]
    public List<string> SavedLayerStates { get; set; } = [];

    [JsonPropertyName("deleted_layers")]
    public List<string> DeletedLayers { get; set; } = [];

    [JsonPropertyName("recomputed_dimension_count")]
    public int RecomputedDimensionCount { get; set; }

    [JsonPropertyName("affected_count")]
    public int AffectedCount { get; set; }

    [JsonPropertyName("results")]
    public List<string> Results { get; set; } = [];

    [JsonPropertyName("updated_drawing_state_digest")]
    public string UpdatedDrawingStateDigest { get; set; } = string.Empty;
}

// ============================================================================
// CAD-X2 Block, Attribute & XREF Governance Contracts (#41-#43, #45-#47)
// ============================================================================

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAttdefSpecDto
{
    [JsonPropertyName("tag")]
    public string Tag { get; set; } = string.Empty;

    [JsonPropertyName("prompt")]
    public string Prompt { get; set; } = string.Empty;

    [JsonPropertyName("default_value")]
    public string DefaultValue { get; set; } = string.Empty;

    [JsonPropertyName("position")]
    public double[] Position { get; set; } = [0.0, 0.0, 0.0];

    [JsonPropertyName("height")]
    public double Height { get; set; } = 0.25;

    [JsonPropertyName("is_constant")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsConstant { get; set; }

    [JsonPropertyName("is_preset")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsPreset { get; set; }

    [JsonPropertyName("layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Layer { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBlockAttributeUpdateDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("attributes")]
    public Dictionary<string, string> Attributes { get; set; } = new(StringComparer.OrdinalIgnoreCase);
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class DynamicBlockPropertyUpdateDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("property_name")]
    public string PropertyName { get; set; } = string.Empty;

    [JsonPropertyName("value")]
    public JsonElement Value { get; set; }

    [JsonPropertyName("expected_unit_type")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ExpectedUnitType { get; set; }

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(Handle))
            throw new ProtocolValidationException("ERR_INVALID_HANDLE", "dynamic_property_updates[].handle is required.");
        if (string.IsNullOrWhiteSpace(PropertyName))
            throw new ProtocolValidationException("ERR_INVALID_PROPERTY_NAME", "dynamic_property_updates[].property_name is required.");
        if (Value.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null)
            throw new ProtocolValidationException("ERR_MISSING_PROPERTY_VALUE", $"dynamic_property_updates['{PropertyName}'].value is required.");
        if (Value.ValueKind == JsonValueKind.Number && (!Value.TryGetDouble(out double d) || !double.IsFinite(d)))
            throw new ProtocolValidationException("ERR_NON_FINITE_PROPERTY_VALUE", $"dynamic_property_updates['{PropertyName}'].value must be finite.");
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBlockXrefOpDto
{
    [JsonPropertyName("op")]
    public string Op { get; set; } = string.Empty;

    [JsonPropertyName("block_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? BlockName { get; set; }

    [JsonPropertyName("base_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? BasePoint { get; set; }

    [JsonPropertyName("source_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? SourceHandles { get; set; }

    [JsonPropertyName("inline_entities")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadEditOpDto>? InlineEntities { get; set; }

    [JsonPropertyName("attribute_definitions")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadAttdefSpecDto>? AttributeDefinitions { get; set; }

    [JsonPropertyName("source_entity_disposition")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SourceEntityDisposition { get; set; }

    [JsonPropertyName("overwrite_existing")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? OverwriteExisting { get; set; }

    [JsonPropertyName("sub_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SubAction { get; set; }

    [JsonPropertyName("old_block_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OldBlockName { get; set; }

    [JsonPropertyName("new_block_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? NewBlockName { get; set; }

    [JsonPropertyName("target_insert_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? TargetInsertHandles { get; set; }

    [JsonPropertyName("purge_old_block_if_unreferenced")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? PurgeOldBlockIfUnreferenced { get; set; }

    [JsonPropertyName("updates")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadBlockAttributeUpdateDto>? Updates { get; set; }

    [JsonPropertyName("attsync_block_names")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? AttsyncBlockNames { get; set; }

    [JsonPropertyName("fail_on_missing_tag")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? FailOnMissingTag { get; set; }

    [JsonPropertyName("target_file_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetFilePath { get; set; }

    [JsonPropertyName("overwrite")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Overwrite { get; set; }

    [JsonPropertyName("xref_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? XrefName { get; set; }

    [JsonPropertyName("xref_file_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? XrefFilePath { get; set; }

    [JsonPropertyName("insertion_point")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? InsertionPoint { get; set; }

    [JsonPropertyName("scale")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Scale { get; set; }

    [JsonPropertyName("rotation_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? RotationDeg { get; set; }

    [JsonPropertyName("layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Layer { get; set; }

    [JsonPropertyName("store_relative_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? StoreRelativePath { get; set; }

    [JsonPropertyName("xref_names")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? XrefNames { get; set; }

    [JsonPropertyName("new_paths")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public Dictionary<string, string>? NewPaths { get; set; }

    [JsonPropertyName("dynamic_property_updates")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<DynamicBlockPropertyUpdateDto>? DynamicPropertyUpdates { get; set; }

    public static readonly HashSet<string> AllowedOps = new(StringComparer.Ordinal)
    {
        "block_define", "block_rename_or_replace", "block_attribute_edit_or_sync",
        "set_dynamic_block_property",
        "wblock_export", "xref_attach_or_detach", "xref_reload_unload_repath"
    };

    public void Validate()
    {
        if (!AllowedOps.Contains(Op))
            throw new ProtocolValidationException("ERR_UNSUPPORTED_BLOCK_XREF_OP", $"Unsupported block/xref operation '{Op}'.");
        CadX2ValidationHelper.ValidateFiniteArray(BasePoint, "base_point");
        CadX2ValidationHelper.ValidateFiniteArray(InsertionPoint, "insertion_point");
        CadX2ValidationHelper.ValidateFiniteArray(Scale, "scale");
        switch (Op)
        {
            case "block_define":
                CadX2ValidationHelper.ValidateSymbolName(BlockName, "block_name");
                if ((SourceHandles is null || SourceHandles.Count == 0)
                    && (InlineEntities is null || InlineEntities.Count == 0)
                    && (AttributeDefinitions is null || AttributeDefinitions.Count == 0))
                    throw new ProtocolValidationException("ERR_EMPTY_BLOCK_DEFINITION", "block_define requires source_handles, inline_entities, or attribute_definitions.");
                if (InlineEntities is not null) foreach (var ie in InlineEntities) ie.Validate();
                if (AttributeDefinitions is not null)
                {
                    foreach (var ad in AttributeDefinitions)
                    {
                        CadX2ValidationHelper.ValidateSymbolName(ad.Tag, "attribute_definitions[].tag");
                        CadX2ValidationHelper.ValidateFiniteArray(ad.Position, "attribute_definitions[].position");
                        if (!double.IsFinite(ad.Height) || ad.Height <= 0.0)
                            throw new ProtocolValidationException("ERR_INVALID_TEXT_HEIGHT", "attdef height must be finite and > 0.");
                    }
                }
                break;
            case "block_rename_or_replace":
                if (SubAction is not ("rename_definition" or "replace_references"))
                    throw new ProtocolValidationException("ERR_INVALID_BLOCK_OP", "sub_action must be 'rename_definition' or 'replace_references'.");
                CadX2ValidationHelper.ValidateSymbolName(OldBlockName, "old_block_name");
                CadX2ValidationHelper.ValidateSymbolName(NewBlockName, "new_block_name");
                break;
            case "block_attribute_edit_or_sync":
                if ((Updates is null || Updates.Count == 0) && (AttsyncBlockNames is null || AttsyncBlockNames.Count == 0))
                    throw new ProtocolValidationException("ERR_INVALID_BLOCK_OP", "block_attribute_edit_or_sync requires updates or attsync_block_names.");
                break;
            case "set_dynamic_block_property":
                if (DynamicPropertyUpdates is null || DynamicPropertyUpdates.Count == 0)
                    throw new ProtocolValidationException("ERR_INVALID_BLOCK_OP", "set_dynamic_block_property requires non-empty dynamic_property_updates.");
                foreach (var dpu in DynamicPropertyUpdates) dpu.Validate();
                break;
            case "wblock_export":
                if (string.IsNullOrWhiteSpace(TargetFilePath))
                    throw new ProtocolValidationException("ERR_MISSING_FILE_PATH", "wblock_export requires target_file_path.");
                if (string.IsNullOrWhiteSpace(BlockName) && (SourceHandles is null || SourceHandles.Count == 0))
                    throw new ProtocolValidationException("ERR_INVALID_BLOCK_OP", "wblock_export requires block_name or source_handles.");
                break;
            case "xref_attach_or_detach":
                if (SubAction is not ("attach" or "overlay" or "detach"))
                    throw new ProtocolValidationException("ERR_INVALID_XREF_OP", "sub_action must be 'attach', 'overlay', or 'detach'.");
                CadX2ValidationHelper.ValidateSymbolName(XrefName, "xref_name");
                if (SubAction is "attach" or "overlay" && string.IsNullOrWhiteSpace(XrefFilePath))
                    throw new ProtocolValidationException("ERR_MISSING_FILE_PATH", $"{SubAction} requires xref_file_path.");
                break;
            case "xref_reload_unload_repath":
                if (SubAction is not ("reload" or "unload" or "repath_and_reload" or "bind_as_block" or "bind_insert_mode"))
                    throw new ProtocolValidationException("ERR_INVALID_XREF_OP", "Unsupported xref_reload_unload_repath sub_action.");
                if (XrefNames is null || XrefNames.Count == 0)
                    throw new ProtocolValidationException("ERR_INVALID_XREF_OP", "xref_reload_unload_repath requires xref_names.");
                break;
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBlockXrefPreviewRequest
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

    [JsonPropertyName("operations")]
    public List<AutoCadBlockXrefOpDto> Operations { get; set; } = [];

    public void Validate()
    {
        if (Operations.Count == 0 || Operations.Count > 100)
            throw new ProtocolValidationException("ERR_INVALID_BATCH_SIZE", "Block/XREF operations must be in 1..=100.");
        foreach (var op in Operations) op.Validate();
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBlockXrefPreviewResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("plan_sha256")]
    public string PlanSha256 { get; set; } = string.Empty;

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("token_expires_utc")]
    public string TokenExpiresUtc { get; set; } = string.Empty;

    [JsonPropertyName("planned_operations")]
    public int PlannedOperations { get; set; }

    [JsonPropertyName("diff_summary")]
    public string DiffSummary { get; set; } = string.Empty;

    [JsonPropertyName("preview_details")]
    public List<string> PreviewDetails { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBlockXrefApplyRequest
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

    [JsonPropertyName("expected_drawing_state_digest")]
    public string ExpectedDrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("preview_token")]
    public string PreviewToken { get; set; } = string.Empty;

    [JsonPropertyName("approved")]
    public bool Approved { get; set; }

    [JsonPropertyName("approval_reference")]
    public string ApprovalReference { get; set; } = string.Empty;

    [JsonPropertyName("operations")]
    public List<AutoCadBlockXrefOpDto> Operations { get; set; } = [];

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
        if (Operations.Count == 0 || Operations.Count > 100)
            throw new ProtocolValidationException("ERR_INVALID_BATCH_SIZE", "Block/XREF operations must be in 1..=100.");
        foreach (var op in Operations) op.Validate();
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBlockXrefApplyResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("transaction_state")]
    public string TransactionState { get; set; } = "committed";

    [JsonPropertyName("readback_verified")]
    public bool ReadbackVerified { get; set; }

    [JsonPropertyName("defined_blocks")]
    public List<string> DefinedBlocks { get; set; } = [];

    [JsonPropertyName("created_insert_handles")]
    public List<string> CreatedInsertHandles { get; set; } = [];

    [JsonPropertyName("modified_insert_handles")]
    public List<string> ModifiedInsertHandles { get; set; } = [];

    [JsonPropertyName("synced_insert_count")]
    public int SyncedInsertCount { get; set; }

    [JsonPropertyName("updated_tag_count")]
    public int UpdatedTagCount { get; set; }

    [JsonPropertyName("exported_paths")]
    public List<string> ExportedPaths { get; set; } = [];

    [JsonPropertyName("exported_sha256s")]
    public Dictionary<string, string> ExportedSha256s { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    [JsonPropertyName("xrefs")]
    public List<AutoCadXrefInfoDto> Xrefs { get; set; } = [];

    [JsonPropertyName("results")]
    public List<string> Results { get; set; } = [];

    [JsonPropertyName("updated_drawing_state_digest")]
    public string UpdatedDrawingStateDigest { get; set; } = string.Empty;
}

// ============================================================================
// CAD-X2 BOM Extraction (#44) & Layer Usage Audit (#12) DTOs
// ============================================================================

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadExtractedBlockInstanceDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("block_name")]
    public string BlockName { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    [JsonPropertyName("space")]
    public string Space { get; set; } = "Model";

    [JsonPropertyName("insertion_point")]
    public double[] InsertionPoint { get; set; } = [0.0, 0.0, 0.0];

    [JsonPropertyName("scale")]
    public double[] Scale { get; set; } = [1.0, 1.0, 1.0];

    [JsonPropertyName("rotation_deg")]
    public double RotationDeg { get; set; }

    [JsonPropertyName("attributes")]
    public Dictionary<string, string> Attributes { get; set; } = new(StringComparer.OrdinalIgnoreCase);
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadBomGroupRowDto
{
    [JsonPropertyName("block_name")]
    public string BlockName { get; set; } = string.Empty;

    [JsonPropertyName("group_attributes")]
    public Dictionary<string, string> GroupAttributes { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    [JsonPropertyName("count")]
    public int Count { get; set; }

    [JsonPropertyName("sample_handles")]
    public List<string> SampleHandles { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerUsageRecordDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("modelspace_count")]
    public int ModelspaceCount { get; set; }

    [JsonPropertyName("paperspace_count")]
    public int PaperspaceCount { get; set; }

    [JsonPropertyName("block_def_count")]
    public int BlockDefCount { get; set; }

    [JsonPropertyName("referencing_blocks")]
    public List<string> ReferencingBlocks { get; set; } = [];

    [JsonPropertyName("is_purgeable")]
    public bool IsPurgeable { get; set; }

    [JsonPropertyName("is_locked")]
    public bool IsLocked { get; set; }

    [JsonPropertyName("is_frozen")]
    public bool IsFrozen { get; set; }

    [JsonPropertyName("is_off")]
    public bool IsOff { get; set; }

    [JsonPropertyName("is_plotted")]
    public bool IsPlotted { get; set; }
}
