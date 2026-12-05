using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;
using CoreCurve2d = Cemp.AutoCad.Core.Geometry.Curve2d;
using CoreVertex2d = Cemp.AutoCad.Core.Geometry.Vertex2d;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.Colors;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
using AcCurve2d = Autodesk.AutoCAD.Geometry.Curve2d;
#endif

namespace Cemp.AutoCad.Plugin.Mutation;

public static partial class AutoCadMutatorH3
{
#if AUTOCAD_SDK_AVAILABLE
    private static void ValidateCadX3Preview(
        Database db,
        Transaction tr,
        BlockTable bt,
        LayerTable lt,
        LinetypeTable ltt,
        AutoCadEditOpDto op)
    {
        if (!string.IsNullOrWhiteSpace(op.Handle)) ResolveEntityId(db, op.Handle!);
        if (!string.IsNullOrWhiteSpace(op.TargetPolylineHandle)) ResolveEntityId(db, op.TargetPolylineHandle!);
        if (!string.IsNullOrWhiteSpace(op.ReferenceHandle)) ResolveEntityId(db, op.ReferenceHandle!);
        foreach (var list in new[] { op.OuterBoundaryHandles, op.InnerIslandHandles, op.SendBehindTargetHandles })
        {
            if (list is null) continue;
            foreach (var h in list) ResolveEntityId(db, h);
        }
        if (!string.IsNullOrWhiteSpace(op.DimStyle))
        {
            var dst = (DimStyleTable)tr.GetObject(db.DimStyleTableId, OpenMode.ForRead);
            if (!dst.Has(op.DimStyle!))
                throw new HostExecutionException("DIMSTYLE_NOT_FOUND", $"DimStyle '{op.DimStyle}' does not exist in drawing.");
        }
        if (!string.IsNullOrWhiteSpace(op.TextStyle))
        {
            var tst = (TextStyleTable)tr.GetObject(db.TextStyleTableId, OpenMode.ForRead);
            if (!tst.Has(op.TextStyle!))
                throw new HostExecutionException("TEXTSTYLE_NOT_FOUND", $"TextStyle '{op.TextStyle}' does not exist in drawing.");
        }
        if (!string.IsNullOrWhiteSpace(op.ContentBlockName) && !bt.Has(op.ContentBlockName!))
        {
            throw new HostExecutionException("BLOCK_NOT_FOUND", $"Content block '{op.ContentBlockName}' does not exist in drawing.");
        }
        if (!string.IsNullOrWhiteSpace(op.MleaderStyle) && !db.MLeaderStyleDictionaryId.IsNull)
        {
            var dict = (DBDictionary)tr.GetObject(db.MLeaderStyleDictionaryId, OpenMode.ForRead);
            if (!dict.Contains(op.MleaderStyle!))
                throw new HostExecutionException("MLEADERSTYLE_NOT_FOUND", $"MLeaderStyle '{op.MleaderStyle}' does not exist in drawing.");
        }
        if (!string.IsNullOrWhiteSpace(op.TableStyle) && !db.TableStyleDictionaryId.IsNull)
        {
            var dict = (DBDictionary)tr.GetObject(db.TableStyleDictionaryId, OpenMode.ForRead);
            if (!dict.Contains(op.TableStyle!))
                throw new HostExecutionException("TABLESTYLE_NOT_FOUND", $"TableStyle '{op.TableStyle}' does not exist in drawing.");
        }
        if (op.SetAction is not null && !string.IsNullOrWhiteSpace(op.SetAction.Linetype) && !ltt.Has(op.SetAction.Linetype!))
        {
            throw new HostExecutionException("LINETYPE_NOT_FOUND", $"Linetype '{op.SetAction.Linetype}' does not exist in drawing.");
        }
        if (op.Op == "create_extruded_solid_3d")
        {
            _ = CadGeometry3dValidator.ValidateAndComputeExtrusion(
                op.Points,
                op.BaseElevationZ,
                op.ExtrusionHeight,
                op.TaperAngleDeg,
                op.CoordinateSystem);
        }
        _ = lt;
    }

    private static void SnapshotCadX3Auxiliary(
        Database db,
        Transaction tr,
        AutoCadEditOpDto op,
        Dictionary<string, EntityPostconditionSnapshot> entities)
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

        SnapHandle(op.Handle);
        SnapHandle(op.TargetPolylineHandle);
        SnapHandle(op.ReferenceHandle);
        if (op.OuterBoundaryHandles is not null) foreach (var h in op.OuterBoundaryHandles) SnapHandle(h);
        if (op.InnerIslandHandles is not null) foreach (var h in op.InnerIslandHandles) SnapHandle(h);
        if (op.SendBehindTargetHandles is not null) foreach (var h in op.SendBehindTargetHandles) SnapHandle(h);

        if (op.Op is "modify_where" or "text_replace_and_normalize" or "boundary_trace" or "manage_draw_order_and_frames")
        {
            BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            string spaceReq = op.WhereFilter?.Space ?? "Model";
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr || !btr.IsLayout) continue;
                bool isModel = string.Equals(btr.Name, BlockTableRecord.ModelSpace, StringComparison.OrdinalIgnoreCase);
                if (op.Op == "boundary_trace" && !isModel) continue;
                if (op.Op == "modify_where")
                {
                    if (spaceReq == "Model" && !isModel) continue;
                    if (spaceReq == "PaperSpace" && isModel) continue;
                }
                foreach (ObjectId oid in btr)
                {
                    if (oid.IsNull || oid.IsErased || tr.GetObject(oid, OpenMode.ForRead) is not Entity ce) continue;
                    string ch = ce.Handle.ToString();
                    if (!entities.ContainsKey(ch)) entities[ch] = ReadEntitySnapshot(tr, ce);
                }
            }
        }
    }

    private static void ReadHatchSnapshot(Hatch hatch, EntityPostconditionSnapshot snap)
    {
        snap.Normal = [hatch.Normal.X, hatch.Normal.Y, hatch.Normal.Z];
        snap.HatchPatternName = hatch.PatternName ?? string.Empty;
        snap.HatchSolidFill = hatch.IsSolidFill;
        snap.HatchAssociative = hatch.Associative;
        snap.HatchLoopCount = hatch.NumberOfLoops;
        snap.HatchScale = hatch.IsSolidFill ? null : hatch.PatternScale;
        snap.HatchAngleDeg = hatch.IsSolidFill ? null : hatch.PatternAngle * (180.0 / Math.PI);
        try { snap.HatchArea = hatch.Area; } catch { }

        var loopSnaps = new List<EntityPostconditionSnapshot>();
        for (int i = 0; i < hatch.NumberOfLoops; i++)
        {
            try
            {
                HatchLoop loop = hatch.GetLoopAt(i);
                if (loop.IsPolyline && loop.Polyline is not null && loop.Polyline.Count >= 2)
                {
                    var verts = new List<PolylineVertexSnapshot>();
                    for (int k = 0; k < loop.Polyline.Count; k++)
                    {
                        var bv = loop.Polyline[k];
                        verts.Add(new PolylineVertexSnapshot { X = bv.Vertex.X, Y = bv.Vertex.Y, Bulge = bv.Bulge });
                    }
                    if (verts.Count > 3 && CadX3MathExtensions.hypotApprox(verts[0].X - verts[^1].X, verts[0].Y - verts[^1].Y) <= 1e-6)
                    {
                        verts.RemoveAt(verts.Count - 1);
                    }
                    loopSnaps.Add(new EntityPostconditionSnapshot
                    {
                        EntityType = "LWPOLYLINE",
                        Normal = [hatch.Normal.X, hatch.Normal.Y, hatch.Normal.Z],
                        Elevation = hatch.Elevation,
                        IsClosed = true,
                        Vertices = verts
                    });
                }
                else if (loop.Curves is not null && loop.Curves.Count == 1 && loop.Curves[0] is CircularArc2d cir && cir.IsClosed())
                {
                    loopSnaps.Add(new EntityPostconditionSnapshot
                    {
                        EntityType = "CIRCLE",
                        Normal = [hatch.Normal.X, hatch.Normal.Y, hatch.Normal.Z],
                        Center = [cir.Center.X, cir.Center.Y, hatch.Elevation],
                        Radius = cir.Radius
                    });
                }
                else if (loop.Curves is not null && loop.Curves.Count >= 1)
                {
                    var verts = new List<PolylineVertexSnapshot>();
                    foreach (AcCurve2d cur in loop.Curves)
                    {
                        if (cur is LineSegment2d ls)
                        {
                            verts.Add(new PolylineVertexSnapshot { X = ls.StartPoint.X, Y = ls.StartPoint.Y, Bulge = 0.0 });
                        }
                        else if (cur is CircularArc2d ca)
                        {
                            double sweep = ca.EndAngle - ca.StartAngle;
                            if (sweep <= 0.0) sweep += 2.0 * Math.PI;
                            double bulge = Math.Tan(sweep * 0.25);
                            if (ca.IsClockWise) bulge = -bulge;
                            verts.Add(new PolylineVertexSnapshot { X = ca.StartPoint.X, Y = ca.StartPoint.Y, Bulge = bulge });
                        }
                        else
                        {
                            var pts = cur.GetSamplePoints(8);
                            for (int p = 0; p < pts.Length - 1; p++)
                            {
                                verts.Add(new PolylineVertexSnapshot { X = pts[p].X, Y = pts[p].Y, Bulge = 0.0 });
                            }
                        }
                    }
                    if (verts.Count >= 2)
                    {
                        loopSnaps.Add(new EntityPostconditionSnapshot
                        {
                            EntityType = "LWPOLYLINE",
                            Normal = [hatch.Normal.X, hatch.Normal.Y, hatch.Normal.Z],
                            Elevation = hatch.Elevation,
                            IsClosed = true,
                            Vertices = verts
                        });
                    }
                }
            }
            catch
            {
                // Ignore unreadable loop types
            }
        }
        snap.HatchLoops = loopSnaps;
    }

    private static void ExecuteCadX3Op(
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
        try
        {
            switch (op.Op)
            {
                case "modify_where":
                    ExecModifyWhere(db, tr, bt, op, modified, erased);
                    break;
                case "create_wipeout":
                    ExecCreateWipeout(db, tr, ms, op, layer, created);
                    break;
                case "create_revision_cloud":
                    ExecCreateRevisionCloud(tr, ms, op, layer, created);
                    break;
                case "text_replace_and_normalize":
                    ExecTextReplaceAndNormalize(db, tr, bt, op, modified);
                    break;
                case "text_edit_and_mask":
                    ExecTextEditAndMask(db, tr, op, modified);
                    break;
                case "create_dimension_extended":
                    ExecCreateDimensionExtended(db, tr, ms, op, layer, created);
                    break;
                case "create_dimension_chain_or_baseline":
                    ExecCreateDimensionChainOrBaseline(db, tr, ms, op, layer, created);
                    break;
                case "create_leader_or_mleader":
                    ExecCreateLeaderOrMleader(db, tr, bt, ms, op, layer, created);
                    break;
                case "edit_mleader":
                    ExecEditMleader(db, tr, op, modified);
                    break;
                case "create_table":
                    ExecCreateTable(db, tr, ms, op, layer, created);
                    break;
                case "edit_table_cells":
                    ExecEditTableCells(db, tr, op, modified);
                    break;
                case "create_hatch":
                    ExecCreateHatch(db, tr, ms, op, layer, created);
                    break;
                case "edit_hatch":
                    ExecEditHatch(db, tr, op, modified);
                    break;
                case "hatch_boundary_reconstruct_or_edit":
                    ExecHatchBoundaryReconstructOrEdit(db, tr, ms, op, created, modified);
                    break;
                case "boundary_trace":
                    ExecBoundaryTrace(db, tr, ms, op, layer, created);
                    break;
                case "manage_draw_order_and_frames":
                    ExecManageDrawOrderAndFrames(db, tr, ms, op, modified);
                    break;
                case "create_extruded_solid_3d":
                    ExecCreateExtrudedSolid3d(db, tr, ms, op, layer, created);
                    break;
                default:
                    throw new HostExecutionException("ERR_UNSUPPORTED_EDIT_OP", $"Unsupported edit operation '{op.Op}'.");
            }
        }
        catch (HostExecutionException)
        {
            throw;
        }
        catch (Exception ex)
        {
            throw new HostExecutionException("ERR_AUTOCAD_API", $"op={op.Op} failed: {ex.Message}");
        }
    }

    private static void ExecModifyWhere(Database db, Transaction tr, BlockTable bt, AutoCadEditOpDto op, List<string> modified, List<string> erased)
    {
        var layers = new Dictionary<string, LayerPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        foreach (ObjectId lid in lt)
        {
            if (tr.GetObject(lid, OpenMode.ForRead) is LayerTableRecord ltr)
            {
                layers[ltr.Name] = new LayerPostconditionSnapshot { Name = ltr.Name, IsLocked = ltr.IsLocked };
            }
        }

        string targetSpace = op.WhereFilter!.Space ?? "Model";
        var matchedOids = new List<(string Handle, ObjectId Oid)>();
        foreach (ObjectId bid in bt)
        {
            if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr || !btr.IsLayout) continue;
            bool isModel = string.Equals(btr.Name, BlockTableRecord.ModelSpace, StringComparison.OrdinalIgnoreCase);
            if (targetSpace == "Model" && !isModel) continue;
            if (targetSpace == "PaperSpace" && isModel) continue;

            foreach (ObjectId eid in btr)
            {
                if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                var snap = ReadEntitySnapshot(tr, ent);
                if (AutoCadPostconditionVerifier.SnapshotMatchesSelectionFilter(snap, op.WhereFilter!, layers))
                {
                    matchedOids.Add((snap.Handle, eid));
                }
            }
        }

        matchedOids.Sort((a, b) => string.Compare(a.Handle, b.Handle, StringComparison.OrdinalIgnoreCase));
        var matchedHandles = matchedOids.Select(m => m.Handle).ToList();

        if (op.ExpectedMatchCount.HasValue && matchedHandles.Count != op.ExpectedMatchCount.Value)
        {
            throw new HostExecutionException(
                "STALE_DRAWING_CONTEXT",
                $"modify_where expected_match_count={op.ExpectedMatchCount.Value}, actual={matchedHandles.Count}.");
        }
        if (!string.IsNullOrWhiteSpace(op.ExpectedResolvedHandlesSha256))
        {
            string actualSha = AutoCadPostconditionVerifier.ComputeSelectionHandlesSha256(matchedHandles);
            if (!string.Equals(actualSha, op.ExpectedResolvedHandlesSha256, StringComparison.OrdinalIgnoreCase))
            {
                throw new HostExecutionException(
                    "STALE_DRAWING_CONTEXT",
                    $"modify_where expected_resolved_handles_sha256 mismatch (actual={actualSha}).");
            }
        }

        var act = op.SetAction!;
        var ltt = (LinetypeTable)tr.GetObject(db.LinetypeTableId, OpenMode.ForRead);
        foreach (var (h, oid) in matchedOids)
        {
            var ent = (Entity)tr.GetObject(oid, OpenMode.ForWrite);
            if (act.Erase == true)
            {
                ent.Erase();
                erased.Add(h);
                continue;
            }
            if (!string.IsNullOrWhiteSpace(act.TargetLayer)) ent.Layer = act.TargetLayer!;
            if (act.ResetBylayer == true)
            {
                ent.Color = Color.FromColorIndex(ColorMethod.ByLayer, 256);
                ent.LinetypeId = db.ByLayerLinetype;
                ent.LineWeight = LineWeight.ByLayer;
            }
            if (act.ColorIndex.HasValue)
            {
                ent.ColorIndex = act.ColorIndex.Value;
            }
            if (!string.IsNullOrWhiteSpace(act.Linetype))
            {
                if (!ltt.Has(act.Linetype!)) throw new HostExecutionException("LINETYPE_NOT_FOUND", $"Linetype '{act.Linetype}' not found.");
                ent.LinetypeId = ltt[act.Linetype!];
            }
            if (act.Lineweight.HasValue)
            {
                ent.LineWeight = (LineWeight)act.Lineweight.Value;
            }
            modified.Add(h);
        }
    }

    private static void ExecCreateWipeout(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var pts = op.BoundaryVertices is { Count: >= 3 }
            ? op.BoundaryVertices.Select(p => new Point2d(p[0], p[1])).ToList()
            : op.Points is { Count: >= 3 }
                ? op.Points.Select(p => new Point2d(p[0], p[1])).ToList()
                : op.Vertices!.Select(v => new Point2d(v.X, v.Y)).ToList();

        var wp = new Wipeout();
        wp.SetDatabaseDefaults(db);
        var p2Col = new Point2dCollection();
        foreach (var p in pts) p2Col.Add(p);
        p2Col.Add(pts[0]); // Closed ring required by Wipeout.SetFrom
        wp.SetFrom(p2Col, Vector3d.ZAxis);
        wp.Layer = layer;
        if (op.ColorIndex.HasValue) wp.ColorIndex = op.ColorIndex.Value;
        ms.AppendEntity(wp);
        tr.AddNewlyCreatedDBObject(wp, true);
        created.Add(wp.Handle.ToString());

        if (op.ShowFrame.HasValue)
        {
            try { Autodesk.AutoCAD.ApplicationServices.Core.Application.SetSystemVariable("WIPEOUTFRAME", op.ShowFrame.Value ? 1 : 0); } catch { }
        }
        if (op.SendBehindTargetHandles is { Count: > 0 } && !ms.DrawOrderTableId.IsNull)
        {
            var dot = (DrawOrderTable)tr.GetObject(ms.DrawOrderTableId, OpenMode.ForWrite);
            var ids = new ObjectIdCollection { wp.ObjectId };
            dot.MoveBelow(ids, ResolveEntityId(db, op.SendBehindTargetHandles[0]));
        }
    }

    private static void ExecCreateRevisionCloud(Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var pts = op.BoundaryVertices is { Count: >= 3 }
            ? op.BoundaryVertices.Select(p => new Pt2(p[0], p[1])).ToList()
            : op.Points is { Count: >= 3 }
                ? op.Points.Select(p => new Pt2(p[0], p[1])).ToList()
                : op.Vertices!.Select(v => new Pt2(v.X, v.Y)).ToList();
        var cloudVerts = CadGeometry2dSolver.GenerateRevisionCloudVertices(pts, op.ArcChordLength!.Value);
        var pl = BuildPolylineEntity(cloudVerts, closed: true, elev: 0.0);
        pl.Layer = layer;
        if (op.ColorIndex.HasValue) pl.ColorIndex = op.ColorIndex.Value;
        ms.AppendEntity(pl);
        tr.AddNewlyCreatedDBObject(pl, true);
        created.Add(pl.Handle.ToString());

        if (!string.IsNullOrWhiteSpace(op.RevisionTagText))
        {
            double tx = op.TagPosition is { Length: >= 2 } ? op.TagPosition[0] : pts.Average(p => p.X);
            double ty = op.TagPosition is { Length: >= 2 } ? op.TagPosition[1] : pts.Average(p => p.Y);
            double tz = op.TagPosition is { Length: > 2 } ? op.TagPosition[2] : 0.0;
            double r = Math.Max(op.ArcChordLength!.Value * 0.6, 0.25);

            var tri = new Polyline(3) { Closed = true, Elevation = tz, Layer = layer };
            tri.AddVertexAt(0, new Point2d(tx, ty + r), 0, 0, 0);
            tri.AddVertexAt(1, new Point2d(tx - 0.8660254 * r, ty - 0.5 * r), 0, 0, 0);
            tri.AddVertexAt(2, new Point2d(tx + 0.8660254 * r, ty - 0.5 * r), 0, 0, 0);
            if (op.ColorIndex.HasValue) tri.ColorIndex = op.ColorIndex.Value;
            ms.AppendEntity(tri);
            tr.AddNewlyCreatedDBObject(tri, true);
            created.Add(tri.Handle.ToString());

            var txt = new DBText
            {
                Layer = layer,
                Position = new Point3d(tx, ty, tz),
                TextString = op.RevisionTagText!,
                Height = Math.Max(r * 0.8, 0.2),
                Rotation = 0.0
            };
            if (op.ColorIndex.HasValue) txt.ColorIndex = op.ColorIndex.Value;
            ms.AppendEntity(txt);
            tr.AddNewlyCreatedDBObject(txt, true);
            created.Add(txt.Handle.ToString());
        }
    }

    private static void ExecTextReplaceAndNormalize(Database db, Transaction tr, BlockTable bt, AutoCadEditOpDto op, List<string> modified)
    {
        var candidateIds = new List<ObjectId>();
        if (op.Handles is { Count: > 0 })
        {
            foreach (var h in op.Handles) candidateIds.Add(ResolveEntityId(db, h));
        }
        else
        {
            bool includeDims = op.Scopes is { Count: > 0 } && op.Scopes.Contains("dimensions", StringComparer.OrdinalIgnoreCase);
            bool wantText = op.Scopes is not { Count: > 0 } || op.Scopes.Contains("text", StringComparer.OrdinalIgnoreCase);
            bool wantMtext = op.Scopes is not { Count: > 0 } || op.Scopes.Contains("mtext", StringComparer.OrdinalIgnoreCase);

            var layerFilter = op.LayerFilter is { Count: > 0 }
                ? op.LayerFilter.ToHashSet(StringComparer.OrdinalIgnoreCase)
                : null;

            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr || !btr.IsLayout) continue;
                foreach (ObjectId oid in btr)
                {
                    if (oid.IsNull || oid.IsErased || tr.GetObject(oid, OpenMode.ForRead) is not Entity ent) continue;
                    if (layerFilter is not null && !layerFilter.Contains(ent.Layer)) continue;
                    if ((ent is DBText && wantText) || (ent is MText && wantMtext) || (ent is Dimension && includeDims))
                    {
                        candidateIds.Add(oid);
                    }
                }
            }
        }

        foreach (ObjectId oid in candidateIds)
        {
            var ent = (Entity)tr.GetObject(oid, OpenMode.ForWrite);
            string h = ent.Handle.ToString();
            if (ent is DBText dt)
            {
                string orig = dt.TextString ?? string.Empty;
                string next = AutoCadPostconditionVerifier.ApplyTextTransform(
                    orig, false, op.FindPattern, op.ReplaceWith,
                    op.IsRegex ?? false, op.CaseSensitive ?? false,
                    false, op.TrimWhitespace ?? false);
                if (!string.Equals(orig, next, StringComparison.Ordinal))
                {
                    dt.TextString = next;
                    modified.Add(h);
                }
            }
            else if (ent is MText mt)
            {
                string orig = mt.Contents ?? string.Empty;
                string next = AutoCadPostconditionVerifier.ApplyTextTransform(
                    orig, true, op.FindPattern, op.ReplaceWith,
                    op.IsRegex ?? false, op.CaseSensitive ?? false,
                    op.StripMtextInlineFormatting ?? false, op.TrimWhitespace ?? false);
                if (!string.Equals(orig, next, StringComparison.Ordinal))
                {
                    mt.Contents = next;
                    modified.Add(h);
                }
            }
            else if (ent is Dimension dim)
            {
                if (op.AllowDimensionPrefixSuffix != true)
                {
                    throw new HostExecutionException(
                        "REFUSED_DIMENSION_MEASUREMENT_FORGE",
                        $"Dimension '{h}' text mutation refused unless allow_dimension_prefix_suffix=true.");
                }
                string orig = string.IsNullOrWhiteSpace(dim.DimensionText) ? "<>" : dim.DimensionText;
                string next = AutoCadPostconditionVerifier.ApplyTextTransform(
                    orig, false, op.FindPattern, op.ReplaceWith,
                    op.IsRegex ?? false, op.CaseSensitive ?? false,
                    false, op.TrimWhitespace ?? false);
                if (!next.Contains("<>", StringComparison.Ordinal))
                {
                    throw new HostExecutionException(
                        "REFUSED_DIMENSION_MEASUREMENT_FORGE",
                        $"Dimension '{h}' replacement must retain '<>' so associative measurement is never forged.");
                }
                if (!string.Equals(orig, next, StringComparison.Ordinal))
                {
                    dim.DimensionText = next;
                    dim.RecomputeDimensionBlock(true);
                    modified.Add(h);
                }
            }
        }
    }

    private static void ExecTextEditAndMask(Database db, Transaction tr, AutoCadEditOpDto op, List<string> modified)
    {
        var tst = (TextStyleTable)tr.GetObject(db.TextStyleTableId, OpenMode.ForRead);
        ObjectId? newStyleId = null;
        if (!string.IsNullOrWhiteSpace(op.TextStyle))
        {
            if (!tst.Has(op.TextStyle!)) throw new HostExecutionException("TEXTSTYLE_NOT_FOUND", $"TextStyle '{op.TextStyle}' not found.");
            newStyleId = tst[op.TextStyle!];
        }

        foreach (var h in op.Handles!)
        {
            var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
            switch (ent)
            {
                case DBText dt:
                    if (op.TextValue is not null) dt.TextString = op.TextValue;
                    if (op.TextHeight.HasValue) dt.Height = op.TextHeight.Value;
                    if (op.RotationDeg.HasValue) dt.Rotation = op.RotationDeg.Value * (Math.PI / 180.0);
                    if (newStyleId.HasValue) dt.TextStyleId = newStyleId.Value;
                    if (op.JustificationOrAttachment is not null && Enum.TryParse<TextHorizontalMode>(op.JustificationOrAttachment, true, out var hMode))
                    {
                        dt.HorizontalMode = hMode;
                    }
                    modified.Add(h);
                    break;
                case MText mt:
                    if (op.TextValue is not null) mt.Contents = op.TextValue;
                    if (op.TextHeight.HasValue) mt.TextHeight = op.TextHeight.Value;
                    if (op.RotationDeg.HasValue) mt.Rotation = op.RotationDeg.Value * (Math.PI / 180.0);
                    if (newStyleId.HasValue) mt.TextStyleId = newStyleId.Value;
                    if (op.Width.HasValue) mt.Width = op.Width.Value;
                    if (op.JustificationOrAttachment is not null && Enum.TryParse<AttachmentPoint>(op.JustificationOrAttachment, true, out var ap))
                    {
                        mt.Attachment = ap;
                    }
                    if (op.BackgroundMaskEnabled.HasValue)
                    {
                        mt.BackgroundFill = op.BackgroundMaskEnabled.Value;
                        if (op.BackgroundMaskEnabled.Value)
                        {
                            if (op.BackgroundScaleFactor.HasValue) mt.BackgroundScaleFactor = op.BackgroundScaleFactor.Value;
                            if (op.BackgroundAciColor.HasValue)
                            {
                                mt.UseBackgroundColor = false;
                                mt.BackgroundFillColor = Color.FromColorIndex(ColorMethod.ByAci, op.BackgroundAciColor.Value);
                            }
                            else
                            {
                                mt.UseBackgroundColor = true;
                            }
                        }
                    }
                    modified.Add(h);
                    break;
                default:
                    throw new HostExecutionException("ERR_UNSUPPORTED_ENTITY", $"text_edit_and_mask supports DBText/MText only, got '{ent.GetType().Name}'.");
            }
        }
    }

    private static void ExecCreateDimensionExtended(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var dst = (DimStyleTable)tr.GetObject(db.DimStyleTableId, OpenMode.ForRead);
        ObjectId styleId = db.Dimstyle;
        if (!string.IsNullOrWhiteSpace(op.DimStyle))
        {
            if (!dst.Has(op.DimStyle!)) throw new HostExecutionException("DIMSTYLE_NOT_FOUND", $"DimStyle '{op.DimStyle}' not found.");
            styleId = dst[op.DimStyle!];
        }

        string sub = op.DimensionSubtype!.ToLowerInvariant();
        Point3d p1 = ToPoint3d(op.Point1);
        Point3d arcPt = ToPoint3d(op.ArcLinePoint);
        Dimension dim = sub switch
        {
            "angular_3point" => new Point3AngularDimension(ToPoint3d(op.VertexOrOrigin), p1, ToPoint3d(op.Point2), arcPt, null, styleId),
            "angular_2line" => new LineAngularDimension2(p1, ToPoint3d(op.Point2), ToPoint3d(op.Line2Start), ToPoint3d(op.Line2End), arcPt, null, styleId),
            "ordinate_x" or "ordinate_y" => CreateOrdinateDim(sub == "ordinate_x", op.VertexOrOrigin, p1, arcPt, styleId),
            "arc_length" => new ArcDimension(ToPoint3d(op.VertexOrOrigin), p1, ToPoint3d(op.Point2), arcPt, null, styleId),
            _ => throw new HostExecutionException("ERR_UNSUPPORTED_DIMENSION_SUBTYPE", $"Unsupported extended dimension subtype '{op.DimensionSubtype}'.")
        };

        dim.Layer = layer;
        if (op.ColorIndex.HasValue) dim.ColorIndex = op.ColorIndex.Value;
        ms.AppendEntity(dim);
        tr.AddNewlyCreatedDBObject(dim, true);
        dim.RecomputeDimensionBlock(true);
        created.Add(dim.Handle.ToString());
    }

    private static OrdinateDimension CreateOrdinateDim(bool usingX, double[]? originArr, Point3d defPt, Point3d leaderEndPt, ObjectId styleId)
    {
        var ord = new OrdinateDimension(usingX, defPt, leaderEndPt, null, styleId);
        if (originArr is not null) ord.Origin = ToPoint3d(originArr);
        return ord;
    }

    private static void ExecCreateDimensionChainOrBaseline(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var dst = (DimStyleTable)tr.GetObject(db.DimStyleTableId, OpenMode.ForRead);
        ObjectId styleId = db.Dimstyle;
        if (!string.IsNullOrWhiteSpace(op.DimStyle))
        {
            if (!dst.Has(op.DimStyle!)) throw new HostExecutionException("DIMSTYLE_NOT_FOUND", $"DimStyle '{op.DimStyle}' not found.");
            styleId = dst[op.DimStyle!];
        }

        var working = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
        if (!string.IsNullOrWhiteSpace(op.TargetPolylineHandle))
        {
            var ent = (Entity)tr.GetObject(ResolveEntityId(db, op.TargetPolylineHandle!), OpenMode.ForRead);
            working[op.TargetPolylineHandle!] = ReadEntitySnapshot(tr, ent);
        }

        foreach (var (a, b, linePt, rotDeg, _) in AutoCadPostconditionVerifier.ComputeDimensionChainSpans(op, working))
        {
            var rdim = new RotatedDimension(rotDeg * (Math.PI / 180.0), ToPoint3d(a), ToPoint3d(b), ToPoint3d(linePt), null, styleId)
            {
                Layer = layer
            };
            if (op.ColorIndex.HasValue) rdim.ColorIndex = op.ColorIndex.Value;
            ms.AppendEntity(rdim);
            tr.AddNewlyCreatedDBObject(rdim, true);
            rdim.RecomputeDimensionBlock(true);
            created.Add(rdim.Handle.ToString());
        }
    }

    private static void ExecCreateLeaderOrMleader(Database db, Transaction tr, BlockTable bt, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        Point3d landingPt = ToPoint3d(op.LandingPoint);
        if (op.SubKind == "leader")
        {
            var ld = new Leader();
            ld.SetDatabaseDefaults(db);
            foreach (var p in op.ArrowPoints!) ld.AppendVertex(ToPoint3d(p));
            ld.AppendVertex(landingPt);
            ld.HasArrowHead = true;
            ld.Layer = layer;
            if (op.ColorIndex.HasValue) ld.ColorIndex = op.ColorIndex.Value;
            ms.AppendEntity(ld);
            tr.AddNewlyCreatedDBObject(ld, true);
            created.Add(ld.Handle.ToString());
            return;
        }

        var ml = new MLeader();
        ml.SetDatabaseDefaults(db);
        ml.Layer = layer;
        if (op.ColorIndex.HasValue) ml.ColorIndex = op.ColorIndex.Value;
        if (!string.IsNullOrWhiteSpace(op.MleaderStyle) && !db.MLeaderStyleDictionaryId.IsNull)
        {
            var dict = (DBDictionary)tr.GetObject(db.MLeaderStyleDictionaryId, OpenMode.ForRead);
            if (dict.Contains(op.MleaderStyle!)) ml.MLeaderStyle = dict.GetAt(op.MleaderStyle!);
        }
        if (op.DoglegLength.HasValue)
        {
            ml.EnableDogleg = true;
            ml.DoglegLength = op.DoglegLength.Value;
        }

        if (!string.IsNullOrWhiteSpace(op.ContentBlockName))
        {
            if (!bt.Has(op.ContentBlockName!)) throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{op.ContentBlockName}' not found.");
            ml.ContentType = ContentType.BlockContent;
            ml.BlockContentId = bt[op.ContentBlockName!];
            ml.BlockPosition = landingPt;
        }
        else
        {
            ml.ContentType = ContentType.MTextContent;
            var mt = new MText();
            mt.SetDatabaseDefaults(db);
            mt.Contents = op.TextValue ?? string.Empty;
            mt.Location = landingPt;
            if (op.TextHeight.HasValue) mt.TextHeight = op.TextHeight.Value;
            ml.MText = mt;
            if (op.TextFrameBox.HasValue) ml.EnableFrameText = op.TextFrameBox.Value;
        }

        int clusterIdx = ml.AddLeader();
        AppendArrowLinesToMleader(ml, clusterIdx, op.ArrowPoints!, landingPt, clusterHasLines: false);

        ms.AppendEntity(ml);
        tr.AddNewlyCreatedDBObject(ml, true);
        created.Add(ml.Handle.ToString());
    }

    private static void AppendArrowLinesToMleader(
        MLeader ml,
        int clusterIdx,
        IEnumerable<double[]> arrowPoints,
        Point3d landingPt,
        bool clusterHasLines)
    {
        foreach (var apt in arrowPoints)
        {
            int lineIdx = ml.AddLeaderLine(clusterIdx);
            ml.AddFirstVertex(lineIdx, ToPoint3d(apt));
            if (!clusterHasLines && ml.VerticesCount(lineIdx) < 2)
            {
                ml.AddLastVertex(lineIdx, landingPt);
            }
            clusterHasLines = true;
        }
    }

    private static void ExecEditMleader(Database db, Transaction tr, AutoCadEditOpDto op, List<string> modified)
    {
        if (tr.GetObject(ResolveEntityId(db, op.Handle!), OpenMode.ForWrite) is not MLeader ml)
        {
            throw new HostExecutionException("ERR_NOT_AN_MLEADER", $"Entity '{op.Handle}' is not an MLEADER.");
        }
        if (ml.ContentType == ContentType.MTextContent && ml.MText is not null && (op.TextValue is not null || op.TextHeight.HasValue || op.LandingPoint is not null))
        {
            MText mt = ml.MText.Clone() as MText ?? new MText();
            if (op.TextValue is not null) mt.Contents = op.TextValue;
            if (op.TextHeight.HasValue) mt.TextHeight = op.TextHeight.Value;
            if (op.LandingPoint is not null) mt.Location = ToPoint3d(op.LandingPoint);
            ml.MText = mt;
        }
        if (op.AddArrowPoints is { Count: > 0 })
        {
            bool hasExistingLines = ml.LeaderCount > 0 && ml.LeaderLineCount > 0;
            int clusterIdx = ml.LeaderCount > 0 ? 0 : ml.AddLeader();
            Point3d landing = op.LandingPoint is not null
                ? ToPoint3d(op.LandingPoint)
                : (ml.ContentType == ContentType.MTextContent && ml.MText is not null ? ml.MText.Location : ml.BlockPosition);
            AppendArrowLinesToMleader(ml, clusterIdx, op.AddArrowPoints, landing, hasExistingLines);
        }
        if (op.RemoveLeaderLineIndices is { Count: > 0 })
        {
            foreach (int lli in op.RemoveLeaderLineIndices.OrderByDescending(i => i))
            {
                ml.RemoveLeaderLine(lli);
            }
        }
        modified.Add(ml.Handle.ToString());
    }

    private static void ExecCreateTable(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var tb = new Table();
        tb.SetDatabaseDefaults(db);
        tb.Layer = layer;
        if (op.ColorIndex.HasValue) tb.ColorIndex = op.ColorIndex.Value;
        if (!string.IsNullOrWhiteSpace(op.TableStyle) && !db.TableStyleDictionaryId.IsNull)
        {
            var dict = (DBDictionary)tr.GetObject(db.TableStyleDictionaryId, OpenMode.ForRead);
            if (dict.Contains(op.TableStyle!)) tb.TableStyle = dict.GetAt(op.TableStyle!);
        }

        bool hasTitle = !string.IsNullOrWhiteSpace(op.Title);
        int numCols = op.Headers!.Count;
        int totalRows = (hasTitle ? 1 : 0) + 1 + op.TableRows!.Count;
        tb.Position = ToPoint3d(op.InsertionPoint);
        tb.SetSize(totalRows, numCols);
        for (int c = 0; c < numCols; c++) tb.Columns[c].Width = op.ColumnWidths![c];
        for (int r = 0; r < totalRows; r++) tb.Rows[r].Height = op.RowHeight!.Value;

        int curRow = 0;
        if (hasTitle)
        {
            tb.Cells[0, 0].TextString = op.Title!;
            tb.Cells[0, 0].TextHeight = op.TextHeight!.Value;
            if (numCols > 1) tb.MergeCells(CellRange.Create(tb, 0, 0, 0, numCols - 1));
            curRow++;
        }
        for (int c = 0; c < numCols; c++)
        {
            tb.Cells[curRow, c].TextString = op.Headers[c] ?? string.Empty;
            tb.Cells[curRow, c].TextHeight = op.TextHeight!.Value;
        }
        curRow++;
        foreach (var r in op.TableRows)
        {
            for (int c = 0; c < numCols; c++)
            {
                tb.Cells[curRow, c].TextString = c < r.Count ? (r[c] ?? string.Empty) : string.Empty;
                tb.Cells[curRow, c].TextHeight = op.TextHeight!.Value;
            }
            curRow++;
        }
        if (op.MergedRanges is { Count: > 0 })
        {
            foreach (var mr in op.MergedRanges)
            {
                if (mr.BottomRow < totalRows && mr.RightCol < numCols)
                {
                    tb.MergeCells(CellRange.Create(tb, mr.TopRow, mr.LeftCol, mr.BottomRow, mr.RightCol));
                }
            }
        }
        tb.GenerateLayout();
        ms.AppendEntity(tb);
        tr.AddNewlyCreatedDBObject(tb, true);
        created.Add(tb.Handle.ToString());
    }

    private static void ExecEditTableCells(Database db, Transaction tr, AutoCadEditOpDto op, List<string> modified)
    {
        if (tr.GetObject(ResolveEntityId(db, op.Handle!), OpenMode.ForWrite) is not Table tb)
        {
            throw new HostExecutionException("ERR_NOT_A_TABLE", $"Entity '{op.Handle}' is not a native ACAD_TABLE.");
        }
        if (op.InsertRowsAtIndex.HasValue && (op.InsertRowsCount ?? 0) > 0)
        {
            double rh = op.InsertRowsHeight ?? (tb.Rows.Count > 0 ? tb.Rows[0].Height : 1.0);
            tb.InsertRows(op.InsertRowsAtIndex.Value, rh, op.InsertRowsCount!.Value);
        }
        if (op.DeleteRowsAtIndex.HasValue && (op.DeleteRowsCount ?? 0) > 0)
        {
            tb.DeleteRows(op.DeleteRowsAtIndex.Value, op.DeleteRowsCount!.Value);
        }
        if (op.CellPatches is { Count: > 0 })
        {
            foreach (var p in op.CellPatches)
            {
                if (p.Row < 0 || p.Row >= tb.Rows.Count || p.Col < 0 || p.Col >= tb.Columns.Count)
                    throw new HostExecutionException("ERR_INVALID_TABLE_CELL", $"Table cell ({p.Row},{p.Col}) out of bounds.");
                tb.Cells[p.Row, p.Col].TextString = p.Value ?? string.Empty;
                if (p.TextHeight.HasValue) tb.Cells[p.Row, p.Col].TextHeight = p.TextHeight.Value;
            }
        }
        if (op.MergedRanges is { Count: > 0 })
        {
            foreach (var mr in op.MergedRanges)
            {
                if (mr.BottomRow < tb.Rows.Count && mr.RightCol < tb.Columns.Count)
                    tb.MergeCells(CellRange.Create(tb, mr.TopRow, mr.LeftCol, mr.BottomRow, mr.RightCol));
            }
        }
        tb.GenerateLayout();
        modified.Add(tb.Handle.ToString());
    }

    private static void ExecCreateHatch(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var hatch = new Hatch();
        hatch.SetDatabaseDefaults(db);
        hatch.Layer = layer;
        if (op.ColorIndex.HasValue) hatch.ColorIndex = op.ColorIndex.Value;
        hatch.Normal = Vector3d.ZAxis;
        hatch.Elevation = 0.0;
        if (!string.IsNullOrWhiteSpace(op.HatchStyle) && Enum.TryParse<HatchStyle>(op.HatchStyle, true, out var hs))
        {
            hatch.HatchStyle = hs;
        }

        // Entity must be DB-resident before setting Associative, SetHatchPattern, or appending associative loops.
        ms.AppendEntity(hatch);
        tr.AddNewlyCreatedDBObject(hatch, true);

        hatch.Associative = op.Associative ?? true;
        bool isSolid = string.Equals(op.PatternName, "SOLID", StringComparison.OrdinalIgnoreCase);
        ApplyHatchPatternSettings(
            hatch,
            HatchPatternType.PreDefined,
            isSolid ? "SOLID" : op.PatternName!.ToUpperInvariant(),
            isSolid,
            op.PatternScale,
            op.PatternAngleDeg);

        var outerIds = new ObjectIdCollection();
        foreach (var oh in op.OuterBoundaryHandles!) outerIds.Add(ResolveEntityId(db, oh));
        hatch.AppendLoop(HatchLoopTypes.External, outerIds);

        if (op.InnerIslandHandles is { Count: > 0 })
        {
            foreach (var ih in op.InnerIslandHandles)
            {
                var islandIds = new ObjectIdCollection { ResolveEntityId(db, ih) };
                hatch.AppendLoop(HatchLoopTypes.Default, islandIds);
            }
        }

        hatch.EvaluateHatch(true);
        created.Add(hatch.Handle.ToString());
    }

    private static void ApplyHatchPatternSettings(
        Hatch hatch,
        HatchPatternType patternType,
        string targetPat,
        bool isSolid,
        double? patternScale,
        double? patternAngleDeg)
    {
        hatch.SetHatchPattern(patternType, targetPat);
        if (!isSolid && (patternScale.HasValue || patternAngleDeg.HasValue))
        {
            if (patternScale.HasValue) hatch.PatternScale = patternScale.Value;
            if (patternAngleDeg.HasValue) hatch.PatternAngle = patternAngleDeg.Value * (Math.PI / 180.0);
            hatch.SetHatchPattern(patternType, targetPat);
        }
    }

    private static void ExecEditHatch(Database db, Transaction tr, AutoCadEditOpDto op, List<string> modified)
    {
        foreach (var hStr in op.Handles!)
        {
            if (tr.GetObject(ResolveEntityId(db, hStr), OpenMode.ForWrite) is not Hatch hatch)
                throw new HostExecutionException("ERR_NOT_A_HATCH", $"Entity '{hStr}' is not a HATCH.");

            string targetPat = !string.IsNullOrWhiteSpace(op.PatternName) ? op.PatternName!.ToUpperInvariant() : hatch.PatternName;
            bool isSolid = string.Equals(targetPat, "SOLID", StringComparison.OrdinalIgnoreCase);
            if (!string.IsNullOrWhiteSpace(op.PatternName) || (!isSolid && (op.PatternScale.HasValue || op.PatternAngleDeg.HasValue)))
            {
                ApplyHatchPatternSettings(
                    hatch,
                    string.IsNullOrWhiteSpace(op.PatternName) ? hatch.PatternType : HatchPatternType.PreDefined,
                    targetPat,
                    isSolid,
                    op.PatternScale,
                    op.PatternAngleDeg);
            }
            if (op.HatchStyle is not null && Enum.TryParse<HatchStyle>(op.HatchStyle, true, out var hs))
            {
                hatch.HatchStyle = hs;
            }
            if (op.OriginPt is { Length: >= 2 })
            {
                hatch.Origin = new Point2d(op.OriginPt[0], op.OriginPt[1]);
            }
            if (op.Associative.HasValue)
            {
                hatch.Associative = op.Associative.Value;
            }
            hatch.EvaluateHatch(true);
            modified.Add(hatch.Handle.ToString());
        }
    }

    private static void ExecHatchBoundaryReconstructOrEdit(
        Database db,
        Transaction tr,
        BlockTableRecord ms,
        AutoCadEditOpDto op,
        List<string> created,
        List<string> modified)
    {
        if (tr.GetObject(ResolveEntityId(db, op.Handle!), OpenMode.ForWrite) is not Hatch hatch)
            throw new HostExecutionException("ERR_NOT_A_HATCH", $"Entity '{op.Handle}' is not a HATCH.");

        switch (op.SubAction)
        {
            case "reconstruct_boundary_entities":
            {
                var snap = new EntityPostconditionSnapshot();
                ReadHatchSnapshot(hatch, snap);
                string targetLayer = string.IsNullOrWhiteSpace(op.TargetLayer) ? hatch.Layer : op.TargetLayer!;
                var newBoundaryIds = new List<ObjectId>();
                foreach (var loop in snap.HatchLoops ?? [])
                {
                    Entity ent = loop.EntityType == "CIRCLE"
                        ? new Circle(ToPoint3d(loop.Center), Vector3d.ZAxis, loop.Radius!.Value)
                        : BuildPolylineEntity(
                            loop.Vertices!.Select(v => new CoreVertex2d(v.X, v.Y, v.Bulge)).ToList(),
                            true,
                            hatch.Elevation);
                    ent.Layer = targetLayer;
                    ms.AppendEntity(ent);
                    tr.AddNewlyCreatedDBObject(ent, true);
                    created.Add(ent.Handle.ToString());
                    newBoundaryIds.Add(ent.ObjectId);
                }
                if (op.ReassociateHatch == true && newBoundaryIds.Count > 0)
                {
                    hatch.Associative = true;
                    while (hatch.NumberOfLoops > 0) hatch.RemoveLoopAt(0);
                    hatch.AppendLoop(HatchLoopTypes.External, new ObjectIdCollection { newBoundaryIds[0] });
                    for (int i = 1; i < newBoundaryIds.Count; i++)
                    {
                        hatch.AppendLoop(HatchLoopTypes.Default, new ObjectIdCollection { newBoundaryIds[i] });
                    }
                    hatch.EvaluateHatch(true);
                    modified.Add(hatch.Handle.ToString());
                }
                break;
            }
            case "add_island_loops":
            {
                foreach (var ih in op.InnerIslandHandles!)
                {
                    hatch.AppendLoop(HatchLoopTypes.Default, new ObjectIdCollection { ResolveEntityId(db, ih) });
                }
                hatch.EvaluateHatch(true);
                modified.Add(hatch.Handle.ToString());
                break;
            }
            case "remove_loop_at_index":
            {
                int idx = op.LoopIndex!.Value;
                if (idx < 0 || idx >= hatch.NumberOfLoops)
                    throw new HostExecutionException("ERR_INVALID_LOOP_INDEX", $"loop_index {idx} out of range (NumberOfLoops={hatch.NumberOfLoops}).");
                hatch.RemoveLoopAt(idx);
                hatch.EvaluateHatch(true);
                modified.Add(hatch.Handle.ToString());
                break;
            }
        }
    }

    private static void ExecBoundaryTrace(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, string layer, List<string> created)
    {
        var layerFilter = op.LayerFilter is { Count: > 0 }
            ? op.LayerFilter.ToHashSet(StringComparer.OrdinalIgnoreCase)
            : null;
        var curves = new List<CoreCurve2d>();
        foreach (ObjectId eid in ms)
        {
            if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
            if (layerFilter is not null && !layerFilter.Contains(ent.Layer)) continue;
            if (AutoCadInspectorH3.TryEntityToCurve2d(ent, out _, out var c) && c is not null)
            {
                curves.Add(c);
            }
        }

        string targetLayer = !string.IsNullOrWhiteSpace(op.TargetLayer) ? op.TargetLayer! : layer;
        var seeds = op.SeedPoints!.Select(p => new Pt2(p[0], p[1])).ToList();
        var traced = CadGeometry2dSolver.TraceClosedBoundaryLoops(curves, seeds, op.FuzzTolerance ?? 1e-4, op.DetectIslands ?? true);
        if (traced.Count == 0)
        {
            throw new HostExecutionException("ERR_BOUNDARY_NOT_CLOSED", "No closed boundary enclosing seed_points was found.");
        }

        foreach (var loop in traced)
        {
            var pl = BuildPolylineEntity(loop.Vertices, closed: true, elev: 0.0);
            pl.Layer = targetLayer;
            if (op.ColorIndex.HasValue) pl.ColorIndex = op.ColorIndex.Value;
            ms.AppendEntity(pl);
            tr.AddNewlyCreatedDBObject(pl, true);
            created.Add(pl.Handle.ToString());
        }
    }

    private static void ExecManageDrawOrderAndFrames(Database db, Transaction tr, BlockTableRecord ms, AutoCadEditOpDto op, List<string> modified)
    {
        _ = modified;
        if (op.SubAction == "set_wipeout_frame")
        {
            try
            {
                Autodesk.AutoCAD.ApplicationServices.Core.Application.SetSystemVariable("WIPEOUTFRAME", op.WipeoutFrameMode!.Value);
            }
            catch
            {
                // Best effort under headless environments
            }
            return;
        }
        if (ms.DrawOrderTableId.IsNull) return;
        var dot = (DrawOrderTable)tr.GetObject(ms.DrawOrderTableId, OpenMode.ForWrite);

        if (op.SubAction == "standardize_hatches_back_annotations_front")
        {
            var backIds = new ObjectIdCollection();
            var frontIds = new ObjectIdCollection();
            foreach (ObjectId eid in ms)
            {
                if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                if (ent is Hatch or Wipeout) backIds.Add(eid);
                else if (ent is DBText or MText or Dimension or MLeader or Leader or Table) frontIds.Add(eid);
            }
            if (backIds.Count > 0) dot.MoveToBottom(backIds);
            if (frontIds.Count > 0) dot.MoveToTop(frontIds);
            return;
        }

        var ids = new ObjectIdCollection();
        foreach (var h in op.Handles ?? []) ids.Add(ResolveEntityId(db, h));
        if (ids.Count == 0) return;
        switch (op.SubAction)
        {
            case "move_to_top":
                dot.MoveToTop(ids);
                break;
            case "move_to_bottom":
                dot.MoveToBottom(ids);
                break;
            case "move_above":
                dot.MoveAbove(ids, ResolveEntityId(db, op.ReferenceHandle!));
                break;
            case "move_below":
                dot.MoveBelow(ids, ResolveEntityId(db, op.ReferenceHandle!));
                break;
        }
    }

    private static void ExecCreateExtrudedSolid3d(
        Database db,
        Transaction tr,
        BlockTableRecord ms,
        AutoCadEditOpDto op,
        string layer,
        List<string> created)
    {
        var plan = CadGeometry3dValidator.ValidateAndComputeExtrusion(
            op.Points,
            op.BaseElevationZ,
            op.ExtrusionHeight,
            op.TaperAngleDeg,
            op.CoordinateSystem);

        using var pl = new Polyline(plan.CleanedProfileVertices.Count);
        for (int i = 0; i < plan.CleanedProfileVertices.Count; i++)
        {
            var pt = plan.CleanedProfileVertices[i];
            pl.AddVertexAt(i, new Point2d(pt.X, pt.Y), 0.0, 0.0, 0.0);
        }
        pl.Closed = true;
        pl.Elevation = plan.BaseElevationZ;

        var curves = new DBObjectCollection { pl };
        using DBObjectCollection regions = Region.CreateFromCurves(curves);
        if (regions.Count == 0 || regions[0] is not Region profileRegion)
        {
            throw new HostExecutionException("SOLID_EXTRUSION_FAILED", "Closed profile did not form a valid 2D region for 3D extrusion.");
        }
        try
        {
            var solid = new Solid3d();
            double taperRad = plan.TaperAngleDeg * (Math.PI / 180.0);
            solid.Extrude(profileRegion, plan.ExtrusionHeight, taperRad);
            if (plan.CoordinateSystem == "UCS")
            {
                Vector3d zDir = db.Ucsxdir.CrossProduct(db.Ucsydir);
                var xform = Matrix3d.AlignCoordinateSystem(
                    Point3d.Origin, Vector3d.XAxis, Vector3d.YAxis, Vector3d.ZAxis,
                    db.Ucsorg, db.Ucsxdir, db.Ucsydir, zDir);
                solid.TransformBy(xform);
            }
            solid.Layer = layer;
            if (op.ColorIndex.HasValue)
            {
                solid.ColorIndex = op.ColorIndex.Value;
            }
            ms.AppendEntity(solid);
            tr.AddNewlyCreatedDBObject(solid, true);
            created.Add(solid.Handle.ToString());
        }
        finally
        {
            foreach (DBObject obj in regions)
            {
                obj.Dispose();
            }
        }
    }
#endif
}

internal static class CadX3MathExtensions
{
    internal static double hypotApprox(double dx, double dy) => Math.Sqrt(dx * dx + dy * dy);
}
