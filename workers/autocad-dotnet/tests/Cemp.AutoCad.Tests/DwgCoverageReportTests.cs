using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core.Inspection;

namespace Cemp.AutoCad.Tests;

internal static class DwgCoverageReportTests
{
    public static Task RunAsync()
    {
        var blockGraph = new Dictionary<string, List<CoverageBlockInsertNode>>(StringComparer.OrdinalIgnoreCase)
        {
            ["ASM_COLUMN_GROUP"] =
            [
                new CoverageBlockInsertNode("B10", "COL_40X40", 1.0, 2.0, 0.0, -1.0, 1.0, 1.0, 0.0)
            ]
        };

        var topInserts = new List<(string, CoverageBlockInsertNode)>
        {
            ("Model", new CoverageBlockInsertNode("A01", "ASM_COLUMN_GROUP", 10.0, 20.0, 0.0, 1.0, 1.0, 1.0, Math.PI / 2.0))
        };

        var entities = new List<CoverageEntityRecord>
        {
            new("LINE", "Model", "101", DwgCoverageStatus.NativeDecoded),
            new("INSERT", "Model", "A01", DwgCoverageStatus.NativeDecoded),
            new("MTEXT", "Sheet-A1", "201", DwgCoverageStatus.NativeDecoded),
            new("ACAD_PROXY_ENTITY", "Model", "301", DwgCoverageStatus.Unavailable, "Missing Civil 3D enabler", "Install Civil 3D Object Enabler")
        };

        var xrefs = new List<XrefDependencyStatusDto>
        {
            new() { Name = "ARCH_GRID", Path = "arch_grid.dwg", DependencySha256 = new string('a', 64), ResolutionState = "Resolved" },
            new() { Name = "MEP_BASE", Path = "mep_base.dwg", ResolutionState = "Unresolved", RecoveryRoute = "Attach missing MEP_BASE.dwg" }
        };

        var report = CoverageReportBuilder.Build(
            new string('b', 64),
            4,
            "Millimeters",
            ["Model", "Sheet-A1"],
            entities,
            blockGraph,
            topInserts,
            xrefs);

        if (!report.Reconciles() || report.TotalDiscovered != 4)
        {
            throw new Exception("Coverage report totals failed to reconcile.");
        }
        if (report.NestedOccurrences.Count != 2)
        {
            throw new Exception($"Expected 2 nested occurrences, got {report.NestedOccurrences.Count}");
        }
        var child = report.NestedOccurrences[1];
        if (!child.IsMirrored)
        {
            throw new Exception("Expected mirrored nested occurrence to set IsMirrored=true.");
        }
        if (report.MissingDependenciesAndProxies.Count != 2 || report.AnswerCompleteness != "PartialWithOmissions")
        {
            throw new Exception("Expected unresolved XREF + proxy to trigger PartialWithOmissions.");
        }

        // Circular block graph must not infinite-loop
        var cyclicGraph = new Dictionary<string, List<CoverageBlockInsertNode>>(StringComparer.OrdinalIgnoreCase)
        {
            ["LOOP_A"] = [new CoverageBlockInsertNode("C1", "LOOP_A", 0, 0, 0, 1, 1, 1, 0)]
        };
        var cyclicReport = CoverageReportBuilder.Build(
            new string('c', 64),
            6,
            "Meters",
            ["Model"],
            [],
            cyclicGraph,
            [("Model", new CoverageBlockInsertNode("C0", "LOOP_A", 0, 0, 0, 1, 1, 1, 0))],
            []);
        if (!cyclicReport.MissingDependenciesAndProxies.Any(m => m.AssetKind == "circular_block_ref"))
        {
            throw new Exception("Expected circular block reference diagnostic.");
        }

        // WF-07 / PR-05: Dynamic block props, 3D solid summary non-collapse, and Civil 3D runtime probe
        var vanillaProbe = CoverageReportBuilder.ProbeCivil3dAndEnablerRuntime(
            "AeccDbAlignment",
            ["accoremgd", "acdbmgd", "Cemp.AutoCad.Plugin"],
            "AutoCAD 2027",
            runtimeClassRegistered: false);
        if (vanillaProbe.Civil3dHostActive || vanillaProbe.EnablerInstalled)
        {
            throw new Exception("Vanilla AutoCAD without AeccDbMgd must report Civil3dHostActive=false and EnablerInstalled=false.");
        }

        var enablerProbe = CoverageReportBuilder.ProbeCivil3dAndEnablerRuntime(
            "AeccDbAlignment",
            ["accoremgd", "acdbmgd", "AeccDbMgd"],
            "AutoCAD 2027",
            runtimeClassRegistered: true);
        if (enablerProbe.Civil3dHostActive || !enablerProbe.EnablerInstalled)
        {
            throw new Exception("AutoCAD with AeccDbMgd Object Enabler must report EnablerInstalled=true, Civil3dHostActive=false.");
        }

        var c3dProbe = CoverageReportBuilder.ProbeCivil3dAndEnablerRuntime(
            "AeccDbAlignment",
            ["accoremgd", "acdbmgd", "AeccDbMgd"],
            "Autodesk Civil 3D 2027",
            runtimeClassRegistered: true);
        if (!c3dProbe.Civil3dHostActive || !c3dProbe.EnablerInstalled)
        {
            throw new Exception("Civil 3D host with AeccDbMgd must report Civil3dHostActive=true.");
        }

        var civilCap = CoverageReportBuilder.EvaluateCustomObjectCapability("401", "AeccDbAlignment", vanillaProbe.Civil3dHostActive, vanillaProbe.EnablerInstalled);
        if (civilCap.RepresentationMode != "UnavailableProxy" || civilCap.ProductRequired != "Autodesk Civil 3D")
        {
            throw new Exception("Expected Civil 3D proxy capability gate to require Autodesk Civil 3D.");
        }
        var wf07Report = CoverageReportBuilder.Build(
            new string('d', 64),
            6,
            "Meters",
            ["Model"],
            [new CoverageEntityRecord("3DSOLID", "Model", "501", DwgCoverageStatus.NativeDecoded)],
            new Dictionary<string, List<CoverageBlockInsertNode>>(),
            [],
            [],
            dynamicProperties: [new DynamicBlockPropertyDto { Handle = "500", BlockName = "DYN_DOOR", PropertyName = "Width", Value = "0.9", UnitType = "Distance" }],
            geometry3d: [new Geometry3dSummaryDto { Handle = "501", EntityType = "3DSOLID", BboxMinXyz = [0, 0, 0], BboxMaxXyz = [2, 3, 4], Volume = 24.0 }],
            customObjects: [civilCap]);
        if (wf07Report.DynamicBlockProperties.Count != 1 || wf07Report.Geometry3dSummaries[0].BboxMaxXyz[2] != 4.0 || wf07Report.CustomObjectCapabilities.Count != 1)
        {
            throw new Exception("WF-07 dynamic/3D/Civil3D report preservation failed.");
        }

        return Task.CompletedTask;
    }
}
