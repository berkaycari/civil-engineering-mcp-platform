using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core.Geometry;

namespace Cemp.AutoCad.Core.Mutation;

public static partial class AutoCadPostconditionVerifier
{
    private static void HandleCadX1ExpectedOp(
        AutoCadEditOpDto op,
        string opLayer,
        Dictionary<string, EntityPostconditionSnapshot> workingEntities,
        IReadOnlyDictionary<string, List<EntityPostconditionSnapshot>>? preBlocks,
        ExpectedPostconditionManifest manifest,
        IReadOnlyList<string> createdHandles,
        ref int createIdx,
        IReadOnlyList<string> modifiedHandles)
    {
        switch (op.Op)
        {
            case "create_point_or_divide":
            {
                List<(double X, double Y, double Z, double TangDeg)> placements = [];
                if (op.Points is { Count: > 0 })
                {
                    foreach (var p in op.Points)
                    {
                        placements.Add((p[0], p[1], p.Length > 2 ? p[2] : 0.0, 0.0));
                    }
                }
                else if (!string.IsNullOrWhiteSpace(op.AlongCurveHandle)
                    && workingEntities.TryGetValue(op.AlongCurveHandle!, out var srcSnap)
                    && TrySnapshotToCurve2d(srcSnap, out var curve) && curve is not null)
                {
                    double elev = srcSnap.Elevation ?? (srcSnap.Start?.Length > 2 ? srcSnap.Start[2] : 0.0);
                    foreach (var (pt, td) in CadGeometry2dSolver.ComputeDivideOrMeasurePoints(curve, op.EqualSegments, op.Spacing))
                    {
                        placements.Add((pt.X, pt.Y, elev, td));
                    }
                }
                else
                {
                    manifest.MissingPostconditions.Add($"create_point_or_divide#{createIdx}");
                    break;
                }

                bool align = op.AlignBlockToTangent ?? false;
                foreach (var (x, y, z, tangDeg) in placements)
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_point_or_divide", out var h)) break;
                    EntityPostconditionSnapshot snap = !string.IsNullOrWhiteSpace(op.BlockName)
                        ? new EntityPostconditionSnapshot
                        {
                            Handle = h, EntityType = "INSERT", Layer = opLayer, ColorIndex = op.ColorIndex, Visible = true,
                            BlockName = op.BlockName, InsertionPoint = [x, y, z], Scale = [1.0, 1.0, 1.0],
                            RotationDeg = align ? tangDeg : 0.0, Normal = [0.0, 0.0, 1.0]
                        }
                        : new EntityPostconditionSnapshot
                        {
                            Handle = h, EntityType = "POINT", Layer = opLayer, ColorIndex = op.ColorIndex, Visible = true,
                            Start = [x, y, z], Normal = [0.0, 0.0, 1.0]
                        };
                    workingEntities[h] = snap;
                    manifest.CreatedEntities.Add(snap);
                }
                break;
            }
            case "create_ellipse":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_ellipse", out var h)) break;
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h, EntityType = "ELLIPSE", Layer = opLayer, ColorIndex = op.ColorIndex, Visible = true,
                    Center = Pad3(op.Center), MajorAxis = Pad3(op.MajorAxis), RadiusRatio = op.RadiusRatio,
                    StartAngleRad = op.StartAngleRad ?? 0.0, EndAngleRad = op.EndAngleRad ?? (2.0 * Math.PI),
                    Normal = [0.0, 0.0, 1.0]
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }
            case "create_spline":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_spline", out var h)) break;
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h, EntityType = "SPLINE", Layer = opLayer, ColorIndex = op.ColorIndex, Visible = true,
                    IsClosed = op.IsClosed ?? false,
                    FitPoints = op.FitPoints?.Select(Pad3).ToList(),
                    ControlPoints = op.ControlPoints?.Select(Pad3).ToList(),
                    Normal = [0.0, 0.0, 1.0]
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }
            case "create_ray_or_xline":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_ray_or_xline", out var h)) break;
                double[] uDir = NormalizeDirection2d(op.DirectionVector, op.AngleDeg);
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h,
                    EntityType = string.Equals(op.SubKind, "ray", StringComparison.OrdinalIgnoreCase) ? "RAY" : "XLINE",
                    Layer = opLayer, ColorIndex = op.ColorIndex, Visible = true,
                    Start = Pad3(op.BasePoint), DirectionVector = uDir, Normal = [0.0, 0.0, 1.0]
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }
            case "create_donut_or_solid2d":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_donut_or_solid2d", out var h)) break;
                if (op.SubKind == "donut")
                {
                    double[] c = Pad3(op.Center);
                    double inner = op.InnerDiameter ?? 0.0, outer = op.OuterDiameter ?? 1.0;
                    double rMid = 0.25 * (inner + outer);
                    double width = 0.5 * (outer - inner);
                    var snap = new EntityPostconditionSnapshot
                    {
                        Handle = h, EntityType = "LWPOLYLINE", Layer = opLayer, ColorIndex = op.ColorIndex, Visible = true,
                        IsClosed = true, Elevation = c[2], ConstantWidth = width, Normal = [0.0, 0.0, 1.0],
                        Vertices =
                        [
                            new PolylineVertexSnapshot { X = c[0] - rMid, Y = c[1], Bulge = 1.0 },
                            new PolylineVertexSnapshot { X = c[0] + rMid, Y = c[1], Bulge = 1.0 }
                        ]
                    };
                    workingEntities[h] = snap;
                    manifest.CreatedEntities.Add(snap);
                }
                else
                {
                    var snap = new EntityPostconditionSnapshot
                    {
                        Handle = h, EntityType = "SOLID", Layer = opLayer, ColorIndex = op.ColorIndex, Visible = true,
                        Corners = op.Corners!.Select(Pad3).ToList(), Normal = [0.0, 0.0, 1.0]
                    };
                    workingEntities[h] = snap;
                    manifest.CreatedEntities.Add(snap);
                }
                break;
            }
            case "create_region_2d":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_region_2d", out var h)) break;
                double? area = null, perim = null;
                if (TryComputeAnalyticalRegion(op.OuterCurveHandles!, op.InnerHoleCurveHandles, workingEntities, out double a, out double p))
                {
                    area = a; perim = p;
                }
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h, EntityType = "REGION", Layer = opLayer, ColorIndex = op.ColorIndex, Visible = true,
                    RegionArea = area, RegionPerimeter = perim, Normal = [0.0, 0.0, 1.0]
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                if (op.KeepSourceCurves == false)
                {
                    foreach (var sh in op.OuterCurveHandles!) manifest.ErasedHandles.Add(sh);
                    if (op.InnerHoleCurveHandles is not null) foreach (var hh in op.InnerHoleCurveHandles) manifest.ErasedHandles.Add(hh);
                }
                break;
            }
            case "trim_curves":
            {
                var cutters = CollectCurves(op.CuttingEdgeHandles, workingEntities);
                var pick = new Pt2(op.PickPoint![0], op.PickPoint[1]);
                foreach (var rawH in op.Handles!)
                {
                    if (!workingEntities.TryGetValue(rawH, out var src) || !TrySnapshotToCurve2d(src, out var c) || c is null)
                    {
                        manifest.MissingPostconditions.Add(rawH);
                        continue;
                    }
                    var res = CadGeometry2dSolver.TrimCurve(c, cutters, pick);
                    switch (res)
                    {
                        case TrimResult.Modified mod:
                            bool sameType = (c is Curve2d.Line && mod.Curve is Curve2d.Line)
                                || (c is Curve2d.Arc && mod.Curve is Curve2d.Arc)
                                || (c is Curve2d.LwPolyline && mod.Curve is Curve2d.LwPolyline);
                            if (sameType)
                            {
                                var updated = ApplyCurveToSnapshot(src, mod.Curve);
                                workingEntities[rawH] = updated;
                                manifest.ModifiedEntities[rawH] = updated;
                            }
                            else
                            {
                                manifest.ErasedHandles.Add(rawH);
                                if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"trim({rawH})", out var nh)) break;
                                var cr = CreateSnapshotFromCurve(nh, mod.Curve, src);
                                workingEntities[nh] = cr;
                                manifest.CreatedEntities.Add(cr);
                            }
                            break;
                        case TrimResult.Split sp:
                            manifest.ErasedHandles.Add(rawH);
                            foreach (var part in sp.Parts)
                            {
                                if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"trim_split({rawH})", out var nh)) break;
                                var cr = CreateSnapshotFromCurve(nh, part, src);
                                workingEntities[nh] = cr;
                                manifest.CreatedEntities.Add(cr);
                            }
                            break;
                        case TrimResult.Erased:
                            manifest.ErasedHandles.Add(rawH);
                            break;
                    }
                }
                break;
            }
            case "extend_curves":
            {
                var bounds = CollectCurves(op.BoundaryEdgeHandles, workingEntities);
                Pt2? pick = op.PickPoint is { Length: >= 2 } ? new Pt2(op.PickPoint[0], op.PickPoint[1]) : null;
                foreach (var rawH in op.Handles!)
                {
                    if (!workingEntities.TryGetValue(rawH, out var src) || !TrySnapshotToCurve2d(src, out var c) || c is null)
                    {
                        manifest.MissingPostconditions.Add(rawH);
                        continue;
                    }
                    var ext = CadGeometry2dSolver.ExtendCurve(c, bounds, op.EndSelector ?? "nearest_to_pick", pick);
                    var updated = ApplyCurveToSnapshot(src, ext);
                    workingEntities[rawH] = updated;
                    manifest.ModifiedEntities[rawH] = updated;
                }
                break;
            }
            case "fillet_curves":
            {
                if (op.Handles!.Count == 1 && string.IsNullOrWhiteSpace(op.SecondHandle))
                {
                    string h = op.Handles[0];
                    if (workingEntities.TryGetValue(h, out var plSnap) && TrySnapshotToCurve2d(plSnap, out var pc) && pc is Curve2d.LwPolyline pl)
                    {
                        var nv = CadGeometry2dSolver.FilletPolyline(pl.Vertices, pl.Closed, op.Radius!.Value);
                        var updated = ApplyCurveToSnapshot(plSnap, new Curve2d.LwPolyline(nv, pl.Closed));
                        workingEntities[h] = updated;
                        manifest.ModifiedEntities[h] = updated;
                    }
                    else
                    {
                        manifest.MissingPostconditions.Add(h);
                    }
                }
                else
                {
                    string h1 = op.Handles[0];
                    string h2 = op.Handles.Count >= 2 ? op.Handles[1] : op.SecondHandle!;
                    if (!workingEntities.TryGetValue(h1, out var s1) || !workingEntities.TryGetValue(h2, out var s2)
                        || !TrySnapshotToCurve2d(s1, out var c1) || !TrySnapshotToCurve2d(s2, out var c2)
                        || c1 is not Curve2d.Line l1 || c2 is not Curve2d.Line l2)
                    {
                        manifest.MissingPostconditions.Add($"{h1},{h2}");
                        break;
                    }
                    Pt2? p1 = op.FirstPickPoint is { Length: >= 2 } ? new Pt2(op.FirstPickPoint[0], op.FirstPickPoint[1]) : null;
                    Pt2? p2 = op.SecondPickPoint is { Length: >= 2 } ? new Pt2(op.SecondPickPoint[0], op.SecondPickPoint[1]) : null;
                    var res = CadGeometry2dSolver.FilletLines(l1.Start, l1.End, l2.Start, l2.End, op.Radius!.Value, op.TrimInputs ?? true, p1, p2);
                    if (res.FirstTrimmed.HasValue)
                    {
                        var u1 = ApplyCurveToSnapshot(s1, new Curve2d.Line(res.FirstTrimmed.Value.Start, res.FirstTrimmed.Value.End));
                        workingEntities[h1] = u1; manifest.ModifiedEntities[h1] = u1;
                    }
                    if (res.SecondTrimmed.HasValue)
                    {
                        var u2 = ApplyCurveToSnapshot(s2, new Curve2d.Line(res.SecondTrimmed.Value.Start, res.SecondTrimmed.Value.End));
                        workingEntities[h2] = u2; manifest.ModifiedEntities[h2] = u2;
                    }
                    if (res.FilletArc is not null && TryNextHandle(createdHandles, ref createIdx, manifest, "fillet_arc", out var ah))
                    {
                        var arcSnap = CreateSnapshotFromCurve(ah, res.FilletArc, s1);
                        workingEntities[ah] = arcSnap; manifest.CreatedEntities.Add(arcSnap);
                    }
                }
                break;
            }
            case "chamfer_curves":
            {
                string h1 = op.Handles![0];
                string h2 = op.Handles.Count >= 2 ? op.Handles[1] : op.SecondHandle!;
                if (!workingEntities.TryGetValue(h1, out var s1) || !workingEntities.TryGetValue(h2, out var s2)
                    || !TrySnapshotToCurve2d(s1, out var c1) || !TrySnapshotToCurve2d(s2, out var c2)
                    || c1 is not Curve2d.Line l1 || c2 is not Curve2d.Line l2)
                {
                    manifest.MissingPostconditions.Add($"{h1},{h2}");
                    break;
                }
                Pt2? p1 = op.FirstPickPoint is { Length: >= 2 } ? new Pt2(op.FirstPickPoint[0], op.FirstPickPoint[1]) : null;
                Pt2? p2 = op.SecondPickPoint is { Length: >= 2 } ? new Pt2(op.SecondPickPoint[0], op.SecondPickPoint[1]) : null;
                var res = CadGeometry2dSolver.ChamferLines(l1.Start, l1.End, l2.Start, l2.End, op.Distance1!.Value, op.Distance2!.Value, op.TrimInputs ?? true, p1, p2);
                if (res.FirstTrimmed.HasValue)
                {
                    var u1 = ApplyCurveToSnapshot(s1, new Curve2d.Line(res.FirstTrimmed.Value.Start, res.FirstTrimmed.Value.End));
                    workingEntities[h1] = u1; manifest.ModifiedEntities[h1] = u1;
                }
                if (res.SecondTrimmed.HasValue)
                {
                    var u2 = ApplyCurveToSnapshot(s2, new Curve2d.Line(res.SecondTrimmed.Value.Start, res.SecondTrimmed.Value.End));
                    workingEntities[h2] = u2; manifest.ModifiedEntities[h2] = u2;
                }
                if (TryNextHandle(createdHandles, ref createIdx, manifest, "chamfer_line", out var ch))
                {
                    var lineSnap = CreateSnapshotFromCurve(ch, new Curve2d.Line(res.ChamferLine.Start, res.ChamferLine.End), s1);
                    workingEntities[ch] = lineSnap; manifest.CreatedEntities.Add(lineSnap);
                }
                break;
            }
            case "join_curves":
            {
                var curves = CollectCurves(op.Handles, workingEntities);
                var template = workingEntities[op.Handles![0]];
                if (!string.IsNullOrWhiteSpace(op.TargetLayer))
                {
                    template = template.Clone();
                    template.Layer = op.TargetLayer!;
                }
                var (verts, closed) = CadGeometry2dSolver.JoinCurvesToPolyline(curves, op.FuzzTolerance ?? 1e-4);
                foreach (var h in op.Handles) manifest.ErasedHandles.Add(h);
                if (TryNextHandle(createdHandles, ref createIdx, manifest, "join_curves", out var jh))
                {
                    var jSnap = CreateSnapshotFromCurve(jh, new Curve2d.LwPolyline(verts, closed), template);
                    workingEntities[jh] = jSnap; manifest.CreatedEntities.Add(jSnap);
                }
                break;
            }
            case "break_or_split_curve":
            {
                var p1 = new Pt2(op.Point1![0], op.Point1[1]);
                Pt2? p2 = op.Point2 is { Length: >= 2 } ? new Pt2(op.Point2[0], op.Point2[1]) : null;
                foreach (var h in op.Handles!)
                {
                    if (!workingEntities.TryGetValue(h, out var src) || !TrySnapshotToCurve2d(src, out var c) || c is null)
                    {
                        manifest.MissingPostconditions.Add(h);
                        continue;
                    }
                    manifest.ErasedHandles.Add(h);
                    foreach (var piece in CadGeometry2dSolver.BreakCurve(c, p1, p2))
                    {
                        if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"break({h})", out var nh)) break;
                        var pSnap = CreateSnapshotFromCurve(nh, piece, src);
                        workingEntities[nh] = pSnap; manifest.CreatedEntities.Add(pSnap);
                    }
                }
                break;
            }
            case "explode_entities":
            {
                bool convAttr = op.ConvertAttributesToText ?? false;
                bool eraseSrc = op.EraseSource ?? true;
                foreach (var h in op.Handles!)
                {
                    if (!workingEntities.TryGetValue(h, out var src))
                    {
                        manifest.MissingPostconditions.Add(h);
                        continue;
                    }
                    if (src.EntityType == "LWPOLYLINE" && src.Vertices is { Count: >= 2 })
                    {
                        var verts = src.Vertices.Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList();
                        foreach (var seg in CadGeometry2dSolver.PolylineToAtomicCurves(verts, src.IsClosed ?? false))
                        {
                            if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"explode({h})", out var nh)) break;
                            var cs = CreateSnapshotFromCurve(nh, seg, src);
                            workingEntities[nh] = cs; manifest.CreatedEntities.Add(cs);
                        }
                    }
                    else if (src.EntityType == "SOLID" && src.Corners is { Count: >= 3 })
                    {
                        for (int i = 0; i < src.Corners.Count; i++)
                        {
                            if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"explode_solid({h})", out var nh)) break;
                            var a = src.Corners[i]; var b = src.Corners[(i + 1) % src.Corners.Count];
                            var ls = CreateSnapshotFromCurve(nh, new Curve2d.Line(new Pt2(a[0], a[1]), new Pt2(b[0], b[1])), src);
                            workingEntities[nh] = ls; manifest.CreatedEntities.Add(ls);
                        }
                    }
                    else if (src.EntityType == "INSERT" && !string.IsNullOrWhiteSpace(src.BlockName)
                        && preBlocks is not null && preBlocks.TryGetValue(src.BlockName!, out var children))
                    {
                        foreach (var child in children)
                        {
                            if (child.EntityType == "ATTDEF") continue;
                            if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"explode_insert({h})", out var nh)) break;
                            var placed = TransformBlockChildSnapshot(child, src, nh);
                            workingEntities[nh] = placed; manifest.CreatedEntities.Add(placed);
                        }
                        if (convAttr && src.AttributeEntities is { Count: > 0 })
                        {
                            foreach (var att in src.AttributeEntities)
                            {
                                if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"explode_attr({h})", out var nh)) break;
                                var tSnap = new EntityPostconditionSnapshot
                                {
                                    Handle = nh, EntityType = "TEXT", Layer = src.Layer, ColorIndex = src.ColorIndex, Visible = true,
                                    TextPosition = att.TextPosition?.ToArray() ?? src.InsertionPoint?.ToArray() ?? [0.0, 0.0, 0.0],
                                    TextValue = att.TextValue ?? string.Empty,
                                    TextHeight = att.TextHeight ?? childTextHeightOrDefault(children, att.Handle),
                                    RotationDeg = att.RotationDeg ?? 0.0,
                                    Normal = [0.0, 0.0, 1.0]
                                };
                                workingEntities[nh] = tSnap; manifest.CreatedEntities.Add(tSnap);
                            }
                        }
                    }
                    else
                    {
                        manifest.MissingPostconditions.Add($"explode_unsupported({h})");
                    }
                    if (eraseSrc) manifest.ErasedHandles.Add(h);
                }
                break;
            }
            case "polyline_edit_vertices":
            {
                foreach (var h in op.Handles!)
                {
                    if (!workingEntities.TryGetValue(h, out var src) || src.EntityType != "LWPOLYLINE")
                    {
                        manifest.MissingPostconditions.Add(h);
                        continue;
                    }
                    var dst = src.Clone();
                    dst.Vertices ??= [];
                    switch (op.SubAction)
                    {
                        case "replace_vertices":
                            dst.Vertices = op.Vertices!.Select(v => new PolylineVertexSnapshot { X = v.X, Y = v.Y, Bulge = v.Bulge ?? 0.0 }).ToList();
                            break;
                        case "insert_vertex":
                        {
                            int idx = Math.Clamp(op.VertexIndex ?? dst.Vertices.Count, 0, dst.Vertices.Count);
                            dst.Vertices.Insert(idx, new PolylineVertexSnapshot { X = op.Point1![0], Y = op.Point1[1], Bulge = op.Bulge ?? 0.0 });
                            break;
                        }
                        case "remove_vertex":
                            dst.Vertices.RemoveAt(op.VertexIndex!.Value);
                            break;
                        case "move_vertex":
                        {
                            var mv = dst.Vertices[op.VertexIndex!.Value];
                            mv.X = op.Point1![0]; mv.Y = op.Point1[1];
                            if (op.Bulge.HasValue) mv.Bulge = op.Bulge.Value;
                            break;
                        }
                        case "set_closed":
                            dst.IsClosed = op.IsClosed!.Value;
                            break;
                        case "reverse":
                        {
                            var cur = dst.Vertices.Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList();
                            dst.Vertices = CadGeometry2dSolver.ReversePolylineVertices(cur)
                                .Select(v => new PolylineVertexSnapshot { X = v.X, Y = v.Y, Bulge = v.Bulge }).ToList();
                            break;
                        }
                        case "simplify":
                        {
                            var cur = dst.Vertices.Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList();
                            dst.Vertices = CadGeometry2dSolver.SimplifyPolylineRdp(cur, dst.IsClosed ?? false, op.SimplifyTolerance ?? 0.001)
                                .Select(v => new PolylineVertexSnapshot { X = v.X, Y = v.Y, Bulge = v.Bulge }).ToList();
                            break;
                        }
                        case "set_constant_width":
                            dst.ConstantWidth = op.ConstantWidth!.Value;
                            break;
                    }
                    workingEntities[h] = dst;
                    manifest.ModifiedEntities[h] = dst;
                }
                break;
            }
            case "array_entities":
            {
                if (op.ArrayKind == "rectangular")
                {
                    foreach (var (dx, dy) in CadGeometry2dSolver.ComputeRectangularArrayOffsets(op.Rows ?? 1, op.Columns ?? 1, op.RowSpacing ?? 0.0, op.ColumnSpacing ?? 0.0, op.GridAngleDeg ?? 0.0))
                    {
                        foreach (var rawH in op.Handles!)
                        {
                            if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"array_rect({rawH})", out var nh)) break;
                            if (!workingEntities.TryGetValue(rawH, out var src)) { manifest.MissingPostconditions.Add(rawH); continue; }
                            var cl = ApplyMove(src, [dx, dy, 0.0]);
                            cl.Handle = nh;
                            workingEntities[nh] = cl; manifest.CreatedEntities.Add(cl);
                        }
                    }
                }
                else
                {
                    double[] c = Pad3(op.Center);
                    bool rotItems = op.RotateItems ?? true;
                    foreach (var (orbitDeg, itemRotDeg) in CadGeometry2dSolver.ComputePolarArrayAngles(op.ItemCount ?? 2, op.FillAngleDeg ?? 360.0, rotItems))
                    {
                        foreach (var rawH in op.Handles!)
                        {
                            if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"array_polar({rawH})", out var nh)) break;
                            if (!workingEntities.TryGetValue(rawH, out var src)) { manifest.MissingPostconditions.Add(rawH); continue; }
                            EntityPostconditionSnapshot cl;
                            if (rotItems)
                            {
                                cl = ApplyRotate(src, c, itemRotDeg);
                            }
                            else
                            {
                                var (ax, ay) = SnapshotAnchorXy(src);
                                double rad = orbitDeg * (Math.PI / 180.0);
                                double rx = ax - c[0], ry = ay - c[1];
                                double nx = c[0] + rx * Math.Cos(rad) - ry * Math.Sin(rad);
                                double ny = c[1] + rx * Math.Sin(rad) + ry * Math.Cos(rad);
                                cl = ApplyMove(src, [nx - ax, ny - ay, 0.0]);
                            }
                            cl.Handle = nh;
                            workingEntities[nh] = cl; manifest.CreatedEntities.Add(cl);
                        }
                    }
                }
                break;
            }
            case "overkill_and_snap_endpoints":
            {
                double dupTol = op.Tolerance ?? 1e-4;
                bool mergeCol = op.MergeCollinearOverlaps ?? true;
                bool snapGaps = op.SnapMicroGaps ?? true;
                double maxGap = op.MaxSnapGap ?? 0.01;
                var candSet = op.Handles is not null ? new HashSet<string>(op.Handles, StringComparer.OrdinalIgnoreCase) : null;
                var auditList = new List<AuditEntityInput>();
                foreach (var kv in workingEntities)
                {
                    if (candSet is not null && !candSet.Contains(kv.Key)) continue;
                    if (candSet is null && !string.IsNullOrWhiteSpace(op.Layer) && !string.Equals(kv.Value.Layer, op.Layer, StringComparison.OrdinalIgnoreCase)) continue;
                    TrySnapshotToCurve2d(kv.Value, out var curve);
                    auditList.Add(new AuditEntityInput { Handle = kv.Key, Layer = kv.Value.Layer, EntityType = kv.Value.EntityType, Curve = curve });
                }

                var rep = CadGeometry2dSolver.AuditTopology(auditList, dupTol, 0.0, maxGap, 0.0, false, int.MaxValue);
                var erasedHere = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach (var dh in rep.DuplicateEraseHandles)
                {
                    manifest.ErasedHandles.Add(dh);
                    erasedHere.Add(dh);
                }
                if (mergeCol)
                {
                    foreach (var plan in rep.CollinearMergePlans)
                    {
                        if (plan.EraseHandles.Any(erasedHere.Contains)) continue;
                        var tmpl = workingEntities[plan.EraseHandles[0]];
                        foreach (var eh in plan.EraseHandles) { manifest.ErasedHandles.Add(eh); erasedHere.Add(eh); }
                        if (!TryNextHandle(createdHandles, ref createIdx, manifest, "overkill_merge", out var mh)) break;
                        var mSnap = CreateSnapshotFromCurve(mh, new Curve2d.Line(plan.ReplacementStart, plan.ReplacementEnd), tmpl);
                        workingEntities[mh] = mSnap; manifest.CreatedEntities.Add(mSnap);
                    }
                }
                if (snapGaps)
                {
                    var endpoints = new List<(string Handle, int Slot, Pt2 Pt)>();
                    foreach (var kv in workingEntities)
                    {
                        if (erasedHere.Contains(kv.Key)) continue;
                        if (candSet is not null && !candSet.Contains(kv.Key) && !createdHandles.Contains(kv.Key)) continue;
                        if (candSet is null && !string.IsNullOrWhiteSpace(op.Layer) && !string.Equals(kv.Value.Layer, op.Layer, StringComparison.OrdinalIgnoreCase)) continue;
                        if (kv.Value.EntityType == "LINE" && kv.Value.Start is not null && kv.Value.End is not null)
                        {
                            endpoints.Add((kv.Key, 0, new Pt2(kv.Value.Start[0], kv.Value.Start[1])));
                            endpoints.Add((kv.Key, 1, new Pt2(kv.Value.End[0], kv.Value.End[1])));
                        }
                        else if (kv.Value.EntityType == "LWPOLYLINE" && kv.Value.IsClosed == false && kv.Value.Vertices is { Count: >= 2 })
                        {
                            endpoints.Add((kv.Key, 2, new Pt2(kv.Value.Vertices[0].X, kv.Value.Vertices[0].Y)));
                            endpoints.Add((kv.Key, 3, new Pt2(kv.Value.Vertices[^1].X, kv.Value.Vertices[^1].Y)));
                        }
                    }
                    bool[] vis = new bool[endpoints.Count];
                    for (int i = 0; i < endpoints.Count; i++)
                    {
                        if (vis[i]) continue;
                        vis[i] = true;
                        var stack = new Stack<int>(); stack.Push(i);
                        var cluster = new List<int> { i };
                        while (stack.Count > 0)
                        {
                            int u = stack.Pop();
                            for (int v = 0; v < endpoints.Count; v++)
                            {
                                if (!vis[v] && endpoints[u].Pt.Dist(endpoints[v].Pt) <= maxGap)
                                {
                                    vis[v] = true; stack.Push(v); cluster.Add(v);
                                }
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
                            var dst = workingEntities[eh].Clone();
                            if (slot == 0 && dst.Start is not null) dst.Start = [cx, cy, dst.Start.Length > 2 ? dst.Start[2] : 0.0];
                            else if (slot == 1 && dst.End is not null) dst.End = [cx, cy, dst.End.Length > 2 ? dst.End[2] : 0.0];
                            else if (slot == 2 && dst.Vertices is { Count: > 0 }) { dst.Vertices[0].X = cx; dst.Vertices[0].Y = cy; }
                            else if (slot == 3 && dst.Vertices is { Count: > 0 }) { dst.Vertices[^1].X = cx; dst.Vertices[^1].Y = cy; }
                            workingEntities[eh] = dst;
                            if (!createdHandles.Contains(eh)) manifest.ModifiedEntities[eh] = dst;
                        }
                    }
                }
                // If drawing was completely clean (0 edits/deletes), record live clean-entity postconditions!
                if (manifest.CreatedEntities.Count == 0 && manifest.ModifiedEntities.Count == 0 && manifest.ErasedHandles.Count == 0)
                {
                    foreach (var ae in auditList) manifest.VerifiedCleanHandles.Add(ae.Handle);
                }
                break;
            }
            default:
                AutoCadPostconditionVerifier.HandleCadX3ExpectedOp(
                    op,
                    opLayer,
                    workingEntities,
                    manifest,
                    createdHandles,
                    ref createIdx,
                    modifiedHandles);
                break;
        }
    }

    private static double childTextHeightOrDefault(List<EntityPostconditionSnapshot> children, string tag)
    {
        var att = children.FirstOrDefault(c => c.EntityType == "ATTDEF" && c.TextHeight.HasValue);
        return att?.TextHeight ?? 0.2;
    }

    private static double[] NormalizeDirection2d(double[]? dir, double? angleDeg)
    {
        if (dir is { Length: >= 2 })
        {
            double dz = dir.Length > 2 ? dir[2] : 0.0;
            double len = Math.Sqrt(dir[0] * dir[0] + dir[1] * dir[1] + dz * dz);
            return [dir[0] / len, dir[1] / len, dz / len];
        }
        double rad = (angleDeg ?? 0.0) * (Math.PI / 180.0);
        return [Math.Cos(rad), Math.Sin(rad), 0.0];
    }

    private static List<Curve2d> CollectCurves(IReadOnlyList<string>? handles, IReadOnlyDictionary<string, EntityPostconditionSnapshot> entities)
    {
        var outList = new List<Curve2d>();
        if (handles is null) return outList;
        foreach (var h in handles)
        {
            if (entities.TryGetValue(h, out var s) && TrySnapshotToCurve2d(s, out var c) && c is not null)
            {
                outList.Add(c);
            }
        }
        return outList;
    }

    private static bool TrySnapshotToCurve2d(EntityPostconditionSnapshot s, out Curve2d? curve)
    {
        curve = null;
        switch (s.EntityType.ToUpperInvariant())
        {
            case "LINE" when s.Start is { Length: >= 2 } && s.End is { Length: >= 2 }:
                curve = new Curve2d.Line(new Pt2(s.Start[0], s.Start[1]), new Pt2(s.End[0], s.End[1]));
                return true;
            case "CIRCLE" when s.Center is { Length: >= 2 } && s.Radius.HasValue:
                curve = new Curve2d.Circle(new Pt2(s.Center[0], s.Center[1]), s.Radius.Value);
                return true;
            case "ARC" when s.Center is { Length: >= 2 } && s.Radius.HasValue && s.StartAngleRad.HasValue && s.EndAngleRad.HasValue:
                curve = new Curve2d.Arc(new Pt2(s.Center[0], s.Center[1]), s.Radius.Value, s.StartAngleRad.Value, s.EndAngleRad.Value);
                return true;
            case "LWPOLYLINE" when s.Vertices is { Count: >= 2 }:
                curve = new Curve2d.LwPolyline(s.Vertices.Select(v => new Vertex2d(v.X, v.Y, v.Bulge)).ToList(), s.IsClosed ?? false);
                return true;
            default:
                return false;
        }
    }

    private static EntityPostconditionSnapshot ApplyCurveToSnapshot(EntityPostconditionSnapshot src, Curve2d c)
    {
        var dst = src.Clone();
        double z = src.Start?.Length > 2 ? src.Start[2] : (src.Center?.Length > 2 ? src.Center[2] : (src.Elevation ?? 0.0));
        switch (c)
        {
            case Curve2d.Line l:
                dst.Start = [l.Start.X, l.Start.Y, z];
                dst.End = [l.End.X, l.End.Y, z];
                break;
            case Curve2d.Arc a:
                dst.Center = [a.Center.X, a.Center.Y, z];
                dst.Radius = a.Radius;
                dst.StartAngleRad = a.StartAngleRad;
                dst.EndAngleRad = a.EndAngleRad;
                break;
            case Curve2d.LwPolyline p:
                dst.IsClosed = p.Closed;
                dst.Vertices = p.Vertices.Select(v => new PolylineVertexSnapshot { X = v.X, Y = v.Y, Bulge = v.Bulge }).ToList();
                break;
        }
        return dst;
    }

    private static EntityPostconditionSnapshot CreateSnapshotFromCurve(string handle, Curve2d c, EntityPostconditionSnapshot tmpl)
    {
        double z = tmpl.Start?.Length > 2 ? tmpl.Start[2] : (tmpl.Center?.Length > 2 ? tmpl.Center[2] : (tmpl.Elevation ?? 0.0));
        var s = new EntityPostconditionSnapshot
        {
            Handle = handle,
            Layer = tmpl.Layer,
            ColorIndex = tmpl.ColorIndex,
            Visible = true,
            Normal = tmpl.Normal?.ToArray() ?? [0.0, 0.0, 1.0]
        };
        switch (c)
        {
            case Curve2d.Line l:
                s.EntityType = "LINE"; s.Start = [l.Start.X, l.Start.Y, z]; s.End = [l.End.X, l.End.Y, z]; break;
            case Curve2d.Arc a:
                s.EntityType = "ARC"; s.Center = [a.Center.X, a.Center.Y, z]; s.Radius = a.Radius; s.StartAngleRad = a.StartAngleRad; s.EndAngleRad = a.EndAngleRad; break;
            case Curve2d.LwPolyline p:
                s.EntityType = "LWPOLYLINE"; s.IsClosed = p.Closed; s.Elevation = z;
                s.Vertices = p.Vertices.Select(v => new PolylineVertexSnapshot { X = v.X, Y = v.Y, Bulge = v.Bulge }).ToList();
                break;
        }
        return s;
    }

    private static EntityPostconditionSnapshot TransformBlockChildSnapshot(
        EntityPostconditionSnapshot child,
        EntityPostconditionSnapshot insert,
        string newHandle)
    {
        double sx = insert.Scale?.Length > 0 ? insert.Scale[0] : 1.0;
        var scaled = Math.Abs(sx - 1.0) > 1e-9 ? ApplyScale(child, [0.0, 0.0, 0.0], sx) : child.Clone();
        var rotated = Math.Abs(insert.RotationDeg ?? 0.0) > 1e-9 ? ApplyRotate(scaled, [0.0, 0.0, 0.0], insert.RotationDeg!.Value) : scaled;
        double[] insPt = insert.InsertionPoint ?? [0.0, 0.0, 0.0];
        var placed = ApplyMove(rotated, insPt);
        placed.Handle = newHandle;
        if (string.Equals(placed.Layer, "0", StringComparison.OrdinalIgnoreCase)) placed.Layer = insert.Layer;
        return placed;
    }

    private static (double X, double Y) SnapshotAnchorXy(EntityPostconditionSnapshot s) => s.EntityType.ToUpperInvariant() switch
    {
        "LINE" when s.Start is not null && s.End is not null => (0.5 * (s.Start[0] + s.End[0]), 0.5 * (s.Start[1] + s.End[1])),
        "CIRCLE" or "ARC" or "ELLIPSE" when s.Center is not null => (s.Center[0], s.Center[1]),
        "POINT" or "RAY" or "XLINE" when s.Start is not null => (s.Start[0], s.Start[1]),
        "INSERT" when s.InsertionPoint is not null => (s.InsertionPoint[0], s.InsertionPoint[1]),
        "LWPOLYLINE" when s.Vertices is { Count: > 0 } => (s.Vertices.Average(v => v.X), s.Vertices.Average(v => v.Y)),
        _ => (0.0, 0.0)
    };

    private static bool TryComputeAnalyticalRegion(
        List<string> outerHandles,
        List<string>? holeHandles,
        IReadOnlyDictionary<string, EntityPostconditionSnapshot> entities,
        out double area,
        out double perim)
    {
        area = 0.0; perim = 0.0;
        if (outerHandles.Count != 1 || !entities.TryGetValue(outerHandles[0], out var oSnap) || !TrySnapshotToCurve2d(oSnap, out var oCurve) || oCurve is null)
            return false;
        var outerAp = CadGeometry2dSolver.TryComputeClosedLoopAreaAndPerimeter(oCurve);
        if (!outerAp.HasValue) return false;
        area = outerAp.Value.Area;
        perim = outerAp.Value.Perimeter;
        if (holeHandles is not null)
        {
            foreach (var hh in holeHandles)
            {
                if (!entities.TryGetValue(hh, out var hSnap) || !TrySnapshotToCurve2d(hSnap, out var hCurve) || hCurve is null)
                    return false;
                var hAp = CadGeometry2dSolver.TryComputeClosedLoopAreaAndPerimeter(hCurve);
                if (!hAp.HasValue) return false;
                area -= hAp.Value.Area;
                perim += hAp.Value.Perimeter;
            }
        }
        return area > 0.0;
    }
}
