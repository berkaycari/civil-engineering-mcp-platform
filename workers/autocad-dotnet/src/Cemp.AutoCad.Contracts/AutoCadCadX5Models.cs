using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadCurveSegmentMetricDto
{
    [JsonPropertyName("index")]
    public int Index { get; set; }

    [JsonPropertyName("kind")]
    public string Kind { get; set; } = string.Empty;

    [JsonPropertyName("start")]
    public double[] Start { get; set; } = [];

    [JsonPropertyName("end")]
    public double[] End { get; set; } = [];

    [JsonPropertyName("length_m")]
    public double LengthM { get; set; }

    [JsonPropertyName("chord_length_m")]
    public double ChordLengthM { get; set; }

    [JsonPropertyName("radius_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? RadiusM { get; set; }

    [JsonPropertyName("sagitta_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? SagittaM { get; set; }

    [JsonPropertyName("sweep_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? SweepAngleDeg { get; set; }

    [JsonPropertyName("center")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? Center { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadCurveMeasurementDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; set; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; set; } = string.Empty;

    [JsonPropertyName("length_m")]
    public double LengthM { get; set; }

    [JsonPropertyName("chord_length_m")]
    public double ChordLengthM { get; set; }

    [JsonPropertyName("sagitta_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? SagittaM { get; set; }

    [JsonPropertyName("radius_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? RadiusM { get; set; }

    [JsonPropertyName("sweep_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? SweepAngleDeg { get; set; }

    [JsonPropertyName("is_closed")]
    public bool IsClosed { get; set; }

    [JsonPropertyName("native_acad_length_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? NativeAcadLengthM { get; set; }

    [JsonPropertyName("segments")]
    public List<AutoCadCurveSegmentMetricDto> Segments { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLoopAreaBreakdownDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; set; } = string.Empty;

    [JsonPropertyName("role")]
    public string Role { get; set; } = string.Empty;

    [JsonPropertyName("area_m2")]
    public double AreaM2 { get; set; }

    [JsonPropertyName("perimeter_m")]
    public double PerimeterM { get; set; }

    [JsonPropertyName("centroid_m")]
    public double[] CentroidM { get; set; } = [];

    [JsonPropertyName("native_acad_area_m2")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? NativeAcadAreaM2 { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAreaAndPerimeterReportDto
{
    [JsonPropertyName("gross_area_m2")]
    public double GrossAreaM2 { get; set; }

    [JsonPropertyName("holes_area_m2")]
    public double HolesAreaM2 { get; set; }

    [JsonPropertyName("net_area_m2")]
    public double NetAreaM2 { get; set; }

    [JsonPropertyName("outer_perimeter_m")]
    public double OuterPerimeterM { get; set; }

    [JsonPropertyName("total_perimeter_with_holes_m")]
    public double TotalPerimeterWithHolesM { get; set; }

    [JsonPropertyName("centroid_m")]
    public double[] CentroidM { get; set; } = [];

    [JsonPropertyName("computed_volume_m3")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ComputedVolumeM3 { get; set; }

    [JsonPropertyName("per_entity_breakdown")]
    public List<AutoCadLoopAreaBreakdownDto> PerEntityBreakdown { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadDistanceMeasurementDto
{
    [JsonPropertyName("distance_2d_m")]
    public double Distance2dM { get; set; }

    [JsonPropertyName("delta_x_m")]
    public double DeltaXM { get; set; }

    [JsonPropertyName("delta_y_m")]
    public double DeltaYM { get; set; }

    [JsonPropertyName("angle_in_xy_deg")]
    public double AngleInXyDeg { get; set; }

    [JsonPropertyName("witness_point_a_m")]
    public double[] WitnessPointAM { get; set; } = [];

    [JsonPropertyName("witness_point_b_m")]
    public double[] WitnessPointBM { get; set; } = [];

    [JsonPropertyName("entities_intersect")]
    public bool EntitiesIntersect { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAngleAndCurvatureReportDto
{
    [JsonPropertyName("acute_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? AcuteAngleDeg { get; set; }

    [JsonPropertyName("obtuse_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ObtuseAngleDeg { get; set; }

    [JsonPropertyName("ccw_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? CcwAngleDeg { get; set; }

    [JsonPropertyName("is_parallel")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsParallel { get; set; }

    [JsonPropertyName("is_perpendicular")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? IsPerpendicular { get; set; }

    [JsonPropertyName("intersection_point_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? IntersectionPointM { get; set; }

    [JsonPropertyName("radius_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? RadiusM { get; set; }

    [JsonPropertyName("diameter_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? DiameterM { get; set; }

    [JsonPropertyName("center_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double[]? CenterM { get; set; }

    [JsonPropertyName("sweep_angle_deg")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? SweepAngleDeg { get; set; }

    [JsonPropertyName("chord_length_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ChordLengthM { get; set; }

    [JsonPropertyName("arc_length_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? ArcLengthM { get; set; }

    [JsonPropertyName("sagitta_m")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public double? SagittaM { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadSectionProperties2dDto
{
    [JsonPropertyName("area_m2")]
    public double AreaM2 { get; set; }

    [JsonPropertyName("perimeter_m")]
    public double PerimeterM { get; set; }

    [JsonPropertyName("centroid_x_m")]
    public double CentroidXM { get; set; }

    [JsonPropertyName("centroid_y_m")]
    public double CentroidYM { get; set; }

    [JsonPropertyName("ixx_centroid_m4")]
    public double IxxCentroidM4 { get; set; }

    [JsonPropertyName("iyy_centroid_m4")]
    public double IyyCentroidM4 { get; set; }

    [JsonPropertyName("ixy_centroid_m4")]
    public double IxyCentroidM4 { get; set; }

    [JsonPropertyName("polar_jz_m4")]
    public double PolarJzM4 { get; set; }

    [JsonPropertyName("i_principal_max_m4")]
    public double IPrincipalMaxM4 { get; set; }

    [JsonPropertyName("i_principal_min_m4")]
    public double IPrincipalMinM4 { get; set; }

    [JsonPropertyName("principal_angle_deg")]
    public double PrincipalAngleDeg { get; set; }

    [JsonPropertyName("rx_m")]
    public double RxM { get; set; }

    [JsonPropertyName("ry_m")]
    public double RyM { get; set; }

    [JsonPropertyName("wx_min_m3")]
    public double WxMinM3 { get; set; }

    [JsonPropertyName("wy_min_m3")]
    public double WyMinM3 { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerQuantityRowDto
{
    [JsonPropertyName("layer")]
    public string Layer { get; set; } = string.Empty;

    [JsonPropertyName("entity_count")]
    public int EntityCount { get; set; }

    [JsonPropertyName("open_curve_count")]
    public int OpenCurveCount { get; set; }

    [JsonPropertyName("closed_curve_count")]
    public int ClosedCurveCount { get; set; }

    [JsonPropertyName("total_open_length_m")]
    public double TotalOpenLengthM { get; set; }

    [JsonPropertyName("total_closed_perimeter_m")]
    public double TotalClosedPerimeterM { get; set; }

    [JsonPropertyName("total_closed_area_m2")]
    public double TotalClosedAreaM2 { get; set; }

    [JsonPropertyName("hatch_count")]
    public int HatchCount { get; set; }

    [JsonPropertyName("hatch_area_m2")]
    public double HatchAreaM2 { get; set; }

    [JsonPropertyName("counts_by_type")]
    public Dictionary<string, int> CountsByType { get; set; } = [];

    [JsonPropertyName("block_counts")]
    public Dictionary<string, int> BlockCounts { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadLayerQuantitySummaryDto
{
    [JsonPropertyName("include_hatches_in_area")]
    public bool IncludeHatchesInArea { get; set; }

    [JsonPropertyName("total_entities")]
    public int TotalEntities { get; set; }

    [JsonPropertyName("total_open_length_m")]
    public double TotalOpenLengthM { get; set; }

    [JsonPropertyName("total_closed_perimeter_m")]
    public double TotalClosedPerimeterM { get; set; }

    [JsonPropertyName("total_closed_area_m2")]
    public double TotalClosedAreaM2 { get; set; }

    [JsonPropertyName("total_hatch_area_m2")]
    public double TotalHatchAreaM2 { get; set; }

    [JsonPropertyName("effective_total_area_m2")]
    public double EffectiveTotalAreaM2 { get; set; }

    [JsonPropertyName("counts_by_type")]
    public Dictionary<string, int> CountsByType { get; set; } = [];

    [JsonPropertyName("block_counts")]
    public Dictionary<string, int> BlockCounts { get; set; } = [];

    [JsonPropertyName("layers")]
    public List<AutoCadLayerQuantityRowDto> Layers { get; set; } = [];
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAnnotationCrosscheckMatchDto
{
    [JsonPropertyName("annotation_handle")]
    public string AnnotationHandle { get; set; } = string.Empty;

    [JsonPropertyName("annotation_layer")]
    public string AnnotationLayer { get; set; } = string.Empty;

    [JsonPropertyName("raw_text")]
    public string RawText { get; set; } = string.Empty;

    [JsonPropertyName("callout_kind")]
    public string CalloutKind { get; set; } = string.Empty;

    [JsonPropertyName("parsed_value")]
    public double ParsedValue { get; set; }

    [JsonPropertyName("measured_value")]
    public double MeasuredValue { get; set; }

    [JsonPropertyName("unit")]
    public string Unit { get; set; } = string.Empty;

    [JsonPropertyName("geometry_handle")]
    public string GeometryHandle { get; set; } = string.Empty;

    [JsonPropertyName("delta")]
    public double Delta { get; set; }

    [JsonPropertyName("rel_error")]
    public double RelError { get; set; }
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAnnotationCrosscheckDiscrepancyDto
{
    [JsonPropertyName("annotation_handle")]
    public string AnnotationHandle { get; set; } = string.Empty;

    [JsonPropertyName("annotation_layer")]
    public string AnnotationLayer { get; set; } = string.Empty;

    [JsonPropertyName("raw_text")]
    public string RawText { get; set; } = string.Empty;

    [JsonPropertyName("callout_kind")]
    public string CalloutKind { get; set; } = string.Empty;

    [JsonPropertyName("parsed_value")]
    public double ParsedValue { get; set; }

    [JsonPropertyName("measured_value")]
    public double MeasuredValue { get; set; }

    [JsonPropertyName("unit")]
    public string Unit { get; set; } = string.Empty;

    [JsonPropertyName("geometry_handle")]
    public string GeometryHandle { get; set; } = string.Empty;

    [JsonPropertyName("delta")]
    public double Delta { get; set; }

    [JsonPropertyName("rel_error")]
    public double RelError { get; set; }

    [JsonPropertyName("reason")]
    public string Reason { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadUnboundAnnotationDto
{
    [JsonPropertyName("annotation_handle")]
    public string AnnotationHandle { get; set; } = string.Empty;

    [JsonPropertyName("annotation_layer")]
    public string AnnotationLayer { get; set; } = string.Empty;

    [JsonPropertyName("raw_text")]
    public string RawText { get; set; } = string.Empty;

    [JsonPropertyName("location_m")]
    public double[] LocationM { get; set; } = [];

    [JsonPropertyName("reason")]
    public string Reason { get; set; } = string.Empty;
}

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class AutoCadAnnotationCrosscheckReportDto
{
    [JsonPropertyName("total_checked_annotations")]
    public int TotalCheckedAnnotations { get; set; }

    [JsonPropertyName("verified_matches_count")]
    public int VerifiedMatchesCount { get; set; }

    [JsonPropertyName("skipped_non_quantity_texts_count")]
    public int SkippedNonQuantityTextsCount { get; set; }

    [JsonPropertyName("verified_matches")]
    public List<AutoCadAnnotationCrosscheckMatchDto> VerifiedMatches { get; set; } = [];

    [JsonPropertyName("discrepancies")]
    public List<AutoCadAnnotationCrosscheckDiscrepancyDto> Discrepancies { get; set; } = [];

    [JsonPropertyName("unbound_annotations")]
    public List<AutoCadUnboundAnnotationDto> UnboundAnnotations { get; set; } = [];

    [JsonPropertyName("is_clean")]
    public bool IsClean { get; set; }
}

public static class CadX5ValidationHelper
{
    public static double InsunitsToMetersFactor(int insunitsCode) => insunitsCode switch
    {
        1 => 0.0254,     // Inches
        2 => 0.3048,     // Feet
        3 => 1609.344,   // Miles
        4 => 0.001,      // Millimeters
        5 => 0.01,       // Centimeters
        6 => 1.0,        // Meters
        7 => 1000.0,     // Kilometers
        14 => 0.1,       // Decimeters
        _ => 1.0
    };

    public static void ValidateFinite2dPoint(double[]? pt, string fieldName)
    {
        if (pt is null) return;
        if (pt.Length < 2 || pt.Length > 3 || pt.Any(v => !double.IsFinite(v)))
        {
            throw new ProtocolValidationException("ERR_INVALID_COORDINATE", $"{fieldName} must have 2 or 3 finite numbers.");
        }
    }
}
