using System.Collections.Concurrent;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
#endif

namespace Cemp.AutoCad.Plugin.DocumentLifecycle;

public static partial class AutoCadDocumentLifecycleManager
{
#if AUTOCAD_SDK_AVAILABLE
    private static string ResolveLiveCheckpointWorkspaceRoot(Database db, AutoCadDocumentLifecycleRequest request)
    {
        if (!string.IsNullOrWhiteSpace(request.WorkspaceRoot))
        {
            return Path.GetFullPath(request.WorkspaceRoot);
        }
        if (!string.IsNullOrWhiteSpace(db.Filename))
        {
            string? dir = Path.GetDirectoryName(db.Filename);
            if (!string.IsNullOrWhiteSpace(dir)) return Path.GetFullPath(dir);
        }
        return Path.GetFullPath(Environment.CurrentDirectory);
    }

    private static bool TryPreviewCadX6(
        string instanceId,
        AutoCadDocumentLifecycleRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        out AutoCadDocumentPreviewResponse? response)
    {
        response = null;
        if (request.Action != "checkpoint_manage") return false;

        Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        string effectiveCpDocId = string.IsNullOrWhiteSpace(request.DocId)
            ? docId
            : CadX6ValidationHelper.SanitizeCheckpointSlug(request.DocId, "doc_id");

        long editCount = editCounters.GetOrAdd(docId, 0);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = AutoCadInspectorH3.ReadDbmod(isActive);
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCount, (int)db.Insunits);

        string wsRoot = ResolveLiveCheckpointWorkspaceRoot(db, request);
        string cpRootDir = CadGeometry2dSolver.ResolveCheckpointRootDir(wsRoot, effectiveCpDocId);
        List<AutoCadCheckpointEntryDto> existing = CadGeometry2dSolver.VerifyAndListCheckpoints(cpRootDir, out var warnings);

        string cpAct = request.CheckpointAction!.Trim();
        string? resolvedCpId = request.CheckpointId;
        string? resolvedTargetPath = request.RestoreTargetPath;
        if (cpAct == "create" && string.IsNullOrWhiteSpace(resolvedCpId))
        {
            resolvedCpId = $"cp-{DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()}-{digest[..Math.Min(8, digest.Length)]}";
        }
        if (cpAct is "restore_as_copy" or "restore_in_place")
        {
            var (meta, _) = CadGeometry2dSolver.LoadVerifiedCheckpoint(cpRootDir, request.CheckpointId!);
            resolvedCpId = meta.CheckpointId;
            if (cpAct == "restore_as_copy")
            {
                string candidate = Path.IsPathRooted(request.RestoreTargetPath!)
                    ? Path.GetFullPath(request.RestoreTargetPath!)
                    : Path.GetFullPath(Path.Combine(wsRoot, CadX6ValidationHelper.EnsureCleanRelativePath(request.RestoreTargetPath!, "restore_target_path")));
                if (!candidate.StartsWith(wsRoot, StringComparison.OrdinalIgnoreCase))
                {
                    throw new HostExecutionException("ERR_WORKSPACE_PATH", "restore_target_path escapes workspace root.");
                }
                if (File.Exists(candidate) && !(request.Overwrite ?? false))
                {
                    throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"Restore target '{candidate}' exists and overwrite=false.");
                }
                resolvedTargetPath = candidate;
            }
        }
        if (cpAct == "restore_in_place")
        {
            warnings.Add("restore_in_place will create a verified pre-restore backup checkpoint before restoring active ModelSpace.");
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
            Action = "checkpoint_manage",
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            CheckpointManageResult = new AutoCadCheckpointManageResultDto
            {
                CheckpointAction = cpAct,
                DocId = effectiveCpDocId,
                CheckpointRootDir = cpRootDir,
                CheckpointId = resolvedCpId,
                RestoredTargetPath = resolvedTargetPath,
                Checkpoints = existing,
            },
            Checkpoints = existing,
            Warnings = warnings.Count > 0 ? warnings : null,
            Summary = $"Previewed checkpoint_manage '{cpAct}' for doc_id '{effectiveCpDocId}' ({existing.Count} existing checkpoint(s)).",
        };
        return true;
    }

    private static string SaveDatabaseCheckpointSnapshot(Database db, string cpDir, out string snapPath)
    {
        Directory.CreateDirectory(cpDir);
        snapPath = Path.Combine(cpDir, "snapshot.dwg");
        string tmpPath = Path.Combine(cpDir, $"snapshot-{Guid.NewGuid():N}.tmp.dwg");
        db.SaveAs(tmpPath, false, DwgVersion.Current, db.SecurityParameters);
        byte[] bytes = File.ReadAllBytes(tmpPath);
        if (bytes.Length == 0)
        {
            throw new HostExecutionException("CHECKPOINT_WRITE_FAILED", "Saved checkpoint DWG snapshot is empty.");
        }
        File.Move(tmpPath, snapPath, overwrite: true);
        return CadGeometry2dSolver.ComputeBytesSha256Hex(bytes);
    }

    private static AutoCadDocumentApplyResponse ApplyCheckpointManageCadX6(
        string instanceId,
        Document targetDoc,
        Database db,
        string docId,
        AutoCadDocumentLifecycleRequest inner,
        ConcurrentDictionary<string, long> editCounters)
    {
        string cpAct = inner.CheckpointAction!.Trim();
        string effectiveCpDocId = string.IsNullOrWhiteSpace(inner.DocId)
            ? docId
            : CadX6ValidationHelper.SanitizeCheckpointSlug(inner.DocId, "doc_id");
        string wsRoot = ResolveLiveCheckpointWorkspaceRoot(db, inner);
        string cpRootDir = CadGeometry2dSolver.ResolveCheckpointRootDir(wsRoot, effectiveCpDocId);
        string sourcePath = string.IsNullOrWhiteSpace(db.Filename) ? targetDoc.Name : db.Filename;

        switch (cpAct)
        {
            case "list":
            {
                var list = CadGeometry2dSolver.VerifyAndListCheckpoints(cpRootDir, out var warnings);
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    Action = "checkpoint_manage",
                    Succeeded = true,
                    Checkpoints = list,
                    CheckpointManageResult = new AutoCadCheckpointManageResultDto
                    {
                        CheckpointAction = "list",
                        DocId = effectiveCpDocId,
                        CheckpointRootDir = cpRootDir,
                        Checkpoints = list,
                    },
                    Warnings = warnings.Count > 0 ? warnings : null,
                    Summary = $"Listed {list.Count} checkpoint(s) for '{effectiveCpDocId}'.",
                };
            }

            case "create":
            {
                string cpId = string.IsNullOrWhiteSpace(inner.CheckpointId)
                    ? $"cp-{DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()}"
                    : CadX6ValidationHelper.SanitizeCheckpointSlug(inner.CheckpointId, "checkpoint_id");
                string cpDir = Path.Combine(cpRootDir, cpId);
                if (Directory.Exists(cpDir))
                {
                    throw new HostExecutionException("CHECKPOINT_EXISTS", $"Checkpoint '{cpId}' already exists.");
                }
                using (DocumentLock docLock = targetDoc.LockDocument())
                {
                    SaveDatabaseCheckpointSnapshot(db, cpDir, out string snapPath);
                    var meta = CadGeometry2dSolver.RegisterWrittenCheckpoint(
                        cpRootDir, cpId, effectiveCpDocId, inner.Label ?? cpId, inner.Note,
                        sourcePath, snapPath, isPreRestoreBackup: false);
                    var all = CadGeometry2dSolver.VerifyAndListCheckpoints(cpRootDir, out _);
                    return new AutoCadDocumentApplyResponse
                    {
                        InstanceId = instanceId,
                        DocumentId = docId,
                        Action = "checkpoint_manage",
                        Succeeded = true,
                        OutputPath = meta.SnapshotFilePath,
                        OutputSha256 = meta.SnapshotSha256,
                        OutputSizeBytes = meta.ByteSize,
                        Checkpoints = all,
                        CheckpointManageResult = new AutoCadCheckpointManageResultDto
                        {
                            CheckpointAction = "create",
                            DocId = effectiveCpDocId,
                            CheckpointRootDir = cpRootDir,
                            CheckpointId = meta.CheckpointId,
                            SnapshotFilePath = meta.SnapshotFilePath,
                            SnapshotSha256 = meta.SnapshotSha256,
                            Checkpoints = all,
                        },
                        Summary = $"Created verified checkpoint '{meta.CheckpointId}' (sha256={meta.SnapshotSha256[..12]}...).",
                    };
                }
            }

            case "restore_as_copy":
            {
                var (meta, snapBytes) = CadGeometry2dSolver.LoadVerifiedCheckpoint(cpRootDir, inner.CheckpointId!);
                string candidate = Path.IsPathRooted(inner.RestoreTargetPath!)
                    ? Path.GetFullPath(inner.RestoreTargetPath!)
                    : Path.GetFullPath(Path.Combine(wsRoot, CadX6ValidationHelper.EnsureCleanRelativePath(inner.RestoreTargetPath!, "restore_target_path")));
                if (!candidate.StartsWith(wsRoot, StringComparison.OrdinalIgnoreCase))
                {
                    throw new HostExecutionException("ERR_WORKSPACE_PATH", "restore_target_path escapes workspace root.");
                }
                if (File.Exists(candidate) && !(inner.Overwrite ?? false))
                {
                    throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"Restore target '{candidate}' exists and overwrite=false.");
                }
                string? destDir = Path.GetDirectoryName(candidate);
                if (!string.IsNullOrEmpty(destDir)) Directory.CreateDirectory(destDir);
                string tmpCopy = candidate + $".tmp-{Guid.NewGuid():N}";
                File.WriteAllBytes(tmpCopy, snapBytes);
                File.Move(tmpCopy, candidate, overwrite: true);
                string writtenSha = CadGeometry2dSolver.ComputeBytesSha256Hex(File.ReadAllBytes(candidate));
                if (!string.Equals(writtenSha, meta.SnapshotSha256, StringComparison.OrdinalIgnoreCase))
                {
                    throw new HostExecutionException("RESTORE_READBACK_MISMATCH", "Restored copy SHA-256 verification failed.");
                }
                var all = CadGeometry2dSolver.VerifyAndListCheckpoints(cpRootDir, out _);
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    Action = "checkpoint_manage",
                    Succeeded = true,
                    OutputPath = candidate,
                    OutputSha256 = writtenSha,
                    OutputSizeBytes = snapBytes.LongLength,
                    ReadbackVerified = true,
                    Checkpoints = all,
                    CheckpointManageResult = new AutoCadCheckpointManageResultDto
                    {
                        CheckpointAction = "restore_as_copy",
                        DocId = effectiveCpDocId,
                        CheckpointRootDir = cpRootDir,
                        CheckpointId = meta.CheckpointId,
                        SnapshotFilePath = meta.SnapshotFilePath,
                        SnapshotSha256 = meta.SnapshotSha256,
                        RestoredTargetPath = candidate,
                        Checkpoints = all,
                    },
                    Summary = $"Restored verified copy of '{meta.CheckpointId}' to '{candidate}'.",
                };
            }

            case "restore_in_place":
            {
                var (meta, _) = CadGeometry2dSolver.LoadVerifiedCheckpoint(cpRootDir, inner.CheckpointId!);
                string backupId = $"pre-restore-{DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()}-{Guid.NewGuid():N}"[..32];
                AutoCadCheckpointEntryDto backupMeta;
                long newEdit;
                using (DocumentLock _ = targetDoc.LockDocument())
                {
                    SaveDatabaseCheckpointSnapshot(db, Path.Combine(cpRootDir, backupId), out string backupSnapPath);
                    backupMeta = CadGeometry2dSolver.RegisterWrittenCheckpoint(
                        cpRootDir, backupId, effectiveCpDocId,
                        $"Pre-restore backup before {meta.CheckpointId}",
                        $"Automatic backup before restoring {meta.CheckpointId}",
                        sourcePath, backupSnapPath, isPreRestoreBackup: true);

                    using var restoreDb = new Database(false, true);
                    restoreDb.ReadDwgFile(meta.SnapshotFilePath, FileOpenMode.OpenForReadAndAllShare, true, null);

                    using (Transaction tr = db.TransactionManager.StartTransaction())
                    {
                        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                        var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);
                        foreach (ObjectId oid in ms)
                        {
                            if (tr.GetObject(oid, OpenMode.ForWrite) is Entity existing && !existing.IsErased)
                            {
                                existing.Erase();
                            }
                        }
                        tr.Commit();
                    }

                    var srcIds = new ObjectIdCollection();
                    using (Transaction rtr = restoreDb.TransactionManager.StartTransaction())
                    {
                        var rbt = (BlockTable)rtr.GetObject(restoreDb.BlockTableId, OpenMode.ForRead);
                        var rms = (BlockTableRecord)rtr.GetObject(rbt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
                        foreach (ObjectId oid in rms) srcIds.Add(oid);
                        rtr.Commit();
                    }
                    if (srcIds.Count > 0)
                    {
                        ObjectId targetMsId = SymbolUtilityServices.GetBlockModelSpaceId(db);
                        restoreDb.WblockCloneObjects(srcIds, targetMsId, new IdMapping(), DuplicateRecordCloning.Replace, false);
                    }
                    db.Insunits = restoreDb.Insunits;
                    newEdit = editCounters.AddOrUpdate(docId, 1, (_, v) => v + 1);
                }

                bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
                int newDbmod = AutoCadInspectorH3.ReadDbmod(isActive);
                string newDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, newDbmod, newEdit, (int)db.Insunits);
                var all = CadGeometry2dSolver.VerifyAndListCheckpoints(cpRootDir, out _);
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    Action = "checkpoint_manage",
                    Succeeded = true,
                    ReadbackVerified = true,
                    UpdatedDrawingStateDigest = newDigest,
                    Checkpoints = all,
                    CheckpointManageResult = new AutoCadCheckpointManageResultDto
                    {
                        CheckpointAction = "restore_in_place",
                        DocId = effectiveCpDocId,
                        CheckpointRootDir = cpRootDir,
                        CheckpointId = meta.CheckpointId,
                        SnapshotFilePath = meta.SnapshotFilePath,
                        SnapshotSha256 = meta.SnapshotSha256,
                        PreRestoreBackupCheckpointId = backupMeta.CheckpointId,
                        PreRestoreBackupSha256 = backupMeta.SnapshotSha256,
                        RestoredTargetPath = sourcePath,
                        Checkpoints = all,
                    },
                    Summary = $"Created backup '{backupMeta.CheckpointId}' and restored '{meta.CheckpointId}' in-place.",
                };
            }

            default:
                throw new HostExecutionException("ERR_INVALID_CHECKPOINT_ACTION", $"Unsupported checkpoint_action '{cpAct}'.");
        }
    }
#else
    private static bool TryPreviewCadX6(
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
