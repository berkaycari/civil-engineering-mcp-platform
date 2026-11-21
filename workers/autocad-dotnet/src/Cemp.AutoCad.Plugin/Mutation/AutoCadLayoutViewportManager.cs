using System.Collections.Concurrent;
using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
using Autodesk.AutoCAD.PlottingServices;
#endif

namespace Cemp.AutoCad.Plugin.Mutation;

public static class AutoCadLayoutViewportManager
{
    public static AutoCadLayoutViewportPreviewResponse Preview(
        string instanceId,
        AutoCadLayoutViewportPreviewRequest request,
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
        List<AutoCadLayoutInfoDto> layoutsSnap;
        List<AutoCadViewportDetailDto> viewportsSnap;

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            layoutsSnap = CollectLayouts(db, tr);
            viewportsSnap = CollectViewports(db, tr);

            var plannedLayouts = layoutsSnap.ToDictionary(l => l.Name, l => l, StringComparer.OrdinalIgnoreCase);
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            var msId = bt[BlockTableRecord.ModelSpace];

            foreach (var op in request.Operations)
            {
                switch (op.Op)
                {
                    case "layout_lifecycle":
                    {
                        string sub = op.SubAction!;
                        string ln = op.LayoutName!;
                        if (sub == "create")
                        {
                            if (plannedLayouts.ContainsKey(ln))
                            {
                                throw new HostExecutionException("LAYOUT_ALREADY_EXISTS", $"Layout '{ln}' already exists.");
                            }
                            plannedLayouts[ln] = new AutoCadLayoutInfoDto
                            {
                                Name = ln,
                                TabOrder = plannedLayouts.Count,
                                IsModelType = false
                            };
                            details.Add($"Create layout '{ln}'");
                        }
                        else if (sub is "copy" or "rename")
                        {
                            if (!plannedLayouts.TryGetValue(ln, out var existing))
                            {
                                throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Source layout '{ln}' not found.");
                            }
                            if (existing.IsModelType && sub == "rename")
                            {
                                throw new HostExecutionException("ERR_PROTECTED_LAYOUT", "Cannot rename Model layout.");
                            }
                            if (plannedLayouts.ContainsKey(op.TargetLayoutName!))
                            {
                                throw new HostExecutionException("LAYOUT_ALREADY_EXISTS", $"Target layout '{op.TargetLayoutName}' already exists.");
                            }
                            if (sub == "rename")
                            {
                                plannedLayouts.Remove(ln);
                            }
                            plannedLayouts[op.TargetLayoutName!] = new AutoCadLayoutInfoDto
                            {
                                Name = op.TargetLayoutName!,
                                TabOrder = plannedLayouts.Count,
                                IsModelType = false
                            };
                            details.Add($"{sub} layout '{ln}' -> '{op.TargetLayoutName}'");
                        }
                        else if (sub == "delete")
                        {
                            if (!plannedLayouts.TryGetValue(ln, out var existing))
                            {
                                throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{ln}' not found.");
                            }
                            if (existing.IsModelType)
                            {
                                throw new HostExecutionException("ERR_PROTECTED_LAYOUT", "Cannot delete Model layout.");
                            }
                            int paperCount = plannedLayouts.Values.Count(l => !l.IsModelType);
                            if (paperCount <= 1)
                            {
                                throw new HostExecutionException("ERR_LAST_PAPERSPACE_LAYOUT", "Cannot delete the last remaining PaperSpace layout.");
                            }
                            plannedLayouts.Remove(ln);
                            details.Add($"Delete layout '{ln}'");
                        }
                        else if (sub == "set_current")
                        {
                            if (!plannedLayouts.ContainsKey(ln))
                            {
                                throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{ln}' not found.");
                            }
                            details.Add($"Activate layout '{ln}'");
                        }
                        break;
                    }

                    case "layout_reorder_and_page_setup":
                    {
                        if (!plannedLayouts.TryGetValue(op.LayoutName!, out var existing))
                        {
                            throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{op.LayoutName}' not found.");
                        }
                        if (existing.IsModelType && op.TabOrder is not null && op.TabOrder != 0)
                        {
                            throw new HostExecutionException("ERR_PROTECTED_LAYOUT", "Cannot reorder Model tab away from 0.");
                        }
                        details.Add($"Reorder/page-setup layout '{op.LayoutName}'"
                            + (op.CanonicalMediaName is not null ? $" ({op.CanonicalMediaName})" : string.Empty));
                        break;
                    }

                    case "viewport_create":
                    {
                        if (!plannedLayouts.TryGetValue(op.LayoutName!, out var existing) || existing.IsModelType)
                        {
                            throw new HostExecutionException("LAYOUT_NOT_FOUND", $"PaperSpace layout '{op.LayoutName}' not found.");
                        }
                        var (cs, lbl) = CadX4ValidationHelper.ParseScaleRatio(op.StandardScaleRatio, op.CustomScale, (int)db.Insunits);
                        details.Add($"Create viewport on '{op.LayoutName}' scale={lbl} (CustomScale={cs:G6})");
                        break;
                    }

                    case "viewport_inspect_scale_lock":
                    {
                        if (op.InspectOnly != true)
                        {
                            ObjectId vpId = AutoCadMutatorH3.ResolveEntityId(db, op.ViewportHandle!);
                            if (tr.GetObject(vpId, OpenMode.ForRead) is not Viewport)
                            {
                                throw new HostExecutionException("ERR_NOT_VIEWPORT", $"Handle '{op.ViewportHandle}' is not a PaperSpace Viewport.");
                            }
                            if (op.StandardScaleRatio is not null || op.CustomScale is not null)
                            {
                                _ = CadX4ValidationHelper.ParseScaleRatio(op.StandardScaleRatio, op.CustomScale, (int)db.Insunits);
                            }
                        }
                        details.Add(op.InspectOnly == true ? "Inspect viewports" : $"Update viewport '{op.ViewportHandle}'");
                        break;
                    }

                    case "change_space":
                    {
                        if (!plannedLayouts.TryGetValue(op.LayoutName!, out var lay) || lay.IsModelType)
                        {
                            throw new HostExecutionException("LAYOUT_NOT_FOUND", $"PaperSpace layout '{op.LayoutName}' not found.");
                        }
                        ObjectId vpId = AutoCadMutatorH3.ResolveEntityId(db, op.ViewportHandle!);
                        if (tr.GetObject(vpId, OpenMode.ForRead) is not Viewport vp)
                        {
                            throw new HostExecutionException("ERR_NOT_VIEWPORT", $"Handle '{op.ViewportHandle}' is not a Viewport.");
                        }
                        if (vp.CustomScale <= 0.0 || double.IsNaN(vp.CustomScale) || double.IsInfinity(vp.CustomScale))
                        {
                            throw new HostExecutionException("ERR_INVALID_VIEWPORT_SCALE", $"Viewport '{op.ViewportHandle}' has non-positive CustomScale.");
                        }
                        var layoutObj = ResolveLayoutByName(db, tr, op.LayoutName!);
                        foreach (string h in op.SourceHandles!)
                        {
                            if (string.Equals(h.TrimStart('0'), op.ViewportHandle!.TrimStart('0'), StringComparison.OrdinalIgnoreCase))
                            {
                                throw new HostExecutionException("ERR_CANNOT_CHSPACE_VIEWPORT", "Cannot transfer the active Viewport itself across spaces.");
                            }
                            ObjectId eid = AutoCadMutatorH3.ResolveEntityId(db, h);
                            var ent = (Entity)tr.GetObject(eid, OpenMode.ForRead);
                            if (op.Direction == "model_to_paper" && ent.BlockId != msId)
                            {
                                throw new HostExecutionException("ERR_WRONG_SPACE", $"Entity '{h}' is not in ModelSpace.");
                            }
                            if (op.Direction == "paper_to_model" && ent.BlockId != layoutObj.BlockTableRecordId)
                            {
                                throw new HostExecutionException("ERR_WRONG_SPACE", $"Entity '{h}' is not on PaperSpace layout '{op.LayoutName}'.");
                            }
                        }
                        details.Add($"ChangeSpace {op.Direction} ({op.SourceHandles.Count} entity) via viewport '{op.ViewportHandle}' on '{op.LayoutName}'");
                        break;
                    }

                    case "batch_plot_multi_layout_pdf":
                    {
                        var selected = ResolvePlotLayouts(layoutsSnap, op.LayoutNames);
                        if (selected.Count == 0)
                        {
                            throw new HostExecutionException("ERR_NO_LAYOUTS_TO_PLOT", "No PaperSpace layouts matched for batch PDF plot.");
                        }
                        details.Add($"Batch plot {selected.Count} PaperSpace layout(s) to '{op.OutputDirectory}'");
                        break;
                    }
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

        return new AutoCadLayoutViewportPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Planned {request.Operations.Count} layout/viewport op(s): {string.Join("; ", details)}",
            PreviewDetails = details,
            LayoutsSnapshot = layoutsSnap,
            ViewportsSnapshot = viewportsSnap
        };
#else
        string docId = request.DocumentId ?? "doc-simulated-1";
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, ops = request.Operations });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey, instanceId, docId, digest,
            request.ProjectId, request.ProjectRevision, planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));
        return new AutoCadLayoutViewportPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Simulated {request.Operations.Count} layout/viewport op(s)",
            PreviewDetails = request.Operations.Select(o => $"Simulated {o.Op}").ToList(),
            LayoutsSnapshot = [],
            ViewportsSnapshot = []
        };
#endif
    }

    public static AutoCadLayoutViewportApplyResponse Apply(
        string instanceId,
        AutoCadLayoutViewportApplyRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        HashSet<string> consumedNonces)
    {
        request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        if (targetDoc.IsReadOnly)
        {
            throw new HostExecutionException("DOCUMENT_READ_ONLY", $"Document '{docId}' is read-only.");
        }

        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmodBefore = AutoCadInspectorH3.ReadDbmod(isActive);
        long editCounterBefore = editCounters.GetOrAdd(docId, 0L);
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmodBefore, editCounterBefore, (int)db.Insunits);

        if (!string.Equals(request.ExpectedDrawingStateDigest, currentDigest, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", "Drawing state changed since preview.");
        }

        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, ops = request.Operations });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
            request.ProjectId, request.ProjectRevision, planSha, currentDigest);

        var results = new List<string>();
        var createdHandles = new List<string>();
        var erasedHandles = new List<string>();
        var plottedSheets = new List<AutoCadPlottedSheetVerificationDto>();
        AutoCadPlottedSheetVerificationDto? mergedPdf = null;
        bool mutated = false;

        using (DocumentLock _ = targetDoc.LockDocument())
        {
            foreach (var op in request.Operations)
            {
                switch (op.Op)
                {
                    case "layout_lifecycle":
                        mutated |= ExecLayoutLifecycle(db, op, results);
                        break;
                    case "layout_reorder_and_page_setup":
                        ExecLayoutReorderAndPageSetup(db, op, results);
                        mutated = true;
                        break;
                    case "viewport_create":
                        ExecViewportCreate(db, op, results, createdHandles);
                        mutated = true;
                        break;
                    case "viewport_inspect_scale_lock":
                        mutated |= ExecViewportInspectScaleLock(db, op, results);
                        break;
                    case "change_space":
                        ExecChangeSpace(db, op, results, createdHandles, erasedHandles);
                        mutated = true;
                        break;
                    case "batch_plot_multi_layout_pdf":
                        mergedPdf = ExecBatchPlotMultiLayoutPdf(targetDoc, db, op, results, plottedSheets);
                        break;
                }
            }
        }

        if (mutated)
        {
            editCounters.AddOrUpdate(docId, 1L, (_, cur) => cur + 1L);
        }

        List<AutoCadLayoutInfoDto> layoutsAfter;
        List<AutoCadViewportDetailDto> viewportsAfter;
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            layoutsAfter = CollectLayouts(db, tr);
            viewportsAfter = CollectViewports(db, tr);
            tr.Commit();
        }

        int dbmodAfter = AutoCadInspectorH3.ReadDbmod(isActive);
        long editCounterAfter = editCounters.GetOrAdd(docId, 0L);
        string updatedDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmodAfter, editCounterAfter, (int)db.Insunits);

        return new AutoCadLayoutViewportApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            TransactionState = "committed",
            ReadbackVerified = true,
            UpdatedDrawingStateDigest = updatedDigest,
            Results = results,
            CreatedHandles = createdHandles,
            ErasedHandles = erasedHandles,
            LayoutsAfter = layoutsAfter,
            Viewports = viewportsAfter,
            PlottedSheets = plottedSheets.Count > 0 ? plottedSheets : null,
            MergedPdf = mergedPdf
        };
#else
        string docId = request.DocumentId;
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, ops = request.Operations });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
            request.ProjectId, request.ProjectRevision, planSha, digest);
        return new AutoCadLayoutViewportApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            TransactionState = "committed",
            ReadbackVerified = true,
            UpdatedDrawingStateDigest = digest,
            Results = request.Operations.Select(o => $"Simulated {o.Op}").ToList(),
            LayoutsAfter = [],
            Viewports = []
        };
#endif
    }

#if AUTOCAD_SDK_AVAILABLE
    private static List<AutoCadLayoutInfoDto> CollectLayouts(Database db, Transaction tr)
    {
        var list = new List<AutoCadLayoutInfoDto>();
        var ld = (DBDictionary)tr.GetObject(db.LayoutDictionaryId, OpenMode.ForRead);
        foreach (DBDictionaryEntry entry in ld)
        {
            if (tr.GetObject(entry.Value, OpenMode.ForRead) is not Layout layout) continue;
            int vpCount = 0;
            if (!layout.BlockTableRecordId.IsNull && tr.GetObject(layout.BlockTableRecordId, OpenMode.ForRead) is BlockTableRecord btr)
            {
                foreach (ObjectId oid in btr)
                {
                    if (oid.IsErased) continue;
                    if (tr.GetObject(oid, OpenMode.ForRead) is Viewport) vpCount++;
                }
            }
            list.Add(new AutoCadLayoutInfoDto
            {
                Name = layout.LayoutName,
                TabOrder = layout.TabOrder,
                IsModelType = layout.ModelType,
                CanonicalMediaName = layout.CanonicalMediaName,
                PlotConfigurationName = layout.PlotConfigurationName,
                ViewportCount = vpCount
            });
        }
        return list.OrderBy(l => l.TabOrder).ThenBy(l => l.Name, StringComparer.OrdinalIgnoreCase).ToList();
    }

    private static List<AutoCadViewportDetailDto> CollectViewports(Database db, Transaction tr)
    {
        var list = new List<AutoCadViewportDetailDto>();
        var ld = (DBDictionary)tr.GetObject(db.LayoutDictionaryId, OpenMode.ForRead);
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        foreach (DBDictionaryEntry entry in ld)
        {
            if (tr.GetObject(entry.Value, OpenMode.ForRead) is not Layout layout || layout.ModelType) continue;
            if (layout.BlockTableRecordId.IsNull) continue;
            var btr = (BlockTableRecord)tr.GetObject(layout.BlockTableRecordId, OpenMode.ForRead);

            // AutoCAD places overall paper viewport first (Number == 1 after activation, or first created viewport on tab when multiple exist).
            var vps = new List<Viewport>();
            foreach (ObjectId oid in btr)
            {
                if (oid.IsErased) continue;
                if (tr.GetObject(oid, OpenMode.ForRead) is Viewport vp) vps.Add(vp);
            }

            for (int i = 0; i < vps.Count; i++)
            {
                var vp = vps[i];
                // Skip AutoCAD's overall PaperSpace layout viewport (always first Viewport in layout BTR; Number == 1 in GUI or -1 in headless console)
                if (i == 0 || vp.Number == 1) continue;
                var frozen = new List<string>();
                foreach (ObjectId lid in vp.GetFrozenLayers())
                {
                    if (!lid.IsNull && !lid.IsErased && tr.GetObject(lid, OpenMode.ForRead) is LayerTableRecord ltr)
                    {
                        frozen.Add(ltr.Name);
                    }
                }
                double cs = vp.CustomScale > 0.0 ? vp.CustomScale : 1.0;
                double[] mc = [vp.ViewTarget.X + vp.ViewCenter.X, vp.ViewTarget.Y + vp.ViewCenter.Y];
                list.Add(new AutoCadViewportDetailDto
                {
                    Handle = vp.Handle.ToString(),
                    LayoutName = layout.LayoutName,
                    Layer = vp.Layer,
                    PaperCenterMm = [vp.CenterPoint.X, vp.CenterPoint.Y],
                    PaperWidthMm = vp.Width,
                    PaperHeightMm = vp.Height,
                    ModelViewCenter = mc,
                    CustomScale = vp.CustomScale,
                    TwistAngleDeg = vp.TwistAngle * (180.0 / Math.PI),
                    Locked = vp.Locked,
                    FrozenLayers = frozen,
                    ModelBbox = cs > 0.0 ? CadX4ValidationHelper.ComputeViewportModelFootprint(vp.Width, vp.Height, mc, cs) : null
                });
            }
        }
        return list;
    }

    private static Layout ResolveLayoutByName(Database db, Transaction tr, string layoutName)
    {
        var ld = (DBDictionary)tr.GetObject(db.LayoutDictionaryId, OpenMode.ForRead);
        foreach (DBDictionaryEntry entry in ld)
        {
            if (tr.GetObject(entry.Value, OpenMode.ForRead) is Layout l
                && string.Equals(l.LayoutName, layoutName, StringComparison.OrdinalIgnoreCase))
            {
                return l;
            }
        }
        throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{layoutName}' not found.");
    }

    private static bool ExecLayoutLifecycle(Database db, AutoCadLayoutViewportOpDto op, List<string> results)
    {
        LayoutManager lm = LayoutManager.Current;
        string sub = op.SubAction!;
        string ln = op.LayoutName!;

        switch (sub)
        {
            case "create":
            {
                if (!lm.GetLayoutId(ln).IsNull)
                {
                    throw new HostExecutionException("LAYOUT_ALREADY_EXISTS", $"Layout '{ln}' already exists.");
                }
                lm.CreateLayout(ln);
                if (op.ActivateAfter == true)
                {
                    lm.CurrentLayout = ln;
                }
                results.Add($"Created layout '{ln}'");
                return true;
            }
            case "copy":
            {
                if (lm.GetLayoutId(ln).IsNull)
                {
                    throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Source layout '{ln}' not found.");
                }
                if (!lm.GetLayoutId(op.TargetLayoutName!).IsNull)
                {
                    throw new HostExecutionException("LAYOUT_ALREADY_EXISTS", $"Target layout '{op.TargetLayoutName}' already exists.");
                }
                lm.CopyLayout(ln, op.TargetLayoutName!);
                if (op.ActivateAfter == true)
                {
                    lm.CurrentLayout = op.TargetLayoutName!;
                }
                results.Add($"Copied layout '{ln}' -> '{op.TargetLayoutName}'");
                return true;
            }
            case "rename":
            {
                if (string.Equals(ln, "Model", StringComparison.OrdinalIgnoreCase))
                {
                    throw new HostExecutionException("ERR_PROTECTED_LAYOUT", "Cannot rename protected 'Model' layout.");
                }
                if (lm.GetLayoutId(ln).IsNull)
                {
                    throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{ln}' not found.");
                }
                if (!lm.GetLayoutId(op.TargetLayoutName!).IsNull)
                {
                    throw new HostExecutionException("LAYOUT_ALREADY_EXISTS", $"Target layout '{op.TargetLayoutName}' already exists.");
                }
                lm.RenameLayout(ln, op.TargetLayoutName!);
                if (op.ActivateAfter == true)
                {
                    lm.CurrentLayout = op.TargetLayoutName!;
                }
                results.Add($"Renamed layout '{ln}' -> '{op.TargetLayoutName}'");
                return true;
            }
            case "delete":
            {
                if (string.Equals(ln, "Model", StringComparison.OrdinalIgnoreCase))
                {
                    throw new HostExecutionException("ERR_PROTECTED_LAYOUT", "Cannot delete protected 'Model' layout.");
                }
                if (lm.GetLayoutId(ln).IsNull)
                {
                    throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{ln}' not found.");
                }
                List<AutoCadLayoutInfoDto> all;
                using (Transaction tr = db.TransactionManager.StartTransaction())
                {
                    all = CollectLayouts(db, tr);
                    tr.Commit();
                }
                var nonModel = all.Where(l => !l.IsModelType).ToList();
                if (nonModel.Count <= 1)
                {
                    throw new HostExecutionException("ERR_LAST_PAPERSPACE_LAYOUT", "Cannot delete the last remaining PaperSpace layout.");
                }
                if (string.Equals(lm.CurrentLayout, ln, StringComparison.OrdinalIgnoreCase))
                {
                    string fallback = nonModel.First(l => !string.Equals(l.Name, ln, StringComparison.OrdinalIgnoreCase)).Name;
                    lm.CurrentLayout = fallback;
                }
                lm.DeleteLayout(ln);
                results.Add($"Deleted layout '{ln}'");
                return true;
            }
            case "set_current":
            {
                if (lm.GetLayoutId(ln).IsNull)
                {
                    throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{ln}' not found.");
                }
                lm.CurrentLayout = ln;
                results.Add($"Set current layout to '{ln}'");
                return false;
            }
            default:
                throw new HostExecutionException("ERR_INVALID_ACTION", $"Unsupported layout_lifecycle sub_action '{sub}'.");
        }
    }

    private static void ExecLayoutReorderAndPageSetup(Database db, AutoCadLayoutViewportOpDto op, List<string> results)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        var ld = (DBDictionary)tr.GetObject(db.LayoutDictionaryId, OpenMode.ForRead);
        var layouts = new List<Layout>();
        Layout? target = null;
        foreach (DBDictionaryEntry entry in ld)
        {
            if (tr.GetObject(entry.Value, OpenMode.ForRead) is not Layout lay) continue;
            layouts.Add(lay);
            if (string.Equals(lay.LayoutName, op.LayoutName!, StringComparison.OrdinalIgnoreCase))
            {
                target = lay;
            }
        }
        if (target is null)
        {
            throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{op.LayoutName}' not found.");
        }

        if (op.TabOrder is int requestedOrder)
        {
            if (target.ModelType && requestedOrder != 0)
            {
                throw new HostExecutionException("ERR_PROTECTED_LAYOUT", "Cannot move Model tab away from TabOrder=0.");
            }
            if (!target.ModelType)
            {
                var paper = layouts.Where(l => !l.ModelType && !ReferenceEquals(l, target))
                    .OrderBy(l => l.TabOrder)
                    .ToList();
                int insertIdx = Math.Clamp(requestedOrder - 1, 0, paper.Count);
                paper.Insert(insertIdx, target);
                for (int i = 0; i < paper.Count; i++)
                {
                    paper[i].UpgradeOpen();
                    paper[i].TabOrder = i + 1;
                }
            }
        }

        target.UpgradeOpen();
        PlotSettingsValidator psv = PlotSettingsValidator.Current;
        psv.RefreshLists(target);

        string activeDevice = target.PlotConfigurationName;
        if (!string.IsNullOrWhiteSpace(op.PlotDevice))
        {
            var devices = new List<string>();
            foreach (string? d in psv.GetPlotDeviceList()) if (!string.IsNullOrEmpty(d)) devices.Add(d);
            string? matchedDev = devices.FirstOrDefault(d => string.Equals(d, op.PlotDevice!.Trim(), StringComparison.OrdinalIgnoreCase));
            if (matchedDev is null)
            {
                var close = RankClosestMatches(op.PlotDevice!, devices, 3);
                throw new HostExecutionException("ERR_PLOT_DEVICE_NOT_FOUND",
                    $"Plot device '{op.PlotDevice}' not found. Closest suggestions: [{string.Join(", ", close)}].");
            }
            activeDevice = matchedDev;
            psv.SetPlotConfigurationName(target, matchedDev, null);
            psv.RefreshLists(target);
        }

        if (!string.IsNullOrWhiteSpace(op.CanonicalMediaName))
        {
            var medias = new List<string>();
            foreach (string? m in psv.GetCanonicalMediaNameList(target)) if (!string.IsNullOrEmpty(m)) medias.Add(m);
            string? matchedMedia = medias.FirstOrDefault(m => string.Equals(m, op.CanonicalMediaName!.Trim(), StringComparison.OrdinalIgnoreCase));
            if (matchedMedia is null)
            {
                var close = RankClosestMatches(op.CanonicalMediaName!, medias, 3);
                throw new HostExecutionException("ERR_INVALID_MEDIA_NAME",
                    $"Canonical media '{op.CanonicalMediaName}' is invalid for device '{activeDevice}'. Closest suggestions: [{string.Join(", ", close)}].");
            }
            psv.SetPlotConfigurationName(target, activeDevice, matchedMedia);
        }

        if (!string.IsNullOrWhiteSpace(op.StylesheetCtbOrStb))
        {
            var sheets = new List<string>();
            foreach (string? s in psv.GetPlotStyleSheetList()) if (!string.IsNullOrEmpty(s)) sheets.Add(s);
            string? matchedSheet = sheets.FirstOrDefault(s => string.Equals(s, op.StylesheetCtbOrStb!.Trim(), StringComparison.OrdinalIgnoreCase));
            if (matchedSheet is null)
            {
                var close = RankClosestMatches(op.StylesheetCtbOrStb!, sheets, 3);
                throw new HostExecutionException("ERR_STYLESHEET_NOT_FOUND",
                    $"Stylesheet '{op.StylesheetCtbOrStb}' not found. Closest suggestions: [{string.Join(", ", close)}].");
            }
            psv.SetCurrentStyleSheet(target, matchedSheet);
        }

        if (op.Orientation is not null)
        {
            Point2d paperSize = target.PlotPaperSize;
            bool nativeLandscape = paperSize.X >= paperSize.Y;
            PlotRotation rot = op.Orientation switch
            {
                "landscape" => nativeLandscape ? PlotRotation.Degrees000 : PlotRotation.Degrees090,
                "portrait" => nativeLandscape ? PlotRotation.Degrees090 : PlotRotation.Degrees000,
                _ => PlotRotation.Degrees000
            };
            psv.SetPlotRotation(target, rot);
        }

        if (op.PlotType is not null)
        {
            Autodesk.AutoCAD.DatabaseServices.PlotType pt = op.PlotType switch
            {
                "extents" => Autodesk.AutoCAD.DatabaseServices.PlotType.Extents,
                "layout" => Autodesk.AutoCAD.DatabaseServices.PlotType.Layout,
                "limits" => Autodesk.AutoCAD.DatabaseServices.PlotType.Limits,
                "window" => Autodesk.AutoCAD.DatabaseServices.PlotType.Window,
                "display" => Autodesk.AutoCAD.DatabaseServices.PlotType.Display,
                _ => Autodesk.AutoCAD.DatabaseServices.PlotType.Layout
            };
            if (pt == Autodesk.AutoCAD.DatabaseServices.PlotType.Window && op.PlotWindowMm is double[] w)
            {
                psv.SetPlotWindowArea(target, new Extents2d(w[0], w[1], w[2], w[3]));
            }
            psv.SetPlotType(target, pt);
        }

        if (op.ScaleToFit is bool fit)
        {
            if (fit)
            {
                psv.SetUseStandardScale(target, true);
                psv.SetStdScaleType(target, StdScaleType.ScaleToFit);
            }
            else
            {
                psv.SetUseStandardScale(target, false);
                psv.SetCustomPrintScale(target, new CustomScale(1.0, 1.0));
            }
        }

        if (op.CenterPlot is bool cp && target.PlotType != Autodesk.AutoCAD.DatabaseServices.PlotType.Layout)
        {
            psv.SetPlotCentered(target, cp);
        }

        tr.Commit();
        results.Add($"Configured layout '{op.LayoutName}' (tab_order={target.TabOrder}, media={target.CanonicalMediaName}, style={target.CurrentStyleSheet})");
    }

    private static void ExecViewportCreate(
        Database db,
        AutoCadLayoutViewportOpDto op,
        List<string> results,
        List<string> createdHandles)
    {
        var (customScale, scaleLabel) = CadX4ValidationHelper.ParseScaleRatio(op.StandardScaleRatio, op.CustomScale, (int)db.Insunits);

        // Activate layout once so AutoCAD ensures PaperSpace overall viewport (#1) exists before adding floating viewport (#2+)
        LayoutManager lm = LayoutManager.Current;
        if (!string.Equals(lm.CurrentLayout, op.LayoutName!, StringComparison.OrdinalIgnoreCase))
        {
            lm.CurrentLayout = op.LayoutName!;
        }

        string vpHandle;
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            Layout layout = ResolveLayoutByName(db, tr, op.LayoutName!);
            if (layout.ModelType)
            {
                throw new HostExecutionException("ERR_INVALID_LAYOUT", "Cannot create PaperSpace Viewport on Model layout.");
            }
            var psBtr = (BlockTableRecord)tr.GetObject(layout.BlockTableRecordId, OpenMode.ForWrite);

            if (!string.IsNullOrWhiteSpace(op.Layer))
            {
                var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
                if (!lt.Has(op.Layer!))
                {
                    throw new HostExecutionException("LAYER_NOT_FOUND", $"Viewport target layer '{op.Layer}' not found.");
                }
            }

            var vp = new Viewport();
            vp.SetDatabaseDefaults(db);
            if (!string.IsNullOrWhiteSpace(op.Layer))
            {
                vp.Layer = op.Layer!;
            }
            vp.CenterPoint = new Point3d(op.PaperCenterMm![0], op.PaperCenterMm![1], 0.0);
            vp.Width = op.PaperWidthMm!.Value;
            vp.Height = op.PaperHeightMm!.Value;

            psBtr.AppendEntity(vp);
            tr.AddNewlyCreatedDBObject(vp, true);

            vp.On = true;
            vp.ViewDirection = Vector3d.ZAxis;
            vp.ViewCenter = Point2d.Origin;
            vp.ViewTarget = new Point3d(op.ModelViewCenter![0], op.ModelViewCenter![1], 0.0);
            vp.TwistAngle = (op.TwistAngleDeg ?? 0.0) * (Math.PI / 180.0);
            vp.CustomScale = customScale;

            if (op.FrozenLayersInViewport is { Count: > 0 } frozenNames)
            {
                var ids = ResolveLayerIds(db, tr, frozenNames);
                vp.FreezeLayersInViewport(ids.GetEnumerator());
            }
            if (op.Locked == true)
            {
                vp.Locked = true;
            }

            vpHandle = vp.Handle.ToString();
            createdHandles.Add(vpHandle);
            tr.Commit();
        }

        double[] bbox = CadX4ValidationHelper.ComputeViewportModelFootprint(
            op.PaperWidthMm!.Value, op.PaperHeightMm!.Value, op.ModelViewCenter!, customScale);
        results.Add($"Created viewport handle={vpHandle} on '{op.LayoutName}' scale={scaleLabel} ({customScale:G6}) model_bbox=[{bbox[0]:G6},{bbox[1]:G6},{bbox[2]:G6},{bbox[3]:G6}]");
    }

    private static bool ExecViewportInspectScaleLock(Database db, AutoCadLayoutViewportOpDto op, List<string> results)
    {
        if (op.InspectOnly == true)
        {
            using Transaction tr = db.TransactionManager.StartTransaction();
            var all = CollectViewports(db, tr);
            var filtered = all.Where(v =>
                (string.IsNullOrWhiteSpace(op.LayoutName) || string.Equals(v.LayoutName, op.LayoutName, StringComparison.OrdinalIgnoreCase))
                && (string.IsNullOrWhiteSpace(op.ViewportHandle) || string.Equals(v.Handle.TrimStart('0'), op.ViewportHandle!.TrimStart('0'), StringComparison.OrdinalIgnoreCase)))
                .ToList();
            tr.Commit();
            results.Add($"Inspected {filtered.Count} viewport(s)");
            return false;
        }

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            ObjectId vpId = AutoCadMutatorH3.ResolveEntityId(db, op.ViewportHandle!);
            if (tr.GetObject(vpId, OpenMode.ForWrite) is not Viewport vp)
            {
                throw new HostExecutionException("ERR_NOT_VIEWPORT", $"Handle '{op.ViewportHandle}' is not a PaperSpace Viewport.");
            }
            bool wasLocked = vp.Locked;
            if (wasLocked)
            {
                vp.Locked = false;
            }

            if (op.ModelViewCenter is double[] mc)
            {
                vp.ViewCenter = Point2d.Origin;
                vp.ViewTarget = new Point3d(mc[0], mc[1], 0.0);
            }
            if (op.TwistAngleDeg is double tw)
            {
                vp.TwistAngle = tw * (Math.PI / 180.0);
            }
            if (op.StandardScaleRatio is not null || op.CustomScale is not null)
            {
                var (cs, _) = CadX4ValidationHelper.ParseScaleRatio(op.StandardScaleRatio, op.CustomScale, (int)db.Insunits);
                vp.CustomScale = cs;
            }
            if (op.FreezeLayers is { Count: > 0 } fl)
            {
                var ids = ResolveLayerIds(db, tr, fl);
                vp.FreezeLayersInViewport(ids.GetEnumerator());
            }
            if (op.ThawLayers is { Count: > 0 } tl)
            {
                var ids = ResolveLayerIds(db, tr, tl);
                vp.ThawLayersInViewport(ids.GetEnumerator());
            }

            vp.Locked = op.Locked ?? wasLocked;
            results.Add($"Updated viewport '{vp.Handle}' (custom_scale={vp.CustomScale:G6}, locked={vp.Locked})");
            tr.Commit();
        }
        return true;
    }

    private static void ExecChangeSpace(
        Database db,
        AutoCadLayoutViewportOpDto op,
        List<string> results,
        List<string> createdHandles,
        List<string> erasedHandles)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);
        Layout layout = ResolveLayoutByName(db, tr, op.LayoutName!);
        if (layout.ModelType)
        {
            throw new HostExecutionException("ERR_INVALID_LAYOUT", "change_space target layout must be a PaperSpace layout.");
        }
        var ps = (BlockTableRecord)tr.GetObject(layout.BlockTableRecordId, OpenMode.ForWrite);

        ObjectId vpId = AutoCadMutatorH3.ResolveEntityId(db, op.ViewportHandle!);
        if (tr.GetObject(vpId, OpenMode.ForRead) is not Viewport vp)
        {
            throw new HostExecutionException("ERR_NOT_VIEWPORT", $"Handle '{op.ViewportHandle}' is not a Viewport.");
        }
        if (vp.BlockId != ps.ObjectId)
        {
            throw new HostExecutionException("ERR_VIEWPORT_WRONG_LAYOUT", $"Viewport '{op.ViewportHandle}' does not belong to layout '{op.LayoutName}'.");
        }
        double s = vp.CustomScale;
        if (s <= 0.0 || double.IsNaN(s) || double.IsInfinity(s))
        {
            throw new HostExecutionException("ERR_INVALID_VIEWPORT_SCALE", $"Viewport '{op.ViewportHandle}' has invalid scale {s}.");
        }

        double theta = vp.TwistAngle;
        var pc = new Vector3d(vp.CenterPoint.X, vp.CenterPoint.Y, 0.0);
        var mc = new Vector3d(vp.ViewTarget.X + vp.ViewCenter.X, vp.ViewTarget.Y + vp.ViewCenter.Y, 0.0);

        Matrix3d xf;
        BlockTableRecord expectedSource;
        BlockTableRecord destSpace;
        if (op.Direction == "model_to_paper")
        {
            xf = Matrix3d.Displacement(pc)
                * Matrix3d.Scaling(s, Point3d.Origin)
                * Matrix3d.Rotation(theta, Vector3d.ZAxis, Point3d.Origin)
                * Matrix3d.Displacement(-mc);
            expectedSource = ms;
            destSpace = ps;
        }
        else
        {
            xf = Matrix3d.Displacement(mc)
                * Matrix3d.Rotation(-theta, Vector3d.ZAxis, Point3d.Origin)
                * Matrix3d.Scaling(1.0 / s, Point3d.Origin)
                * Matrix3d.Displacement(-pc);
            expectedSource = ps;
            destSpace = ms;
        }

        foreach (string h in op.SourceHandles!)
        {
            ObjectId eid = AutoCadMutatorH3.ResolveEntityId(db, h);
            if (eid == vpId)
            {
                throw new HostExecutionException("ERR_CANNOT_CHSPACE_VIEWPORT", "Cannot transfer the active Viewport itself.");
            }
            var ent = (Entity)tr.GetObject(eid, OpenMode.ForWrite);
            if (ent.BlockId != expectedSource.ObjectId)
            {
                throw new HostExecutionException("ERR_WRONG_SPACE", $"Entity '{h}' does not reside in expected source space for '{op.Direction}'.");
            }
            Entity cloned = ent.GetTransformedCopy(xf);
            destSpace.AppendEntity(cloned);
            tr.AddNewlyCreatedDBObject(cloned, true);
            createdHandles.Add(cloned.Handle.ToString());
            erasedHandles.Add(ent.Handle.ToString());
            ent.Erase(true);
        }

        tr.Commit();
        results.Add($"ChangeSpace '{op.Direction}' transferred {op.SourceHandles!.Count} entity(s) via viewport '{op.ViewportHandle}' on '{op.LayoutName}'");
    }

    private static AutoCadPlottedSheetVerificationDto? ExecBatchPlotMultiLayoutPdf(
        Document doc,
        Database db,
        AutoCadLayoutViewportOpDto op,
        List<string> results,
        List<AutoCadPlottedSheetVerificationDto> plottedSheets)
    {
        List<AutoCadLayoutInfoDto> allLayouts;
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            allLayouts = CollectLayouts(db, tr);
            tr.Commit();
        }
        var selected = ResolvePlotLayouts(allLayouts, op.LayoutNames);
        if (selected.Count == 0)
        {
            throw new HostExecutionException("ERR_NO_LAYOUTS_TO_PLOT", "No PaperSpace layouts selected for batch PDF plot.");
        }

        string outDir = Path.GetFullPath(op.OutputDirectory!);
        Directory.CreateDirectory(outDir);
        string drawingStem = string.IsNullOrWhiteSpace(db.Filename)
            ? "drawing"
            : Path.GetFileNameWithoutExtension(db.Filename);
        string pattern = string.IsNullOrWhiteSpace(op.FilenamePattern) ? "{stem}_{layout}.pdf" : op.FilenamePattern!;

        if (PlotFactory.ProcessPlotState != ProcessPlotState.NotPlotting)
        {
            throw new HostExecutionException("PLOT_BUSY", $"AutoCAD plotter is already running ({PlotFactory.ProcessPlotState}).");
        }

        object? prevBgPlot = null;
        bool hasPrevBgPlot = false;
        try
        {
            try
            {
                prevBgPlot = Application.GetSystemVariable("BACKGROUNDPLOT");
                hasPrevBgPlot = true;
                Application.SetSystemVariable("BACKGROUNDPLOT", (short)0);
            }
            catch
            {
                // Leave system variable untouched if unsupported in host.
            }

            LayoutManager lm = LayoutManager.Current;
            string originalCurrentLayout = lm.CurrentLayout;
            try
            {
                var preparedSheets = new List<(AutoCadLayoutInfoDto Layout, string SheetPath)>();
                foreach (var lay in selected)
                {
                    string safeLayoutName = SanitizeFileToken(lay.Name);
                    string fileName = pattern
                        .Replace("{stem}", drawingStem, StringComparison.OrdinalIgnoreCase)
                        .Replace("{layout}", safeLayoutName, StringComparison.OrdinalIgnoreCase)
                        .Replace("{tab_order}", lay.TabOrder.ToString(CultureInfo.InvariantCulture), StringComparison.OrdinalIgnoreCase);
                    if (!fileName.EndsWith(".pdf", StringComparison.OrdinalIgnoreCase))
                    {
                        fileName += ".pdf";
                    }
                    string pdfPath = Path.GetFullPath(Path.Combine(outDir, Path.GetFileName(fileName)));
                    if (File.Exists(pdfPath) && op.Overwrite != true)
                    {
                        throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"Output PDF '{pdfPath}' already exists and overwrite != true.");
                    }

                    var plotted = PlotSingleLayoutToPdf(doc, db, lm, lay, pdfPath, op.StylesheetCtb);
                    plottedSheets.Add(plotted);
                    preparedSheets.Add((lay, pdfPath));
                }

                results.Add($"Plotted {plottedSheets.Count} PaperSpace sheet(s) cleanly to '{outDir}'");

                if (!string.IsNullOrWhiteSpace(op.MergeIntoSinglePdfPath))
                {
                    string mergePath = Path.GetFullPath(op.MergeIntoSinglePdfPath!);
                    string? mergeDir = Path.GetDirectoryName(mergePath);
                    if (!string.IsNullOrEmpty(mergeDir)) Directory.CreateDirectory(mergeDir);
                    if (File.Exists(mergePath) && op.Overwrite != true)
                    {
                        throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"Merged PDF '{mergePath}' already exists and overwrite != true.");
                    }

                    var merged = MergePlottedSheetPdfs(preparedSheets, plottedSheets, mergePath);
                    results.Add($"Merged {merged.PageCount} page(s) into '{mergePath}'");
                    return merged;
                }
                return null;
            }
            finally
            {
                try
                {
                    if (!string.IsNullOrWhiteSpace(originalCurrentLayout) && !lm.GetLayoutId(originalCurrentLayout).IsNull)
                    {
                        lm.CurrentLayout = originalCurrentLayout;
                    }
                }
                catch { /* ignore restore errors on closed tab */ }
            }
        }
        finally
        {
            if (hasPrevBgPlot && prevBgPlot is not null)
            {
                try { Application.SetSystemVariable("BACKGROUNDPLOT", prevBgPlot); } catch { }
            }
        }
    }

    private static AutoCadPlottedSheetVerificationDto PlotSingleLayoutToPdf(
        Document doc,
        Database db,
        LayoutManager lm,
        AutoCadLayoutInfoDto lay,
        string pdfPath,
        string? stylesheetCtb)
    {
        if (File.Exists(pdfPath)) File.Delete(pdfPath);
        if (!string.Equals(lm.CurrentLayout, lay.Name, StringComparison.OrdinalIgnoreCase))
        {
            lm.CurrentLayout = lay.Name;
        }

        string deviceUsed;
        string mediaUsed;
        string sheetUsed;
        using (var engine = PlotFactory.CreatePublishEngine())
        {
            using Transaction tr = db.TransactionManager.StartTransaction();
            Layout layout = ResolveLayoutByName(db, tr, lay.Name);
            using var plotSettings = CreateValidatedPlotSettings(layout, stylesheetCtb, out deviceUsed, out mediaUsed, out sheetUsed);
            using var plotInfo = new PlotInfo { Layout = layout.ObjectId, OverrideSettings = plotSettings };
            try
            {
                new PlotInfoValidator { MediaMatchingPolicy = MatchingPolicy.MatchEnabled }.Validate(plotInfo);
            }
            catch (Exception ex)
            {
                throw new HostExecutionException("ERR_PLOT_INFO_INVALID",
                    $"PlotSingleLayout '{lay.Name}' failed PlotInfoValidator (dev='{deviceUsed}', media='{mediaUsed}', sheet='{sheetUsed}', plotType={plotSettings.PlotType}, rot={plotSettings.PlotRotation}): {ex.Message}");
            }

            using var pageInfo = new PlotPageInfo();
            engine.BeginPlot(null, null);
            engine.BeginDocument(plotInfo, doc.Name ?? "drawing", null, 1, true, pdfPath);
            engine.BeginPage(pageInfo, plotInfo, true, null);
            engine.BeginGenerateGraphics(null);
            engine.EndGenerateGraphics(null);
            engine.EndPage(null);
            engine.EndDocument(null);
            engine.EndPlot(null);
            tr.Commit();
        }

        return VerifyGeneratedPdfSheet(lay.Name, lay.TabOrder, pdfPath, deviceUsed, mediaUsed, sheetUsed);
    }

    private static AutoCadPlottedSheetVerificationDto MergePlottedSheetPdfs(
        List<(AutoCadLayoutInfoDto Layout, string SheetPath)> preparedSheets,
        List<AutoCadPlottedSheetVerificationDto> plottedSheets,
        string mergePath)
    {
        if (File.Exists(mergePath)) File.Delete(mergePath);
        AutoCadPdfCombiner.MergePdfFiles(preparedSheets.Select(s => s.SheetPath).ToList(), mergePath);
        var first = plottedSheets[0];
        return VerifyGeneratedPdfSheet(
            string.Join("+", plottedSheets.Select(s => s.LayoutName)),
            first.TabOrder,
            mergePath,
            first.DeviceName ?? "DWG To PDF.pc3",
            string.Join("+", plottedSheets.Select(s => s.MediaName ?? string.Empty).Where(m => !string.IsNullOrEmpty(m))),
            first.Stylesheet ?? string.Empty);
    }

    private static PlotSettings CreateValidatedPlotSettings(
        Layout layout,
        string? stylesheetCtb,
        out string deviceUsed,
        out string mediaUsed,
        out string sheetUsed)
    {
        var ps = new PlotSettings(layout.ModelType);
        ps.CopyFrom(layout);
        PlotSettingsValidator psv = PlotSettingsValidator.Current;
        psv.RefreshLists(ps);

        string dev = ps.PlotConfigurationName;
        string media = ps.CanonicalMediaName;
        if (string.IsNullOrWhiteSpace(dev)
            || string.Equals(dev, "None", StringComparison.OrdinalIgnoreCase)
            || !dev.Contains("PDF", StringComparison.OrdinalIgnoreCase))
        {
            psv.SetPlotConfigurationName(ps, "DWG To PDF.pc3", "ISO_full_bleed_A3_(420.00_x_297.00_MM)");
            psv.RefreshLists(ps);
        }
        else if (!string.IsNullOrWhiteSpace(media))
        {
            psv.SetPlotConfigurationName(ps, dev, media);
            psv.RefreshLists(ps);
        }
        if (!string.IsNullOrWhiteSpace(stylesheetCtb))
        {
            psv.SetCurrentStyleSheet(ps, stylesheetCtb!);
        }
        deviceUsed = ps.PlotConfigurationName;
        mediaUsed = ps.CanonicalMediaName;
        sheetUsed = ps.CurrentStyleSheet;
        return ps;
    }

    private static AutoCadPlottedSheetVerificationDto VerifyGeneratedPdfSheet(
        string layoutLabel,
        int tabOrder,
        string pdfPath,
        string deviceUsed,
        string mediaUsed,
        string sheetUsed)
    {
        if (!File.Exists(pdfPath))
        {
            throw new HostExecutionException("PDF_PLOT_FAILED", $"Expected PDF '{pdfPath}' was not produced.");
        }
        byte[] bytes = File.ReadAllBytes(pdfPath);
        var summary = CadX4ValidationHelper.ParsePdfMediaBoxMm(bytes);
        if (summary.PageCount <= 0)
        {
            throw new HostExecutionException("PDF_EMPTY_PAGES", $"PDF '{pdfPath}' contains zero pages.");
        }
        string shaHex = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();
        return new AutoCadPlottedSheetVerificationDto
        {
            LayoutName = layoutLabel,
            TabOrder = tabOrder,
            PdfPath = pdfPath,
            Sha256 = shaHex,
            ByteSize = bytes.LongLength,
            PageCount = summary.PageCount,
            MediaBoxWidthMm = summary.FirstWidthMm,
            MediaBoxHeightMm = summary.FirstHeightMm,
            DeviceName = string.IsNullOrWhiteSpace(deviceUsed) ? null : deviceUsed,
            MediaName = string.IsNullOrWhiteSpace(mediaUsed) ? null : mediaUsed,
            Stylesheet = string.IsNullOrWhiteSpace(sheetUsed) ? null : sheetUsed
        };
    }

    private static List<AutoCadLayoutInfoDto> ResolvePlotLayouts(List<AutoCadLayoutInfoDto> allLayouts, List<string>? requested)
    {
        var paper = allLayouts.Where(l => !l.IsModelType).OrderBy(l => l.TabOrder).ToList();
        if (requested is null || requested.Count == 0)
        {
            return paper;
        }
        var selected = new List<AutoCadLayoutInfoDto>();
        foreach (string name in requested)
        {
            if (string.Equals(name, "Model", StringComparison.OrdinalIgnoreCase))
            {
                throw new HostExecutionException("ERR_CANNOT_BATCH_PLOT_MODEL", "batch_plot_multi_layout_pdf plots PaperSpace layouts, not 'Model'.");
            }
            var found = paper.FirstOrDefault(l => string.Equals(l.Name, name, StringComparison.OrdinalIgnoreCase))
                ?? throw new HostExecutionException("LAYOUT_NOT_FOUND", $"PaperSpace layout '{name}' not found.");
            if (!selected.Any(s => string.Equals(s.Name, found.Name, StringComparison.OrdinalIgnoreCase)))
            {
                selected.Add(found);
            }
        }
        return selected.OrderBy(l => l.TabOrder).ToList();
    }

    private static ObjectIdCollection ResolveLayerIds(Database db, Transaction tr, List<string> layerNames)
    {
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        var ids = new ObjectIdCollection();
        foreach (string ln in layerNames)
        {
            if (!lt.Has(ln))
            {
                throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{ln}' not found in drawing.");
            }
            ids.Add(lt[ln]);
        }
        return ids;
    }

    private static List<string> RankClosestMatches(string query, List<string> candidates, int maxCount)
    {
        string q = query.ToLowerInvariant();
        return candidates
            .OrderBy(c =>
            {
                string cl = c.ToLowerInvariant();
                int containsPenalty = cl.Contains(q, StringComparison.Ordinal) ? 0 : 1000;
                return containsPenalty + LevenshteinDistance(q, cl);
            })
            .Take(maxCount)
            .ToList();
    }

    private static int LevenshteinDistance(string a, string b)
    {
        var d = new int[a.Length + 1, b.Length + 1];
        for (int i = 0; i <= a.Length; i++) d[i, 0] = i;
        for (int j = 0; j <= b.Length; j++) d[0, j] = j;
        for (int i = 1; i <= a.Length; i++)
        {
            for (int j = 1; j <= b.Length; j++)
            {
                int cost = a[i - 1] == b[j - 1] ? 0 : 1;
                d[i, j] = Math.Min(Math.Min(d[i - 1, j] + 1, d[i, j - 1] + 1), d[i - 1, j - 1] + cost);
            }
        }
        return d[a.Length, b.Length];
    }

    private static string SanitizeFileToken(string name)
    {
        var invalid = Path.GetInvalidFileNameChars();
        var sb = new StringBuilder(name.Length);
        foreach (char c in name)
        {
            sb.Append(Array.IndexOf(invalid, c) >= 0 ? '_' : c);
        }
        return sb.ToString().Trim();
    }
#endif
}
