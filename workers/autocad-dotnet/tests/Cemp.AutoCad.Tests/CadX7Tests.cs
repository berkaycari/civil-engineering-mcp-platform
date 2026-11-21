using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core.Geometry;

namespace Cemp.AutoCad.Tests;

internal static class CadX7Tests
{
    private static void Require(bool cond, string msg)
    {
        if (!cond) throw new InvalidOperationException($"CAD-X7 Assertion failed: {msg}");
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
        throw new InvalidOperationException($"CAD-X7 Assertion failed ({msg}): expected '{expectedCode}'");
    }

    public static Task RunAsync()
    {
        // 1. #85 Structural Grid Generate math & bay/span check
        var grid = CadGeometry2dSolver.ComputeStructuralGrid(
            new Pt2(1.0, 2.0),
            rotationDeg: 90.0,
            xAxes: [new("A", 0.0), new("B", 5.0), new("C", 11.0)],
            yAxes: [new("1", 0.0), new("2", 4.5)]);
        Require(grid.IntersectionsM.Count == 6, $"Expected 6 intersections, got {grid.IntersectionsM.Count}");
        Require(Math.Abs(grid.XTotalSpanM - 11.0) < 1e-9, "X total span mismatch");
        Require(Math.Abs(grid.XBaysM.Sum() - grid.XTotalSpanM) < 1e-9, "Sum of X bays != overall span");
        Require(Math.Abs(grid.IntersectionsM["B-1"].X - 1.0) < 1e-6 && Math.Abs(grid.IntersectionsM["B-1"].Y - 7.0) < 1e-6,
            "90-deg rotation of grid point B-1 mismatch");

        RequireThrowsCode(
            () => CadGeometry2dSolver.ComputeStructuralGrid(
                new Pt2(0, 0), 0,
                [new("A", 0.0), new("B", 0.05)],
                [new("1", 0.0)]),
            "ERR_INVALID_GRID",
            "Axis spacing < 0.10 m must fail");

        // 2. #86 Beam trimming against circular columns
        var (ts, te) = CadGeometry2dSolver.TrimBeamAtCircularSupports(
            new Pt2(0.0, 0.0),
            new Pt2(6.0, 0.0),
            [(new Pt2(0.0, 0.0), 0.30), (new Pt2(6.0, 0.0), 0.30)]);
        Require(Math.Abs(ts.X - 0.30) < 1e-6 && Math.Abs(te.X - 5.70) < 1e-6, "Beam support trimming failed");

        // 3. #87 Foundation footing + blinding area & pedestal validation
        var (fArea, bArea) = CadGeometry2dSolver.ComputeIsolatedFootingAreas(2.0, 2.0, 0.5, 0.5, 0.10);
        Require(Math.Abs(fArea - 4.0) < 1e-9 && Math.Abs(bArea - 4.84) < 1e-9, "Footing/blinding area mismatch");
        RequireThrowsCode(
            () => CadGeometry2dSolver.ComputeIsolatedFootingAreas(1.0, 1.0, 1.2, 0.5, 0.1),
            "ERR_INVALID_FOOTING",
            "Pedestal wider than footing must fail");

        // 4. #88 Elevation datum formatting
        Require(CadGeometry2dSolver.FormatElevationString(0.0) == "±0.00", "Zero elevation format mismatch");
        Require(CadGeometry2dSolver.FormatElevationString(3.5) == "+3.50", "Positive elevation format mismatch");
        Require(CadGeometry2dSolver.FormatElevationString(-1.8) == "-1.80", "Negative elevation format mismatch");

        // 5. #89 Rebar steel mass & diameter whitelist
        var rebar = CadGeometry2dSolver.ComputeRebarSchedule([
            new("12", 16, 8, 4.85),
            new("14", 10, 20, 1.70)
        ]);
        double expectedMass = 38.80 * (Math.PI * 0.016 * 0.016 * 0.25 * 7850.0)
            + 34.00 * (Math.PI * 0.010 * 0.010 * 0.25 * 7850.0);
        Require(Math.Abs(rebar.GrandTotalSteelMassKg - expectedMass) < 1e-6, "Rebar steel mass calculation mismatch");
        RequireThrowsCode(
            () => CadGeometry2dSolver.ComputeRebarSchedule([new("99", 15, 4, 2.0)]),
            "ERR_UNSUPPORTED_REBAR_DIAMETER",
            "Non-standard diameter Ø15 must fail");

        // 6. #90 ISO sheet geometry & disjoint usable vs titleblock areas
        var (sw, sh, usable, tb) = CadGeometry2dSolver.ComputeIsoSheetLayout(0.0, 0.0, "ISO_A1", 50.0);
        Require(Math.Abs(sw - 42.05) < 1e-6 && Math.Abs(sh - 29.70) < 1e-6, "ISO_A1 @ 1:50 dimensions mismatch");
        Require(usable[2] < tb[0], "Usable drawing bbox must be strictly disjoint from titleblock bbox");

        return Task.CompletedTask;
    }
}
