using System.Collections.Concurrent;
using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Mutation;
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
    public static AutoCadSelectAndFilterResponse SelectAndFilter(
        string instanceId,
        AutoCadSelectAndFilterRequest request,
        ConcurrentDictionary<string, long> editCounters)
    {
        var (offset, limit) = request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        double? polygonArea = null;
        if (request.Mode is "window_polygon" or "crossing_polygon" && request.IsFence != true)
        {
            var polyPts = request.PolygonVertices!.Select(p => new Pt2(p[0], p[1])).ToList();
            var (isValid, polyA, err) = CadGeometry2dSolver.ValidateSimplePolygon(polyPts);
            if (!isValid)
            {
                throw new HostExecutionException("ERR_INVALID_SELECTION_POLYGON", err ?? "Selection polygon is degenerate or self-intersecting.");
            }
            polygonArea = polyA;
        }

        if (request.Mode == "text_find")
        {
            return ExecuteTextFind(instanceId, docId, currentDigest, db, request, offset, limit);
        }

        var filter = request.ToFilterDto();
        var matchedHandles = new List<string>();
        var enclosedHandles = new List<string>();
        var crossingBoundaryHandles = new List<string>();
        var fenceHits = new List<AutoCadFenceHitDto>();
        var overrideSummary = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var countsByType = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var matchedDtos = new List<AutoCadRichEntityDto>();

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var layers = new Dictionary<string, LayerPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
            var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
            foreach (ObjectId lid in lt)
            {
                if (tr.GetObject(lid, OpenMode.ForRead) is LayerTableRecord ltr)
                {
                    layers[ltr.Name] = new LayerPostconditionSnapshot
                    {
                        Name = ltr.Name,
                        IsLocked = ltr.IsLocked,
                        IsFrozen = ltr.IsFrozen,
                        IsOff = ltr.IsOff
                    };
                }
            }

            string targetSpace = request.Space ?? "Model";
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr || !btr.IsLayout) continue;
                bool isModel = string.Equals(btr.Name, BlockTableRecord.ModelSpace, StringComparison.OrdinalIgnoreCase);
                if (targetSpace == "Model" && !isModel) continue;
                if (targetSpace == "PaperSpace" && isModel) continue;

                foreach (ObjectId eid in btr)
                {
                    if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                    var snap = AutoCadMutatorH3.ReadEntitySnapshot(tr, ent);
                    if (!AutoCadPostconditionVerifier.SnapshotMatchesSelectionFilter(snap, filter, layers))
                    {
                        // Also allow MLeader / Table text matching for text_regex if not populated on snap.TextValue
                        if (string.IsNullOrEmpty(filter.TextRegex) || !MatchesRichAnnotationTextRegex(tr, ent, filter.TextRegex!))
                        {
                            continue;
                        }
                    }

                    string h = snap.Handle;
                    matchedHandles.Add(h);
                    countsByType[snap.EntityType] = countsByType.TryGetValue(snap.EntityType, out int c) ? c + 1 : 1;

                    bool hasOvr = (snap.ColorIndex is not null and not 256)
                        || (!string.IsNullOrWhiteSpace(snap.Linetype) && !string.Equals(snap.Linetype, "ByLayer", StringComparison.OrdinalIgnoreCase))
                        || (snap.LineweightHundredthsMm is not null and not -1);
                    if (hasOvr)
                    {
                        overrideSummary[snap.Layer] = overrideSummary.TryGetValue(snap.Layer, out int lc) ? lc + 1 : 1;
                    }

                    if (request.Mode is "window" or "crossing_window" or "window_polygon" or "crossing_polygon")
                    {
                        if (TryEntityToCurve2d(ent, out _, out var curve) && curve is not null)
                        {
                            if (request.Mode is "window" or "crossing_window")
                            {
                                var (inside, crosses) = CadGeometry2dSolver.CurveInWindow(
                                    curve,
                                    new Pt2(request.MinPt![0], request.MinPt[1]),
                                    new Pt2(request.MaxPt![0], request.MaxPt[1]));
                                if (inside) enclosedHandles.Add(h);
                                else if (crosses) crossingBoundaryHandles.Add(h);
                            }
                            else if (request.IsFence == true && request.Mode == "crossing_polygon")
                            {
                                var fPts = request.PolygonVertices!.Select(p => new Pt2(p[0], p[1])).ToList();
                                foreach (var (d, pt) in CadGeometry2dSolver.CurveFenceIntersections(curve, fPts))
                                {
                                    fenceHits.Add(new AutoCadFenceHitDto
                                    {
                                        Handle = h,
                                        DistanceAlongFence = d,
                                        IntersectionPoint = [pt.X, pt.Y, 0.0]
                                    });
                                }
                            }
                            else
                            {
                                var pPts = request.PolygonVertices!.Select(p => new Pt2(p[0], p[1])).ToList();
                                var (inside, crosses) = CadGeometry2dSolver.CurveInPolygon(curve, pPts);
                                if (inside) enclosedHandles.Add(h);
                                else if (crosses) crossingBoundaryHandles.Add(h);
                            }
                        }
                    }

                    if (matchedDtos.Count < offset + limit)
                    {
                        matchedDtos.Add(ExtractRichEntity(tr, ent));
                    }
                }
            }
            tr.Commit();
        }

        if (fenceHits.Count > 1)
        {
            fenceHits.Sort((a, b) => a.DistanceAlongFence.CompareTo(b.DistanceAlongFence));
        }
        if (request.IsFence == true && fenceHits.Count > 0)
        {
            matchedHandles = fenceHits.Select(f => f.Handle).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
        }

        return new AutoCadSelectAndFilterResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = currentDigest,
            InsunitsCode = (int)db.Insunits,
            Mode = request.Mode,
            MatchedCount = matchedHandles.Count,
            MatchedHandles = matchedHandles,
            SelectionDigest = AutoCadPostconditionVerifier.ComputeSelectionHandlesSha256(matchedHandles),
            CountsByType = countsByType,
            EnclosedHandles = enclosedHandles.Count > 0 ? enclosedHandles : null,
            CrossingBoundaryHandles = crossingBoundaryHandles.Count > 0 ? crossingBoundaryHandles : null,
            PolygonArea = polygonArea,
            FenceIntersections = fenceHits.Count > 0 ? fenceHits : null,
            OverrideSummaryByLayer = overrideSummary.Count > 0 ? overrideSummary : null,
            Entities = matchedDtos.Skip(offset).Take(limit).ToList()
        };
#else
        string sDocId = request.DocumentId ?? "doc-simulated-1";
        return new AutoCadSelectAndFilterResponse
        {
            InstanceId = instanceId,
            DocumentId = sDocId,
            DrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(sDocId, 0, 0, 6),
            InsunitsCode = 6,
            Mode = request.Mode,
            SelectionDigest = AutoCadPostconditionVerifier.ComputeSelectionHandlesSha256([])
        };
#endif
    }

#if AUTOCAD_SDK_AVAILABLE
    private static bool MatchesRichAnnotationTextRegex(Transaction tr, Entity ent, string pattern)
    {
        if (ent is MLeader ml && ml.ContentType == ContentType.MTextContent && ml.MText is not null)
        {
            return Regex.IsMatch(ml.MText.Text ?? ml.MText.Contents ?? string.Empty, pattern);
        }
        if (ent is Table tb)
        {
            for (int r = 0; r < tb.Rows.Count; r++)
            {
                for (int c = 0; c < tb.Columns.Count; c++)
                {
                    if (Regex.IsMatch(tb.Cells[r, c].TextString ?? string.Empty, pattern)) return true;
                }
            }
        }
        return false;
    }

    private static List<(int Start, int Length)> FindTextSpans(
        string hay,
        string pattern,
        bool isRegex,
        bool caseSensitive,
        bool wholeWord)
    {
        if (string.IsNullOrEmpty(hay) || string.IsNullOrEmpty(pattern)) return [];
        var spans = new List<(int, int)>();
        var opts = caseSensitive ? RegexOptions.None : RegexOptions.IgnoreCase;
        string regexPat = isRegex ? pattern : Regex.Escape(pattern);
        if (wholeWord) regexPat = $@"\b(?:{regexPat})\b";
        foreach (Match m in Regex.Matches(hay, regexPat, opts))
        {
            if (m.Length > 0) spans.Add((m.Index, m.Length));
        }
        return spans;
    }

    private static AutoCadSelectAndFilterResponse ExecuteTextFind(
        string instanceId,
        string docId,
        string digest,
        Database db,
        AutoCadSelectAndFilterRequest request,
        int offset,
        int limit)
    {
        string pattern = request.Pattern!;
        bool isRegex = request.IsRegex ?? false;
        bool caseSensitive = request.CaseSensitive ?? false;
        bool wholeWord = request.WholeWord ?? false;

        var scopeSet = request.Scopes is { Count: > 0 }
            ? request.Scopes.ToHashSet(StringComparer.OrdinalIgnoreCase)
            : null;
        bool WantScope(string s) => scopeSet is null || scopeSet.Contains(s);

        var spacesList = request.Spaces is { Count: > 0 }
            ? request.Spaces
            : (!string.IsNullOrWhiteSpace(request.Space) ? [request.Space!] : ["AllLayouts"]);
        bool wantModel = spacesList.Any(s => string.Equals(s, "Model", StringComparison.OrdinalIgnoreCase) || string.Equals(s, "AllLayouts", StringComparison.OrdinalIgnoreCase));
        bool wantPaper = spacesList.Any(s => string.Equals(s, "PaperSpace", StringComparison.OrdinalIgnoreCase) || string.Equals(s, "AllLayouts", StringComparison.OrdinalIgnoreCase));

        var layerFilter = request.LayerFilter is { Count: > 0 }
            ? request.LayerFilter.ToHashSet(StringComparer.OrdinalIgnoreCase)
            : null;

        var matches = new List<AutoCadTextMatchRecordDto>();
        var matchedHandleSet = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var matchedHandles = new List<string>();
        var countsByType = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var entities = new List<AutoCadRichEntityDto>();

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr || !btr.IsLayout) continue;
                bool isModel = string.Equals(btr.Name, BlockTableRecord.ModelSpace, StringComparison.OrdinalIgnoreCase);
                if (isModel && !wantModel) continue;
                if (!isModel && !wantPaper) continue;
                string spaceLabel = isModel ? "Model" : GetLayoutDisplayName(tr, btr);

                foreach (ObjectId eid in btr)
                {
                    if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                    if (layerFilter is not null && !layerFilter.Contains(ent.Layer)) continue;
                    if (!string.IsNullOrWhiteSpace(request.LayerGlob) && !AutoCadPostconditionVerifier.MatchesGlob(request.LayerGlob!, ent.Layer)) continue;

                    string h = ent.Handle.ToString();
                    string tname = ClassifyEntityType(ent);
                    bool entityHit = false;

                    void Record(string fullText, string? attrOrCell, double[] loc)
                    {
                        var spans = FindTextSpans(fullText, pattern, isRegex, caseSensitive, wholeWord);
                        if (spans.Count == 0) return;
                        var sp0 = spans[0];
                        matches.Add(new AutoCadTextMatchRecordDto
                        {
                            Handle = h,
                            EntityType = tname,
                            Space = spaceLabel,
                            Layer = ent.Layer,
                            AttributeTagOrCell = attrOrCell,
                            MatchedText = fullText.Substring(sp0.Start, sp0.Length),
                            FullText = fullText,
                            Location = loc
                        });
                        entityHit = true;
                    }

                    switch (ent)
                    {
                        case DBText dt when WantScope("text"):
                            Record(dt.TextString ?? string.Empty, null, [dt.Position.X, dt.Position.Y, dt.Position.Z]);
                            break;
                        case MText mt when WantScope("mtext"):
                        {
                            string raw = mt.Contents ?? string.Empty;
                            string plain = AutoCadPostconditionVerifier.StripMTextInlineFormatting(raw);
                            string val = string.IsNullOrEmpty(plain) ? raw : plain;
                            Record(val, null, [mt.Location.X, mt.Location.Y, mt.Location.Z]);
                            break;
                        }
                        case BlockReference br when WantScope("attributes"):
                            foreach (ObjectId aid in br.AttributeCollection)
                            {
                                if (!aid.IsNull && !aid.IsErased && tr.GetObject(aid, OpenMode.ForRead) is AttributeReference ar)
                                {
                                    Record(ar.TextString ?? string.Empty, ar.Tag, [ar.Position.X, ar.Position.Y, ar.Position.Z]);
                                }
                            }
                            break;
                        case MLeader ml when WantScope("mleaders"):
                            if (ml.ContentType == ContentType.MTextContent && ml.MText is not null)
                            {
                                string raw = ml.MText.Contents ?? ml.MText.Text ?? string.Empty;
                                string val = AutoCadPostconditionVerifier.StripMTextInlineFormatting(raw);
                                Record(val, null, [ml.MText.Location.X, ml.MText.Location.Y, ml.MText.Location.Z]);
                            }
                            break;
                        case Dimension dim when WantScope("dimensions"):
                            if (!string.IsNullOrWhiteSpace(dim.DimensionText) && dim.DimensionText.Trim() != "<>")
                            {
                                Record(dim.DimensionText, null, [dim.TextPosition.X, dim.TextPosition.Y, dim.TextPosition.Z]);
                            }
                            break;
                        case Table tb when WantScope("tables"):
                            for (int r = 0; r < tb.Rows.Count; r++)
                            {
                                for (int c = 0; c < tb.Columns.Count; c++)
                                {
                                    string cellText = tb.Cells[r, c].TextString ?? string.Empty;
                                    if (!string.IsNullOrEmpty(cellText))
                                    {
                                        Record(cellText, $"[{r},{c}]", [tb.Position.X, tb.Position.Y, tb.Position.Z]);
                                    }
                                }
                            }
                            break;
                    }

                    if (entityHit && matchedHandleSet.Add(h))
                    {
                        matchedHandles.Add(h);
                        countsByType[tname] = countsByType.TryGetValue(tname, out int cur) ? cur + 1 : 1;
                        if (entities.Count < offset + limit) entities.Add(ExtractRichEntity(tr, ent));
                    }
                }
            }
            tr.Commit();
        }

        return new AutoCadSelectAndFilterResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = digest,
            InsunitsCode = (int)db.Insunits,
            Mode = "text_find",
            MatchedCount = matchedHandles.Count,
            MatchedHandles = matchedHandles,
            SelectionDigest = AutoCadPostconditionVerifier.ComputeSelectionHandlesSha256(matchedHandles),
            CountsByType = countsByType,
            TotalMatches = matches.Count,
            Matches = matches.Skip(offset).Take(limit).ToList(),
            Entities = entities.Skip(offset).Take(limit).ToList()
        };
    }

    private static AutoCadMeasureAndAnalyzeResponse MeasureTableExtractToEngineeringTable(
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
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        var rawCells = new List<List<string>>();
        var unassignedTexts = new List<string>();
        string? title = null;
        string extractionMode;
        var analyzedHandles = new List<string>();

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            if (!string.IsNullOrWhiteSpace(request.TableHandle))
            {
                extractionMode = "native_acad_table";
                ObjectId oid = AutoCadMutatorH3.ResolveEntityId(db, request.TableHandle!);
                if (tr.GetObject(oid, OpenMode.ForRead) is not Table tb)
                {
                    throw new HostExecutionException("ERR_NOT_A_TABLE", $"Entity '{request.TableHandle}' is not a native ACAD_TABLE.");
                }
                analyzedHandles.Add(tb.Handle.ToString());
                for (int r = 0; r < tb.Rows.Count; r++)
                {
                    var row = new List<string>(tb.Columns.Count);
                    for (int c = 0; c < tb.Columns.Count; c++)
                    {
                        row.Add((tb.Cells[r, c].TextString ?? string.Empty).Trim());
                    }
                    rawCells.Add(row);
                }
                if (rawCells.Count > 0 && rawCells[0].Skip(1).All(string.IsNullOrEmpty) && !string.IsNullOrEmpty(rawCells[0][0]) && (request.HeaderRowIndex ?? 0) > 0)
                {
                    title = rawCells[0][0];
                }
            }
            else
            {
                extractionMode = "spatial_grid_reconstruction";
                double minX = request.GridWindowMin![0], minY = request.GridWindowMin[1];
                double maxX = request.GridWindowMax![0], maxY = request.GridWindowMax[1];
                var xsRaw = new List<double>();
                var ysRaw = new List<double>();
                var texts = new List<(double X, double Y, string Text)>();

                var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);

                bool InWin(double x, double y) => x >= minX - 1e-3 && x <= maxX + 1e-3 && y >= minY - 1e-3 && y <= maxY + 1e-3;
                void ConsiderSeg(double x0, double y0, double x1, double y1)
                {
                    if (!InWin(x0, y0) || !InWin(x1, y1)) return;
                    if (Math.Abs(x1 - x0) <= 1e-3 && Math.Abs(y1 - y0) > 1e-3) xsRaw.Add(0.5 * (x0 + x1));
                    else if (Math.Abs(y1 - y0) <= 1e-3 && Math.Abs(x1 - x0) > 1e-3) ysRaw.Add(0.5 * (y0 + y1));
                }

                foreach (ObjectId eid in ms)
                {
                    if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                    switch (ent)
                    {
                        case Line ln:
                            ConsiderSeg(ln.StartPoint.X, ln.StartPoint.Y, ln.EndPoint.X, ln.EndPoint.Y);
                            break;
                        case Polyline pl:
                            int segCount = pl.Closed ? pl.NumberOfVertices : pl.NumberOfVertices - 1;
                            for (int i = 0; i < segCount; i++)
                            {
                                var a = pl.GetPoint2dAt(i);
                                var b = pl.GetPoint2dAt((i + 1) % pl.NumberOfVertices);
                                ConsiderSeg(a.X, a.Y, b.X, b.Y);
                            }
                            break;
                        case DBText dt when InWin(dt.Position.X, dt.Position.Y):
                            texts.Add((dt.Position.X, dt.Position.Y, (dt.TextString ?? string.Empty).Trim()));
                            analyzedHandles.Add(dt.Handle.ToString());
                            break;
                        case MText mt when InWin(mt.Location.X, mt.Location.Y):
                            string txt = AutoCadPostconditionVerifier.StripMTextInlineFormatting(mt.Contents ?? mt.Text ?? string.Empty).Trim();
                            texts.Add((mt.Location.X, mt.Location.Y, txt));
                            analyzedHandles.Add(mt.Handle.ToString());
                            break;
                    }
                }

                static List<double> ClusterCoords(List<double> coords)
                {
                    coords.Sort();
                    var res = new List<double>();
                    foreach (double v in coords)
                    {
                        if (res.Count > 0 && Math.Abs(v - res[^1]) <= 1e-3) res[^1] = 0.5 * (res[^1] + v);
                        else res.Add(v);
                    }
                    return res;
                }

                var colLines = ClusterCoords(xsRaw);
                var rowLines = ClusterCoords(ysRaw);
                rowLines.Sort((a, b) => b.CompareTo(a));
                if (colLines.Count < 2 || rowLines.Count < 2)
                {
                    throw new HostExecutionException("ERR_INVALID_TABLE_GRID", "Spatial grid reconstruction requires at least 2 column gridlines and 2 row gridlines inside grid_window.");
                }
                int nCols = colLines.Count - 1;
                int nRows = rowLines.Count - 1;
                for (int r = 0; r < nRows; r++) rawCells.Add(Enumerable.Repeat(string.Empty, nCols).ToList());
                foreach (var (tx, ty, txt) in texts)
                {
                    int cIdx = Enumerable.Range(0, nCols).FirstOrDefault(c => tx >= colLines[c] - 1e-3 && tx <= colLines[c + 1] + 1e-3, -1);
                    int rIdx = Enumerable.Range(0, nRows).FirstOrDefault(r => ty <= rowLines[r] + 1e-3 && ty >= rowLines[r + 1] - 1e-3, -1);
                    if (cIdx >= 0 && rIdx >= 0)
                    {
                        rawCells[rIdx][cIdx] = string.IsNullOrEmpty(rawCells[rIdx][cIdx]) ? txt : $"{rawCells[rIdx][cIdx]} {txt}";
                    }
                    else
                    {
                        unassignedTexts.Add(txt);
                    }
                }
            }
            tr.Commit();
        }

        int hdrIdx = request.HeaderRowIndex ?? 0;
        var headers = (rawCells.Count > hdrIdx ? rawCells[hdrIdx] : []).Select((h, i) => string.IsNullOrWhiteSpace(h) ? $"col_{i + 1}" : h).ToList();
        int numCols = headers.Count > 0 ? headers.Count : (rawCells.FirstOrDefault()?.Count ?? 0);
        var dataRows = rawCells.Skip(hdrIdx + 1).ToList();
        var columnsJson = new List<object>(numCols);
        for (int c = 0; c < numCols; c++)
        {
            string hName = c < headers.Count ? headers[c] : $"col_{c + 1}";
            string colId = Regex.Replace(hName.ToLowerInvariant(), @"[^a-z0-9]+", "_").Trim('_');
            if (string.IsNullOrEmpty(colId)) colId = $"col_{c + 1}";
            bool allInt = dataRows.Count > 0 && dataRows.All(r => long.TryParse(c < r.Count ? r[c] : "", NumberStyles.Integer, CultureInfo.InvariantCulture, out _));
            bool allNum = dataRows.Count > 0 && dataRows.All(r => double.TryParse(c < r.Count ? r[c] : "", NumberStyles.Float, CultureInfo.InvariantCulture, out _));
            object dt = allInt ? "Integer" : (allNum ? "Number" : "Text");
            columnsJson.Add(new { id = colId, name = hName, data_type = dt, required = false });
        }
        var rowsJson = new List<object>(dataRows.Count);
        for (int r = 0; r < dataRows.Count; r++)
        {
            var cells = new List<object>(numCols);
            for (int c = 0; c < numCols; c++)
            {
                string raw = c < dataRows[r].Count ? dataRows[r][c] : string.Empty;
                object val = string.IsNullOrEmpty(raw)
                    ? "Empty"
                    : long.TryParse(raw, NumberStyles.Integer, CultureInfo.InvariantCulture, out long iv) && dataRows.All(dr => long.TryParse(c < dr.Count ? dr[c] : "", NumberStyles.Integer, CultureInfo.InvariantCulture, out _))
                        ? new { Integer = iv }
                        : double.TryParse(raw, NumberStyles.Float, CultureInfo.InvariantCulture, out double dv) && dataRows.All(dr => double.TryParse(c < dr.Count ? dr[c] : "", NumberStyles.Float, CultureInfo.InvariantCulture, out _))
                            ? new { Number = dv }
                            : new { Text = raw };
                cells.Add(new { value = val, source = (object?)null });
            }
            rowsJson.Add(new { id = $"row_{r + 1}", cells });
        }
        string tableId = string.IsNullOrWhiteSpace(request.TargetTableId) ? $"autocad-table-{request.TableHandle ?? "grid"}" : request.TargetTableId!;
        var engTableObj = new
        {
            definition = new { id = tableId, name = title ?? tableId, worksheet = "Model", columns = columnsJson, provenance = (object?)null },
            rows = rowsJson
        };
        JsonElement engEl = JsonSerializer.SerializeToElement(engTableObj, JsonFraming.DefaultOptions);

        return new AutoCadMeasureAndAnalyzeResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = currentDigest,
            InsunitsCode = (int)db.Insunits,
            Action = request.Action,
            AnalyzedHandles = analyzedHandles,
            ExtractionMode = extractionMode,
            TableHandle = request.TableHandle,
            TableTitle = title,
            NumRows = rawCells.Count,
            NumColumns = numCols,
            Headers = headers,
            RawCells = rawCells,
            UnassignedTexts = unassignedTexts,
            EngineeringTable = engEl
        };
    }

    private static AutoCadQaAndCompareResponse QaBoundaryValidateClosureAndIslands(
        string instanceId,
        AutoCadQaAndCompareRequest request,
        ConcurrentDictionary<string, long> editCounters,
        int limit)
    {
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        var outerSet = BuildHandleFilterSet(request.OuterBoundaryHandles);
        var islandSet = BuildHandleFilterSet(request.InnerIslandHandles);
        var layerFilter = request.LayerFilter is { Count: > 0 }
            ? request.LayerFilter.ToHashSet(StringComparer.OrdinalIgnoreCase)
            : (!string.IsNullOrWhiteSpace(request.Layer) ? [request.Layer!] : null);

        var outerItems = new List<(string Handle, CoreCurve2d? Curve)>();
        var islandItems = new List<(string Handle, CoreCurve2d? Curve)>();
        int evaluated = 0;

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
            foreach (ObjectId eid in ms)
            {
                if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                string h = ent.Handle.ToString();
                if (outerSet is not null || islandSet is not null)
                {
                    if (outerSet?.Contains(h) == true)
                    {
                        evaluated++;
                        TryEntityToCurve2d(ent, out _, out var c);
                        outerItems.Add((h, c));
                    }
                    else if (islandSet?.Contains(h) == true)
                    {
                        evaluated++;
                        TryEntityToCurve2d(ent, out _, out var c);
                        islandItems.Add((h, c));
                    }
                }
                else
                {
                    if (layerFilter is not null && !layerFilter.Contains(ent.Layer)) continue;
                    if (TryEntityToCurve2d(ent, out _, out var c) && c is not null)
                    {
                        evaluated++;
                        outerItems.Add((h, c));
                    }
                }
            }
            tr.Commit();
        }

        var rep = CadGeometry2dSolver.ValidateBoundariesAndIslands(outerItems, islandItems, request.MaxGapSearchDistance ?? 0.05);
        int findings = rep.OpenGaps.Count + rep.SelfIntersections.Count + rep.IslandContainmentErrors.Count;

        return new AutoCadQaAndCompareResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = currentDigest,
            InsunitsCode = (int)db.Insunits,
            Action = request.Action,
            EvaluatedEntities = evaluated,
            AllBoundariesValid = rep.AllBoundariesValid,
            ValidClosedLoopsCount = rep.ValidClosedLoopsCount,
            OpenGapDiagnostics = rep.OpenGaps.Take(limit).ToList(),
            SelfIntersections = rep.SelfIntersections.Take(limit).ToList(),
            IslandContainmentErrors = rep.IslandContainmentErrors.Take(limit).ToList(),
            NetValidArea = rep.NetValidArea,
            TotalFindings = findings,
            IsClean = findings == 0 && rep.AllBoundariesValid
        };
    }
#endif
}
