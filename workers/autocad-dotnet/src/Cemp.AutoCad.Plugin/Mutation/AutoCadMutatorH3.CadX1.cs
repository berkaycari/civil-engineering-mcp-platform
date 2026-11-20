using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;
using CoreCurve2d = Cemp.AutoCad.Core.Geometry.Curve2d;
using CoreVertex2d = Cemp.AutoCad.Core.Geometry.Vertex2d;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.Mutation;

public static partial class AutoCadMutatorH3
{
#if AUTOCAD_SDK_AVAILABLE
    private static void ValidateCadX1Preview(Database db, Transaction tr, BlockTable bt, AutoCadEditOpDto op)
    {
        if (!string.IsNullOrWhiteSpace(op.BlockName) && op.Op == "create_point_or_divide" && !bt.Has(op.BlockName))
        {
            throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{op.BlockName}' does not exist in drawing.");
        }
        if (!string.IsNullOrWhiteSpace(op.AlongCurveHandle))
        {
            ResolveEntityId(db, op.AlongCurveHandle!);
        }
        if (!string.IsNullOrWhiteSpace(op.SecondHandle))
        {
            ResolveEntityId(db, op.SecondHandle!);
        }
        foreach (var list in new[] { op.CuttingEdgeHandles, op.BoundaryEdgeHandles, op.OuterCurveHandles, op.InnerHoleCurveHandles })
        {
            if (list is null) continue;
            foreach (var h in list) ResolveEntityId(db, h);
        }
    }

    private static void SnapshotCadX1Auxiliary(
        Database db,
        Transaction tr,
        AutoCadEditOpDto op,
        Dictionary<string, EntityPostconditionSnapshot> entities,
        ref Dictionary<string, List<EntityPostconditionSnapshot>>? preBlocks)
    {
        void SnapHandle(string? h)
        {
            if (string.IsNullOrWhiteSpace(h) || entities.ContainsKey(h)) return;
            ObjectId oid = ResolveEntityId(db, h);
            if (tr.GetObject(oid, OpenMode.ForRead) is Entity ent)
            {
                entities[h] = ReadEntitySnapshot(tr, ent);
            }
        }

        SnapHandle(op.AlongCurveHandle);
        SnapHandle(op.SecondHandle);
        if (op.CuttingEdgeHandles is not null) foreach (var h in op.CuttingEdgeHandles) SnapHandle(h);
        if (op.BoundaryEdgeHandles is not null) foreach (var h in op.BoundaryEdgeHandles) SnapHandle(h);
        if (op.OuterCurveHandles is not null) foreach (var h in op.OuterCurveHandles) SnapHandle(h);
        if (op.InnerHoleCurveHandles is not null) foreach (var h in op.InnerHoleCurveHandles) SnapHandle(h);

        if (op.Op == "explode_entities" && op.Handles is not null)
        {
            preBlocks ??= new Dictionary<string, List<EntityPostconditionSnapshot>>(StringComparer.OrdinalIgnoreCase);
            foreach (var h in op.Handles)
            {
                ObjectId oid = ResolveEntityId(db, h);
                if (tr.GetObject(oid, OpenMode.ForRead) is BlockReference bref
                    && !bref.BlockTableRecord.IsNull
                    && tr.GetObject(bref.BlockTableRecord, OpenMode.ForRead) is BlockTableRecord btr
                    && !preBlocks.ContainsKey(btr.Name))
                {
                    var children = new List<EntityPostconditionSnapshot>();
                    foreach (ObjectId cid in btr)
                    {
                        if (!cid.IsNull && !cid.IsErased && tr.GetObject(cid, OpenMode.ForRead) is Entity ce)
                        {
                            children.Add(ReadEntitySnapshot(tr, ce));
                        }
                    }
                    preBlocks[btr.Name] = children;
                }
            }
        }

        if (op.Op == "overkill_and_snap_endpoints" && op.Handles is null)
        {
            BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
            foreach (ObjectId cid in ms)
            {
                if (cid.IsNull || cid.IsErased || tr.GetObject(cid, OpenMode.ForRead) is not Entity ce) continue;
                if (!string.IsNullOrWhiteSpace(op.Layer) && !string.Equals(ce.Layer, op.Layer, StringComparison.OrdinalIgnoreCase)) continue;
                string h = ce.Handle.ToString();
                if (!entities.ContainsKey(h)) entities[h] = ReadEntitySnapshot(tr, ce);
            }
        }
    }

    private static void ExecuteCadX1Op(
        Database db,
        Transaction tr,
        BlockTable bt,
        BlockTableRecord ms,
        AutoCadEditOpDto op,
        string layer,
        List<string> created,
        List<string> modified,
        List<string> erased)
    {
        switch (op.Op)
        {
            case "create_point_or_divide":
                ExecCreatePointOrDivide(db, tr, bt, ms, op, layer, created);
                break;
            case "create_ellipse":
                ExecCreateEllipse(tr, ms, op, layer, created);
                break;
            case "create_spline":
                ExecCreateSpline(tr, ms, op, layer, created);
                break;
            case "create_ray_or_xline":
                ExecCreateRayOrXline(tr, ms, op, layer, created);
                break;
            case "create_donut_or_solid2d":
                ExecCreateDonutOrSolid2d(tr, ms, op, layer, created);
                break;
            case "create_region_2d":
                ExecCreateRegion2d(db, tr, ms, op, layer, created, erased);
                break;
            case "trim_curves":
                ExecTrimCurves(db, tr, ms, op, created, modified, erased);
                break;
            case "extend_curves":
                ExecExtendCurves(db, tr, op, modified);
                break;
            case "fillet_curves":
                ExecFilletCurves(db, tr, ms, op, created, modified);
                break;
            case "chamfer_curves":
                ExecChamferCurves(db, tr, ms, op, created, modified);
                break;
            case "join_curves":
                ExecJoinCurves(db, tr, ms, op, created, erased);
                break;
            case "break_or_split_curve":
                ExecBreakOrSplitCurve(db, tr, ms, op, created, erased);
                break;
            case "explode_entities":
                ExecExplodeEntities(db, tr, ms, op, created, erased);
                break;
            case "polyline_edit_vertices":
                ExecPolylineEditVertices(db, tr, op, modified);
                break;
            case "array_entities":
                ExecArrayEntities(db, tr, ms, op, created);
                break;
            case "overkill_and_snap_endpoints":
                ExecOverkillAndSnap(db, tr, ms, op, created, modified, erased);
                break;
            default:
                throw new HostExecutionException("ERR_UNSUPPORTED_EDIT_OP", $"Unsupported edit operation '{op.Op}'.");
        }
    }

    private static void ExecCreatePointOrDivide(Database db, Transaction tr, BlockTable bt, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var placements = new List<(double X, double Y, double Z, double TangDeg)>();
        if (op.Points is { Count: > 0 })
        {
            foreach (var p in op.Points) placements.Add((p[0], p[1], p.Length > 2 ? p[2] : 0.0, 0.0));
        }
        else
        {
            var ent = (Entity)tr.GetObject(ResolveEntityId(db, op.AlongCurveHandle!), OpenMode.ForRead);
            if (!AutoCadInspectorH3.TryEntityToCurve2d(ent, out _, out var curve) || curve is null)
                throw new HostExecutionException("ERR_UNSUPPORTED_CURVE", $"Entity '{op.AlongCurveHandle}' cannot be divided.");
            double elev = ent is Polyline pl ? pl.Elevation : 0.0;
            foreach (var (pt, td) in CadGeometry2dSolver.ComputeDivideOrMeasurePoints(curve, op.EqualSegments, op.Spacing))
            {
                placements.Add((pt.X, pt.Y, elev, td));
            }
        }

        if (!string.IsNullOrWhiteSpace(op.BlockName))
        {
            if (!bt.Has(op.BlockName!)) throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{op.BlockName}' not found.");
            ObjectId btrId = bt[op.BlockName!];
            bool align = op.AlignBlockToTangent ?? false;
            foreach (var (x, y, z, td) in placements)
            {
                var bref = new BlockReference(new Point3d(x, y, z), btrId)
                {
                    Layer = layer,
                    Rotation = align ? td * (Math.PI / 180.0) : 0.0
                };
                if (op.ColorIndex.HasValue) bref.ColorIndex = op.ColorIndex.Value;
                ms.AppendEntity(bref);
                tr.AddNewlyCreatedDBObject(bref, true);
                created.Add(bref.Handle.ToString());
            }
        }
        else
        {
            foreach (var (x, y, z, _) in placements)
            {
                var pt = new DBPoint(new Point3d(x, y, z)) { Layer = layer };
                if (op.ColorIndex.HasValue) pt.ColorIndex = op.ColorIndex.Value;
                ms.AppendEntity(pt);
                tr.AddNewlyCreatedDBObject(pt, true);
                created.Add(pt.Handle.ToString());
            }
        }
    }

    private static void ExecCreateEllipse(Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var el = new Ellipse();
        el.Set(
            ToPoint3d(op.Center),
            Vector3d.ZAxis,
            new Vector3d(op.MajorAxis![0], op.MajorAxis[1], op.MajorAxis.Length > 2 ? op.MajorAxis[2] : 0.0),
            op.RadiusRatio!.Value,
            op.StartAngleRad ?? 0.0,
            op.EndAngleRad ?? (2.0 * Math.PI));
        el.Layer = layer;
        if (op.ColorIndex.HasValue) el.ColorIndex = op.ColorIndex.Value;
        ms.AppendEntity(el);
        tr.AddNewlyCreatedDBObject(el, true);
        created.Add(el.Handle.ToString());
    }

    private static void ExecCreateSpline(Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        int deg = op.Degree ?? 3;
        Spline sp;
        if (op.FitPoints is { Count: >= 2 })
        {
            var fitPts = new Point3dCollection();
            foreach (var p in op.FitPoints) fitPts.Add(ToPoint3d(p));
            Vector3d sTan = op.StartTangent is not null
                ? new Vector3d(op.StartTangent[0], op.StartTangent[1], op.StartTangent.Length > 2 ? op.StartTangent[2] : 0.0)
                : new Vector3d(0.0, 0.0, 0.0);
            Vector3d eTan = op.EndTangent is not null
                ? new Vector3d(op.EndTangent[0], op.EndTangent[1], op.EndTangent.Length > 2 ? op.EndTangent[2] : 0.0)
                : new Vector3d(0.0, 0.0, 0.0);
            sp = new Spline(fitPts, sTan, eTan, deg, 0.0);
        }
        else
        {
            var ctrlPts = new Point3dCollection();
            foreach (var p in op.ControlPoints!) ctrlPts.Add(ToPoint3d(p));
            int effDeg = Math.Max(1, Math.Min(deg, ctrlPts.Count - 1));
            var knots = new DoubleCollection();
            if (op.Knots is { Count: > 0 })
            {
                foreach (double k in op.Knots) knots.Add(k);
            }
            else
            {
                int total = ctrlPts.Count + effDeg + 1;
                int interior = Math.Max(0, total - 2 * (effDeg + 1));
                for (int i = 0; i <= effDeg; i++) knots.Add(0.0);
                for (int i = 1; i <= interior; i++) knots.Add((double)i / (interior + 1));
                for (int i = 0; i <= effDeg; i++) knots.Add(1.0);
            }
            var weights = new DoubleCollection();
            sp = new Spline(effDeg, false, op.IsClosed ?? false, false, ctrlPts, knots, weights, 0.0, 0.0);
        }
        sp.Layer = layer;
        if (op.ColorIndex.HasValue) sp.ColorIndex = op.ColorIndex.Value;
        ms.AppendEntity(sp);
        tr.AddNewlyCreatedDBObject(sp, true);
        created.Add(sp.Handle.ToString());
    }

    private static void ExecCreateRayOrXline(Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        Vector3d uDir;
        if (op.DirectionVector is { Length: >= 2 })
        {
            double dz = op.DirectionVector.Length > 2 ? op.DirectionVector[2] : 0.0;
            uDir = new Vector3d(op.DirectionVector[0], op.DirectionVector[1], dz).GetNormal();
        }
        else
        {
            double rad = (op.AngleDeg ?? 0.0) * (Math.PI / 180.0);
            uDir = new Vector3d(Math.Cos(rad), Math.Sin(rad), 0.0);
        }
        Entity ent = string.Equals(op.SubKind, "ray", StringComparison.OrdinalIgnoreCase)
            ? new Ray { BasePoint = ToPoint3d(op.BasePoint), UnitDir = uDir, Layer = layer }
            : new Xline { BasePoint = ToPoint3d(op.BasePoint), UnitDir = uDir, Layer = layer };
        if (op.ColorIndex.HasValue) ent.ColorIndex = op.ColorIndex.Value;
        ms.AppendEntity(ent);
        tr.AddNewlyCreatedDBObject(ent, true);
        created.Add(ent.Handle.ToString());
    }

    private static void ExecCreateDonutOrSolid2d(Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        if (op.SubKind == "donut")
        {
            double[] c = op.Center!;
            double inner = op.InnerDiameter ?? 0.0, outer = op.OuterDiameter!.Value;
            double rMid = 0.25 * (inner + outer);
            double width = 0.5 * (outer - inner);
            var pl = new Polyline(2)
            {
                Layer = layer,
                Closed = true,
                Elevation = c.Length > 2 ? c[2] : 0.0,
                ConstantWidth = width
            };
            pl.AddVertexAt(0, new Point2d(c[0] - rMid, c[1]), 1.0, width, width);
            pl.AddVertexAt(1, new Point2d(c[0] + rMid, c[1]), 1.0, width, width);
            pl.ConstantWidth = width;
            if (op.ColorIndex.HasValue) pl.ColorIndex = op.ColorIndex.Value;
            ms.AppendEntity(pl);
            tr.AddNewlyCreatedDBObject(pl, true);
            created.Add(pl.Handle.ToString());
        }
        else
        {
            var cs = op.Corners!;
            Point3d p0 = ToPoint3d(cs[0]), p1 = ToPoint3d(cs[1]), p2 = ToPoint3d(cs[2]);
            Solid sol = cs.Count == 3
                ? new Solid(p0, p1, p2, p2)
                : new Solid(p0, p1, ToPoint3d(cs[3]), p2);
            sol.Layer = layer;
            if (op.ColorIndex.HasValue) sol.ColorIndex = op.ColorIndex.Value;
            ms.AppendEntity(sol);
            tr.AddNewlyCreatedDBObject(sol, true);
            created.Add(sol.Handle.ToString());
        }
    }

    private static void ExecCreateRegion2d(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created, List<string> erased)
    {
        var outerCurves = new DBObjectCollection();
        var srcEntities = new List<Entity>();
        foreach (var h in op.OuterCurveHandles!)
        {
            var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), op.KeepSourceCurves == false ? OpenMode.ForWrite : OpenMode.ForRead);
            outerCurves.Add(ent);
            srcEntities.Add(ent);
        }
        using DBObjectCollection outerRegions = Region.CreateFromCurves(outerCurves);
        if (outerRegions.Count == 0 || outerRegions[0] is not Region mainRegion)
        {
            throw new HostExecutionException("REGION_CREATE_FAILED", "Region.CreateFromCurves did not produce a closed 2D region from outer curves.");
        }
        for (int i = 1; i < outerRegions.Count; i++)
        {
            if (outerRegions[i] is Region extra)
            {
                mainRegion.BooleanOperation(BooleanOperationType.BoolUnite, extra);
                extra.Dispose();
            }
        }
        if (op.InnerHoleCurveHandles is { Count: > 0 })
        {
            var holeCurves = new DBObjectCollection();
            foreach (var hh in op.InnerHoleCurveHandles)
            {
                var hent = (Entity)tr.GetObject(ResolveEntityId(db, hh), op.KeepSourceCurves == false ? OpenMode.ForWrite : OpenMode.ForRead);
                holeCurves.Add(hent);
                srcEntities.Add(hent);
            }
            using DBObjectCollection holeRegions = Region.CreateFromCurves(holeCurves);
            foreach (DBObject hObj in holeRegions)
            {
                if (hObj is Region hReg)
                {
                    mainRegion.BooleanOperation(BooleanOperationType.BoolSubtract, hReg);
                    hReg.Dispose();
                }
            }
        }
        mainRegion.Layer = layer;
        if (op.ColorIndex.HasValue) mainRegion.ColorIndex = op.ColorIndex.Value;
        ms.AppendEntity(mainRegion);
        tr.AddNewlyCreatedDBObject(mainRegion, true);
        created.Add(mainRegion.Handle.ToString());

        if (op.KeepSourceCurves == false)
        {
            foreach (var se in srcEntities)
            {
                se.Erase();
                erased.Add(se.Handle.ToString());
            }
        }
    }

    private static CoreCurve2d EntityToCurveOrThrow(Entity ent, string handle)
    {
        if (!AutoCadInspectorH3.TryEntityToCurve2d(ent, out _, out var curve) || curve is null)
            throw new HostExecutionException("ERR_UNSUPPORTED_CURVE", $"Entity '{handle}' ({ent.GetType().Name}) is not a supported 2D curve.");
        return curve;
    }

    private static Entity CreateDbEntityFromCurve2d(CoreCurve2d curve, string layer, int colorIndex, double elev = 0.0)
    {
        Entity ent = curve switch
        {
            CoreCurve2d.Line l => new Line(new Point3d(l.Start.X, l.Start.Y, elev), new Point3d(l.End.X, l.End.Y, elev)),
            CoreCurve2d.Arc a => new Arc(new Point3d(a.Center.X, a.Center.Y, elev), Vector3d.ZAxis, a.Radius, a.StartAngleRad, a.EndAngleRad),
            CoreCurve2d.LwPolyline p => BuildPolylineEntity(p.Vertices, p.Closed, elev),
            _ => throw new HostExecutionException("ERR_UNSUPPORTED_CURVE", "Unsupported curve output.")
        };
        ent.Layer = layer;
        ent.ColorIndex = colorIndex;
        return ent;
    }

    private static Polyline BuildPolylineEntity(List<CoreVertex2d> verts, bool closed, double elev)
    {
        var pl = new Polyline(verts.Count) { Closed = closed, Elevation = elev };
        for (int i = 0; i < verts.Count; i++) pl.AddVertexAt(i, new Point2d(verts[i].X, verts[i].Y), verts[i].Bulge, 0.0, 0.0);
        return pl;
    }

    private static bool TryApplyCurve2dInPlace(Entity ent, CoreCurve2d curve)
    {
        switch (ent, curve)
        {
            case (Line l, CoreCurve2d.Line cl):
                l.StartPoint = new Point3d(cl.Start.X, cl.Start.Y, l.StartPoint.Z);
                l.EndPoint = new Point3d(cl.End.X, cl.End.Y, l.EndPoint.Z);
                return true;
            case (Arc a, CoreCurve2d.Arc ca):
                a.Center = new Point3d(ca.Center.X, ca.Center.Y, a.Center.Z);
                a.Radius = ca.Radius;
                a.StartAngle = ca.StartAngleRad;
                a.EndAngle = ca.EndAngleRad;
                return true;
            case (Polyline pl, CoreCurve2d.LwPolyline cp):
                while (pl.NumberOfVertices > 0) pl.RemoveVertexAt(pl.NumberOfVertices - 1);
                for (int i = 0; i < cp.Vertices.Count; i++)
                    pl.AddVertexAt(i, new Point2d(cp.Vertices[i].X, cp.Vertices[i].Y), cp.Vertices[i].Bulge, 0.0, 0.0);
                pl.Closed = cp.Closed;
                return true;
            default:
                return false;
        }
    }

    private static void ExecTrimCurves(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> created, List<string> modified, List<string> erased)
    {
        var cutters = op.CuttingEdgeHandles!.Select(ch => EntityToCurveOrThrow((Entity)tr.GetObject(ResolveEntityId(db, ch), OpenMode.ForRead), ch)).ToList();
        var pick = new Pt2(op.PickPoint![0], op.PickPoint[1]);
        foreach (string h in op.Handles!)
        {
            var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
            var curve = EntityToCurveOrThrow(ent, h);
            double elev = ent is Polyline pl ? pl.Elevation : 0.0;
            var res = CadGeometry2dSolver.TrimCurve(curve, cutters, pick);
            switch (res)
            {
                case TrimResult.Modified mod:
                    if (TryApplyCurve2dInPlace(ent, mod.Curve))
                    {
                        modified.Add(ent.Handle.ToString());
                    }
                    else
                    {
                        var ne = CreateDbEntityFromCurve2d(mod.Curve, ent.Layer, ent.ColorIndex, elev);
                        ms.AppendEntity(ne); tr.AddNewlyCreatedDBObject(ne, true);
                        created.Add(ne.Handle.ToString());
                        ent.Erase(); erased.Add(ent.Handle.ToString());
                    }
                    break;
                case TrimResult.Split sp:
                    foreach (var part in sp.Parts)
                    {
                        var ne = CreateDbEntityFromCurve2d(part, ent.Layer, ent.ColorIndex, elev);
                        ms.AppendEntity(ne); tr.AddNewlyCreatedDBObject(ne, true);
                        created.Add(ne.Handle.ToString());
                    }
                    ent.Erase(); erased.Add(ent.Handle.ToString());
                    break;
                case TrimResult.Erased:
                    ent.Erase(); erased.Add(ent.Handle.ToString());
                    break;
            }
        }
    }

    private static void ExecExtendCurves(Database db, Transaction tr, AutoCadEditOpDto op, List<string> modified)
    {
        var bounds = op.BoundaryEdgeHandles!.Select(bh => EntityToCurveOrThrow((Entity)tr.GetObject(ResolveEntityId(db, bh), OpenMode.ForRead), bh)).ToList();
        Pt2? pick = op.PickPoint is { Length: >= 2 } ? new Pt2(op.PickPoint[0], op.PickPoint[1]) : null;
        foreach (string h in op.Handles!)
        {
            var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
            var ext = CadGeometry2dSolver.ExtendCurve(EntityToCurveOrThrow(ent, h), bounds, op.EndSelector ?? "nearest_to_pick", pick);
            if (!TryApplyCurve2dInPlace(ent, ext)) throw new HostExecutionException("ERR_UNSUPPORTED_CURVE", $"Extend unsupported on '{h}'.");
            modified.Add(ent.Handle.ToString());
        }
    }

    private static void ExecFilletCurves(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> created, List<string> modified)
    {
        if (op.Handles!.Count == 1 && string.IsNullOrWhiteSpace(op.SecondHandle))
        {
            var ent = (Entity)tr.GetObject(ResolveEntityId(db, op.Handles[0]), OpenMode.ForWrite);
            if (ent is not Polyline pl) throw new HostExecutionException("ERR_UNSUPPORTED_CURVE", "Single-handle fillet requires LWPOLYLINE.");
            var verts = ((CoreCurve2d.LwPolyline)EntityToCurveOrThrow(pl, op.Handles[0])).Vertices;
            var nv = CadGeometry2dSolver.FilletPolyline(verts, pl.Closed, op.Radius!.Value);
            TryApplyCurve2dInPlace(pl, new CoreCurve2d.LwPolyline(nv, pl.Closed));
            modified.Add(pl.Handle.ToString());
            return;
        }
        string h1 = op.Handles[0], h2 = op.Handles.Count >= 2 ? op.Handles[1] : op.SecondHandle!;
        var e1 = (Entity)tr.GetObject(ResolveEntityId(db, h1), OpenMode.ForWrite);
        var e2 = (Entity)tr.GetObject(ResolveEntityId(db, h2), OpenMode.ForWrite);
        if (e1 is not Line l1 || e2 is not Line l2) throw new HostExecutionException("ERR_UNSUPPORTED_CURVE", "Line fillet requires two LINEs.");
        Pt2? p1 = op.FirstPickPoint is { Length: >= 2 } ? new Pt2(op.FirstPickPoint[0], op.FirstPickPoint[1]) : null;
        Pt2? p2 = op.SecondPickPoint is { Length: >= 2 } ? new Pt2(op.SecondPickPoint[0], op.SecondPickPoint[1]) : null;
        var res = CadGeometry2dSolver.FilletLines(new Pt2(l1.StartPoint.X, l1.StartPoint.Y), new Pt2(l1.EndPoint.X, l1.EndPoint.Y),
            new Pt2(l2.StartPoint.X, l2.StartPoint.Y), new Pt2(l2.EndPoint.X, l2.EndPoint.Y), op.Radius!.Value, op.TrimInputs ?? true, p1, p2);
        if (res.FirstTrimmed.HasValue)
        {
            l1.StartPoint = new Point3d(res.FirstTrimmed.Value.Start.X, res.FirstTrimmed.Value.Start.Y, l1.StartPoint.Z);
            l1.EndPoint = new Point3d(res.FirstTrimmed.Value.End.X, res.FirstTrimmed.Value.End.Y, l1.EndPoint.Z);
            modified.Add(l1.Handle.ToString());
        }
        if (res.SecondTrimmed.HasValue)
        {
            l2.StartPoint = new Point3d(res.SecondTrimmed.Value.Start.X, res.SecondTrimmed.Value.Start.Y, l2.StartPoint.Z);
            l2.EndPoint = new Point3d(res.SecondTrimmed.Value.End.X, res.SecondTrimmed.Value.End.Y, l2.EndPoint.Z);
            modified.Add(l2.Handle.ToString());
        }
        if (res.FilletArc is not null)
        {
            var arc = CreateDbEntityFromCurve2d(res.FilletArc, l1.Layer, l1.ColorIndex, l1.StartPoint.Z);
            ms.AppendEntity(arc); tr.AddNewlyCreatedDBObject(arc, true);
            created.Add(arc.Handle.ToString());
        }
    }

    private static void ExecChamferCurves(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> created, List<string> modified)
    {
        string h1 = op.Handles![0], h2 = op.Handles.Count >= 2 ? op.Handles[1] : op.SecondHandle!;
        var e1 = (Entity)tr.GetObject(ResolveEntityId(db, h1), OpenMode.ForWrite);
        var e2 = (Entity)tr.GetObject(ResolveEntityId(db, h2), OpenMode.ForWrite);
        if (e1 is not Line l1 || e2 is not Line l2) throw new HostExecutionException("ERR_UNSUPPORTED_CURVE", "Chamfer requires two LINEs.");
        Pt2? p1 = op.FirstPickPoint is { Length: >= 2 } ? new Pt2(op.FirstPickPoint[0], op.FirstPickPoint[1]) : null;
        Pt2? p2 = op.SecondPickPoint is { Length: >= 2 } ? new Pt2(op.SecondPickPoint[0], op.SecondPickPoint[1]) : null;
        var res = CadGeometry2dSolver.ChamferLines(new Pt2(l1.StartPoint.X, l1.StartPoint.Y), new Pt2(l1.EndPoint.X, l1.EndPoint.Y),
            new Pt2(l2.StartPoint.X, l2.StartPoint.Y), new Pt2(l2.EndPoint.X, l2.EndPoint.Y), op.Distance1!.Value, op.Distance2!.Value, op.TrimInputs ?? true, p1, p2);
        if (res.FirstTrimmed.HasValue)
        {
            l1.StartPoint = new Point3d(res.FirstTrimmed.Value.Start.X, res.FirstTrimmed.Value.Start.Y, l1.StartPoint.Z);
            l1.EndPoint = new Point3d(res.FirstTrimmed.Value.End.X, res.FirstTrimmed.Value.End.Y, l1.EndPoint.Z);
            modified.Add(l1.Handle.ToString());
        }
        if (res.SecondTrimmed.HasValue)
        {
            l2.StartPoint = new Point3d(res.SecondTrimmed.Value.Start.X, res.SecondTrimmed.Value.Start.Y, l2.StartPoint.Z);
            l2.EndPoint = new Point3d(res.SecondTrimmed.Value.End.X, res.SecondTrimmed.Value.End.Y, l2.EndPoint.Z);
            modified.Add(l2.Handle.ToString());
        }
        var cl = CreateDbEntityFromCurve2d(new CoreCurve2d.Line(res.ChamferLine.Start, res.ChamferLine.End), l1.Layer, l1.ColorIndex, l1.StartPoint.Z);
        ms.AppendEntity(cl); tr.AddNewlyCreatedDBObject(cl, true);
        created.Add(cl.Handle.ToString());
    }

    private static void ExecJoinCurves(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> created, List<string> erased)
    {
        var curves = new List<CoreCurve2d>();
        var ents = new List<Entity>();
        foreach (string h in op.Handles!)
        {
            var e = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
            curves.Add(EntityToCurveOrThrow(e, h));
            ents.Add(e);
        }
        var (verts, closed) = CadGeometry2dSolver.JoinCurvesToPolyline(curves, op.FuzzTolerance ?? 1e-4);
        string layer = !string.IsNullOrWhiteSpace(op.TargetLayer) ? op.TargetLayer! : ents[0].Layer;
        double elev = ents[0] is Polyline p0 ? p0.Elevation : 0.0;
        var ne = CreateDbEntityFromCurve2d(new CoreCurve2d.LwPolyline(verts, closed), layer, ents[0].ColorIndex, elev);
        ms.AppendEntity(ne); tr.AddNewlyCreatedDBObject(ne, true);
        created.Add(ne.Handle.ToString());
        foreach (var e in ents) { e.Erase(); erased.Add(e.Handle.ToString()); }
    }

    private static void ExecBreakOrSplitCurve(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> created, List<string> erased)
    {
        var p1 = new Pt2(op.Point1![0], op.Point1[1]);
        Pt2? p2 = op.Point2 is { Length: >= 2 } ? new Pt2(op.Point2[0], op.Point2[1]) : null;
        foreach (string h in op.Handles!)
        {
            var e = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
            double elev = e is Polyline p0 ? p0.Elevation : 0.0;
            foreach (var piece in CadGeometry2dSolver.BreakCurve(EntityToCurveOrThrow(e, h), p1, p2))
            {
                var ne = CreateDbEntityFromCurve2d(piece, e.Layer, e.ColorIndex, elev);
                ms.AppendEntity(ne); tr.AddNewlyCreatedDBObject(ne, true);
                created.Add(ne.Handle.ToString());
            }
            e.Erase(); erased.Add(e.Handle.ToString());
        }
    }

    private static void ExecExplodeEntities(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> created, List<string> erased)
    {
        bool convAttr = op.ConvertAttributesToText ?? false;
        bool eraseSrc = op.EraseSource ?? true;
        foreach (string h in op.Handles!)
        {
            var e = (Entity)tr.GetObject(ResolveEntityId(db, h), eraseSrc ? OpenMode.ForWrite : OpenMode.ForRead);
            if (e is Polyline pl)
            {
                var c = (CoreCurve2d.LwPolyline)EntityToCurveOrThrow(pl, h);
                foreach (var seg in CadGeometry2dSolver.PolylineToAtomicCurves(c.Vertices, c.Closed))
                {
                    var ne = CreateDbEntityFromCurve2d(seg, pl.Layer, pl.ColorIndex, pl.Elevation);
                    ms.AppendEntity(ne); tr.AddNewlyCreatedDBObject(ne, true);
                    created.Add(ne.Handle.ToString());
                }
            }
            else if (e is Solid sol)
            {
                var c0 = sol.GetPointAt(0); var c1 = sol.GetPointAt(1); var c2r = sol.GetPointAt(2); var c3r = sol.GetPointAt(3);
                Point3d[] pts = c2r.DistanceTo(c3r) <= 1e-9 ? [c0, c1, c2r] : [c0, c1, c3r, c2r];
                for (int i = 0; i < pts.Length; i++)
                {
                    var ln = new Line(pts[i], pts[(i + 1) % pts.Length]) { Layer = sol.Layer, ColorIndex = sol.ColorIndex };
                    ms.AppendEntity(ln); tr.AddNewlyCreatedDBObject(ln, true);
                    created.Add(ln.Handle.ToString());
                }
            }
            else if (e is BlockReference bref)
            {
                using DBObjectCollection parts = new();
                bref.Explode(parts);
                foreach (DBObject obj in parts)
                {
                    if (obj is AttributeDefinition) { obj.Dispose(); continue; }
                    if (obj is Entity ce)
                    {
                        if (string.Equals(ce.Layer, "0", StringComparison.OrdinalIgnoreCase)) ce.Layer = bref.Layer;
                        ms.AppendEntity(ce); tr.AddNewlyCreatedDBObject(ce, true);
                        created.Add(ce.Handle.ToString());
                    }
                    else obj.Dispose();
                }
                if (convAttr)
                {
                    foreach (ObjectId attId in bref.AttributeCollection)
                    {
                        if (tr.GetObject(attId, OpenMode.ForRead) is AttributeReference ar)
                        {
                            var txt = new DBText
                            {
                                Position = ar.Position,
                                TextString = ar.TextString ?? string.Empty,
                                Height = ar.Height,
                                Rotation = ar.Rotation,
                                Layer = bref.Layer,
                                ColorIndex = bref.ColorIndex
                            };
                            ms.AppendEntity(txt); tr.AddNewlyCreatedDBObject(txt, true);
                            created.Add(txt.Handle.ToString());
                        }
                    }
                }
            }
            else
            {
                throw new HostExecutionException("ERR_UNSUPPORTED_EXPLODE", $"Explode unsupported on '{h}' ({e.GetType().Name}).");
            }
            if (eraseSrc) { e.Erase(); erased.Add(e.Handle.ToString()); }
        }
    }

    private static void ExecPolylineEditVertices(Database db, Transaction tr, AutoCadEditOpDto op, List<string> modified)
    {
        foreach (string h in op.Handles!)
        {
            var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
            if (ent is not Polyline pl) throw new HostExecutionException("ERR_UNSUPPORTED_CURVE", $"Entity '{h}' is not an LWPOLYLINE.");
            switch (op.SubAction)
            {
                case "replace_vertices":
                    while (pl.NumberOfVertices > 0) pl.RemoveVertexAt(pl.NumberOfVertices - 1);
                    for (int i = 0; i < op.Vertices!.Count; i++)
                        pl.AddVertexAt(i, new Point2d(op.Vertices[i].X, op.Vertices[i].Y), op.Vertices[i].Bulge ?? 0.0, 0.0, 0.0);
                    break;
                case "insert_vertex":
                    int insIdx = Math.Clamp(op.VertexIndex ?? pl.NumberOfVertices, 0, pl.NumberOfVertices);
                    pl.AddVertexAt(insIdx, new Point2d(op.Point1![0], op.Point1[1]), op.Bulge ?? 0.0, 0.0, 0.0);
                    break;
                case "remove_vertex":
                    pl.RemoveVertexAt(op.VertexIndex!.Value);
                    break;
                case "move_vertex":
                    pl.SetPointAt(op.VertexIndex!.Value, new Point2d(op.Point1![0], op.Point1[1]));
                    if (op.Bulge.HasValue) pl.SetBulgeAt(op.VertexIndex.Value, op.Bulge.Value);
                    break;
                case "set_closed":
                    pl.Closed = op.IsClosed!.Value;
                    break;
                case "reverse":
                {
                    var cur = ((CoreCurve2d.LwPolyline)EntityToCurveOrThrow(pl, h)).Vertices;
                    TryApplyCurve2dInPlace(pl, new CoreCurve2d.LwPolyline(CadGeometry2dSolver.ReversePolylineVertices(cur), pl.Closed));
                    break;
                }
                case "simplify":
                {
                    var cur = ((CoreCurve2d.LwPolyline)EntityToCurveOrThrow(pl, h)).Vertices;
                    var simp = CadGeometry2dSolver.SimplifyPolylineRdp(cur, pl.Closed, op.SimplifyTolerance ?? 0.001);
                    TryApplyCurve2dInPlace(pl, new CoreCurve2d.LwPolyline(simp, pl.Closed));
                    break;
                }
                case "set_constant_width":
                    pl.ConstantWidth = op.ConstantWidth!.Value;
                    break;
            }
            modified.Add(pl.Handle.ToString());
        }
    }

    private static void ExecArrayEntities(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> created)
    {
        var sources = op.Handles!.Select(h => (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForRead)).ToList();
        if (op.ArrayKind == "rectangular")
        {
            foreach (var (dx, dy) in CadGeometry2dSolver.ComputeRectangularArrayOffsets(op.Rows ?? 1, op.Columns ?? 1, op.RowSpacing ?? 0.0, op.ColumnSpacing ?? 0.0, op.GridAngleDeg ?? 0.0))
            {
                var mat = Matrix3d.Displacement(new Vector3d(dx, dy, 0.0));
                foreach (var src in sources)
                {
                    if (src.Clone() is Entity cl) { cl.TransformBy(mat); ms.AppendEntity(cl); tr.AddNewlyCreatedDBObject(cl, true); created.Add(cl.Handle.ToString()); }
                }
            }
        }
        else
        {
            Point3d bp = ToPoint3d(op.Center);
            bool rotItems = op.RotateItems ?? true;
            foreach (var (orbitDeg, itemRotDeg) in CadGeometry2dSolver.ComputePolarArrayAngles(op.ItemCount ?? 2, op.FillAngleDeg ?? 360.0, rotItems))
            {
                foreach (var src in sources)
                {
                    if (src.Clone() is not Entity cl) continue;
                    if (rotItems)
                    {
                        cl.TransformBy(Matrix3d.Rotation(itemRotDeg * (Math.PI / 180.0), Vector3d.ZAxis, bp));
                    }
                    else
                    {
                        var snap = ReadEntitySnapshot(tr, src);
                        double ax = snap.Start?[0] ?? snap.Center?[0] ?? snap.InsertionPoint?[0] ?? snap.Vertices?[0].X ?? bp.X;
                        double ay = snap.Start?[1] ?? snap.Center?[1] ?? snap.InsertionPoint?[1] ?? snap.Vertices?[0].Y ?? bp.Y;
                        if (snap.EntityType == "LINE" && snap.Start is not null && snap.End is not null) { ax = 0.5 * (snap.Start[0] + snap.End[0]); ay = 0.5 * (snap.Start[1] + snap.End[1]); }
                        else if (snap.EntityType == "LWPOLYLINE" && snap.Vertices is { Count: > 0 }) { ax = snap.Vertices.Average(v => v.X); ay = snap.Vertices.Average(v => v.Y); }
                        double rad = orbitDeg * (Math.PI / 180.0);
                        double rx = ax - bp.X, ry = ay - bp.Y;
                        double nx = bp.X + rx * Math.Cos(rad) - ry * Math.Sin(rad);
                        double ny = bp.Y + rx * Math.Sin(rad) + ry * Math.Cos(rad);
                        cl.TransformBy(Matrix3d.Displacement(new Vector3d(nx - ax, ny - ay, 0.0)));
                    }
                    ms.AppendEntity(cl); tr.AddNewlyCreatedDBObject(cl, true); created.Add(cl.Handle.ToString());
                }
            }
        }
    }

    private static void ExecOverkillAndSnap(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> created, List<string> modified, List<string> erased)
    {
        double dupTol = op.Tolerance ?? 1e-4;
        bool mergeCol = op.MergeCollinearOverlaps ?? true;
        bool snapGaps = op.SnapMicroGaps ?? true;
        double maxGap = op.MaxSnapGap ?? 0.01;
        var candSet = op.Handles is not null ? new HashSet<string>(op.Handles, StringComparer.OrdinalIgnoreCase) : null;

        List<AuditEntityInput> CollectInputs()
        {
            var list = new List<AuditEntityInput>();
            foreach (ObjectId oid in ms)
            {
                if (oid.IsNull || oid.IsErased || tr.GetObject(oid, OpenMode.ForRead) is not Entity ent) continue;
                string h = ent.Handle.ToString();
                if (candSet is not null && !candSet.Contains(h) && !created.Contains(h)) continue;
                if (candSet is null && !string.IsNullOrWhiteSpace(op.Layer) && !string.Equals(ent.Layer, op.Layer, StringComparison.OrdinalIgnoreCase)) continue;
                AutoCadInspectorH3.TryEntityToCurve2d(ent, out var tn, out var cv);
                list.Add(new AuditEntityInput { Handle = h, Layer = ent.Layer, EntityType = tn, Curve = cv });
            }
            return list;
        }

        var rep = CadGeometry2dSolver.AuditTopology(CollectInputs(), dupTol, 0.0, maxGap, 0.0, false, int.MaxValue);
        var erasedHere = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var dh in rep.DuplicateEraseHandles)
        {
            var e = (Entity)tr.GetObject(ResolveEntityId(db, dh), OpenMode.ForWrite);
            e.Erase(); erased.Add(dh); erasedHere.Add(dh);
        }
        if (mergeCol)
        {
            foreach (var plan in rep.CollinearMergePlans)
            {
                if (plan.EraseHandles.Any(erasedHere.Contains)) continue;
                var firstEnt = (Entity)tr.GetObject(ResolveEntityId(db, plan.EraseHandles[0]), OpenMode.ForRead);
                string ly = firstEnt.Layer; int ci = firstEnt.ColorIndex;
                foreach (var eh in plan.EraseHandles)
                {
                    var e = (Entity)tr.GetObject(ResolveEntityId(db, eh), OpenMode.ForWrite);
                    e.Erase(); erased.Add(eh); erasedHere.Add(eh);
                }
                var merged = CreateDbEntityFromCurve2d(new CoreCurve2d.Line(plan.ReplacementStart, plan.ReplacementEnd), ly, ci);
                ms.AppendEntity(merged); tr.AddNewlyCreatedDBObject(merged, true);
                created.Add(merged.Handle.ToString());
            }
        }
        if (snapGaps)
        {
            var endpoints = new List<(string Handle, int Slot, Pt2 Pt)>();
            foreach (var ae in CollectInputs())
            {
                if (ae.Curve is CoreCurve2d.Line l) { endpoints.Add((ae.Handle, 0, l.Start)); endpoints.Add((ae.Handle, 1, l.End)); }
                else if (ae.Curve is CoreCurve2d.LwPolyline p && !p.Closed && p.Vertices.Count >= 2)
                {
                    endpoints.Add((ae.Handle, 2, new Pt2(p.Vertices[0].X, p.Vertices[0].Y)));
                    endpoints.Add((ae.Handle, 3, new Pt2(p.Vertices[^1].X, p.Vertices[^1].Y)));
                }
            }
            bool[] vis = new bool[endpoints.Count];
            var snapped = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            for (int i = 0; i < endpoints.Count; i++)
            {
                if (vis[i]) continue;
                vis[i] = true;
                var st = new Stack<int>(); st.Push(i);
                var cluster = new List<int> { i };
                while (st.Count > 0)
                {
                    int u = st.Pop();
                    for (int v = 0; v < endpoints.Count; v++)
                    {
                        if (!vis[v] && endpoints[u].Pt.Dist(endpoints[v].Pt) <= maxGap) { vis[v] = true; st.Push(v); cluster.Add(v); }
                    }
                }
                if (cluster.Count < 2) continue;
                double maxD = 0.0;
                foreach (int a in cluster) foreach (int b in cluster) maxD = Math.Max(maxD, endpoints[a].Pt.Dist(endpoints[b].Pt));
                if (maxD <= 1e-9) continue;
                double cx = cluster.Average(idx => endpoints[idx].Pt.X);
                double cy = cluster.Average(idx => endpoints[idx].Pt.Y);
                foreach (int idx in cluster)
                {
                    var (eh, slot, _) = endpoints[idx];
                    var ent = (Entity)tr.GetObject(ResolveEntityId(db, eh), OpenMode.ForWrite);
                    if (ent is Line ln && slot == 0) ln.StartPoint = new Point3d(cx, cy, ln.StartPoint.Z);
                    else if (ent is Line ln2 && slot == 1) ln2.EndPoint = new Point3d(cx, cy, ln2.EndPoint.Z);
                    else if (ent is Polyline pl && slot == 2) pl.SetPointAt(0, new Point2d(cx, cy));
                    else if (ent is Polyline pl2 && slot == 3) pl2.SetPointAt(pl2.NumberOfVertices - 1, new Point2d(cx, cy));
                    snapped.Add(eh);
                }
            }
            foreach (var h in snapped) if (!created.Contains(h)) modified.Add(h);
        }
    }
#endif
}
