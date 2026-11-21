using System.Collections.Concurrent;
using System.Text.RegularExpressions;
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
#if AUTOCAD_SDK_AVAILABLE
    private static bool LayerMatchesFilterCadX5(string layer, List<string>? filter)
    {
        if (filter is null || filter.Count == 0) return true;
        foreach (string pat in filter)
        {
            if (string.IsNullOrWhiteSpace(pat)) continue;
            string rx = "^" + Regex.Escape(pat.Trim()).Replace("\\*", ".*").Replace("\\?", ".") + "$";
            if (Regex.IsMatch(layer ?? string.Empty, rx, RegexOptions.IgnoreCase))
                return true;
        }
        return false;
    }

    private static bool TryEntityToScaledCurve2d(Entity ent, double scale, out string typeName, out CoreCurve2d? curve)
    {
        curve = null;
        typeName = ent switch
        {
            Line => "LINE",
            Circle => "CIRCLE",
            Arc => "ARC",
            Polyline => "LWPOLYLINE",
            Polyline2d => "POLYLINE",
            Ellipse => "ELLIPSE",
            Ray => "RAY",
            Xline => "XLINE",
            Spline => "SPLINE",
            Hatch => "HATCH",
            Region => "REGION",
            DBText => "TEXT",
            MText => "MTEXT",
            Dimension => "DIMENSION",
            BlockReference => "INSERT",
            _ => ent.GetType().Name.ToUpperInvariant()
        };
        switch (ent)
        {
            case Line l:
                curve = new CoreCurve2d.Line(new Pt2(l.StartPoint.X * scale, l.StartPoint.Y * scale), new Pt2(l.EndPoint.X * scale, l.EndPoint.Y * scale));
                return true;
            case Circle c:
                curve = new CoreCurve2d.Circle(new Pt2(c.Center.X * scale, c.Center.Y * scale), c.Radius * scale);
                return true;
            case Arc a:
                curve = new CoreCurve2d.Arc(new Pt2(a.Center.X * scale, a.Center.Y * scale), a.Radius * scale, a.StartAngle, a.EndAngle);
                return true;
            case Polyline p:
            {
                var verts = new List<CoreVertex2d>(p.NumberOfVertices);
                for (int i = 0; i < p.NumberOfVertices; i++)
                {
                    Point2d pt = p.GetPoint2dAt(i);
                    verts.Add(new CoreVertex2d(pt.X * scale, pt.Y * scale, p.GetBulgeAt(i)));
                }
                curve = new CoreCurve2d.LwPolyline(verts, p.Closed);
                return true;
            }
            case Ellipse e:
                curve = new CoreCurve2d.Ellipse(
                    new Pt2(e.Center.X * scale, e.Center.Y * scale),
                    new Pt2(e.MajorAxis.X * scale, e.MajorAxis.Y * scale),
                    e.RadiusRatio, e.StartAngle, e.EndAngle);
                return true;
            case Ray r:
                curve = new CoreCurve2d.Ray(new Pt2(r.BasePoint.X * scale, r.BasePoint.Y * scale), new Pt2(r.UnitDir.X, r.UnitDir.Y));
                return true;
            case Xline x:
                curve = new CoreCurve2d.XLine(new Pt2(x.BasePoint.X * scale, x.BasePoint.Y * scale), new Pt2(x.UnitDir.X, x.UnitDir.Y));
                return true;
            case Spline s:
            {
                var fit = new List<Pt2>(s.NumFitPoints);
                for (int i = 0; i < s.NumFitPoints; i++) { Point3d pt = s.GetFitPointAt(i); fit.Add(new Pt2(pt.X * scale, pt.Y * scale)); }
                var ctrl = new List<Pt2>(s.NumControlPoints);
                for (int i = 0; i < s.NumControlPoints; i++) { Point3d pt = s.GetControlPointAt(i); ctrl.Add(new Pt2(pt.X * scale, pt.Y * scale)); }
                curve = new CoreCurve2d.Spline(fit, ctrl, s.Closed);
                return true;
            }
            default:
                return false;
        }
    }

    private static List<(bool IsExternal, CoreCurve2d Loop)> ExtractHatchLoopsScaled(Hatch h, double scale)
    {
        var list = new List<(bool, CoreCurve2d)>();
        for (int i = 0; i < h.NumberOfLoops; i++)
        {
            HatchLoop loop = h.GetLoopAt(i);
            bool isExt = (loop.LoopType & HatchLoopTypes.External) != 0 || (loop.LoopType & HatchLoopTypes.Outermost) != 0;
            if (loop.IsPolyline && loop.Polyline is not null)
            {
                var verts = new List<CoreVertex2d>(loop.Polyline.Count);
                foreach (BulgeVertex bv in loop.Polyline)
                    verts.Add(new CoreVertex2d(bv.Vertex.X * scale, bv.Vertex.Y * scale, bv.Bulge));
                if (verts.Count >= 2) list.Add((isExt, new CoreCurve2d.LwPolyline(verts, true)));
            }
            else if (loop.Curves is not null && loop.Curves.Count > 0)
            {
                var verts = new List<CoreVertex2d>();
                foreach (Autodesk.AutoCAD.Geometry.Curve2d c2 in loop.Curves)
                {
                    if (c2 is CircularArc2d ca && ca.IsClosed())
                    {
                        list.Add((isExt, new CoreCurve2d.Circle(new Pt2(ca.Center.X * scale, ca.Center.Y * scale), ca.Radius * scale)));
                        verts.Clear();
                        break;
                    }
                    Point2d[] pts = c2.GetSamplePoints(16);
                    foreach (Point2d p in pts)
                        verts.Add(new CoreVertex2d(p.X * scale, p.Y * scale, 0.0));
                }
                if (verts.Count >= 3) list.Add((isExt, new CoreCurve2d.LwPolyline(verts, true)));
            }
        }
        return list;
    }

    private static string NormHandleCadX5(string raw)
    {
        string s = raw.Trim();
        if (s.StartsWith("0x", StringComparison.OrdinalIgnoreCase)) s = s[2..];
        s = s.TrimStart('0');
        return string.IsNullOrEmpty(s) ? "0" : s.ToUpperInvariant();
    }

    private static AutoCadMeasureAndAnalyzeResponse MeasureCadX5Analysis(
        string instanceId,
        AutoCadMeasureAndAnalyzeRequest request,
        ConcurrentDictionary<string, long> editCounters)
    {
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        int insunits = (int)db.Insunits;
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, insunits);
        double scale = CadX5ValidationHelper.InsunitsToMetersFactor(insunits);

        var resp = new AutoCadMeasureAndAnalyzeResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = currentDigest,
            InsunitsCode = insunits,
            Action = request.Action
        };
        if (insunits == 0)
        {
            resp.Warnings.Add("Drawing INSUNITS is 0 (Unitless); treating AutoCAD DB coordinates as 1:1 meters.");
        }

        using Transaction tr = db.TransactionManager.StartTransaction();
        BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);

        var entityMap = new Dictionary<string, Entity>(StringComparer.OrdinalIgnoreCase);
        var modelEntities = new List<Entity>();
        foreach (ObjectId objId in ms)
        {
            if (objId.IsNull || objId.IsErased) continue;
            if (tr.GetObject(objId, OpenMode.ForRead) is not Entity ent) continue;
            entityMap[NormHandleCadX5(ent.Handle.ToString())] = ent;
            modelEntities.Add(ent);
        }

        Entity LookupEntity(string rawHandle)
        {
            if (!entityMap.TryGetValue(NormHandleCadX5(rawHandle), out Entity? ent))
                throw new ProtocolValidationException("ERR_INVALID_HANDLE", $"Entity handle '{rawHandle}' not found in ModelSpace.");
            return ent;
        }

        switch (request.Action)
        {
            case "measure_curves":
            {
                bool includeSeg = request.IncludeSegmentBreakdown ?? true;
                var list = new List<AutoCadCurveMeasurementDto>();
                double totalM = 0.0;
                foreach (string rh in request.Handles!)
                {
                    Entity ent = LookupEntity(rh);
                    if (!TryEntityToScaledCurve2d(ent, scale, out string tname, out CoreCurve2d? curve) || curve is null)
                        throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", $"Entity '{rh}' ({ent.GetType().Name}) is not a measurable 2D curve.");
                    var cm = CadGeometry2dSolver.MeasureCurveMetrics2d(curve, includeSeg);
                    double? nativeLenM = null;
                    if (ent is Curve dbCurve)
                    {
                        try
                        {
                            nativeLenM = Math.Abs(dbCurve.GetDistanceAtParameter(dbCurve.EndParam) - dbCurve.GetDistanceAtParameter(dbCurve.StartParam)) * scale;
                        }
                        catch { }
                    }
                    totalM += cm.LengthM;
                    resp.AnalyzedHandles.Add(ent.Handle.ToString());
                    list.Add(new AutoCadCurveMeasurementDto
                    {
                        Handle = ent.Handle.ToString(), EntityType = tname, Layer = ent.Layer ?? "0",
                        LengthM = cm.LengthM, ChordLengthM = cm.ChordLengthM,
                        SagittaM = cm.SagittaM, RadiusM = cm.RadiusM, SweepAngleDeg = cm.SweepAngleDeg,
                        IsClosed = cm.IsClosed, NativeAcadLengthM = nativeLenM, Segments = cm.Segments
                    });
                }
                resp.CurveMeasurements = list;
                resp.TotalLengthM = totalM;
                resp.DisplayUnitTotals = new Dictionary<string, double>
                {
                    ["m"] = totalM, ["cm"] = totalM * 100.0, ["mm"] = totalM * 1000.0,
                    ["ft"] = totalM / 0.3048, ["in"] = totalM / 0.0254
                };
                break;
            }
            case "measure_area_and_perimeter":
            {
                var outer = new List<(string, CoreCurve2d, double?)>();
                var holes = new List<(string, CoreCurve2d, double?)>();
                if (request.AdHocPolygon is { Count: >= 3 })
                {
                    var verts = request.AdHocPolygon.Select(p => new CoreVertex2d(p[0], p[1], 0.0)).ToList();
                    outer.Add(("AD_HOC_POLYGON", new CoreCurve2d.LwPolyline(verts, true), null));
                }
                else
                {
                    foreach (string rh in request.OuterHandles!)
                    {
                        Entity ent = LookupEntity(rh);
                        if (ent is Hatch hh)
                        {
                            double? hArea = null;
                            try { hArea = hh.Area * scale * scale; } catch { }
                            var hloops = ExtractHatchLoopsScaled(hh, scale);
                            bool firstExt = false;
                            foreach (var (isExt, loopCurve) in hloops)
                            {
                                if (isExt || !firstExt) { outer.Add((ent.Handle.ToString(), loopCurve, hArea)); firstExt = true; }
                                else holes.Add(($"{ent.Handle}:island", loopCurve, null));
                            }
                            if (!firstExt) throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", $"HATCH '{rh}' has no reconstructible boundary loop.");
                        }
                        else if (TryEntityToScaledCurve2d(ent, scale, out _, out CoreCurve2d? curve) && curve is not null)
                        {
                            double? cArea = null;
                            if (ent is Curve dbCurve) { try { cArea = dbCurve.Area * scale * scale; } catch { } }
                            outer.Add((ent.Handle.ToString(), curve, cArea));
                        }
                        else throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", $"Outer entity '{rh}' has no closed 2D curve boundary.");
                        resp.AnalyzedHandles.Add(ent.Handle.ToString());
                    }
                }
                if (request.InnerHoleHandles is not null)
                {
                    foreach (string rh in request.InnerHoleHandles)
                    {
                        Entity ent = LookupEntity(rh);
                        if (!TryEntityToScaledCurve2d(ent, scale, out _, out CoreCurve2d? hc) || hc is null)
                            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", $"Inner hole entity '{rh}' is not a closed 2D curve.");
                        double? hArea = null;
                        if (ent is Curve dbCurve) { try { hArea = dbCurve.Area * scale * scale; } catch { } }
                        holes.Add((ent.Handle.ToString(), hc, hArea));
                        resp.AnalyzedHandles.Add(ent.Handle.ToString());
                    }
                }
                resp.AreaAndPerimeter = CadGeometry2dSolver.MeasureClosedAreaAndPerimeter2d(outer, holes, request.ThicknessMForVolume);
                break;
            }
            case "measure_distance":
            {
                CoreCurve2d? LookupCurve(string? rawH)
                {
                    if (string.IsNullOrWhiteSpace(rawH)) return null;
                    Entity ent = LookupEntity(rawH);
                    if (!TryEntityToScaledCurve2d(ent, scale, out _, out CoreCurve2d? c) || c is null)
                        throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", $"Entity '{rawH}' is not a 2D curve.");
                    resp.AnalyzedHandles.Add(ent.Handle.ToString());
                    return c;
                }
                Pt2? p1 = request.Point1 is { Length: >= 2 } ? new Pt2(request.Point1[0], request.Point1[1]) : null;
                Pt2? p2 = request.Point2 is { Length: >= 2 } ? new Pt2(request.Point2[0], request.Point2[1]) : null;
                CoreCurve2d? ca = LookupCurve(request.HandleA);
                CoreCurve2d? cb = LookupCurve(request.HandleB);
                if (p1.HasValue && !p2.HasValue && ca is null && cb is not null) { ca = cb; cb = null; }
                if (!p1.HasValue && p2.HasValue && ca is not null && cb is null) { p1 = p2; p2 = null; }
                resp.DistanceMeasurement = CadGeometry2dSolver.MeasureDistance2d(p1, p2, ca, cb);
                break;
            }
            case "measure_angle_and_curvature":
            {
                Entity entA = LookupEntity(request.HandleA!);
                if (!TryEntityToScaledCurve2d(entA, scale, out _, out CoreCurve2d? ca) || ca is null)
                    throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", $"Entity '{request.HandleA}' is not a 2D curve.");
                resp.AnalyzedHandles.Add(entA.Handle.ToString());
                CoreCurve2d? cb = null;
                if (!string.IsNullOrWhiteSpace(request.HandleB))
                {
                    Entity entB = LookupEntity(request.HandleB);
                    if (!TryEntityToScaledCurve2d(entB, scale, out _, out cb) || cb is null)
                        throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", $"Entity '{request.HandleB}' is not a 2D curve.");
                    resp.AnalyzedHandles.Add(entB.Handle.ToString());
                }
                resp.AngleAndCurvature = CadGeometry2dSolver.MeasureAngleAndCurvature2d(
                    ca, request.SegmentIndexA, cb, request.SegmentIndexB, request.AngularTolDeg ?? 0.01);
                break;
            }
            case "measure_section_properties_2d":
            {
                Entity outerEnt = LookupEntity(request.OuterHandle!);
                var voids = new List<CoreCurve2d>();
                CoreCurve2d outerCurve;
                if (outerEnt is Hatch hh)
                {
                    var loops = ExtractHatchLoopsScaled(hh, scale);
                    CoreCurve2d? ext = null;
                    foreach (var (isExt, c) in loops)
                    {
                        if (isExt && ext is null) ext = c;
                        else voids.Add(c);
                    }
                    outerCurve = ext ?? throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", $"HATCH '{request.OuterHandle}' has no outer loop.");
                }
                else if (TryEntityToScaledCurve2d(outerEnt, scale, out _, out CoreCurve2d? oc) && oc is not null)
                {
                    outerCurve = oc;
                }
                else
                {
                    throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", $"Entity '{request.OuterHandle}' cannot define a closed planar section.");
                }
                resp.AnalyzedHandles.Add(outerEnt.Handle.ToString());
                if (request.InnerVoidHandles is not null)
                {
                    foreach (string vh in request.InnerVoidHandles)
                    {
                        Entity vent = LookupEntity(vh);
                        if (!TryEntityToScaledCurve2d(vent, scale, out _, out CoreCurve2d? vc) || vc is null)
                            throw new ProtocolValidationException("ERR_INVALID_SECTION_BOUNDARY", $"Inner void '{vh}' cannot define a closed planar loop.");
                        voids.Add(vc);
                        resp.AnalyzedHandles.Add(vent.Handle.ToString());
                    }
                }
                resp.SectionProperties2d = CadGeometry2dSolver.ComputeSectionProperties2d(outerCurve, voids);
                break;
            }
            case "layer_and_entity_quantity_summary":
            {
                var summary = new AutoCadLayerQuantitySummaryDto { IncludeHatchesInArea = request.IncludeHatchesInArea ?? false };
                var byLayer = new SortedDictionary<string, AutoCadLayerQuantityRowDto>(StringComparer.Ordinal);
                AutoCadLayerQuantityRowDto GetRow(string layer)
                {
                    if (!byLayer.TryGetValue(layer, out var r))
                    {
                        r = new AutoCadLayerQuantityRowDto { Layer = layer };
                        byLayer[layer] = r;
                    }
                    return r;
                }
                foreach (Entity ent in modelEntities)
                {
                    string layer = ent.Layer ?? "0";
                    if (!LayerMatchesFilterCadX5(layer, request.LayerFilter)) continue;
                    if (request.BboxMin is { Length: >= 2 } && request.BboxMax is { Length: >= 2 })
                    {
                        try
                        {
                            Extents3d ext = ent.GeometricExtents;
                            if (ext.MaxPoint.X * scale < request.BboxMin[0] - 1e-9 || ext.MinPoint.X * scale > request.BboxMax[0] + 1e-9 ||
                                ext.MaxPoint.Y * scale < request.BboxMin[1] - 1e-9 || ext.MinPoint.Y * scale > request.BboxMax[1] + 1e-9)
                                continue;
                        }
                        catch { }
                    }
                    TryEntityToScaledCurve2d(ent, scale, out string tname, out CoreCurve2d? curve);
                    summary.TotalEntities++;
                    summary.CountsByType[tname] = summary.CountsByType.GetValueOrDefault(tname) + 1;
                    var row = GetRow(layer);
                    row.EntityCount++;
                    row.CountsByType[tname] = row.CountsByType.GetValueOrDefault(tname) + 1;
                    resp.AnalyzedHandles.Add(ent.Handle.ToString());

                    if (ent is BlockReference br)
                    {
                        string bname = br.Name ?? string.Empty;
                        row.BlockCounts[bname] = row.BlockCounts.GetValueOrDefault(bname) + 1;
                        summary.BlockCounts[bname] = summary.BlockCounts.GetValueOrDefault(bname) + 1;
                    }
                    else if (ent is Hatch hh)
                    {
                        double hArea = 0.0;
                        try { hArea = hh.Area * scale * scale; } catch { }
                        row.HatchCount++;
                        row.HatchAreaM2 += hArea;
                        summary.TotalHatchAreaM2 += hArea;
                    }
                    else if (curve is not null && curve is not CoreCurve2d.Ray and not CoreCurve2d.XLine)
                    {
                        var cm = CadGeometry2dSolver.MeasureCurveMetrics2d(curve, false);
                        if (cm.IsClosed)
                        {
                            try
                            {
                                var (a, p, _) = CadGeometry2dSolver.MeasureSingleClosedLoop2d(curve);
                                row.ClosedCurveCount++;
                                row.TotalClosedAreaM2 += a;
                                row.TotalClosedPerimeterM += p;
                                summary.TotalClosedAreaM2 += a;
                                summary.TotalClosedPerimeterM += p;
                            }
                            catch
                            {
                                row.OpenCurveCount++;
                                row.TotalOpenLengthM += cm.LengthM;
                                summary.TotalOpenLengthM += cm.LengthM;
                            }
                        }
                        else
                        {
                            row.OpenCurveCount++;
                            row.TotalOpenLengthM += cm.LengthM;
                            summary.TotalOpenLengthM += cm.LengthM;
                        }
                    }
                }
                summary.Layers = [.. byLayer.Values];
                summary.EffectiveTotalAreaM2 = summary.IncludeHatchesInArea
                    ? summary.TotalClosedAreaM2 + summary.TotalHatchAreaM2
                    : summary.TotalClosedAreaM2;
                resp.LayerQuantitySummary = summary;
                break;
            }
            case "dimension_and_text_quantity_crosscheck":
            {
                var annots = new List<CadGeometry2dSolver.CrosscheckAnnotationInput>();
                var geoms = new List<CadGeometry2dSolver.CrosscheckGeomInput>();
                foreach (Entity ent in modelEntities)
                {
                    string h = ent.Handle.ToString();
                    string layer = ent.Layer ?? "0";
                    if (LayerMatchesFilterCadX5(layer, request.AnnotationLayerFilter))
                    {
                        if (ent is DBText dbt)
                            annots.Add(new(h, layer, dbt.TextString ?? string.Empty, new Pt2(dbt.Position.X * scale, dbt.Position.Y * scale), null));
                        else if (ent is MText mt)
                            annots.Add(new(h, layer, AutoCadPostconditionVerifier.StripMTextInlineFormatting(mt.Contents ?? mt.Text ?? string.Empty), new Pt2(mt.Location.X * scale, mt.Location.Y * scale), null));
                        else if (ent is Dimension dim && !string.IsNullOrWhiteSpace(dim.DimensionText) && !dim.DimensionText.Contains("<>"))
                            annots.Add(new(h, layer, AutoCadPostconditionVerifier.StripMTextInlineFormatting(dim.DimensionText), new Pt2(dim.TextPosition.X * scale, dim.TextPosition.Y * scale), dim.Measurement * scale));
                    }
                    if (LayerMatchesFilterCadX5(layer, request.GeometryLayerFilter) && TryEntityToScaledCurve2d(ent, scale, out _, out CoreCurve2d? curve) && curve is not null)
                    {
                        geoms.Add(new(h, curve));
                        resp.AnalyzedHandles.Add(h);
                    }
                }
                resp.AnnotationCrosscheck = CadGeometry2dSolver.CrosscheckAnnotationsAndQuantities(
                    annots,
                    geoms,
                    request.AreaRelTolerance ?? 0.01,
                    request.LengthAbsToleranceM ?? 0.005,
                    request.MaxSearchRadiusM ?? 5.0);
                break;
            }
        }

        tr.Commit();
        return resp;
    }
#endif
}
