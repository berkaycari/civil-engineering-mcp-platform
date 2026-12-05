using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core.Geometry;

namespace Cemp.AutoCad.Core.Mutation;

public static partial class AutoCadPostconditionVerifier
{
    public static string ComputeSelectionHandlesSha256(IEnumerable<string> handles)
    {
        var sorted = handles
            .Where(h => !string.IsNullOrWhiteSpace(h))
            .Select(h => h.Trim())
            .Distinct(StringComparer.OrdinalIgnoreCase)
            .OrderBy(h => h, StringComparer.OrdinalIgnoreCase)
            .ToList();
        string joined = string.Join("\n", sorted);
        byte[] hash = SHA256.HashData(Encoding.UTF8.GetBytes(joined));
        return Convert.ToHexString(hash).ToLowerInvariant();
    }

    public static bool MatchesGlob(string pattern, string input)
    {
        if (string.IsNullOrEmpty(pattern) || pattern == "*") return true;
        string regex = "^" + Regex.Escape(pattern).Replace("\\*", ".*").Replace("\\?", ".") + "$";
        return Regex.IsMatch(input ?? string.Empty, regex, RegexOptions.IgnoreCase);
    }

    public static string StripMTextInlineFormatting(string raw)
    {
        if (string.IsNullOrEmpty(raw)) return string.Empty;
        string s = raw.Replace("\\P", " ").Replace("\\~", " ").Replace("\\pql;", "").Replace("\\pqr;", "").Replace("\\pqc;", "");
        s = Regex.Replace(s, @"\\[fFhHwWcCtTaAqQoOlLkK][^;]*;", "");
        s = Regex.Replace(s, @"\\S([^;]*);", "$1");
        s = s.Replace("{", "").Replace("}", "");
        return s;
    }

    public static string ApplyTextTransform(
        string original,
        bool isMtext,
        string? findPattern,
        string? replaceWith,
        bool isRegex,
        bool caseSensitive,
        bool stripMtextFormatting,
        bool trimWhitespace)
    {
        string value = original ?? string.Empty;
        if (isMtext && stripMtextFormatting)
        {
            value = StripMTextInlineFormatting(value);
        }
        if (!string.IsNullOrEmpty(findPattern))
        {
            string repl = replaceWith ?? string.Empty;
            if (isRegex)
            {
                var opts = caseSensitive ? RegexOptions.None : RegexOptions.IgnoreCase;
                value = Regex.Replace(value, findPattern, repl, opts);
            }
            else
            {
                var cmp = caseSensitive ? StringComparison.Ordinal : StringComparison.OrdinalIgnoreCase;
                value = value.Replace(findPattern, repl, cmp);
            }
        }
        if (trimWhitespace)
        {
            value = Regex.Replace(value.Trim(), @"\s+", " ");
        }
        return value;
    }

    public static bool SnapshotMatchesSelectionFilter(
        EntityPostconditionSnapshot s,
        AutoCadSelectionFilterDto f,
        IReadOnlyDictionary<string, LayerPostconditionSnapshot>? layers = null)
    {
        string mode = f.Mode ?? "by_visual_properties";
        if (f.ExcludeLockedLayers == true && layers is not null && layers.TryGetValue(s.Layer, out var lm) && lm.IsLocked)
            return false;
        if (!string.IsNullOrWhiteSpace(f.LayerGlob) && !MatchesGlob(f.LayerGlob!, s.Layer))
            return false;
        if (f.LayerFilter is { Count: > 0 } && !f.LayerFilter.Contains(s.Layer, StringComparer.OrdinalIgnoreCase))
            return false;
        if (f.EntityTypes is { Count: > 0 } && !f.EntityTypes.Contains(s.EntityType, StringComparer.OrdinalIgnoreCase))
            return false;
        if (f.ColorIndex.HasValue && s.ColorIndex != f.ColorIndex.Value)
            return false;
        if (f.IsColorBylayer.HasValue)
        {
            bool isBl = s.ColorIndex is null or 256;
            if (isBl != f.IsColorBylayer.Value) return false;
        }
        if (!string.IsNullOrWhiteSpace(f.Linetype) && !string.Equals(s.Linetype ?? "ByLayer", f.Linetype, StringComparison.OrdinalIgnoreCase))
            return false;
        if (f.IsLinetypeBylayer.HasValue)
        {
            bool isBl = string.IsNullOrWhiteSpace(s.Linetype) || string.Equals(s.Linetype, "ByLayer", StringComparison.OrdinalIgnoreCase);
            if (isBl != f.IsLinetypeBylayer.Value) return false;
        }
        if (f.Lineweight.HasValue && s.LineweightHundredthsMm != f.Lineweight.Value)
            return false;
        if (f.IsLineweightBylayer.HasValue)
        {
            bool isBl = s.LineweightHundredthsMm is null or -1;
            if (isBl != f.IsLineweightBylayer.Value) return false;
        }
        if (f.HasAnyBylayerOverride.HasValue)
        {
            bool hasOvr = (s.ColorIndex is not null and not 256)
                || (!string.IsNullOrWhiteSpace(s.Linetype) && !string.Equals(s.Linetype, "ByLayer", StringComparison.OrdinalIgnoreCase))
                || (s.LineweightHundredthsMm is not null and not -1);
            if (hasOvr != f.HasAnyBylayerOverride.Value) return false;
        }
        if (f.IsClosed.HasValue)
        {
            bool closed = s.EntityType == "CIRCLE" || (s.IsClosed ?? false);
            if (closed != f.IsClosed.Value) return false;
        }
        if (f.Visible.HasValue && (s.Visible ?? true) != f.Visible.Value)
            return false;
        if (!string.IsNullOrEmpty(f.TextRegex))
        {
            if (s.TextValue is null || !Regex.IsMatch(s.TextValue, f.TextRegex)) return false;
        }
        if (!string.IsNullOrWhiteSpace(f.TextStyle) && !string.Equals(s.TextStyleName, f.TextStyle, StringComparison.OrdinalIgnoreCase))
            return false;
        if (f.MinTextHeight.HasValue && (!s.TextHeight.HasValue || s.TextHeight.Value < f.MinTextHeight.Value - 1e-6))
            return false;
        if (f.MaxTextHeight.HasValue && (!s.TextHeight.HasValue || s.TextHeight.Value > f.MaxTextHeight.Value + 1e-6))
            return false;
        if (!string.IsNullOrWhiteSpace(f.DimensionSubtype) && !string.Equals(s.DimensionSubtype, f.DimensionSubtype, StringComparison.OrdinalIgnoreCase))
            return false;
        if (f.MinDimensionMeasurement.HasValue && (!s.DimensionMeasurement.HasValue || s.DimensionMeasurement.Value < f.MinDimensionMeasurement.Value - 1e-6))
            return false;
        if (f.MaxDimensionMeasurement.HasValue && (!s.DimensionMeasurement.HasValue || s.DimensionMeasurement.Value > f.MaxDimensionMeasurement.Value + 1e-6))
            return false;
        if (f.IsDimensionOverridden.HasValue)
        {
            bool isOvr = s.EntityType == "DIMENSION" && !string.IsNullOrEmpty(s.TextValue);
            if (isOvr != f.IsDimensionOverridden.Value) return false;
        }
        if (!string.IsNullOrWhiteSpace(f.BlockNameGlob) && (s.BlockName is null || !MatchesGlob(f.BlockNameGlob!, s.BlockName)))
            return false;
        if (f.AttributePredicates is { Count: > 0 })
        {
            if (s.Attributes is null) return false;
            foreach (var kv in f.AttributePredicates)
            {
                if (!s.Attributes.TryGetValue(kv.Key, out var actual) || !string.Equals(actual, kv.Value, StringComparison.OrdinalIgnoreCase))
                    return false;
            }
        }

        if (mode is "window" or "crossing_window" or "window_polygon" or "crossing_polygon")
        {
            if (!TrySnapshotToCurve2d(s, out var curve) || curve is null)
            {
                if (s.BboxMin is not null && s.BboxMax is not null)
                {
                    curve = new Curve2d.LwPolyline(
                    [
                        new Vertex2d(s.BboxMin[0], s.BboxMin[1], 0),
                        new Vertex2d(s.BboxMax[0], s.BboxMin[1], 0),
                        new Vertex2d(s.BboxMax[0], s.BboxMax[1], 0),
                        new Vertex2d(s.BboxMin[0], s.BboxMax[1], 0)
                    ], true);
                }
                else
                {
                    return false;
                }
            }
            if (mode is "window" or "crossing_window")
            {
                var (inside, crosses) = CadGeometry2dSolver.CurveInWindow(curve, new Pt2(f.MinPt![0], f.MinPt[1]), new Pt2(f.MaxPt![0], f.MaxPt[1]));
                return mode == "window" ? inside : (inside || crosses);
            }
            var poly = f.PolygonVertices!.Select(p => new Pt2(p[0], p[1])).ToList();
            if (mode == "crossing_polygon" && f.IsFence == true)
            {
                return CadGeometry2dSolver.CurveFenceIntersections(curve, poly).Count > 0;
            }
            var (pIn, pCross) = CadGeometry2dSolver.CurveInPolygon(curve, poly);
            return mode == "window_polygon" ? pIn : (pIn || pCross);
        }

        return true;
    }

    internal static void HandleCadX3ExpectedOp(
        AutoCadEditOpDto op,
        string opLayer,
        Dictionary<string, EntityPostconditionSnapshot> workingEntities,
        ExpectedPostconditionManifest manifest,
        IReadOnlyList<string> createdHandles,
        ref int createIdx,
        IReadOnlyList<string> modifiedHandles)
    {
        switch (op.Op)
        {
            case "modify_where":
            {
                var matched = workingEntities
                    .Where(kv => !manifest.ErasedHandles.Contains(kv.Key) && SnapshotMatchesSelectionFilter(kv.Value, op.WhereFilter!))
                    .Select(kv => kv.Key)
                    .OrderBy(h => h, StringComparer.OrdinalIgnoreCase)
                    .ToList();
                var act = op.SetAction!;
                foreach (var h in matched)
                {
                    if (act.Erase == true)
                    {
                        manifest.ErasedHandles.Add(h);
                        workingEntities.Remove(h);
                        continue;
                    }
                    var updated = workingEntities[h].Clone();
                    if (!string.IsNullOrWhiteSpace(act.TargetLayer)) updated.Layer = act.TargetLayer!;
                    if (act.ResetBylayer == true)
                    {
                        updated.ColorIndex = 256;
                        updated.Linetype = "ByLayer";
                        updated.LineweightHundredthsMm = -1;
                    }
                    if (act.ColorIndex.HasValue) updated.ColorIndex = act.ColorIndex.Value;
                    if (!string.IsNullOrWhiteSpace(act.Linetype)) updated.Linetype = act.Linetype!;
                    if (act.Lineweight.HasValue) updated.LineweightHundredthsMm = act.Lineweight.Value;
                    workingEntities[h] = updated;
                    manifest.ModifiedEntities[h] = updated;
                }
                if (matched.Count == 0 && op.ExpectedMatchCount == 0)
                {
                    manifest.ExtraVerifiedChecks++;
                }
                break;
            }

            case "create_wipeout":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_wipeout", out var h)) break;
                var pts = ExtractBoundaryXyPoints(op);
                double minX = pts.Min(p => p.X), minY = pts.Min(p => p.Y);
                double maxX = pts.Max(p => p.X), maxY = pts.Max(p => p.Y);
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h,
                    EntityType = "WIPEOUT",
                    Layer = opLayer,
                    ColorIndex = op.ColorIndex,
                    Visible = true,
                    Normal = [0.0, 0.0, 1.0],
                    BboxMin = [minX, minY, 0.0],
                    BboxMax = [maxX, maxY, 0.0]
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }

            case "create_revision_cloud":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_revision_cloud", out var h)) break;
                var bPts = ExtractBoundaryXyPoints(op);
                var cloudVerts = CadGeometry2dSolver.GenerateRevisionCloudVertices(bPts, op.ArcChordLength!.Value);
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h,
                    EntityType = "LWPOLYLINE",
                    Layer = opLayer,
                    ColorIndex = op.ColorIndex,
                    Visible = true,
                    Normal = [0.0, 0.0, 1.0],
                    Elevation = 0.0,
                    IsClosed = true,
                    Vertices = cloudVerts.Select(v => new PolylineVertexSnapshot { X = v.X, Y = v.Y, Bulge = v.Bulge }).ToList()
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);

                if (!string.IsNullOrWhiteSpace(op.RevisionTagText))
                {
                    double tx = op.TagPosition is { Length: >= 2 } ? op.TagPosition[0] : bPts.Average(p => p.X);
                    double ty = op.TagPosition is { Length: >= 2 } ? op.TagPosition[1] : bPts.Average(p => p.Y);
                    double tz = op.TagPosition is { Length: > 2 } ? op.TagPosition[2] : 0.0;
                    double r = Math.Max(op.ArcChordLength!.Value * 0.6, 0.25);
                    if (TryNextHandle(createdHandles, ref createIdx, manifest, "revcloud_delta", out var dh))
                    {
                        var dSnap = new EntityPostconditionSnapshot
                        {
                            Handle = dh,
                            EntityType = "LWPOLYLINE",
                            Layer = opLayer,
                            ColorIndex = op.ColorIndex,
                            Visible = true,
                            Normal = [0.0, 0.0, 1.0],
                            Elevation = 0.0,
                            IsClosed = true,
                            Vertices =
                            [
                                new() { X = tx, Y = ty + r, Bulge = 0 },
                                new() { X = tx - 0.8660254 * r, Y = ty - 0.5 * r, Bulge = 0 },
                                new() { X = tx + 0.8660254 * r, Y = ty - 0.5 * r, Bulge = 0 }
                            ]
                        };
                        workingEntities[dh] = dSnap;
                        manifest.CreatedEntities.Add(dSnap);
                    }
                    if (TryNextHandle(createdHandles, ref createIdx, manifest, "revcloud_tag", out var th))
                    {
                        var tSnap = new EntityPostconditionSnapshot
                        {
                            Handle = th,
                            EntityType = "TEXT",
                            Layer = opLayer,
                            ColorIndex = op.ColorIndex,
                            Visible = true,
                            Normal = [0.0, 0.0, 1.0],
                            TextPosition = [tx, ty, tz],
                            TextValue = op.RevisionTagText!,
                            TextHeight = Math.Max(r * 0.8, 0.2),
                            RotationDeg = 0.0
                        };
                        workingEntities[th] = tSnap;
                        manifest.CreatedEntities.Add(tSnap);
                    }
                }
                break;
            }

            case "text_replace_and_normalize":
            {
                bool allowDims = (op.Scopes is { Count: > 0 } && op.Scopes.Contains("dimensions", StringComparer.OrdinalIgnoreCase))
                    || (op.Handles is { Count: > 0 });
                var candidates = workingEntities.Values
                    .Where(e =>
                    {
                        if (op.Handles is { Count: > 0 } && !op.Handles.Contains(e.Handle, StringComparer.OrdinalIgnoreCase)) return false;
                        if (op.LayerFilter is { Count: > 0 } && !op.LayerFilter.Contains(e.Layer, StringComparer.OrdinalIgnoreCase)) return false;
                        if (e.EntityType is "TEXT" or "MTEXT")
                        {
                            if (op.Scopes is { Count: > 0 } && !op.Scopes.Contains("text", StringComparer.OrdinalIgnoreCase) && !op.Scopes.Contains("mtext", StringComparer.OrdinalIgnoreCase))
                                return false;
                            return true;
                        }
                        if (e.EntityType == "DIMENSION" && allowDims)
                        {
                            return op.Scopes is not { Count: > 0 } || op.Scopes.Contains("dimensions", StringComparer.OrdinalIgnoreCase) || op.Handles is { Count: > 0 };
                        }
                        return false;
                    })
                    .ToList();

                int changed = 0;
                foreach (var src in candidates)
                {
                    if (src.TextValue is null) continue;
                    string nextVal = ApplyTextTransform(
                        src.TextValue,
                        src.EntityType == "MTEXT",
                        op.FindPattern,
                        op.ReplaceWith,
                        op.IsRegex ?? false,
                        op.CaseSensitive ?? false,
                        op.StripMtextInlineFormatting ?? false,
                        op.TrimWhitespace ?? false);
                    if (!string.Equals(nextVal, src.TextValue, StringComparison.Ordinal))
                    {
                        var updated = src.Clone();
                        updated.TextValue = nextVal;
                        workingEntities[src.Handle] = updated;
                        manifest.ModifiedEntities[src.Handle] = updated;
                        changed++;
                    }
                }
                if (changed == 0)
                {
                    manifest.ExtraVerifiedChecks++;
                }
                break;
            }

            case "text_edit_and_mask":
            {
                foreach (var h in op.Handles!)
                {
                    if (!workingEntities.TryGetValue(h, out var src))
                    {
                        manifest.MissingPostconditions.Add(h);
                        continue;
                    }
                    var updated = src.Clone();
                    if (op.TextValue is not null) updated.TextValue = op.TextValue;
                    if (op.TextHeight.HasValue) updated.TextHeight = op.TextHeight.Value;
                    if (op.RotationDeg.HasValue) updated.RotationDeg = op.RotationDeg.Value;
                    if (!string.IsNullOrWhiteSpace(op.TextStyle)) updated.TextStyleName = op.TextStyle;
                    if (updated.EntityType == "MTEXT")
                    {
                        if (op.Width.HasValue) updated.TextWidth = op.Width.Value;
                        if (op.BackgroundMaskEnabled.HasValue) updated.BackgroundFillEnabled = op.BackgroundMaskEnabled.Value;
                    }
                    workingEntities[h] = updated;
                    manifest.ModifiedEntities[h] = updated;
                }
                break;
            }

            case "create_dimension_extended":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_dimension_extended", out var h)) break;
                string sub = NormalizeDimensionSubtype(op.DimensionSubtype);
                var p1 = Pad3(op.Point1);
                var arcPt = Pad3(op.ArcLinePoint);
                double meas = 0.0;
                List<double[]> defs = [];
                switch (sub)
                {
                    case "angular_3point":
                    {
                        var v = Pad3(op.VertexOrOrigin);
                        var p2 = Pad3(op.Point2);
                        defs = [v, p1, p2];
                        meas = ComputeSweepAngleRad(v, p1, p2, arcPt);
                        break;
                    }
                    case "angular_2line":
                    {
                        var p2 = Pad3(op.Point2);
                        var q1 = Pad3(op.Line2Start);
                        var q2 = Pad3(op.Line2End);
                        defs = [p1, p2, q1, q2];
                        meas = ComputeTwoLineAngleRad(p1, p2, q1, q2, arcPt);
                        break;
                    }
                    case "ordinate_x":
                    case "ordinate_y":
                    {
                        var orig = op.VertexOrOrigin is not null ? Pad3(op.VertexOrOrigin) : [0.0, 0.0, 0.0];
                        defs = [orig, p1, arcPt];
                        meas = sub == "ordinate_x" ? Math.Abs(p1[0] - orig[0]) : Math.Abs(p1[1] - orig[1]);
                        break;
                    }
                    case "arc_length":
                    {
                        var c = Pad3(op.VertexOrOrigin);
                        var p2 = Pad3(op.Point2);
                        defs = [c, p1, p2];
                        double r = Math.Sqrt(Math.Pow(p1[0] - c[0], 2) + Math.Pow(p1[1] - c[1], 2));
                        double ang = ComputeSweepAngleRad(c, p1, p2, arcPt);
                        meas = r * ang;
                        break;
                    }
                }
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h,
                    EntityType = "DIMENSION",
                    Layer = opLayer,
                    ColorIndex = op.ColorIndex,
                    Visible = true,
                    Normal = [0.0, 0.0, 1.0],
                    DimensionSubtype = sub,
                    DefinitionPoints = defs,
                    DimensionMeasurement = meas,
                    DimensionStyleName = op.DimStyle
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }

            case "create_dimension_chain_or_baseline":
            {
                var spans = ComputeDimensionChainSpans(op, workingEntities);
                foreach (var (a, b, linePt, rotDeg, meas) in spans)
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_dimension_chain_or_baseline", out var h)) break;
                    var snap = new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "DIMENSION",
                        Layer = opLayer,
                        ColorIndex = op.ColorIndex,
                        Visible = true,
                        Normal = [0.0, 0.0, 1.0],
                        DimensionSubtype = "rotated",
                        DefinitionPoints = [a, b],
                        DimensionRotationDeg = rotDeg,
                        DimensionLinePoint = ComputeExpectedDimLinePoint("rotated", a, b, linePt, rotDeg),
                        DimensionMeasurement = meas,
                        DimensionStyleName = op.DimStyle
                    };
                    workingEntities[h] = snap;
                    manifest.CreatedEntities.Add(snap);
                }
                break;
            }

            case "create_leader_or_mleader":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_leader_or_mleader", out var h)) break;
                string et = op.SubKind == "leader" ? "LEADER" : "MLEADER";
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h,
                    EntityType = et,
                    Layer = opLayer,
                    ColorIndex = op.ColorIndex,
                    Visible = true,
                    Normal = [0.0, 0.0, 1.0],
                    LeaderLineCount = et == "LEADER" ? 1 : op.ArrowPoints!.Count,
                    TextValue = op.TextValue,
                    TextHeight = op.TextHeight
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }

            case "edit_mleader":
            {
                if (!workingEntities.TryGetValue(op.Handle!, out var src))
                {
                    manifest.MissingPostconditions.Add(op.Handle!);
                    break;
                }
                var updated = src.Clone();
                updated.BboxMin = null;
                updated.BboxMax = null;
                if (op.TextValue is not null) updated.TextValue = op.TextValue;
                if (op.TextHeight.HasValue) updated.TextHeight = op.TextHeight.Value;
                int deltaLines = (op.AddArrowPoints?.Count ?? 0) - (op.RemoveLeaderLineIndices?.Count ?? 0);
                if (updated.LeaderLineCount.HasValue) updated.LeaderLineCount = Math.Max(1, updated.LeaderLineCount.Value + deltaLines);
                workingEntities[op.Handle!] = updated;
                manifest.ModifiedEntities[op.Handle!] = updated;
                break;
            }

            case "create_table":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_table", out var h)) break;
                int cols = op.Headers!.Count;
                var grid = new List<List<string>>();
                if (!string.IsNullOrWhiteSpace(op.Title))
                {
                    var tRow = new List<string>(cols) { op.Title! };
                    for (int c = 1; c < cols; c++) tRow.Add(string.Empty);
                    grid.Add(tRow);
                }
                grid.Add([.. op.Headers]);
                foreach (var r in op.TableRows!)
                {
                    var row = new List<string>(cols);
                    for (int c = 0; c < cols; c++) row.Add(c < r.Count ? (r[c] ?? string.Empty) : string.Empty);
                    grid.Add(row);
                }
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h,
                    EntityType = "ACAD_TABLE",
                    Layer = opLayer,
                    ColorIndex = op.ColorIndex,
                    Visible = true,
                    Normal = [0.0, 0.0, 1.0],
                    InsertionPoint = Pad3(op.InsertionPoint),
                    TableRows = grid.Count,
                    TableColumns = cols,
                    TableCells = grid
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }

            case "edit_table_cells":
            {
                if (!workingEntities.TryGetValue(op.Handle!, out var src))
                {
                    manifest.MissingPostconditions.Add(op.Handle!);
                    break;
                }
                var updated = src.Clone();
                int cols = updated.TableColumns ?? (updated.TableCells?.FirstOrDefault()?.Count ?? 1);
                var cells = updated.TableCells ?? [];
                if (op.InsertRowsAtIndex.HasValue && (op.InsertRowsCount ?? 0) > 0)
                {
                    int idx = Math.Clamp(op.InsertRowsAtIndex.Value, 0, cells.Count);
                    for (int i = 0; i < op.InsertRowsCount!.Value; i++)
                    {
                        cells.Insert(idx + i, Enumerable.Repeat(string.Empty, cols).ToList());
                    }
                }
                if (op.DeleteRowsAtIndex.HasValue && (op.DeleteRowsCount ?? 0) > 0)
                {
                    int idx = Math.Clamp(op.DeleteRowsAtIndex.Value, 0, Math.Max(0, cells.Count - 1));
                    int count = Math.Min(op.DeleteRowsCount!.Value, cells.Count - idx);
                    if (count > 0) cells.RemoveRange(idx, count);
                }
                if (op.CellPatches is not null)
                {
                    foreach (var p in op.CellPatches)
                    {
                        if (p.Row >= 0 && p.Row < cells.Count && p.Col >= 0 && p.Col < cols)
                        {
                            cells[p.Row][p.Col] = p.Value ?? string.Empty;
                        }
                    }
                }
                updated.TableCells = cells;
                updated.TableRows = cells.Count;
                updated.BboxMin = null;
                updated.BboxMax = null;
                workingEntities[op.Handle!] = updated;
                manifest.ModifiedEntities[op.Handle!] = updated;
                break;
            }

            case "create_hatch":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_hatch", out var h)) break;
                bool isSolid = string.Equals(op.PatternName, "SOLID", StringComparison.OrdinalIgnoreCase);
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h,
                    EntityType = "HATCH",
                    Layer = opLayer,
                    ColorIndex = op.ColorIndex,
                    Visible = true,
                    Normal = [0.0, 0.0, 1.0],
                    HatchPatternName = op.PatternName!.ToUpperInvariant(),
                    HatchSolidFill = isSolid,
                    HatchAssociative = op.Associative ?? true,
                    HatchLoopCount = op.OuterBoundaryHandles!.Count + (op.InnerIslandHandles?.Count ?? 0),
                    HatchScale = isSolid ? null : (op.PatternScale ?? 1.0),
                    HatchAngleDeg = isSolid ? null : (op.PatternAngleDeg ?? 0.0)
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }

            case "edit_hatch":
            {
                foreach (var h in op.Handles!)
                {
                    if (!workingEntities.TryGetValue(h, out var src))
                    {
                        manifest.MissingPostconditions.Add(h);
                        continue;
                    }
                    var updated = src.Clone();
                    if (!string.IsNullOrWhiteSpace(op.PatternName))
                    {
                        updated.HatchPatternName = op.PatternName!.ToUpperInvariant();
                        updated.HatchSolidFill = string.Equals(op.PatternName, "SOLID", StringComparison.OrdinalIgnoreCase);
                    }
                    if (updated.HatchSolidFill != true)
                    {
                        if (op.PatternScale.HasValue) updated.HatchScale = op.PatternScale.Value;
                        if (op.PatternAngleDeg.HasValue) updated.HatchAngleDeg = op.PatternAngleDeg.Value;
                    }
                    if (op.Associative.HasValue) updated.HatchAssociative = op.Associative.Value;
                    workingEntities[h] = updated;
                    manifest.ModifiedEntities[h] = updated;
                }
                break;
            }

            case "hatch_boundary_reconstruct_or_edit":
            {
                if (!workingEntities.TryGetValue(op.Handle!, out var src))
                {
                    manifest.MissingPostconditions.Add(op.Handle!);
                    break;
                }
                if (op.SubAction == "reconstruct_boundary_entities")
                {
                    string targetLayer = string.IsNullOrWhiteSpace(op.TargetLayer) ? src.Layer : op.TargetLayer!;
                    var loops = src.HatchLoops ?? [];
                    foreach (var loop in loops)
                    {
                        if (!TryNextHandle(createdHandles, ref createIdx, manifest, "reconstruct_boundary_entities", out var nh)) break;
                        var cloned = loop.Clone();
                        cloned.Handle = nh;
                        cloned.Layer = targetLayer;
                        cloned.Visible = true;
                        workingEntities[nh] = cloned;
                        manifest.CreatedEntities.Add(cloned);
                    }
                    if (op.ReassociateHatch == true)
                    {
                        var uh = src.Clone();
                        uh.HatchAssociative = true;
                        workingEntities[op.Handle!] = uh;
                        manifest.ModifiedEntities[op.Handle!] = uh;
                    }
                }
                else if (op.SubAction == "add_island_loops")
                {
                    var updated = src.Clone();
                    updated.HatchLoopCount = (updated.HatchLoopCount ?? 1) + op.InnerIslandHandles!.Count;
                    workingEntities[op.Handle!] = updated;
                    manifest.ModifiedEntities[op.Handle!] = updated;
                }
                else if (op.SubAction == "remove_loop_at_index")
                {
                    var updated = src.Clone();
                    updated.HatchLoopCount = Math.Max(1, (updated.HatchLoopCount ?? 1) - 1);
                    workingEntities[op.Handle!] = updated;
                    manifest.ModifiedEntities[op.Handle!] = updated;
                }
                break;
            }

            case "boundary_trace":
            {
                string targetLayer = !string.IsNullOrWhiteSpace(op.TargetLayer) ? op.TargetLayer! : opLayer;
                var layerFilter = op.LayerFilter is { Count: > 0 }
                    ? op.LayerFilter.ToHashSet(StringComparer.OrdinalIgnoreCase)
                    : null;
                var curves = new List<Curve2d>();
                foreach (var kv in workingEntities)
                {
                    if (layerFilter is not null && !layerFilter.Contains(kv.Value.Layer)) continue;
                    if (TrySnapshotToCurve2d(kv.Value, out var c) && c is not null) curves.Add(c);
                }
                var seeds = op.SeedPoints!.Select(p => new Pt2(p[0], p[1])).ToList();
                var traced = CadGeometry2dSolver.TraceClosedBoundaryLoops(
                    curves,
                    seeds,
                    op.FuzzTolerance ?? 1e-4,
                    op.DetectIslands ?? true);
                foreach (var loop in traced)
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "boundary_trace", out var nh)) break;
                    var snap = new EntityPostconditionSnapshot
                    {
                        Handle = nh,
                        EntityType = "LWPOLYLINE",
                        Layer = targetLayer,
                        ColorIndex = op.ColorIndex,
                        Visible = true,
                        Normal = [0.0, 0.0, 1.0],
                        Elevation = 0.0,
                        IsClosed = true,
                        Vertices = loop.Vertices.Select(v => new PolylineVertexSnapshot { X = v.X, Y = v.Y, Bulge = v.Bulge }).ToList()
                    };
                    workingEntities[nh] = snap;
                    manifest.CreatedEntities.Add(snap);
                }
                break;
            }

            case "manage_draw_order_and_frames":
            {
                if (op.SubAction == "set_wipeout_frame")
                {
                    manifest.ExtraVerifiedChecks++;
                    break;
                }
                int count = 0;
                if (op.SubAction == "standardize_hatches_back_annotations_front")
                {
                    foreach (var kv in workingEntities)
                    {
                        if (kv.Value.EntityType is "HATCH" or "WIPEOUT" or "TEXT" or "MTEXT" or "DIMENSION" or "MLEADER" or "LEADER" or "ACAD_TABLE")
                        {
                            manifest.VerifiedCleanHandles.Add(kv.Key);
                            count++;
                        }
                    }
                }
                else if (op.Handles is { Count: > 0 })
                {
                    foreach (var h in op.Handles)
                    {
                        if (workingEntities.ContainsKey(h))
                        {
                            manifest.VerifiedCleanHandles.Add(h);
                            count++;
                        }
                        else
                        {
                            manifest.MissingPostconditions.Add(h);
                        }
                    }
                }
                if (count == 0)
                {
                    manifest.ExtraVerifiedChecks++;
                }
                break;
            }

            case "create_extruded_solid_3d":
            {
                if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_extruded_solid_3d", out var h)) break;
                var plan = CadGeometry3dValidator.ValidateAndComputeExtrusion(
                    op.Points,
                    op.BaseElevationZ,
                    op.ExtrusionHeight,
                    op.TaperAngleDeg,
                    op.CoordinateSystem);
                var snap = new EntityPostconditionSnapshot
                {
                    Handle = h,
                    EntityType = "3DSOLID",
                    Layer = opLayer,
                    ColorIndex = op.ColorIndex,
                    Visible = true,
                    SolidVolume = plan.ExpectedAnalyticVolume
                };
                workingEntities[h] = snap;
                manifest.CreatedEntities.Add(snap);
                break;
            }
        }
    }

    private static List<Pt2> ExtractBoundaryXyPoints(AutoCadEditOpDto op)
    {
        if (op.BoundaryVertices is { Count: >= 3 }) return op.BoundaryVertices.Select(p => new Pt2(p[0], p[1])).ToList();
        if (op.Points is { Count: >= 3 }) return op.Points.Select(p => new Pt2(p[0], p[1])).ToList();
        if (op.Vertices is { Count: >= 3 }) return op.Vertices.Select(v => new Pt2(v.X, v.Y)).ToList();
        return [];
    }

    private static double ComputeSweepAngleRad(double[] vertex, double[] p1, double[] p2, double[] arcPt)
    {
        static double Norm2Pi(double a)
        {
            double x = a % (2.0 * Math.PI);
            return x < 0.0 ? x + 2.0 * Math.PI : x;
        }
        double a1 = Math.Atan2(p1[1] - vertex[1], p1[0] - vertex[0]);
        double a2 = Math.Atan2(p2[1] - vertex[1], p2[0] - vertex[0]);
        double ap = Math.Atan2(arcPt[1] - vertex[1], arcPt[0] - vertex[0]);
        double d12 = Norm2Pi(a2 - a1);
        double d1p = Norm2Pi(ap - a1);
        return d1p <= d12 + 1e-9 ? d12 : (2.0 * Math.PI - d12);
    }

    private static double ComputeTwoLineAngleRad(double[] l1a, double[] l1b, double[] l2a, double[] l2b, double[] arcPt)
    {
        double a1 = l1b[1] - l1a[1], b1 = l1a[0] - l1b[0], c1 = a1 * l1a[0] + b1 * l1a[1];
        double a2 = l2b[1] - l2a[1], b2 = l2a[0] - l2b[0], c2 = a2 * l2a[0] + b2 * l2a[1];
        double det = a1 * b2 - a2 * b1;
        if (Math.Abs(det) <= 1e-12) return 0.0;
        double ix = (c1 * b2 - c2 * b1) / det;
        double iy = (a1 * c2 - a2 * c1) / det;
        var raw1 = new Pt2(l1b[0] - l1a[0], l1b[1] - l1a[1]);
        double n1 = raw1.Norm();
        var v1 = n1 > 1e-12 ? new Pt2(raw1.X / n1, raw1.Y / n1) : new Pt2(1, 0);
        var raw2 = new Pt2(l2b[0] - l2a[0], l2b[1] - l2a[1]);
        double n2 = raw2.Norm();
        var v2 = n2 > 1e-12 ? new Pt2(raw2.X / n2, raw2.Y / n2) : new Pt2(1, 0);
        var toArc = new Pt2(arcPt[0] - ix, arcPt[1] - iy);
        // Pick signs along lines pointing into the half-planes toward the endpoints / arcPt
        double dot1 = (l1a[0] - ix) * v1.X + (l1a[1] - iy) * v1.Y;
        double dot2 = (l1b[0] - ix) * v1.X + (l1b[1] - iy) * v1.Y;
        var r1 = Math.Abs(dot2) >= Math.Abs(dot1)
            ? (dot2 >= 0 ? v1 : new Pt2(-v1.X, -v1.Y))
            : (dot1 >= 0 ? v1 : new Pt2(-v1.X, -v1.Y));
        double eot1 = (l2a[0] - ix) * v2.X + (l2a[1] - iy) * v2.Y;
        double eot2 = (l2b[0] - ix) * v2.X + (l2b[1] - iy) * v2.Y;
        var r2 = Math.Abs(eot2) >= Math.Abs(eot1)
            ? (eot2 >= 0 ? v2 : new Pt2(-v2.X, -v2.Y))
            : (eot1 >= 0 ? v2 : new Pt2(-v2.X, -v2.Y));
        // If arcPt dot both rays suggests obtuse vs acute sector, adjust direction onto side of arcPt
        if (toArc.Dot(r1) < 0 && toArc.Dot(r2) < 0)
        {
            r1 = new Pt2(-r1.X, -r1.Y);
            r2 = new Pt2(-r2.X, -r2.Y);
        }
        double cosT = Math.Clamp(r1.Dot(r2), -1.0, 1.0);
        return Math.Acos(cosT);
    }

    public static List<(double[] A, double[] B, double[] LinePoint, double RotDeg, double Measurement)> ComputeDimensionChainSpans(
        AutoCadEditOpDto op,
        IReadOnlyDictionary<string, EntityPostconditionSnapshot> workingEntities)
    {
        var pts = new List<double[]>();
        double rotDeg = op.OffsetDirectionAngleDeg ?? 0.0;
        double rad = rotDeg * (Math.PI / 180.0);
        double ux = Math.Cos(rad), uy = Math.Sin(rad);
        double nx = -uy, ny = ux;
        double firstOff = op.FirstLineOffset ?? 1.0;
        double spacing = op.StackSpacing ?? 0.5;
        string mode = op.DimChainMode!;

        var result = new List<(double[], double[], double[], double, double)>();
        if (mode == "polyline_exterior_auto")
        {
            if (string.IsNullOrWhiteSpace(op.TargetPolylineHandle)
                || !workingEntities.TryGetValue(op.TargetPolylineHandle!, out var pl)
                || pl.Vertices is not { Count: >= 2 })
            {
                return result;
            }
            double elev = pl.Elevation ?? 0.0;
            bool closed = pl.IsClosed ?? false;
            int n = pl.Vertices.Count;
            double area2 = 0.0;
            for (int i = 0; i < n; i++)
            {
                var p0 = pl.Vertices[i];
                var p1 = pl.Vertices[(i + 1) % n];
                area2 += p0.X * p1.Y - p1.X * p0.Y;
            }
            double sign = area2 >= 0.0 ? 1.0 : -1.0; // CCW exterior normal is right-hand (dy, -dx)
            int segCount = closed ? n : n - 1;
            for (int i = 0; i < segCount; i++)
            {
                var v0 = pl.Vertices[i];
                var v1 = pl.Vertices[(i + 1) % n];
                double dx = v1.X - v0.X, dy = v1.Y - v0.Y;
                double len = Math.Sqrt(dx * dx + dy * dy);
                if (len <= 1e-9) continue;
                double segDeg = Math.Atan2(dy, dx) * (180.0 / Math.PI);
                double onx = sign * (dy / len);
                double ony = sign * (-dx / len);
                double mx = 0.5 * (v0.X + v1.X) + onx * firstOff;
                double my = 0.5 * (v0.Y + v1.Y) + ony * firstOff;
                result.Add(([v0.X, v0.Y, elev], [v1.X, v1.Y, elev], [mx, my, elev], segDeg, len));
            }
            return result;
        }

        pts.AddRange(op.Points!.Select(Pad3));
        void AddSpan(double[] a, double[] b, double offset)
        {
            double meas = Math.Abs((b[0] - a[0]) * ux + (b[1] - a[1]) * uy);
            double mx = 0.5 * (a[0] + b[0]) + nx * offset;
            double my = 0.5 * (a[1] + b[1]) + ny * offset;
            result.Add((a, b, [mx, my, a[2]], rotDeg, meas));
        }

        if (mode is "chain" or "chain_with_overall")
        {
            for (int i = 0; i + 1 < pts.Count; i++) AddSpan(pts[i], pts[i + 1], firstOff);
            if (mode == "chain_with_overall" && pts.Count >= 2)
            {
                AddSpan(pts[0], pts[^1], firstOff + spacing);
            }
        }
        else if (mode == "baseline")
        {
            for (int i = 1; i < pts.Count; i++)
            {
                AddSpan(pts[0], pts[i], firstOff + (i - 1) * spacing);
            }
        }
        return result;
    }
}
