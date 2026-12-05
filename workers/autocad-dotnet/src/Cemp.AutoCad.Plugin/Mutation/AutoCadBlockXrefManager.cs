using System.Collections.Concurrent;
using System.Security.Cryptography;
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

namespace Cemp.AutoCad.Plugin.Mutation;

public static class AutoCadBlockXrefManager
{
    public static AutoCadBlockXrefPreviewResponse Preview(
        string instanceId,
        AutoCadBlockXrefPreviewRequest request,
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
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            var plannedBlocks = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is BlockTableRecord btr) plannedBlocks.Add(btr.Name);
            }
            var plannedXrefs = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is BlockTableRecord btr
                    && (btr.IsFromExternalReference || btr.IsFromOverlayReference))
                {
                    plannedXrefs.Add(btr.Name);
                }
            }

            foreach (var op in request.Operations)
            {
                switch (op.Op)
                {
                    case "block_define":
                        if (plannedBlocks.Contains(op.BlockName!) && op.OverwriteExisting != true)
                            throw new HostExecutionException("BLOCK_ALREADY_EXISTS", $"Block '{op.BlockName}' already exists and overwrite_existing != true.");
                        plannedBlocks.Add(op.BlockName!);
                        details.Add($"Define block '{op.BlockName}'");
                        break;
                    case "block_rename_or_replace":
                        if (!plannedBlocks.Contains(op.OldBlockName!))
                            throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{op.OldBlockName}' not found.");
                        if (op.SubAction == "rename_definition" && plannedBlocks.Contains(op.NewBlockName!))
                            throw new HostExecutionException("BLOCK_ALREADY_EXISTS", $"Target block '{op.NewBlockName}' already exists.");
                        if (op.SubAction == "replace_references" && !plannedBlocks.Contains(op.NewBlockName!))
                            throw new HostExecutionException("BLOCK_NOT_FOUND", $"Replacement block '{op.NewBlockName}' not found.");
                        if (op.SubAction == "rename_definition")
                        {
                            plannedBlocks.Remove(op.OldBlockName!);
                            plannedBlocks.Add(op.NewBlockName!);
                        }
                        else if (op.PurgeOldBlockIfUnreferenced == true)
                        {
                            plannedBlocks.Remove(op.OldBlockName!);
                        }
                        details.Add($"{op.SubAction} '{op.OldBlockName}' -> '{op.NewBlockName}'");
                        break;
                    case "block_attribute_edit_or_sync":
                        if (op.AttsyncBlockNames is not null)
                        {
                            foreach (string bn in op.AttsyncBlockNames)
                            {
                                if (!plannedBlocks.Contains(bn)) throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{bn}' not found for ATTSYNC.");
                            }
                        }
                        details.Add("Edit/sync block attributes");
                        break;
                    case "set_dynamic_block_property":
                        foreach (var dpu in op.DynamicPropertyUpdates!)
                        {
                            ObjectId oid = ResolveHandle(db, dpu.Handle);
                            if (tr.GetObject(oid, OpenMode.ForRead) is not BlockReference br)
                                throw new HostExecutionException("ENTITY_TYPE_MISMATCH", $"Entity '{dpu.Handle}' is not a BlockReference.");
                            if (!br.IsDynamicBlock)
                                throw new HostExecutionException("ERR_NOT_DYNAMIC_BLOCK", $"Block insert '{dpu.Handle}' is not a dynamic block.");
                            DynamicBlockReferenceProperty? matched = null;
                            foreach (DynamicBlockReferenceProperty prop in br.DynamicBlockReferencePropertyCollection)
                            {
                                if (string.Equals(prop.PropertyName, dpu.PropertyName, StringComparison.OrdinalIgnoreCase))
                                {
                                    matched = prop;
                                    break;
                                }
                            }
                            if (matched is null)
                                throw new HostExecutionException("ERR_DYNAMIC_PROPERTY_NOT_FOUND", $"Dynamic property '{dpu.PropertyName}' not found on handle '{dpu.Handle}'.");
                            var allowed = matched.GetAllowedValues();
                            _ = DynamicBlockPropertyHelper.ValidateAndCoerce(
                                br.IsDynamicBlock,
                                dpu.PropertyName,
                                matched.Value,
                                matched.UnitsType.ToString(),
                                matched.ReadOnly,
                                allowed,
                                dpu.Value,
                                dpu.ExpectedUnitType);
                        }
                        details.Add($"Set {op.DynamicPropertyUpdates.Count} dynamic block property update(s)");
                        break;
                    case "wblock_export":
                        if (!string.IsNullOrWhiteSpace(op.BlockName) && !plannedBlocks.Contains(op.BlockName!))
                            throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{op.BlockName}' not found for WBLOCK.");
                        if (File.Exists(Path.GetFullPath(op.TargetFilePath!)) && op.Overwrite != true)
                            throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"WBLOCK target '{op.TargetFilePath}' already exists.");
                        details.Add($"WBLOCK export to '{op.TargetFilePath}'");
                        break;
                    case "xref_attach_or_detach":
                        if (op.SubAction is "attach" or "overlay")
                        {
                            string xp = Path.GetFullPath(op.XrefFilePath!);
                            if (!File.Exists(xp))
                                throw new HostExecutionException("FILE_NOT_FOUND", $"XREF file '{xp}' does not exist.");
                            if (plannedBlocks.Contains(op.XrefName!))
                                throw new HostExecutionException("XREF_ALREADY_EXISTS", $"Block/XREF '{op.XrefName}' already exists in drawing.");
                            using var xdb = new Database(false, true);
                            xdb.ReadDwgFile(xp, FileOpenMode.OpenForReadAndAllShare, true, null);
                            if ((int)db.Insunits == 0 || (int)xdb.Insunits == 0)
                            {
                                details.Add($"WARNING: Unitless INSUNITS detected (host={(int)db.Insunits}, xref={(int)xdb.Insunits})");
                            }
                            plannedBlocks.Add(op.XrefName!);
                            plannedXrefs.Add(op.XrefName!);
                        }
                        else if (!plannedXrefs.Contains(op.XrefName!) && !plannedBlocks.Contains(op.XrefName!))
                        {
                            throw new HostExecutionException("XREF_NOT_FOUND", $"XREF '{op.XrefName}' not found.");
                        }
                        else
                        {
                            plannedBlocks.Remove(op.XrefName!);
                            plannedXrefs.Remove(op.XrefName!);
                        }
                        details.Add($"XREF {op.SubAction} '{op.XrefName}'");
                        break;
                    case "xref_reload_unload_repath":
                        foreach (string xn in op.XrefNames!)
                        {
                            if (!plannedXrefs.Contains(xn))
                                throw new HostExecutionException("XREF_NOT_FOUND", $"XREF '{xn}' not found.");
                        }
                        if (op.SubAction is "bind_as_block" or "bind_insert_mode")
                        {
                            foreach (string xn in op.XrefNames!) plannedXrefs.Remove(xn);
                        }
                        if (op.NewPaths is not null)
                        {
                            foreach (var kv in op.NewPaths)
                            {
                                if (!File.Exists(Path.GetFullPath(kv.Value)))
                                    throw new HostExecutionException("FILE_NOT_FOUND", $"New XREF path '{kv.Value}' for '{kv.Key}' not found.");
                            }
                        }
                        details.Add($"XREF {op.SubAction} [{string.Join(", ", op.XrefNames)}]");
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

        return new AutoCadBlockXrefPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Planned {request.Operations.Count} block/XREF op(s): {string.Join("; ", details)}",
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
        return new AutoCadBlockXrefPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Simulated {request.Operations.Count} block/XREF op(s)",
            PreviewDetails = request.Operations.Select(o => o.Op).ToList()
        };
#endif
    }

    public static AutoCadBlockXrefApplyResponse Apply(
        string instanceId,
        AutoCadBlockXrefApplyRequest request,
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
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", "Drawing state digest changed since block/XREF preview.");
        }
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, ops = request.Operations });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
            request.ProjectId, request.ProjectRevision, planSha, digestBefore);

        var definedBlocks = new List<string>();
        var createdInserts = new List<string>();
        var modifiedInserts = new List<string>();
        var exportedPaths = new List<string>();
        var exportedShas = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var results = new List<string>();
        int syncedCount = 0;
        int updatedTags = 0;

        using (DocumentLock _ = targetDoc.LockDocument())
        {
            foreach (var op in request.Operations)
            {
                switch (op.Op)
                {
                    case "block_define":
                        ExecBlockDefine(db, op, definedBlocks, createdInserts, results);
                        break;
                    case "block_rename_or_replace":
                        ExecBlockRenameOrReplace(db, op, modifiedInserts, results);
                        break;
                    case "block_attribute_edit_or_sync":
                        ExecBlockAttributeEditOrSync(db, op, modifiedInserts, ref syncedCount, ref updatedTags, results);
                        break;
                    case "set_dynamic_block_property":
                        ExecSetDynamicBlockProperty(db, op, modifiedInserts, ref updatedTags, results);
                        break;
                    case "wblock_export":
                        ExecWblockExport(db, op, exportedPaths, exportedShas, results);
                        break;
                    case "xref_attach_or_detach":
                        ExecXrefAttachOrDetach(db, op, createdInserts, results);
                        break;
                    case "xref_reload_unload_repath":
                        ExecXrefReloadUnloadRepath(db, op, results);
                        break;
                }
            }
        }

        // Fresh read-only readback verification
        List<AutoCadXrefInfoDto> xrefs = AutoCadInspectorH3.InspectXrefsInternal(db);
        VerifyBlockXrefPostconditions(db, request.Operations, exportedPaths, xrefs);

        int dbmodAfter = AutoCadInspectorH3.ReadDbmod(isActive);
        long editAfter = editCounters.AddOrUpdate(docId, 1L, (_, prev) => prev + 1L);
        string updatedDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmodAfter, editAfter, (int)db.Insunits);

        return new AutoCadBlockXrefApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            TransactionState = "committed",
            ReadbackVerified = true,
            DefinedBlocks = definedBlocks,
            CreatedInsertHandles = createdInserts,
            ModifiedInsertHandles = modifiedInserts,
            SyncedInsertCount = syncedCount,
            UpdatedTagCount = updatedTags,
            ExportedPaths = exportedPaths,
            ExportedSha256s = exportedShas,
            Xrefs = xrefs,
            Results = results,
            UpdatedDrawingStateDigest = updatedDigest
        };
#else
        return new AutoCadBlockXrefApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = request.DocumentId,
            TransactionState = "committed",
            ReadbackVerified = true,
            UpdatedDrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(request.DocumentId, 1, 1, 4),
            Results = request.Operations.Select(o => $"simulated {o.Op}").ToList()
        };
#endif
    }

#if AUTOCAD_SDK_AVAILABLE
    private static Point3d ToPoint3d(double[]? arr, Point3d fallback = default) =>
        arr is null ? fallback : new Point3d(arr[0], arr[1], arr.Length > 2 ? arr[2] : 0.0);

    private static ObjectId ResolveHandle(Database db, string handleStr)
    {
        if (!long.TryParse(handleStr, System.Globalization.NumberStyles.HexNumber, null, out long hv))
            throw new HostExecutionException("ERR_INVALID_HANDLE", $"Invalid hex handle '{handleStr}'.");
        if (!db.TryGetObjectId(new Handle(hv), out ObjectId oid) || oid.IsNull || oid.IsErased)
            throw new HostExecutionException("ENTITY_NOT_FOUND", $"Entity handle '{handleStr}' not found.");
        return oid;
    }

    private static void ExecBlockDefine(
        Database db,
        AutoCadBlockXrefOpDto op,
        List<string> definedBlocks,
        List<string> createdInserts,
        List<string> results)
    {
        Point3d basePt = ToPoint3d(op.BasePoint);
        using Transaction tr = db.TransactionManager.StartTransaction();
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForWrite);
        BlockTableRecord btr;
        if (bt.Has(op.BlockName!))
        {
            if (op.OverwriteExisting != true)
                throw new HostExecutionException("BLOCK_ALREADY_EXISTS", $"Block '{op.BlockName}' already exists.");
            btr = (BlockTableRecord)tr.GetObject(bt[op.BlockName!], OpenMode.ForWrite);
            foreach (ObjectId eid in btr)
            {
                if (!eid.IsNull && !eid.IsErased) tr.GetObject(eid, OpenMode.ForWrite).Erase();
            }
        }
        else
        {
            btr = new BlockTableRecord { Name = op.BlockName!, Origin = Point3d.Origin };
            bt.Add(btr);
            tr.AddNewlyCreatedDBObject(btr, true);
        }

        if (op.SourceHandles is { Count: > 0 })
        {
            Matrix3d shiftToOrigin = Matrix3d.Displacement(Point3d.Origin - basePt);
            string disposition = op.SourceEntityDisposition ?? "retain";
            foreach (string h in op.SourceHandles)
            {
                var src = (Entity)tr.GetObject(ResolveHandle(db, h), disposition == "retain" ? OpenMode.ForRead : OpenMode.ForWrite);
                if (src.Clone() is Entity clone)
                {
                    clone.TransformBy(shiftToOrigin);
                    btr.AppendEntity(clone);
                    tr.AddNewlyCreatedDBObject(clone, true);
                }
                if (disposition is "erase" or "convert_to_insert")
                {
                    src.Erase();
                }
            }
            if (disposition == "convert_to_insert")
            {
                var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);
                var bref = new BlockReference(basePt, btr.ObjectId);
                ms.AppendEntity(bref);
                tr.AddNewlyCreatedDBObject(bref, true);
                createdInserts.Add(bref.Handle.ToString());
            }
        }

        if (op.InlineEntities is { Count: > 0 })
        {
            foreach (var ie in op.InlineEntities)
            {
                AppendInlineEntityToBlock(tr, btr, ie);
            }
        }

        if (op.AttributeDefinitions is { Count: > 0 })
        {
            foreach (var spec in op.AttributeDefinitions)
            {
                var ad = new AttributeDefinition(
                    ToPoint3d(spec.Position),
                    spec.DefaultValue,
                    spec.Tag,
                    spec.Prompt,
                    db.Textstyle)
                {
                    Height = spec.Height,
                    Constant = spec.IsConstant ?? false,
                    Preset = spec.IsPreset ?? false,
                    Layer = string.IsNullOrWhiteSpace(spec.Layer) ? "0" : spec.Layer!
                };
                btr.AppendEntity(ad);
                tr.AddNewlyCreatedDBObject(ad, true);
            }
        }
        tr.Commit();
        definedBlocks.Add(op.BlockName!);
        results.Add($"Defined block '{op.BlockName}'");
    }

    private static void AppendInlineEntityToBlock(Transaction tr, BlockTableRecord btr, AutoCadEditOpDto op)
    {
        string layer = string.IsNullOrWhiteSpace(op.Layer) ? "0" : op.Layer!;
        Entity ent = op.Op switch
        {
            "create_line" => new Line(ToPoint3d(op.Start), ToPoint3d(op.End)),
            "create_circle" => new Circle(ToPoint3d(op.Center), Vector3d.ZAxis, op.Radius!.Value),
            "create_arc" => new Arc(ToPoint3d(op.Center), Vector3d.ZAxis, op.Radius!.Value, op.StartAngleRad!.Value, op.EndAngleRad!.Value),
            "create_lwpolyline" => CreatePolylineEntity(op),
            "create_text" => new DBText { Position = ToPoint3d(op.Center ?? op.Start ?? op.InsertionPoint), TextString = op.TextValue ?? string.Empty, Height = op.TextHeight ?? 2.5, Rotation = op.RotationDeg.GetValueOrDefault(0.0) * (Math.PI / 180.0) },
            "create_mtext" => new MText { Location = ToPoint3d(op.Center ?? op.Start ?? op.InsertionPoint), Contents = op.TextValue ?? string.Empty, TextHeight = op.TextHeight ?? 2.5, Rotation = op.RotationDeg.GetValueOrDefault(0.0) * (Math.PI / 180.0) },
            "create_point_or_divide" => new DBPoint(ToPoint3d(op.Points![0])),
            _ => throw new HostExecutionException("ERR_UNSUPPORTED_BLOCK_INLINE_ENTITY", $"Inline entity op '{op.Op}' not supported in block_define.")
        };
        ent.Layer = layer;
        if (op.ColorIndex.HasValue) ent.ColorIndex = op.ColorIndex.Value;
        btr.AppendEntity(ent);
        tr.AddNewlyCreatedDBObject(ent, true);
    }

    private static Polyline CreatePolylineEntity(AutoCadEditOpDto op)
    {
        var pl = new Polyline(op.Vertices!.Count) { Closed = op.IsClosed ?? false };
        for (int i = 0; i < op.Vertices.Count; i++)
        {
            var v = op.Vertices[i];
            pl.AddVertexAt(i, new Point2d(v.X, v.Y), v.Bulge ?? 0.0, 0.0, 0.0);
        }
        return pl;
    }

    private static void ExecBlockRenameOrReplace(
        Database db,
        AutoCadBlockXrefOpDto op,
        List<string> modifiedInserts,
        List<string> results)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        if (!bt.Has(op.OldBlockName!))
            throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{op.OldBlockName}' not found.");

        if (op.SubAction == "rename_definition")
        {
            if (bt.Has(op.NewBlockName!))
                throw new HostExecutionException("BLOCK_ALREADY_EXISTS", $"Block '{op.NewBlockName}' already exists.");
            var btr = (BlockTableRecord)tr.GetObject(bt[op.OldBlockName!], OpenMode.ForWrite);
            if (btr.IsLayout || btr.IsFromExternalReference)
                throw new HostExecutionException("ERR_PROTECTED_BLOCK", $"Block '{op.OldBlockName}' cannot be renamed.");
            btr.Name = op.NewBlockName!;
            results.Add($"Renamed block '{op.OldBlockName}' -> '{op.NewBlockName}'");
        }
        else
        {
            if (!bt.Has(op.NewBlockName!))
                throw new HostExecutionException("BLOCK_NOT_FOUND", $"Replacement block '{op.NewBlockName}' not found.");
            ObjectId oldId = bt[op.OldBlockName!];
            ObjectId newId = bt[op.NewBlockName!];
            var newBtr = (BlockTableRecord)tr.GetObject(newId, OpenMode.ForRead);
            HashSet<string>? targetHandles = op.TargetInsertHandles?.ToHashSet(StringComparer.OrdinalIgnoreCase);

            int replaced = 0;
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord container || !container.IsLayout) continue;
                foreach (ObjectId eid in container)
                {
                    if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not BlockReference bref) continue;
                    if (bref.BlockTableRecord != oldId) continue;
                    if (targetHandles is not null && !targetHandles.Contains(bref.Handle.ToString())) continue;

                    bref.UpgradeOpen();
                    var existingValues = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                    foreach (ObjectId aid in bref.AttributeCollection)
                    {
                        if (!aid.IsNull && !aid.IsErased && tr.GetObject(aid, OpenMode.ForWrite) is AttributeReference ar)
                        {
                            existingValues[ar.Tag] = ar.TextString ?? string.Empty;
                            ar.Erase();
                        }
                    }
                    bref.BlockTableRecord = newId;
                    SyncBlockRefAttributes(tr, bref, newBtr, existingValues);
                    modifiedInserts.Add(bref.Handle.ToString());
                    replaced++;
                }
            }
            if (op.PurgeOldBlockIfUnreferenced == true)
            {
                var pids = new ObjectIdCollection { oldId };
                db.Purge(pids);
                if (pids.Count > 0) tr.GetObject(oldId, OpenMode.ForWrite).Erase();
            }
            results.Add($"Replaced {replaced} BlockReference(s) from '{op.OldBlockName}' to '{op.NewBlockName}'");
        }
        tr.Commit();
    }

    private static void SyncBlockRefAttributes(
        Transaction tr,
        BlockReference bref,
        BlockTableRecord bdef,
        Dictionary<string, string> preservedValues)
    {
        foreach (ObjectId id in bdef)
        {
            if (id.IsNull || id.IsErased || tr.GetObject(id, OpenMode.ForRead) is not AttributeDefinition ad || ad.Constant) continue;
            var ar = new AttributeReference();
            ar.SetAttributeFromBlock(ad, bref.BlockTransform);
            if (preservedValues.TryGetValue(ad.Tag, out string? existingVal))
            {
                ar.TextString = existingVal;
            }
            bref.AttributeCollection.AppendAttribute(ar);
            tr.AddNewlyCreatedDBObject(ar, true);
        }
    }

    private static void ExecBlockAttributeEditOrSync(
        Database db,
        AutoCadBlockXrefOpDto op,
        List<string> modifiedInserts,
        ref int syncedCount,
        ref int updatedTags,
        List<string> results)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);

        if (op.Updates is { Count: > 0 })
        {
            foreach (var upd in op.Updates)
            {
                if (tr.GetObject(ResolveHandle(db, upd.Handle), OpenMode.ForWrite) is not BlockReference bref)
                    throw new HostExecutionException("ERR_INVALID_ENTITY_TYPE", $"Handle '{upd.Handle}' is not a BlockReference.");

                var attrByTag = new Dictionary<string, AttributeReference>(StringComparer.OrdinalIgnoreCase);
                foreach (ObjectId aid in bref.AttributeCollection)
                {
                    if (!aid.IsNull && !aid.IsErased && tr.GetObject(aid, OpenMode.ForWrite) is AttributeReference ar)
                    {
                        attrByTag[ar.Tag] = ar;
                    }
                }

                foreach (var kv in upd.Attributes)
                {
                    if (attrByTag.TryGetValue(kv.Key, out var existingAr))
                    {
                        existingAr.TextString = kv.Value;
                        updatedTags++;
                    }
                    else if (op.FailOnMissingTag ?? true)
                    {
                        throw new HostExecutionException("ATTRIBUTE_TAG_NOT_FOUND", $"Attribute tag '{kv.Key}' not found on insert '{upd.Handle}'.");
                    }
                }
                modifiedInserts.Add(bref.Handle.ToString());
            }
        }

        if (op.AttsyncBlockNames is { Count: > 0 })
        {
            foreach (string bname in op.AttsyncBlockNames)
            {
                if (!bt.Has(bname)) throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{bname}' not found for ATTSYNC.");
                ObjectId defId = bt[bname];
                var bdef = (BlockTableRecord)tr.GetObject(defId, OpenMode.ForRead);

                foreach (ObjectId bid in bt)
                {
                    if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord container || !container.IsLayout) continue;
                    foreach (ObjectId eid in container)
                    {
                        if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not BlockReference bref) continue;
                        if (bref.BlockTableRecord != defId) continue;
                        bref.UpgradeOpen();
                        var prev = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                        foreach (ObjectId aid in bref.AttributeCollection)
                        {
                            if (!aid.IsNull && !aid.IsErased && tr.GetObject(aid, OpenMode.ForWrite) is AttributeReference ar)
                            {
                                prev[ar.Tag] = ar.TextString ?? string.Empty;
                                ar.Erase();
                            }
                        }
                        SyncBlockRefAttributes(tr, bref, bdef, prev);
                        if (!modifiedInserts.Contains(bref.Handle.ToString(), StringComparer.OrdinalIgnoreCase))
                        {
                            modifiedInserts.Add(bref.Handle.ToString());
                        }
                        syncedCount++;
                    }
                }
            }
        }
        tr.Commit();
        results.Add($"Updated {updatedTags} attribute tag(s) and synchronized {syncedCount} insert(s)");
    }

    private static void ExecWblockExport(
        Database db,
        AutoCadBlockXrefOpDto op,
        List<string> exportedPaths,
        Dictionary<string, string> exportedShas,
        List<string> results)
    {
        string destPath = Path.GetFullPath(op.TargetFilePath!);
        if (File.Exists(destPath) && op.Overwrite != true)
            throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"WBLOCK target '{destPath}' already exists.");
        string? dir = Path.GetDirectoryName(destPath);
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);

        Database outDb;
        if (!string.IsNullOrWhiteSpace(op.BlockName))
        {
            ObjectId blockId;
            using (Transaction tr = db.TransactionManager.StartTransaction())
            {
                var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                if (!bt.Has(op.BlockName!)) throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{op.BlockName}' not found.");
                blockId = bt[op.BlockName!];
                tr.Commit();
            }
            outDb = db.Wblock(blockId);
        }
        else
        {
            var ids = new ObjectIdCollection();
            foreach (string h in op.SourceHandles!) ids.Add(ResolveHandle(db, h));
            outDb = db.Wblock(ids, ToPoint3d(op.BasePoint));
        }

        using (outDb)
        {
            if (destPath.EndsWith(".dxf", StringComparison.OrdinalIgnoreCase))
                outDb.DxfOut(destPath, 16, DwgVersion.Current);
            else
                outDb.SaveAs(destPath, true, DwgVersion.Current, outDb.SecurityParameters);
        }

        byte[] bytes = File.ReadAllBytes(destPath);
        if (bytes.Length == 0)
            throw new HostExecutionException("OUTPUT_EMPTY", $"WBLOCK output '{destPath}' is empty.");
        string sha = Convert.ToHexStringLower(SHA256.HashData(bytes));
        exportedPaths.Add(destPath);
        exportedShas[destPath] = sha;
        results.Add($"Exported WBLOCK to '{destPath}' ({bytes.Length} bytes, sha256={sha[..12]}...)");
    }

    private static void ExecXrefAttachOrDetach(
        Database db,
        AutoCadBlockXrefOpDto op,
        List<string> createdInserts,
        List<string> results)
    {
        if (op.SubAction is "attach" or "overlay")
        {
            string xp = Path.GetFullPath(op.XrefFilePath!);
            string pathToStore = xp;
            if ((op.StoreRelativePath ?? true) && !string.IsNullOrWhiteSpace(db.Filename))
            {
                try
                {
                    string? hostDir = Path.GetDirectoryName(Path.GetFullPath(db.Filename));
                    if (!string.IsNullOrEmpty(hostDir)) pathToStore = Path.GetRelativePath(hostDir, xp);
                }
                catch { pathToStore = xp; }
            }

            ObjectId xrefId = op.SubAction == "overlay"
                ? db.OverlayXref(pathToStore, op.XrefName!)
                : db.AttachXref(pathToStore, op.XrefName!);

            using Transaction tr = db.TransactionManager.StartTransaction();
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);
            Point3d insPt = ToPoint3d(op.InsertionPoint);
            var bref = new BlockReference(insPt, xrefId)
            {
                Layer = string.IsNullOrWhiteSpace(op.Layer) ? "0" : op.Layer!,
                Rotation = op.RotationDeg.GetValueOrDefault(0.0) * (Math.PI / 180.0),
                ScaleFactors = op.Scale is not null
                    ? new Scale3d(op.Scale[0], op.Scale[1], op.Scale.Length > 2 ? op.Scale[2] : 1.0)
                    : new Scale3d(1.0)
            };
            ms.AppendEntity(bref);
            tr.AddNewlyCreatedDBObject(bref, true);
            createdInserts.Add(bref.Handle.ToString());
            tr.Commit();
            results.Add($"{op.SubAction} XREF '{op.XrefName}' -> handle {bref.Handle}");
        }
        else if (op.SubAction == "detach")
        {
            ObjectId xrefId;
            using (Transaction tr = db.TransactionManager.StartTransaction())
            {
                var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                if (!bt.Has(op.XrefName!)) throw new HostExecutionException("XREF_NOT_FOUND", $"XREF '{op.XrefName}' not found.");
                xrefId = bt[op.XrefName!];
                tr.Commit();
            }
            db.DetachXref(xrefId);
            results.Add($"Detached XREF '{op.XrefName}'");
        }
    }

    private static void ExecXrefReloadUnloadRepath(Database db, AutoCadBlockXrefOpDto op, List<string> results)
    {
        var ids = new ObjectIdCollection();
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            foreach (string xn in op.XrefNames!)
            {
                if (!bt.Has(xn)) throw new HostExecutionException("XREF_NOT_FOUND", $"XREF '{xn}' not found.");
                ObjectId bid = bt[xn];
                var btr = (BlockTableRecord)tr.GetObject(bid, op.SubAction == "repath_and_reload" ? OpenMode.ForWrite : OpenMode.ForRead);
                if (!btr.IsFromExternalReference && !btr.IsFromOverlayReference)
                    throw new HostExecutionException("NOT_AN_XREF", $"Block '{xn}' is not an external reference.");
                if (op.SubAction == "repath_and_reload" && op.NewPaths is not null && op.NewPaths.TryGetValue(xn, out string? np))
                {
                    btr.PathName = Path.GetFullPath(np);
                }
                ids.Add(bid);
            }
            tr.Commit();
        }

        switch (op.SubAction)
        {
            case "reload":
            case "repath_and_reload":
                db.ReloadXrefs(ids);
                break;
            case "unload":
                db.UnloadXrefs(ids);
                break;
            case "bind_as_block":
                db.BindXrefs(ids, false);
                break;
            case "bind_insert_mode":
                db.BindXrefs(ids, true);
                break;
        }
        results.Add($"Executed XREF {op.SubAction} on {ids.Count} XREF(s)");
    }

    private static void ExecSetDynamicBlockProperty(
        Database db,
        AutoCadBlockXrefOpDto op,
        List<string> modifiedInserts,
        ref int updatedProps,
        List<string> results)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        foreach (var dpu in op.DynamicPropertyUpdates!)
        {
            ObjectId oid = ResolveHandle(db, dpu.Handle);
            if (tr.GetObject(oid, OpenMode.ForWrite) is not BlockReference br)
                throw new HostExecutionException("ENTITY_TYPE_MISMATCH", $"Entity '{dpu.Handle}' is not a BlockReference.");
            DynamicBlockReferenceProperty? matched = null;
            foreach (DynamicBlockReferenceProperty prop in br.DynamicBlockReferencePropertyCollection)
            {
                if (string.Equals(prop.PropertyName, dpu.PropertyName, StringComparison.OrdinalIgnoreCase))
                {
                    matched = prop;
                    break;
                }
            }
            if (matched is null)
                throw new HostExecutionException("ERR_DYNAMIC_PROPERTY_NOT_FOUND", $"Dynamic property '{dpu.PropertyName}' not found on handle '{dpu.Handle}'.");
            object coerced = DynamicBlockPropertyHelper.ValidateAndCoerce(
                br.IsDynamicBlock,
                dpu.PropertyName,
                matched.Value,
                matched.UnitsType.ToString(),
                matched.ReadOnly,
                matched.GetAllowedValues(),
                dpu.Value,
                dpu.ExpectedUnitType);
            matched.Value = coerced;
            updatedProps++;
            if (!modifiedInserts.Contains(dpu.Handle, StringComparer.OrdinalIgnoreCase))
            {
                modifiedInserts.Add(dpu.Handle);
            }
        }
        tr.Commit();
        results.Add($"Updated {op.DynamicPropertyUpdates!.Count} dynamic block property(ies)");
    }

    private static void VerifyBlockXrefPostconditions(
        Database db,
        List<AutoCadBlockXrefOpDto> ops,
        List<string> exportedPaths,
        List<AutoCadXrefInfoDto> xrefs)
    {
        var finalExpectedBlocks = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
        var finalExpectedXrefResolved = new Dictionary<string, bool?>(StringComparer.OrdinalIgnoreCase);
        var expectedDynamicProps = new Dictionary<string, DynamicBlockPropertyUpdateDto>(StringComparer.OrdinalIgnoreCase);

        foreach (var op in ops)
        {
            switch (op.Op)
            {
                case "block_define":
                    finalExpectedBlocks[op.BlockName!] = true;
                    break;
                case "block_rename_or_replace":
                    if (op.SubAction == "rename_definition")
                    {
                        finalExpectedBlocks[op.OldBlockName!] = false;
                        finalExpectedBlocks[op.NewBlockName!] = true;
                    }
                    break;
                case "set_dynamic_block_property":
                    foreach (var dpu in op.DynamicPropertyUpdates!)
                    {
                        expectedDynamicProps[$"{dpu.Handle}::{dpu.PropertyName}"] = dpu;
                    }
                    break;
                case "xref_attach_or_detach":
                    if (op.SubAction is "attach" or "overlay")
                    {
                        finalExpectedBlocks[op.XrefName!] = true;
                        finalExpectedXrefResolved[op.XrefName!] = true;
                    }
                    else if (op.SubAction == "detach")
                    {
                        finalExpectedBlocks[op.XrefName!] = false;
                        finalExpectedXrefResolved[op.XrefName!] = null;
                    }
                    break;
                case "xref_reload_unload_repath":
                    foreach (string xn in op.XrefNames!)
                    {
                        if (op.SubAction is "reload" or "repath_and_reload")
                            finalExpectedXrefResolved[xn] = true;
                        else if (op.SubAction == "unload")
                            finalExpectedXrefResolved[xn] = false;
                        else if (op.SubAction is "bind_as_block" or "bind_insert_mode")
                        {
                            finalExpectedBlocks[xn] = true;
                            finalExpectedXrefResolved[xn] = null;
                        }
                    }
                    break;
            }
        }

        using Transaction tr = db.TransactionManager.StartTransaction();
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        foreach (var kv in finalExpectedBlocks)
        {
            if (kv.Value && !bt.Has(kv.Key))
                throw new HostExecutionException("READBACK_MISMATCH", $"Expected block '{kv.Key}' missing on readback.");
            if (!kv.Value && bt.Has(kv.Key))
                throw new HostExecutionException("READBACK_MISMATCH", $"Old/detached block '{kv.Key}' still present on readback.");
        }
        foreach (var kv in finalExpectedXrefResolved)
        {
            if (kv.Value is true && !xrefs.Any(x => string.Equals(x.Name, kv.Key, StringComparison.OrdinalIgnoreCase) && x.IsResolved))
                throw new HostExecutionException("READBACK_MISMATCH", $"Attached/reloaded XREF '{kv.Key}' not resolved on readback.");
            if (kv.Value is false && xrefs.Any(x => string.Equals(x.Name, kv.Key, StringComparison.OrdinalIgnoreCase) && x.IsResolved))
                throw new HostExecutionException("READBACK_MISMATCH", $"Unloaded XREF '{kv.Key}' still resolved on readback.");
            if (kv.Value is null && xrefs.Any(x => string.Equals(x.Name, kv.Key, StringComparison.OrdinalIgnoreCase)))
                throw new HostExecutionException("READBACK_MISMATCH", $"Detached/bound XREF '{kv.Key}' still present as external XREF on readback.");
        }
        foreach (var kv in expectedDynamicProps)
        {
            ObjectId oid = ResolveHandle(db, kv.Value.Handle);
            if (tr.GetObject(oid, OpenMode.ForRead) is not BlockReference br)
                throw new HostExecutionException("READBACK_MISMATCH", $"Dynamic block handle '{kv.Value.Handle}' missing on readback.");
            DynamicBlockReferenceProperty? matched = null;
            foreach (DynamicBlockReferenceProperty prop in br.DynamicBlockReferencePropertyCollection)
            {
                if (string.Equals(prop.PropertyName, kv.Value.PropertyName, StringComparison.OrdinalIgnoreCase))
                {
                    matched = prop;
                    break;
                }
            }
            if (matched is null || !DynamicBlockPropertyHelper.ValuesMatch(matched.Value, kv.Value.Value))
                throw new HostExecutionException("READBACK_MISMATCH", $"Dynamic property '{kv.Value.PropertyName}' on '{kv.Value.Handle}' readback mismatch (actual='{matched?.Value}').");
        }
        tr.Commit();

        foreach (string p in exportedPaths)
        {
            using var checkDb = new Database(false, true);
            if (p.EndsWith(".dxf", StringComparison.OrdinalIgnoreCase))
                checkDb.DxfIn(p, null);
            else
                checkDb.ReadDwgFile(p, FileOpenMode.OpenForReadAndAllShare, true, null);
        }
    }
#endif
}
