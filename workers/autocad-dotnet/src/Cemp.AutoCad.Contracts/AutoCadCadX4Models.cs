using System.Globalization;
using System.Text;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace Cemp.AutoCad.Contracts;

public static partial class CadX4ValidationHelper
{
    private const double PointsToMm = 25.4 / 72.0;

    public static void ValidateSymbolName(string? value, string fieldName)
    {
        if (string.IsNullOrWhiteSpace(value))
        {
            throw new ProtocolValidationException("ERR_MISSING_SYMBOL", $"{fieldName} cannot be empty.");
        }
        if (value.Contains('\0') || value.IndexOfAny(['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', ',', '=']) >= 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_SYMBOL", $"{fieldName} '{value}' contains illegal AutoCAD symbol characters.");
        }
    }

    public static void ValidateFiniteArray(double[]? pts, int expectedLen, string fieldName)
    {
        if (pts is null || pts.Length != expectedLen)
        {
            throw new ProtocolValidationException("ERR_INVALID_POINT", $"{fieldName} must have length {expectedLen}.");
        }
        foreach (double v in pts)
        {
            if (double.IsNaN(v) || double.IsInfinity(v))
            {
                throw new ProtocolValidationException("ERR_NON_FINITE", $"{fieldName} must contain only finite numbers.");
            }
        }
    }

    public static void ValidateFinitePositive(double? val, string fieldName, bool allowZero = false)
    {
        if (val is null)
        {
            throw new ProtocolValidationException("ERR_MISSING_VALUE", $"{fieldName} is required.");
        }
        if (double.IsNaN(val.Value) || double.IsInfinity(val.Value) || (allowZero ? val.Value < 0.0 : val.Value <= 0.0))
        {
            throw new ProtocolValidationException("ERR_INVALID_NUMBER", $"{fieldName} must be finite and {(allowZero ? ">= 0" : "> 0")}.");
        }
    }

    /// <summary>
    /// Computes Viewport.CustomScale (= paper_mm / drawing_unit) from either an explicit custom_scale
    /// or a standard architectural/engineering ratio such as "1:50" given drawing INSUNITS.
    /// </summary>
    public static (double CustomScale, string Label) ParseScaleRatio(string? standardScaleRatio, double? customScale, int insunitsCode)
    {
        if (customScale is double cs)
        {
            if (double.IsNaN(cs) || double.IsInfinity(cs) || cs <= 0.0)
            {
                throw new ProtocolValidationException("ERR_INVALID_SCALE", $"custom_scale must be finite and > 0, got {cs}.");
            }
            return (cs, string.IsNullOrWhiteSpace(standardScaleRatio) ? "custom" : standardScaleRatio.Trim());
        }

        if (string.IsNullOrWhiteSpace(standardScaleRatio))
        {
            throw new ProtocolValidationException("ERR_MISSING_SCALE", "Provide custom_scale (> 0) or standard_scale_ratio (e.g. '1:50').");
        }

        string trimmed = standardScaleRatio.Trim();
        string[] parts = trimmed.Split(':');
        if (parts.Length != 2
            || !double.TryParse(parts[0].Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out double num)
            || !double.TryParse(parts[1].Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out double den)
            || double.IsNaN(num) || double.IsInfinity(num) || double.IsNaN(den) || double.IsInfinity(den)
            || num <= 0.0 || den <= 0.0)
        {
            throw new ProtocolValidationException("ERR_INVALID_SCALE", $"standard_scale_ratio '{standardScaleRatio}' must have 'N:D' positive numbers.");
        }

        double unitToMm = insunitsCode switch
        {
            1 => 25.4,       // Inches
            2 => 304.8,      // Feet
            3 => 1609344.0,  // Miles
            4 => 1.0,        // Millimeters
            5 => 10.0,       // Centimeters
            6 => 1000.0,     // Meters
            7 => 1000000.0,  // Kilometers
            14 => 100.0,     // Decimeters
            _ => throw new ProtocolValidationException(
                "ERR_UNITLESS_SCALE_AMBIGUOUS",
                $"Cannot compute standard_scale_ratio '{trimmed}' for drawing INSUNITS={insunitsCode}; set explicit drawing units or provide custom_scale.")
        };

        return ((num / den) * unitToMm, trimmed);
    }

    public static double[] ComputeViewportModelFootprint(double paperWidthMm, double paperHeightMm, double[] modelViewCenter, double customScale)
    {
        double halfW = (paperWidthMm / customScale) * 0.5;
        double halfH = (paperHeightMm / customScale) * 0.5;
        return [modelViewCenter[0] - halfW, modelViewCenter[1] - halfH, modelViewCenter[0] + halfW, modelViewCenter[1] + halfH];
    }

    public sealed record PdfInspectionSummary(int PageCount, double? FirstWidthMm, double? FirstHeightMm, List<(double WidthMm, double HeightMm)> PageMediaBoxesMm);

    [GeneratedRegex(@"/MediaBox\s*\[\s*([-+]?[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?)\s+([-+]?[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?)\s+([-+]?[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?)\s+([-+]?[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?)\s*\]", RegexOptions.Compiled)]
    private static partial Regex MediaBoxRegex();

    [GeneratedRegex(@"/Type\s*/Page(?![A-Za-z0-9_])", RegexOptions.Compiled)]
    private static partial Regex PageTypeRegex();

    public static PdfInspectionSummary ParsePdfMediaBoxMm(byte[] pdfBytes)
    {
        if (pdfBytes is null || pdfBytes.Length < 8)
        {
            throw new ProtocolValidationException("ERR_INVALID_PDF", "PDF output is empty or truncated.");
        }
        string header = Encoding.ASCII.GetString(pdfBytes, 0, Math.Min(8, pdfBytes.Length));
        if (!header.StartsWith("%PDF-", StringComparison.Ordinal))
        {
            throw new ProtocolValidationException("ERR_INVALID_PDF", "Output file does not start with %PDF- signature.");
        }

        string text = Encoding.Latin1.GetString(pdfBytes);
        var boxes = new List<(double WidthMm, double HeightMm)>();
        foreach (Match m in MediaBoxRegex().Matches(text))
        {
            if (double.TryParse(m.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double llx)
                && double.TryParse(m.Groups[2].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double lly)
                && double.TryParse(m.Groups[3].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double urx)
                && double.TryParse(m.Groups[4].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double ury))
            {
                double wMm = Math.Round((urx - llx) * PointsToMm, 2);
                double hMm = Math.Round((ury - lly) * PointsToMm, 2);
                if (wMm > 0.0 && hMm > 0.0)
                {
                    boxes.Add((wMm, hMm));
                }
            }
        }

        int pageTypeCount = PageTypeRegex().Matches(text).Count;
        int pageCount = pageTypeCount > 0 ? pageTypeCount : boxes.Count;
        if (boxes.Count == 1 && pageCount > 1)
        {
            var shared = boxes[0];
            while (boxes.Count < pageCount) boxes.Add(shared);
        }

        double? firstW = boxes.Count > 0 ? boxes[0].WidthMm : null;
        double? firstH = boxes.Count > 0 ? boxes[0].HeightMm : null;
        return new PdfInspectionSummary(pageCount, firstW, firstH, boxes);
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadNamedView2dDto
{
    [JsonPropertyName("name")]
    public string Name { get; set; } = string.Empty;

    [JsonPropertyName("center")]
    public double[] Center { get; set; } = [0.0, 0.0];

    [JsonPropertyName("width")]
    public double Width { get; set; }

    [JsonPropertyName("height")]
    public double Height { get; set; }

    [JsonPropertyName("view_direction")]
    public double[] ViewDirection { get; set; } = [0.0, 0.0, 1.0];

    [JsonPropertyName("twist_angle_deg")]
    public double TwistAngleDeg { get; set; }

    [JsonPropertyName("is_paperspace_view")]
    public bool IsPaperspaceView { get; set; }

    [JsonPropertyName("associated_layer_state")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? AssociatedLayerState { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadViewportDetailDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("layout_name")]
    public string LayoutName { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = "0";

    [JsonPropertyName("paper_center_mm")]
    public double[] PaperCenterMm { get; set; } = [0.0, 0.0];

    [JsonPropertyName("paper_width_mm")]
    public double PaperWidthMm { get; set; }

    [JsonPropertyName("paper_height_mm")]
    public double PaperHeightMm { get; set; }

    [JsonPropertyName("model_view_center")]
    public double[] ModelViewCenter { get; set; } = [0.0, 0.0];

    [JsonPropertyName("custom_scale")]
    public double CustomScale { get; set; }

    [JsonPropertyName("standard_scale_label")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StandardScaleLabel { get; set; }

    [JsonPropertyName("twist_angle_deg")]
    public double TwistAngleDeg { get; set; }

    [JsonPropertyName("locked")]
    public bool Locked { get; set; }

    [JsonPropertyName("frozen_layers")]
    public List<string> FrozenLayers { get; set; } = [];

    [JsonPropertyName("model_bbox")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? ModelBbox { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadPlottedSheetVerificationDto
{
    [JsonPropertyName("layout_name")]
    public string LayoutName { get; set; } = string.Empty;

    [JsonPropertyName("tab_order")]
    public int TabOrder { get; set; }

    [JsonPropertyName("pdf_path")]
    public string PdfPath { get; set; } = string.Empty;

    [JsonPropertyName("sha256")]
    public string Sha256 { get; set; } = string.Empty;

    [JsonPropertyName("byte_size")]
    public long ByteSize { get; set; }

    [JsonPropertyName("page_count")]
    public int PageCount { get; set; }

    [JsonPropertyName("media_box_width_mm")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MediaBoxWidthMm { get; set; }

    [JsonPropertyName("media_box_height_mm")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? MediaBoxHeightMm { get; set; }

    [JsonPropertyName("device_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? DeviceName { get; set; }

    [JsonPropertyName("media_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? MediaName { get; set; }

    [JsonPropertyName("stylesheet")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Stylesheet { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayoutViewportOpDto
{
    private static readonly HashSet<string> AllowedOps = new(StringComparer.Ordinal)
    {
        "layout_lifecycle",
        "layout_reorder_and_page_setup",
        "viewport_create",
        "viewport_inspect_scale_lock",
        "change_space",
        "batch_plot_multi_layout_pdf"
    };

    [JsonPropertyName("op")]
    public string Op { get; set; } = string.Empty;

    // #64 layout_lifecycle & shared
    [JsonPropertyName("sub_action")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SubAction { get; set; }

    [JsonPropertyName("layout_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? LayoutName { get; set; }

    [JsonPropertyName("target_layout_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TargetLayoutName { get; set; }

    [JsonPropertyName("activate_after")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ActivateAfter { get; set; }

    // #65 layout_reorder_and_page_setup
    [JsonPropertyName("tab_order")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? TabOrder { get; set; }

    [JsonPropertyName("plot_device")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PlotDevice { get; set; }

    [JsonPropertyName("canonical_media_name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? CanonicalMediaName { get; set; }

    [JsonPropertyName("stylesheet_ctb_or_stb")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StylesheetCtbOrStb { get; set; }

    [JsonPropertyName("orientation")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Orientation { get; set; }

    [JsonPropertyName("plot_type")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? PlotType { get; set; }

    [JsonPropertyName("plot_window_mm")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? PlotWindowMm { get; set; }

    [JsonPropertyName("scale_to_fit")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? ScaleToFit { get; set; }

    [JsonPropertyName("center_plot")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? CenterPlot { get; set; }

    // #66 / #67 viewport_create & viewport_inspect_scale_lock & #69 viewport_handle
    [JsonPropertyName("viewport_handle")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ViewportHandle { get; set; }

    [JsonPropertyName("paper_center_mm")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? PaperCenterMm { get; set; }

    [JsonPropertyName("paper_width_mm")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? PaperWidthMm { get; set; }

    [JsonPropertyName("paper_height_mm")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? PaperHeightMm { get; set; }

    [JsonPropertyName("model_view_center")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? ModelViewCenter { get; set; }

    [JsonPropertyName("standard_scale_ratio")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StandardScaleRatio { get; set; }

    [JsonPropertyName("custom_scale")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? CustomScale { get; set; }

    [JsonPropertyName("twist_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? TwistAngleDeg { get; set; }

    [JsonPropertyName("locked")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Locked { get; set; }

    [JsonPropertyName("frozen_layers_in_viewport")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? FrozenLayersInViewport { get; set; }

    [JsonPropertyName("freeze_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? FreezeLayers { get; set; }

    [JsonPropertyName("thaw_layers")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? ThawLayers { get; set; }

    [JsonPropertyName("layer")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Layer { get; set; }

    [JsonPropertyName("inspect_only")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? InspectOnly { get; set; }

    // #69 change_space
    [JsonPropertyName("source_handles")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? SourceHandles { get; set; }

    [JsonPropertyName("direction")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Direction { get; set; }

    // #70 batch_plot_multi_layout_pdf
    [JsonPropertyName("layout_names")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<string>? LayoutNames { get; set; }

    [JsonPropertyName("output_directory")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? OutputDirectory { get; set; }

    [JsonPropertyName("filename_pattern")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? FilenamePattern { get; set; }

    [JsonPropertyName("merge_into_single_pdf_path")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? MergeIntoSinglePdfPath { get; set; }

    [JsonPropertyName("stylesheet_ctb")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StylesheetCtb { get; set; }

    [JsonPropertyName("overwrite")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Overwrite { get; set; }

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(Op) || !AllowedOps.Contains(Op))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_OP", $"Unsupported layout/viewport op '{Op}'.");
        }

        switch (Op)
        {
            case "layout_lifecycle":
                if (SubAction is not ("create" or "copy" or "rename" or "delete" or "set_current"))
                {
                    throw new ProtocolValidationException("ERR_INVALID_ACTION", $"layout_lifecycle unsupported sub_action '{SubAction}'.");
                }
                CadX4ValidationHelper.ValidateSymbolName(LayoutName, "layout_name");
                if (SubAction is "copy" or "rename")
                {
                    CadX4ValidationHelper.ValidateSymbolName(TargetLayoutName, "target_layout_name");
                }
                if (SubAction == "delete" && string.Equals(LayoutName, "Model", StringComparison.OrdinalIgnoreCase))
                {
                    throw new ProtocolValidationException("ERR_PROTECTED_LAYOUT", "Cannot delete protected 'Model' layout.");
                }
                if (SubAction == "rename" && string.Equals(LayoutName, "Model", StringComparison.OrdinalIgnoreCase))
                {
                    throw new ProtocolValidationException("ERR_PROTECTED_LAYOUT", "Cannot rename protected 'Model' layout.");
                }
                break;

            case "layout_reorder_and_page_setup":
                CadX4ValidationHelper.ValidateSymbolName(LayoutName, "layout_name");
                if (string.Equals(LayoutName, "Model", StringComparison.OrdinalIgnoreCase) && TabOrder is not null && TabOrder != 0)
                {
                    throw new ProtocolValidationException("ERR_PROTECTED_LAYOUT", "Cannot reorder Model tab away from index 0.");
                }
                if (TabOrder is int to && to <= 0)
                {
                    throw new ProtocolValidationException("ERR_INVALID_TAB_ORDER", "PaperSpace tab_order must be >= 1.");
                }
                if (Orientation is not null && Orientation is not ("portrait" or "landscape"))
                {
                    throw new ProtocolValidationException("ERR_INVALID_ORIENTATION", $"orientation must be 'portrait' or 'landscape', got '{Orientation}'.");
                }
                if (PlotType is not null && PlotType is not ("extents" or "layout" or "limits" or "window" or "display"))
                {
                    throw new ProtocolValidationException("ERR_INVALID_PLOT_TYPE", $"Unsupported plot_type '{PlotType}'.");
                }
                if (PlotType == "window")
                {
                    CadX4ValidationHelper.ValidateFiniteArray(PlotWindowMm, 4, "plot_window_mm");
                    if (PlotWindowMm![2] <= PlotWindowMm[0] || PlotWindowMm[3] <= PlotWindowMm[1])
                    {
                        throw new ProtocolValidationException("ERR_INVALID_PLOT_WINDOW", "plot_window_mm requires maxX > minX and maxY > minY.");
                    }
                }
                else if (PlotWindowMm is not null)
                {
                    CadX4ValidationHelper.ValidateFiniteArray(PlotWindowMm, 4, "plot_window_mm");
                }
                break;

            case "viewport_create":
                CadX4ValidationHelper.ValidateSymbolName(LayoutName, "layout_name");
                if (string.Equals(LayoutName, "Model", StringComparison.OrdinalIgnoreCase))
                {
                    throw new ProtocolValidationException("ERR_INVALID_LAYOUT", "Cannot create PaperSpace Viewport on Model layout.");
                }
                CadX4ValidationHelper.ValidateFiniteArray(PaperCenterMm, 2, "paper_center_mm");
                CadX4ValidationHelper.ValidateFinitePositive(PaperWidthMm, "paper_width_mm");
                CadX4ValidationHelper.ValidateFinitePositive(PaperHeightMm, "paper_height_mm");
                CadX4ValidationHelper.ValidateFiniteArray(ModelViewCenter, 2, "model_view_center");
                if (CustomScale is not null)
                {
                    CadX4ValidationHelper.ValidateFinitePositive(CustomScale, "custom_scale");
                }
                else if (string.IsNullOrWhiteSpace(StandardScaleRatio))
                {
                    throw new ProtocolValidationException("ERR_MISSING_SCALE", "viewport_create requires standard_scale_ratio or custom_scale.");
                }
                if (TwistAngleDeg is double tw && (double.IsNaN(tw) || double.IsInfinity(tw)))
                {
                    throw new ProtocolValidationException("ERR_NON_FINITE", "twist_angle_deg must be finite.");
                }
                break;

            case "viewport_inspect_scale_lock":
                if (!string.IsNullOrWhiteSpace(LayoutName))
                {
                    CadX4ValidationHelper.ValidateSymbolName(LayoutName, "layout_name");
                }
                if (InspectOnly != true && string.IsNullOrWhiteSpace(ViewportHandle))
                {
                    throw new ProtocolValidationException("ERR_MISSING_HANDLE", "viewport_inspect_scale_lock edit requires viewport_handle unless inspect_only=true.");
                }
                if (ModelViewCenter is not null)
                {
                    CadX4ValidationHelper.ValidateFiniteArray(ModelViewCenter, 2, "model_view_center");
                }
                if (CustomScale is not null)
                {
                    CadX4ValidationHelper.ValidateFinitePositive(CustomScale, "custom_scale");
                }
                if (TwistAngleDeg is double tw2 && (double.IsNaN(tw2) || double.IsInfinity(tw2)))
                {
                    throw new ProtocolValidationException("ERR_NON_FINITE", "twist_angle_deg must be finite.");
                }
                break;

            case "change_space":
                if (SourceHandles is null || SourceHandles.Count == 0)
                {
                    throw new ProtocolValidationException("ERR_EMPTY_HANDLES", "change_space requires non-empty source_handles.");
                }
                foreach (string h in SourceHandles)
                {
                    if (string.IsNullOrWhiteSpace(h))
                    {
                        throw new ProtocolValidationException("ERR_EMPTY_HANDLE", "source_handles entries cannot be empty.");
                    }
                }
                if (Direction is not ("model_to_paper" or "paper_to_model"))
                {
                    throw new ProtocolValidationException("ERR_INVALID_DIRECTION", $"change_space direction must be 'model_to_paper' or 'paper_to_model', got '{Direction}'.");
                }
                CadX4ValidationHelper.ValidateSymbolName(LayoutName, "layout_name");
                if (string.IsNullOrWhiteSpace(ViewportHandle))
                {
                    throw new ProtocolValidationException("ERR_MISSING_HANDLE", "change_space requires viewport_handle.");
                }
                break;

            case "batch_plot_multi_layout_pdf":
                if (string.IsNullOrWhiteSpace(OutputDirectory))
                {
                    throw new ProtocolValidationException("ERR_MISSING_OUTPUT_DIR", "batch_plot_multi_layout_pdf requires output_directory.");
                }
                if (OutputDirectory.Contains('\0') || (MergeIntoSinglePdfPath is not null && MergeIntoSinglePdfPath.Contains('\0')))
                {
                    throw new ProtocolValidationException("ERR_INVALID_PATH", "Path cannot contain null bytes.");
                }
                if (LayoutNames is not null)
                {
                    foreach (string ln in LayoutNames)
                    {
                        CadX4ValidationHelper.ValidateSymbolName(ln, "layout_names[]");
                    }
                }
                break;
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayoutViewportPreviewRequest
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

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
    public List<AutoCadLayoutViewportOpDto> Operations { get; set; } = [];

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(InstanceId))
        {
            throw new ProtocolValidationException("ERR_MISSING_INSTANCE", "instance_id is required.");
        }
        if (Operations is null || Operations.Count == 0)
        {
            throw new ProtocolValidationException("ERR_EMPTY_OPERATIONS", "operations cannot be empty.");
        }
        foreach (var op in Operations)
        {
            op.Validate();
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayoutViewportPreviewResponse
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

    [JsonPropertyName("layouts_snapshot")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadLayoutInfoDto>? LayoutsSnapshot { get; set; }

    [JsonPropertyName("viewports_snapshot")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadViewportDetailDto>? ViewportsSnapshot { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayoutViewportApplyRequest
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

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
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ApprovalReference { get; set; }

    [JsonPropertyName("operations")]
    public List<AutoCadLayoutViewportOpDto> Operations { get; set; } = [];

    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(InstanceId) || string.IsNullOrWhiteSpace(DocumentId))
        {
            throw new ProtocolValidationException("ERR_MISSING_CONTEXT", "instance_id and document_id are required.");
        }
        if (!Approved || string.IsNullOrWhiteSpace(ApprovalReference))
        {
            throw new ProtocolValidationException("ERR_APPROVAL_REQUIRED", "approved=true and approval_reference are required.");
        }
        if (string.IsNullOrWhiteSpace(PreviewToken) || string.IsNullOrWhiteSpace(ExpectedDrawingStateDigest))
        {
            throw new ProtocolValidationException("ERR_MISSING_TOKEN", "preview_token and expected_drawing_state_digest are required.");
        }
        if (Operations is null || Operations.Count == 0)
        {
            throw new ProtocolValidationException("ERR_EMPTY_OPERATIONS", "operations cannot be empty.");
        }
        foreach (var op in Operations)
        {
            op.Validate();
        }
    }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayoutViewportApplyResponse
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("transaction_state")]
    public string TransactionState { get; set; } = "committed";

    [JsonPropertyName("readback_verified")]
    public bool ReadbackVerified { get; set; }

    [JsonPropertyName("updated_drawing_state_digest")]
    public string UpdatedDrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("results")]
    public List<string> Results { get; set; } = [];

    [JsonPropertyName("created_handles")]
    public List<string> CreatedHandles { get; set; } = [];

    [JsonPropertyName("erased_handles")]
    public List<string> ErasedHandles { get; set; } = [];

    [JsonPropertyName("layouts_after")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadLayoutInfoDto>? LayoutsAfter { get; set; }

    [JsonPropertyName("viewports")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadViewportDetailDto>? Viewports { get; set; }

    [JsonPropertyName("plotted_sheets")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<AutoCadPlottedSheetVerificationDto>? PlottedSheets { get; set; }

    [JsonPropertyName("merged_pdf")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public AutoCadPlottedSheetVerificationDto? MergedPdf { get; set; }
}
