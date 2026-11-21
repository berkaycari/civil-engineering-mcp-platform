using System.Collections.Concurrent;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.DocumentLifecycle;

public static partial class AutoCadDocumentLifecycleManager
{
#if AUTOCAD_SDK_AVAILABLE
    internal static List<AutoCadNamedView2dDto> CollectNamedViews2d(Database db, Transaction tr)
    {
        var result = new List<AutoCadNamedView2dDto>();
        var vt = (ViewTable)tr.GetObject(db.ViewTableId, OpenMode.ForRead);
        foreach (ObjectId vid in vt)
        {
            if (vid.IsNull || vid.IsErased) continue;
            if (tr.GetObject(vid, OpenMode.ForRead) is not ViewTableRecord vtr) continue;
            if (vtr.IsPaperspaceView) continue;

            // Keep 2D WCS views (or expose direction accurately if tilted)
            result.Add(new AutoCadNamedView2dDto
            {
                Name = vtr.Name,
                Center = [vtr.CenterPoint.X, vtr.CenterPoint.Y],
                Width = vtr.Width,
                Height = vtr.Height,
                ViewDirection = [vtr.ViewDirection.X, vtr.ViewDirection.Y, vtr.ViewDirection.Z],
                TwistAngleDeg = vtr.ViewTwist * (180.0 / Math.PI),
                IsPaperspaceView = vtr.IsPaperspaceView,
                AssociatedLayerState = string.IsNullOrWhiteSpace(vtr.LayerState) ? null : vtr.LayerState
            });
        }
        return result.OrderBy(v => v.Name, StringComparer.OrdinalIgnoreCase).ToList();
    }

    private static bool TryPreviewCadX4(
        string instanceId,
        AutoCadDocumentLifecycleRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        out AutoCadDocumentPreviewResponse? response)
    {
        response = null;
        if (request.Action != "named_view_manage")
        {
            return false;
        }

        Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = AutoCadInspectorH3.ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        List<AutoCadNamedView2dDto> views;
        var warnings = new List<string>();
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            views = CollectNamedViews2d(db, tr);
            var vt = (ViewTable)tr.GetObject(db.ViewTableId, OpenMode.ForRead);
            if (request.ViewAction is "restore_to_active_view" or "delete")
            {
                if (!vt.Has(request.ViewName!))
                {
                    throw new HostExecutionException("NAMED_VIEW_NOT_FOUND", $"Named view '{request.ViewName}' not found in drawing.");
                }
            }
            if (!string.IsNullOrWhiteSpace(request.AssociatedLayerState))
            {
                if (!db.LayerStateManager.HasLayerState(request.AssociatedLayerState))
                {
                    warnings.Add($"Associated layer state '{request.AssociatedLayerState}' does not exist in drawing.");
                }
            }
            tr.Commit();
        }

        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, request });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey, instanceId, docId, digest,
            request.ProjectId, request.ProjectRevision, planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));

        response = new AutoCadDocumentPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            Action = "named_view_manage",
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            NamedViews = views,
            TargetViewName = request.ViewName,
            Warnings = warnings.Count > 0 ? warnings : null,
            Summary = $"Planned named_view_manage '{request.ViewAction}' on '{docId}'"
                + (string.IsNullOrWhiteSpace(request.ViewName) ? string.Empty : $" (view='{request.ViewName}')")
        };
        return true;
    }

    private static AutoCadDocumentApplyResponse ApplyNamedViewCadX4(
        string instanceId,
        Document targetDoc,
        Database db,
        string targetDocId,
        AutoCadDocumentLifecycleRequest inner,
        ConcurrentDictionary<string, long> editCounters)
    {
        var warnings = new List<string>();
        List<AutoCadNamedView2dDto> viewsAfter;
        bool readbackOk = false;

        using (DocumentLock _ = targetDoc.LockDocument())
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var vt = (ViewTable)tr.GetObject(db.ViewTableId, OpenMode.ForWrite);
            string action = inner.ViewAction!;

            switch (action)
            {
                case "list":
                    viewsAfter = CollectNamedViews2d(db, tr);
                    readbackOk = true;
                    break;

                case "save":
                {
                    double cx, cy, vw, vh;
                    if (inner.ViewBbox is double[] bb)
                    {
                        cx = 0.5 * (bb[0] + bb[2]);
                        cy = 0.5 * (bb[1] + bb[3]);
                        vw = bb[2] - bb[0];
                        vh = bb[3] - bb[1];
                    }
                    else
                    {
                        cx = inner.ViewCenter![0];
                        cy = inner.ViewCenter![1];
                        vw = inner.ViewWidth!.Value;
                        vh = inner.ViewHeight!.Value;
                    }

                    ViewTableRecord vtr;
                    if (vt.Has(inner.ViewName!))
                    {
                        vtr = (ViewTableRecord)tr.GetObject(vt[inner.ViewName!], OpenMode.ForWrite);
                    }
                    else
                    {
                        vtr = new ViewTableRecord { Name = inner.ViewName! };
                        vt.Add(vtr);
                        tr.AddNewlyCreatedDBObject(vtr, true);
                    }
                    vtr.IsPaperspaceView = false;
                    vtr.CenterPoint = new Point2d(cx, cy);
                    vtr.Width = vw;
                    vtr.Height = vh;
                    vtr.Target = Point3d.Origin;
                    vtr.ViewDirection = Vector3d.ZAxis;
                    vtr.ViewTwist = 0.0;
                    if (!string.IsNullOrWhiteSpace(inner.AssociatedLayerState))
                    {
                        vtr.LayerState = inner.AssociatedLayerState!;
                    }
                    break;
                }

                case "restore_to_active_view":
                {
                    if (!vt.Has(inner.ViewName!))
                    {
                        throw new HostExecutionException("NAMED_VIEW_NOT_FOUND", $"Named view '{inner.ViewName}' not found.");
                    }
                    var vtr = (ViewTableRecord)tr.GetObject(vt[inner.ViewName!], OpenMode.ForRead);
                    if (vtr.IsPaperspaceView || !vtr.ViewDirection.IsParallelTo(Vector3d.ZAxis, new Tolerance(1e-6, 1e-6)) || vtr.ViewDirection.Z <= 0.0)
                    {
                        throw new HostExecutionException("ERR_UNSUPPORTED_3D_OR_PAPERSPACE_VIEW", $"Named view '{inner.ViewName}' is not a 2D WCS ModelSpace view.");
                    }

                    var vpt = (ViewportTable)tr.GetObject(db.ViewportTableId, OpenMode.ForWrite);
                    if (vpt.Has("*Active"))
                    {
                        var activeVp = (ViewportTableRecord)tr.GetObject(vpt["*Active"], OpenMode.ForWrite);
                        activeVp.CenterPoint = vtr.CenterPoint;
                        activeVp.Width = vtr.Width;
                        activeVp.Height = vtr.Height;
                        activeVp.Target = vtr.Target;
                        activeVp.ViewDirection = vtr.ViewDirection;
                        activeVp.ViewTwist = vtr.ViewTwist;
                    }
                    if (!string.IsNullOrWhiteSpace(vtr.LayerState))
                    {
                        if (db.LayerStateManager.HasLayerState(vtr.LayerState))
                        {
                            LayerStateMasks allMasks = LayerStateMasks.None;
                            foreach (var m in Enum.GetValues<LayerStateMasks>())
                            {
                                allMasks |= m;
                            }
                            db.LayerStateManager.RestoreLayerState(vtr.LayerState, ObjectId.Null, 0, allMasks);
                        }
                        else
                        {
                            warnings.Add($"Associated layer state '{vtr.LayerState}' not found; restored geometry view only.");
                        }
                    }
                    try
                    {
                        targetDoc.Editor?.SetCurrentView(vtr);
                    }
                    catch
                    {
                        // Headless accoreconsole may throw from Editor.SetCurrentView even after *Active VPORT update.
                    }
                    break;
                }

                case "delete":
                {
                    if (!vt.Has(inner.ViewName!))
                    {
                        throw new HostExecutionException("NAMED_VIEW_NOT_FOUND", $"Named view '{inner.ViewName}' not found.");
                    }
                    var vtr = (ViewTableRecord)tr.GetObject(vt[inner.ViewName!], OpenMode.ForWrite);
                    vtr.Erase(true);
                    break;
                }
            }

            tr.Commit();
        }

        if (inner.Action == "named_view_manage")
        {
            if (inner.ViewAction != "list")
            {
                editCounters.AddOrUpdate(targetDocId, 1L, (_, cur) => cur + 1L);
            }
            using Transaction verifyTr = db.TransactionManager.StartTransaction();
            viewsAfter = CollectNamedViews2d(db, verifyTr);
            if (inner.ViewAction == "save")
            {
                readbackOk = viewsAfter.Any(v => string.Equals(v.Name, inner.ViewName, StringComparison.OrdinalIgnoreCase));
            }
            else if (inner.ViewAction == "delete")
            {
                readbackOk = viewsAfter.All(v => !string.Equals(v.Name, inner.ViewName, StringComparison.OrdinalIgnoreCase));
            }
            else if (inner.ViewAction == "restore_to_active_view")
            {
                var vtRead = (ViewTable)verifyTr.GetObject(db.ViewTableId, OpenMode.ForRead);
                var vptRead = (ViewportTable)verifyTr.GetObject(db.ViewportTableId, OpenMode.ForRead);
                if (vtRead.Has(inner.ViewName!) && vptRead.Has("*Active"))
                {
                    var vtrR = (ViewTableRecord)verifyTr.GetObject(vtRead[inner.ViewName!], OpenMode.ForRead);
                    var actR = (ViewportTableRecord)verifyTr.GetObject(vptRead["*Active"], OpenMode.ForRead);
                    readbackOk = Math.Abs(actR.CenterPoint.X - vtrR.CenterPoint.X) < 1e-4
                        && Math.Abs(actR.CenterPoint.Y - vtrR.CenterPoint.Y) < 1e-4
                        && Math.Abs(actR.Height - vtrR.Height) < 1e-4;
                }
            }
            else
            {
                readbackOk = true;
            }
            verifyTr.Commit();

            if (!readbackOk)
            {
                throw new HostExecutionException("READBACK_VERIFICATION_FAILED", $"Named view '{inner.ViewAction}' failed post-commit readback verification.");
            }
        }
        else
        {
            viewsAfter = [];
        }

        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmodAfter = AutoCadInspectorH3.ReadDbmod(isActive);
        long editCounterAfter = editCounters.GetOrAdd(targetDocId, 0L);
        string updatedDigest = PreviewTokenHelper.ComputeDrawingStateDigest(targetDocId, dbmodAfter, editCounterAfter, (int)db.Insunits);

        return new AutoCadDocumentApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = targetDocId,
            Action = "named_view_manage",
            Succeeded = true,
            ReadbackVerified = true,
            NamedViews = viewsAfter,
            TargetViewName = inner.ViewName,
            UpdatedDrawingStateDigest = updatedDigest,
            Warnings = warnings.Count > 0 ? warnings : null,
            Summary = $"Executed named_view_manage '{inner.ViewAction}'"
                + (string.IsNullOrWhiteSpace(inner.ViewName) ? string.Empty : $" for '{inner.ViewName}'")
                + $" ({viewsAfter.Count} 2D named view(s) present)."
        };
    }
#else
    private static bool TryPreviewCadX4(
        string instanceId,
        AutoCadDocumentLifecycleRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        out AutoCadDocumentPreviewResponse? response)
    {
        response = null;
        return false;
    }
#endif
}
