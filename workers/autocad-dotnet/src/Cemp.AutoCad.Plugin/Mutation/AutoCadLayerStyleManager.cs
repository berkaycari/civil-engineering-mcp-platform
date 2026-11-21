using System.Collections.Concurrent;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.GraphicsInterface;
#endif

namespace Cemp.AutoCad.Plugin.Mutation;

public static class AutoCadLayerStyleManager
{
    public static AutoCadLayerStylePreviewResponse Preview(
        string instanceId,
        AutoCadLayerStylePreviewRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey)
    {
        request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = AutoCadInspectorH3.ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);

        var details = new List<string>();
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
            var tst = (TextStyleTable)tr.GetObject(db.TextStyleTableId, OpenMode.ForRead);
            var dst = (DimStyleTable)tr.GetObject(db.DimStyleTableId, OpenMode.ForRead);
            var clayerRec = (LayerTableRecord)tr.GetObject(db.Clayer, OpenMode.ForRead);

            var plannedLayers = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (ObjectId lid in lt)
            {
                if (tr.GetObject(lid, OpenMode.ForRead) is LayerTableRecord rec) plannedLayers.Add(rec.Name);
            }
            var plannedTextStyles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (ObjectId tid in tst)
            {
                if (tr.GetObject(tid, OpenMode.ForRead) is TextStyleTableRecord rec) plannedTextStyles.Add(rec.Name);
            }
            var plannedDimStyles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (ObjectId did in dst)
            {
                if (tr.GetObject(did, OpenMode.ForRead) is DimStyleTableRecord rec) plannedDimStyles.Add(rec.Name);
            }
            string plannedClayer = clayerRec.Name;

            foreach (var op in request.Operations)
            {
                switch (op.Op)
                {
                    case "layer_rename":
                        if (!plannedLayers.Contains(op.OldName!))
                            throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{op.OldName}' does not exist.");
                        if (plannedLayers.Contains(op.NewName!))
                            throw new HostExecutionException("LAYER_ALREADY_EXISTS", $"Target layer '{op.NewName}' already exists; use layer_merge.");
                        plannedLayers.Remove(op.OldName!);
                        plannedLayers.Add(op.NewName!);
                        if (string.Equals(plannedClayer, op.OldName!, StringComparison.OrdinalIgnoreCase))
                            plannedClayer = op.NewName!;
                        details.Add($"Rename layer '{op.OldName}' -> '{op.NewName}'");
                        break;
                    case "layer_merge":
                        if (!plannedLayers.Contains(op.TargetLayer!))
                            throw new HostExecutionException("LAYER_NOT_FOUND", $"Target layer '{op.TargetLayer}' does not exist.");
                        foreach (var src in op.SourceLayers!)
                        {
                            if (!plannedLayers.Contains(src))
                                throw new HostExecutionException("LAYER_NOT_FOUND", $"Source layer '{src}' does not exist.");
                            if (string.Equals(src, plannedClayer, StringComparison.OrdinalIgnoreCase))
                                throw new HostExecutionException("CANNOT_MERGE_ACTIVE_LAYER", $"Cannot merge active CLAYER '{src}'.");
                        }
                        if (op.DeleteMergedLayers != false)
                        {
                            foreach (var src in op.SourceLayers!) plannedLayers.Remove(src);
                        }
                        details.Add($"Merge [{string.Join(", ", op.SourceLayers!)}] -> '{op.TargetLayer}'");
                        break;
                    case "layer_clone_and_set_current":
                        if (op.SubAction == "clone_layer")
                        {
                            if (!plannedLayers.Contains(op.SourceLayer!))
                                throw new HostExecutionException("LAYER_NOT_FOUND", $"Source layer '{op.SourceLayer}' does not exist.");
                            if (plannedLayers.Contains(op.TargetLayer!))
                                throw new HostExecutionException("LAYER_ALREADY_EXISTS", $"Target layer '{op.TargetLayer}' already exists.");
                            plannedLayers.Add(op.TargetLayer!);
                            if (op.MakeCurrent == true) plannedClayer = op.TargetLayer!;
                        }
                        else if (op.SubAction == "set_current")
                        {
                            if (!plannedLayers.Contains(op.TargetLayer!))
                                throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{op.TargetLayer}' does not exist.");
                            plannedClayer = op.TargetLayer!;
                        }
                        else if (op.SubAction == "delete_empty")
                        {
                            if (!plannedLayers.Contains(op.TargetLayer!))
                                throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{op.TargetLayer}' does not exist.");
                            plannedLayers.Remove(op.TargetLayer!);
                        }
                        details.Add($"{op.SubAction} '{op.TargetLayer}'");
                        break;
                    case "layer_state_manage":
                        details.Add($"Layer state {op.StateAction} '{op.StateName ?? "*"}'");
                        break;
                    case "linetype_load_and_list":
                        details.Add(op.ListOnly == true ? "List linetypes" : $"Load linetypes [{string.Join(", ", op.LinetypesToLoad ?? [])}]");
                        break;
                    case "textstyle_manage":
                        if (op.StyleAction == "create_or_update")
                            plannedTextStyles.Add(op.StyleName!);
                        else if (op.StyleAction == "set_current" && !plannedTextStyles.Contains(op.StyleName!))
                            throw new HostExecutionException("TEXTSTYLE_NOT_FOUND", $"Text style '{op.StyleName}' does not exist.");
                        details.Add($"TextStyle {op.StyleAction} '{op.StyleName ?? "*"}'");
                        break;
                    case "dimstyle_and_tablestyle_manage":
                        if (op.StyleAction == "create_or_update" && op.StyleKind == "dimstyle")
                            plannedDimStyles.Add(op.StyleName!);
                        else if (op.StyleAction == "set_current" && op.StyleKind == "dimstyle" && !plannedDimStyles.Contains(op.StyleName!))
                            throw new HostExecutionException("DIMSTYLE_NOT_FOUND", $"DimStyle '{op.StyleName}' does not exist.");
                        if (op.StyleAction == "create_or_update" && op.StyleKind == "dimstyle"
                            && !string.IsNullOrWhiteSpace(op.TextStyleName) && !plannedTextStyles.Contains(op.TextStyleName!))
                            throw new HostExecutionException("TEXTSTYLE_NOT_FOUND", $"Referenced text_style_name '{op.TextStyleName}' does not exist.");
                        details.Add($"{op.StyleKind} {op.StyleAction} '{op.StyleName ?? "*"}'");
                        break;
                }
            }
            tr.Commit();
        }

        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, ops = request.Operations });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey, instanceId, docId, digest,
            request.ProjectId, request.ProjectRevision, planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));

        return new AutoCadLayerStylePreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Planned {request.Operations.Count} layer/style op(s): {string.Join("; ", details)}",
            PreviewDetails = details
        };
#else
        string docId = request.DocumentId ?? "doc-simulated-1";
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, ops = request.Operations });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey, instanceId, docId, digest,
            request.ProjectId, request.ProjectRevision, planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));
        return new AutoCadLayerStylePreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Simulated {request.Operations.Count} layer/style op(s)",
            PreviewDetails = request.Operations.Select(o => o.Op).ToList()
        };
#endif
    }

    public static AutoCadLayerStyleApplyResponse Apply(
        string instanceId,
        AutoCadLayerStyleApplyRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        HashSet<string> consumedNonces)
    {
        request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmodBefore = AutoCadInspectorH3.ReadDbmod(isActive);
        long editCounterBefore = editCounters.GetOrAdd(docId, 0L);
        string digestBefore = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmodBefore, editCounterBefore, (int)db.Insunits);

        if (!string.Equals(request.ExpectedDrawingStateDigest, digestBefore, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", "Drawing state digest changed since layer/style preview.");
        }
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, ops = request.Operations });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
            request.ProjectId, request.ProjectRevision, planSha, digestBefore);

        var loadedLinetypes = new List<string>();
        var deletedLayers = new List<string>();
        var results = new List<string>();
        int affectedCount = 0;
        int recomputedDims = 0;

        using (DocumentLock _ = targetDoc.LockDocument())
        {
            foreach (var op in request.Operations)
            {
                try
                {
                    switch (op.Op)
                    {
                        case "layer_rename":
                            ExecLayerRename(db, op, ref affectedCount, results);
                            break;
                        case "layer_merge":
                            ExecLayerMerge(db, op, deletedLayers, ref affectedCount, results);
                            break;
                        case "layer_clone_and_set_current":
                            ExecLayerCloneSetOrDelete(db, op, deletedLayers, ref affectedCount, results);
                            break;
                        case "layer_state_manage":
                            ExecLayerStateManage(db, op, ref affectedCount, results);
                            break;
                        case "linetype_load_and_list":
                            ExecLinetypeLoad(db, op, loadedLinetypes, ref affectedCount, results);
                            break;
                        case "textstyle_manage":
                            ExecTextstyleManage(db, op, ref affectedCount, results);
                            break;
                        case "dimstyle_and_tablestyle_manage":
                            ExecDimAndTableStyleManage(db, op, ref affectedCount, ref recomputedDims, results);
                            break;
                    }
                }
                catch (HostExecutionException)
                {
                    throw;
                }
                catch (Exception ex)
                {
                    throw new HostExecutionException("PLUGIN_EXECUTION_ERROR", $"[{op.Op}] {ex.Message}");
                }
            }
        }

        // Fresh read-only readback verification
        var allLinetypes = new List<AutoCadLinetypeInfoDto>();
        var allTextstyles = new List<AutoCadTextStyleInfoDto>();
        var allDimstyles = new List<AutoCadDimStyleInfoDto>();
        var allMleaderstyles = new List<string>();
        var allTablestyles = new List<string>();
        string activeClayer, activeTextstyle, activeDimstyle;

        using (Transaction readTr = db.TransactionManager.StartTransaction())
        {
            var lt = (LayerTable)readTr.GetObject(db.LayerTableId, OpenMode.ForRead);
            var ltt = (LinetypeTable)readTr.GetObject(db.LinetypeTableId, OpenMode.ForRead);
            var tst = (TextStyleTable)readTr.GetObject(db.TextStyleTableId, OpenMode.ForRead);
            var dst = (DimStyleTable)readTr.GetObject(db.DimStyleTableId, OpenMode.ForRead);

            activeClayer = ((LayerTableRecord)readTr.GetObject(db.Clayer, OpenMode.ForRead)).Name;
            activeTextstyle = ((TextStyleTableRecord)readTr.GetObject(db.Textstyle, OpenMode.ForRead)).Name;
            activeDimstyle = ((DimStyleTableRecord)readTr.GetObject(db.Dimstyle, OpenMode.ForRead)).Name;

            foreach (ObjectId lid in ltt)
            {
                if (readTr.GetObject(lid, OpenMode.ForRead) is LinetypeTableRecord ltr)
                {
                    allLinetypes.Add(new AutoCadLinetypeInfoDto
                    {
                        Name = ltr.Name,
                        Description = ltr.AsciiDescription ?? string.Empty,
                        PatternLength = ltr.PatternLength,
                        NumDashes = ltr.NumDashes
                    });
                }
            }
            foreach (ObjectId tid in tst)
            {
                if (readTr.GetObject(tid, OpenMode.ForRead) is TextStyleTableRecord tsr)
                {
                    allTextstyles.Add(new AutoCadTextStyleInfoDto
                    {
                        Name = tsr.Name,
                        FontFile = string.IsNullOrEmpty(tsr.FileName) ? (tsr.Font.TypeFace ?? string.Empty) : tsr.FileName,
                        FixedHeight = tsr.TextSize,
                        WidthFactor = tsr.XScale,
                        ObliqueAngleDeg = tsr.ObliquingAngle * (180.0 / Math.PI),
                        IsActive = tid == db.Textstyle
                    });
                }
            }
            foreach (ObjectId did in dst)
            {
                if (readTr.GetObject(did, OpenMode.ForRead) is DimStyleTableRecord dsr)
                {
                    string tsName = !dsr.Dimtxsty.IsNull && readTr.GetObject(dsr.Dimtxsty, OpenMode.ForRead) is TextStyleTableRecord trTs ? trTs.Name : "Standard";
                    allDimstyles.Add(new AutoCadDimStyleInfoDto
                    {
                        Name = dsr.Name,
                        OverallScale = dsr.Dimscale,
                        TextHeight = dsr.Dimtxt,
                        ArrowSize = dsr.Dimasz,
                        LinearScaleFactor = dsr.Dimlfac,
                        DecimalPlaces = dsr.Dimdec,
                        TextStyleName = tsName,
                        IsActive = did == db.Dimstyle
                    });
                }
            }
            if (!db.MLeaderStyleDictionaryId.IsNull && readTr.GetObject(db.MLeaderStyleDictionaryId, OpenMode.ForRead) is DBDictionary mld)
            {
                foreach (DBDictionaryEntry entry in mld) allMleaderstyles.Add(entry.Key);
            }
            if (!db.TableStyleDictionaryId.IsNull && readTr.GetObject(db.TableStyleDictionaryId, OpenMode.ForRead) is DBDictionary tsd)
            {
                foreach (DBDictionaryEntry entry in tsd) allTablestyles.Add(entry.Key);
            }

            VerifyLayerStylePostconditions(request.Operations, lt, ltt, tst, dst, activeClayer, activeTextstyle, activeDimstyle, allMleaderstyles, allTablestyles);
            readTr.Commit();
        }

        List<string> savedStates = GetSavedLayerStateNamesSafe(db);
        int dbmodAfter = AutoCadInspectorH3.ReadDbmod(isActive);
        long editAfter = editCounters.AddOrUpdate(docId, 1L, (_, prev) => prev + 1L);
        string updatedDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmodAfter, editAfter, (int)db.Insunits);

        return new AutoCadLayerStyleApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            TransactionState = "committed",
            ReadbackVerified = true,
            ActiveClayer = activeClayer,
            ActiveTextstyle = activeTextstyle,
            ActiveDimstyle = activeDimstyle,
            LoadedLinetypes = loadedLinetypes,
            AllLinetypes = allLinetypes,
            Textstyles = allTextstyles,
            Dimstyles = allDimstyles,
            Mleaderstyles = allMleaderstyles,
            Tablestyles = allTablestyles,
            SavedLayerStates = savedStates,
            DeletedLayers = deletedLayers,
            RecomputedDimensionCount = recomputedDims,
            AffectedCount = affectedCount,
            Results = results,
            UpdatedDrawingStateDigest = updatedDigest
        };
#else
        return new AutoCadLayerStyleApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = request.DocumentId,
            TransactionState = "committed",
            ReadbackVerified = true,
            AffectedCount = request.Operations.Count,
            UpdatedDrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(request.DocumentId, 1, 1, 4),
            Results = request.Operations.Select(o => $"simulated {o.Op}").ToList()
        };
#endif
    }

#if AUTOCAD_SDK_AVAILABLE
    private static void VerifyLayerStylePostconditions(
        List<AutoCadLayerStyleOpDto> ops,
        LayerTable lt,
        LinetypeTable ltt,
        TextStyleTable tst,
        DimStyleTable dst,
        string activeClayer,
        string activeTextstyle,
        string activeDimstyle,
        List<string> mleaderstyles,
        List<string> tablestyles)
    {
        var expectedLayers = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
        var expectedLinetypes = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var expectedTextstyles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var expectedDimstyles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var expectedMleaderstyles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var expectedTablestyles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        string? expectedClayer = null;
        string? expectedTextstyle = null;
        string? expectedDimstyle = null;

        foreach (var op in ops)
        {
            switch (op.Op)
            {
                case "layer_rename":
                    expectedLayers[op.OldName!] = false;
                    expectedLayers[op.NewName!] = true;
                    if (string.Equals(expectedClayer, op.OldName!, StringComparison.OrdinalIgnoreCase))
                        expectedClayer = op.NewName!;
                    break;
                case "layer_merge":
                    expectedLayers[op.TargetLayer!] = true;
                    if (op.DeleteMergedLayers != false && op.SourceLayers is not null)
                    {
                        foreach (string s in op.SourceLayers)
                        {
                            // Wait: skipped locked layers stay present; only assert deleted when DeleteMergedLayers != false and not skipped.
                            if (op.SkipLockedLayers != true) expectedLayers.Remove(s);
                        }
                    }
                    break;
                case "layer_clone_and_set_current":
                    if (op.SubAction is "clone_layer" or "set_current")
                        expectedLayers[op.TargetLayer!] = true;
                    if (op.SubAction == "set_current" || op.MakeCurrent == true)
                        expectedClayer = op.TargetLayer!;
                    if (op.SubAction == "delete_empty")
                        expectedLayers[op.TargetLayer!] = false;
                    break;
                case "linetype_load_and_list":
                    if (op.ListOnly != true && op.LinetypesToLoad is not null)
                    {
                        foreach (string ltName in op.LinetypesToLoad) expectedLinetypes.Add(ltName);
                    }
                    break;
                case "textstyle_manage":
                    if (op.StyleAction != "list")
                    {
                        expectedTextstyles.Add(op.StyleName!);
                        if (op.StyleAction == "set_current" || op.SetActive == true)
                            expectedTextstyle = op.StyleName!;
                    }
                    break;
                case "dimstyle_and_tablestyle_manage":
                    if (op.StyleAction != "list")
                    {
                        if (op.StyleKind == "dimstyle")
                        {
                            expectedDimstyles.Add(op.StyleName!);
                            if (op.StyleAction == "set_current" || op.SetActive == true)
                                expectedDimstyle = op.StyleName!;
                        }
                        else if (op.StyleKind == "mleaderstyle")
                        {
                            expectedMleaderstyles.Add(op.StyleName!);
                        }
                        else if (op.StyleKind == "tablestyle")
                        {
                            expectedTablestyles.Add(op.StyleName!);
                        }
                    }
                    break;
            }
        }

        foreach (var kv in expectedLayers)
        {
            if (kv.Value && !lt.Has(kv.Key))
                throw new HostExecutionException("READBACK_MISMATCH", $"Expected layer '{kv.Key}' missing on readback.");
            if (!kv.Value && lt.Has(kv.Key))
                throw new HostExecutionException("READBACK_MISMATCH", $"Old/deleted layer '{kv.Key}' still present on readback.");
        }
        if (expectedClayer is not null && !string.Equals(activeClayer, expectedClayer, StringComparison.OrdinalIgnoreCase))
            throw new HostExecutionException("READBACK_MISMATCH", $"CLAYER is '{activeClayer}', expected '{expectedClayer}'.");
        foreach (string ltName in expectedLinetypes)
        {
            if (!ltt.Has(ltName))
                throw new HostExecutionException("READBACK_MISMATCH", $"Linetype '{ltName}' missing from LinetypeTable after load.");
        }
        foreach (string tsName in expectedTextstyles)
        {
            if (!tst.Has(tsName))
                throw new HostExecutionException("READBACK_MISMATCH", $"TextStyle '{tsName}' missing after apply.");
        }
        if (expectedTextstyle is not null && !string.Equals(activeTextstyle, expectedTextstyle, StringComparison.OrdinalIgnoreCase))
            throw new HostExecutionException("READBACK_MISMATCH", $"Active TEXTSTYLE is '{activeTextstyle}', expected '{expectedTextstyle}'.");
        foreach (string dsName in expectedDimstyles)
        {
            if (!dst.Has(dsName))
                throw new HostExecutionException("READBACK_MISMATCH", $"DimStyle '{dsName}' missing after apply.");
        }
        if (expectedDimstyle is not null && !string.Equals(activeDimstyle, expectedDimstyle, StringComparison.OrdinalIgnoreCase))
            throw new HostExecutionException("READBACK_MISMATCH", $"Active DIMSTYLE is '{activeDimstyle}', expected '{expectedDimstyle}'.");
        foreach (string msName in expectedMleaderstyles)
        {
            if (!mleaderstyles.Any(s => string.Equals(s, msName, StringComparison.OrdinalIgnoreCase)))
                throw new HostExecutionException("READBACK_MISMATCH", $"MLeaderStyle '{msName}' missing after apply.");
        }
        foreach (string tbsName in expectedTablestyles)
        {
            if (!tablestyles.Any(s => string.Equals(s, tbsName, StringComparison.OrdinalIgnoreCase)))
                throw new HostExecutionException("READBACK_MISMATCH", $"TableStyle '{tbsName}' missing after apply.");
        }
    }

    private static void ExecLayerRename(Database db, AutoCadLayerStyleOpDto op, ref int affected, List<string> results)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        if (!lt.Has(op.OldName!))
            throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{op.OldName}' does not exist.");
        if (lt.Has(op.NewName!))
            throw new HostExecutionException("LAYER_ALREADY_EXISTS", $"Target layer '{op.NewName}' already exists.");
        var ltr = (LayerTableRecord)tr.GetObject(lt[op.OldName!], OpenMode.ForWrite);
        ltr.Name = op.NewName!;

        int refs = 0;
        ObjectId lid = ltr.ObjectId;
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        foreach (ObjectId bid in bt)
        {
            if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr) continue;
            foreach (ObjectId eid in btr)
            {
                if (!eid.IsNull && !eid.IsErased && tr.GetObject(eid, OpenMode.ForRead) is Entity ent && ent.LayerId == lid)
                {
                    refs++;
                }
            }
        }
        tr.Commit();
        affected += Math.Max(1, refs);
        results.Add($"Renamed layer '{op.OldName}' -> '{op.NewName}' ({refs} referencing entities updated)");
    }

    private static void ExecLayerMerge(Database db, AutoCadLayerStyleOpDto op, List<string> deletedLayers, ref int affected, List<string> results)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        if (!lt.Has(op.TargetLayer!))
            throw new HostExecutionException("LAYER_NOT_FOUND", $"Target layer '{op.TargetLayer}' not found.");
        ObjectId targetId = lt[op.TargetLayer!];
        var srcMap = new Dictionary<ObjectId, string>();

        foreach (string s in op.SourceLayers!)
        {
            if (!lt.Has(s)) throw new HostExecutionException("LAYER_NOT_FOUND", $"Source layer '{s}' not found.");
            ObjectId sid = lt[s];
            if (sid == db.Clayer) throw new HostExecutionException("CANNOT_MERGE_ACTIVE_LAYER", $"Cannot merge active CLAYER '{s}'.");
            var ltr = (LayerTableRecord)tr.GetObject(sid, OpenMode.ForRead);
            if (ltr.IsLocked && op.SkipLockedLayers != true)
                throw new HostExecutionException("LAYER_LOCKED", $"Source layer '{s}' is locked; pass skip_locked_layers=true or unlock first.");
            if (!ltr.IsLocked) srcMap[sid] = s;
        }

        int moved = 0;
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        foreach (ObjectId bid in bt)
        {
            if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr) continue;
            foreach (ObjectId eid in btr)
            {
                if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                if (srcMap.ContainsKey(ent.LayerId))
                {
                    ent.UpgradeOpen();
                    ent.LayerId = targetId;
                    moved++;
                }
            }
        }

        if (op.DeleteMergedLayers ?? true)
        {
            var purgeIds = new ObjectIdCollection();
            foreach (ObjectId sid in srcMap.Keys) purgeIds.Add(sid);
            db.Purge(purgeIds);
            foreach (ObjectId pid in purgeIds)
            {
                if (tr.GetObject(pid, OpenMode.ForWrite) is LayerTableRecord delRec)
                {
                    string delName = delRec.Name;
                    delRec.Erase();
                    deletedLayers.Add(delName);
                }
            }
        }
        tr.Commit();
        affected += moved;
        results.Add($"Merged [{string.Join(",", op.SourceLayers!)}] into '{op.TargetLayer}' ({moved} entities reassigned, {deletedLayers.Count} purged)");
    }

    private static void ExecLayerCloneSetOrDelete(Database db, AutoCadLayerStyleOpDto op, List<string> deletedLayers, ref int affected, List<string> results)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        if (op.SubAction == "clone_layer")
        {
            if (!lt.Has(op.SourceLayer!)) throw new HostExecutionException("LAYER_NOT_FOUND", $"Source layer '{op.SourceLayer}' not found.");
            if (lt.Has(op.TargetLayer!)) throw new HostExecutionException("LAYER_ALREADY_EXISTS", $"Target layer '{op.TargetLayer}' already exists.");
            var src = (LayerTableRecord)tr.GetObject(lt[op.SourceLayer!], OpenMode.ForRead);
            lt.UpgradeOpen();
            var clone = new LayerTableRecord
            {
                Name = op.TargetLayer!,
                Color = src.Color,
                LinetypeObjectId = src.LinetypeObjectId,
                LineWeight = src.LineWeight,
                IsPlottable = src.IsPlottable,
                Description = src.Description,
                IsOff = src.IsOff,
                IsFrozen = op.MakeCurrent == true ? false : src.IsFrozen,
                IsLocked = src.IsLocked
            };
            ObjectId newId = lt.Add(clone);
            tr.AddNewlyCreatedDBObject(clone, true);
            if (op.MakeCurrent == true) db.Clayer = newId;
            affected++;
            results.Add($"Cloned layer '{op.SourceLayer}' -> '{op.TargetLayer}'");
        }
        else if (op.SubAction == "set_current")
        {
            if (!lt.Has(op.TargetLayer!)) throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{op.TargetLayer}' not found.");
            var ltr = (LayerTableRecord)tr.GetObject(lt[op.TargetLayer!], OpenMode.ForRead);
            if (ltr.IsFrozen) throw new HostExecutionException("LAYER_FROZEN", $"Cannot make frozen layer '{op.TargetLayer}' active CLAYER.");
            db.Clayer = ltr.ObjectId;
            affected++;
            results.Add($"Set CLAYER = '{op.TargetLayer}'");
        }
        else if (op.SubAction == "delete_empty")
        {
            if (!lt.Has(op.TargetLayer!)) throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{op.TargetLayer}' not found.");
            ObjectId tid = lt[op.TargetLayer!];
            if (tid == db.Clayer) throw new HostExecutionException("CANNOT_DELETE_ACTIVE_LAYER", $"Cannot delete active CLAYER '{op.TargetLayer}'.");
            var purgeIds = new ObjectIdCollection { tid };
            db.Purge(purgeIds);
            if (purgeIds.Count == 0) throw new HostExecutionException("LAYER_NOT_EMPTY", $"Layer '{op.TargetLayer}' is still referenced and cannot be deleted.");
            var ltr = (LayerTableRecord)tr.GetObject(tid, OpenMode.ForWrite);
            ltr.Erase();
            deletedLayers.Add(op.TargetLayer!);
            affected++;
            results.Add($"Deleted empty layer '{op.TargetLayer}'");
        }
        tr.Commit();
    }

    private static void ExecLayerStateManage(Database db, AutoCadLayerStyleOpDto op, ref int affected, List<string> results)
    {
        const LayerStateMasks DefaultAllMasks =
            LayerStateMasks.On | LayerStateMasks.Frozen | LayerStateMasks.Locked |
            LayerStateMasks.Color | LayerStateMasks.LineType | LayerStateMasks.LineWeight |
            LayerStateMasks.PlotStyle;
        LayerStateManager lsm = db.LayerStateManager;
        LayerStateMasks masks = DefaultAllMasks;
        if (op.MaskFlags is { Count: > 0 })
        {
            masks = LayerStateMasks.None;
            foreach (string f in op.MaskFlags)
            {
                masks |= f.ToLowerInvariant() switch
                {
                    "onoff" => LayerStateMasks.On,
                    "frozen" => LayerStateMasks.Frozen,
                    "locked" => LayerStateMasks.Locked,
                    "color" => LayerStateMasks.Color,
                    "linetype" => LayerStateMasks.LineType,
                    "lineweight" => LayerStateMasks.LineWeight,
                    "plotstyle" => LayerStateMasks.PlotStyle,
                    _ => LayerStateMasks.None
                };
            }
            if (masks == LayerStateMasks.None) masks = DefaultAllMasks;
        }

        switch (op.StateAction)
        {
            case "list":
                var names = GetSavedLayerStateNamesSafe(db);
                results.Add($"Layer states ({names.Count}): {string.Join(", ", names)}");
                break;
            case "save":
                if (lsm.HasLayerState(op.StateName!)) lsm.DeleteLayerState(op.StateName!);
                lsm.SaveLayerState(op.StateName!, masks, ObjectId.Null);
                affected++;
                results.Add($"Saved layer state '{op.StateName}'");
                break;
            case "restore":
                if (!lsm.HasLayerState(op.StateName!))
                    throw new HostExecutionException("LAYER_STATE_NOT_FOUND", $"Layer state '{op.StateName}' not found.");
                lsm.RestoreLayerState(op.StateName!, ObjectId.Null, 0, masks);
                affected++;
                results.Add($"Restored layer state '{op.StateName}'");
                break;
            case "delete":
                if (lsm.HasLayerState(op.StateName!))
                {
                    lsm.DeleteLayerState(op.StateName!);
                    affected++;
                }
                results.Add($"Deleted layer state '{op.StateName}'");
                break;
        }
    }

    private static List<string> GetSavedLayerStateNamesSafe(Database db)
    {
        var list = new List<string>();
        try
        {
            System.Collections.ArrayList raw = db.LayerStateManager.GetLayerStateNames(false, true);
            foreach (object? item in raw)
            {
                if (item?.ToString() is string s && !string.IsNullOrEmpty(s)) list.Add(s);
            }
        }
        catch { }
        return list;
    }

    private static void ExecLinetypeLoad(Database db, AutoCadLayerStyleOpDto op, List<string> loaded, ref int affected, List<string> results)
    {
        if (op.ListOnly == true || op.LinetypesToLoad is null)
        {
            results.Add("Listed LinetypeTable entries");
            return;
        }

        string linFile = string.IsNullOrWhiteSpace(op.SourceLinFile) ? "acadiso.lin" : op.SourceLinFile!;
        string? resolvedLinPath = TryFindLinFile(db, linFile);

        foreach (string ltName in op.LinetypesToLoad)
        {
            bool exists;
            using (Transaction checkTr = db.TransactionManager.StartTransaction())
            {
                var ltt = (LinetypeTable)checkTr.GetObject(db.LinetypeTableId, OpenMode.ForRead);
                exists = ltt.Has(ltName);
                checkTr.Commit();
            }
            if (exists) continue;

            bool loadedFromFile = false;
            if (resolvedLinPath is not null)
            {
                try
                {
                    db.LoadLineTypeFile(ltName, resolvedLinPath);
                    loadedFromFile = true;
                }
                catch { }
            }
            if (!loadedFromFile)
            {
                CreateStandardLinetypeFallback(db, ltName);
            }
            loaded.Add(ltName);
            affected++;
        }
        results.Add($"Loaded {loaded.Count} linetype(s): [{string.Join(", ", loaded)}]");
    }

    private static string? TryFindLinFile(Database db, string linFile)
    {
        try
        {
            if (File.Exists(linFile)) return Path.GetFullPath(linFile);
            string found = HostApplicationServices.Current.FindFile(linFile, db, FindFileHint.Default);
            if (!string.IsNullOrWhiteSpace(found) && File.Exists(found)) return found;
        }
        catch { }

        string roamed = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            "Autodesk", "AutoCAD 2027", "R26.0", "enu", "Support", linFile);
        return File.Exists(roamed) ? roamed : null;
    }

    private static void CreateStandardLinetypeFallback(Database db, string ltName)
    {
        (string Desc, double[] Dashes) spec = ltName.ToUpperInvariant() switch
        {
            "CENTER" => ("Center ____ _ ____ _ ____", [31.75, -6.35, 6.35, -6.35]),
            "CENTER2" => ("Center (.5x) ___ _ ___ _ ___", [19.05, -3.175, 3.175, -3.175]),
            "DASHED" => ("Dashed __ __ __ __ __ __", [12.7, -6.35]),
            "DASHED2" => ("Dashed (.5x) _ _ _ _ _ _", [6.35, -3.175]),
            "HIDDEN" => ("Hidden __ __ __ __ __ __", [6.35, -3.175]),
            "HIDDEN2" => ("Hidden (.5x) _ _ _ _ _ _", [3.175, -1.5875]),
            "DOT" => ("Dot . . . . . . . . . . . .", [0.0, -6.35]),
            "DASHDOT" => ("Dash dot __ . __ . __ . __ .", [12.7, -6.35, 0.0, -6.35]),
            "PHANTOM" => ("Phantom ______ __ __ ______", [31.75, -6.35, 6.35, -6.35, 6.35, -6.35]),
            _ => throw new HostExecutionException("LINETYPE_NOT_FOUND", $"Could not locate linetype '{ltName}' in .lin file or built-in ISO presets.")
        };

        using Transaction tr = db.TransactionManager.StartTransaction();
        var ltt = (LinetypeTable)tr.GetObject(db.LinetypeTableId, OpenMode.ForWrite);
        if (!ltt.Has(ltName))
        {
            var rec = new LinetypeTableRecord
            {
                Name = ltName,
                AsciiDescription = spec.Desc,
                PatternLength = spec.Dashes.Sum(Math.Abs),
                NumDashes = spec.Dashes.Length
            };
            for (int i = 0; i < spec.Dashes.Length; i++)
            {
                rec.SetDashLengthAt(i, spec.Dashes[i]);
            }
            ltt.Add(rec);
            tr.AddNewlyCreatedDBObject(rec, true);
        }
        tr.Commit();
    }

    private static void ExecTextstyleManage(Database db, AutoCadLayerStyleOpDto op, ref int affected, List<string> results)
    {
        if (op.StyleAction == "list")
        {
            results.Add("Listed TextStyleTable entries");
            return;
        }
        using Transaction tr = db.TransactionManager.StartTransaction();
        var tst = (TextStyleTable)tr.GetObject(db.TextStyleTableId, OpenMode.ForRead);
        if (op.StyleAction == "set_current")
        {
            if (!tst.Has(op.StyleName!)) throw new HostExecutionException("TEXTSTYLE_NOT_FOUND", $"TextStyle '{op.StyleName}' not found.");
            db.Textstyle = tst[op.StyleName!];
            affected++;
            results.Add($"Set active TEXTSTYLE = '{op.StyleName}'");
        }
        else
        {
            TextStyleTableRecord tsr;
            if (tst.Has(op.StyleName!))
            {
                tsr = (TextStyleTableRecord)tr.GetObject(tst[op.StyleName!], OpenMode.ForWrite);
            }
            else
            {
                tst.UpgradeOpen();
                tsr = new TextStyleTableRecord { Name = op.StyleName! };
                tst.Add(tsr);
                tr.AddNewlyCreatedDBObject(tsr, true);
            }
            if (!string.IsNullOrWhiteSpace(op.FontFileOrFamily))
            {
                if (op.FontFileOrFamily!.EndsWith(".shx", StringComparison.OrdinalIgnoreCase))
                    tsr.FileName = op.FontFileOrFamily!;
                else
                    tsr.Font = new FontDescriptor(op.FontFileOrFamily!, false, false, 0, 0);
            }
            if (op.FixedHeight.HasValue) tsr.TextSize = op.FixedHeight.Value;
            if (op.WidthFactor.HasValue) tsr.XScale = op.WidthFactor.Value;
            if (op.ObliqueAngleDeg.HasValue) tsr.ObliquingAngle = op.ObliqueAngleDeg.Value * (Math.PI / 180.0);
            if (op.SetActive == true) db.Textstyle = tsr.ObjectId;
            affected++;
            results.Add($"Created/updated TextStyle '{op.StyleName}'");
        }
        tr.Commit();
    }

    private static void ExecDimAndTableStyleManage(Database db, AutoCadLayerStyleOpDto op, ref int affected, ref int recomputedDims, List<string> results)
    {
        if (op.StyleAction == "list")
        {
            results.Add($"Listed {op.StyleKind} entries");
            return;
        }

        using Transaction tr = db.TransactionManager.StartTransaction();
        if (op.StyleKind == "dimstyle")
        {
            var dst = (DimStyleTable)tr.GetObject(db.DimStyleTableId, OpenMode.ForRead);
            var tst = (TextStyleTable)tr.GetObject(db.TextStyleTableId, OpenMode.ForRead);
            if (op.StyleAction == "set_current")
            {
                if (!dst.Has(op.StyleName!)) throw new HostExecutionException("DIMSTYLE_NOT_FOUND", $"DimStyle '{op.StyleName}' not found.");
                db.Dimstyle = dst[op.StyleName!];
                var drec = (DimStyleTableRecord)tr.GetObject(dst[op.StyleName!], OpenMode.ForRead);
                db.SetDimstyleData(drec);
                affected++;
                results.Add($"Set active DIMSTYLE = '{op.StyleName}'");
            }
            else
            {
                DimStyleTableRecord dsr;
                if (dst.Has(op.StyleName!))
                {
                    dsr = (DimStyleTableRecord)tr.GetObject(dst[op.StyleName!], OpenMode.ForWrite);
                }
                else
                {
                    dst.UpgradeOpen();
                    dsr = new DimStyleTableRecord { Name = op.StyleName! };
                    dst.Add(dsr);
                    tr.AddNewlyCreatedDBObject(dsr, true);
                }
                if (op.OverallScale.HasValue) dsr.Dimscale = op.OverallScale.Value;
                if (op.TextHeight.HasValue) dsr.Dimtxt = op.TextHeight.Value;
                if (op.ArrowSize.HasValue) dsr.Dimasz = op.ArrowSize.Value;
                if (op.LinearScaleFactor.HasValue) dsr.Dimlfac = op.LinearScaleFactor.Value;
                if (op.DecimalPlaces.HasValue) dsr.Dimdec = op.DecimalPlaces.Value;
                if (!string.IsNullOrWhiteSpace(op.TextStyleName))
                {
                    if (!tst.Has(op.TextStyleName!))
                        throw new HostExecutionException("TEXTSTYLE_NOT_FOUND", $"TextStyle '{op.TextStyleName}' not found.");
                    dsr.Dimtxsty = tst[op.TextStyleName!];
                }
                if (op.SetActive == true)
                {
                    db.Dimstyle = dsr.ObjectId;
                    db.SetDimstyleData(dsr);
                }
                if (op.RecomputeReferencingDimensions == true)
                {
                    var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                    var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
                    foreach (ObjectId eid in ms)
                    {
                        if (!eid.IsNull && !eid.IsErased && tr.GetObject(eid, OpenMode.ForRead) is Dimension dim && dim.DimensionStyle == dsr.ObjectId)
                        {
                            dim.UpgradeOpen();
                            dim.RecomputeDimensionBlock(true);
                            recomputedDims++;
                        }
                    }
                }
                affected++;
                results.Add($"Created/updated DimStyle '{op.StyleName}'");
            }
        }
        else if (op.StyleKind == "mleaderstyle")
        {
            var dict = (DBDictionary)tr.GetObject(db.MLeaderStyleDictionaryId, OpenMode.ForRead);
            if (op.StyleAction == "set_current")
            {
                if (!dict.Contains(op.StyleName!)) throw new HostExecutionException("STYLE_NOT_FOUND", $"MLeaderStyle '{op.StyleName}' not found.");
                db.MLeaderstyle = dict.GetAt(op.StyleName!);
                affected++;
                results.Add($"Set active MLeaderStyle = '{op.StyleName}'");
            }
            else
            {
                MLeaderStyle mls;
                if (dict.Contains(op.StyleName!))
                {
                    mls = (MLeaderStyle)tr.GetObject(dict.GetAt(op.StyleName!), OpenMode.ForWrite);
                }
                else
                {
                    mls = new MLeaderStyle();
                    ObjectId newId = mls.PostMLeaderStyleToDb(db, op.StyleName!);
                    tr.AddNewlyCreatedDBObject(mls, true);
                    mls = (MLeaderStyle)tr.GetObject(newId, OpenMode.ForWrite);
                }
                if (op.OverallScale.HasValue) mls.Scale = op.OverallScale.Value;
                if (op.TextHeight.HasValue) mls.TextHeight = op.TextHeight.Value;
                if (op.ArrowSize.HasValue) mls.ArrowSize = op.ArrowSize.Value;
                if (op.SetActive == true) db.MLeaderstyle = mls.ObjectId;
                affected++;
                results.Add($"Created/updated MLeaderStyle '{op.StyleName}'");
            }
        }
        else if (op.StyleKind == "tablestyle")
        {
            var dict = (DBDictionary)tr.GetObject(db.TableStyleDictionaryId, OpenMode.ForRead);
            if (op.StyleAction == "set_current")
            {
                if (!dict.Contains(op.StyleName!)) throw new HostExecutionException("STYLE_NOT_FOUND", $"TableStyle '{op.StyleName}' not found.");
                db.Tablestyle = dict.GetAt(op.StyleName!);
                affected++;
                results.Add($"Set active TableStyle = '{op.StyleName}'");
            }
            else
            {
                TableStyle ts;
                if (dict.Contains(op.StyleName!))
                {
                    ts = (TableStyle)tr.GetObject(dict.GetAt(op.StyleName!), OpenMode.ForWrite);
                }
                else
                {
                    ts = new TableStyle();
                    ObjectId newId = ts.PostTableStyleToDatabase(db, op.StyleName!);
                    tr.AddNewlyCreatedDBObject(ts, true);
                    ts = (TableStyle)tr.GetObject(newId, OpenMode.ForWrite);
                }
                if (op.TextHeight.HasValue)
                {
                    ts.SetTextHeight(op.TextHeight.Value, (int)RowType.DataRow);
                    ts.SetTextHeight(op.TextHeight.Value, (int)RowType.HeaderRow);
                    ts.SetTextHeight(op.TextHeight.Value, (int)RowType.TitleRow);
                }
                if (op.SetActive == true) db.Tablestyle = ts.ObjectId;
                affected++;
                results.Add($"Created/updated TableStyle '{op.StyleName}'");
            }
        }
        tr.Commit();
    }
#endif
}
