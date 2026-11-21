using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Worker;

namespace Cemp.AutoCad.Tests;

internal static class CadX3Tests
{
    private static void Require(bool cond, string msg)
    {
        if (!cond) throw new InvalidOperationException($"CAD-X3 Assertion failed: {msg}");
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
        throw new InvalidOperationException($"CAD-X3 Assertion failed ({msg}): expected '{expectedCode}'");
    }

    public static Task RunAsync()
    {
        // 1. Validate Worker capability count = 21 & Op count = 50
        var caps = AutoCadWorkerHost.GetAdvertisedCapabilities();
        Require(caps.Count == 21,
            $"Expected 21 AutoCAD worker capabilities, got {caps.Count}");
        Require(AutoCadEditOpDto.AllowedOps.Count == 50,
            $"Expected 50 AllowedOps in AutoCadEditOpDto, got {AutoCadEditOpDto.AllowedOps.Count}");

        // 2. Contract validation + fail-closed guards
        RequireThrowsCode(() =>
            new AutoCadSelectAndFilterRequest { Mode = "crossing_window", MinPt = [0.0, 0.0] }.Validate(),
            "ERR_INVALID_SELECTION_BOUNDS",
            "crossing_window without max_pt must fail");

        RequireThrowsCode(() =>
            new AutoCadSelectAndFilterRequest { Mode = "text_find", Pattern = "[unclosed", IsRegex = true }.Validate(),
            "ERR_INVALID_REGEX",
            "invalid regex must fail");

        RequireThrowsCode(() =>
            new AutoCadEditOpDto { Op = "manage_draw_order_and_frames", SubAction = "set_wipeout_frame", WipeoutFrameMode = 9 }.Validate(),
            "ERR_INVALID_WIPEOUT_FRAME",
            "invalid wipeout frame mode must fail");

        // 3. Geometry 2D solver: selection window/polygon/fence, revcloud, boundary trace, validation
        var poly = new List<Pt2> { new(0, 0), new(10, 0), new(10, 10), new(0, 10) };
        var (polyOk, polyArea, _) = CadGeometry2dSolver.ValidateSimplePolygon(poly);
        Require(polyOk && Math.Abs(polyArea - 100.0) < 1e-6, "polygon area");

        var selfIntersecting = new List<Pt2> { new(0, 0), new(10, 10), new(10, 0), new(0, 10) };
        var (badPoly, _, _) = CadGeometry2dSolver.ValidateSimplePolygon(selfIntersecting);
        Require(!badPoly, "bowtie polygon must fail simple polygon validation");

        var lIn = new Curve2d.Line(new Pt2(1, 1), new Pt2(9, 1));
        var (wIn, wCross) = CadGeometry2dSolver.CurveInWindow(lIn, new Pt2(0, 0), new Pt2(10, 10));
        Require(wIn && !wCross, "inside line classified strictly inside window");

        var lCross = new Curve2d.Line(new Pt2(-2, 5), new Pt2(5, 5));
        var (cIn, cCross) = CadGeometry2dSolver.CurveInWindow(lCross, new Pt2(0, 0), new Pt2(10, 10));
        Require(!cIn && cCross, "crossing line classified crossing window");

        var fenceHits = CadGeometry2dSolver.CurveFenceIntersections(
            new Curve2d.Line(new Pt2(5, -5), new Pt2(5, 15)),
            [new Pt2(0, 2), new Pt2(10, 2)]);
        Require(fenceHits.Count == 1 && Math.Abs(fenceHits[0].DistanceAlongFence - 5.0) < 1e-6, "fence hit ordered");

        var revVerts = CadGeometry2dSolver.GenerateRevisionCloudVertices(
            [new Pt2(0, 0), new Pt2(0, 4), new Pt2(6, 4), new Pt2(6, 0)], 1.5);
        Require(revVerts.Count >= 4 && revVerts.All(v => v.Bulge > 0.5), "revcloud outward bulges normalized CCW");

        var boxLines = new List<Curve2d>
        {
            new Curve2d.Line(new Pt2(0, 0), new Pt2(8, 0)),
            new Curve2d.Line(new Pt2(8, 0), new Pt2(8, 6)),
            new Curve2d.Line(new Pt2(8, 6), new Pt2(0, 6)),
            new Curve2d.Line(new Pt2(0, 6), new Pt2(0, 0)),
            new Curve2d.Line(new Pt2(2, 2), new Pt2(4, 2)),
            new Curve2d.Line(new Pt2(4, 2), new Pt2(4, 4)),
            new Curve2d.Line(new Pt2(4, 4), new Pt2(2, 4)),
            new Curve2d.Line(new Pt2(2, 4), new Pt2(2, 2)),
        };
        var traced = CadGeometry2dSolver.TraceClosedBoundaryLoops(boxLines, [new Pt2(1, 1)], 1e-4, true);
        Require(traced.Count == 2 && traced.Any(t => !t.IsIsland && Math.Abs(t.Area - 48.0) < 1e-3) && traced.Any(t => t.IsIsland && Math.Abs(t.Area - 4.0) < 1e-3),
            "planar half-edge trace with island");

        var openPl = new Curve2d.LwPolyline([new Vertex2d(0, 0, 0), new Vertex2d(4, 0, 0), new Vertex2d(4, 3, 0)], false);
        var valRep = CadGeometry2dSolver.ValidateBoundariesAndIslands([("OPEN1", openPl)], []);
        Require(!valRep.AllBoundariesValid && valRep.OpenGaps.Count == 1, "open gap boundary diagnostic");

        // 4. Postcondition Verifier & ModifyWhere / Table / Hatch / ChainDim
        var preEntities = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
        {
            ["E1"] = new EntityPostconditionSnapshot
            {
                Handle = "E1", EntityType = "LINE", Layer = "WALLS", ColorIndex = 1, Linetype = "ByLayer", LineweightHundredthsMm = -1,
                Visible = true, Normal = [0, 0, 1], Start = [0, 0, 0], End = [5, 0, 0]
            }
        };
        var preLayers = new Dictionary<string, LayerPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
        var ops = new List<AutoCadEditOpDto>
        {
            new()
            {
                Op = "modify_where",
                WhereFilter = new AutoCadSelectionFilterDto { Mode = "by_visual_properties", LayerGlob = "WALL*", HasAnyBylayerOverride = true },
                ExpectedMatchCount = 1,
                ExpectedResolvedHandlesSha256 = AutoCadPostconditionVerifier.ComputeSelectionHandlesSha256(["E1"]),
                SetAction = new AutoCadModifyWhereActionDto { ResetBylayer = true }
            },
            new()
            {
                Op = "create_table",
                Layer = "0",
                InsertionPoint = [0, 20, 0],
                Headers = ["Mark", "Qty"],
                TableRows = [["B1", "4"]],
                ColumnWidths = [4.0, 2.0],
                RowHeight = 1.0,
                TextHeight = 0.35
            }
        };
        foreach (var o in ops) o.Validate();
        var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(preEntities, preLayers, ops, ["T1"], ["E1"], []);
        Require(manifest.ModifiedEntities.TryGetValue("E1", out var modE1) && modE1.ColorIndex == 256, "modify_where reset_bylayer");
        Require(manifest.CreatedEntities.Count == 1 && manifest.CreatedEntities[0].EntityType == "ACAD_TABLE" && manifest.CreatedEntities[0].TableRows == 2,
            "create_table postcondition snapshot");

        // 5. Strict JSON unknown field check on AutoCadSelectAndFilterRequest
        bool threw = false;
        try
        {
            JsonSerializer.Deserialize<AutoCadSelectAndFilterRequest>("{\"mode\":\"window\",\"unknown_field\":1}", JsonFraming.DefaultOptions);
        }
        catch (JsonException) { threw = true; }
        Require(threw, "AutoCadSelectAndFilterRequest rejects unknown JSON fields");

        return Task.CompletedTask;
    }
}
