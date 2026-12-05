using System.Collections.Concurrent;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.Colors;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.Mutation;

public static partial class AutoCadMutatorH3
{
    public static AutoCadEditPreviewResponse PreviewEdit(
        string instanceId,
        AutoCadEditPreviewRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey)
    {
        int chunkSize = request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: true);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);

        if (targetDoc.IsReadOnly)
        {
            throw new HostExecutionException("DOCUMENT_READ_ONLY", $"Document '{docId}' is read-only.");
        }

        int dbmod = AutoCadInspectorH3.ReadDbmod(isActive: true);
        long editCounter = editCounters.GetOrAdd(docId, 0L);

        // Validate referenced handles, block names, layer names, and linetypes before issuing preview token
        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            LayerTable lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
            LinetypeTable ltt = (LinetypeTable)tr.GetObject(db.LinetypeTableId, OpenMode.ForRead);
            foreach (var op in request.Operations)
            {
                if (op.Op == "insert_block")
                {
                    if (string.IsNullOrWhiteSpace(op.BlockName)
                        || (!bt.Has(op.BlockName) && !IsStandardCivil2dBlockName(op.BlockName)))
                    {
                        throw new HostExecutionException("BLOCK_NOT_FOUND", $"Block '{op.BlockName}' does not exist in drawing.");
                    }
                }
                if (op.Op == "set_layer_properties")
                {
                    if (string.IsNullOrWhiteSpace(op.Name) || !lt.Has(op.Name))
                    {
                        throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{op.Name}' does not exist in drawing.");
                    }
                }
                if (!string.IsNullOrWhiteSpace(op.Linetype)
                    && !ltt.Has(op.Linetype)
                    && !IsStandardAutoCadLinetypeName(op.Linetype))
                {
                    throw new HostExecutionException("LINETYPE_NOT_FOUND", $"Linetype '{op.Linetype}' does not exist in drawing.");
                }
                ValidateCadX1Preview(db, tr, bt, op);
                ValidateCadX3Preview(db, tr, bt, lt, ltt, op);
                if (op.Handles is not null)
                {
                    bool isTransform = op.Op is "move" or "copy" or "rotate" or "scale" or "mirror";
                    bool isOffset = op.Op == "offset";
                    foreach (string h in op.Handles)
                    {
                        ObjectId eid = ResolveEntityId(db, h);
                        if (tr.GetObject(eid, OpenMode.ForRead) is Entity targetEnt)
                        {
                            if (isTransform)
                            {
                                EnsureTransformableEntity(targetEnt, op.Op);
                            }
                            else if (isOffset)
                            {
                                EnsureValidOffsetTarget(targetEnt, op.OffsetDistance ?? 0.0);
                            }
                        }
                    }
                }
            }
            tr.Commit();
        }

        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, chunk_size = chunkSize, ops = request.Operations });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey,
            instanceId,
            docId,
            digest,
            request.ProjectId,
            request.ProjectRevision,
            planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));

        int chunks = (request.Operations.Count + chunkSize - 1) / chunkSize;
        return new AutoCadEditPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DocumentName = targetDoc.Name ?? string.Empty,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            TotalOperations = request.Operations.Count,
            ChunkSize = chunkSize,
            PlannedChunkCount = chunks,
            GloballyAtomic = chunks == 1,
            DiffSummary = $"Planned {request.Operations.Count} AutoCAD edit op(s) across {chunks} transaction chunk(s) (globally_atomic={chunks == 1})"
        };
#else
        string docId = request.DocumentId ?? "doc-simulated-1";
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, chunk_size = chunkSize, ops = request.Operations });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey, instanceId, docId, digest, request.ProjectId, request.ProjectRevision, planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));
        int chunks = (request.Operations.Count + chunkSize - 1) / chunkSize;
        return new AutoCadEditPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DocumentName = "simulated.dwg",
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            TotalOperations = request.Operations.Count,
            ChunkSize = chunkSize,
            PlannedChunkCount = chunks,
            GloballyAtomic = chunks == 1,
            DiffSummary = $"Simulated {request.Operations.Count} AutoCAD edit op(s) in {chunks} chunk(s)"
        };
#endif
    }

    public static AutoCadEditApplyResponse ApplyEdit(
        string instanceId,
        AutoCadEditApplyRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        HashSet<string> consumedNonces)
    {
        int chunkSize = request.Validate();

#if AUTOCAD_SDK_AVAILABLE
        Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: true);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);

        if (targetDoc.IsReadOnly)
        {
            throw new HostExecutionException("DOCUMENT_READ_ONLY", $"Document '{docId}' is read-only.");
        }

        int dbmodBefore = AutoCadInspectorH3.ReadDbmod(isActive: true);
        long editCounterBefore = editCounters.GetOrAdd(docId, 0L);
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmodBefore, editCounterBefore, (int)db.Insunits);

        if (!string.Equals(request.ExpectedDrawingStateDigest, currentDigest, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", "Drawing changed since preview.");
        }

        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, chunk_size = chunkSize, ops = request.Operations });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
            request.ProjectId, request.ProjectRevision, planSha, currentDigest);

        int totalChunks = (request.Operations.Count + chunkSize - 1) / chunkSize;
        var chunkRecords = new List<AutoCadEditChunkRecordDto>(totalChunks);
        var allCreated = new List<string>();
        var allModified = new List<string>();
        var allErased = new List<string>();
        int totalCheckedPostconditions = 0;
        int totalRequiredPostconditions = 0;
        int totalMissingFields = 0;
        var allVerifiedTypes = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        using (DocumentLock docLock = targetDoc.LockDocument())
        {
            for (int cIdx = 0; cIdx < totalChunks; cIdx++)
            {
                int start = cIdx * chunkSize;
                int count = Math.Min(chunkSize, request.Operations.Count - start);
                var slice = request.Operations.GetRange(start, count);

                var cCreated = new List<string>();
                var cModified = new List<string>();
                var cErased = new List<string>();

                // Snapshot pre-mutation state in a separate read-only transaction before mutating
                SnapshotPreChunkState(db, slice, out var preEntities, out var preLayers, out var preBlocks);

                using Transaction tr = db.TransactionManager.StartTransaction();
                bool committed = false;
                try
                {
                    if (request.FailOnChunkIndex == cIdx)
                    {
                        throw new HostExecutionException("INJECTED_CHUNK_FAILURE", $"Injected failure at chunk_index={cIdx}");
                    }

                    ExecuteChunkOps(db, tr, slice, cCreated, cModified, cErased);
                    tr.Commit();
                    committed = true;

                    // Build independent expected postconditions from pre-state + validated ops
                    var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                        preEntities, preLayers, slice, cCreated, cModified, cErased, preBlocks);

                    if (!string.IsNullOrWhiteSpace(request.InjectReadbackMismatchTarget) && cIdx == 0)
                    {
                        manifest.ModifiedEntities[request.InjectReadbackMismatchTarget!] = new EntityPostconditionSnapshot
                        {
                            Handle = request.InjectReadbackMismatchTarget!,
                            EntityType = "__INJECTED_MISMATCH__",
                            Layer = "__INJECTED_LAYER__"
                        };
                    }

                    // Independent readback in a brand-new read-only transaction
                    PostconditionVerificationResult verification = VerifyChunkPostconditionsReadOnly(
                        db, manifest, (int)db.Insunits);

                    allCreated.AddRange(cCreated);
                    allModified.AddRange(cModified);
                    allErased.AddRange(cErased);

                    if (!verification.Verified)
                    {
                        bool anyPriorCommitted = chunkRecords.Any(r => r.Status == "committed");
                        chunkRecords.Add(new AutoCadEditChunkRecordDto
                        {
                            ChunkIndex = cIdx,
                            OpStart = start,
                            OpEndExclusive = start + count,
                            Status = "committed_unverified",
                            CreatedHandles = cCreated,
                            ModifiedHandles = cModified,
                            ErasedHandles = cErased,
                            Error = $"Readback mismatch ({verification.Mismatches.Count} mismatch(es))"
                        });

                        return new AutoCadEditApplyResponse
                        {
                            InstanceId = instanceId,
                            DocumentId = docId,
                            TransactionState = anyPriorCommitted ? "partial_chunk_failure" : "readback_mismatch",
                            GloballyAtomic = totalChunks == 1,
                            ReconciliationRequired = true,
                            ReadbackVerified = false,
                            ReadbackMismatches = verification.Mismatches,
                            VerificationSummary = $"Committed chunk {cIdx} failed independent readback verification ({verification.Mismatches.Count} mismatch(es), missing_fields={verification.MissingFieldCount}).",
                            ChunkCount = totalChunks,
                            CreatedHandles = allCreated,
                            ModifiedHandles = allModified,
                            ErasedHandles = allErased,
                            UpdatedDrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(
                                docId, AutoCadInspectorH3.ReadDbmod(true), editCounters.GetOrAdd(docId, 0L), (int)db.Insunits),
                            Chunks = chunkRecords
                        };
                    }

                    totalCheckedPostconditions += verification.CheckedPostconditions;
                    totalRequiredPostconditions += verification.RequiredPostconditions;
                    totalMissingFields += verification.MissingFieldCount;
                    foreach (string vt in verification.VerifiedEntityTypes) allVerifiedTypes.Add(vt);

                    chunkRecords.Add(new AutoCadEditChunkRecordDto
                    {
                        ChunkIndex = cIdx,
                        OpStart = start,
                        OpEndExclusive = start + count,
                        Status = "committed",
                        CreatedHandles = cCreated,
                        ModifiedHandles = cModified,
                        ErasedHandles = cErased
                    });
                }
                catch (Exception ex)
                {
                    if (!committed)
                    {
                        tr.Abort();
                    }
                    string errMsg = ex is HostExecutionException hex
                        ? $"{hex.ErrorCode}: {hex.Message}"
                        : ex.Message;
                    chunkRecords.Add(new AutoCadEditChunkRecordDto
                    {
                        ChunkIndex = cIdx,
                        OpStart = start,
                        OpEndExclusive = start + count,
                        Status = committed ? "committed_unverified" : "rolled_back",
                        CreatedHandles = committed ? cCreated : [],
                        ModifiedHandles = committed ? cModified : [],
                        ErasedHandles = committed ? cErased : [],
                        Error = errMsg
                    });

                    if (committed)
                    {
                        allCreated.AddRange(cCreated);
                        allModified.AddRange(cModified);
                        allErased.AddRange(cErased);
                    }

                    bool anyCommitted = chunkRecords.Any(r => r.Status is "committed" or "committed_unverified");
                    return new AutoCadEditApplyResponse
                    {
                        InstanceId = instanceId,
                        DocumentId = docId,
                        TransactionState = committed
                            ? (chunkRecords.Any(r => r.Status == "committed") ? "partial_chunk_failure" : "readback_mismatch")
                            : (anyCommitted ? "partial_chunk_failure" : "rolled_back"),
                        GloballyAtomic = totalChunks == 1,
                        ReconciliationRequired = anyCommitted,
                        ReadbackVerified = false,
                        VerificationSummary = errMsg,
                        ChunkCount = totalChunks,
                        CreatedHandles = allCreated,
                        ModifiedHandles = allModified,
                        ErasedHandles = allErased,
                        UpdatedDrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(
                            docId, AutoCadInspectorH3.ReadDbmod(true), editCounters.GetOrAdd(docId, 0L), (int)db.Insunits),
                        Chunks = chunkRecords
                    };
                }
            }
        }

        string finalDigest = PreviewTokenHelper.ComputeDrawingStateDigest(
            docId, AutoCadInspectorH3.ReadDbmod(true), editCounters.GetOrAdd(docId, 0L), (int)db.Insunits);

        return new AutoCadEditApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            TransactionState = "committed",
            GloballyAtomic = totalChunks == 1,
            ReconciliationRequired = false,
            ReadbackVerified = totalCheckedPostconditions > 0 && totalMissingFields == 0,
            VerificationSummary = $"Independently verified {totalCheckedPostconditions} postcondition(s) across {totalChunks} chunk(s) (required_fields={totalRequiredPostconditions}, missing_fields={totalMissingFields}, types=[{string.Join(",", allVerifiedTypes.OrderBy(t => t, StringComparer.OrdinalIgnoreCase))}]).",
            ChunkCount = totalChunks,
            CreatedHandles = allCreated,
            ModifiedHandles = allModified,
            ErasedHandles = allErased,
            UpdatedDrawingStateDigest = finalDigest,
            Chunks = chunkRecords
        };
#else
        string docId = request.DocumentId;
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, chunk_size = chunkSize, ops = request.Operations });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
            request.ProjectId, request.ProjectRevision, planSha, digest);

        int totalChunks = (request.Operations.Count + chunkSize - 1) / chunkSize;
        var records = new List<AutoCadEditChunkRecordDto>(totalChunks);
        var created = new List<string>();
        for (int cIdx = 0; cIdx < totalChunks; cIdx++)
        {
            int start = cIdx * chunkSize;
            int count = Math.Min(chunkSize, request.Operations.Count - start);
            if (request.FailOnChunkIndex == cIdx)
            {
                records.Add(new AutoCadEditChunkRecordDto
                {
                    ChunkIndex = cIdx,
                    OpStart = start,
                    OpEndExclusive = start + count,
                    Status = "rolled_back",
                    Error = $"Injected failure at chunk_index={cIdx}"
                });
                bool anyCommitted = records.Any(r => r.Status == "committed");
                return new AutoCadEditApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    TransactionState = anyCommitted ? "partial_chunk_failure" : "rolled_back",
                    GloballyAtomic = totalChunks == 1,
                    ReconciliationRequired = anyCommitted,
                    ReadbackVerified = false,
                    ChunkCount = totalChunks,
                    CreatedHandles = created,
                    UpdatedDrawingStateDigest = digest,
                    Chunks = records
                };
            }
            var cCreated = Enumerable.Range(start, count).Select(i => $"SIM{(i + 100):X}").ToList();
            created.AddRange(cCreated);
            records.Add(new AutoCadEditChunkRecordDto
            {
                ChunkIndex = cIdx,
                OpStart = start,
                OpEndExclusive = start + count,
                Status = "committed",
                CreatedHandles = cCreated
            });
        }
        return new AutoCadEditApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            TransactionState = "committed",
            GloballyAtomic = totalChunks == 1,
            ReconciliationRequired = false,
            ReadbackVerified = true,
            ChunkCount = totalChunks,
            CreatedHandles = created,
            UpdatedDrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 1, 1, 4),
            Chunks = records
        };
#endif
    }

#if AUTOCAD_SDK_AVAILABLE
    internal static ObjectId ResolveEntityId(Database db, string handleStr)
    {
        if (!long.TryParse(handleStr, System.Globalization.NumberStyles.HexNumber, null, out long handleVal))
        {
            throw new HostExecutionException("ERR_INVALID_HANDLE", $"Invalid hex handle '{handleStr}'.");
        }
        var h = new Handle(handleVal);
        if (!db.TryGetObjectId(h, out ObjectId oid) || oid.IsNull || oid.IsErased)
        {
            throw new HostExecutionException("ENTITY_NOT_FOUND", $"Handle '{handleStr}' not found in drawing.");
        }
        return oid;
    }

    private static Point3d ToPoint3d(double[]? arr, Point3d fallback = default) =>
        arr is null ? fallback : new Point3d(arr[0], arr[1], arr.Length > 2 ? arr[2] : 0.0);

    private static void ExecuteChunkOps(
        Database db,
        Transaction tr,
        List<AutoCadEditOpDto> ops,
        List<string> created,
        List<string> modified,
        List<string> erased)
    {
        LayerTable lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);

        foreach (AutoCadEditOpDto op in ops)
        {
            string layer = string.IsNullOrWhiteSpace(op.Layer) ? "0" : op.Layer!;
            switch (op.Op)
            {
                case "create_layer":
                {
                    string lname = op.Name ?? throw new HostExecutionException("ERR_MISSING_LAYER_NAME", "create_layer requires name.");
                    LinetypeTable ltt = (LinetypeTable)tr.GetObject(db.LinetypeTableId, OpenMode.ForRead);
                    LayerTableRecord ltr;
                    if (!lt.Has(lname))
                    {
                        lt.UpgradeOpen();
                        ltr = new LayerTableRecord { Name = lname };
                        lt.Add(ltr);
                        tr.AddNewlyCreatedDBObject(ltr, true);
                    }
                    else
                    {
                        ltr = (LayerTableRecord)tr.GetObject(lt[lname], OpenMode.ForWrite);
                    }
                    ApplyLayerProperties(db, tr, ltt, ltr, op);
                    modified.Add($"LAYER:{ltr.Name}");
                    break;
                }
                case "set_layer_properties":
                {
                    string lname = op.Name ?? throw new HostExecutionException("ERR_MISSING_LAYER_NAME", "set_layer_properties requires name.");
                    if (!lt.Has(lname))
                    {
                        throw new HostExecutionException("LAYER_NOT_FOUND", $"Layer '{lname}' does not exist in drawing.");
                    }
                    LinetypeTable ltt = (LinetypeTable)tr.GetObject(db.LinetypeTableId, OpenMode.ForRead);
                    var ltr = (LayerTableRecord)tr.GetObject(lt[lname], OpenMode.ForWrite);
                    ApplyLayerProperties(db, tr, ltt, ltr, op);
                    modified.Add($"LAYER:{ltr.Name}");
                    break;
                }
                case "create_line":
                {
                    var line = new Line(ToPoint3d(op.Start), ToPoint3d(op.End)) { Layer = layer };
                    if (op.ColorIndex.HasValue) line.ColorIndex = op.ColorIndex.Value;
                    ms.AppendEntity(line);
                    tr.AddNewlyCreatedDBObject(line, true);
                    created.Add(line.Handle.ToString());
                    break;
                }
                case "create_circle":
                {
                    var c = new Circle(ToPoint3d(op.Center), Vector3d.ZAxis, op.Radius!.Value) { Layer = layer };
                    if (op.ColorIndex.HasValue) c.ColorIndex = op.ColorIndex.Value;
                    ms.AppendEntity(c);
                    tr.AddNewlyCreatedDBObject(c, true);
                    created.Add(c.Handle.ToString());
                    break;
                }
                case "create_arc":
                {
                    var a = new Arc(ToPoint3d(op.Center), Vector3d.ZAxis, op.Radius!.Value, op.StartAngleRad!.Value, op.EndAngleRad!.Value) { Layer = layer };
                    if (op.ColorIndex.HasValue) a.ColorIndex = op.ColorIndex.Value;
                    ms.AppendEntity(a);
                    tr.AddNewlyCreatedDBObject(a, true);
                    created.Add(a.Handle.ToString());
                    break;
                }
                case "create_lwpolyline":
                {
                    var pl = new Polyline(op.Vertices!.Count) { Layer = layer, Closed = op.IsClosed ?? false };
                    for (int i = 0; i < op.Vertices.Count; i++)
                    {
                        var v = op.Vertices[i];
                        pl.AddVertexAt(i, new Point2d(v.X, v.Y), v.Bulge ?? 0.0, 0.0, 0.0);
                    }
                    if (op.ColorIndex.HasValue) pl.ColorIndex = op.ColorIndex.Value;
                    ms.AppendEntity(pl);
                    tr.AddNewlyCreatedDBObject(pl, true);
                    created.Add(pl.Handle.ToString());
                    break;
                }
                case "insert_block":
                {
                    ObjectId btrId = bt.Has(op.BlockName!)
                        ? bt[op.BlockName!]
                        : AutoCreateCivil2dSymbolBlock(db, tr, bt, op.BlockName!, op.Attributes);
                    Point3d pt = ToPoint3d(op.InsertionPoint);
                    var bref = new BlockReference(pt, btrId)
                    {
                        Layer = layer,
                        Rotation = op.RotationDeg.GetValueOrDefault(0.0) * (Math.PI / 180.0),
                        ScaleFactors = op.Scale is not null
                            ? new Scale3d(op.Scale[0], op.Scale[1], op.Scale.Length > 2 ? op.Scale[2] : 1.0)
                            : new Scale3d(1.0)
                    };
                    ms.AppendEntity(bref);
                    tr.AddNewlyCreatedDBObject(bref, true);
                    if (op.Attributes is { Count: > 0 })
                    {
                        var bdef = (BlockTableRecord)tr.GetObject(btrId, OpenMode.ForRead);
                        foreach (ObjectId id in bdef)
                        {
                            if (tr.GetObject(id, OpenMode.ForRead) is AttributeDefinition ad && !ad.Constant)
                            {
                                using var ar = new AttributeReference();
                                ar.SetAttributeFromBlock(ad, bref.BlockTransform);
                                if (op.Attributes.TryGetValue(ad.Tag, out string? val)) ar.TextString = val;
                                bref.AttributeCollection.AppendAttribute(ar);
                                tr.AddNewlyCreatedDBObject(ar, true);
                            }
                        }
                    }
                    created.Add(bref.Handle.ToString());
                    break;
                }
                case "create_text":
                {
                    var t = new DBText
                    {
                        Position = ToPoint3d(op.Center ?? op.Start ?? op.InsertionPoint),
                        TextString = op.TextValue ?? string.Empty,
                        Height = op.TextHeight ?? 2.5,
                        Rotation = op.RotationDeg.GetValueOrDefault(0.0) * (Math.PI / 180.0),
                        Layer = layer
                    };
                    ms.AppendEntity(t);
                    tr.AddNewlyCreatedDBObject(t, true);
                    created.Add(t.Handle.ToString());
                    break;
                }
                case "create_mtext":
                {
                    var mt = new MText
                    {
                        Location = ToPoint3d(op.Center ?? op.Start ?? op.InsertionPoint),
                        Contents = op.TextValue ?? string.Empty,
                        TextHeight = op.TextHeight ?? 2.5,
                        Rotation = op.RotationDeg.GetValueOrDefault(0.0) * (Math.PI / 180.0),
                        Layer = layer
                    };
                    ms.AppendEntity(mt);
                    tr.AddNewlyCreatedDBObject(mt, true);
                    created.Add(mt.Handle.ToString());
                    break;
                }
                case "create_dimension":
                {
                    Point3d p1 = ToPoint3d(op.Start);
                    Point3d p2 = ToPoint3d(op.End);
                    Point3d mid = ToPoint3d(op.Center, new Point3d((p1.X + p2.X) * 0.5, (p1.Y + p2.Y) * 0.5 + 1.0, p1.Z));
                    string dimTxt = op.TextValue ?? "<>";
                    string subtype = op.DimensionSubtype?.ToLowerInvariant() ?? "linear_or_aligned";
                    Dimension dimEnt = subtype switch
                    {
                        "radial" => new RadialDimension(p1, p2, 1.0, dimTxt, db.Dimstyle),
                        "diameter" => new DiametricDimension(p1, p2, 1.0, dimTxt, db.Dimstyle),
                        "rotated" => new RotatedDimension(op.RotationDeg.GetValueOrDefault(0.0) * (Math.PI / 180.0), p1, p2, mid, dimTxt, db.Dimstyle),
                        "linear_or_aligned" or "aligned" => new AlignedDimension(p1, p2, mid, dimTxt, db.Dimstyle),
                        _ => throw new HostExecutionException("ERR_UNSUPPORTED_DIMENSION_SUBTYPE", $"Unsupported dimension_subtype '{op.DimensionSubtype}'.")
                    };
                    dimEnt.Layer = layer;
                    if (op.ColorIndex.HasValue) dimEnt.ColorIndex = op.ColorIndex.Value;
                    ms.AppendEntity(dimEnt);
                    tr.AddNewlyCreatedDBObject(dimEnt, true);
                    dimEnt.RecomputeDimensionBlock(true);
                    created.Add(dimEnt.Handle.ToString());
                    break;
                }
                case "move":
                {
                    Point3d d = ToPoint3d(op.Delta);
                    Matrix3d mat = Matrix3d.Displacement(new Vector3d(d.X, d.Y, d.Z));
                    foreach (string h in op.Handles!)
                    {
                        var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
                        EnsureTransformableEntity(ent, "move");
                        ent.TransformBy(mat);
                        if (ent is Dimension dm) dm.RecomputeDimensionBlock(true);
                        modified.Add(ent.Handle.ToString());
                    }
                    break;
                }
                case "copy":
                {
                    Point3d d = ToPoint3d(op.Delta);
                    Matrix3d mat = Matrix3d.Displacement(new Vector3d(d.X, d.Y, d.Z));
                    foreach (string h in op.Handles!)
                    {
                        var src = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForRead);
                        EnsureTransformableEntity(src, "copy");
                        if (src.Clone() is Entity clone)
                        {
                            clone.TransformBy(mat);
                            if (!string.IsNullOrWhiteSpace(op.TargetLayer)) clone.Layer = op.TargetLayer!;
                            ms.AppendEntity(clone);
                            tr.AddNewlyCreatedDBObject(clone, true);
                            if (clone is Dimension cdm) cdm.RecomputeDimensionBlock(true);
                            created.Add(clone.Handle.ToString());
                        }
                    }
                    break;
                }
                case "rotate":
                {
                    Point3d bp = ToPoint3d(op.BasePoint);
                    Matrix3d mat = Matrix3d.Rotation(op.AngleDeg!.Value * (Math.PI / 180.0), Vector3d.ZAxis, bp);
                    foreach (string h in op.Handles!)
                    {
                        var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
                        EnsureTransformableEntity(ent, "rotate");
                        ent.TransformBy(mat);
                        if (ent is Dimension dm) dm.RecomputeDimensionBlock(true);
                        modified.Add(ent.Handle.ToString());
                    }
                    break;
                }
                case "scale":
                {
                    Point3d bp = ToPoint3d(op.BasePoint);
                    Matrix3d mat = Matrix3d.Scaling(op.Factor!.Value, bp);
                    foreach (string h in op.Handles!)
                    {
                        var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
                        EnsureTransformableEntity(ent, "scale");
                        ent.TransformBy(mat);
                        if (ent is Dimension dm) dm.RecomputeDimensionBlock(true);
                        modified.Add(ent.Handle.ToString());
                    }
                    break;
                }
                case "mirror":
                {
                    Line3d axis = new(ToPoint3d(op.AxisP1), ToPoint3d(op.AxisP2));
                    Matrix3d mat = Matrix3d.Mirroring(axis);
                    foreach (string h in op.Handles!)
                    {
                        var src = (Entity)tr.GetObject(ResolveEntityId(db, h), op.EraseSource == true ? OpenMode.ForWrite : OpenMode.ForRead);
                        EnsureTransformableEntity(src, "mirror");
                        if (src.Clone() is Entity clone)
                        {
                            clone.TransformBy(mat);
                            ms.AppendEntity(clone);
                            tr.AddNewlyCreatedDBObject(clone, true);
                            if (clone is Dimension cdm) cdm.RecomputeDimensionBlock(true);
                            created.Add(clone.Handle.ToString());
                        }
                        if (op.EraseSource == true)
                        {
                            src.Erase();
                            erased.Add(src.Handle.ToString());
                        }
                    }
                    break;
                }
                case "offset":
                {
                    double offsetDist = op.OffsetDistance!.Value;
                    foreach (string h in op.Handles!)
                    {
                        var src = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForRead);
                        EnsureValidOffsetTarget(src, offsetDist);
                        var curve = (Curve)src;
                        using DBObjectCollection col = curve.GetOffsetCurves(offsetDist);
                        if (col.Count != 1 || col[0] is not Entity offEnt)
                        {
                            foreach (DBObject extra in col)
                            {
                                extra.Dispose();
                            }
                            throw new HostExecutionException(
                                "ERR_UNSUPPORTED_OFFSET_RESULT",
                                $"Offset of '{h}' produced {col.Count} curves; expected exactly 1 single continuous offset entity.");
                        }
                        if (!string.IsNullOrWhiteSpace(op.TargetLayer)) offEnt.Layer = op.TargetLayer!;
                        if (op.ColorIndex.HasValue) offEnt.ColorIndex = op.ColorIndex.Value;
                        ms.AppendEntity(offEnt);
                        tr.AddNewlyCreatedDBObject(offEnt, true);
                        created.Add(offEnt.Handle.ToString());
                    }
                    break;
                }
                case "erase":
                {
                    foreach (string h in op.Handles!)
                    {
                        var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
                        ent.Erase();
                        erased.Add(ent.Handle.ToString());
                    }
                    break;
                }
                case "set_properties":
                {
                    LinetypeTable ltt = (LinetypeTable)tr.GetObject(db.LinetypeTableId, OpenMode.ForRead);
                    foreach (string h in op.Handles!)
                    {
                        var ent = (Entity)tr.GetObject(ResolveEntityId(db, h), OpenMode.ForWrite);
                        if (!string.IsNullOrWhiteSpace(op.TargetLayer)) ent.Layer = op.TargetLayer!;
                        if (op.ColorIndex.HasValue) ent.ColorIndex = op.ColorIndex.Value;
                        if (!string.IsNullOrWhiteSpace(op.Linetype))
                        {
                            ent.LinetypeId = EnsureOrLoadLinetype(db, tr, ltt, op.Linetype!);
                        }
                        if (op.Lineweight.HasValue) ent.LineWeight = (LineWeight)op.Lineweight.Value;
                        if (op.IsOff.HasValue) ent.Visible = !op.IsOff.Value;
                        modified.Add(ent.Handle.ToString());
                    }
                    break;
                }
                default:
                    ExecuteCadX1Op(db, tr, bt, ms, op, layer, created, modified, erased);
                    break;
            }
        }
    }

    private static void ApplyLayerProperties(
        Database db,
        Transaction tr,
        LinetypeTable ltt,
        LayerTableRecord ltr,
        AutoCadEditOpDto op)
    {
        if (op.ColorIndex.HasValue)
        {
            ltr.Color = Color.FromColorIndex(ColorMethod.ByAci, op.ColorIndex.Value);
        }
        if (!string.IsNullOrWhiteSpace(op.Linetype))
        {
            ltr.LinetypeObjectId = EnsureOrLoadLinetype(db, tr, ltt, op.Linetype!);
        }
        if (op.Lineweight.HasValue)
        {
            ltr.LineWeight = (LineWeight)op.Lineweight.Value;
        }
        if (op.IsFrozen.HasValue)
        {
            if (op.IsFrozen.Value && ltr.ObjectId == db.Clayer)
            {
                throw new HostExecutionException("CANNOT_FREEZE_ACTIVE_LAYER", $"Cannot freeze active current layer '{ltr.Name}'.");
            }
            ltr.IsFrozen = op.IsFrozen.Value;
        }
        if (op.IsLocked.HasValue)
        {
            ltr.IsLocked = op.IsLocked.Value;
        }
        if (op.IsOff.HasValue)
        {
            ltr.IsOff = op.IsOff.Value;
        }
    }

    private static void SnapshotPreChunkState(
        Database db,
        List<AutoCadEditOpDto> ops,
        out Dictionary<string, EntityPostconditionSnapshot> entities,
        out Dictionary<string, LayerPostconditionSnapshot> layers,
        out Dictionary<string, List<EntityPostconditionSnapshot>>? blocks)
    {
        entities = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
        layers = new Dictionary<string, LayerPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
        blocks = null;

        using Transaction tr = db.TransactionManager.StartTransaction();
        LayerTable lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        foreach (AutoCadEditOpDto op in ops)
        {
            if (op.Handles is not null)
            {
                foreach (string h in op.Handles)
                {
                    if (!entities.ContainsKey(h))
                    {
                        ObjectId oid = ResolveEntityId(db, h);
                        if (tr.GetObject(oid, OpenMode.ForRead) is Entity ent)
                        {
                            entities[h] = ReadEntitySnapshot(tr, ent);
                        }
                    }
                }
            }
            SnapshotCadX1Auxiliary(db, tr, op, entities, ref blocks);
            SnapshotCadX3Auxiliary(db, tr, op, entities);
            if ((op.Op is "create_layer" or "set_layer_properties") && !string.IsNullOrWhiteSpace(op.Name) && lt.Has(op.Name!))
            {
                if (tr.GetObject(lt[op.Name!], OpenMode.ForRead) is LayerTableRecord ltr)
                {
                    layers[op.Name!] = ReadLayerSnapshot(tr, ltr);
                }
            }
        }
        tr.Commit();
    }

    private static PostconditionVerificationResult VerifyChunkPostconditionsReadOnly(
        Database db,
        ExpectedPostconditionManifest manifest,
        int insunitsCode)
    {
        using Transaction readTr = db.TransactionManager.StartTransaction();
        var source = new AutoCadPluginReadbackSource(db, readTr);
        var res = AutoCadPostconditionVerifier.Verify(manifest, source, insunitsCode);
        readTr.Commit();
        return res;
    }

    private sealed class AutoCadPluginReadbackSource(Database db, Transaction tr) : IAutoCadReadbackSource
    {
        private readonly LayerTable _lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);

        public EntityPostconditionSnapshot? TryGetEntity(string handle)
        {
            if (!long.TryParse(handle, System.Globalization.NumberStyles.HexNumber, null, out long hv))
                return null;
            if (!db.TryGetObjectId(new Handle(hv), out ObjectId oid) || oid.IsNull || oid.IsErased)
                return null;
            if (tr.GetObject(oid, OpenMode.ForRead, false) is not Entity ent || ent.IsErased)
                return null;
            return ReadEntitySnapshot(tr, ent);
        }

        public LayerPostconditionSnapshot? TryGetLayer(string layerName)
        {
            if (!_lt.Has(layerName)) return null;
            if (tr.GetObject(_lt[layerName], OpenMode.ForRead, false) is not LayerTableRecord ltr || ltr.IsErased)
                return null;
            return ReadLayerSnapshot(tr, ltr);
        }

        public bool IsEntityLive(string handle)
        {
            return long.TryParse(handle, System.Globalization.NumberStyles.HexNumber, null, out long hv)
                && db.TryGetObjectId(new Handle(hv), out ObjectId oid)
                && !oid.IsNull && !oid.IsErased;
        }
    }

    private static LayerPostconditionSnapshot ReadLayerSnapshot(Transaction tr, LayerTableRecord ltr)
    {
        string linetypeName = "Continuous";
        if (!ltr.LinetypeObjectId.IsNull && !ltr.LinetypeObjectId.IsErased)
        {
            if (tr.GetObject(ltr.LinetypeObjectId, OpenMode.ForRead) is LinetypeTableRecord ltRec)
            {
                linetypeName = ltRec.Name;
            }
        }
        return new LayerPostconditionSnapshot
        {
            Name = ltr.Name,
            ColorIndex = (short)ltr.Color.ColorIndex,
            Linetype = linetypeName,
            LineweightHundredthsMm = (int)ltr.LineWeight,
            IsFrozen = ltr.IsFrozen,
            IsLocked = ltr.IsLocked,
            IsOff = ltr.IsOff,
        };
    }

    private static string MapEntityTypeName(Entity ent) => ent switch
    {
        Line => "LINE",
        Circle => "CIRCLE",
        Arc => "ARC",
        Polyline => "LWPOLYLINE",
        Polyline3d => "3DPOLY",
        Table => "ACAD_TABLE",
        BlockReference => "INSERT",
        AttributeDefinition => "ATTDEF",
        DBText => "TEXT",
        MText => "MTEXT",
        Dimension => "DIMENSION",
        Hatch => "HATCH",
        Spline => "SPLINE",
        Ellipse => "ELLIPSE",
        Face => "3DFACE",
        DBPoint => "POINT",
        Ray => "RAY",
        Xline => "XLINE",
        Solid => "SOLID",
        Region => "REGION",
        Solid3d => "3DSOLID",
        Wipeout => "WIPEOUT",
        MLeader => "MLEADER",
        Leader => "LEADER",
        _ => ent.GetType().Name.ToUpperInvariant()
    };

    internal static EntityPostconditionSnapshot ReadEntitySnapshot(Transaction tr, Entity ent)
    {
        var snap = new EntityPostconditionSnapshot
        {
            Handle = ent.Handle.ToString(),
            EntityType = MapEntityTypeName(ent),
            Layer = ent.Layer,
            ColorIndex = (short)ent.ColorIndex,
            Linetype = ent.Linetype,
            LineweightHundredthsMm = (int)ent.LineWeight,
            Visible = ent.Visible,
        };
        try
        {
            Extents3d ext = ent.GeometricExtents;
            snap.BboxMin = [ext.MinPoint.X, ext.MinPoint.Y, ext.MinPoint.Z];
            snap.BboxMax = [ext.MaxPoint.X, ext.MaxPoint.Y, ext.MaxPoint.Z];
        }
        catch { }

        switch (ent)
        {
            case Line line:
                snap.Start = [line.StartPoint.X, line.StartPoint.Y, line.StartPoint.Z];
                snap.End = [line.EndPoint.X, line.EndPoint.Y, line.EndPoint.Z];
                snap.Normal = [line.Normal.X, line.Normal.Y, line.Normal.Z];
                break;
            case Circle circle:
                snap.Center = [circle.Center.X, circle.Center.Y, circle.Center.Z];
                snap.Radius = circle.Radius;
                snap.Normal = [circle.Normal.X, circle.Normal.Y, circle.Normal.Z];
                break;
            case Arc arc:
                snap.Center = [arc.Center.X, arc.Center.Y, arc.Center.Z];
                snap.Radius = arc.Radius;
                snap.StartAngleRad = arc.StartAngle;
                snap.EndAngleRad = arc.EndAngle;
                snap.Normal = [arc.Normal.X, arc.Normal.Y, arc.Normal.Z];
                break;
            case Polyline pl:
                snap.IsClosed = pl.Closed;
                snap.Elevation = pl.Elevation;
                snap.ConstantWidth = pl.ConstantWidth;
                snap.Normal = [pl.Normal.X, pl.Normal.Y, pl.Normal.Z];
                snap.Vertices = [];
                for (int i = 0; i < pl.NumberOfVertices; i++)
                {
                    Point2d p = pl.GetPoint2dAt(i);
                    snap.Vertices.Add(new PolylineVertexSnapshot { X = p.X, Y = p.Y, Bulge = pl.GetBulgeAt(i) });
                }
                break;
            case DBPoint pt:
                snap.Start = [pt.Position.X, pt.Position.Y, pt.Position.Z];
                snap.Normal = [0.0, 0.0, 1.0];
                break;
            case Ellipse el:
                snap.Center = [el.Center.X, el.Center.Y, el.Center.Z];
                snap.MajorAxis = [el.MajorAxis.X, el.MajorAxis.Y, el.MajorAxis.Z];
                snap.RadiusRatio = el.RadiusRatio;
                snap.StartAngleRad = el.StartAngle;
                snap.EndAngleRad = el.EndAngle;
                snap.Normal = [el.Normal.X, el.Normal.Y, el.Normal.Z];
                break;
            case Spline sp:
                snap.IsClosed = sp.Closed;
                snap.Normal = [0.0, 0.0, 1.0];
                snap.FitPoints = [];
                for (int i = 0; i < sp.NumFitPoints; i++) { Point3d p = sp.GetFitPointAt(i); snap.FitPoints.Add([p.X, p.Y, p.Z]); }
                snap.ControlPoints = [];
                for (int i = 0; i < sp.NumControlPoints; i++) { Point3d p = sp.GetControlPointAt(i); snap.ControlPoints.Add([p.X, p.Y, p.Z]); }
                break;
            case Ray ray:
                snap.Start = [ray.BasePoint.X, ray.BasePoint.Y, ray.BasePoint.Z];
                snap.DirectionVector = [ray.UnitDir.X, ray.UnitDir.Y, ray.UnitDir.Z];
                snap.Normal = [0.0, 0.0, 1.0];
                break;
            case Xline xl:
                snap.Start = [xl.BasePoint.X, xl.BasePoint.Y, xl.BasePoint.Z];
                snap.DirectionVector = [xl.UnitDir.X, xl.UnitDir.Y, xl.UnitDir.Z];
                snap.Normal = [0.0, 0.0, 1.0];
                break;
            case Solid sol:
            {
                snap.Normal = [sol.Normal.X, sol.Normal.Y, sol.Normal.Z];
                var c0 = sol.GetPointAt(0); var c1 = sol.GetPointAt(1); var c2r = sol.GetPointAt(2); var c3r = sol.GetPointAt(3);
                snap.Corners = c2r.DistanceTo(c3r) <= 1e-9
                    ? [[c0.X, c0.Y, c0.Z], [c1.X, c1.Y, c1.Z], [c2r.X, c2r.Y, c2r.Z]]
                    : [[c0.X, c0.Y, c0.Z], [c1.X, c1.Y, c1.Z], [c3r.X, c3r.Y, c3r.Z], [c2r.X, c2r.Y, c2r.Z]];
                break;
            }
            case Region reg:
                snap.RegionArea = reg.Area;
                snap.RegionPerimeter = reg.Perimeter;
                snap.Normal = [reg.Normal.X, reg.Normal.Y, reg.Normal.Z];
                break;
            case Table tb:
            {
                snap.Normal = [tb.Normal.X, tb.Normal.Y, tb.Normal.Z];
                snap.InsertionPoint = [tb.Position.X, tb.Position.Y, tb.Position.Z];
                snap.TableRows = tb.Rows.Count;
                snap.TableColumns = tb.Columns.Count;
                var grid = new List<List<string>>(tb.Rows.Count);
                for (int r = 0; r < tb.Rows.Count; r++)
                {
                    var row = new List<string>(tb.Columns.Count);
                    for (int c = 0; c < tb.Columns.Count; c++) row.Add(tb.Cells[r, c].TextString ?? string.Empty);
                    grid.Add(row);
                }
                snap.TableCells = grid;
                break;
            }
            case BlockReference bref:
            {
                string bname = bref.Name;
                if (!bref.BlockTableRecord.IsNull && tr.GetObject(bref.BlockTableRecord, OpenMode.ForRead) is BlockTableRecord btr)
                {
                    bname = btr.Name;
                }
                snap.BlockName = bname;
                snap.InsertionPoint = [bref.Position.X, bref.Position.Y, bref.Position.Z];
                snap.Scale = [bref.ScaleFactors.X, bref.ScaleFactors.Y, bref.ScaleFactors.Z];
                snap.RotationDeg = bref.Rotation * (180.0 / Math.PI);
                snap.Normal = [bref.Normal.X, bref.Normal.Y, bref.Normal.Z];
                var attrs = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                var attrEnts = new List<EntityPostconditionSnapshot>();
                foreach (ObjectId attId in bref.AttributeCollection)
                {
                    if (tr.GetObject(attId, OpenMode.ForRead) is AttributeReference ar)
                    {
                        attrs[ar.Tag] = ar.TextString;
                        attrEnts.Add(new EntityPostconditionSnapshot
                        {
                            Handle = ar.Tag,
                            EntityType = "TEXT",
                            TextPosition = [ar.Position.X, ar.Position.Y, ar.Position.Z],
                            TextValue = ar.TextString ?? string.Empty,
                            TextHeight = ar.Height,
                            RotationDeg = ar.Rotation * (180.0 / Math.PI),
                            Normal = [ar.Normal.X, ar.Normal.Y, ar.Normal.Z]
                        });
                    }
                }
                snap.Attributes = attrs;
                snap.AttributeEntities = attrEnts;
                break;
            }
            case AttributeDefinition attdef:
                snap.TextPosition = [attdef.Position.X, attdef.Position.Y, attdef.Position.Z];
                snap.TextValue = attdef.TextString;
                snap.TextHeight = attdef.Height;
                snap.RotationDeg = attdef.Rotation * (180.0 / Math.PI);
                snap.Normal = [attdef.Normal.X, attdef.Normal.Y, attdef.Normal.Z];
                break;
            case DBText t:
                snap.TextPosition = [t.Position.X, t.Position.Y, t.Position.Z];
                snap.TextValue = t.TextString;
                snap.TextHeight = t.Height;
                snap.TextStyleName = t.TextStyleName;
                snap.RotationDeg = t.Rotation * (180.0 / Math.PI);
                snap.Normal = [t.Normal.X, t.Normal.Y, t.Normal.Z];
                break;
            case MText mt:
                snap.TextPosition = [mt.Location.X, mt.Location.Y, mt.Location.Z];
                snap.TextValue = mt.Contents;
                snap.TextHeight = mt.TextHeight;
                snap.TextStyleName = mt.TextStyleName;
                snap.TextWidth = mt.Width;
                snap.BackgroundFillEnabled = mt.BackgroundFill;
                snap.RotationDeg = mt.Rotation * (180.0 / Math.PI);
                snap.Normal = [mt.Normal.X, mt.Normal.Y, mt.Normal.Z];
                break;
            case Dimension dim:
            {
                snap.Normal = [dim.Normal.X, dim.Normal.Y, dim.Normal.Z];
                snap.DimensionMeasurement = dim.Measurement;
                snap.DimensionStyleName = dim.DimensionStyleName;
                snap.TextPosition = [dim.TextPosition.X, dim.TextPosition.Y, dim.TextPosition.Z];
                snap.TextValue = string.IsNullOrWhiteSpace(dim.DimensionText) || dim.DimensionText.Trim() == "<>"
                    ? null
                    : dim.DimensionText;
                switch (dim)
                {
                    case AlignedDimension al:
                        snap.DimensionSubtype = "linear_or_aligned";
                        snap.DefinitionPoints =
                        [
                            [al.XLine1Point.X, al.XLine1Point.Y, al.XLine1Point.Z],
                            [al.XLine2Point.X, al.XLine2Point.Y, al.XLine2Point.Z]
                        ];
                        snap.DimensionLinePoint = [al.DimLinePoint.X, al.DimLinePoint.Y, al.DimLinePoint.Z];
                        break;
                    case RotatedDimension rot:
                        snap.DimensionSubtype = "rotated";
                        snap.DefinitionPoints =
                        [
                            [rot.XLine1Point.X, rot.XLine1Point.Y, rot.XLine1Point.Z],
                            [rot.XLine2Point.X, rot.XLine2Point.Y, rot.XLine2Point.Z]
                        ];
                        snap.DimensionLinePoint = [rot.DimLinePoint.X, rot.DimLinePoint.Y, rot.DimLinePoint.Z];
                        snap.DimensionRotationDeg = rot.Rotation * (180.0 / Math.PI);
                        break;
                    case RadialDimension rd:
                        snap.DimensionSubtype = "radial";
                        snap.DefinitionPoints =
                        [
                            [rd.Center.X, rd.Center.Y, rd.Center.Z],
                            [rd.ChordPoint.X, rd.ChordPoint.Y, rd.ChordPoint.Z]
                        ];
                        break;
                    case DiametricDimension dd:
                        snap.DimensionSubtype = "diameter";
                        snap.DefinitionPoints =
                        [
                            [dd.ChordPoint.X, dd.ChordPoint.Y, dd.ChordPoint.Z],
                            [dd.FarChordPoint.X, dd.FarChordPoint.Y, dd.FarChordPoint.Z]
                        ];
                        break;
                    case Point3AngularDimension p3:
                        snap.DimensionSubtype = "angular_3point";
                        snap.DefinitionPoints =
                        [
                            [p3.CenterPoint.X, p3.CenterPoint.Y, p3.CenterPoint.Z],
                            [p3.XLine1Point.X, p3.XLine1Point.Y, p3.XLine1Point.Z],
                            [p3.XLine2Point.X, p3.XLine2Point.Y, p3.XLine2Point.Z]
                        ];
                        break;
                    case LineAngularDimension2 la:
                        snap.DimensionSubtype = "angular_2line";
                        snap.DefinitionPoints =
                        [
                            [la.XLine1Start.X, la.XLine1Start.Y, la.XLine1Start.Z],
                            [la.XLine1End.X, la.XLine1End.Y, la.XLine1End.Z],
                            [la.XLine2Start.X, la.XLine2Start.Y, la.XLine2Start.Z],
                            [la.XLine2End.X, la.XLine2End.Y, la.XLine2End.Z]
                        ];
                        break;
                    case OrdinateDimension ord:
                        snap.DimensionSubtype = ord.UsingXAxis ? "ordinate_x" : "ordinate_y";
                        snap.DefinitionPoints =
                        [
                            [ord.Origin.X, ord.Origin.Y, ord.Origin.Z],
                            [ord.DefiningPoint.X, ord.DefiningPoint.Y, ord.DefiningPoint.Z],
                            [ord.LeaderEndPoint.X, ord.LeaderEndPoint.Y, ord.LeaderEndPoint.Z]
                        ];
                        break;
                    case ArcDimension arcDim:
                        snap.DimensionSubtype = "arc_length";
                        snap.DefinitionPoints =
                        [
                            [arcDim.CenterPoint.X, arcDim.CenterPoint.Y, arcDim.CenterPoint.Z],
                            [arcDim.XLine1Point.X, arcDim.XLine1Point.Y, arcDim.XLine1Point.Z],
                            [arcDim.XLine2Point.X, arcDim.XLine2Point.Y, arcDim.XLine2Point.Z]
                        ];
                        break;
                    default:
                        snap.DimensionSubtype = "unsupported";
                        break;
                }
                break;
            }
            case Hatch hatch:
                ReadHatchSnapshot(hatch, snap);
                break;
            case MLeader ml:
                snap.Normal = [ml.Normal.X, ml.Normal.Y, ml.Normal.Z];
                snap.LeaderLineCount = ml.LeaderLineCount;
                if (ml.ContentType == ContentType.MTextContent && ml.MText is not null)
                {
                    snap.TextValue = ml.MText.Contents;
                    snap.TextHeight = ml.MText.TextHeight;
                }
                break;
            case Leader ld:
                snap.Normal = [ld.Normal.X, ld.Normal.Y, ld.Normal.Z];
                snap.LeaderLineCount = 1;
                break;
            case Wipeout:
                snap.Normal = [0.0, 0.0, 1.0];
                break;
            case Solid3d s3d:
                try
                {
                    snap.SolidVolume = s3d.MassProperties.Volume;
                }
                catch { }
                break;
        }
        return snap;
    }

    private static void EnsureTransformableEntity(Entity ent, string opName)
    {
        if (ent is Dimension dim && dim is not (AlignedDimension or RotatedDimension or RadialDimension or DiametricDimension))
        {
            throw new HostExecutionException(
                "ERR_UNSUPPORTED_DIMENSION_SUBTYPE",
                $"Transform operation '{opName}' is blocked for unsupported dimension entity '{dim.GetType().Name}'.");
        }
    }

    private static void EnsureValidOffsetTarget(Entity src, double offsetDistance)
    {
        if (!double.IsFinite(offsetDistance) || Math.Abs(offsetDistance) <= 1e-12)
        {
            throw new HostExecutionException("ERR_INVALID_OFFSET", "offset_distance must be finite and non-zero.");
        }
        switch (src)
        {
            case Line line:
                if (line.Length <= 1e-9)
                {
                    throw new HostExecutionException("ERR_INVALID_OFFSET_GEOMETRY", "Cannot offset zero-length LINE.");
                }
                break;
            case Circle circle:
                if (!double.IsFinite(circle.Radius + offsetDistance) || circle.Radius + offsetDistance <= 1e-9)
                {
                    throw new HostExecutionException(
                        "ERR_INVALID_OFFSET_GEOMETRY",
                        $"Circle offset {offsetDistance} yields non-positive radius {circle.Radius + offsetDistance}.");
                }
                break;
            case Arc arc:
                if (!double.IsFinite(arc.Radius + offsetDistance) || arc.Radius + offsetDistance <= 1e-9)
                {
                    throw new HostExecutionException(
                        "ERR_INVALID_OFFSET_GEOMETRY",
                        $"Arc offset {offsetDistance} yields non-positive radius {arc.Radius + offsetDistance}.");
                }
                break;
            case Polyline pl:
                if (pl.NumberOfVertices < 2 || (pl.Closed && pl.NumberOfVertices < 3))
                {
                    throw new HostExecutionException("ERR_UNSUPPORTED_OFFSET_GEOMETRY", "Polyline requires >= 2 vertices (or >= 3 if closed) to offset.");
                }
                for (int i = 0; i < pl.NumberOfVertices; i++)
                {
                    if (Math.Abs(pl.GetBulgeAt(i)) > 1e-9)
                    {
                        throw new HostExecutionException(
                            "ERR_UNSUPPORTED_OFFSET_GEOMETRY",
                            "Offset postcondition verification supports straight-segment LWPOLYLINE only (bulged vertices rejected).");
                    }
                }
                int segCount = pl.Closed ? pl.NumberOfVertices : pl.NumberOfVertices - 1;
                for (int i = 0; i < segCount; i++)
                {
                    Point2d a = pl.GetPoint2dAt(i);
                    Point2d b = pl.GetPoint2dAt((i + 1) % pl.NumberOfVertices);
                    if (a.GetDistanceTo(b) <= 1e-9)
                    {
                        throw new HostExecutionException("ERR_UNSUPPORTED_OFFSET_GEOMETRY", "Cannot offset polyline with zero-length segment.");
                    }
                }
                break;
            default:
                throw new HostExecutionException(
                    "UNSUPPORTED_OFFSET_ENTITY",
                    $"Offset is supported only for LINE, CIRCLE, ARC, and straight-segment LWPOLYLINE, got '{src.GetType().Name}'.");
        }
    }

    private static bool IsStandardAutoCadLinetypeName(string name) =>
        name.Trim().ToUpperInvariant() is
            "CONTINUOUS" or "BYLAYER" or "BYBLOCK" or
            "CENTER" or "CENTER2" or "DASHED" or "DASHED2" or
            "HIDDEN" or "HIDDEN2" or "PHANTOM" or "PHANTOM2" or
            "DASHDOT" or "DOT";

    private static bool IsStandardCivil2dBlockName(string name) =>
        name.Trim().ToUpperInvariant() is
            "S-GRID-BUBBLE" or "CEMP_TITLEBLOCK" or "CEMP_SECTION_BUBBLE" or
            "CEMP_ELEV_DATUM" or "CEMP_DETAIL_BUBBLE" or "CEMP_NORTH_ARROW";

    private static ObjectId EnsureOrLoadLinetype(
        Database db,
        Transaction tr,
        LinetypeTable ltt,
        string linetypeName)
    {
        if (ltt.Has(linetypeName))
        {
            return ltt[linetypeName];
        }
        if (!IsStandardAutoCadLinetypeName(linetypeName))
        {
            throw new HostExecutionException("LINETYPE_NOT_FOUND", $"Linetype '{linetypeName}' does not exist in drawing.");
        }

        string upper = linetypeName.Trim().ToUpperInvariant();
        foreach (string linFile in new[] { "acadiso.lin", "acad.lin" })
        {
            try
            {
                db.LoadLineTypeFile(upper, linFile);
                if (ltt.Has(upper)) return ltt[upper];
                if (ltt.Has(linetypeName)) return ltt[linetypeName];
            }
            catch
            {
                // Fall back to next .lin file or programmatic standard definition below.
            }
        }

        ltt.UpgradeOpen();
        var rec = new LinetypeTableRecord
        {
            Name = upper,
            AsciiDescription = $"{upper} standard civil linetype"
        };
        double[] dashes = upper switch
        {
            "CENTER" or "CENTER2" => [1.25, -0.25, 0.25, -0.25],
            "PHANTOM" or "PHANTOM2" => [1.25, -0.25, 0.25, -0.25, 0.25, -0.25],
            "DASHDOT" => [0.5, -0.25, 0.0, -0.25],
            "DOT" => [0.0, -0.25],
            _ => [0.5, -0.25]
        };
        rec.NumDashes = dashes.Length;
        double totalLen = 0.0;
        for (int i = 0; i < dashes.Length; i++)
        {
            rec.SetDashLengthAt(i, dashes[i]);
            totalLen += Math.Abs(dashes[i]);
        }
        rec.PatternLength = totalLen;
        ObjectId id = ltt.Add(rec);
        tr.AddNewlyCreatedDBObject(rec, true);
        return id;
    }

    private static ObjectId AutoCreateCivil2dSymbolBlock(
        Database db,
        Transaction tr,
        BlockTable bt,
        string blockName,
        Dictionary<string, string>? attributes)
    {
        bt.UpgradeOpen();
        var btr = new BlockTableRecord
        {
            Name = blockName,
            Origin = Point3d.Origin
        };
        ObjectId btrId = bt.Add(btr);
        tr.AddNewlyCreatedDBObject(btr, true);

        if (blockName.Equals("S-GRID-BUBBLE", StringComparison.OrdinalIgnoreCase)
            || blockName.Equals("CEMP_SECTION_BUBBLE", StringComparison.OrdinalIgnoreCase)
            || blockName.Equals("CEMP_DETAIL_BUBBLE", StringComparison.OrdinalIgnoreCase))
        {
            var c = new Circle(Point3d.Origin, Vector3d.ZAxis, 1.0) { Layer = "0" };
            btr.AppendEntity(c);
            tr.AddNewlyCreatedDBObject(c, true);
        }
        else
        {
            var pl = new Polyline(4) { Layer = "0", Closed = true };
            pl.AddVertexAt(0, new Point2d(0.0, 0.0), 0.0, 0.0, 0.0);
            pl.AddVertexAt(1, new Point2d(1.0, 0.0), 0.0, 0.0, 0.0);
            pl.AddVertexAt(2, new Point2d(1.0, 0.5), 0.0, 0.0, 0.0);
            pl.AddVertexAt(3, new Point2d(0.0, 0.5), 0.0, 0.0, 0.0);
            btr.AppendEntity(pl);
            tr.AddNewlyCreatedDBObject(pl, true);
        }

        if (attributes is not null)
        {
            double yOffset = 0.0;
            foreach (var kv in attributes)
            {
                var ad = new AttributeDefinition(
                    new Point3d(0.0, yOffset, 0.0),
                    kv.Value ?? string.Empty,
                    kv.Key,
                    kv.Key,
                    db.Textstyle)
                {
                    Height = 0.25,
                    Layer = "0",
                    Constant = false
                };
                btr.AppendEntity(ad);
                tr.AddNewlyCreatedDBObject(ad, true);
                yOffset -= 0.35;
            }
        }
        return btrId;
    }
#endif
}
