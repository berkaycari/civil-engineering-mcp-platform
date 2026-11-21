using System.Globalization;
using System.Text.RegularExpressions;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Geometry;

public static partial class CadGeometry2dSolver
{
    private static readonly double[] Gl16Nodes =
    [
        -0.9894009349916499, -0.9445750230732326, -0.8656312023878318, -0.7554044083550030,
        -0.6178762444026438, -0.4580167776572274, -0.2816035507792589, -0.0950125098376374,
         0.0950125098376374,  0.2816035507792589,  0.4580167776572274,  0.6178762444026438,
         0.7554044083550030,  0.8656312023878318,  0.9445750230732326,  0.9894009349916499,
    ];

    private static readonly double[] Gl16Weights =
    [
        0.0271524594117541, 0.0622535239386479, 0.0951585116824928, 0.1246289712555339,
        0.1495959888165767, 0.1691565193950025, 0.1826034150449236, 0.1894506104550685,
        0.1894506104550685, 0.1826034150449236, 0.1691565193950025, 0.1495959888165767,
        0.1246289712555339, 0.0951585116824928, 0.0622535239386479, 0.0271524594117541,
    ];

    public sealed record CurveMeasurementResult2d(
        double LengthM,
        double ChordLengthM,
        double? SagittaM,
        double? RadiusM,
        double? SweepAngleDeg,
        bool IsClosed,
        List<AutoCadCurveSegmentMetricDto> Segments);

    private static Pt2 EllipsePointAtParam(Pt2 center, Pt2 major, double ratio, double t)
    {
        double a = major.Norm();
        double phi = Math.Atan2(major.Y, major.X);
        double b = a * ratio;
        double cp = Math.Cos(phi), sp = Math.Sin(phi);
        double lx = a * Math.Cos(t), ly = b * Math.Sin(t);
        return new Pt2(center.X + lx * cp - ly * sp, center.Y + lx * sp + ly * cp);
    }

    private static Pt2 EllipseDerivAtParam(Pt2 major, double ratio, double t)
    {
        double a = major.Norm();
        double phi = Math.Atan2(major.Y, major.X);
        double b = a * ratio;
        double cp = Math.Cos(phi), sp = Math.Sin(phi);
        double dlx = -a * Math.Sin(t), dly = b * Math.Cos(t);
        return new Pt2(dlx * cp - dly * sp, dlx * sp + dly * cp);
    }

    private static double EllipseArcLength(Pt2 major, double ratio, double startRad, double endRad)
    {
        double sweep = Math.Abs(endRad - startRad) <= 1e-9 ? Tau : endRad - startRad;
        if (sweep <= 0.0) sweep += Tau;
        const int sub = 4;
        double dt = sweep / sub;
        double total = 0.0;
        for (int k = 0; k < sub; k++)
        {
            double a = startRad + k * dt;
            double b = a + dt;
            double mid = 0.5 * (a + b);
            double half = 0.5 * (b - a);
            for (int q = 0; q < 16; q++)
            {
                var d = EllipseDerivAtParam(major, ratio, mid + half * Gl16Nodes[q]);
                total += Gl16Weights[q] * d.Norm() * Math.Abs(half);
            }
        }
        return total;
    }

    public static CurveMeasurementResult2d MeasureCurveMetrics2d(Curve2d curve, bool includeSegments)
    {
        switch (curve)
        {
            case Curve2d.Line l:
            {
                double len = l.Start.Dist(l.End);
                var segs = includeSegments
                    ? new List<AutoCadCurveSegmentMetricDto>
                    {
                        new()
                        {
                            Index = 0, Kind = "line",
                            Start = [l.Start.X, l.Start.Y], End = [l.End.X, l.End.Y],
                            LengthM = len, ChordLengthM = len
                        }
                    }
                    : [];
                return new CurveMeasurementResult2d(len, len, null, null, null, false, segs);
            }
            case Curve2d.Circle c:
            {
                if (!double.IsFinite(c.Radius) || c.Radius <= 0.0)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "circle radius must be finite and > 0.");
                double len = Tau * c.Radius;
                var p0 = new Pt2(c.Center.X + c.Radius, c.Center.Y);
                var segs = includeSegments
                    ? new List<AutoCadCurveSegmentMetricDto>
                    {
                        new()
                        {
                            Index = 0, Kind = "circle",
                            Start = [p0.X, p0.Y], End = [p0.X, p0.Y],
                            LengthM = len, ChordLengthM = 0.0,
                            RadiusM = c.Radius, SagittaM = 2.0 * c.Radius,
                            SweepAngleDeg = 360.0, Center = [c.Center.X, c.Center.Y]
                        }
                    }
                    : [];
                return new CurveMeasurementResult2d(len, 0.0, null, c.Radius, 360.0, true, segs);
            }
            case Curve2d.Arc a:
            {
                if (!double.IsFinite(a.Radius) || a.Radius <= 0.0)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "arc radius must be finite and > 0.");
                double sweep = ArcSweepCcw(a.StartAngleRad, a.EndAngleRad);
                double len = a.Radius * sweep;
                var p0 = new Pt2(a.Center.X + a.Radius * Math.Cos(a.StartAngleRad), a.Center.Y + a.Radius * Math.Sin(a.StartAngleRad));
                var p1 = new Pt2(a.Center.X + a.Radius * Math.Cos(a.EndAngleRad), a.Center.Y + a.Radius * Math.Sin(a.EndAngleRad));
                double chord = p0.Dist(p1);
                double sagitta = a.Radius * (1.0 - Math.Cos(0.5 * sweep));
                double sweepDeg = sweep * (180.0 / Math.PI);
                var segs = includeSegments
                    ? new List<AutoCadCurveSegmentMetricDto>
                    {
                        new()
                        {
                            Index = 0, Kind = "arc",
                            Start = [p0.X, p0.Y], End = [p1.X, p1.Y],
                            LengthM = len, ChordLengthM = chord,
                            RadiusM = a.Radius, SagittaM = sagitta,
                            SweepAngleDeg = sweepDeg, Center = [a.Center.X, a.Center.Y]
                        }
                    }
                    : [];
                return new CurveMeasurementResult2d(len, chord, sagitta, a.Radius, sweepDeg, false, segs);
            }
            case Curve2d.LwPolyline pl:
            {
                if (pl.Vertices.Count == 0)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "empty polyline cannot be measured.");
                int n = pl.Vertices.Count;
                int segCount = pl.Closed ? n : Math.Max(0, n - 1);
                double totalLen = 0.0;
                var segs = new List<AutoCadCurveSegmentMetricDto>(includeSegments ? segCount : 0);
                for (int i = 0; i < segCount; i++)
                {
                    var v0 = pl.Vertices[i];
                    var v1 = pl.Vertices[(i + 1) % n];
                    var p0 = new Pt2(v0.X, v0.Y);
                    var p1 = new Pt2(v1.X, v1.Y);
                    double chord = p0.Dist(p1);
                    var arcOpt = BulgeSegmentToArc(v0, v1);
                    if (arcOpt.HasValue)
                    {
                        var (cen, rad, sa, ea) = arcOpt.Value;
                        double sweep = ArcSweepCcw(sa, ea);
                        double slen = rad * sweep;
                        double sag = rad * (1.0 - Math.Cos(0.5 * sweep));
                        totalLen += slen;
                        if (includeSegments)
                        {
                            segs.Add(new AutoCadCurveSegmentMetricDto
                            {
                                Index = i, Kind = "arc",
                                Start = [p0.X, p0.Y], End = [p1.X, p1.Y],
                                LengthM = slen, ChordLengthM = chord,
                                RadiusM = rad, SagittaM = sag,
                                SweepAngleDeg = sweep * (180.0 / Math.PI),
                                Center = [cen.X, cen.Y]
                            });
                        }
                    }
                    else
                    {
                        totalLen += chord;
                        if (includeSegments)
                        {
                            segs.Add(new AutoCadCurveSegmentMetricDto
                            {
                                Index = i, Kind = "line",
                                Start = [p0.X, p0.Y], End = [p1.X, p1.Y],
                                LengthM = chord, ChordLengthM = chord
                            });
                        }
                    }
                }
                var first = new Pt2(pl.Vertices[0].X, pl.Vertices[0].Y);
                var last = new Pt2(pl.Vertices[^1].X, pl.Vertices[^1].Y);
                bool effectivelyClosed = pl.Closed || (n >= 3 && first.Dist(last) <= 1e-6);
                double overallChord = effectivelyClosed ? 0.0 : first.Dist(last);
                return new CurveMeasurementResult2d(totalLen, overallChord, null, null, null, effectivelyClosed, segs);
            }
            case Curve2d.Ellipse el:
            {
                double sweep = Math.Abs(el.EndAngleRad - el.StartAngleRad);
                bool closed = Math.Abs(sweep - Tau) <= 1e-4;
                double effSweep = sweep <= 1e-9 ? Tau : el.EndAngleRad - el.StartAngleRad;
                if (effSweep <= 0.0) effSweep += Tau;
                double len = EllipseArcLength(el.MajorAxis, el.RadiusRatio, el.StartAngleRad, el.EndAngleRad);
                var p0 = EllipsePointAtParam(el.Center, el.MajorAxis, el.RadiusRatio, el.StartAngleRad);
                var p1 = EllipsePointAtParam(el.Center, el.MajorAxis, el.RadiusRatio, el.StartAngleRad + effSweep);
                double chord = closed ? 0.0 : p0.Dist(p1);
                var segs = includeSegments
                    ? new List<AutoCadCurveSegmentMetricDto>
                    {
                        new()
                        {
                            Index = 0, Kind = "ellipse",
                            Start = [p0.X, p0.Y], End = [p1.X, p1.Y],
                            LengthM = len, ChordLengthM = chord,
                            SweepAngleDeg = effSweep * (180.0 / Math.PI),
                            Center = [el.Center.X, el.Center.Y]
                        }
                    }
                    : [];
                return new CurveMeasurementResult2d(len, chord, null, null, effSweep * (180.0 / Math.PI), closed, segs);
            }
            case Curve2d.Spline sp:
            {
                var pts = sp.FitPoints.Count >= 2 ? sp.FitPoints : sp.ControlPoints;
                if (pts.Count < 2)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "spline requires at least 2 points.");
                int segCount = sp.Closed ? pts.Count : pts.Count - 1;
                double len = 0.0;
                var segs = new List<AutoCadCurveSegmentMetricDto>(includeSegments ? segCount : 0);
                for (int i = 0; i < segCount; i++)
                {
                    var p0 = pts[i];
                    var p1 = pts[(i + 1) % pts.Count];
                    double d = p0.Dist(p1);
                    len += d;
                    if (includeSegments)
                    {
                        segs.Add(new AutoCadCurveSegmentMetricDto
                        {
                            Index = i, Kind = "spline_chord",
                            Start = [p0.X, p0.Y], End = [p1.X, p1.Y],
                            LengthM = d, ChordLengthM = d
                        });
                    }
                }
                double chord = sp.Closed ? 0.0 : pts[0].Dist(pts[^1]);
                return new CurveMeasurementResult2d(len, chord, null, null, null, sp.Closed, segs);
            }
            default:
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "infinite RAY/XLINE has unbounded length.");
        }
    }

    private sealed class RawLoopMoments
    {
        public double AreaSigned;
        public double Perimeter;
        public double MxRaw;
        public double MyRaw;
        public double IxxRaw;
        public double IyyRaw;
        public double IxyRaw;
        public double MinX = double.PositiveInfinity;
        public double MinY = double.PositiveInfinity;
        public double MaxX = double.NegativeInfinity;
        public double MaxY = double.NegativeInfinity;
        public List<Pt2> PolySamples = [];
    }

    private static Pt2 PickCurveOrigin(Curve2d c) => c switch
    {
        Curve2d.Circle ci => ci.Center,
        Curve2d.Ellipse el => el.Center,
        Curve2d.LwPolyline pl => pl.Vertices.Count > 0 ? new Pt2(pl.Vertices[0].X, pl.Vertices[0].Y) : default,
        Curve2d.Spline sp => sp.FitPoints.Count > 0 ? sp.FitPoints[0] : (sp.ControlPoints.Count > 0 ? sp.ControlPoints[0] : default),
        Curve2d.Line ln => ln.Start,
        Curve2d.Arc ar => ar.Center,
        _ => default,
    };

    private static void AccumulateParametricSegment(
        RawLoopMoments acc,
        Pt2 origin,
        double tStart,
        double tEnd,
        int subSteps,
        Func<double, (Pt2 Pt, Pt2 Dpt)> eval)
    {
        double dt = (tEnd - tStart) / subSteps;
        for (int k = 0; k < subSteps; k++)
        {
            double a = tStart + k * dt;
            double b = a + dt;
            var (pa, _) = eval(a);
            var (pb, _) = eval(b);
            foreach (var ep in new[] { pa, pb })
            {
                acc.MinX = Math.Min(acc.MinX, ep.X);
                acc.MinY = Math.Min(acc.MinY, ep.Y);
                acc.MaxX = Math.Max(acc.MaxX, ep.X);
                acc.MaxY = Math.Max(acc.MaxY, ep.Y);
            }
            double mid = 0.5 * (a + b);
            double half = 0.5 * (b - a);
            for (int q = 0; q < 16; q++)
            {
                double t = mid + half * Gl16Nodes[q];
                var (pt, dpt) = eval(t);
                double wi = Gl16Weights[q];
                double dx = dpt.X * half;
                double dy = dpt.Y * half;
                double x = pt.X - origin.X;
                double y = pt.Y - origin.Y;

                acc.Perimeter += wi * (dpt.Norm() * Math.Abs(half));
                acc.AreaSigned += wi * 0.5 * (x * dy - y * dx);
                acc.MyRaw += wi * 0.5 * x * x * dy;
                acc.MxRaw += wi * (-0.5) * y * y * dx;
                acc.IyyRaw += wi * (1.0 / 3.0) * x * x * x * dy;
                acc.IxxRaw += wi * (-1.0 / 3.0) * y * y * y * dx;
                acc.IxyRaw += wi * 0.25 * (x * x * y * dy - x * y * y * dx);

                acc.MinX = Math.Min(acc.MinX, pt.X);
                acc.MinY = Math.Min(acc.MinY, pt.Y);
                acc.MaxX = Math.Max(acc.MaxX, pt.X);
                acc.MaxY = Math.Max(acc.MaxY, pt.Y);
            }
        }
    }

    private static RawLoopMoments IntegrateClosedCurveMoments(Curve2d curve, Pt2 origin)
    {
        var acc = new RawLoopMoments();
        switch (curve)
        {
            case Curve2d.Circle c:
            {
                if (!double.IsFinite(c.Radius) || c.Radius <= 1e-9)
                    throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", "circle radius must be positive.");
                AccumulateParametricSegment(acc, origin, 0.0, Tau, 4, t =>
                    (new Pt2(c.Center.X + c.Radius * Math.Cos(t), c.Center.Y + c.Radius * Math.Sin(t)),
                     new Pt2(-c.Radius * Math.Sin(t), c.Radius * Math.Cos(t))));
                acc.MinX = c.Center.X - c.Radius;
                acc.MinY = c.Center.Y - c.Radius;
                acc.MaxX = c.Center.X + c.Radius;
                acc.MaxY = c.Center.Y + c.Radius;
                for (int k = 0; k < 32; k++)
                {
                    double a = k * Tau / 32.0;
                    acc.PolySamples.Add(new Pt2(c.Center.X + c.Radius * Math.Cos(a), c.Center.Y + c.Radius * Math.Sin(a)));
                }
                break;
            }
            case Curve2d.Ellipse el:
            {
                if (Math.Abs(Math.Abs(el.EndAngleRad - el.StartAngleRad) - Tau) > 1e-4)
                    throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", "ellipse must be closed.");
                AccumulateParametricSegment(acc, origin, 0.0, Tau, 4, t =>
                    (EllipsePointAtParam(el.Center, el.MajorAxis, el.RadiusRatio, t),
                     EllipseDerivAtParam(el.MajorAxis, el.RadiusRatio, t)));
                double halfW = Math.Sqrt(el.MajorAxis.X * el.MajorAxis.X + Math.Pow(el.RadiusRatio * el.MajorAxis.Y, 2));
                double halfH = Math.Sqrt(el.MajorAxis.Y * el.MajorAxis.Y + Math.Pow(el.RadiusRatio * el.MajorAxis.X, 2));
                acc.MinX = el.Center.X - halfW;
                acc.MaxX = el.Center.X + halfW;
                acc.MinY = el.Center.Y - halfH;
                acc.MaxY = el.Center.Y + halfH;
                acc.PolySamples = SampleEllipse(el.Center, el.MajorAxis, el.RadiusRatio, 0.0, Tau, 32);
                break;
            }
            case Curve2d.LwPolyline pl:
            {
                if (pl.Vertices.Count < 2)
                    throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", "closed polyline requires >= 2 vertices.");
                var first = new Pt2(pl.Vertices[0].X, pl.Vertices[0].Y);
                var last = new Pt2(pl.Vertices[^1].X, pl.Vertices[^1].Y);
                double gap = first.Dist(last);
                if (!pl.Closed && gap > 1e-6)
                    throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", $"polyline is open (gap={gap:F6} m).");
                var eff = (!pl.Closed && gap <= 1e-6 && pl.Vertices.Count >= 3)
                    ? pl.Vertices.Take(pl.Vertices.Count - 1).ToList()
                    : pl.Vertices;
                for (int i = 0; i < eff.Count; i++)
                {
                    var v0 = eff[i];
                    var v1 = eff[(i + 1) % eff.Count];
                    var p0 = new Pt2(v0.X, v0.Y);
                    var p1 = new Pt2(v1.X, v1.Y);
                    var arcOpt = BulgeSegmentToArc(v0, v1);
                    if (arcOpt.HasValue)
                    {
                        var (center, rad, sa, ea) = arcOpt.Value;
                        double sweep = ArcSweepCcw(sa, ea);
                        double t0 = v0.Bulge >= 0.0 ? sa : ea;
                        double t1 = v0.Bulge >= 0.0 ? sa + sweep : ea - sweep;
                        int sub = Math.Clamp((int)Math.Ceiling(sweep / (Math.PI * 0.5)), 1, 4);
                        AccumulateParametricSegment(acc, origin, t0, t1, sub, t =>
                            (new Pt2(center.X + rad * Math.Cos(t), center.Y + rad * Math.Sin(t)),
                             new Pt2(-rad * Math.Sin(t), rad * Math.Cos(t))));
                        double lo = Math.Min(t0, t1), hi = Math.Max(t0, t1);
                        for (int ck = -4; ck <= 8; ck++)
                        {
                            double ang = ck * (Math.PI * 0.5);
                            if (ang >= lo - 1e-9 && ang <= hi + 1e-9)
                            {
                                var cp = new Pt2(center.X + rad * Math.Cos(ang), center.Y + rad * Math.Sin(ang));
                                acc.MinX = Math.Min(acc.MinX, cp.X);
                                acc.MinY = Math.Min(acc.MinY, cp.Y);
                                acc.MaxX = Math.Max(acc.MaxX, cp.X);
                                acc.MaxY = Math.Max(acc.MaxY, cp.Y);
                            }
                        }
                    }
                    else
                    {
                        AccumulateParametricSegment(acc, origin, 0.0, 1.0, 1, t =>
                            (new Pt2(p0.X + (p1.X - p0.X) * t, p0.Y + (p1.Y - p0.Y) * t),
                             new Pt2(p1.X - p0.X, p1.Y - p0.Y)));
                    }
                }
                acc.PolySamples = SampleCurvePointsDense(new Curve2d.LwPolyline(eff, true));
                break;
            }
            case Curve2d.Spline sp:
            {
                var pts = sp.FitPoints.Count > 0 ? sp.FitPoints : sp.ControlPoints;
                if (pts.Count < 3 || (!sp.Closed && pts[0].Dist(pts[^1]) > 1e-6))
                    throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", "spline must be closed with >= 3 points.");
                for (int i = 0; i < pts.Count; i++)
                {
                    var p0 = pts[i];
                    var p1 = pts[(i + 1) % pts.Count];
                    AccumulateParametricSegment(acc, origin, 0.0, 1.0, 1, t =>
                        (new Pt2(p0.X + (p1.X - p0.X) * t, p0.Y + (p1.Y - p0.Y) * t),
                         new Pt2(p1.X - p0.X, p1.Y - p0.Y)));
                }
                acc.PolySamples = pts.ToList();
                break;
            }
            default:
                throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", "entity type cannot define a closed planar region.");
        }

        if (Math.Abs(acc.AreaSigned) <= 1e-12 || !double.IsFinite(acc.AreaSigned))
            throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", "closed loop has zero or non-finite area.");
        double sign = acc.AreaSigned >= 0.0 ? 1.0 : -1.0;
        acc.AreaSigned *= sign;
        acc.MxRaw *= sign;
        acc.MyRaw *= sign;
        acc.IxxRaw *= sign;
        acc.IyyRaw *= sign;
        acc.IxyRaw *= sign;
        return acc;
    }

    public static (double AreaM2, double PerimeterM, Pt2 CentroidM) MeasureSingleClosedLoop2d(Curve2d curve)
    {
        var origin = PickCurveOrigin(curve);
        var m = IntegrateClosedCurveMoments(curve, origin);
        return (m.AreaSigned, m.Perimeter, new Pt2(origin.X + m.MyRaw / m.AreaSigned, origin.Y + m.MxRaw / m.AreaSigned));
    }

    public static AutoCadAreaAndPerimeterReportDto MeasureClosedAreaAndPerimeter2d(
        IReadOnlyList<(string Handle, Curve2d Curve, double? NativeAreaM2)> outer,
        IReadOnlyList<(string Handle, Curve2d Curve, double? NativeAreaM2)> holes,
        double? thicknessM)
    {
        if (outer.Count == 0)
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "outer loop list cannot be empty.");
        var origin = PickCurveOrigin(outer[0].Curve);
        double grossArea = 0.0, outerPerim = 0.0, mxSum = 0.0, mySum = 0.0;
        var breakdown = new List<AutoCadLoopAreaBreakdownDto>();
        var outerSamples = new List<List<Pt2>>();

        foreach (var (h, c, nativeArea) in outer)
        {
            var m = IntegrateClosedCurveMoments(c, origin);
            var cen = new Pt2(origin.X + m.MyRaw / m.AreaSigned, origin.Y + m.MxRaw / m.AreaSigned);
            grossArea += m.AreaSigned;
            outerPerim += m.Perimeter;
            mxSum += m.MxRaw;
            mySum += m.MyRaw;
            outerSamples.Add(m.PolySamples);
            breakdown.Add(new AutoCadLoopAreaBreakdownDto
            {
                Handle = h, Role = "outer", AreaM2 = m.AreaSigned, PerimeterM = m.Perimeter,
                CentroidM = [cen.X, cen.Y], NativeAcadAreaM2 = nativeArea
            });
        }

        double holesArea = 0.0, holesPerim = 0.0;
        foreach (var (h, c, nativeArea) in holes)
        {
            var m = IntegrateClosedCurveMoments(c, origin);
            var cen = new Pt2(origin.X + m.MyRaw / m.AreaSigned, origin.Y + m.MxRaw / m.AreaSigned);
            if (!outerSamples.Any(poly => PointInPolygon(cen, poly)))
                throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", $"inner hole '{h}' centroid lies outside outer loop(s).");
            holesArea += m.AreaSigned;
            holesPerim += m.Perimeter;
            mxSum -= m.MxRaw;
            mySum -= m.MyRaw;
            breakdown.Add(new AutoCadLoopAreaBreakdownDto
            {
                Handle = h, Role = "hole", AreaM2 = m.AreaSigned, PerimeterM = m.Perimeter,
                CentroidM = [cen.X, cen.Y], NativeAcadAreaM2 = nativeArea
            });
        }

        double netArea = grossArea - holesArea;
        if (netArea <= 1e-12)
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "holes area meets or exceeds outer gross area.");
        return new AutoCadAreaAndPerimeterReportDto
        {
            GrossAreaM2 = grossArea,
            HolesAreaM2 = holesArea,
            NetAreaM2 = netArea,
            OuterPerimeterM = outerPerim,
            TotalPerimeterWithHolesM = outerPerim + holesPerim,
            CentroidM = [origin.X + mySum / netArea, origin.Y + mxSum / netArea],
            ComputedVolumeM3 = thicknessM.HasValue ? netArea * thicknessM.Value : null,
            PerEntityBreakdown = breakdown
        };
    }

    private static Pt2 ClosestPointOnAtomic(AtomicSeg seg, bool unboundedStart, bool unboundedEnd, Pt2 p)
    {
        if (!seg.IsArc)
        {
            double abx = seg.P1.X - seg.P0.X, aby = seg.P1.Y - seg.P0.Y;
            double len2 = abx * abx + aby * aby;
            if (len2 <= 1e-18) return seg.P0;
            double t = ((p.X - seg.P0.X) * abx + (p.Y - seg.P0.Y) * aby) / len2;
            if (!unboundedStart && t < 0.0) t = 0.0;
            if (!unboundedEnd && t > 1.0) t = 1.0;
            return new Pt2(seg.P0.X + t * abx, seg.P0.Y + t * aby);
        }
        bool isFull = Math.Abs(ArcSweepCcw(seg.StartRad, seg.EndRad) - Tau) <= 1e-6;
        double dx = p.X - seg.Center.X, dy = p.Y - seg.Center.Y;
        double d = Math.Sqrt(dx * dx + dy * dy);
        double ang = Math.Atan2(dy, dx);
        if (isFull)
        {
            if (d <= 1e-15) return new Pt2(seg.Center.X + seg.Radius, seg.Center.Y);
            return new Pt2(seg.Center.X + seg.Radius * (dx / d), seg.Center.Y + seg.Radius * (dy / d));
        }
        if (d > 1e-15 && AngleInCcwArc(ang, seg.StartRad, seg.EndRad, 1e-9))
            return new Pt2(seg.Center.X + seg.Radius * Math.Cos(ang), seg.Center.Y + seg.Radius * Math.Sin(ang));
        var p0 = new Pt2(seg.Center.X + seg.Radius * Math.Cos(seg.StartRad), seg.Center.Y + seg.Radius * Math.Sin(seg.StartRad));
        var p1 = new Pt2(seg.Center.X + seg.Radius * Math.Cos(seg.EndRad), seg.Center.Y + seg.Radius * Math.Sin(seg.EndRad));
        return p.Dist(p0) <= p.Dist(p1) ? p0 : p1;
    }

    public static Pt2 ClosestPointOnCurve2d(Curve2d curve, Pt2 p)
    {
        bool us = curve is Curve2d.XLine;
        bool ue = curve is Curve2d.Ray or Curve2d.XLine;
        var segs = CurveToSegments(curve);
        if (segs.Count == 0)
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "curve contains no measurable segments.");
        var best = ClosestPointOnAtomic(segs[0], us, ue, p);
        double bestD = p.Dist(best);
        for (int i = 1; i < segs.Count; i++)
        {
            var cand = ClosestPointOnAtomic(segs[i], us, ue, p);
            double d = p.Dist(cand);
            if (d < bestD) { bestD = d; best = cand; }
        }
        return best;
    }

    private static List<Pt2> SegCandidatePoints(AtomicSeg seg)
    {
        if (!seg.IsArc) return [seg.P0, seg.P1];
        double sweep = ArcSweepCcw(seg.StartRad, seg.EndRad);
        if (Math.Abs(sweep - Tau) <= 1e-6)
            return [new Pt2(seg.Center.X + seg.Radius, seg.Center.Y)];
        double mid = seg.StartRad + 0.5 * sweep;
        return
        [
            new(seg.Center.X + seg.Radius * Math.Cos(seg.StartRad), seg.Center.Y + seg.Radius * Math.Sin(seg.StartRad)),
            new(seg.Center.X + seg.Radius * Math.Cos(mid), seg.Center.Y + seg.Radius * Math.Sin(mid)),
            new(seg.Center.X + seg.Radius * Math.Cos(seg.EndRad), seg.Center.Y + seg.Radius * Math.Sin(seg.EndRad)),
        ];
    }

    public static (Pt2 WitnessA, Pt2 WitnessB, bool Intersects) ClosestPointsBetweenCurves2d(Curve2d a, Curve2d b)
    {
        var hits = ComputeCurveIntersections(a, b, "none", 1e-9);
        if (hits.Count > 0) return (hits[0].Point, hits[0].Point, true);
        bool aus = a is Curve2d.XLine, aue = a is Curve2d.Ray or Curve2d.XLine;
        bool bus = b is Curve2d.XLine, bue = b is Curve2d.Ray or Curve2d.XLine;
        var segsA = CurveToSegments(a);
        var segsB = CurveToSegments(b);
        if (segsA.Count == 0 || segsB.Count == 0)
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "curve contains no measurable segments.");
        Pt2 bestA = default, bestB = default;
        double bestD = double.PositiveInfinity;
        void Consider(Pt2 pa, Pt2 pb)
        {
            double d = pa.Dist(pb);
            if (d < bestD) { bestD = d; bestA = pa; bestB = pb; }
        }
        foreach (var sa in segsA)
        {
            foreach (var sb in segsB)
            {
                foreach (var pt in SegCandidatePoints(sa)) Consider(pt, ClosestPointOnAtomic(sb, bus, bue, pt));
                foreach (var pt in SegCandidatePoints(sb)) Consider(ClosestPointOnAtomic(sa, aus, aue, pt), pt);
                if (!sa.IsArc && sb.IsArc)
                {
                    var pa = ClosestPointOnAtomic(sa, aus, aue, sb.Center);
                    Consider(pa, ClosestPointOnAtomic(sb, bus, bue, pa));
                }
                else if (sa.IsArc && !sb.IsArc)
                {
                    var pb = ClosestPointOnAtomic(sb, bus, bue, sa.Center);
                    Consider(ClosestPointOnAtomic(sa, aus, aue, pb), pb);
                }
                else if (sa.IsArc && sb.IsArc)
                {
                    double dx = sb.Center.X - sa.Center.X, dy = sb.Center.Y - sa.Center.Y;
                    double dd = Math.Sqrt(dx * dx + dy * dy);
                    if (dd > 1e-12)
                    {
                        double angAb = Math.Atan2(dy, dx), angBa = Math.Atan2(-dy, -dx);
                        bool fa = Math.Abs(ArcSweepCcw(sa.StartRad, sa.EndRad) - Tau) <= 1e-6;
                        bool fb = Math.Abs(ArcSweepCcw(sb.StartRad, sb.EndRad) - Tau) <= 1e-6;
                        foreach (var (aa, ab) in new[] { (angAb, angBa), (angAb, angAb), (angBa, angBa), (angBa, angAb) })
                        {
                            if ((fa || AngleInCcwArc(aa, sa.StartRad, sa.EndRad, 1e-9)) &&
                                (fb || AngleInCcwArc(ab, sb.StartRad, sb.EndRad, 1e-9)))
                            {
                                Consider(
                                    new Pt2(sa.Center.X + sa.Radius * Math.Cos(aa), sa.Center.Y + sa.Radius * Math.Sin(aa)),
                                    new Pt2(sb.Center.X + sb.Radius * Math.Cos(ab), sb.Center.Y + sb.Radius * Math.Sin(ab)));
                            }
                        }
                    }
                }
            }
        }
        return (bestA, bestB, false);
    }

    public static AutoCadDistanceMeasurementDto MeasureDistance2d(Pt2? p1, Pt2? p2, Curve2d? ca, Curve2d? cb)
    {
        Pt2 wa, wb;
        bool intersects;
        if (p1.HasValue && p2.HasValue && ca is null && cb is null)
        {
            wa = p1.Value; wb = p2.Value; intersects = wa.Dist(wb) <= 1e-9;
        }
        else if (p1.HasValue && ca is not null && p2 is null && cb is null)
        {
            wa = p1.Value; wb = ClosestPointOnCurve2d(ca, wa); intersects = wa.Dist(wb) <= 1e-9;
        }
        else if (ca is not null && cb is not null && p1 is null && p2 is null)
        {
            (wa, wb, intersects) = ClosestPointsBetweenCurves2d(ca, cb);
        }
        else
        {
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "measure_distance expects point+point, point+curve, or curve+curve.");
        }
        double dx = wb.X - wa.X, dy = wb.Y - wa.Y;
        double dist = Math.Sqrt(dx * dx + dy * dy);
        double ang = dist <= 1e-15 ? 0.0 : NormAngle0To2Pi(Math.Atan2(dy, dx)) * (180.0 / Math.PI);
        return new AutoCadDistanceMeasurementDto
        {
            Distance2dM = dist, DeltaXM = dx, DeltaYM = dy, AngleInXyDeg = ang,
            WitnessPointAM = [wa.X, wa.Y], WitnessPointBM = [wb.X, wb.Y], EntitiesIntersect = intersects
        };
    }

    private static Curve2d ExtractSegmentOrCurve(Curve2d c, int? segIdx)
    {
        if (c is not Curve2d.LwPolyline pl) return c;
        if (segIdx.HasValue)
        {
            int n = pl.Vertices.Count;
            int count = pl.Closed ? n : Math.Max(0, n - 1);
            if (segIdx.Value < 0 || segIdx.Value >= count)
                throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", $"segment_index {segIdx.Value} out of range [0, {count}).");
            var v0 = pl.Vertices[segIdx.Value];
            var v1 = pl.Vertices[(segIdx.Value + 1) % n];
            var arc = BulgeSegmentToArc(v0, v1);
            return arc.HasValue
                ? new Curve2d.Arc(arc.Value.Center, arc.Value.Radius, arc.Value.StartRad, arc.Value.EndRad)
                : new Curve2d.Line(new Pt2(v0.X, v0.Y), new Pt2(v1.X, v1.Y));
        }
        if (pl.Vertices.Count >= 2)
        {
            var arc = BulgeSegmentToArc(pl.Vertices[0], pl.Vertices[1]);
            return arc.HasValue
                ? new Curve2d.Arc(arc.Value.Center, arc.Value.Radius, arc.Value.StartRad, arc.Value.EndRad)
                : new Curve2d.Line(new Pt2(pl.Vertices[0].X, pl.Vertices[0].Y), new Pt2(pl.Vertices[1].X, pl.Vertices[1].Y));
        }
        return c;
    }

    private static (Pt2 Base, Pt2 UnitDir) ExtractLineRay(Curve2d c) => c switch
    {
        Curve2d.Line l => l.Start.Dist(l.End) > 1e-12
            ? (l.Start, l.End.Sub(l.Start).Scale(1.0 / l.Start.Dist(l.End)))
            : throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "zero-length line."),
        Curve2d.Ray r when r.Dir.Norm() > 1e-12 => (r.Base, r.Dir.Scale(1.0 / r.Dir.Norm())),
        Curve2d.XLine x when x.Dir.Norm() > 1e-12 => (x.Base, x.Dir.Scale(1.0 / x.Dir.Norm())),
        _ => throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "expected LINE, RAY, XLINE, or straight polyline segment.")
    };

    public static AutoCadAngleAndCurvatureReportDto MeasureAngleAndCurvature2d(
        Curve2d curveA, int? segA, Curve2d? curveB, int? segB, double angularTolDeg)
    {
        var aSub = ExtractSegmentOrCurve(curveA, segA);
        var rep = new AutoCadAngleAndCurvatureReportDto();
        if (aSub is Curve2d.Circle ci)
        {
            rep.RadiusM = ci.Radius;
            rep.DiameterM = 2.0 * ci.Radius;
            rep.CenterM = [ci.Center.X, ci.Center.Y];
            rep.SweepAngleDeg = 360.0;
            rep.ChordLengthM = 0.0;
            rep.ArcLengthM = Tau * ci.Radius;
            rep.SagittaM = 2.0 * ci.Radius;
        }
        else if (aSub is Curve2d.Arc ar)
        {
            double sweep = ArcSweepCcw(ar.StartAngleRad, ar.EndAngleRad);
            var p0 = new Pt2(ar.Center.X + ar.Radius * Math.Cos(ar.StartAngleRad), ar.Center.Y + ar.Radius * Math.Sin(ar.StartAngleRad));
            var p1 = new Pt2(ar.Center.X + ar.Radius * Math.Cos(ar.EndAngleRad), ar.Center.Y + ar.Radius * Math.Sin(ar.EndAngleRad));
            rep.RadiusM = ar.Radius;
            rep.DiameterM = 2.0 * ar.Radius;
            rep.CenterM = [ar.Center.X, ar.Center.Y];
            rep.SweepAngleDeg = sweep * (180.0 / Math.PI);
            rep.ChordLengthM = p0.Dist(p1);
            rep.ArcLengthM = ar.Radius * sweep;
            rep.SagittaM = ar.Radius * (1.0 - Math.Cos(0.5 * sweep));
        }

        if (curveB is not null)
        {
            var bSub = ExtractSegmentOrCurve(curveB, segB);
            var (pa, ua) = ExtractLineRay(aSub);
            var (pb, ub) = ExtractLineRay(bSub);
            double dot = Math.Clamp(ua.Dot(ub), -1.0, 1.0);
            double cross = ua.Cross(ub);
            double directedDeg = Math.Acos(dot) * (180.0 / Math.PI);
            double acute = Math.Min(directedDeg, 180.0 - directedDeg);
            double obtuse = 180.0 - acute;
            double ccw = NormAngle0To2Pi(Math.Atan2(cross, dot)) * (180.0 / Math.PI);
            bool isPar = acute <= angularTolDeg;
            bool isPerp = Math.Abs(acute - 90.0) <= angularTolDeg;
            double[]? interPt = null;
            if (!isPar && Math.Abs(cross) > 1e-12)
            {
                double t = pb.Sub(pa).Cross(ub) / cross;
                var ix = pa.Add(ua.Scale(t));
                interPt = [ix.X, ix.Y];
            }
            rep.AcuteAngleDeg = acute;
            rep.ObtuseAngleDeg = obtuse;
            rep.CcwAngleDeg = ccw;
            rep.IsParallel = isPar;
            rep.IsPerpendicular = isPerp;
            rep.IntersectionPointM = interPt;
        }
        return rep;
    }

    public static AutoCadSectionProperties2dDto ComputeSectionProperties2d(Curve2d outer, IReadOnlyList<Curve2d> voids)
    {
        var origin = PickCurveOrigin(outer);
        var om = IntegrateClosedCurveMoments(outer, origin);
        double area = om.AreaSigned, perim = om.Perimeter;
        double mx = om.MxRaw, my = om.MyRaw, ixx0 = om.IxxRaw, iyy0 = om.IyyRaw, ixy0 = om.IxyRaw;

        for (int i = 0; i < voids.Count; i++)
        {
            var vm = IntegrateClosedCurveMoments(voids[i], origin);
            var vc = new Pt2(origin.X + vm.MyRaw / vm.AreaSigned, origin.Y + vm.MxRaw / vm.AreaSigned);
            if (!PointInPolygon(vc, om.PolySamples))
                throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", $"inner void index {i} lies outside outer boundary.");
            area -= vm.AreaSigned;
            perim += vm.Perimeter;
            mx -= vm.MxRaw;
            my -= vm.MyRaw;
            ixx0 -= vm.IxxRaw;
            iyy0 -= vm.IyyRaw;
            ixy0 -= vm.IxyRaw;
        }
        if (area <= 1e-12)
            throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", "net cross-section area must be positive.");

        double dxC = my / area, dyC = mx / area;
        double cx = origin.X + dxC, cy = origin.Y + dyC;
        double ixx = Math.Max(0.0, ixx0 - area * dyC * dyC);
        double iyy = Math.Max(0.0, iyy0 - area * dxC * dxC);
        double ixy = ixy0 - area * dxC * dyC;
        double jz = ixx + iyy;
        double iAvg = 0.5 * (ixx + iyy);
        double delta = Math.Sqrt(Math.Pow(0.5 * (ixx - iyy), 2) + ixy * ixy);
        double i1 = iAvg + delta, i2 = Math.Max(0.0, iAvg - delta);
        double principalDeg = delta <= 1e-14 ? 0.0 : 0.5 * Math.Atan2(-2.0 * ixy, ixx - iyy) * (180.0 / Math.PI);
        double rx = Math.Sqrt(ixx / area), ry = Math.Sqrt(iyy / area);
        double yExt = Math.Max(Math.Abs(om.MaxY - cy), Math.Abs(om.MinY - cy));
        double xExt = Math.Max(Math.Abs(om.MaxX - cx), Math.Abs(om.MinX - cx));
        return new AutoCadSectionProperties2dDto
        {
            AreaM2 = area, PerimeterM = perim, CentroidXM = cx, CentroidYM = cy,
            IxxCentroidM4 = ixx, IyyCentroidM4 = iyy, IxyCentroidM4 = ixy, PolarJzM4 = jz,
            IPrincipalMaxM4 = i1, IPrincipalMinM4 = i2, PrincipalAngleDeg = principalDeg,
            RxM = rx, RyM = ry,
            WxMinM3 = yExt > 1e-12 ? ixx / yExt : 0.0,
            WyMinM3 = xExt > 1e-12 ? iyy / xExt : 0.0
        };
    }

    public sealed record ParsedCallout(string Kind, double Value, double WidthM = 0.0, double HeightM = 0.0);

    public static ParsedCallout? ParseEngineeringCallout(string raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return null;
        string clean = Regex.Replace(raw, @"(?<=\d),(?=\d)", ".");
        string lower = clean.ToLowerInvariant();

        var mArea = Regex.Match(lower, @"(?<![a-z0-9])(\d+(?:\.\d+)?)\s*(m2|m²|sqm|cm2|cm²|mm2|mm²)");
        if (mArea.Success && double.TryParse(mArea.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double av))
        {
            string u = mArea.Groups[2].Value;
            double f = u.StartsWith("mm") ? 1e-6 : u.StartsWith("cm") ? 1e-4 : 1.0;
            return new ParsedCallout("enclosed_area", av * f);
        }

        var mLenAssign = Regex.Match(lower, @"\bl\s*=\s*(\d+(?:\.\d+)?)\s*(mm|cm|m)?");
        if (mLenAssign.Success && double.TryParse(mLenAssign.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double lv))
        {
            string u = mLenAssign.Groups[2].Value;
            double f = u == "mm" ? 0.001 : u == "cm" ? 0.01 : 1.0;
            return new ParsedCallout("length", lv * f);
        }

        var mSec = Regex.Match(lower, @"(?<![a-z0-9])(\d+(?:\.\d+)?)\s*[x×*]\s*(\d+(?:\.\d+)?)\s*(mm|cm|m\b)?");
        if (mSec.Success
            && double.TryParse(mSec.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double wRaw)
            && double.TryParse(mSec.Groups[2].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double hRaw))
        {
            string u = mSec.Groups[3].Value;
            double f = u == "mm" ? 0.001 : u == "cm" ? 0.01 : u == "m" ? 1.0 :
                (wRaw >= 100.0 && hRaw >= 100.0 ? 0.001 : (wRaw >= 10.0 && hRaw >= 10.0 ? 0.01 : 1.0));
            double wm = wRaw * f, hm = hRaw * f;
            return new ParsedCallout("rectangular_section", wm * hm, wm, hm);
        }

        var mAreaLbl = Regex.Match(lower, @"(?:\balan|\barea|\ba)\s*=\s*(\d+(?:\.\d+)?)");
        if (mAreaLbl.Success && double.TryParse(mAreaLbl.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double av2))
            return new ParsedCallout("enclosed_area", av2);

        var mLen = Regex.Match(lower, @"(?<![a-z0-9])(\d+(?:\.\d+)?)\s*(mm|cm|m\b)");
        if (mLen.Success && double.TryParse(mLen.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double lv2))
        {
            string u = mLen.Groups[2].Value;
            double f = u == "mm" ? 0.001 : u == "cm" ? 0.01 : 1.0;
            return new ParsedCallout("length", lv2 * f);
        }
        return null;
    }

    public sealed record CrosscheckAnnotationInput(string Handle, string Layer, string RawText, Pt2 Location, double? DimActualM);
    public sealed record CrosscheckGeomInput(string Handle, Curve2d Curve);

    public static AutoCadAnnotationCrosscheckReportDto CrosscheckAnnotationsAndQuantities(
        IReadOnlyList<CrosscheckAnnotationInput> annotations,
        IReadOnlyList<CrosscheckGeomInput> geometries,
        double areaRelTolerance,
        double lengthAbsToleranceM,
        double maxSearchRadiusM)
    {
        var closedLoops = new List<(string Handle, Curve2d Curve, double AreaM2, Pt2 Centroid, List<Pt2> Samples, double Bw, double Bh)>();
        var openCurves = new List<(string Handle, Curve2d Curve, double LengthM)>();
        foreach (var g in geometries)
        {
            try
            {
                var cm = MeasureCurveMetrics2d(g.Curve, false);
                openCurves.Add((g.Handle, g.Curve, cm.LengthM));
                if (cm.IsClosed)
                {
                    var (area, _, cen) = MeasureSingleClosedLoop2d(g.Curve);
                    var samples = SampleCurvePointsDense(g.Curve, 12);
                    double minX = double.PositiveInfinity, minY = double.PositiveInfinity, maxX = double.NegativeInfinity, maxY = double.NegativeInfinity;
                    foreach (var p in samples) { minX = Math.Min(minX, p.X); minY = Math.Min(minY, p.Y); maxX = Math.Max(maxX, p.X); maxY = Math.Max(maxY, p.Y); }
                    closedLoops.Add((g.Handle, g.Curve, area, cen, samples, maxX - minX, maxY - minY));
                }
            }
            catch { /* skip non-measurable geometry */ }
        }

        var rep = new AutoCadAnnotationCrosscheckReportDto();
        foreach (var ann in annotations)
        {
            var parsed = ParseEngineeringCallout(ann.RawText);
            if (parsed is null)
            {
                if (ann.DimActualM.HasValue && double.TryParse(Regex.Replace(ann.RawText.Trim(), @"(?<=\d),(?=\d)", "."), NumberStyles.Float, CultureInfo.InvariantCulture, out double dv))
                    parsed = new ParsedCallout("length", dv);
                else if (Regex.IsMatch(ann.RawText, @"(?:m2|m²|l=|area=)", RegexOptions.IgnoreCase) && !ann.RawText.Any(char.IsDigit))
                {
                    rep.TotalCheckedAnnotations++;
                    rep.UnboundAnnotations.Add(new AutoCadUnboundAnnotationDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        LocationM = [ann.Location.X, ann.Location.Y],
                        Reason = "Malformed engineering quantity callout with no valid numeric value."
                    });
                    continue;
                }
                else
                {
                    rep.SkippedNonQuantityTextsCount++;
                    continue;
                }
            }

            rep.TotalCheckedAnnotations++;
            if (parsed.Kind is "enclosed_area" or "rectangular_section")
            {
                var containing = closedLoops.Where(l => l.Samples.Count >= 3 && PointInPolygon(ann.Location, l.Samples))
                    .OrderBy(l => l.AreaM2).ToList();
                var target = containing.Count > 0
                    ? containing[0]
                    : closedLoops.Select(l => (D: ann.Location.Dist(ClosestPointOnCurve2d(l.Curve, ann.Location)), Loop: l))
                        .Where(x => x.D <= maxSearchRadiusM).OrderBy(x => x.D).Select(x => x.Loop).FirstOrDefault();
                if (string.IsNullOrEmpty(target.Handle))
                {
                    rep.UnboundAnnotations.Add(new AutoCadUnboundAnnotationDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        LocationM = [ann.Location.X, ann.Location.Y],
                        Reason = $"No enclosing or nearby closed boundary within {maxSearchRadiusM} m."
                    });
                    continue;
                }
                double delta = Math.Abs(parsed.Value - target.AreaM2);
                double rel = delta / Math.Max(Math.Abs(target.AreaM2), 1e-9);
                bool ok = rel <= areaRelTolerance;
                if (ok && parsed.Kind == "rectangular_section")
                {
                    double eMin = Math.Min(parsed.WidthM, parsed.HeightM), eMax = Math.Max(parsed.WidthM, parsed.HeightM);
                    double gMin = Math.Min(target.Bw, target.Bh), gMax = Math.Max(target.Bw, target.Bh);
                    ok = Math.Abs(eMin - gMin) <= lengthAbsToleranceM && Math.Abs(eMax - gMax) <= lengthAbsToleranceM;
                }
                if (ok)
                {
                    rep.VerifiedMatches.Add(new AutoCadAnnotationCrosscheckMatchDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        CalloutKind = parsed.Kind, ParsedValue = parsed.Value, MeasuredValue = target.AreaM2,
                        Unit = "m2", GeometryHandle = target.Handle, Delta = delta, RelError = rel
                    });
                }
                else
                {
                    rep.Discrepancies.Add(new AutoCadAnnotationCrosscheckDiscrepancyDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        CalloutKind = parsed.Kind, ParsedValue = parsed.Value, MeasuredValue = target.AreaM2,
                        Unit = "m2", GeometryHandle = target.Handle, Delta = delta, RelError = rel,
                        Reason = $"Callout {parsed.Kind} ({parsed.Value:F4} m2) disagrees with geometry ({target.AreaM2:F4} m2)."
                    });
                }
            }
            else if (ann.DimActualM.HasValue)
            {
                double delta = Math.Abs(parsed.Value - ann.DimActualM.Value);
                double rel = delta / Math.Max(Math.Abs(ann.DimActualM.Value), 1e-9);
                if (delta <= lengthAbsToleranceM)
                {
                    rep.VerifiedMatches.Add(new AutoCadAnnotationCrosscheckMatchDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        CalloutKind = "dimension_override", ParsedValue = parsed.Value, MeasuredValue = ann.DimActualM.Value,
                        Unit = "m", GeometryHandle = ann.Handle, Delta = delta, RelError = rel
                    });
                }
                else
                {
                    rep.Discrepancies.Add(new AutoCadAnnotationCrosscheckDiscrepancyDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        CalloutKind = "dimension_override", ParsedValue = parsed.Value, MeasuredValue = ann.DimActualM.Value,
                        Unit = "m", GeometryHandle = ann.Handle, Delta = delta, RelError = rel,
                        Reason = $"Overridden DIMENSION text {parsed.Value:F4} m disagrees with actual {ann.DimActualM.Value:F4} m."
                    });
                }
            }
            else
            {
                var nearest = openCurves.Select(c => (D: ann.Location.Dist(ClosestPointOnCurve2d(c.Curve, ann.Location)), Item: c))
                    .Where(x => x.D <= maxSearchRadiusM).OrderBy(x => x.D).FirstOrDefault();
                if (string.IsNullOrEmpty(nearest.Item.Handle))
                {
                    rep.UnboundAnnotations.Add(new AutoCadUnboundAnnotationDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        LocationM = [ann.Location.X, ann.Location.Y],
                        Reason = $"No nearby curve within {maxSearchRadiusM} m for length callout."
                    });
                    continue;
                }
                double delta = Math.Abs(parsed.Value - nearest.Item.LengthM);
                double rel = delta / Math.Max(Math.Abs(nearest.Item.LengthM), 1e-9);
                if (delta <= lengthAbsToleranceM)
                {
                    rep.VerifiedMatches.Add(new AutoCadAnnotationCrosscheckMatchDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        CalloutKind = "length", ParsedValue = parsed.Value, MeasuredValue = nearest.Item.LengthM,
                        Unit = "m", GeometryHandle = nearest.Item.Handle, Delta = delta, RelError = rel
                    });
                }
                else
                {
                    rep.Discrepancies.Add(new AutoCadAnnotationCrosscheckDiscrepancyDto
                    {
                        AnnotationHandle = ann.Handle, AnnotationLayer = ann.Layer, RawText = ann.RawText,
                        CalloutKind = "length", ParsedValue = parsed.Value, MeasuredValue = nearest.Item.LengthM,
                        Unit = "m", GeometryHandle = nearest.Item.Handle, Delta = delta, RelError = rel,
                        Reason = $"Callout length {parsed.Value:F4} m disagrees with curve length {nearest.Item.LengthM:F4} m."
                    });
                }
            }
        }
        rep.VerifiedMatchesCount = rep.VerifiedMatches.Count;
        rep.IsClean = rep.Discrepancies.Count == 0 && rep.UnboundAnnotations.Count == 0;
        return rep;
    }
}
