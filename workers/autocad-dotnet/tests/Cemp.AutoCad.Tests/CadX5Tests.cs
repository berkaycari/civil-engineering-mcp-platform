using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Worker;

namespace Cemp.AutoCad.Tests;

internal static class CadX5Tests
{
    private static void Require(bool cond, string msg)
    {
        if (!cond) throw new InvalidOperationException($"CAD-X5 Assertion failed: {msg}");
    }

    private static void RequireThrowsCode(Action act, string expectedCode, string msg)
    {
        try
        {
            act();
        }
        catch (ProtocolValidationException ex) when (ex.ErrorCode == expectedCode)
        {
            return;
        }
        throw new InvalidOperationException($"CAD-X5 Assertion failed ({msg}): expected '{expectedCode}'");
    }

    public static Task RunAsync()
    {
        // 1. Validate MeasureAndAnalyze 10 allowed actions & fail-closed contract checks
        Require(AutoCadMeasureAndAnalyzeRequest.AllowedActions.Count == 10,
            $"Expected 10 measure actions, got {AutoCadMeasureAndAnalyzeRequest.AllowedActions.Count}");

        RequireThrowsCode(() =>
            new AutoCadMeasureAndAnalyzeRequest { Action = "measure_curves", Handles = [] }.Validate(),
            "ERR_INVALID_HANDLE", "measure_curves empty handles must fail");

        RequireThrowsCode(() =>
            new AutoCadMeasureAndAnalyzeRequest { Action = "measure_area_and_perimeter", OuterHandles = ["10"], ThicknessMForVolume = -1.0 }.Validate(),
            "ERR_INVALID_GEOMETRY", "negative thickness must fail");

        RequireThrowsCode(() =>
            new AutoCadMeasureAndAnalyzeRequest { Action = "measure_distance", Point1 = [0.0, 0.0] }.Validate(),
            "ERR_INVALID_GEOMETRY", "measure_distance single operand must fail");

        RequireThrowsCode(() =>
            new AutoCadMeasureAndAnalyzeRequest { Action = "measure_section_properties_2d" }.Validate(),
            "ERR_INVALID_HANDLE", "measure_section_properties_2d missing outer_handle must fail");

        // 2. Analytical Geometry Benchmarks (#71-#75) in CadGeometry2dSolver
        var semi = new Curve2d.LwPolyline([new(0.0, 0.0, 0.0), new(2.0, 0.0, 1.0)], true);
        var cm = CadGeometry2dSolver.MeasureCurveMetrics2d(semi, true);
        Require(Math.Abs(cm.LengthM - (2.0 + Math.PI)) < 1e-10, "semicircle bulge length");
        Require(cm.IsClosed && cm.Segments.Count == 2, "semicircle segments");

        // UTM-shifted 0.4 x 0.8 rectangle section properties
        double x0 = 500_000.0, y0 = 4_500_000.0, x1 = 500_000.4, y1 = 4_500_000.8;
        double b = x1 - x0, h = y1 - y0;
        var rectUtm = new Curve2d.LwPolyline(
            [new(x0, y0, 0.0), new(x1, y0, 0.0), new(x1, y1, 0.0), new(x0, y1, 0.0)], true);
        var sp = CadGeometry2dSolver.ComputeSectionProperties2d(rectUtm, []);
        Require(Math.Abs(sp.AreaM2 - b * h) < 1e-12, "UTM rect area");
        Require(Math.Abs(sp.IxxCentroidM4 - b * Math.Pow(h, 3) / 12.0) < 1e-12, "UTM rect Ixx");
        Require(Math.Abs(sp.WxMinM3 - (b * h * h / 6.0)) < 1e-9, "UTM rect Wx_min");

        // Hollow circular ring (R=0.5, r=0.3)
        var outerC = new Curve2d.Circle(new Pt2(1.0, 2.0), 0.5);
        var innerC = new Curve2d.Circle(new Pt2(1.0, 2.0), 0.3);
        var ring = CadGeometry2dSolver.ComputeSectionProperties2d(outerC, [innerC]);
        double exactRingI = Math.PI * (Math.Pow(0.5, 4) - Math.Pow(0.3, 4)) / 4.0;
        Require(Math.Abs(ring.IxxCentroidM4 - exactRingI) < 1e-10, "hollow ring Ixx");

        // Distance between circles & perpendicular angle
        var c1 = new Curve2d.Circle(new Pt2(0.0, 0.0), 1.0);
        var c2 = new Curve2d.Circle(new Pt2(5.0, 0.0), 2.0);
        var dist = CadGeometry2dSolver.MeasureDistance2d(null, null, c1, c2);
        Require(Math.Abs(dist.Distance2dM - 2.0) < 1e-9 && !dist.EntitiesIntersect, "circle-circle clearance");

        var l1 = new Curve2d.Line(new Pt2(0.0, 0.0), new Pt2(4.0, 0.0));
        var l2 = new Curve2d.Line(new Pt2(2.0, -1.0), new Pt2(2.0, 3.0));
        var ang = CadGeometry2dSolver.MeasureAngleAndCurvature2d(l1, null, l2, null, 0.01);
        Require(ang.IsPerpendicular == true && Math.Abs((ang.AcuteAngleDeg ?? 0.0) - 90.0) < 1e-9, "perpendicular lines");

        // 3. Engineering Callout Parser & Crosscheck (#78)
        var roomPoly = new Curve2d.LwPolyline([new(0, 0, 0), new(5, 0, 0), new(5, 4, 0), new(0, 4, 0)], true);
        var beamLine = new Curve2d.Line(new Pt2(10, 0), new Pt2(13.25, 0));
        var xc = CadGeometry2dSolver.CrosscheckAnnotationsAndQuantities(
            [
                new("T1", "ANNO", "20.00 m2", new Pt2(1.0, 1.0), null),
                new("T2", "ANNO", "25.00 m²", new Pt2(3.0, 2.0), null),
                new("T3", "ANNO", "O12 L=3.25m", new Pt2(11.0, 0.2), null),
                new("T4", "ANNO", "L=9.99m", new Pt2(90.0, 90.0), null),
                new("T5", "ANNO", "CORRIDOR", new Pt2(1.0, 3.5), null)
            ],
            [new("G1", roomPoly), new("G2", beamLine)],
            0.01, 0.005, 2.0);
        Require(xc.TotalCheckedAnnotations == 4 && xc.VerifiedMatchesCount == 2 && xc.Discrepancies.Count == 1 && xc.UnboundAnnotations.Count == 1 && xc.SkippedNonQuantityTextsCount == 1,
            "annotation crosscheck exact counts");

        return Task.CompletedTask;
    }
}
