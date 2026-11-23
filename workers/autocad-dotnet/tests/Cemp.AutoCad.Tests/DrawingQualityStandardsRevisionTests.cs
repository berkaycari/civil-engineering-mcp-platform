using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Worker;

namespace Cemp.AutoCad.Tests;

internal static class CadX6Tests
{
    private static void Require(bool cond, string msg)
    {
        if (!cond) throw new InvalidOperationException($"CAD-X6 Assertion failed: {msg}");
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
        throw new InvalidOperationException($"CAD-X6 Assertion failed ({msg}): expected '{expectedCode}'");
    }

    public static Task RunAsync()
    {
        // 1. Contract validation & worker capability checks
        var caps = AutoCadWorkerHost.GetAdvertisedCapabilities();
        Require(caps.Count == 21, $"Expected 21 worker capabilities, got {caps.Count}");
        Require(AutoCadDocumentLifecycleRequest.AllowedActions.Count == 17,
            $"Expected 17 doc lifecycle actions, got {AutoCadDocumentLifecycleRequest.AllowedActions.Count}");
        Require(AutoCadDocumentLifecycleRequest.AllowedActions.Contains("checkpoint_manage"),
            "checkpoint_manage must be in AllowedActions");

        RequireThrowsCode(() =>
            new AutoCadQaAndCompareRequest { Action = "standards_and_bylayer_audit", AllowedLayerRegex = "[invalid" }.Validate(),
            "ERR_INVALID_REGEX", "invalid layer regex must fail closed");
        RequireThrowsCode(() =>
            new AutoCadQaAndCompareRequest { Action = "dimension_measurement_truth_audit", ExpectedDimlfac = -1.0 }.Validate(),
            "ERR_INVALID_GEOMETRY", "non-positive expected_dimlfac must fail closed");
        RequireThrowsCode(() =>
            new AutoCadQaAndCompareRequest { Action = "drawing_diff_revisions" }.Validate(),
            "ERR_MISSING_BASELINE_PATH", "drawing_diff_revisions without baseline_file_path must fail closed");
        RequireThrowsCode(() =>
            new AutoCadDocumentLifecycleRequest
            {
                Action = "checkpoint_manage",
                CheckpointAction = "restore_as_copy",
                CheckpointId = "cp-1",
                RestoreTargetPath = "../escape.dwg"
            }.Validate(),
            "ERR_WORKSPACE_PATH", "restore_as_copy path escape must fail closed");

        // 2. #79 Preflight & completeness coverage ledger
        var blocks = new List<CadGeometry2dSolver.CadX6BlockInfo>
        {
            new("BLK_A", "0", false, null, true, ["BLK_B"]),
            new("BLK_B", "0", false, null, true, ["BLK_A"]),
            new("X_SITE", "0", true, "missing/site.dwg", false, []),
        };
        var pfNoTb = CadGeometry2dSolver.EvaluatePreflightAndCompleteness(
            insunitsCode: 0,
            insunitsRaw: "Undefined",
            unitScaleM: 1.0,
            unitOverrideProvided: false,
            blocks: blocks,
            unsupportedEntities: [("ACAD_PROXY_ENTITY", "9A", "A-WALL", true)],
            viewports: [new("V1", "Layout1", "0", false, [0, 0, 10, 10])],
            inserts: [],
            entities: [],
            requiredTitleblockTags: null,
            titleblockBlockPattern: null);
        Require(!pfNoTb.IsReady && pfNoTb.CyclicBlockCount == 1 && pfNoTb.UnresolvedXrefCount == 1, "preflight catches cycle, xref, proxy, unitless");
        Require(pfNoTb.UnlockedViewportCount == 1 && pfNoTb.EmptyViewportCount == 1, "preflight catches unlocked & empty viewports");
        var tbLane = pfNoTb.QaCoverage.Single(l => l.Lane == "titleblock_attributes");
        Require(tbLane.Status == "not_checked" && !string.IsNullOrWhiteSpace(tbLane.Reason), "omitted titleblock tags reported as not_checked");

        var pfWithTb = CadGeometry2dSolver.EvaluatePreflightAndCompleteness(
            insunitsCode: 6,
            insunitsRaw: "Meters",
            unitScaleM: 1.0,
            unitOverrideProvided: false,
            blocks: [],
            unsupportedEntities: [],
            viewports: [],
            inserts: [new("TB1", "TITLEBLOCK", "0", [("DWG_NO", "S-101")])],
            entities: [],
            requiredTitleblockTags: ["DWG_NO", "REV"],
            titleblockBlockPattern: "TITLE*");
        Require(!pfWithTb.IsReady && pfWithTb.MissingTitleblockTags.SequenceEqual(["REV"]), "missing REV titleblock tag detected");

        // 3. #80 Standards & ByLayer (explicit LineWeight -1 ByLayer vs -2 ByBlock vs -3 Default vs 25)
        var snapEntities = new List<CadGeometry2dSolver.CadX6SnapshotEntity>
        {
            new("E1", "LINE", "A-WALL", "ByLayer", "ByLayer", -1, true, true, true, null, null, null, null, null, false, false, [0,0,5,0], [0,0,5,0]),
            new("E2", "LINE", "A-WALL", "ACI(1)", "DASHED", -2, false, false, false, null, null, null, null, null, false, false, [0,1,5,1], [0,1,5,1]),
            new("E3", "LINE", "0", "ByLayer", "ByLayer", 25, true, true, false, null, null, null, null, null, false, false, [0,2,5,2], [0,2,5,2]),
            new("E4", "LINE", "DEFPOINTS", "ByLayer", "ByLayer", -3, true, true, false, null, null, null, null, null, false, false, [0,3,5,3], [0,3,5,3]),
            new("E5", "TEXT", "BADLAYER", "ByLayer", "ByLayer", -1, true, true, true, "NOTE", "CUSTOM", 0.3, null, null, false, false, [1,1,0], [1,1,1,1]),
        };
        var std = CadGeometry2dSolver.EvaluateStandardsAndByLayer(
            ["0", "DEFPOINTS", "A-WALL", "BADLAYER"],
            snapEntities,
            null,
            "^[AS]-[A-Z0-9_]+$",
            true, true, true,
            ["STANDARD"],
            null,
            null,
            true,
            true);
        Require(!std.IsClean
            && std.NoncompliantLayerNames.SequenceEqual(["BADLAYER"])
            && std.LayerZeroGeometryHandles.SequenceEqual(["E3"])
            && std.DefpointsViolationHandles.SequenceEqual(["E4"])
            && std.BylayerColorViolationCount == 1
            && std.BylayerLinetypeViolationCount == 1
            && std.BylayerLineweightViolationCount == 3
            && std.TextStyleOrHeightViolationCount == 1,
            "standards audit catches layer regex, layer 0, DEFPOINTS, ByLayer color/linetype/lineweight, and text style");

        // 4. #81 Dimension Truth Audit
        var dimRep = CadGeometry2dSolver.EvaluateDimensionMeasurementTruth(
            [
                new("D1", "A-DIMS", "STANDARD", "linear_or_aligned", "m", 5.0, 5.0, 1.0, "<>"),
                new("D2", "A-DIMS", "TAMPERED_2X", "linear_or_aligned", "m", 10.0, 5.0, 2.0, "9999.00"),
            ],
            unitScaleM: 1.0,
            expectedDimlfac: 1.0,
            measurementToleranceM: 1e-3,
            flagAnyTextOverride: true);
        Require(!dimRep.IsClean
            && dimRep.TotalDimensionsChecked == 2
            && dimRep.DimlfacTamperedCount == 1
            && dimRep.StaleBlockCount == 1
            && dimRep.OverriddenTextCount == 1
            && dimRep.NumericDisagreementCount == 1,
            "dimension truth catches DIMLFAC tamper, stale block, manual override, and numeric disagreement");

        // 5. #83 Revision Diff
        var baseList = snapEntities.Take(2).ToList();
        var targList = new List<CadGeometry2dSolver.CadX6SnapshotEntity>
        {
            snapEntities[0] with { GeomTokens = [2, 0, 7, 0] },
            snapEntities[1] with { Layer = "S-BEAM" },
            snapEntities[4],
        };
        var diff = CadGeometry2dSolver.DiffDrawingSnapshots("shaA", "shaB", baseList, targList);
        Require(!diff.Identical
            && diff.GeometryModifiedCount == 1
            && diff.PropertyModifiedCount == 1
            && diff.AddedCount == 1
            && diff.RemovedCount == 0,
            "revision diff classifies geometry_modified, property_modified, and added");

        // 6. #84 Checkpoint storage SHA-256 verification & tamper detection
        string tmpWs = Path.Combine(Path.GetTempPath(), $"cemp_cadx6_test_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tmpWs);
        try
        {
            string cpRoot = CadGeometry2dSolver.ResolveCheckpointRootDir(tmpWs, "proj_x6");
            string cp1Dir = Path.Combine(cpRoot, "v1");
            Directory.CreateDirectory(cp1Dir);
            string snap = Path.Combine(cp1Dir, "snapshot.dwg");
            File.WriteAllBytes(snap, [1, 2, 3, 4, 5]);
            var reg = CadGeometry2dSolver.RegisterWrittenCheckpoint(cpRoot, "v1", "proj_x6", "V1", null, "a.dwg", snap, false);
            Require(reg.IntegrityVerified, "written checkpoint verified");
            var (loadedMeta, loadedBytes) = CadGeometry2dSolver.LoadVerifiedCheckpoint(cpRoot, "v1");
            Require(loadedBytes.Length == 5 && loadedMeta.IntegrityVerified, "loaded checkpoint verified");

            File.WriteAllBytes(snap, [9, 9, 9]);
            RequireThrowsCode(() => CadGeometry2dSolver.LoadVerifiedCheckpoint(cpRoot, "v1"),
                "CHECKPOINT_INTEGRITY_FAILED", "tampered checkpoint snapshot must fail SHA-256 check");
        }
        finally
        {
            if (Directory.Exists(tmpWs)) Directory.Delete(tmpWs, recursive: true);
        }

        return Task.CompletedTask;
    }
}
