using System.Collections.Concurrent;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;
using CoreCurve2d = Cemp.AutoCad.Core.Geometry.Curve2d;
using CoreVertex2d = Cemp.AutoCad.Core.Geometry.Vertex2d;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.Inspection;

public static partial class AutoCadInspectorH3
{
    public static AutoCadMeasureAndAnalyzeResponse MeasureAndAnalyze(
        string instanceId,
        AutoCadMeasureAndAnalyzeRequest request,
        ConcurrentDictionary<string, long> editCounters)
    {
        request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        if (request.Action == "block_attribute_extract_bom")
        {
            return MeasureBlockAttributeExtractBom(instanceId, request, editCounters);
        }
        if (request.Action == "table_extract_to_engineering_table")
        {
            return MeasureTableExtractToEngineeringTable(instanceId, request, editCounters);
        }
        if (request.Action is "measure_curves"
            or "measure_area_and_perimeter"
            or "measure_distance"
            or "measure_angle_and_curvature"
            or "measure_section_properties_2d"
            or "layer_and_entity_quantity_summary"
            or "dimension_and_text_quantity_crosscheck")
        {
            return MeasureCadX5Analysis(instanceId, request, editCounters);
        }
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        var handleSet = BuildHandleFilterSet(request.Handles);
        var osnapKinds = request.OsnapKinds ?? [];
        string extendMode = request.ExtendMode ?? "none";
        double tol = request.Tolerance ?? 1e-6;
        Pt2? refPt = request.ReferencePoint is { Length: >= 2 } ? new Pt2(request.ReferencePoint[0], request.ReferencePoint[1]) : null;

        var targets = new List<(string Handle, string EntityType, CoreCurve2d Curve)>();
        var warnings = new List<string>();

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
            foreach (ObjectId objId in ms)
            {
                if (objId.IsNull || objId.IsErased) continue;
                if (tr.GetObject(objId, OpenMode.ForRead) is not Entity ent) continue;
                string h = ent.Handle.ToString();
                if (handleSet is not null && !handleSet.Contains(h)) continue;
                if (handleSet is null && !string.IsNullOrWhiteSpace(request.Layer) && !string.Equals(ent.Layer, request.Layer, StringComparison.OrdinalIgnoreCase))
                    continue;
                if (TryEntityToCurve2d(ent, out var tname, out var curve) && curve is not null)
                {
                    targets.Add((h, tname, curve));
                }
                else
                {
                    warnings.Add($"Entity '{h}' ({ent.GetType().Name}) skipped for curve intersection/OSNAP analysis.");
                }
            }
            tr.Commit();
        }

        var intersections = new List<AutoCadCurveIntersectionDto>();
        var osnaps = new List<AutoCadOsnapPointDto>();
        foreach (var (h, et, c) in targets)
        {
            foreach (var sn in CadGeometry2dSolver.ExtractOsnapPoints(c, osnapKinds, refPt))
            {
                osnaps.Add(new AutoCadOsnapPointDto
                {
                    Handle = h, EntityType = et, OsnapKind = sn.Kind,
                    Point = [sn.Point.X, sn.Point.Y, 0.0], TangentDeg = sn.TangentDeg
                });
            }
        }
        for (int i = 0; i < targets.Count; i++)
        {
            for (int j = i + 1; j < targets.Count; j++)
            {
                foreach (var hit in CadGeometry2dSolver.ComputeCurveIntersections(targets[i].Curve, targets[j].Curve, extendMode, tol))
                {
                    intersections.Add(new AutoCadCurveIntersectionDto
                    {
                        HandleA = targets[i].Handle, HandleB = targets[j].Handle, Kind = hit.Kind,
                        Point = [hit.Point.X, hit.Point.Y, 0.0], ParamA = hit.ParamA, ParamB = hit.ParamB
                    });
                }
            }
        }

        return new AutoCadMeasureAndAnalyzeResponse
        {
            InstanceId = instanceId, DocumentId = docId, DrawingStateDigest = currentDigest, InsunitsCode = (int)db.Insunits,
            Action = request.Action, AnalyzedHandles = targets.Select(t => t.Handle).ToList(),
            PairwiseIntersections = intersections, OsnapPoints = osnaps, Warnings = warnings
        };
#else
        return new AutoCadMeasureAndAnalyzeResponse
        {
            InstanceId = instanceId,
            DocumentId = request.DocumentId ?? "doc-simulated-1",
            DrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(request.DocumentId ?? "doc-simulated-1", 0, 0, 6),
            InsunitsCode = 6,
            Action = request.Action
        };
#endif
    }

    public static AutoCadQaAndCompareResponse QaAndCompare(
        string instanceId,
        AutoCadQaAndCompareRequest request,
        ConcurrentDictionary<string, long> editCounters)
    {
        int limit = request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        if (request.Action == "layer_usage_and_orphan_audit")
        {
            return QaLayerUsageAndOrphanAudit(instanceId, request, editCounters, limit);
        }
        if (request.Action == "boundary_validate_closure_and_islands")
        {
            return QaBoundaryValidateClosureAndIslands(instanceId, request, editCounters, limit);
        }
        if (request.Action is "drawing_preflight_and_completeness"
            or "standards_and_bylayer_audit"
            or "dimension_measurement_truth_audit"
            or "drawing_diff_revisions")
        {
            return QaCadX6Dispatch(instanceId, request, editCounters, limit);
        }
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        double dupTol = request.DuplicateTolerance ?? 1e-4;
        double gapMin = request.GapMinTolerance ?? 1e-6;
        double gapMax = request.GapMaxThreshold ?? 0.01;
        double overshootMax = request.OvershootMaxLength ?? 0.25;
        bool checkCollisions = request.CheckAnnotationCollisions ?? true;

        var auditInputs = new List<AuditEntityInput>();
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
            foreach (ObjectId objId in ms)
            {
                if (objId.IsNull || objId.IsErased) continue;
                if (tr.GetObject(objId, OpenMode.ForRead) is not Entity ent) continue;
                if (!string.IsNullOrWhiteSpace(request.Layer) && !string.Equals(ent.Layer, request.Layer, StringComparison.OrdinalIgnoreCase))
                    continue;
                TryEntityToCurve2d(ent, out var tname, out var curve);
                (Pt2 Min, Pt2 Max)? bbox = null;
                try
                {
                    Extents3d ext = ent.GeometricExtents;
                    bbox = (new Pt2(ext.MinPoint.X, ext.MinPoint.Y), new Pt2(ext.MaxPoint.X, ext.MaxPoint.Y));
                }
                catch { }
                auditInputs.Add(new AuditEntityInput
                {
                    Handle = ent.Handle.ToString(),
                    Layer = ent.Layer,
                    EntityType = tname,
                    Curve = curve,
                    Bbox = bbox
                });
            }
            tr.Commit();
        }

        var rep = CadGeometry2dSolver.AuditTopology(auditInputs, dupTol, gapMin, gapMax, overshootMax, checkCollisions, limit);
        int totalFindings = rep.DuplicatePairs.Count + rep.CollinearOverlapPairs.Count + rep.NearGapPairs.Count + rep.DanglingOvershoots.Count + rep.AnnotationCollisions.Count;
        var resp = new AutoCadQaAndCompareResponse
        {
            InstanceId = instanceId, DocumentId = docId, DrawingStateDigest = currentDigest, InsunitsCode = (int)db.Insunits,
            Action = request.Action, EvaluatedEntities = rep.EvaluatedCount, SkippedUnsupportedEntities = rep.SkippedCount,
            TotalFindings = totalFindings, IsClean = totalFindings == 0
        };
        resp.DuplicatePairs.AddRange(rep.DuplicatePairs);
        resp.CollinearOverlapPairs.AddRange(rep.CollinearOverlapPairs);
        resp.NearGapPairs.AddRange(rep.NearGapPairs);
        resp.DanglingOvershoots.AddRange(rep.DanglingOvershoots);
        resp.AnnotationCollisions.AddRange(rep.AnnotationCollisions);
        return resp;
#else
        return new AutoCadQaAndCompareResponse
        {
            InstanceId = instanceId,
            DocumentId = request.DocumentId ?? "doc-simulated-1",
            DrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(request.DocumentId ?? "doc-simulated-1", 0, 0, 6),
            InsunitsCode = 6,
            Action = request.Action,
            IsClean = true
        };
#endif
    }

#if AUTOCAD_SDK_AVAILABLE
    internal static bool TryEntityToCurve2d(Entity ent, out string typeName, out CoreCurve2d? curve)
    {
        curve = null;
        typeName = ent switch
        {
            Line => "LINE",
            Circle => "CIRCLE",
            Arc => "ARC",
            Polyline => "LWPOLYLINE",
            Ellipse => "ELLIPSE",
            Ray => "RAY",
            Xline => "XLINE",
            Spline => "SPLINE",
            Solid => "SOLID",
            Region => "REGION",
            DBText => "TEXT",
            MText => "MTEXT",
            Dimension => "DIMENSION",
            DBPoint => "POINT",
            _ => ent.GetType().Name.ToUpperInvariant()
        };
        switch (ent)
        {
            case Line l:
                curve = new CoreCurve2d.Line(new Pt2(l.StartPoint.X, l.StartPoint.Y), new Pt2(l.EndPoint.X, l.EndPoint.Y));
                return true;
            case Circle c:
                curve = new CoreCurve2d.Circle(new Pt2(c.Center.X, c.Center.Y), c.Radius);
                return true;
            case Arc a:
                curve = new CoreCurve2d.Arc(new Pt2(a.Center.X, a.Center.Y), a.Radius, a.StartAngle, a.EndAngle);
                return true;
            case Polyline p:
                var verts = new List<CoreVertex2d>(p.NumberOfVertices);
                for (int i = 0; i < p.NumberOfVertices; i++)
                {
                    Point2d pt = p.GetPoint2dAt(i);
                    verts.Add(new CoreVertex2d(pt.X, pt.Y, p.GetBulgeAt(i)));
                }
                curve = new CoreCurve2d.LwPolyline(verts, p.Closed);
                return true;
            case Ellipse e:
                curve = new CoreCurve2d.Ellipse(new Pt2(e.Center.X, e.Center.Y), new Pt2(e.MajorAxis.X, e.MajorAxis.Y), e.RadiusRatio, e.StartAngle, e.EndAngle);
                return true;
            case Ray r:
                curve = new CoreCurve2d.Ray(new Pt2(r.BasePoint.X, r.BasePoint.Y), new Pt2(r.UnitDir.X, r.UnitDir.Y));
                return true;
            case Xline x:
                curve = new CoreCurve2d.XLine(new Pt2(x.BasePoint.X, x.BasePoint.Y), new Pt2(x.UnitDir.X, x.UnitDir.Y));
                return true;
            case Spline s:
                var fit = new List<Pt2>(s.NumFitPoints);
                for (int i = 0; i < s.NumFitPoints; i++) { Point3d pt = s.GetFitPointAt(i); fit.Add(new Pt2(pt.X, pt.Y)); }
                var ctrl = new List<Pt2>(s.NumControlPoints);
                for (int i = 0; i < s.NumControlPoints; i++) { Point3d pt = s.GetControlPointAt(i); ctrl.Add(new Pt2(pt.X, pt.Y)); }
                curve = new CoreCurve2d.Spline(fit, ctrl, s.Closed);
                return true;
            default:
                return false;
        }
    }
#endif
}
