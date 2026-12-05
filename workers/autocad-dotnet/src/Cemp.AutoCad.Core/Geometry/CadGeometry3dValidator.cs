using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Geometry;

public sealed record ExtrudedSolidPlan(
    string CoordinateSystem,
    IReadOnlyList<Pt2> CleanedProfileVertices,
    double BaseElevationZ,
    double ExtrusionHeight,
    double TaperAngleDeg,
    double ProfileArea,
    double? ExpectedAnalyticVolume);

/// <summary>
/// Bounded 3D solid profile &amp; extrusion validator for structural/civil solids (`PR-10`).
/// </summary>
public static class CadGeometry3dValidator
{
    public const double MaxExtrusionHeight = 1000.0;
    public const double MaxAbsTaperAngleDeg = 45.0;

    public static ExtrudedSolidPlan ValidateAndComputeExtrusion(
        IReadOnlyList<double[]>? rawPoints,
        double? baseElevationZ,
        double? extrusionHeight,
        double? taperAngleDeg,
        string? coordinateSystem)
    {
        string cs = string.IsNullOrWhiteSpace(coordinateSystem)
            ? "WCS"
            : coordinateSystem.Trim().ToUpperInvariant();
        if (cs is not ("WCS" or "UCS"))
        {
            throw new ProtocolValidationException(
                "ERR_INVALID_COORDINATE_SYSTEM",
                $"coordinate_system must be 'WCS' or 'UCS', got '{coordinateSystem}'.");
        }

        double elev = baseElevationZ ?? 0.0;
        if (!double.IsFinite(elev))
        {
            throw new ProtocolValidationException(
                "ERR_INVALID_ELEVATION",
                "base_elevation_z must be finite.");
        }

        if (!extrusionHeight.HasValue || !double.IsFinite(extrusionHeight.Value)
            || extrusionHeight.Value <= 1e-6 || extrusionHeight.Value > MaxExtrusionHeight)
        {
            throw new ProtocolValidationException(
                "ERR_INVALID_EXTRUSION_HEIGHT",
                $"extrusion_height must be finite in (1e-6, {MaxExtrusionHeight}].");
        }

        double taper = taperAngleDeg ?? 0.0;
        if (!double.IsFinite(taper) || Math.Abs(taper) > MaxAbsTaperAngleDeg)
        {
            throw new ProtocolValidationException(
                "ERR_INVALID_TAPER_ANGLE",
                $"taper_angle_deg must be finite in [-{MaxAbsTaperAngleDeg}, {MaxAbsTaperAngleDeg}].");
        }

        if (rawPoints is null || rawPoints.Count < 3)
        {
            throw new ProtocolValidationException(
                "ERR_INVALID_SOLID_PROFILE",
                "create_extruded_solid_3d requires a closed profile with at least 3 vertices in points.");
        }

        var pts = new List<Pt2>(rawPoints.Count);
        foreach (double[] p in rawPoints)
        {
            if (p is null || p.Length < 2 || !double.IsFinite(p[0]) || !double.IsFinite(p[1]))
            {
                throw new ProtocolValidationException(
                    "ERR_INVALID_SOLID_PROFILE",
                    "Every profile vertex in points must have finite [x, y] coordinates.");
            }
            if (p.Length > 2 && !double.IsFinite(p[2]))
            {
                throw new ProtocolValidationException(
                    "ERR_INVALID_SOLID_PROFILE",
                    "Profile vertex z coordinate must be finite.");
            }
            var pt = new Pt2(p[0], p[1]);
            if (pts.Count == 0 || pt.Dist(pts[^1]) > 1e-9)
            {
                pts.Add(pt);
            }
        }
        if (pts.Count >= 2 && pts[0].Dist(pts[^1]) <= 1e-9)
        {
            pts.RemoveAt(pts.Count - 1);
        }

        if (pts.Count < 3)
        {
            throw new ProtocolValidationException(
                "ERR_DEGENERATE_SOLID_PROFILE",
                "Extruded solid profile must have at least 3 distinct non-degenerate vertices.");
        }

        if (HasSelfIntersection(pts))
        {
            throw new ProtocolValidationException(
                "ERR_SELF_INTERSECTING_PROFILE",
                "Extruded solid profile cannot self-intersect.");
        }

        double area = ComputePolygonArea(pts);
        if (!double.IsFinite(area) || area <= 1e-6)
        {
            throw new ProtocolValidationException(
                "ERR_DEGENERATE_SOLID_PROFILE",
                "Extruded solid profile has zero or collinear area.");
        }

        double? expectedVol = Math.Abs(taper) <= 1e-9 ? area * extrusionHeight.Value : null;
        return new ExtrudedSolidPlan(
            cs,
            pts,
            elev,
            extrusionHeight.Value,
            taper,
            area,
            expectedVol);
    }

    public static double ComputePolygonArea(IReadOnlyList<Pt2> pts)
    {
        double area2 = 0.0;
        for (int i = 0; i < pts.Count; i++)
        {
            var a = pts[i];
            var b = pts[(i + 1) % pts.Count];
            area2 += a.X * b.Y - b.X * a.Y;
        }
        return 0.5 * Math.Abs(area2);
    }

    private static bool HasSelfIntersection(IReadOnlyList<Pt2> pts)
    {
        int n = pts.Count;
        for (int i = 0; i < n; i++)
        {
            var a1 = pts[i];
            var a2 = pts[(i + 1) % n];
            for (int j = i + 2; j < n; j++)
            {
                if (i == 0 && j == n - 1) continue; // adjacent wrap-around
                var b1 = pts[j];
                var b2 = pts[(j + 1) % n];
                if (SegmentsIntersectStrict(a1, a2, b1, b2))
                {
                    return true;
                }
            }
        }
        return false;
    }

    private static bool SegmentsIntersectStrict(Pt2 a1, Pt2 a2, Pt2 b1, Pt2 b2)
    {
        double d1 = Cross(b2.Sub(b1), a1.Sub(b1));
        double d2 = Cross(b2.Sub(b1), a2.Sub(b1));
        double d3 = Cross(a2.Sub(a1), b1.Sub(a1));
        double d4 = Cross(a2.Sub(a1), b2.Sub(a1));

        if (((d1 > 1e-9 && d2 < -1e-9) || (d1 < -1e-9 && d2 > 1e-9))
            && ((d3 > 1e-9 && d4 < -1e-9) || (d3 < -1e-9 && d4 > 1e-9)))
        {
            return true;
        }
        return (Math.Abs(d1) <= 1e-9 && OnSegment(b1, b2, a1))
            || (Math.Abs(d2) <= 1e-9 && OnSegment(b1, b2, a2))
            || (Math.Abs(d3) <= 1e-9 && OnSegment(a1, a2, b1))
            || (Math.Abs(d4) <= 1e-9 && OnSegment(a1, a2, b2));
    }

    private static double Cross(Pt2 u, Pt2 v) => u.X * v.Y - u.Y * v.X;

    private static bool OnSegment(Pt2 p, Pt2 q, Pt2 r) =>
        r.X <= Math.Max(p.X, q.X) + 1e-9 && r.X >= Math.Min(p.X, q.X) - 1e-9
        && r.Y <= Math.Max(p.Y, q.Y) + 1e-9 && r.Y >= Math.Min(p.Y, q.Y) - 1e-9;
}
