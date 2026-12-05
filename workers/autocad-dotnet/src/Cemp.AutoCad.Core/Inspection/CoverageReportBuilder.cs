using System.Security.Cryptography;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Inspection;

public sealed record CoverageBlockInsertNode(
    string Handle,
    string BlockName,
    double Dx,
    double Dy,
    double Dz,
    double Sx,
    double Sy,
    double Sz,
    double RotationRad);

public sealed record CoverageEntityRecord(
    string EntityType,
    string LayoutName,
    string Handle,
    DwgCoverageStatus Status,
    string? DiagnosticReason = null,
    string? RecoveryRoute = null);

public sealed class CoverageReportBuilder
{
    public static double[] Identity4x4() =>
    [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0
    ];

    public static double[] MatrixFromInsert(double dx, double dy, double dz, double sx, double sy, double sz, double rotRad)
    {
        double c = Math.Cos(rotRad);
        double s = Math.Sin(rotRad);
        return
        [
            c * sx, -s * sy, 0.0, dx,
            s * sx,  c * sy, 0.0, dy,
            0.0,     0.0,    sz,  dz,
            0.0,     0.0,    0.0, 1.0
        ];
    }

    public static double[] Multiply4x4(double[] a, double[] b)
    {
        var r = new double[16];
        for (int row = 0; row < 4; row++)
        {
            for (int col = 0; col < 4; col++)
            {
                double sum = 0.0;
                for (int k = 0; k < 4; k++)
                {
                    sum += a[row * 4 + k] * b[k * 4 + col];
                }
                r[row * 4 + col] = sum;
            }
        }
        return r;
    }

    public static double Determinant3x3(double[] m)
    {
        return m[0] * (m[5] * m[10] - m[6] * m[9])
             - m[1] * (m[4] * m[10] - m[6] * m[8])
             + m[2] * (m[4] * m[9]  - m[5] * m[8]);
    }

    public static string ComputeFileSha256(string path)
    {
        using var stream = File.OpenRead(path);
        byte[] hash = SHA256.HashData(stream);
        return Convert.ToHexString(hash).ToLowerInvariant();
    }

    public static (bool Civil3dHostActive, bool EnablerInstalled) ProbeCivil3dAndEnablerRuntime(
        string dxfClassName,
        IEnumerable<string> loadedAssemblyNames,
        string? hostProductName,
        bool runtimeClassRegistered)
    {
        var names = loadedAssemblyNames
            .Where(n => !string.IsNullOrWhiteSpace(n))
            .ToHashSet(StringComparer.OrdinalIgnoreCase);

        bool isCivil3dProduct = !string.IsNullOrWhiteSpace(hostProductName)
            && hostProductName.Contains("Civil 3D", StringComparison.OrdinalIgnoreCase);
        bool hasCivil3dManaged = names.Any(n =>
            n.Equals("AeccDbMgd", StringComparison.OrdinalIgnoreCase)
            || n.Equals("AeccLand", StringComparison.OrdinalIgnoreCase));
        bool civil3dHostActive = isCivil3dProduct && hasCivil3dManaged;

        bool isCivil3dEntity = dxfClassName.StartsWith("AeccDb", StringComparison.OrdinalIgnoreCase)
            || dxfClassName.Contains("Civil", StringComparison.OrdinalIgnoreCase);
        bool enablerInstalled = civil3dHostActive
            || (isCivil3dEntity && hasCivil3dManaged)
            || (!isCivil3dEntity && runtimeClassRegistered);

        return (civil3dHostActive, enablerInstalled);
    }

    public static Civil3dCustomObjectCapabilityDto EvaluateCustomObjectCapability(
        string handle,
        string dxfClassName,
        bool civil3dHostActive,
        bool enablerInstalled)
    {
        bool isCivil3d = dxfClassName.StartsWith("AeccDb", StringComparison.OrdinalIgnoreCase)
            || dxfClassName.Contains("Civil", StringComparison.OrdinalIgnoreCase);
        string product = isCivil3d ? "Autodesk Civil 3D" : "Authoring Object Enabler";
        string mode = civil3dHostActive
            ? "NativeAuthoring"
            : enablerInstalled
                ? "MetadataExtracted"
                : "UnavailableProxy";
        string alt = civil3dHostActive
            ? "Full Civil 3D host active."
            : enablerInstalled
                ? "Read-only metadata/proxy geometry extracted via Object Enabler; Civil 3D host required for native edits."
                : $"Open in {product} or install its Object Enabler, or export standard LandXML/DXF representation.";
        return new Civil3dCustomObjectCapabilityDto
        {
            Handle = handle,
            DxfClassName = dxfClassName,
            ProductRequired = product,
            EnablerAvailable = enablerInstalled || civil3dHostActive,
            RepresentationMode = mode,
            ActionableAlternative = alt
        };
    }

    public static DwgCoverageReportDto Build(
        string sourceSha256,
        int insunitsCode,
        string insunitsName,
        IEnumerable<string> spacesWalked,
        IEnumerable<CoverageEntityRecord> entities,
        IReadOnlyDictionary<string, List<CoverageBlockInsertNode>> blockGraph,
        IEnumerable<(string LayoutName, CoverageBlockInsertNode Insert)> topLevelInserts,
        IEnumerable<XrefDependencyStatusDto> xrefs,
        int maxDepth = 8,
        int maxOccurrences = 5000,
        IEnumerable<DynamicBlockPropertyDto>? dynamicProperties = null,
        IEnumerable<Geometry3dSummaryDto>? geometry3d = null,
        IEnumerable<Civil3dCustomObjectCapabilityDto>? customObjects = null)
    {
        var entityList = entities.ToList();
        var xrefList = xrefs.ToList();
        var nestedOut = new List<NestedOccurrenceDto>();
        var missingOut = new List<MissingAssetDiagnosticDto>();
        bool truncated = false;

        foreach (var xref in xrefList)
        {
            if (!string.Equals(xref.ResolutionState, "Resolved", StringComparison.OrdinalIgnoreCase))
            {
                missingOut.Add(new MissingAssetDiagnosticDto
                {
                    Location = $"XREF:{xref.Name}",
                    AssetKind = "xref",
                    Reason = $"XREF '{xref.Name}' is {xref.ResolutionState}",
                    RecoveryRoute = xref.RecoveryRoute ?? "Attach or repath the missing external reference DWG."
                });
            }
        }

        foreach (var ent in entityList)
        {
            if (ent.Status is DwgCoverageStatus.Unavailable or DwgCoverageStatus.Unreadable)
            {
                missingOut.Add(new MissingAssetDiagnosticDto
                {
                    Location = $"{ent.LayoutName}:{ent.Handle}",
                    AssetKind = ent.EntityType,
                    Reason = ent.DiagnosticReason ?? $"Entity '{ent.EntityType}' could not be natively decoded.",
                    RecoveryRoute = ent.RecoveryRoute ?? "Open in the authoring host/enabler or export supported representation."
                });
            }
        }

        void WalkInsert(
            string layout,
            CoverageBlockInsertNode node,
            double[] parentWorld,
            string parentPath,
            HashSet<string> stack,
            int depth)
        {
            if (nestedOut.Count >= maxOccurrences || depth > maxDepth)
            {
                truncated = true;
                return;
            }
            if (!stack.Add(node.BlockName))
            {
                missingOut.Add(new MissingAssetDiagnosticDto
                {
                    Location = $"{layout}:{node.Handle}",
                    AssetKind = "circular_block_ref",
                    Reason = $"Circular block reference detected on '{node.BlockName}'.",
                    RecoveryRoute = "Break the recursive block cycle in AutoCAD."
                });
                return;
            }

            double[] local = MatrixFromInsert(node.Dx, node.Dy, node.Dz, node.Sx, node.Sy, node.Sz, node.RotationRad);
            double[] world = Multiply4x4(parentWorld, local);
            double det = Determinant3x3(world);
            bool mirrored = det < -1e-9;
            bool nonuniform = Math.Abs(Math.Abs(node.Sx) - Math.Abs(node.Sy)) > 1e-6
                           || Math.Abs(Math.Abs(node.Sy) - Math.Abs(node.Sz)) > 1e-6;
            string insertPath = string.IsNullOrEmpty(parentPath)
                ? $"{node.BlockName}#{node.Handle}"
                : $"{parentPath}/{node.BlockName}#{node.Handle}";

            nestedOut.Add(new NestedOccurrenceDto
            {
                DocumentHash = sourceSha256,
                LayoutName = layout,
                Handle = node.Handle,
                BlockName = node.BlockName,
                InsertPath = insertPath,
                WorldTransform4x4 = world,
                ScaleXyz = [node.Sx, node.Sy, node.Sz],
                RotationRad = node.RotationRad,
                IsNonuniformScale = nonuniform,
                IsMirrored = mirrored,
                CoverageStatus = DwgCoverageStatus.NativeDecoded
            });

            if (blockGraph.TryGetValue(node.BlockName, out var children))
            {
                foreach (var child in children)
                {
                    WalkInsert(layout, child, world, insertPath, stack, depth + 1);
                }
            }

            stack.Remove(node.BlockName);
        }

        foreach (var (layout, insert) in topLevelInserts)
        {
            WalkInsert(layout, insert, Identity4x4(), string.Empty, new HashSet<string>(StringComparer.OrdinalIgnoreCase), 1);
        }

        var buckets = entityList
            .GroupBy(e => (Type: e.EntityType.ToUpperInvariant(), e.Status))
            .OrderBy(g => g.Key.Type, StringComparer.Ordinal)
            .ThenBy(g => g.Key.Status)
            .Select(g => new CoverageBucketDto
            {
                EntityType = g.Key.Type,
                Reason = g.Key.Status,
                Count = g.Count()
            })
            .ToList();

        int reconciled = buckets.Sum(b => b.Count);
        bool hasGaps = truncated || missingOut.Count > 0 || entityList.Any(e => e.Status != DwgCoverageStatus.NativeDecoded);

        return new DwgCoverageReportDto
        {
            SchemaVersion = "cemp.dwg.coverage_report.v1",
            SourceSha256 = sourceSha256,
            InsunitsCode = insunitsCode,
            InsunitsName = insunitsName,
            SpacesWalked = spacesWalked.Distinct(StringComparer.OrdinalIgnoreCase).ToList(),
            MaxTraversalDepth = maxDepth,
            TruncatedByDepthOrBudget = truncated,
            TotalDiscovered = entityList.Count,
            ReconciledTotal = reconciled,
            CountsByTypeAndReason = buckets,
            NestedOccurrences = nestedOut,
            XrefDependencies = xrefList,
            MissingDependenciesAndProxies = missingOut,
            DynamicBlockProperties = dynamicProperties?.ToList() ?? [],
            Geometry3dSummaries = geometry3d?.ToList() ?? [],
            CustomObjectCapabilities = customObjects?.ToList() ?? [],
            AnswerCompleteness = hasGaps ? "PartialWithOmissions" : "Exact"
        };
    }
}
