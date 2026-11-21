using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Geometry;

public readonly record struct Pt2(double X, double Y)
{
    public double Dist(Pt2 other) => Math.Sqrt((other.X - X) * (other.X - X) + (other.Y - Y) * (other.Y - Y));
    public double Dot(Pt2 other) => X * other.X + Y * other.Y;
    public double Cross(Pt2 other) => X * other.Y - Y * other.X;
    public Pt2 Sub(Pt2 other) => new(X - other.X, Y - other.Y);
    public Pt2 Add(Pt2 other) => new(X + other.X, Y + other.Y);
    public Pt2 Scale(double s) => new(X * s, Y * s);
    public double Norm() => Math.Sqrt(X * X + Y * Y);
}

public sealed class Vertex2d
{
    public double X { get; set; }
    public double Y { get; set; }
    public double Bulge { get; set; }
    public Vertex2d() { }
    public Vertex2d(double x, double y, double bulge = 0.0) { X = x; Y = y; Bulge = bulge; }
}

public abstract record Curve2d
{
    public sealed record Line(Pt2 Start, Pt2 End) : Curve2d;
    public sealed record Circle(Pt2 Center, double Radius) : Curve2d;
    public sealed record Arc(Pt2 Center, double Radius, double StartAngleRad, double EndAngleRad) : Curve2d;
    public sealed record LwPolyline(List<Vertex2d> Vertices, bool Closed) : Curve2d;
    public sealed record Ellipse(Pt2 Center, Pt2 MajorAxis, double RadiusRatio, double StartAngleRad, double EndAngleRad) : Curve2d;
    public sealed record Ray(Pt2 Base, Pt2 Dir) : Curve2d;
    public sealed record XLine(Pt2 Base, Pt2 Dir) : Curve2d;
    public sealed record Spline(List<Pt2> FitPoints, List<Pt2> ControlPoints, bool Closed) : Curve2d;
}

public sealed record CurveIntersectionResult(Pt2 Point, string Kind, double? ParamA, double? ParamB);
public sealed record OsnapPointResult(string Kind, Pt2 Point, double? TangentDeg);

public abstract record TrimResult
{
    public sealed record Modified(Curve2d Curve) : TrimResult;
    public sealed record Split(List<Curve2d> Parts) : TrimResult;
    public sealed record Erased : TrimResult;
}

public sealed record FilletResult(Pt2 IntersectionPoint, (Pt2 Start, Pt2 End)? FirstTrimmed, (Pt2 Start, Pt2 End)? SecondTrimmed, Curve2d.Arc? FilletArc);
public sealed record ChamferResult(Pt2 IntersectionPoint, (Pt2 Start, Pt2 End)? FirstTrimmed, (Pt2 Start, Pt2 End)? SecondTrimmed, (Pt2 Start, Pt2 End) ChamferLine);

public sealed class AuditEntityInput
{
    public string Handle { get; init; } = string.Empty;
    public string Layer { get; init; } = "0";
    public string EntityType { get; init; } = string.Empty;
    public Curve2d? Curve { get; init; }
    public (Pt2 Min, Pt2 Max)? Bbox { get; init; }
}

public sealed class CollinearMergePlan
{
    public List<string> EraseHandles { get; init; } = [];
    public string ReplacementLayer { get; init; } = "0";
    public Pt2 ReplacementStart { get; init; }
    public Pt2 ReplacementEnd { get; init; }
}

public sealed class TopologyAuditResult
{
    public int EvaluatedCount { get; set; }
    public int SkippedCount { get; set; }
    public List<AutoCadTopologyDuplicateDto> DuplicatePairs { get; } = [];
    public List<AutoCadTopologyDuplicateDto> CollinearOverlapPairs { get; } = [];
    public List<string> DuplicateEraseHandles { get; } = [];
    public List<CollinearMergePlan> CollinearMergePlans { get; } = [];
    public List<AutoCadTopologyNearGapDto> NearGapPairs { get; } = [];
    public List<AutoCadTopologyOvershootDto> DanglingOvershoots { get; } = [];
    public List<AutoCadTopologyCollisionDto> AnnotationCollisions { get; } = [];
}

public static partial class CadGeometry2dSolver
{
    private const double Tau = 2.0 * Math.PI;

    public static double NormAngle0To2Pi(double a)
    {
        a %= Tau;
        if (a < 0.0) a += Tau;
        return Math.Abs(a - Tau) < 1e-12 ? 0.0 : a;
    }

    public static double ArcSweepCcw(double start, double end)
    {
        double s = NormAngle0To2Pi(start);
        double e = NormAngle0To2Pi(end);
        double diff = e - s;
        if (diff > 1e-12) return diff;
        if (diff < -1e-12) return Tau + diff;
        return Tau;
    }

    public static bool AngleInCcwArc(double angle, double start, double end, double tolRad)
    {
        double a = NormAngle0To2Pi(angle);
        double s = NormAngle0To2Pi(start);
        double e = NormAngle0To2Pi(end);
        double sweep = Math.Abs(e - s) <= tolRad ? Tau : (e > s ? e - s : (Tau - s) + e);
        double rel = NormAngle0To2Pi(a - s);
        return rel <= sweep + tolRad || (Tau - rel) <= tolRad;
    }

    public static (Pt2 Center, double Radius, double StartRad, double EndRad)? BulgeSegmentToArc(Vertex2d v0, Vertex2d v1)
    {
        double b = v0.Bulge;
        if (!double.IsFinite(b) || Math.Abs(b) <= 1e-9) return null;
        double dx = v1.X - v0.X, dy = v1.Y - v0.Y;
        double chord = Math.Sqrt(dx * dx + dy * dy);
        if (chord <= 1e-12) return null;
        double radius = chord * (1.0 + b * b) / (4.0 * Math.Abs(b));
        double offset = chord * (1.0 - b * b) / (4.0 * b);
        double mx = 0.5 * (v0.X + v1.X), my = 0.5 * (v0.Y + v1.Y);
        double cx = mx - (dy / chord) * offset, cy = my + (dx / chord) * offset;
        double a0 = NormAngle0To2Pi(Math.Atan2(v0.Y - cy, v0.X - cx));
        double a1 = NormAngle0To2Pi(Math.Atan2(v1.Y - cy, v1.X - cx));
        return b > 0.0 ? (new Pt2(cx, cy), radius, a0, a1) : (new Pt2(cx, cy), radius, a1, a0);
    }

    public static List<Curve2d> PolylineToAtomicCurves(IReadOnlyList<Vertex2d> vertices, bool closed)
    {
        int n = vertices.Count;
        var outList = new List<Curve2d>();
        if (n < 2) return outList;
        int segCount = closed ? n : n - 1;
        for (int i = 0; i < segCount; i++)
        {
            var a = vertices[i];
            var b = vertices[(i + 1) % n];
            if (Math.Sqrt((b.X - a.X) * (b.X - a.X) + (b.Y - a.Y) * (b.Y - a.Y)) <= 1e-12) continue;
            var arc = BulgeSegmentToArc(a, b);
            if (arc.HasValue)
            {
                outList.Add(new Curve2d.Arc(arc.Value.Center, arc.Value.Radius, arc.Value.StartRad, arc.Value.EndRad));
            }
            else
            {
                outList.Add(new Curve2d.Line(new Pt2(a.X, a.Y), new Pt2(b.X, b.Y)));
            }
        }
        return outList;
    }

    private readonly record struct AtomicSeg(bool IsArc, Pt2 P0, Pt2 P1, Pt2 Center, double Radius, double StartRad, double EndRad)
    {
        public static AtomicSeg FromLine(Pt2 a, Pt2 b) => new(false, a, b, default, 0, 0, 0);
        public static AtomicSeg FromArc(Pt2 c, double r, double s, double e) => new(true, default, default, c, r, s, e);
    }

    private static List<AtomicSeg> CurveToSegments(Curve2d c)
    {
        switch (c)
        {
            case Curve2d.Line l:
                return [AtomicSeg.FromLine(l.Start, l.End)];
            case Curve2d.Circle ci:
                return [AtomicSeg.FromArc(ci.Center, ci.Radius, 0.0, Tau)];
            case Curve2d.Arc ar:
                return [AtomicSeg.FromArc(ar.Center, ar.Radius, ar.StartAngleRad, ar.EndAngleRad)];
            case Curve2d.LwPolyline pl:
                return PolylineToAtomicCurves(pl.Vertices, pl.Closed)
                    .SelectMany(CurveToSegments)
                    .ToList();
            case Curve2d.Ellipse el:
            {
                var pts = SampleEllipse(el.Center, el.MajorAxis, el.RadiusRatio, el.StartAngleRad, el.EndAngleRad, 48);
                var segs = new List<AtomicSeg>(Math.Max(0, pts.Count - 1));
                for (int i = 0; i + 1 < pts.Count; i++) segs.Add(AtomicSeg.FromLine(pts[i], pts[i + 1]));
                return segs;
            }
            case Curve2d.Spline sp:
            {
                var pts = sp.FitPoints.Count >= 2 ? sp.FitPoints : sp.ControlPoints;
                var segs = new List<AtomicSeg>();
                for (int i = 0; i + 1 < pts.Count; i++) segs.Add(AtomicSeg.FromLine(pts[i], pts[i + 1]));
                if (sp.Closed && pts.Count >= 3) segs.Add(AtomicSeg.FromLine(pts[^1], pts[0]));
                return segs;
            }
            default:
                return [];
        }
    }

    private static List<Pt2> SampleEllipse(Pt2 center, Pt2 major, double ratio, double startRad, double endRad, int steps)
    {
        double a = major.Norm();
        if (a <= 1e-12) return [];
        double phi = Math.Atan2(major.Y, major.X);
        double b = a * ratio;
        double sweep = Math.Abs(endRad - startRad) <= 1e-9 ? Tau : endRad - startRad;
        if (sweep <= 0.0) sweep += Tau;
        var pts = new List<Pt2>(steps + 1);
        double cp = Math.Cos(phi), sp = Math.Sin(phi);
        for (int i = 0; i <= steps; i++)
        {
            double t = startRad + sweep * i / steps;
            double lx = a * Math.Cos(t), ly = b * Math.Sin(t);
            pts.Add(new Pt2(center.X + lx * cp - ly * sp, center.Y + lx * sp + ly * cp));
        }
        return pts;
    }

    private static bool ParamAllowed(double t, double minT, double maxT, double tolT) => t >= minT - tolT && t <= maxT + tolT;

    private static List<CurveIntersectionResult> SegIntersections(AtomicSeg a, bool aUnboundedStart, bool aUnboundedEnd, AtomicSeg b, bool bUnboundedStart, bool bUnboundedEnd, string extendMode, double tol)
    {
        var outHits = new List<CurveIntersectionResult>();
        if (!a.IsArc && !b.IsArc)
        {
            var da = a.P1.Sub(a.P0);
            var db = b.P1.Sub(b.P0);
            double la = da.Norm(), lb = db.Norm();
            if (la <= 1e-12 || lb <= 1e-12) return outHits;
            double denom = da.Cross(db);
            if (Math.Abs(denom) <= 1e-10 * la * lb) return outHits;
            var diff = b.P0.Sub(a.P0);
            double ta = diff.Cross(db) / denom;
            double tb = diff.Cross(da) / denom;
            double minA = aUnboundedStart ? -1e9 : 0.0, maxA = aUnboundedEnd ? 1e9 : 1.0;
            double minB = bUnboundedStart ? -1e9 : 0.0, maxB = bUnboundedEnd ? 1e9 : 1.0;
            double tolA = tol / la, tolB = tol / lb;
            bool onA = ParamAllowed(ta, minA, maxA, tolA);
            bool onB = ParamAllowed(tb, minB, maxB, tolB);
            bool ok = extendMode switch
            {
                "extend_first" => onB,
                "extend_both" => true,
                _ => onA && onB,
            };
            if (ok)
            {
                string kind = (onA && onB) ? "on_both_operands" : "extended";
                outHits.Add(new CurveIntersectionResult(a.P0.Add(da.Scale(ta)), kind, ta, tb));
            }
            return outHits;
        }
        if (!a.IsArc && b.IsArc)
        {
            var d = a.P1.Sub(a.P0);
            double len = d.Norm();
            if (len <= 1e-12) return outHits;
            var f = a.P0.Sub(b.Center);
            double aq = d.Dot(d), bq = 2.0 * f.Dot(d), cq = f.Dot(f) - b.Radius * b.Radius;
            double disc = bq * bq - 4.0 * aq * cq;
            if (disc < -tol * Math.Max(1.0, 4.0 * aq)) return outHits;
            double sqrtD = Math.Sqrt(Math.Max(0.0, disc));
            double[] ts = sqrtD <= tol * Math.Sqrt(aq) ? [-bq / (2.0 * aq)] : [(-bq - sqrtD) / (2.0 * aq), (-bq + sqrtD) / (2.0 * aq)];
            double tolA = tol / len, tolRad = tol / Math.Max(b.Radius, 1.0);
            foreach (double t in ts)
            {
                var pt = a.P0.Add(d.Scale(t));
                double ang = NormAngle0To2Pi(Math.Atan2(pt.Y - b.Center.Y, pt.X - b.Center.X));
                bool onA = ParamAllowed(t, aUnboundedStart ? -1e9 : 0.0, aUnboundedEnd ? 1e9 : 1.0, tolA);
                bool onB = Math.Abs(ArcSweepCcw(b.StartRad, b.EndRad) - Tau) <= 1e-6 || AngleInCcwArc(ang, b.StartRad, b.EndRad, tolRad);
                bool ok = extendMode switch { "extend_first" => onB, "extend_both" => true, _ => onA && onB };
                if (ok)
                {
                    string kind = sqrtD <= tol * Math.Sqrt(aq) ? "tangent" : (onA && onB ? "on_both_operands" : "extended");
                    outHits.Add(new CurveIntersectionResult(pt, kind, t, ang));
                }
            }
            return outHits;
        }
        if (a.IsArc && !b.IsArc)
        {
            foreach (var h in SegIntersections(b, bUnboundedStart, bUnboundedEnd, a, aUnboundedStart, aUnboundedEnd, extendMode == "extend_first" ? "none" : extendMode, tol))
            {
                outHits.Add(new CurveIntersectionResult(h.Point, h.Kind, h.ParamB, h.ParamA));
            }
            return outHits;
        }
        // Arc-Arc
        double dd = a.Center.Dist(b.Center);
        if (dd <= tol || dd > a.Radius + b.Radius + tol || dd < Math.Abs(a.Radius - b.Radius) - tol) return outHits;
        double aa = (a.Radius * a.Radius - b.Radius * b.Radius + dd * dd) / (2.0 * dd);
        double hSq = a.Radius * a.Radius - aa * aa;
        double hh = hSq <= tol * a.Radius ? 0.0 : Math.Sqrt(Math.Max(0.0, hSq));
        var u = b.Center.Sub(a.Center).Scale(1.0 / dd);
        var pMid = a.Center.Add(u.Scale(aa));
        var perp = new Pt2(-u.Y, u.X);
        var cand = hh == 0.0 ? new[] { pMid } : new[] { pMid.Add(perp.Scale(hh)), pMid.Sub(perp.Scale(hh)) };
        double trA = tol / Math.Max(a.Radius, 1.0), trB = tol / Math.Max(b.Radius, 1.0);
        foreach (var pt in cand)
        {
            double angA = NormAngle0To2Pi(Math.Atan2(pt.Y - a.Center.Y, pt.X - a.Center.X));
            double angB = NormAngle0To2Pi(Math.Atan2(pt.Y - b.Center.Y, pt.X - b.Center.X));
            bool onA = Math.Abs(ArcSweepCcw(a.StartRad, a.EndRad) - Tau) <= 1e-6 || AngleInCcwArc(angA, a.StartRad, a.EndRad, trA);
            bool onB = Math.Abs(ArcSweepCcw(b.StartRad, b.EndRad) - Tau) <= 1e-6 || AngleInCcwArc(angB, b.StartRad, b.EndRad, trB);
            if (extendMode == "extend_both" || (onA && onB) || (extendMode == "extend_first" && onB))
            {
                string kind = hh == 0.0 ? "tangent" : (onA && onB ? "on_both_operands" : "extended");
                outHits.Add(new CurveIntersectionResult(pt, kind, angA, angB));
            }
        }
        return outHits;
    }

    public static List<CurveIntersectionResult> ComputeCurveIntersections(Curve2d a, Curve2d b, string extendMode = "none", double tol = 1e-6)
    {
        bool aUs = a is Curve2d.XLine, aUe = a is Curve2d.Ray or Curve2d.XLine;
        bool bUs = b is Curve2d.XLine, bUe = b is Curve2d.Ray or Curve2d.XLine;
        List<AtomicSeg> segsA = a switch
        {
            Curve2d.Ray ra => [AtomicSeg.FromLine(ra.Base, ra.Base.Add(ra.Dir))],
            Curve2d.XLine xa => [AtomicSeg.FromLine(xa.Base, xa.Base.Add(xa.Dir))],
            _ => CurveToSegments(a)
        };
        List<AtomicSeg> segsB = b switch
        {
            Curve2d.Ray rb => [AtomicSeg.FromLine(rb.Base, rb.Base.Add(rb.Dir))],
            Curve2d.XLine xb => [AtomicSeg.FromLine(xb.Base, xb.Base.Add(xb.Dir))],
            _ => CurveToSegments(b)
        };
        var results = new List<CurveIntersectionResult>();
        foreach (var sa in segsA)
        {
            foreach (var sb in segsB)
            {
                foreach (var hit in SegIntersections(sa, aUs, aUe, sb, bUs, bUe, extendMode, tol))
                {
                    if (!results.Any(r => r.Point.Dist(hit.Point) <= Math.Max(tol, 1e-6)))
                    {
                        results.Add(hit);
                    }
                }
            }
        }
        return results;
    }

    public static List<OsnapPointResult> ExtractOsnapPoints(Curve2d curve, IReadOnlyCollection<string> kinds, Pt2? refPoint = null)
    {
        bool Want(string k) => kinds.Count == 0 || kinds.Any(x => string.Equals(x, k, StringComparison.OrdinalIgnoreCase));
        var outPts = new List<OsnapPointResult>();
        switch (curve)
        {
            case Curve2d.Line l:
                if (Want("endpoint")) { outPts.Add(new("endpoint", l.Start, null)); outPts.Add(new("endpoint", l.End, null)); }
                if (Want("midpoint")) { outPts.Add(new("midpoint", new Pt2(0.5 * (l.Start.X + l.End.X), 0.5 * (l.Start.Y + l.End.Y)), Math.Atan2(l.End.Y - l.Start.Y, l.End.X - l.Start.X) * (180.0 / Math.PI))); }
                if (refPoint.HasValue && (Want("nearest") || Want("perpendicular")))
                {
                    var d = l.End.Sub(l.Start);
                    double lenSq = d.Dot(d);
                    if (lenSq > 1e-18)
                    {
                        double tRaw = refPoint.Value.Sub(l.Start).Dot(d) / lenSq;
                        if (Want("nearest")) outPts.Add(new("nearest", l.Start.Add(d.Scale(Math.Clamp(tRaw, 0.0, 1.0))), null));
                        if (Want("perpendicular") && tRaw >= -1e-6 && tRaw <= 1.0 + 1e-6) outPts.Add(new("perpendicular", l.Start.Add(d.Scale(Math.Clamp(tRaw, 0.0, 1.0))), null));
                    }
                }
                break;
            case Curve2d.Circle c:
                if (Want("center")) outPts.Add(new("center", c.Center, null));
                if (Want("quadrant"))
                {
                    outPts.Add(new("quadrant", new Pt2(c.Center.X + c.Radius, c.Center.Y), 90.0));
                    outPts.Add(new("quadrant", new Pt2(c.Center.X, c.Center.Y + c.Radius), 180.0));
                    outPts.Add(new("quadrant", new Pt2(c.Center.X - c.Radius, c.Center.Y), 270.0));
                    outPts.Add(new("quadrant", new Pt2(c.Center.X, c.Center.Y - c.Radius), 0.0));
                }
                if (refPoint.HasValue)
                {
                    double dc = c.Center.Dist(refPoint.Value);
                    if (dc > 1e-12 && Want("nearest"))
                    {
                        var u = refPoint.Value.Sub(c.Center).Scale(1.0 / dc);
                        outPts.Add(new("nearest", c.Center.Add(u.Scale(c.Radius)), null));
                    }
                    if (dc > c.Radius + 1e-9 && Want("tangent"))
                    {
                        double baseA = Math.Atan2(refPoint.Value.Y - c.Center.Y, refPoint.Value.X - c.Center.X);
                        double alpha = Math.Acos(Math.Clamp(c.Radius / dc, -1.0, 1.0));
                        foreach (double ang in new[] { baseA + alpha, baseA - alpha })
                        {
                            outPts.Add(new("tangent", new Pt2(c.Center.X + c.Radius * Math.Cos(ang), c.Center.Y + c.Radius * Math.Sin(ang)), NormAngle0To2Pi(ang + Math.PI * 0.5) * (180.0 / Math.PI)));
                        }
                    }
                }
                break;
            case Curve2d.Arc a:
                if (Want("center")) outPts.Add(new("center", a.Center, null));
                if (Want("endpoint"))
                {
                    outPts.Add(new("endpoint", new Pt2(a.Center.X + a.Radius * Math.Cos(a.StartAngleRad), a.Center.Y + a.Radius * Math.Sin(a.StartAngleRad)), null));
                    outPts.Add(new("endpoint", new Pt2(a.Center.X + a.Radius * Math.Cos(a.EndAngleRad), a.Center.Y + a.Radius * Math.Sin(a.EndAngleRad)), null));
                }
                if (Want("midpoint"))
                {
                    double mid = a.StartAngleRad + 0.5 * ArcSweepCcw(a.StartAngleRad, a.EndAngleRad);
                    outPts.Add(new("midpoint", new Pt2(a.Center.X + a.Radius * Math.Cos(mid), a.Center.Y + a.Radius * Math.Sin(mid)), NormAngle0To2Pi(mid + Math.PI * 0.5) * (180.0 / Math.PI)));
                }
                break;
            case Curve2d.LwPolyline p:
                foreach (var seg in PolylineToAtomicCurves(p.Vertices, p.Closed))
                {
                    outPts.AddRange(ExtractOsnapPoints(seg, kinds, refPoint));
                }
                break;
            case Curve2d.Ellipse e:
                if (Want("center")) outPts.Add(new("center", e.Center, null));
                if (Want("quadrant"))
                {
                    var maj = e.MajorAxis;
                    var min = new Pt2(-maj.Y * e.RadiusRatio, maj.X * e.RadiusRatio);
                    outPts.Add(new("quadrant", e.Center.Add(maj), null));
                    outPts.Add(new("quadrant", e.Center.Add(min), null));
                    outPts.Add(new("quadrant", e.Center.Sub(maj), null));
                    outPts.Add(new("quadrant", e.Center.Sub(min), null));
                }
                break;
            case Curve2d.Ray r when Want("endpoint"):
                outPts.Add(new("endpoint", r.Base, null));
                break;
            case Curve2d.Spline s when Want("endpoint"):
                var pts = s.FitPoints.Count >= 2 ? s.FitPoints : s.ControlPoints;
                if (pts.Count >= 2 && !s.Closed)
                {
                    outPts.Add(new("endpoint", pts[0], null));
                    outPts.Add(new("endpoint", pts[^1], null));
                }
                break;
        }
        return outPts;
    }

    public static double CurveLength(Curve2d curve) => curve switch
    {
        Curve2d.Line l => l.Start.Dist(l.End),
        Curve2d.Circle c => Tau * c.Radius,
        Curve2d.Arc a => a.Radius * ArcSweepCcw(a.StartAngleRad, a.EndAngleRad),
        Curve2d.LwPolyline p => PolylineToAtomicCurves(p.Vertices, p.Closed).Sum(CurveLength),
        _ => 0.0
    };

    public static (Pt2 Pt, double TangentDeg) CurvePointAndTangentAtDist(Curve2d curve, double dist)
    {
        switch (curve)
        {
            case Curve2d.Line l:
                var d = l.End.Sub(l.Start);
                double len = d.Norm();
                if (len <= 1e-12) throw new InvalidOperationException("Target curve has zero length.");
                double t = Math.Clamp(dist / len, 0.0, 1.0);
                return (l.Start.Add(d.Scale(t)), Math.Atan2(d.Y, d.X) * (180.0 / Math.PI));
            case Curve2d.Circle c:
                double ang = NormAngle0To2Pi(dist / c.Radius);
                return (new Pt2(c.Center.X + c.Radius * Math.Cos(ang), c.Center.Y + c.Radius * Math.Sin(ang)), (ang + Math.PI * 0.5) * (180.0 / Math.PI));
            case Curve2d.Arc a:
                double sweep = ArcSweepCcw(a.StartAngleRad, a.EndAngleRad);
                double aa = a.StartAngleRad + Math.Clamp(dist / a.Radius, 0.0, sweep);
                return (new Pt2(a.Center.X + a.Radius * Math.Cos(aa), a.Center.Y + a.Radius * Math.Sin(aa)), (aa + Math.PI * 0.5) * (180.0 / Math.PI));
            case Curve2d.LwPolyline p:
                var segs = PolylineToAtomicCurves(p.Vertices, p.Closed);
                double rem = Math.Max(0.0, dist);
                for (int i = 0; i < segs.Count; i++)
                {
                    double sl = CurveLength(segs[i]);
                    if (rem <= sl + 1e-9 || i + 1 == segs.Count) return CurvePointAndTangentAtDist(segs[i], Math.Min(rem, sl));
                    rem -= sl;
                }
                throw new InvalidOperationException("Empty polyline.");
            default:
                throw new InvalidOperationException("Divide/measure supports LINE, ARC, CIRCLE, LWPOLYLINE.");
        }
    }

    public static List<(Pt2 Pt, double TangentDeg)> ComputeDivideOrMeasurePoints(Curve2d curve, int? equalSegments, double? spacing)
    {
        double total = CurveLength(curve);
        if (total <= 1e-9) throw new InvalidOperationException("Target curve has zero length.");
        bool isClosed = curve is Curve2d.Circle or Curve2d.LwPolyline { Closed: true };
        var outPts = new List<(Pt2, double)>();
        if (equalSegments.HasValue)
        {
            int n = equalSegments.Value;
            if (n < 2) throw new InvalidOperationException("equal_segments must be >= 2.");
            double step = total / n;
            int limit = isClosed ? n : n - 1;
            for (int i = 1; i <= limit; i++) outPts.Add(CurvePointAndTangentAtDist(curve, i * step));
        }
        else if (spacing.HasValue)
        {
            double sp = spacing.Value;
            if (!double.IsFinite(sp) || sp <= 1e-9) throw new InvalidOperationException("spacing must be > 0.");
            double d = sp;
            while (d < total - 1e-9)
            {
                if (outPts.Count >= 5000) throw new InvalidOperationException("measure spacing exceeds 5000 points.");
                outPts.Add(CurvePointAndTangentAtDist(curve, d));
                d += sp;
            }
        }
        else
        {
            throw new InvalidOperationException("Specify equal_segments or spacing.");
        }
        if (outPts.Count == 0) throw new InvalidOperationException("spacing exceeds curve length.");
        return outPts;
    }

    public static TrimResult TrimCurve(Curve2d target, IReadOnlyList<Curve2d> cutters, Pt2 pick, double tol = 1e-6)
    {
        if (target is Curve2d.Line l)
        {
            var d = l.End.Sub(l.Start);
            double len = d.Norm();
            if (len <= 1e-12) throw new InvalidOperationException("Degenerate LINE.");
            var u = d.Scale(1.0 / len);
            double tPick = Math.Clamp(pick.Sub(l.Start).Dot(u) / len, 0.0, 1.0);
            var ts = new List<double> { 0.0, 1.0 };
            foreach (var c in cutters)
            {
                foreach (var hit in ComputeCurveIntersections(target, c, "none", tol))
                {
                    double th = hit.Point.Sub(l.Start).Dot(u) / len;
                    if (th > 1e-6 && th < 1.0 - 1e-6) ts.Add(th);
                }
            }
            ts.Sort();
            var dedup = new List<double>();
            foreach (double v in ts)
            {
                if (dedup.Count == 0 || Math.Abs(v - dedup[^1]) > 1e-6) dedup.Add(v);
            }
            if (dedup.Count <= 2) throw new InvalidOperationException("No interior cutting intersection on LINE.");
            int segIdx = -1;
            for (int i = 0; i + 1 < dedup.Count; i++)
            {
                if (tPick >= dedup[i] - 1e-9 && tPick <= dedup[i + 1] + 1e-9) { segIdx = i; break; }
            }
            if (segIdx < 0) segIdx = 0;
            if (segIdx == 0)
            {
                double t0 = dedup[1];
                return new TrimResult.Modified(new Curve2d.Line(l.Start.Add(d.Scale(t0)), l.End));
            }
            if (segIdx + 1 == dedup.Count - 1)
            {
                double t1 = dedup[segIdx];
                return new TrimResult.Modified(new Curve2d.Line(l.Start, l.Start.Add(d.Scale(t1))));
            }
            return new TrimResult.Split([
                new Curve2d.Line(l.Start, l.Start.Add(d.Scale(dedup[segIdx]))),
                new Curve2d.Line(l.Start.Add(d.Scale(dedup[segIdx + 1])), l.End)
            ]);
        }
        if (target is Curve2d.Circle c0)
        {
            var angles = new List<double>();
            foreach (var c in cutters)
            {
                foreach (var hit in ComputeCurveIntersections(target, c, "none", tol))
                {
                    angles.Add(NormAngle0To2Pi(Math.Atan2(hit.Point.Y - c0.Center.Y, hit.Point.X - c0.Center.X)));
                }
            }
            angles.Sort();
            var dedup = new List<double>();
            foreach (double a in angles)
            {
                if (dedup.Count == 0 || Math.Abs(a - dedup[^1]) > 1e-6) dedup.Add(a);
            }
            if (dedup.Count >= 2 && Math.Abs(dedup[^1] - dedup[0] - Tau) <= 1e-6) dedup.RemoveAt(dedup.Count - 1);
            if (dedup.Count < 2) throw new InvalidOperationException("Trimming a CIRCLE requires >= 2 intersections.");
            double pAng = NormAngle0To2Pi(Math.Atan2(pick.Y - c0.Center.Y, pick.X - c0.Center.X));
            int removeIdx = 0;
            for (int i = 0; i < dedup.Count; i++)
            {
                if (AngleInCcwArc(pAng, dedup[i], dedup[(i + 1) % dedup.Count], 1e-6)) { removeIdx = i; break; }
            }
            if (dedup.Count == 2)
            {
                return new TrimResult.Modified(new Curve2d.Arc(c0.Center, c0.Radius, dedup[(removeIdx + 1) % 2], dedup[removeIdx]));
            }
            var parts = new List<Curve2d>();
            for (int i = 0; i < dedup.Count; i++)
            {
                if (i != removeIdx) parts.Add(new Curve2d.Arc(c0.Center, c0.Radius, dedup[i], dedup[(i + 1) % dedup.Count]));
            }
            return new TrimResult.Split(parts);
        }
        if (target is Curve2d.Arc a0)
        {
            double sweep = ArcSweepCcw(a0.StartAngleRad, a0.EndAngleRad);
            var rels = new List<double> { 0.0, sweep };
            foreach (var c in cutters)
            {
                foreach (var hit in ComputeCurveIntersections(target, c, "none", tol))
                {
                    double r = NormAngle0To2Pi(Math.Atan2(hit.Point.Y - a0.Center.Y, hit.Point.X - a0.Center.X) - a0.StartAngleRad);
                    if (r > 1e-5 && r < sweep - 1e-5) rels.Add(r);
                }
            }
            rels.Sort();
            var dedup = new List<double>();
            foreach (double r in rels)
            {
                if (dedup.Count == 0 || Math.Abs(r - dedup[^1]) > 1e-5) dedup.Add(r);
            }
            if (dedup.Count <= 2) throw new InvalidOperationException("No interior cutting intersection on ARC.");
            double rPick = Math.Clamp(NormAngle0To2Pi(Math.Atan2(pick.Y - a0.Center.Y, pick.X - a0.Center.X) - a0.StartAngleRad), 0.0, sweep);
            int rem = 0;
            for (int i = 0; i + 1 < dedup.Count; i++)
            {
                if (rPick >= dedup[i] - 1e-6 && rPick <= dedup[i + 1] + 1e-6) { rem = i; break; }
            }
            if (rem == 0) return new TrimResult.Modified(new Curve2d.Arc(a0.Center, a0.Radius, NormAngle0To2Pi(a0.StartAngleRad + dedup[1]), a0.EndAngleRad));
            if (rem + 1 == dedup.Count - 1) return new TrimResult.Modified(new Curve2d.Arc(a0.Center, a0.Radius, a0.StartAngleRad, NormAngle0To2Pi(a0.StartAngleRad + dedup[rem])));
            return new TrimResult.Split([
                new Curve2d.Arc(a0.Center, a0.Radius, a0.StartAngleRad, NormAngle0To2Pi(a0.StartAngleRad + dedup[rem])),
                new Curve2d.Arc(a0.Center, a0.Radius, NormAngle0To2Pi(a0.StartAngleRad + dedup[rem + 1]), a0.EndAngleRad)
            ]);
        }
        throw new InvalidOperationException("Trim supports LINE, CIRCLE, and ARC.");
    }

    public static Curve2d ExtendCurve(Curve2d target, IReadOnlyList<Curve2d> boundaries, string selector, Pt2? pick, double tol = 1e-6)
    {
        if (target is Curve2d.Line l)
        {
            var d = l.End.Sub(l.Start);
            double len = d.Norm();
            if (len <= 1e-12) throw new InvalidOperationException("Degenerate LINE.");
            var u = d.Scale(1.0 / len);
            bool extStart = selector switch
            {
                "start" => true,
                "end" => false,
                _ => pick.HasValue && pick.Value.Dist(l.Start) < pick.Value.Dist(l.End)
            };
            double? bestDist = null;
            Pt2 bestPt = default;
            var infLine = new Curve2d.XLine(l.Start, u);
            foreach (var b in boundaries)
            {
                foreach (var hit in ComputeCurveIntersections(infLine, b, "none", tol))
                {
                    double t = hit.Point.Sub(l.Start).Dot(u) / len;
                    if (extStart && t < -1e-6)
                    {
                        double dist = -t * len;
                        if (!bestDist.HasValue || dist < bestDist.Value) { bestDist = dist; bestPt = hit.Point; }
                    }
                    else if (!extStart && t > 1.0 + 1e-6)
                    {
                        double dist = (t - 1.0) * len;
                        if (!bestDist.HasValue || dist < bestDist.Value) { bestDist = dist; bestPt = hit.Point; }
                    }
                }
            }
            if (!bestDist.HasValue) throw new InvalidOperationException("No forward boundary intersection to extend LINE.");
            return extStart ? new Curve2d.Line(bestPt, l.End) : new Curve2d.Line(l.Start, bestPt);
        }
        if (target is Curve2d.Arc a)
        {
            double sweep = ArcSweepCcw(a.StartAngleRad, a.EndAngleRad);
            Pt2 pS = new(a.Center.X + a.Radius * Math.Cos(a.StartAngleRad), a.Center.Y + a.Radius * Math.Sin(a.StartAngleRad));
            Pt2 pE = new(a.Center.X + a.Radius * Math.Cos(a.EndAngleRad), a.Center.Y + a.Radius * Math.Sin(a.EndAngleRad));
            bool extStart = selector switch { "start" => true, "end" => false, _ => pick.HasValue && pick.Value.Dist(pS) < pick.Value.Dist(pE) };
            var fullCircle = new Curve2d.Circle(a.Center, a.Radius);
            double? bestDelta = null;
            double bestAng = 0.0;
            foreach (var b in boundaries)
            {
                foreach (var hit in ComputeCurveIntersections(fullCircle, b, "none", tol))
                {
                    double ang = NormAngle0To2Pi(Math.Atan2(hit.Point.Y - a.Center.Y, hit.Point.X - a.Center.X));
                    if (AngleInCcwArc(ang, a.StartAngleRad, a.EndAngleRad, 1e-6)) continue;
                    double delta = extStart ? NormAngle0To2Pi(a.StartAngleRad - ang) : NormAngle0To2Pi(ang - a.EndAngleRad);
                    if (delta > 1e-6 && delta < Tau - sweep - 1e-6 && (!bestDelta.HasValue || delta < bestDelta.Value))
                    {
                        bestDelta = delta; bestAng = ang;
                    }
                }
            }
            if (!bestDelta.HasValue) throw new InvalidOperationException("No boundary intersection along ARC.");
            return extStart ? new Curve2d.Arc(a.Center, a.Radius, bestAng, a.EndAngleRad) : new Curve2d.Arc(a.Center, a.Radius, a.StartAngleRad, bestAng);
        }
        throw new InvalidOperationException("Extend supports LINE and ARC.");
    }

    private static Pt2 PickCornerRayUnit(Pt2 p0, Pt2 p1, Pt2 pInt, Pt2? pick)
    {
        if (pick.HasValue)
        {
            var vp = pick.Value.Sub(pInt);
            double np = vp.Norm();
            if (np > 1e-9)
            {
                var d = p1.Sub(p0);
                var ud = d.Scale(1.0 / d.Norm());
                return vp.Dot(ud) >= 0.0 ? ud : new Pt2(-ud.X, -ud.Y);
            }
        }
        double d0 = p0.Dist(pInt), d1 = p1.Dist(pInt);
        var far = d0 >= d1 ? p0 : p1;
        var df = far.Sub(pInt);
        return df.Scale(1.0 / df.Norm());
    }

    private static Pt2 KeptFarEndpoint(Pt2 p0, Pt2 p1, Pt2 pInt, Pt2 rayUnit)
    {
        double dot0 = p0.Sub(pInt).Dot(rayUnit);
        double dot1 = p1.Sub(pInt).Dot(rayUnit);
        return dot0 >= dot1 ? p0 : p1;
    }

    public static FilletResult FilletLines(Pt2 s1, Pt2 e1, Pt2 s2, Pt2 e2, double radius, bool trimInputs, Pt2? p1, Pt2? p2, double tol = 1e-6)
    {
        var d1 = e1.Sub(s1); var d2 = e2.Sub(s2);
        double l1 = d1.Norm(), l2 = d2.Norm();
        double denom = d1.Cross(d2);
        if (Math.Abs(denom) <= 1e-10 * l1 * l2) throw new InvalidOperationException("Cannot fillet parallel lines.");
        double t = s2.Sub(s1).Cross(d2) / denom;
        var pInt = s1.Add(d1.Scale(t));
        var u1 = PickCornerRayUnit(s1, e1, pInt, p1);
        var u2 = PickCornerRayUnit(s2, e2, pInt, p2);
        double alpha = Math.Acos(Math.Clamp(u1.Dot(u2), -0.9999999999, 0.9999999999));
        double setback = radius <= tol ? 0.0 : radius / Math.Tan(0.5 * alpha);
        var t1 = pInt.Add(u1.Scale(setback));
        var t2 = pInt.Add(u2.Scale(setback));
        var far1 = KeptFarEndpoint(s1, e1, pInt, u1);
        var far2 = KeptFarEndpoint(s2, e2, pInt, u2);
        (Pt2, Pt2)? tr1 = null, tr2 = null;
        if (trimInputs)
        {
            if (far1.Dist(t1) > 1e-6) tr1 = s1.Dist(far1) <= e1.Dist(far1) ? (far1, t1) : (t1, far1);
            if (far2.Dist(t2) > 1e-6) tr2 = s2.Dist(far2) <= e2.Dist(far2) ? (far2, t2) : (t2, far2);
        }
        Curve2d.Arc? arc = null;
        if (radius > tol)
        {
            var bis = u1.Add(u2);
            double bn = bis.Norm();
            var bUnit = bis.Scale(1.0 / bn);
            var center = pInt.Add(bUnit.Scale(radius / Math.Sin(0.5 * alpha)));
            double a1 = NormAngle0To2Pi(Math.Atan2(t1.Y - center.Y, t1.X - center.X));
            double a2 = NormAngle0To2Pi(Math.Atan2(t2.Y - center.Y, t2.X - center.X));
            double ccw12 = NormAngle0To2Pi(a2 - a1);
            (double sa, double ea) = ccw12 <= Math.PI ? (a1, a2) : (a2, a1);
            arc = new Curve2d.Arc(center, radius, sa, ea);
        }
        return new FilletResult(pInt, tr1, tr2, arc);
    }

    public static ChamferResult ChamferLines(Pt2 s1, Pt2 e1, Pt2 s2, Pt2 e2, double dist1, double dist2, bool trimInputs, Pt2? p1, Pt2? p2)
    {
        var d1 = e1.Sub(s1); var d2 = e2.Sub(s2);
        double l1 = d1.Norm(), l2 = d2.Norm();
        double denom = d1.Cross(d2);
        if (Math.Abs(denom) <= 1e-10 * l1 * l2) throw new InvalidOperationException("Cannot chamfer parallel lines.");
        double t = s2.Sub(s1).Cross(d2) / denom;
        var pInt = s1.Add(d1.Scale(t));
        var u1 = PickCornerRayUnit(s1, e1, pInt, p1);
        var u2 = PickCornerRayUnit(s2, e2, pInt, p2);
        var c1 = pInt.Add(u1.Scale(dist1));
        var c2 = pInt.Add(u2.Scale(dist2));
        var far1 = KeptFarEndpoint(s1, e1, pInt, u1);
        var far2 = KeptFarEndpoint(s2, e2, pInt, u2);
        (Pt2, Pt2)? tr1 = null, tr2 = null;
        if (trimInputs)
        {
            tr1 = s1.Dist(far1) <= e1.Dist(far1) ? (far1, c1) : (c1, far1);
            tr2 = s2.Dist(far2) <= e2.Dist(far2) ? (far2, c2) : (c2, far2);
        }
        return new ChamferResult(pInt, tr1, tr2, (c1, c2));
    }

    public static List<Vertex2d> FilletPolyline(IReadOnlyList<Vertex2d> vertices, bool closed, double radius, double tol = 1e-6)
    {
        if (vertices.Count < 3) throw new InvalidOperationException("Polyline fillet requires >= 3 vertices.");
        if (radius <= tol) return vertices.Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList();
        int n = vertices.Count;
        var outList = new List<Vertex2d>();
        if (!closed) outList.Add(new Vertex2d(vertices[0].X, vertices[0].Y, 0.0));
        int startI = closed ? 0 : 1, endI = closed ? n : n - 1;
        for (int i = startI; i < endI; i++)
        {
            var prev = vertices[(i + n - 1) % n];
            var curr = vertices[i];
            var next = vertices[(i + 1) % n];
            var res = FilletLines(new Pt2(prev.X, prev.Y), new Pt2(curr.X, curr.Y), new Pt2(curr.X, curr.Y), new Pt2(next.X, next.Y), radius, true, null, null, tol);
            var t1 = res.FirstTrimmed?.End ?? new Pt2(curr.X, curr.Y);
            var t2 = res.SecondTrimmed?.Start ?? new Pt2(curr.X, curr.Y);
            double cross = new Pt2(curr.X - prev.X, curr.Y - prev.Y).Cross(new Pt2(next.X - curr.X, next.Y - curr.Y));
            double bulgeAbs = res.FilletArc is not null ? Math.Tan(0.25 * ArcSweepCcw(res.FilletArc.StartAngleRad, res.FilletArc.EndAngleRad)) : 0.0;
            outList.Add(new Vertex2d(t1.X, t1.Y, cross >= 0 ? bulgeAbs : -bulgeAbs));
            outList.Add(new Vertex2d(t2.X, t2.Y, 0.0));
        }
        if (!closed) outList.Add(new Vertex2d(vertices[n - 1].X, vertices[n - 1].Y, 0.0));
        return outList;
    }

    public static (List<Vertex2d> Vertices, bool Closed) JoinCurvesToPolyline(IReadOnlyList<Curve2d> curves, double fuzzTol)
    {
        var chains = new List<List<Vertex2d>>();
        foreach (var c in curves)
        {
            switch (c)
            {
                case Curve2d.Line l:
                    chains.Add([new(l.Start.X, l.Start.Y), new(l.End.X, l.End.Y)]);
                    break;
                case Curve2d.Arc a:
                    double b = Math.Tan(0.25 * ArcSweepCcw(a.StartAngleRad, a.EndAngleRad));
                    chains.Add([
                        new(a.Center.X + a.Radius * Math.Cos(a.StartAngleRad), a.Center.Y + a.Radius * Math.Sin(a.StartAngleRad), b),
                        new(a.Center.X + a.Radius * Math.Cos(a.EndAngleRad), a.Center.Y + a.Radius * Math.Sin(a.EndAngleRad), 0.0)
                    ]);
                    break;
                case Curve2d.LwPolyline p when !p.Closed && p.Vertices.Count >= 2:
                    chains.Add(p.Vertices.Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList());
                    break;
                default:
                    throw new InvalidOperationException("Join supports LINE, ARC, and open LWPOLYLINE.");
            }
        }
        var current = chains[0];
        var used = new bool[chains.Count];
        used[0] = true;
        for (int iter = 1; iter < chains.Count; iter++)
        {
            var curHead = new Pt2(current[0].X, current[0].Y);
            var curTail = new Pt2(current[^1].X, current[^1].Y);
            int? bestIdx = null;
            bool reverseSeg = false, prepend = false;
            double bestD = double.PositiveInfinity;
            for (int i = 1; i < chains.Count; i++)
            {
                if (used[i]) continue;
                var h = new Pt2(chains[i][0].X, chains[i][0].Y);
                var t = new Pt2(chains[i][^1].X, chains[i][^1].Y);
                if (curTail.Dist(h) < bestD) { bestD = curTail.Dist(h); bestIdx = i; reverseSeg = false; prepend = false; }
                if (curTail.Dist(t) < bestD) { bestD = curTail.Dist(t); bestIdx = i; reverseSeg = true; prepend = false; }
                if (curHead.Dist(t) < bestD) { bestD = curHead.Dist(t); bestIdx = i; reverseSeg = false; prepend = true; }
                if (curHead.Dist(h) < bestD) { bestD = curHead.Dist(h); bestIdx = i; reverseSeg = true; prepend = true; }
            }
            if (!bestIdx.HasValue || bestD > fuzzTol) throw new InvalidOperationException($"Gap {bestD:G4} exceeds fuzz_tolerance {fuzzTol:G4}.");
            used[bestIdx.Value] = true;
            var seg = reverseSeg ? ReversePolylineVertices(chains[bestIdx.Value]) : chains[bestIdx.Value];
            if (prepend)
            {
                current[0] = new Vertex2d(seg[^1].X, seg[^1].Y, current[0].Bulge);
                var combined = seg.Take(seg.Count - 1).ToList();
                combined.AddRange(current);
                current = combined;
            }
            else
            {
                current[^1] = new Vertex2d(current[^1].X, current[^1].Y, seg[0].Bulge);
                current.AddRange(seg.Skip(1));
            }
        }
        bool closed = current.Count >= 3 && new Pt2(current[0].X, current[0].Y).Dist(new Pt2(current[^1].X, current[^1].Y)) <= fuzzTol;
        if (closed)
        {
            current[^1].X = current[0].X;
            current[^1].Y = current[0].Y;
            // For LWPOLYLINE, drop duplicate closing vertex while preserving penultimate bulge.
            if (current.Count > 3 && new Pt2(current[0].X, current[0].Y).Dist(new Pt2(current[^1].X, current[^1].Y)) <= 1e-12)
            {
                current.RemoveAt(current.Count - 1);
            }
        }
        return (current, closed);
    }

    public static List<Curve2d> BreakCurve(Curve2d target, Pt2 p1, Pt2? p2, double tol = 1e-6)
    {
        var p2Eff = p2 ?? p1;
        bool single = p1.Dist(p2Eff) <= Math.Max(tol, 1e-6);
        switch (target)
        {
            case Curve2d.Line l:
                var d = l.End.Sub(l.Start);
                double len = d.Norm();
                var u = d.Scale(1.0 / len);
                double t1 = Math.Clamp(p1.Sub(l.Start).Dot(u) / len, 0.0, 1.0);
                double t2 = Math.Clamp(p2Eff.Sub(l.Start).Dot(u) / len, 0.0, 1.0);
                double tmin = Math.Min(t1, t2), tmax = Math.Max(t1, t2);
                if (single)
                {
                    if (tmin <= 1e-6 || tmin >= 1.0 - 1e-6) throw new InvalidOperationException("Split point must lie inside LINE.");
                    var pm = l.Start.Add(d.Scale(tmin));
                    return [new Curve2d.Line(l.Start, pm), new Curve2d.Line(pm, l.End)];
                }
                var outLines = new List<Curve2d>();
                if (tmin > 1e-6) outLines.Add(new Curve2d.Line(l.Start, l.Start.Add(d.Scale(tmin))));
                if (tmax < 1.0 - 1e-6) outLines.Add(new Curve2d.Line(l.Start.Add(d.Scale(tmax)), l.End));
                if (outLines.Count == 0) throw new InvalidOperationException("Break consumes entire LINE.");
                return outLines;
            case Curve2d.Circle c:
                if (single) throw new InvalidOperationException("Breaking CIRCLE requires two distinct points.");
                double a1 = NormAngle0To2Pi(Math.Atan2(p1.Y - c.Center.Y, p1.X - c.Center.X));
                double a2 = NormAngle0To2Pi(Math.Atan2(p2Eff.Y - c.Center.Y, p2Eff.X - c.Center.X));
                if (Math.Abs(a1 - a2) <= 1e-6) throw new InvalidOperationException("Break points on CIRCLE coincide.");
                return [new Curve2d.Arc(c.Center, c.Radius, a2, a1)];
            case Curve2d.Arc a:
                double sweep = ArcSweepCcw(a.StartAngleRad, a.EndAngleRad);
                double r1 = NormAngle0To2Pi(Math.Atan2(p1.Y - a.Center.Y, p1.X - a.Center.X) - a.StartAngleRad);
                double r2 = NormAngle0To2Pi(Math.Atan2(p2Eff.Y - a.Center.Y, p2Eff.X - a.Center.X) - a.StartAngleRad);
                if (single)
                {
                    if (r1 <= 1e-6 || r1 >= sweep - 1e-6) throw new InvalidOperationException("Split point outside ARC.");
                    double am = NormAngle0To2Pi(a.StartAngleRad + r1);
                    return [new Curve2d.Arc(a.Center, a.Radius, a.StartAngleRad, am), new Curve2d.Arc(a.Center, a.Radius, am, a.EndAngleRad)];
                }
                double rm = Math.Min(r1, r2), rx = Math.Max(r1, r2);
                var outArcs = new List<Curve2d>();
                if (rm > 1e-6) outArcs.Add(new Curve2d.Arc(a.Center, a.Radius, a.StartAngleRad, NormAngle0To2Pi(a.StartAngleRad + rm)));
                if (rx < sweep - 1e-6) outArcs.Add(new Curve2d.Arc(a.Center, a.Radius, NormAngle0To2Pi(a.StartAngleRad + rx), a.EndAngleRad));
                if (outArcs.Count == 0) throw new InvalidOperationException("Break consumes entire ARC.");
                return outArcs;
            default:
                throw new InvalidOperationException("Break/split supports LINE, ARC, CIRCLE.");
        }
    }

    public static List<Vertex2d> ReversePolylineVertices(IReadOnlyList<Vertex2d> vertices)
    {
        var rev = new List<Vertex2d>(vertices.Count);
        for (int i = vertices.Count - 1; i >= 0; i--)
        {
            double bulge = i > 0 ? -vertices[i - 1].Bulge : 0.0;
            rev.Add(new Vertex2d(vertices[i].X, vertices[i].Y, bulge));
        }
        return rev;
    }

    private static double PerpDist(Pt2 p, Pt2 a, Pt2 b)
    {
        var d = b.Sub(a);
        double len = d.Norm();
        return len <= 1e-12 ? p.Dist(a) : Math.Abs(d.Cross(p.Sub(a)) / len);
    }

    private static void RdpRange(IReadOnlyList<Vertex2d> pts, double eps, bool[] keep, int lo, int hi)
    {
        if (hi <= lo + 1) return;
        var a = new Pt2(pts[lo].X, pts[lo].Y);
        var b = new Pt2(pts[hi].X, pts[hi].Y);
        double maxD = -1.0;
        int best = lo;
        for (int i = lo + 1; i < hi; i++)
        {
            double d = PerpDist(new Pt2(pts[i].X, pts[i].Y), a, b);
            if (d > maxD) { maxD = d; best = i; }
        }
        if (maxD > eps)
        {
            keep[best] = true;
            RdpRange(pts, eps, keep, lo, best);
            RdpRange(pts, eps, keep, best, hi);
        }
    }

    public static List<Vertex2d> SimplifyPolylineRdp(IReadOnlyList<Vertex2d> vertices, bool closed, double tolerance)
    {
        if (vertices.Any(v => Math.Abs(v.Bulge) > 1e-9)) throw new InvalidOperationException("Simplify supports straight-segment LWPOLYLINE only.");
        if (vertices.Count <= 2) return vertices.Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList();
        var keep = new bool[vertices.Count];
        keep[0] = true; keep[^1] = true;
        RdpRange(vertices, tolerance, keep, 0, vertices.Count - 1);
        var res = vertices.Where((_, i) => keep[i]).Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList();
        return closed && res.Count < 3 ? vertices.Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList() : res;
    }

    public static List<(double Dx, double Dy)> ComputeRectangularArrayOffsets(int rows, int cols, double rowSpacing, double colSpacing, double gridAngleDeg)
    {
        double rad = gridAngleDeg * (Math.PI / 180.0);
        double s = Math.Sin(rad), c = Math.Cos(rad);
        var outList = new List<(double, double)>(rows * cols - 1);
        for (int r = 0; r < rows; r++)
        {
            for (int col = 0; col < cols; col++)
            {
                if (r == 0 && col == 0) continue;
                double lx = col * colSpacing, ly = r * rowSpacing;
                outList.Add((lx * c - ly * s, lx * s + ly * c));
            }
        }
        return outList;
    }

    public static List<(double OrbitDeg, double ItemRotationDeg)> ComputePolarArrayAngles(int itemCount, double fillAngleDeg, bool rotateItems)
    {
        bool full = Math.Abs(Math.Abs(fillAngleDeg) - 360.0) <= 1e-6;
        double step = full ? fillAngleDeg / itemCount : fillAngleDeg / (itemCount - 1);
        var outList = new List<(double, double)>(itemCount - 1);
        for (int i = 1; i < itemCount; i++)
        {
            double ang = i * step;
            outList.Add((ang, rotateItems ? ang : 0.0));
        }
        return outList;
    }

    private static bool CanonicalCurveMatch(Curve2d a, Curve2d b, double tol) => (a, b) switch
    {
        (Curve2d.Line la, Curve2d.Line lb) => (la.Start.Dist(lb.Start) <= tol && la.End.Dist(lb.End) <= tol) || (la.Start.Dist(lb.End) <= tol && la.End.Dist(lb.Start) <= tol),
        (Curve2d.Circle ca, Curve2d.Circle cb) => ca.Center.Dist(cb.Center) <= tol && Math.Abs(ca.Radius - cb.Radius) <= tol,
        (Curve2d.Arc aa, Curve2d.Arc ab) => aa.Center.Dist(ab.Center) <= tol && Math.Abs(aa.Radius - ab.Radius) <= tol && NormAngle0To2Pi(aa.StartAngleRad - ab.StartAngleRad) <= tol / Math.Max(aa.Radius, 1.0) && NormAngle0To2Pi(aa.EndAngleRad - ab.EndAngleRad) <= tol / Math.Max(aa.Radius, 1.0),
        (Curve2d.LwPolyline pa, Curve2d.LwPolyline pb) when pa.Closed == pb.Closed && pa.Vertices.Count == pb.Vertices.Count =>
            pa.Vertices.Zip(pb.Vertices).All(p => new Pt2(p.First.X, p.First.Y).Dist(new Pt2(p.Second.X, p.Second.Y)) <= tol && Math.Abs(p.First.Bulge - p.Second.Bulge) <= 1e-5),
        _ => false
    };

    public static TopologyAuditResult AuditTopology(IReadOnlyList<AuditEntityInput> entities, double dupTol, double gapMinTol, double gapMaxThresh, double overshootMaxLen, bool checkCollisions, int maxFindings)
    {
        var rep = new TopologyAuditResult();
        var dupErase = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var absorbed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        for (int i = 0; i < entities.Count; i++)
        {
            var ei = entities[i];
            if (ei.Curve is null)
            {
                if (ei.Bbox.HasValue) rep.EvaluatedCount++; else rep.SkippedCount++;
                continue;
            }
            rep.EvaluatedCount++;
            for (int j = i + 1; j < entities.Count; j++)
            {
                var ej = entities[j];
                if (ej.Curve is null || !string.Equals(ei.Layer, ej.Layer, StringComparison.OrdinalIgnoreCase)) continue;
                if (ei.EntityType == ej.EntityType && CanonicalCurveMatch(ei.Curve, ej.Curve, dupTol))
                {
                    dupErase.Add(ej.Handle);
                    if (rep.DuplicatePairs.Count < maxFindings)
                    {
                        rep.DuplicatePairs.Add(new AutoCadTopologyDuplicateDto
                        {
                            HandleA = ei.Handle, HandleB = ej.Handle, EntityType = ei.EntityType, Layer = ei.Layer,
                            OverlapLength = CurveLength(ei.Curve), Detail = "exact_duplicate"
                        });
                    }
                    continue;
                }
                if (ei.Curve is Curve2d.Line la && ej.Curve is Curve2d.Line lb)
                {
                    var da = la.End.Sub(la.Start); var db = lb.End.Sub(lb.Start);
                    double lenA = da.Norm(), lenB = db.Norm();
                    if (lenA <= 1e-9 || lenB <= 1e-9) continue;
                    var ua = da.Scale(1.0 / lenA); var ub = db.Scale(1.0 / lenB);
                    if (Math.Abs(ua.Cross(ub)) <= 1e-6 && Math.Abs(ua.Cross(lb.Start.Sub(la.Start))) <= dupTol)
                    {
                        double tb0 = lb.Start.Sub(la.Start).Dot(ua), tb1 = lb.End.Sub(la.Start).Dot(ua);
                        double minB = Math.Min(tb0, tb1), maxB = Math.Max(tb0, tb1);
                        double ov = Math.Min(lenA, maxB) - Math.Max(0.0, minB);
                        if (ov > dupTol)
                        {
                            if (rep.CollinearOverlapPairs.Count < maxFindings)
                            {
                                rep.CollinearOverlapPairs.Add(new AutoCadTopologyDuplicateDto
                                {
                                    HandleA = ei.Handle, HandleB = ej.Handle, EntityType = "LINE", Layer = ei.Layer,
                                    OverlapLength = ov, Detail = "collinear_partial_overlap"
                                });
                            }
                            if (!absorbed.Contains(ei.Handle) && !absorbed.Contains(ej.Handle))
                            {
                                absorbed.Add(ei.Handle); absorbed.Add(ej.Handle);
                                rep.CollinearMergePlans.Add(new CollinearMergePlan
                                {
                                    EraseHandles = [ei.Handle, ej.Handle],
                                    ReplacementLayer = ei.Layer,
                                    ReplacementStart = la.Start.Add(ua.Scale(Math.Min(0.0, minB))),
                                    ReplacementEnd = la.Start.Add(ua.Scale(Math.Max(lenA, maxB))),
                                });
                            }
                        }
                    }
                }
            }
        }
        rep.DuplicateEraseHandles.AddRange(dupErase);

        var endpoints = new List<(string Handle, Pt2 Pt)>();
        foreach (var e in entities)
        {
            if (dupErase.Contains(e.Handle)) continue;
            switch (e.Curve)
            {
                case Curve2d.Line l: endpoints.Add((e.Handle, l.Start)); endpoints.Add((e.Handle, l.End)); break;
                case Curve2d.Arc a:
                    endpoints.Add((e.Handle, new(a.Center.X + a.Radius * Math.Cos(a.StartAngleRad), a.Center.Y + a.Radius * Math.Sin(a.StartAngleRad))));
                    endpoints.Add((e.Handle, new(a.Center.X + a.Radius * Math.Cos(a.EndAngleRad), a.Center.Y + a.Radius * Math.Sin(a.EndAngleRad))));
                    break;
                case Curve2d.LwPolyline p when !p.Closed && p.Vertices.Count >= 2:
                    endpoints.Add((e.Handle, new(p.Vertices[0].X, p.Vertices[0].Y)));
                    endpoints.Add((e.Handle, new(p.Vertices[^1].X, p.Vertices[^1].Y)));
                    break;
            }
        }
        var seenGaps = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        for (int i = 0; i < endpoints.Count; i++)
        {
            for (int j = i + 1; j < endpoints.Count; j++)
            {
                if (string.Equals(endpoints[i].Handle, endpoints[j].Handle, StringComparison.OrdinalIgnoreCase)) continue;
                double d = endpoints[i].Pt.Dist(endpoints[j].Pt);
                if (d > gapMinTol && d <= gapMaxThresh)
                {
                    string key = string.CompareOrdinal(endpoints[i].Handle, endpoints[j].Handle) < 0
                        ? $"{endpoints[i].Handle}|{endpoints[j].Handle}"
                        : $"{endpoints[j].Handle}|{endpoints[i].Handle}";
                    if (seenGaps.Add(key) && rep.NearGapPairs.Count < maxFindings)
                    {
                        rep.NearGapPairs.Add(new AutoCadTopologyNearGapDto
                        {
                            HandleA = endpoints[i].Handle, HandleB = endpoints[j].Handle,
                            PointA = [endpoints[i].Pt.X, endpoints[i].Pt.Y, 0.0],
                            PointB = [endpoints[j].Pt.X, endpoints[j].Pt.Y, 0.0],
                            GapDistance = d
                        });
                    }
                }
            }
        }
        if (overshootMaxLen > gapMinTol)
        {
            for (int i = 0; i < entities.Count; i++)
            {
                if (entities[i].Curve is not Curve2d.Line li) continue;
                for (int j = 0; j < entities.Count; j++)
                {
                    if (i == j || entities[j].Curve is null) continue;
                    foreach (var hit in ComputeCurveIntersections(li, entities[j].Curve!, "none", Math.Max(gapMinTol, 1e-7)))
                    {
                        double dS = hit.Point.Dist(li.Start), dE = hit.Point.Dist(li.End);
                        (double tail, Pt2 fp) = dS < dE ? (dS, li.Start) : (dE, li.End);
                        if (tail > gapMinTol && tail <= overshootMaxLen && rep.DanglingOvershoots.Count < maxFindings)
                        {
                            rep.DanglingOvershoots.Add(new AutoCadTopologyOvershootDto
                            {
                                Handle = entities[i].Handle, CuttingHandle = entities[j].Handle,
                                FreeEndpoint = [fp.X, fp.Y, 0.0], IntersectionPoint = [hit.Point.X, hit.Point.Y, 0.0],
                                TailLength = tail
                            });
                        }
                    }
                }
            }
        }
        if (checkCollisions)
        {
            var anns = entities.Where(e => e.EntityType is "TEXT" or "MTEXT" or "DIMENSION" && e.Bbox.HasValue).ToList();
            for (int i = 0; i < anns.Count; i++)
            {
                var a = anns[i].Bbox!.Value;
                for (int j = i + 1; j < anns.Count; j++)
                {
                    var b = anns[j].Bbox!.Value;
                    double ox0 = Math.Max(a.Min.X, b.Min.X), oy0 = Math.Max(a.Min.Y, b.Min.Y);
                    double ox1 = Math.Min(a.Max.X, b.Max.X), oy1 = Math.Min(a.Max.Y, b.Max.Y);
                    if (ox1 > ox0 + 1e-6 && oy1 > oy0 + 1e-6 && rep.AnnotationCollisions.Count < maxFindings)
                    {
                        rep.AnnotationCollisions.Add(new AutoCadTopologyCollisionDto
                        {
                            HandleA = anns[i].Handle, HandleB = anns[j].Handle,
                            TypeA = anns[i].EntityType, TypeB = anns[j].EntityType,
                            OverlapMin = [ox0, oy0, 0.0], OverlapMax = [ox1, oy1, 0.0]
                        });
                    }
                }
            }
        }
        return rep;
    }

    public static (double Area, double Perimeter)? TryComputeClosedLoopAreaAndPerimeter(Curve2d c)
    {
        switch (c)
        {
            case Curve2d.Circle ci:
                return (Math.PI * ci.Radius * ci.Radius, Tau * ci.Radius);
            case Curve2d.LwPolyline p when p.Closed && p.Vertices.Count >= 3:
            {
                double perim = CurveLength(p);
                if (p.Vertices.Any(v => Math.Abs(v.Bulge) > 1e-9))
                {
                    // Closed polyline with circular arc bulges: sample arcs finely or analytical circular sector sum.
                    double area = 0.0;
                    int n = p.Vertices.Count;
                    for (int i = 0; i < n; i++)
                    {
                        var a = p.Vertices[i];
                        var b = p.Vertices[(i + 1) % n];
                        area += 0.5 * (a.X * b.Y - b.X * a.Y);
                        var arc = BulgeSegmentToArc(a, b);
                        if (arc.HasValue)
                        {
                            double theta = 4.0 * Math.Atan(Math.Abs(a.Bulge));
                            double segArea = 0.5 * arc.Value.Radius * arc.Value.Radius * (theta - Math.Sin(theta));
                            area += a.Bulge >= 0.0 ? segArea : -segArea;
                        }
                    }
                    return (Math.Abs(area), perim);
                }
                double polyArea = 0.0;
                for (int i = 0; i < p.Vertices.Count; i++)
                {
                    var a = p.Vertices[i];
                    var b = p.Vertices[(i + 1) % p.Vertices.Count];
                    polyArea += a.X * b.Y - b.X * a.Y;
                }
                return (Math.Abs(0.5 * polyArea), perim);
            }
            default:
                return null;
        }
    }

    // ========================================================================
    // CAD-X3 Spatial Selection, Revision Cloud, Boundary Trace & Validation
    // ========================================================================

    public sealed class TracedBoundaryLoopResult
    {
        public List<Vertex2d> Vertices { get; set; } = [];
        public double Area { get; set; }
        public double Perimeter { get; set; }
        public bool IsIsland { get; set; }
    }

    public sealed class BoundaryClosureValidationResult
    {
        public bool AllBoundariesValid { get; set; }
        public int ValidClosedLoopsCount { get; set; }
        public List<Cemp.AutoCad.Contracts.AutoCadBoundaryGapDiagnosticDto> OpenGaps { get; set; } = [];
        public List<Cemp.AutoCad.Contracts.AutoCadSelfIntersectionDiagnosticDto> SelfIntersections { get; set; } = [];
        public List<string> IslandContainmentErrors { get; set; } = [];
        public double NetValidArea { get; set; }
    }

    public static bool PointInPolygon(Pt2 pt, IReadOnlyList<Pt2> poly)
    {
        if (poly.Count < 3) return false;
        bool inside = false;
        int n = poly.Count;
        for (int i = 0, j = n - 1; i < n; j = i++)
        {
            var pi = poly[i];
            var pj = poly[j];
            if (Math.Abs(Cross(pj.Sub(pi), pt.Sub(pi))) <= 1e-9
                && pt.X >= Math.Min(pi.X, pj.X) - 1e-9 && pt.X <= Math.Max(pi.X, pj.X) + 1e-9
                && pt.Y >= Math.Min(pi.Y, pj.Y) - 1e-9 && pt.Y <= Math.Max(pi.Y, pj.Y) + 1e-9)
            {
                return true;
            }
            bool intersect = ((pi.Y > pt.Y) != (pj.Y > pt.Y))
                && (pt.X < (pj.X - pi.X) * (pt.Y - pi.Y) / ((pj.Y - pi.Y) == 0 ? 1e-18 : (pj.Y - pi.Y)) + pi.X);
            if (intersect) inside = !inside;
        }
        return inside;
    }

    private static double Cross(Pt2 a, Pt2 b) => a.X * b.Y - a.Y * b.X;

    private static bool SegmentsIntersect2d(Pt2 a0, Pt2 a1, Pt2 b0, Pt2 b1, out Pt2 hit)
    {
        hit = default;
        var da = a1.Sub(a0);
        var db = b1.Sub(b0);
        double denom = Cross(da, db);
        if (Math.Abs(denom) <= 1e-12) return false;
        var diff = b0.Sub(a0);
        double t = Cross(diff, db) / denom;
        double u = Cross(diff, da) / denom;
        if (t >= -1e-7 && t <= 1.0 + 1e-7 && u >= -1e-7 && u <= 1.0 + 1e-7)
        {
            hit = new Pt2(a0.X + Math.Clamp(t, 0.0, 1.0) * da.X, a0.Y + Math.Clamp(t, 0.0, 1.0) * da.Y);
            return true;
        }
        return false;
    }

    public static (bool IsValid, double Area, string? Error) ValidateSimplePolygon(IReadOnlyList<Pt2> poly)
    {
        if (poly.Count < 3) return (false, 0.0, "Polygon requires at least 3 vertices.");
        double area2 = 0.0;
        for (int i = 0; i < poly.Count; i++)
        {
            var a = poly[i];
            var b = poly[(i + 1) % poly.Count];
            if (a.Dist(b) <= 1e-9) return (false, 0.0, $"Polygon has duplicate consecutive vertices at index {i}.");
            area2 += a.X * b.Y - b.X * a.Y;
        }
        double area = 0.5 * Math.Abs(area2);
        if (area <= 1e-9) return (false, 0.0, "Polygon has zero area (collinear vertices).");
        int n = poly.Count;
        for (int i = 0; i < n; i++)
        {
            var a0 = poly[i];
            var a1 = poly[(i + 1) % n];
            for (int j = i + 2; j < n; j++)
            {
                if (i == 0 && j == n - 1) continue;
                var b0 = poly[j];
                var b1 = poly[(j + 1) % n];
                if (SegmentsIntersect2d(a0, a1, b0, b1, out _))
                {
                    return (false, area, $"Polygon self-intersects between edges {i} and {j}.");
                }
            }
        }
        return (true, area, null);
    }

    private static List<Pt2> SampleCurvePointsDense(Curve2d c, int arcSteps = 16)
    {
        var pts = new List<Pt2>();
        foreach (var seg in CurveToSegments(c))
        {
            if (!seg.IsArc)
            {
                pts.Add(seg.P0);
                pts.Add(seg.P1);
            }
            else
            {
                double sweep = seg.EndRad - seg.StartRad;
                if (sweep <= 1e-9) sweep += Tau;
                for (int i = 0; i <= arcSteps; i++)
                {
                    double a = seg.StartRad + sweep * i / arcSteps;
                    pts.Add(new Pt2(seg.Center.X + seg.Radius * Math.Cos(a), seg.Center.Y + seg.Radius * Math.Sin(a)));
                }
            }
        }
        return pts;
    }

    public static (bool Inside, bool CrossesBoundary) CurveInWindow(Curve2d curve, Pt2 minPt, Pt2 maxPt, double tol = 1e-6)
    {
        var poly = new List<Pt2>
        {
            new(minPt.X, minPt.Y),
            new(maxPt.X, minPt.Y),
            new(maxPt.X, maxPt.Y),
            new(minPt.X, maxPt.Y)
        };
        return CurveInPolygon(curve, poly, tol);
    }

    public static (bool Inside, bool CrossesBoundary) CurveInPolygon(Curve2d curve, IReadOnlyList<Pt2> poly, double tol = 1e-6)
    {
        if (poly.Count < 3) return (false, false);
        var boundaryLines = new List<Curve2d.Line>(poly.Count);
        for (int i = 0; i < poly.Count; i++)
        {
            boundaryLines.Add(new Curve2d.Line(poly[i], poly[(i + 1) % poly.Count]));
        }

        bool crosses = false;
        foreach (var bLine in boundaryLines)
        {
            if (ComputeCurveIntersections(curve, bLine, "none", tol).Count > 0)
            {
                crosses = true;
                break;
            }
        }

        var samplePts = SampleCurvePointsDense(curve);
        if (samplePts.Count == 0) return (false, crosses);
        bool allInside = samplePts.All(p => PointInPolygon(p, poly));
        bool anyInside = samplePts.Any(p => PointInPolygon(p, poly));
        bool inside = allInside && !crosses;
        bool crossesBoundary = crosses || (anyInside && !allInside);
        return (inside, crossesBoundary);
    }

    public static List<(double DistanceAlongFence, Pt2 Point)> CurveFenceIntersections(Curve2d curve, IReadOnlyList<Pt2> fencePts, double tol = 1e-6)
    {
        var hits = new List<(double Dist, Pt2 Pt)>();
        if (fencePts.Count < 2) return hits;
        double accumDist = 0.0;
        for (int i = 0; i + 1 < fencePts.Count; i++)
        {
            var p0 = fencePts[i];
            var p1 = fencePts[i + 1];
            double segLen = p0.Dist(p1);
            if (segLen <= 1e-9) continue;
            var seg = new Curve2d.Line(p0, p1);
            foreach (var ix in ComputeCurveIntersections(curve, seg, "none", tol))
            {
                double localD = p0.Dist(ix.Point);
                hits.Add((accumDist + localD, ix.Point));
            }
            accumDist += segLen;
        }
        hits.Sort((a, b) => a.Dist.CompareTo(b.Dist));
        var dedup = new List<(double, Pt2)>();
        foreach (var h in hits)
        {
            if (dedup.Count == 0 || Math.Abs(h.Dist - dedup[^1].Item1) > tol * 2.0)
            {
                dedup.Add(h);
            }
        }
        return dedup;
    }

    public static List<Vertex2d> GenerateRevisionCloudVertices(IReadOnlyList<Pt2> boundaryPts, double arcChordLength)
    {
        var pts = new List<Pt2>(boundaryPts);
        if (pts.Count < 3) return [];
        double area2 = 0.0;
        for (int i = 0; i < pts.Count; i++)
        {
            var a = pts[i];
            var b = pts[(i + 1) % pts.Count];
            area2 += a.X * b.Y - b.X * a.Y;
        }
        if (area2 < 0.0) pts.Reverse(); // ensure CCW so positive bulge bows outward

        double chord = Math.Max(arcChordLength, 1e-4);
        var outVerts = new List<Vertex2d>();
        for (int i = 0; i < pts.Count; i++)
        {
            var a = pts[i];
            var b = pts[(i + 1) % pts.Count];
            double edgeLen = a.Dist(b);
            if (edgeLen <= 1e-9) continue;
            int nArcs = Math.Max(1, (int)Math.Round(edgeLen / chord));
            for (int k = 0; k < nArcs; k++)
            {
                double t = (double)k / nArcs;
                double x = a.X + (b.X - a.X) * t;
                double y = a.Y + (b.Y - a.Y) * t;
                double bulge = ((k + i) % 2 == 0) ? 0.55 : 0.65;
                outVerts.Add(new Vertex2d(x, y, bulge));
            }
        }
        return outVerts;
    }

    public static List<TracedBoundaryLoopResult> TraceClosedBoundaryLoops(
        IReadOnlyList<Curve2d> curves,
        IReadOnlyList<Pt2> seeds,
        double fuzzTol = 1e-4,
        bool detectIslands = true)
    {
        double tol = Math.Max(fuzzTol, 1e-6);
        var candidateLoops = new List<(List<Vertex2d> Verts, List<Pt2> Ring, double Area, double Perim)>();
        var rawSegs = new List<(Pt2 P0, Pt2 P1)>();

        foreach (var c in curves)
        {
            if (c is Curve2d.LwPolyline pl && pl.Closed && pl.Vertices.Count >= 3)
            {
                var ring = pl.Vertices.Select(v => new Pt2(v.X, v.Y)).ToList();
                var res = TryComputeClosedLoopAreaAndPerimeter(pl);
                if (res.HasValue && res.Value.Area > 1e-9)
                {
                    candidateLoops.Add(([.. pl.Vertices], ring, res.Value.Area, res.Value.Perimeter));
                }
            }
            else if (c is Curve2d.Circle ci && ci.Radius > 1e-6)
            {
                var ring = SampleCurvePointsDense(ci, 24);
                var verts = new List<Vertex2d>
                {
                    new(ci.Center.X + ci.Radius, ci.Center.Y, 1.0),
                    new(ci.Center.X - ci.Radius, ci.Center.Y, 1.0)
                };
                candidateLoops.Add((verts, ring, Math.PI * ci.Radius * ci.Radius, Tau * ci.Radius));
            }
            else
            {
                foreach (var seg in CurveToSegments(c))
                {
                    if (!seg.IsArc && seg.P0.Dist(seg.P1) > tol)
                    {
                        rawSegs.Add((seg.P0, seg.P1));
                    }
                    else if (seg.IsArc)
                    {
                        var pts = SampleCurvePointsDense(new Curve2d.Arc(seg.Center, seg.Radius, seg.StartRad, seg.EndRad), 12);
                        for (int i = 0; i + 1 < pts.Count; i++)
                        {
                            if (pts[i].Dist(pts[i + 1]) > tol) rawSegs.Add((pts[i], pts[i + 1]));
                        }
                    }
                }
            }
        }

        // Build half-edge planar face graph from non-polyline rawSegs
        if (rawSegs.Count >= 3)
        {
            var nodes = new List<Pt2>();
            int GetNode(Pt2 p)
            {
                for (int i = 0; i < nodes.Count; i++)
                {
                    if (nodes[i].Dist(p) <= tol) return i;
                }
                nodes.Add(p);
                return nodes.Count - 1;
            }
            var dirEdges = new List<(int U, int V, double Angle)>();
            foreach (var (p0, p1) in rawSegs)
            {
                int u = GetNode(p0);
                int v = GetNode(p1);
                if (u == v) continue;
                var d = nodes[v].Sub(nodes[u]);
                dirEdges.Add((u, v, Math.Atan2(d.Y, d.X)));
                dirEdges.Add((v, u, Math.Atan2(-d.Y, -d.X)));
            }
            var adj = new Dictionary<int, List<int>>();
            for (int e = 0; e < dirEdges.Count; e++)
            {
                if (!adj.TryGetValue(dirEdges[e].U, out var list))
                {
                    list = [];
                    adj[dirEdges[e].U] = list;
                }
                list.Add(e);
            }
            foreach (var list in adj.Values) list.Sort((a, b) => dirEdges[a].Angle.CompareTo(dirEdges[b].Angle));

            var visited = new bool[dirEdges.Count];
            for (int startE = 0; startE < dirEdges.Count; startE++)
            {
                if (visited[startE]) continue;
                var faceNodes = new List<int>();
                int cur = startE;
                bool valid = true;
                for (int step = 0; step < dirEdges.Count + 2; step++)
                {
                    if (visited[cur]) { valid = cur == startE && faceNodes.Count >= 3; break; }
                    visited[cur] = true;
                    faceNodes.Add(dirEdges[cur].U);
                    int v = dirEdges[cur].V;
                    int rev = cur ^ 1;
                    if (!adj.TryGetValue(v, out var outgoing) || outgoing.Count == 0) { valid = false; break; }
                    int pos = outgoing.IndexOf(rev);
                    if (pos < 0) { valid = false; break; }
                    // Leftmost turn => previous in CCW-sorted outgoing list around v
                    int nextPos = (pos - 1 + outgoing.Count) % outgoing.Count;
                    cur = outgoing[nextPos];
                }
                if (valid)
                {
                    var ring = faceNodes.Select(idx => nodes[idx]).ToList();
                    double signedArea = 0.0;
                    double perim = 0.0;
                    for (int i = 0; i < ring.Count; i++)
                    {
                        var a = ring[i];
                        var b = ring[(i + 1) % ring.Count];
                        signedArea += 0.5 * (a.X * b.Y - b.X * a.Y);
                        perim += a.Dist(b);
                    }
                    if (signedArea > 1e-6)
                    {
                        var verts = ring.Select(p => new Vertex2d(p.X, p.Y, 0.0)).ToList();
                        candidateLoops.Add((verts, ring, signedArea, perim));
                    }
                }
            }
        }

        var results = new List<TracedBoundaryLoopResult>();
        var addedIndices = new HashSet<int>();
        foreach (var seed in seeds)
        {
            int bestIdx = -1;
            double bestArea = double.MaxValue;
            for (int i = 0; i < candidateLoops.Count; i++)
            {
                if (PointInPolygon(seed, candidateLoops[i].Ring) && candidateLoops[i].Area < bestArea)
                {
                    bestArea = candidateLoops[i].Area;
                    bestIdx = i;
                }
            }
            if (bestIdx >= 0 && addedIndices.Add(bestIdx))
            {
                var outer = candidateLoops[bestIdx];
                results.Add(new TracedBoundaryLoopResult
                {
                    Vertices = outer.Verts,
                    Area = outer.Area,
                    Perimeter = outer.Perim,
                    IsIsland = false
                });
                if (detectIslands)
                {
                    for (int j = 0; j < candidateLoops.Count; j++)
                    {
                        if (j == bestIdx || addedIndices.Contains(j)) continue;
                        var cand = candidateLoops[j];
                        if (cand.Area < outer.Area - 1e-6 && cand.Ring.All(p => PointInPolygon(p, outer.Ring)))
                        {
                            addedIndices.Add(j);
                            results.Add(new TracedBoundaryLoopResult
                            {
                                Vertices = cand.Verts,
                                Area = cand.Area,
                                Perimeter = cand.Perim,
                                IsIsland = true
                            });
                        }
                    }
                }
            }
        }
        return results;
    }

    public static BoundaryClosureValidationResult ValidateBoundariesAndIslands(
        IReadOnlyList<(string Handle, Curve2d? Curve)> outerItems,
        IReadOnlyList<(string Handle, Curve2d? Curve)> islandItems,
        double maxGapSearchDist = 0.05)
    {
        var result = new BoundaryClosureValidationResult();
        var validOuterRings = new List<(string Handle, List<Pt2> Ring, double Area)>();

        void InspectList(IReadOnlyList<(string Handle, Curve2d? Curve)> items, bool isIsland)
        {
            foreach (var (h, c) in items)
            {
                if (c is null)
                {
                    result.IslandContainmentErrors.Add($"Boundary entity '{h}' is not a valid 2D curve.");
                    continue;
                }
                if (c is Curve2d.Circle ci && ci.Radius > 1e-9)
                {
                    double area = Math.PI * ci.Radius * ci.Radius;
                    var ring = SampleCurvePointsDense(ci, 24);
                    result.ValidClosedLoopsCount++;
                    if (!isIsland)
                    {
                        result.NetValidArea += area;
                        validOuterRings.Add((h, ring, area));
                    }
                    else
                    {
                        ValidateIslandContainment(h, ring, area);
                    }
                    continue;
                }
                if (c is Curve2d.LwPolyline pl)
                {
                    if (pl.Vertices.Count < 2)
                    {
                        result.OpenGaps.Add(new Cemp.AutoCad.Contracts.AutoCadBoundaryGapDiagnosticDto { Handle = h, GapStart = [0, 0, 0], GapEnd = [0, 0, 0], GapDistance = 0 });
                        continue;
                    }
                    var pStart = new Pt2(pl.Vertices[0].X, pl.Vertices[0].Y);
                    var pEnd = new Pt2(pl.Vertices[^1].X, pl.Vertices[^1].Y);
                    double gap = pStart.Dist(pEnd);
                    if (!pl.Closed && gap > 1e-6)
                    {
                        result.OpenGaps.Add(new Cemp.AutoCad.Contracts.AutoCadBoundaryGapDiagnosticDto
                        {
                            Handle = h,
                            GapStart = [pStart.X, pStart.Y, 0.0],
                            GapEnd = [pEnd.X, pEnd.Y, 0.0],
                            GapDistance = gap
                        });
                        continue;
                    }
                    if (!pl.Closed && gap <= 1e-6 && pl.Vertices.Count >= 3)
                    {
                        // Geometrically touching endpoints on open polyline still count as topological gap if Closed flag false and within search dist, or check SimplePolygon
                    }
                    var ring = pl.Vertices.Select(v => new Pt2(v.X, v.Y)).ToList();
                    var (isValid, polyArea, err) = ValidateSimplePolygon(ring);
                    if (!isValid && err is not null && err.Contains("self-intersects", StringComparison.OrdinalIgnoreCase))
                    {
                        result.SelfIntersections.Add(new Cemp.AutoCad.Contracts.AutoCadSelfIntersectionDiagnosticDto
                        {
                            Handle = h,
                            Point = [ring[0].X, ring[0].Y, 0.0],
                            Detail = err
                        });
                        continue;
                    }
                    double area = TryComputeClosedLoopAreaAndPerimeter(new Curve2d.LwPolyline(pl.Vertices, true))?.Area ?? polyArea;
                    if (area <= 1e-9)
                    {
                        result.SelfIntersections.Add(new Cemp.AutoCad.Contracts.AutoCadSelfIntersectionDiagnosticDto
                        {
                            Handle = h,
                            Point = [ring[0].X, ring[0].Y, 0.0],
                            Detail = err ?? "Degenerate zero-area boundary"
                        });
                        continue;
                    }
                    result.ValidClosedLoopsCount++;
                    if (!isIsland)
                    {
                        result.NetValidArea += area;
                        validOuterRings.Add((h, ring, area));
                    }
                    else
                    {
                        ValidateIslandContainment(h, ring, area);
                    }
                }
                else
                {
                    // Open LINE / ARC
                    var pts = SampleCurvePointsDense(c, 16);
                    if (pts.Count >= 2 && pts[0].Dist(pts[^1]) <= maxGapSearchDist)
                    {
                        double d = pts[0].Dist(pts[^1]);
                        result.OpenGaps.Add(new Cemp.AutoCad.Contracts.AutoCadBoundaryGapDiagnosticDto
                        {
                            Handle = h,
                            GapStart = [pts[0].X, pts[0].Y, 0.0],
                            GapEnd = [pts[^1].X, pts[^1].Y, 0.0],
                            GapDistance = d
                        });
                    }
                    else if (pts.Count >= 2)
                    {
                        result.OpenGaps.Add(new Cemp.AutoCad.Contracts.AutoCadBoundaryGapDiagnosticDto
                        {
                            Handle = h,
                            GapStart = [pts[0].X, pts[0].Y, 0.0],
                            GapEnd = [pts[^1].X, pts[^1].Y, 0.0],
                            GapDistance = pts[0].Dist(pts[^1])
                        });
                    }
                }
            }
        }

        void ValidateIslandContainment(string islandHandle, List<Pt2> islandRing, double islandArea)
        {
            if (validOuterRings.Count == 0)
            {
                result.IslandContainmentErrors.Add($"Island '{islandHandle}' cannot be checked because no valid outer boundary exists.");
                return;
            }
            bool insideAnyOuter = validOuterRings.Any(o => islandRing.All(p => PointInPolygon(p, o.Ring)));
            if (!insideAnyOuter)
            {
                result.IslandContainmentErrors.Add($"Island '{islandHandle}' is not strictly inside any valid outer boundary.");
                return;
            }
            result.NetValidArea = Math.Max(0.0, result.NetValidArea - islandArea);
        }

        InspectList(outerItems, false);
        InspectList(islandItems, true);

        result.AllBoundariesValid = result.OpenGaps.Count == 0
            && result.SelfIntersections.Count == 0
            && result.IslandContainmentErrors.Count == 0
            && result.ValidClosedLoopsCount > 0;
        return result;
    }
}
