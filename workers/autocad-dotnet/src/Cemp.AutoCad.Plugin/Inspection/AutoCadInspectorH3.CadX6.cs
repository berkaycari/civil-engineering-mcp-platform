using System.Collections.Concurrent;
using System.Globalization;
using System.Text;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;
using CoreCurve2d = Cemp.AutoCad.Core.Geometry.Curve2d;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.Inspection;

public static partial class AutoCadInspectorH3
{
#if AUTOCAD_SDK_AVAILABLE
    private static string ResolveColorSig(Entity ent)
    {
        if (ent.Color.IsByLayer) return "ByLayer";
        if (ent.Color.IsByBlock) return "ByBlock";
        return ent.Color.ColorNameForDisplay ?? ent.ColorIndex.ToString(CultureInfo.InvariantCulture);
    }

    private static (List<CadGeometry2dSolver.CadX6BlockInfo> Blocks, List<CadGeometry2dSolver.CadX6ViewportInfo> Viewports, List<CadGeometry2dSolver.CadX6InsertInfo> Inserts, List<(string EntityType, string? Handle, string Layer, bool IsProxyOrBlocking)> Unsupported, List<CadGeometry2dSolver.CadX6SnapshotEntity> Entities, List<CadGeometry2dSolver.CadX6DimensionInfo> Dims, List<string> Layers)
        CollectDatabaseCadX6Data(Database db, double scale)
    {
        var blocks = new List<CadGeometry2dSolver.CadX6BlockInfo>();
        var viewports = new List<CadGeometry2dSolver.CadX6ViewportInfo>();
        var inserts = new List<CadGeometry2dSolver.CadX6InsertInfo>();
        var unsupported = new List<(string EntityType, string? Handle, string Layer, bool IsProxyOrBlocking)>();
        var entities = new List<CadGeometry2dSolver.CadX6SnapshotEntity>();
        var dims = new List<CadGeometry2dSolver.CadX6DimensionInfo>();
        var layers = new List<string>();

        string? dwgDir = null;
        if (!string.IsNullOrWhiteSpace(db.Filename))
        {
            dwgDir = Path.GetDirectoryName(db.Filename);
        }

        using Transaction tr = db.TransactionManager.StartTransaction();
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        foreach (ObjectId lid in lt)
        {
            if (tr.GetObject(lid, OpenMode.ForRead) is LayerTableRecord ltr && !ltr.IsErased)
            {
                layers.Add(ltr.Name);
            }
        }

        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        var lm = LayoutManager.Current;
        var layoutIdToName = new Dictionary<ObjectId, string>();
        var ld = (DBDictionary)tr.GetObject(db.LayoutDictionaryId, OpenMode.ForRead);
        foreach (DBDictionaryEntry entry in ld)
        {
            if (tr.GetObject(entry.Value, OpenMode.ForRead) is Layout lay)
            {
                layoutIdToName[lay.BlockTableRecordId] = lay.LayoutName;
            }
        }

        foreach (ObjectId btrId in bt)
        {
            if (tr.GetObject(btrId, OpenMode.ForRead) is not BlockTableRecord btr || btr.IsErased) continue;
            if (!btr.IsLayout)
            {
                var nested = new List<string>();
                foreach (ObjectId eid in btr)
                {
                    if (tr.GetObject(eid, OpenMode.ForRead) is BlockReference br && !br.IsErased)
                    {
                        var tbtr = tr.GetObject(br.BlockTableRecord, OpenMode.ForRead) as BlockTableRecord;
                        if (tbtr is not null && !nested.Contains(tbtr.Name, StringComparer.OrdinalIgnoreCase))
                        {
                            nested.Add(tbtr.Name);
                        }
                    }
                }
                bool resolvedOk = !btr.IsFromExternalReference
                    || btr.XrefStatus == XrefStatus.Resolved
                    || (!string.IsNullOrWhiteSpace(btr.PathName) && dwgDir is not null && File.Exists(Path.GetFullPath(btr.PathName, dwgDir)));
                string bLayer = "0";
                blocks.Add(new CadGeometry2dSolver.CadX6BlockInfo(btr.Name, bLayer, btr.IsFromExternalReference, btr.PathName, resolvedOk, nested));
                continue;
            }

            bool isPaperSpace = !string.Equals(btr.Name, BlockTableRecord.ModelSpace, StringComparison.OrdinalIgnoreCase);
            string layoutName = layoutIdToName.TryGetValue(btrId, out string? ln) ? ln : btr.Name;

            foreach (ObjectId oid in btr)
            {
                if (tr.GetObject(oid, OpenMode.ForRead) is not Entity ent || ent.IsErased) continue;
                string handle = ent.Handle.ToString();
                string layer = ent.Layer ?? "0";

                if (isPaperSpace && ent is Viewport vp && vp.Number > 1)
                {
                    double hModel = vp.ViewHeight * scale;
                    double wModel = hModel * vp.Width / Math.Max(vp.Height, 1e-9);
                    double cxModel = vp.ViewCenter.X * scale;
                    double cyModel = vp.ViewCenter.Y * scale;
                    viewports.Add(new CadGeometry2dSolver.CadX6ViewportInfo(
                        handle,
                        layoutName,
                        layer,
                        vp.Locked,
                        [cxModel - 0.5 * wModel, cyModel - 0.5 * hModel, cxModel + 0.5 * wModel, cyModel + 0.5 * hModel]));
                }

                string rawType = ent.GetType().Name.ToUpperInvariant();
                if (ent is ProxyEntity)
                {
                    unsupported.Add(("ACAD_PROXY_ENTITY", handle, layer, true));
                    continue;
                }

                double[]? bbox = null;
                try
                {
                    Extents3d ext = ent.GeometricExtents;
                    bbox = [ext.MinPoint.X * scale, ext.MinPoint.Y * scale, ext.MaxPoint.X * scale, ext.MaxPoint.Y * scale];
                }
                catch
                {
                    // Non-bounded entity (e.g. empty MText or XLine/Ray)
                }

                string? textVal = null;
                string? textStyle = null;
                double? textHeight = null;
                string? dimStyle = null;
                (string Unit, double Measurement)? dimMeas = null;
                bool isInsert = ent is BlockReference;
                var geomTokens = new List<double>();
                string etype = rawType;

                switch (ent)
                {
                    case Line l:
                        etype = "LINE";
                        geomTokens.AddRange([l.StartPoint.X * scale, l.StartPoint.Y * scale, l.StartPoint.Z * scale,
                                             l.EndPoint.X * scale, l.EndPoint.Y * scale, l.EndPoint.Z * scale]);
                        break;
                    case Circle c:
                        etype = "CIRCLE";
                        geomTokens.AddRange([c.Center.X * scale, c.Center.Y * scale, c.Center.Z * scale, c.Radius * scale]);
                        break;
                    case Arc a:
                        etype = "ARC";
                        geomTokens.AddRange([a.Center.X * scale, a.Center.Y * scale, a.Center.Z * scale, a.Radius * scale, a.StartAngle, a.EndAngle]);
                        break;
                    case Polyline pl:
                        etype = "LWPOLYLINE";
                        geomTokens.Add(pl.Closed ? 1.0 : 0.0);
                        geomTokens.Add(pl.Elevation * scale);
                        for (int i = 0; i < pl.NumberOfVertices; i++)
                        {
                            var p = pl.GetPoint2dAt(i);
                            geomTokens.AddRange([p.X * scale, p.Y * scale, pl.GetBulgeAt(i)]);
                        }
                        break;
                    case DBText dbt:
                        etype = "TEXT";
                        textVal = dbt.TextString ?? string.Empty;
                        textStyle = dbt.TextStyleName;
                        textHeight = dbt.Height * scale;
                        geomTokens.AddRange([dbt.Position.X * scale, dbt.Position.Y * scale, dbt.Position.Z * scale, dbt.Height * scale, dbt.Rotation]);
                        break;
                    case MText mt:
                        etype = "MTEXT";
                        textVal = AutoCadPostconditionVerifier.StripMTextInlineFormatting(mt.Contents ?? mt.Text ?? string.Empty);
                        textStyle = mt.TextStyleName;
                        textHeight = mt.TextHeight * scale;
                        geomTokens.AddRange([mt.Location.X * scale, mt.Location.Y * scale, mt.Location.Z * scale, mt.TextHeight * scale, mt.Rotation]);
                        break;
                    case BlockReference br:
                    {
                        etype = "INSERT";
                        string blkName = br.Name;
                        var attrs = new List<(string Tag, string Value)>();
                        foreach (ObjectId attId in br.AttributeCollection)
                        {
                            if (tr.GetObject(attId, OpenMode.ForRead) is AttributeReference ar && !ar.IsErased)
                            {
                                attrs.Add((ar.Tag, ar.TextString ?? string.Empty));
                            }
                        }
                        inserts.Add(new CadGeometry2dSolver.CadX6InsertInfo(handle, blkName, layer, attrs));
                        if (attrs.Count > 0) textVal = string.Join(";", attrs.Select(a => $"{a.Tag}={a.Value}"));
                        geomTokens.AddRange([br.Position.X * scale, br.Position.Y * scale, br.Position.Z * scale, br.ScaleFactors.X, br.ScaleFactors.Y, br.Rotation]);
                        break;
                    }
                    case Dimension dim:
                    {
                        etype = "DIMENSION";
                        dimStyle = dim.DimensionStyleName;
                        string subtype = "linear_or_aligned";
                        string unit = "m";
                        double actual = dim.Measurement * scale;
                        double? computed = null;
                        if (dim is AlignedDimension ad)
                        {
                            computed = ad.XLine1Point.DistanceTo(ad.XLine2Point) * scale;
                            geomTokens.AddRange([ad.XLine1Point.X * scale, ad.XLine1Point.Y * scale, ad.XLine2Point.X * scale, ad.XLine2Point.Y * scale]);
                        }
                        else if (dim is RotatedDimension rd)
                        {
                            double dx = (rd.XLine2Point.X - rd.XLine1Point.X) * scale;
                            double dy = (rd.XLine2Point.Y - rd.XLine1Point.Y) * scale;
                            computed = Math.Abs(dx * Math.Cos(rd.Rotation) + dy * Math.Sin(rd.Rotation));
                            geomTokens.AddRange([rd.XLine1Point.X * scale, rd.XLine1Point.Y * scale, rd.XLine2Point.X * scale, rd.XLine2Point.Y * scale, rd.Rotation]);
                        }
                        else if (dim is RadialDimension rad)
                        {
                            subtype = "radial";
                            computed = rad.Center.DistanceTo(rad.ChordPoint) * scale;
                            geomTokens.AddRange([rad.Center.X * scale, rad.Center.Y * scale, rad.ChordPoint.X * scale, rad.ChordPoint.Y * scale]);
                        }
                        else if (dim is DiametricDimension dia)
                        {
                            subtype = "diameter";
                            computed = dia.ChordPoint.DistanceTo(dia.FarChordPoint) * scale;
                            geomTokens.AddRange([dia.ChordPoint.X * scale, dia.ChordPoint.Y * scale, dia.FarChordPoint.X * scale, dia.FarChordPoint.Y * scale]);
                        }
                        else if (dim is Point3AngularDimension ang3)
                        {
                            subtype = "angular_3point";
                            unit = "rad";
                            actual = dim.Measurement;
                            Vector3d v1 = ang3.XLine1Point - ang3.CenterPoint;
                            Vector3d v2 = ang3.XLine2Point - ang3.CenterPoint;
                            if (v1.Length > 1e-12 && v2.Length > 1e-12) computed = v1.GetAngleTo(v2);
                            geomTokens.AddRange([ang3.CenterPoint.X * scale, ang3.CenterPoint.Y * scale, ang3.XLine1Point.X * scale, ang3.XLine1Point.Y * scale]);
                        }
                        dimMeas = (unit, actual);
                        textVal = dim.DimensionText;
                        dims.Add(new CadGeometry2dSolver.CadX6DimensionInfo(
                            handle, layer, dimStyle, subtype, unit, actual, computed, dim.Dimlfac, dim.DimensionText));
                        break;
                    }
                    default:
                        if (bbox is not null) geomTokens.AddRange(bbox);
                        break;
                }

                string ltName = ent.Linetype ?? "ByLayer";
                bool isLtByLayer = string.IsNullOrWhiteSpace(ltName) || string.Equals(ltName, "ByLayer", StringComparison.OrdinalIgnoreCase);
                int lwInt = (int)ent.LineWeight;
                bool isLwByLayer = ent.LineWeight == LineWeight.ByLayer;

                entities.Add(new CadGeometry2dSolver.CadX6SnapshotEntity(
                    handle,
                    etype,
                    layer,
                    ResolveColorSig(ent),
                    ltName,
                    lwInt,
                    ent.Color.IsByLayer,
                    isLtByLayer,
                    isLwByLayer,
                    textVal,
                    textStyle,
                    textHeight,
                    dimStyle,
                    dimMeas,
                    isPaperSpace,
                    isInsert,
                    [.. geomTokens],
                    bbox));
            }
        }

        tr.Commit();
        return (blocks, viewports, inserts, unsupported, entities, dims, layers);
    }

    private static AutoCadQaAndCompareResponse QaCadX6Dispatch(
        string instanceId,
        AutoCadQaAndCompareRequest request,
        ConcurrentDictionary<string, long> editCounters,
        int limit)
    {
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        long editCount = editCounters.GetOrAdd(docId, 0);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        int insunits = (int)db.Insunits;
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCount, insunits);

        if (request.Action == "drawing_preflight_and_completeness")
        {
            double scale = insunits == 0 ? 1.0 : CadX5ValidationHelper.InsunitsToMetersFactor(insunits);
            var (blocks, viewports, inserts, unsupported, entities, _, _) = CollectDatabaseCadX6Data(db, scale);
            var rep = CadGeometry2dSolver.EvaluatePreflightAndCompleteness(
                insunits,
                db.Insunits.ToString(),
                scale,
                unitOverrideProvided: false,
                blocks,
                unsupported,
                viewports,
                inserts,
                entities,
                request.RequiredTitleblockTags,
                request.TitleblockBlockPattern,
                limit);

            return new AutoCadQaAndCompareResponse
            {
                InstanceId = instanceId,
                DocumentId = docId,
                DrawingStateDigest = currentDigest,
                InsunitsCode = insunits,
                Action = request.Action,
                EvaluatedEntities = entities.Count,
                SkippedUnsupportedEntities = unsupported.Count,
                TotalFindings = rep.Issues.Count,
                IsClean = rep.IsReady,
                PreflightReport = rep,
            };
        }

        if (request.Action == "standards_and_bylayer_audit")
        {
            double scale = insunits == 0 ? 1.0 : CadX5ValidationHelper.InsunitsToMetersFactor(insunits);
            var (_, _, _, _, entities, _, layers) = CollectDatabaseCadX6Data(db, scale);
            var rep = CadGeometry2dSolver.EvaluateStandardsAndByLayer(
                layers,
                entities,
                request.LayerFilter,
                request.AllowedLayerRegex,
                request.RequireBylayerColor ?? true,
                request.RequireBylayerLinetype ?? true,
                request.RequireBylayerLineweight ?? true,
                request.AllowedTextStyles,
                request.AllowedDimStyles,
                request.AllowedTextHeights,
                request.FlagLayerZeroGeometry ?? true,
                request.FlagDefpointsGeometry ?? true,
                limit);

            return new AutoCadQaAndCompareResponse
            {
                InstanceId = instanceId,
                DocumentId = docId,
                DrawingStateDigest = currentDigest,
                InsunitsCode = insunits,
                Action = request.Action,
                EvaluatedEntities = rep.CheckedEntityCount,
                TotalFindings = rep.Violations.Count,
                IsClean = rep.IsClean,
                StandardsAuditReport = rep,
            };
        }

        if (request.Action == "dimension_measurement_truth_audit")
        {
            double scale = insunits == 0 ? 1.0 : CadX5ValidationHelper.InsunitsToMetersFactor(insunits);
            var (_, _, _, _, entities, dims, _) = CollectDatabaseCadX6Data(db, scale);
            var rep = CadGeometry2dSolver.EvaluateDimensionMeasurementTruth(
                dims,
                scale,
                request.ExpectedDimlfac ?? 1.0,
                request.MeasurementTolerance ?? 1e-3,
                request.FlagAnyTextOverride ?? true,
                limit);

            return new AutoCadQaAndCompareResponse
            {
                InstanceId = instanceId,
                DocumentId = docId,
                DrawingStateDigest = currentDigest,
                InsunitsCode = insunits,
                Action = request.Action,
                EvaluatedEntities = rep.TotalDimensionsChecked,
                TotalFindings = rep.Findings.Count,
                IsClean = rep.IsClean,
                DimensionTruthReport = rep,
            };
        }

        if (request.Action == "drawing_diff_revisions")
        {
            string basePath = request.BaselineFilePath
                ?? throw new HostExecutionException("ERR_MISSING_BASELINE_PATH", "drawing_diff_revisions requires baseline_file_path.");
            if (!File.Exists(basePath))
            {
                throw new HostExecutionException("BASELINE_NOT_FOUND", $"Baseline file '{basePath}' not found.");
            }
            string baseSha = CadGeometry2dSolver.ComputeBytesSha256Hex(File.ReadAllBytes(basePath));
            using var baseDb = new Database(false, true);
            if (string.Equals(Path.GetExtension(basePath), ".dxf", StringComparison.OrdinalIgnoreCase))
            {
                baseDb.DxfIn(basePath, null);
            }
            else
            {
                baseDb.ReadDwgFile(basePath, FileOpenMode.OpenForReadAndAllShare, true, null);
            }
            double baseScale = (int)baseDb.Insunits == 0 ? 1.0 : CadX5ValidationHelper.InsunitsToMetersFactor((int)baseDb.Insunits);
            var (_, _, _, _, baseEntities, _, _) = CollectDatabaseCadX6Data(baseDb, baseScale);

            string targetSha;
            List<CadGeometry2dSolver.CadX6SnapshotEntity> targetEntities;
            if (!string.IsNullOrWhiteSpace(request.TargetFilePath))
            {
                if (!File.Exists(request.TargetFilePath))
                {
                    throw new HostExecutionException("TARGET_NOT_FOUND", $"Target file '{request.TargetFilePath}' not found.");
                }
                targetSha = CadGeometry2dSolver.ComputeBytesSha256Hex(File.ReadAllBytes(request.TargetFilePath));
                using var targetSideDb = new Database(false, true);
                if (string.Equals(Path.GetExtension(request.TargetFilePath), ".dxf", StringComparison.OrdinalIgnoreCase))
                {
                    targetSideDb.DxfIn(request.TargetFilePath, null);
                }
                else
                {
                    targetSideDb.ReadDwgFile(request.TargetFilePath, FileOpenMode.OpenForReadAndAllShare, true, null);
                }
                double tScale = (int)targetSideDb.Insunits == 0 ? 1.0 : CadX5ValidationHelper.InsunitsToMetersFactor((int)targetSideDb.Insunits);
                (_, _, _, _, targetEntities, _, _) = CollectDatabaseCadX6Data(targetSideDb, tScale);
            }
            else
            {
                targetSha = currentDigest;
                double tScale = insunits == 0 ? 1.0 : CadX5ValidationHelper.InsunitsToMetersFactor(insunits);
                (_, _, _, _, targetEntities, _, _) = CollectDatabaseCadX6Data(db, tScale);
            }

            var diffRep = CadGeometry2dSolver.DiffDrawingSnapshots(
                baseSha,
                targetSha,
                baseEntities,
                targetEntities,
                request.MeasurementTolerance ?? 1e-4,
                request.IncludeUnchanged ?? false,
                limit);

            int findings = diffRep.AddedCount + diffRep.RemovedCount + diffRep.GeometryModifiedCount + diffRep.PropertyModifiedCount;
            return new AutoCadQaAndCompareResponse
            {
                InstanceId = instanceId,
                DocumentId = docId,
                DrawingStateDigest = currentDigest,
                InsunitsCode = insunits,
                Action = request.Action,
                EvaluatedEntities = targetEntities.Count,
                TotalFindings = findings,
                IsClean = diffRep.Identical,
                RevisionDiffReport = diffRep,
            };
        }

        throw new HostExecutionException("ERR_UNSUPPORTED_QA_ACTION", $"Unsupported QA action '{request.Action}'.");
    }
#endif
}
