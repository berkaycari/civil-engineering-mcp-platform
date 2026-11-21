using System.Collections.Concurrent;
using System.Security.Cryptography;
using System.Text;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.DocumentLifecycle;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.PlottingServices;
#endif

namespace Cemp.AutoCad.Plugin.DocumentLifecycle;

public static partial class AutoCadDocumentLifecycleManager
{
    private static readonly object AuditCoordinationLock = new();

    public static AutoCadDocumentPreviewResponse Preview(
        string instanceId,
        AutoCadDocumentLifecycleRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey)
    {
        request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        if (TryPreviewCadX2(instanceId, request, editCounters, signingKey, out var cadX2Preview))
        {
            return cadX2Preview!;
        }
        if (TryPreviewCadX4(instanceId, request, editCounters, signingKey, out var cadX4Preview))
        {
            return cadX4Preview!;
        }
        if (TryPreviewCadX6(instanceId, request, editCounters, signingKey, out var cadX6Preview))
        {
            return cadX6Preview!;
        }
        string docId;
        string digest;
        int? purgeCandidates = null;
        List<AutoCadXrefInfoDto>? xrefs = null;

        if (request.Action == "open")
        {
            docId = request.DocumentId ?? "doc-open-pending";
            digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 0);
            if (!File.Exists(request.FilePath!))
            {
                throw new HostExecutionException("FILE_NOT_FOUND", $"Drawing file '{request.FilePath}' does not exist.");
            }
        }
        else
        {
            Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: false);
            Database db = targetDoc.Database;
            docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
            bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
            int dbmod = AutoCadInspectorH3.ReadDbmod(isActive);
            long editCounter = editCounters.GetOrAdd(docId, 0L);
            digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

            if (request.Action == "purge")
            {
                purgeCandidates = CollectPurgeableIds(db).Count;
            }
            else if (request.Action == "inspect_xrefs")
            {
                xrefs = AutoCadInspectorH3.InspectXrefsInternal(db);
            }
        }

        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, request });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey, instanceId, docId, digest,
            request.ProjectId, request.ProjectRevision, planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));

        return new AutoCadDocumentPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            Action = request.Action,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PurgeCandidateCount = purgeCandidates,
            Xrefs = xrefs,
            Summary = $"Planned document lifecycle action '{request.Action}' on '{docId}'"
                + (purgeCandidates.HasValue ? $" ({purgeCandidates.Value} purgeable object(s))" : string.Empty)
        };
#else
        string docId = request.DocumentId ?? "doc-simulated-1";
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, request });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey, instanceId, docId, digest, request.ProjectId, request.ProjectRevision, planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));
        return new AutoCadDocumentPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            Action = request.Action,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PurgeCandidateCount = request.Action == "purge" ? 2 : null,
            Summary = $"Simulated document lifecycle preview '{request.Action}'"
        };
#endif
    }

    public static AutoCadDocumentApplyResponse Apply(
        string instanceId,
        AutoCadDocumentApplyRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        HashSet<string> consumedNonces)
    {
        request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        AutoCadDocumentLifecycleRequest inner = request.Request;
        if (TryApplyStandaloneCadX2(instanceId, request, editCounters, signingKey, consumedNonces, out var cadX2StandaloneApply))
        {
            return cadX2StandaloneApply!;
        }

        if (inner.Action == "open")
        {
            string docId = request.DocumentId;
            string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 0);
            if (!string.Equals(request.ExpectedDrawingStateDigest, currentDigest, StringComparison.OrdinalIgnoreCase))
            {
                throw new HostExecutionException("STALE_DRAWING_CONTEXT", "Drawing state digest mismatch for open.");
            }
            string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, request = inner });
            PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
                signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
                inner.ProjectId, inner.ProjectRevision, planSha, currentDigest);

            string fullPath = Path.GetFullPath(inner.FilePath!);
            if (!File.Exists(fullPath))
            {
                throw new HostExecutionException("FILE_NOT_FOUND", $"Drawing file '{fullPath}' does not exist.");
            }

            DocumentCollection? docMgr = Application.DocumentManager
                ?? throw new HostExecutionException("NO_DOCUMENT_MANAGER", "DocumentManager unavailable.");
            var extType = Type.GetType("Autodesk.AutoCAD.ApplicationServices.DocumentCollectionExtension, acmgd");
            var openMethod = extType?.GetMethod("Open", [typeof(DocumentCollection), typeof(string), typeof(bool)]);
            if (openMethod is null)
            {
                throw new HostExecutionException(
                    "OPEN_DOCUMENT_UNAVAILABLE",
                    "DocumentCollectionExtension.Open (acmgd.dll) is unavailable in this AutoCAD host context (e.g. headless console host).");
            }
            Document opened = (Document)(openMethod.Invoke(null, [docMgr, fullPath, inner.ReadOnly ?? false])
                ?? throw new HostExecutionException("OPEN_DOCUMENT_FAILED", $"Failed to open '{fullPath}'."));
            docMgr.MdiActiveDocument = opened;
            string openedId = AutoCadDrawingSession.ComputeDocumentId(opened, opened.Database);

            return new AutoCadDocumentApplyResponse
            {
                InstanceId = instanceId,
                DocumentId = openedId,
                Action = "open",
                Succeeded = true,
                OutputPath = fullPath,
                Summary = $"Opened '{fullPath}' as active document '{openedId}'."
            };
        }

        Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string targetDocId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmodBefore = AutoCadInspectorH3.ReadDbmod(isActive);
        long editCounterBefore = editCounters.GetOrAdd(targetDocId, 0L);
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(targetDocId, dbmodBefore, editCounterBefore, (int)db.Insunits);

        if (!string.Equals(request.ExpectedDrawingStateDigest, digest, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", "Drawing state changed since preview.");
        }

        string applyPlanSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = targetDocId, request = inner });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, targetDocId,
            inner.ProjectId, inner.ProjectRevision, applyPlanSha, digest);

        if (inner.Action == "named_view_manage")
        {
            return ApplyNamedViewCadX4(instanceId, targetDoc, db, targetDocId, inner, editCounters);
        }
        if (inner.Action == "checkpoint_manage")
        {
            return ApplyCheckpointManageCadX6(instanceId, targetDoc, db, targetDocId, inner, editCounters);
        }

        switch (inner.Action)
        {
            case "save":
            case "save_as":
            {
                string destPath = inner.Action == "save_as"
                    ? Path.GetFullPath(inner.FilePath!)
                    : (!string.IsNullOrWhiteSpace(db.Filename) ? Path.GetFullPath(db.Filename)
                        : throw new HostExecutionException("ERR_UNSAVED_DRAWING", "Active drawing has no path on disk; use save_as."));

                string? backupPath = CreateVerifiedPreSaveBackup(destPath);
                string? dir = Path.GetDirectoryName(destPath);
                if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);

                using (DocumentLock _ = targetDoc.LockDocument())
                {
                    db.SaveAs(destPath, true, DwgVersion.Current, db.SecurityParameters);
                }

                var (bytesLen, shaHex) = VerifyOutputFileNonEmptyAndHash(destPath, "DWG");
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = targetDocId,
                    Action = inner.Action,
                    Succeeded = true,
                    OutputPath = destPath,
                    BackupPath = backupPath,
                    OutputSizeBytes = bytesLen,
                    OutputSha256 = shaHex,
                    Summary = $"Saved drawing to '{destPath}' ({bytesLen} bytes, sha256={shaHex[..12]}...)."
                };
            }

            case "configure_layout":
            {
                AutoCadLayoutConfigDto cfg = inner.Layout!;
                using (DocumentLock _ = targetDoc.LockDocument())
                {
                    LayoutManager lm = LayoutManager.Current;
                    if (cfg.Activate) lm.CurrentLayout = cfg.LayoutName;

                    using Transaction tr = db.TransactionManager.StartTransaction();
                    ObjectId layoutId = lm.GetLayoutId(cfg.LayoutName);
                    if (layoutId.IsNull)
                    {
                        throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{cfg.LayoutName}' not found.");
                    }
                    var layout = (Layout)tr.GetObject(layoutId, OpenMode.ForWrite);
                    if (!string.IsNullOrWhiteSpace(cfg.PlotDevice) || !string.IsNullOrWhiteSpace(cfg.CanonicalMediaName))
                    {
                        PlotSettingsValidator psv = PlotSettingsValidator.Current;
                        psv.SetPlotConfigurationName(
                            layout,
                            cfg.PlotDevice ?? layout.PlotConfigurationName,
                            cfg.CanonicalMediaName ?? layout.CanonicalMediaName);
                    }
                    tr.Commit();
                }

                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = targetDocId,
                    Action = "configure_layout",
                    Succeeded = true,
                    Summary = $"Configured layout '{cfg.LayoutName}'."
                };
            }

            case "plot_pdf":
            {
                string pdfPath = Path.GetFullPath(inner.FilePath!);
                string? pdfDir = Path.GetDirectoryName(pdfPath);
                if (!string.IsNullOrEmpty(pdfDir)) Directory.CreateDirectory(pdfDir);

                using (DocumentLock _ = targetDoc.LockDocument())
                {
                    PlotActiveLayoutToPdf(targetDoc, db, pdfPath, inner.Layout?.LayoutName);
                }

                var (size, sha) = VerifyPdfHeaderAndHash(pdfPath);
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = targetDocId,
                    Action = "plot_pdf",
                    Succeeded = true,
                    OutputPath = pdfPath,
                    OutputSizeBytes = size,
                    OutputSha256 = sha,
                    Summary = $"Plotted PDF to '{pdfPath}' ({size} bytes, sha256={sha[..12]}...)."
                };
            }

            case "purge":
            {
                int purgedCount = 0;
                using (DocumentLock _ = targetDoc.LockDocument())
                {
                    ObjectIdCollection ids = CollectPurgeableIds(db);
                    using Transaction tr = db.TransactionManager.StartTransaction();
                    foreach (ObjectId oid in ids)
                    {
                        DBObject obj = tr.GetObject(oid, OpenMode.ForWrite);
                        obj.Erase();
                        purgedCount++;
                    }
                    tr.Commit();
                }
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = targetDocId,
                    Action = "purge",
                    Succeeded = true,
                    PurgedCount = purgedCount,
                    Summary = $"Purged {purgedCount} unused database object(s)."
                };
            }

            case "audit":
            {
                bool fix = inner.FixErrors ?? false;
                AuditMeasurementResult auditRes = ExecuteMeasuredAudit(targetDoc, db, fix);
                return auditRes.ToResponse(instanceId, targetDocId);
            }

            case "inspect_xrefs":
            {
                List<AutoCadXrefInfoDto> xrefs = AutoCadInspectorH3.InspectXrefsInternal(db);
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = targetDocId,
                    Action = "inspect_xrefs",
                    Succeeded = true,
                    Xrefs = xrefs,
                    Summary = $"Inspected {xrefs.Count} external reference(s)."
                };
            }

            case "summary_info_inspect":
            case "summary_info_set":
            case "units_and_limits_configure":
            case "sysvars_inspect_and_set":
            case "extents_and_limits_inspect":
                return ApplyActiveDocCadX2(instanceId, targetDoc, db, targetDocId, inner);

            default:
                throw new HostExecutionException("ERR_UNSUPPORTED_DOC_ACTION", $"Unsupported action '{inner.Action}'.");
        }
#else
        string docId = request.DocumentId;
        AutoCadDocumentLifecycleRequest inner = request.Request;
        string expectedDigest = inner.Action == "open"
            ? PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 0)
            : PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, request = inner });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
            inner.ProjectId, inner.ProjectRevision, planSha, expectedDigest);

        if (inner.Action == "audit")
        {
            return AuditResultHelper.Unavailable(
                inner.FixErrors ?? false,
                "simulated_session",
                "simulated_no_counts",
                $"Simulated audit (fixErrors={inner.FixErrors ?? false}); real counts unavailable in simulated session."
            ).ToResponse(instanceId, docId);
        }

        return new AutoCadDocumentApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            Action = inner.Action,
            Succeeded = true,
            OutputPath = inner.FilePath,
            PurgedCount = inner.Action == "purge" ? 2 : null,
            Summary = $"Simulated document lifecycle apply '{inner.Action}'."
        };
#endif
    }

#if AUTOCAD_SDK_AVAILABLE
    private static AuditMeasurementResult ExecuteMeasuredAudit(Document targetDoc, Database db, bool fix)
    {
        string executionId = $"aud-{Guid.NewGuid():N}";
        string tempLogDir = Path.Combine(Path.GetTempPath(), $"cemp_audit_{executionId}");
        object? prevLogMode = null;
        object? prevLogPath = null;
        object? prevAuditCtl = null;
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);

        string? expectedAdtPath = null;
        string? backupAdtPath = null;
        bool backedUpPreExistingAdt = false;
        AuditArtifactBaseline baseline = new() { ExistedBefore = false, PreExistingMovedAside = false };

        lock (AuditCoordinationLock)
        {
            DateTime startedAtUtc = DateTime.UtcNow;
            try
            {
                if (!string.IsNullOrWhiteSpace(db.Filename) && File.Exists(db.Filename))
                {
                    expectedAdtPath = Path.ChangeExtension(db.Filename, ".adt");
                    if (File.Exists(expectedAdtPath))
                    {
                        byte[] preBytes = ReadAllBytesShared(expectedAdtPath);
                        long preLength = preBytes.Length;
                        DateTime preWriteUtc = File.GetLastWriteTimeUtc(expectedAdtPath);
                        string preSha = ArtifactTransportHelper.ComputeBytesSha256Hex(preBytes);
                        backupAdtPath = $"{expectedAdtPath}.cemp-preaudit-{executionId}.bak";
                        bool moved = false;
                        try
                        {
                            File.Move(expectedAdtPath, backupAdtPath, overwrite: true);
                            backedUpPreExistingAdt = true;
                            moved = true;
                        }
                        catch
                        {
                            moved = false;
                        }
                        baseline = new AuditArtifactBaseline
                        {
                            ExistedBefore = true,
                            PreExistingMovedAside = moved,
                            SizeBefore = preLength,
                            LastWriteUtcBefore = preWriteUtc,
                            Sha256Before = preSha,
                        };
                    }
                }

                // Refresh startedAtUtc immediately before running AutoCAD AUDIT after any backup I/O
                startedAtUtc = DateTime.UtcNow;

                using (DocumentLock _ = targetDoc.LockDocument())
                {
                    bool logEnabled = false;
                    try
                    {
                        prevAuditCtl = Application.GetSystemVariable("AUDITCTL");
                        Application.SetSystemVariable("AUDITCTL", 1);
                    }
                    catch { }

                    if (isActive)
                    {
                        try
                        {
                            Directory.CreateDirectory(tempLogDir);
                            prevLogMode = Application.GetSystemVariable("LOGFILEMODE");
                            prevLogPath = Application.GetSystemVariable("LOGFILEPATH");
                            Application.SetSystemVariable("LOGFILEPATH", tempLogDir);
                            Application.SetSystemVariable("LOGFILEMODE", 1);
                            logEnabled = true;
                        }
                        catch { }
                    }

                    try
                    {
                        // Note: DatabaseExtension.Audit(fix, true) echoes audit counts when log/echo is active
                        // without colliding with an already-running command context (unlike Editor.Command).
                        db.Audit(fix, logEnabled);
                    }
                    finally
                    {
                        if (logEnabled)
                        {
                            try { Application.SetSystemVariable("LOGFILEMODE", 0); } catch { }
                            if (prevLogPath is not null)
                            {
                                try { Application.SetSystemVariable("LOGFILEPATH", prevLogPath); } catch { }
                            }
                            if (prevLogMode is not null)
                            {
                                try { Application.SetSystemVariable("LOGFILEMODE", prevLogMode); } catch { }
                            }
                        }
                        if (prevAuditCtl is not null)
                        {
                            try { Application.SetSystemVariable("AUDITCTL", prevAuditCtl); } catch { }
                        }
                    }

                    DateTime completedAtUtc = DateTime.UtcNow;

                    if (expectedAdtPath is not null)
                    {
                        string? dir = Path.GetDirectoryName(expectedAdtPath);
                        string stem = Path.GetFileNameWithoutExtension(expectedAdtPath);
                        int candidateCount = 0;
                        if (!string.IsNullOrEmpty(dir) && Directory.Exists(dir))
                        {
                            DateTime windowMin = startedAtUtc.AddSeconds(-2);
                            string exactName = Path.GetFileName(expectedAdtPath);
                            candidateCount = Directory.EnumerateFiles(dir, "*.adt")
                                .Where(p =>
                                {
                                    string fn = Path.GetFileName(p);
                                    return string.Equals(fn, exactName, StringComparison.OrdinalIgnoreCase)
                                        || fn.StartsWith($"{stem}.", StringComparison.OrdinalIgnoreCase)
                                            && !fn.EndsWith(".bak", StringComparison.OrdinalIgnoreCase);
                                })
                                .Count(p => File.GetLastWriteTimeUtc(p) >= windowMin);
                        }

                        if (File.Exists(expectedAdtPath))
                        {
                            byte[] adtBytes = ReadAllBytesShared(expectedAdtPath);
                            DateTime writeUtc = File.GetLastWriteTimeUtc(expectedAdtPath);
                            AuditMeasurementResult adtRes = AuditResultHelper.EvaluateCandidateArtifact(
                                executionId,
                                startedAtUtc,
                                completedAtUtc,
                                fix,
                                baseline,
                                candidateExists: true,
                                adtBytes,
                                writeUtc,
                                Math.Max(1, candidateCount),
                                "autocad_adt_file");
                            if (adtRes.AuditStatus == "measured")
                            {
                                return adtRes;
                            }
                            if (candidateCount > 1 || adtRes.AuditFreshnessStatus is "stale_preexisting_artifact" or "timestamp_outside_execution_window")
                            {
                                return adtRes;
                            }
                        }
                    }

                    if (logEnabled && Directory.Exists(tempLogDir))
                    {
                        var logFiles = Directory.EnumerateFiles(tempLogDir, "*.log").ToList();
                        if (logFiles.Count > 0)
                        {
                            string firstLog = logFiles[0];
                            byte[] logBytes = ReadAllBytesShared(firstLog);
                            DateTime logWriteUtc = File.GetLastWriteTimeUtc(firstLog);
                            return AuditResultHelper.EvaluateCandidateArtifact(
                                executionId,
                                startedAtUtc,
                                completedAtUtc,
                                fix,
                                new AuditArtifactBaseline { ExistedBefore = false },
                                candidateExists: true,
                                logBytes,
                                logWriteUtc,
                                logFiles.Count,
                                "autocad_command_log");
                        }
                    }

                    return AuditResultHelper.Unavailable(
                        fix,
                        "managed_db_audit_only",
                        "managed_api_no_counts",
                        $"Database.Audit(fixErrors={fix}, id={executionId}) completed; AutoCAD managed API returns void and no fresh .adt/log summary was available, so aggregate counts are unavailable.")
                        .WithProvenance(executionId, startedAtUtc, completedAtUtc, null, null, "missing_adt_artifact");
                }
            }
            catch (Exception ex)
            {
                return AuditResultHelper.Failed(fix, ex.Message)
                    .WithProvenance(executionId, startedAtUtc, DateTime.UtcNow, null, null, "execution_failed");
            }
            finally
            {
                if (backedUpPreExistingAdt && backupAdtPath is not null && expectedAdtPath is not null && File.Exists(backupAdtPath))
                {
                    try
                    {
                        File.Move(backupAdtPath, expectedAdtPath, overwrite: true);
                    }
                    catch { }
                }
                else if (backupAdtPath is not null && File.Exists(backupAdtPath))
                {
                    try { File.Delete(backupAdtPath); } catch { }
                }
                try
                {
                    if (Directory.Exists(tempLogDir)) Directory.Delete(tempLogDir, recursive: true);
                }
                catch { }
            }
        }
    }

    private static ObjectIdCollection CollectPurgeableIds(Database db)
    {
        var ids = new ObjectIdCollection();
        using Transaction tr = db.TransactionManager.StartTransaction();
        foreach (ObjectId symId in (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead))
            ids.Add(symId);
        foreach (ObjectId symId in (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead))
            ids.Add(symId);
        foreach (ObjectId symId in (TextStyleTable)tr.GetObject(db.TextStyleTableId, OpenMode.ForRead))
            ids.Add(symId);
        foreach (ObjectId symId in (LinetypeTable)tr.GetObject(db.LinetypeTableId, OpenMode.ForRead))
            ids.Add(symId);
        tr.Commit();
        db.Purge(ids);
        return ids;
    }

    private static byte[] ReadAllBytesShared(string path)
    {
        using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        using var ms = new MemoryStream();
        fs.CopyTo(ms);
        return ms.ToArray();
    }

    private static string? CreateVerifiedPreSaveBackup(string destPath)
    {
        if (!File.Exists(destPath)) return null;
        string backupPath = destPath + $".bak.{DateTime.UtcNow:yyyyMMddHHmmss}";
        byte[] origBytes = ReadAllBytesShared(destPath);
        File.WriteAllBytes(backupPath, origBytes);
        byte[] origSha = SHA256.HashData(origBytes);
        byte[] bakSha = SHA256.HashData(ReadAllBytesShared(backupPath));
        if (!CryptographicOperations.FixedTimeEquals(origSha, bakSha))
        {
            throw new HostExecutionException("BACKUP_VERIFICATION_FAILED", $"Pre-save backup '{backupPath}' failed checksum verification.");
        }
        return backupPath;
    }

    private static (long Size, string Sha256) VerifyOutputFileNonEmptyAndHash(string path, string kind)
    {
        if (!File.Exists(path))
        {
            throw new HostExecutionException("OUTPUT_MISSING", $"Expected {kind} output '{path}' was not created.");
        }
        byte[] bytes = ReadAllBytesShared(path);
        if (bytes.LongLength == 0)
        {
            throw new HostExecutionException("OUTPUT_EMPTY", $"Expected {kind} output '{path}' is empty.");
        }
        return (bytes.LongLength, Convert.ToHexStringLower(SHA256.HashData(bytes)));
    }

    private static (long Size, string Sha256) VerifyPdfHeaderAndHash(string pdfPath)
    {
        var (size, sha) = VerifyOutputFileNonEmptyAndHash(pdfPath, "PDF");
        byte[] head = new byte[5];
        using (var fs = File.OpenRead(pdfPath))
        {
            int read = fs.Read(head, 0, 5);
            if (read < 5 || Encoding.ASCII.GetString(head) != "%PDF-")
            {
                throw new HostExecutionException("PDF_VERIFICATION_FAILED", $"Output '{pdfPath}' does not start with %PDF- magic header.");
            }
        }
        return (size, sha);
    }

    private static void PlotActiveLayoutToPdf(Document doc, Database db, string pdfPath, string? layoutName)
    {
        object prevBgPlot = Application.GetSystemVariable("BACKGROUNDPLOT");
        Application.SetSystemVariable("BACKGROUNDPLOT", 0);
        try
        {
            using Transaction tr = db.TransactionManager.StartTransaction();
            LayoutManager lm = LayoutManager.Current;
            string targetLayout = string.IsNullOrWhiteSpace(layoutName) ? lm.CurrentLayout : layoutName;
            ObjectId layoutId = lm.GetLayoutId(targetLayout);
            if (layoutId.IsNull)
            {
                throw new HostExecutionException("LAYOUT_NOT_FOUND", $"Layout '{targetLayout}' not found for plotting.");
            }
            Layout layout = (Layout)tr.GetObject(layoutId, OpenMode.ForRead);

            using var pi = new PlotInfo { Layout = layoutId };
            using var ps = new PlotSettings(layout.ModelType);
            ps.CopyFrom(layout);

            PlotSettingsValidator psv = PlotSettingsValidator.Current;
            psv.SetPlotConfigurationName(ps, "DWG To PDF.pc3", "ISO_full_bleed_A3_(420.00_x_297.00_MM)");
            psv.SetPlotType(ps, Autodesk.AutoCAD.DatabaseServices.PlotType.Extents);
            psv.SetUseStandardScale(ps, true);
            psv.SetStdScaleType(ps, StdScaleType.ScaleToFit);
            psv.SetPlotCentered(ps, true);

            pi.OverrideSettings = ps;
            var piv = new PlotInfoValidator { MediaMatchingPolicy = MatchingPolicy.MatchEnabled };
            piv.Validate(pi);

            if (PlotFactory.ProcessPlotState != ProcessPlotState.NotPlotting)
            {
                throw new HostExecutionException("PLOT_ENGINE_BUSY", "AutoCAD PlotFactory is already plotting.", retryable: true);
            }

            using PlotEngine pe = PlotFactory.CreatePublishEngine();
            pe.BeginPlot(null, null);
            pe.BeginDocument(pi, doc.Name, null, 1, true, pdfPath);
            using var ppi = new PlotPageInfo();
            pe.BeginPage(ppi, pi, true, null);
            pe.BeginGenerateGraphics(null);
            pe.EndGenerateGraphics(null);
            pe.EndPage(null);
            pe.EndDocument(null);
            pe.EndPlot(null);
            tr.Commit();
        }
        finally
        {
            try { Application.SetSystemVariable("BACKGROUNDPLOT", prevBgPlot); } catch { }
        }
    }
#endif
}
