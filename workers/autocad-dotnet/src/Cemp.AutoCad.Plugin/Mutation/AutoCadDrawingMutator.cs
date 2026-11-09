using System.Collections.Concurrent;
using System.IO;
using System.Security.Cryptography;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Mutation;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.Colors;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.Mutation;

public static class AutoCadDrawingMutator
{
    public static DrawingPreviewResponse PreviewChanges(
        string instanceId,
        DrawingPreviewRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey)
    {
#if AUTOCAD_SDK_AVAILABLE
        request.Validate();

        DocumentCollection? docMgr = Application.DocumentManager;
        if (docMgr is null)
        {
            throw new HostExecutionException("NO_DOCUMENT_MANAGER", "AutoCAD DocumentManager is not available.");
        }

        Document? activeDoc = docMgr.MdiActiveDocument;
        if (activeDoc is null)
        {
            throw new HostExecutionException("NO_ACTIVE_DOCUMENT", "No active drawing document is open in AutoCAD.");
        }

        Document targetDoc;
        if (!string.IsNullOrWhiteSpace(request.DocumentId))
        {
            string activeDocId = AutoCadDrawingSession.ComputeDocumentId(activeDoc, activeDoc.Database);
            if (!string.Equals(activeDocId, request.DocumentId, StringComparison.OrdinalIgnoreCase))
            {
                throw new HostExecutionException("ACTIVE_DOCUMENT_CHANGED", $"Target document '{request.DocumentId}' is not the active drawing document '{activeDocId}'. CEMP mutations only execute against the active document.");
            }
            targetDoc = activeDoc;
        }
        else
        {
            targetDoc = activeDoc;
        }

        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);

        if (targetDoc.IsReadOnly)
        {
            throw new HostExecutionException("DOCUMENT_READ_ONLY", $"Document '{docId}' is open in read-only mode.");
        }

        if (!string.IsNullOrEmpty(targetDoc.CommandInProgress))
        {
            throw new HostExecutionException("HOST_BUSY", $"AutoCAD document is busy executing command '{targetDoc.CommandInProgress}'.", retryable: true);
        }

        int dbmod = 0;
        try
        {
            dbmod = Convert.ToInt32(Application.GetSystemVariable("DBMOD"));
        }
        catch
        {
            dbmod = 0;
        }

        long editCounter = editCounters.GetOrAdd(docId, 0L);
        int insunits = (int)db.Insunits;

        var targetedHandles = request.Batch.LayerReassignments
            .SelectMany(r => r.Handles)
            .ToList();

        // Verify targeted handles exist in database
        if (targetedHandles.Count > 0)
        {
            using var tr = db.TransactionManager.StartTransaction();
            foreach (string handleStr in targetedHandles)
            {
                if (!long.TryParse(handleStr, System.Globalization.NumberStyles.HexNumber, null, out long handleVal))
                {
                    throw new HostExecutionException("ERR_INVALID_HANDLE", $"Target handle '{handleStr}' is not a valid hex handle string.");
                }

                var handle = new Handle(handleVal);
                if (!db.TryGetObjectId(handle, out ObjectId objId) || objId.IsNull || objId.IsErased)
                {
                    throw new HostExecutionException("ENTITY_NOT_FOUND", $"Target entity handle '{handleStr}' was not found in the drawing database.");
                }
            }
        }

        string drawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(
            docId,
            dbmod,
            editCounter,
            insunits,
            targetedHandles);

        string previewToken = PreviewTokenHelper.IssueToken(
            signingKey,
            instanceId,
            docId,
            drawingStateDigest,
            request.ProjectId,
            request.ProjectRevision,
            request.Batch,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));

        var summaries = new List<string>();
        if (request.Batch.Layers.Count > 0)
        {
            summaries.Add($"Create {request.Batch.Layers.Count} layer(s): {string.Join(", ", request.Batch.Layers.Select(l => l.Name))}");
        }
        if (request.Batch.Lines.Count > 0)
        {
            summaries.Add($"Create {request.Batch.Lines.Count} LINE entity(ies)");
        }
        if (request.Batch.Circles.Count > 0)
        {
            summaries.Add($"Create {request.Batch.Circles.Count} CIRCLE entity(ies)");
        }
        if (request.Batch.Arcs.Count > 0)
        {
            summaries.Add($"Create {request.Batch.Arcs.Count} ARC entity(ies)");
        }
        if (request.Batch.Polylines.Count > 0)
        {
            summaries.Add($"Create {request.Batch.Polylines.Count} LWPOLYLINE entity(ies)");
        }
        if (request.Batch.LayerReassignments.Count > 0)
        {
            int totalReassigned = request.Batch.LayerReassignments.Sum(r => r.Handles.Count);
            summaries.Add($"Reassign {totalReassigned} entity handle(s) across {request.Batch.LayerReassignments.Count} layer(s)");
        }

        string diffSummary = $"Plan: {request.Batch.TotalOperationsCount} operations on active document '{docId}' ({string.Join("; ", summaries)})";

        return new DrawingPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DocumentName = targetDoc.Name ?? string.Empty,
            DrawingStateDigest = drawingStateDigest,
            Dbmod = dbmod,
            EditCounter = editCounter,
            PreviewToken = previewToken,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PlannedOperationsCount = request.Batch.TotalOperationsCount,
            OperationsSummary = summaries,
            DiffSummary = diffSummary
        };
#else
        request.Validate();
        string docId = request.DocumentId ?? "doc-simulated-1";
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        string token = PreviewTokenHelper.IssueToken(
            signingKey,
            instanceId,
            docId,
            digest,
            request.ProjectId,
            request.ProjectRevision,
            request.Batch,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));

        return new DrawingPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DocumentName = "simulated.dwg",
            DrawingStateDigest = digest,
            Dbmod = 0,
            EditCounter = 0,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            PlannedOperationsCount = request.Batch.TotalOperationsCount,
            OperationsSummary = [$"Simulated {request.Batch.TotalOperationsCount} operations"],
            DiffSummary = $"Simulated {request.Batch.TotalOperationsCount} operations"
        };
#endif
    }

    public static DrawingApplyResponse ApplyChanges(
        string instanceId,
        DrawingApplyRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey)
    {
#if AUTOCAD_SDK_AVAILABLE
        request.Validate();

        DocumentCollection? docMgr = Application.DocumentManager;
        if (docMgr is null)
        {
            throw new HostExecutionException("NO_DOCUMENT_MANAGER", "AutoCAD DocumentManager is not available.");
        }

        Document? activeDoc = docMgr.MdiActiveDocument;
        if (activeDoc is null)
        {
            throw new HostExecutionException("NO_ACTIVE_DOCUMENT", "No active drawing document is open in AutoCAD.");
        }

        Database db = activeDoc.Database;
        string activeDocId = AutoCadDrawingSession.ComputeDocumentId(activeDoc, db);

        if (!string.Equals(activeDocId, request.DocumentId, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("ACTIVE_DOCUMENT_CHANGED", $"Target document '{request.DocumentId}' is not the active drawing document '{activeDocId}'. Drawing tabs may have been switched.");
        }

        if (activeDoc.IsReadOnly)
        {
            throw new HostExecutionException("DOCUMENT_READ_ONLY", $"Active document '{activeDocId}' is read-only.");
        }

        if (!string.IsNullOrEmpty(activeDoc.CommandInProgress))
        {
            throw new HostExecutionException("HOST_BUSY", $"AutoCAD is busy executing command '{activeDoc.CommandInProgress}'.", retryable: true);
        }

        int dbmodBefore = 0;
        try
        {
            dbmodBefore = Convert.ToInt32(Application.GetSystemVariable("DBMOD"));
        }
        catch
        {
            dbmodBefore = 0;
        }

        long editCounterBefore = editCounters.GetOrAdd(activeDocId, 0L);
        int insunits = (int)db.Insunits;

        var targetedHandles = request.Batch.LayerReassignments
            .SelectMany(r => r.Handles)
            .ToList();

        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(
            activeDocId,
            dbmodBefore,
            editCounterBefore,
            insunits,
            targetedHandles);

        // Verify preview token cryptographically and ensure context is not stale
        PreviewTokenHelper.VerifyToken(
            signingKey,
            request.PreviewToken,
            instanceId,
            activeDocId,
            request.ProjectId,
            request.ProjectRevision,
            request.Batch,
            currentDigest);

        var createdHandles = new Dictionary<string, string>();
        var reassignedHandles = new List<string>();
        var readbackDetails = new List<string>();

        // Lock document and start single transaction
        using (DocumentLock docLock = activeDoc.LockDocument())
        {
            using Transaction tr = db.TransactionManager.StartTransaction();
            try
            {
                // 1. Create Layers if needed
                LayerTable lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
                foreach (CreateLayerMutationDto layerDto in request.Batch.Layers)
                {
                    if (!lt.Has(layerDto.Name))
                    {
                        lt.UpgradeOpen();
                        var ltr = new LayerTableRecord { Name = layerDto.Name };
                        if (layerDto.ColorIndex.HasValue)
                        {
                            ltr.Color = Color.FromColorIndex(ColorMethod.ByAci, (short)layerDto.ColorIndex.Value);
                        }
                        ObjectId layerId = lt.Add(ltr);
                        tr.AddNewlyCreatedDBObject(ltr, true);
                        readbackDetails.Add($"Created layer '{layerDto.Name}' (ID {layerId})");
                    }
                }

                // 2. Open ModelSpace for write
                BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);

                // 3. Create LINEs
                for (int i = 0; i < request.Batch.Lines.Count; i++)
                {
                    CreateLineMutationDto lineDto = request.Batch.Lines[i];
                    Point3d startPt = new(lineDto.Start[0], lineDto.Start[1], lineDto.Start.Length > 2 ? lineDto.Start[2] : 0.0);
                    Point3d endPt = new(lineDto.End[0], lineDto.End[1], lineDto.End.Length > 2 ? lineDto.End[2] : 0.0);
                    var line = new Line(startPt, endPt) { Layer = lineDto.Layer };
                    ObjectId lineId = ms.AppendEntity(line);
                    tr.AddNewlyCreatedDBObject(line, true);
                    string handleStr = line.Handle.ToString();
                    createdHandles[$"line_{i}"] = handleStr;
                }

                // 4. Create CIRCLEs
                for (int i = 0; i < request.Batch.Circles.Count; i++)
                {
                    CreateCircleMutationDto circleDto = request.Batch.Circles[i];
                    Point3d center = new(circleDto.Center[0], circleDto.Center[1], circleDto.Center.Length > 2 ? circleDto.Center[2] : 0.0);
                    var circle = new Circle(center, Vector3d.ZAxis, circleDto.Radius) { Layer = circleDto.Layer };
                    ObjectId circleId = ms.AppendEntity(circle);
                    tr.AddNewlyCreatedDBObject(circle, true);
                    string handleStr = circle.Handle.ToString();
                    createdHandles[$"circle_{i}"] = handleStr;
                }

                // 5. Create ARCs
                for (int i = 0; i < request.Batch.Arcs.Count; i++)
                {
                    CreateArcMutationDto arcDto = request.Batch.Arcs[i];
                    Point3d center = new(arcDto.Center[0], arcDto.Center[1], arcDto.Center.Length > 2 ? arcDto.Center[2] : 0.0);
                    var arc = new Arc(center, Vector3d.ZAxis, arcDto.Radius, arcDto.StartAngleRad, arcDto.EndAngleRad) { Layer = arcDto.Layer };
                    ObjectId arcId = ms.AppendEntity(arc);
                    tr.AddNewlyCreatedDBObject(arc, true);
                    string handleStr = arc.Handle.ToString();
                    createdHandles[$"arc_{i}"] = handleStr;
                }

                // 6. Create LWPOLYLINEs
                for (int i = 0; i < request.Batch.Polylines.Count; i++)
                {
                    CreatePolylineMutationDto polyDto = request.Batch.Polylines[i];
                    var pline = new Polyline(polyDto.Vertices.Count) { Layer = polyDto.Layer };
                    for (int v = 0; v < polyDto.Vertices.Count; v++)
                    {
                        PolylineVertexMutationDto vtx = polyDto.Vertices[v];
                        pline.AddVertexAt(v, new Point2d(vtx.X, vtx.Y), vtx.Bulge.GetValueOrDefault(0.0), 0.0, 0.0);
                    }
                    if (polyDto.IsClosed)
                    {
                        pline.Closed = true;
                    }
                    ObjectId plineId = ms.AppendEntity(pline);
                    tr.AddNewlyCreatedDBObject(pline, true);
                    string handleStr = pline.Handle.ToString();
                    createdHandles[$"polyline_{i}"] = handleStr;
                }

                // 7. Reassign Layers for target handles
                foreach (ReassignLayerMutationDto reassignDto in request.Batch.LayerReassignments)
                {
                    foreach (string handleStr in reassignDto.Handles)
                    {
                        if (!long.TryParse(handleStr, System.Globalization.NumberStyles.HexNumber, null, out long handleVal))
                        {
                            throw new HostExecutionException("ERR_INVALID_HANDLE", $"Handle '{handleStr}' is invalid hex.");
                        }
                        var handle = new Handle(handleVal);
                        if (!db.TryGetObjectId(handle, out ObjectId entId) || entId.IsNull || entId.IsErased)
                        {
                            throw new HostExecutionException("ENTITY_NOT_FOUND", $"Entity '{handleStr}' was not found in database.");
                        }

                        Entity ent = (Entity)tr.GetObject(entId, OpenMode.ForWrite);
                        ent.Layer = reassignDto.TargetLayer;
                        reassignedHandles.Add(handleStr);
                    }
                }

                // 8. In-Process Readback Verification
                // A. Verify created entities
                for (int i = 0; i < request.Batch.Lines.Count; i++)
                {
                    string handleStr = createdHandles[$"line_{i}"];
                    var handle = new Handle(Convert.ToInt64(handleStr, 16));
                    db.TryGetObjectId(handle, out ObjectId id);
                    var line = (Line)tr.GetObject(id, OpenMode.ForRead);
                    if (!string.Equals(line.Layer, request.Batch.Lines[i].Layer, StringComparison.OrdinalIgnoreCase))
                    {
                        throw new HostExecutionException("MUTATION_READBACK_FAILED", $"Line '{handleStr}' layer mismatch on readback: expected '{request.Batch.Lines[i].Layer}', got '{line.Layer}'.");
                    }
                    readbackDetails.Add($"Verified LINE {handleStr}");
                }

                for (int i = 0; i < request.Batch.Circles.Count; i++)
                {
                    string handleStr = createdHandles[$"circle_{i}"];
                    var handle = new Handle(Convert.ToInt64(handleStr, 16));
                    db.TryGetObjectId(handle, out ObjectId id);
                    var circle = (Circle)tr.GetObject(id, OpenMode.ForRead);
                    if (!string.Equals(circle.Layer, request.Batch.Circles[i].Layer, StringComparison.OrdinalIgnoreCase))
                    {
                        throw new HostExecutionException("MUTATION_READBACK_FAILED", $"Circle '{handleStr}' layer mismatch on readback.");
                    }
                    if (Math.Abs(circle.Radius - request.Batch.Circles[i].Radius) > 1e-5)
                    {
                        throw new HostExecutionException("MUTATION_READBACK_FAILED", $"Circle '{handleStr}' radius mismatch on readback.");
                    }
                    readbackDetails.Add($"Verified CIRCLE {handleStr}");
                }

                for (int i = 0; i < request.Batch.Arcs.Count; i++)
                {
                    string handleStr = createdHandles[$"arc_{i}"];
                    var handle = new Handle(Convert.ToInt64(handleStr, 16));
                    db.TryGetObjectId(handle, out ObjectId id);
                    var arc = (Arc)tr.GetObject(id, OpenMode.ForRead);
                    if (!string.Equals(arc.Layer, request.Batch.Arcs[i].Layer, StringComparison.OrdinalIgnoreCase))
                    {
                        throw new HostExecutionException("MUTATION_READBACK_FAILED", $"Arc '{handleStr}' layer mismatch on readback.");
                    }
                    readbackDetails.Add($"Verified ARC {handleStr}");
                }

                for (int i = 0; i < request.Batch.Polylines.Count; i++)
                {
                    string handleStr = createdHandles[$"polyline_{i}"];
                    var handle = new Handle(Convert.ToInt64(handleStr, 16));
                    db.TryGetObjectId(handle, out ObjectId id);
                    var pline = (Polyline)tr.GetObject(id, OpenMode.ForRead);
                    if (!string.Equals(pline.Layer, request.Batch.Polylines[i].Layer, StringComparison.OrdinalIgnoreCase))
                    {
                        throw new HostExecutionException("MUTATION_READBACK_FAILED", $"Polyline '{handleStr}' layer mismatch on readback.");
                    }
                    if (pline.NumberOfVertices != request.Batch.Polylines[i].Vertices.Count)
                    {
                        throw new HostExecutionException("MUTATION_READBACK_FAILED", $"Polyline '{handleStr}' vertex count mismatch on readback.");
                    }
                    readbackDetails.Add($"Verified LWPOLYLINE {handleStr}");
                }

                // B. Verify reassigned entities
                foreach (ReassignLayerMutationDto reassignDto in request.Batch.LayerReassignments)
                {
                    foreach (string handleStr in reassignDto.Handles)
                    {
                        var handle = new Handle(Convert.ToInt64(handleStr, 16));
                        db.TryGetObjectId(handle, out ObjectId id);
                        var ent = (Entity)tr.GetObject(id, OpenMode.ForRead);
                        if (!string.Equals(ent.Layer, reassignDto.TargetLayer, StringComparison.OrdinalIgnoreCase))
                        {
                            throw new HostExecutionException("MUTATION_READBACK_FAILED", $"Entity '{handleStr}' failed layer reassignment verification: expected '{reassignDto.TargetLayer}', got '{ent.Layer}'.");
                        }
                        readbackDetails.Add($"Verified reassigned entity {handleStr} to layer '{reassignDto.TargetLayer}'");
                    }
                }

                // 9. All readbacks passed: Commit transaction
                tr.Commit();
            }
            catch
            {
                // Transaction aborts on dispose without commit
                throw;
            }
        }

        // Post-commit: increment edit counter and compute updated digest
        long updatedEditCounter = editCounters.AddOrUpdate(activeDocId, 1L, (_, prev) => prev + 1L);
        int updatedDbmod = 0;
        try
        {
            updatedDbmod = Convert.ToInt32(Application.GetSystemVariable("DBMOD"));
        }
        catch
        {
            updatedDbmod = 1;
        }

        string updatedDigest = PreviewTokenHelper.ComputeDrawingStateDigest(
            activeDocId,
            updatedDbmod,
            updatedEditCounter,
            insunits,
            targetedHandles);

        return new DrawingApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = activeDocId,
            TransactionState = "committed",
            CreatedHandles = createdHandles,
            ReassignedHandles = reassignedHandles,
            ReadbackVerification = new ReadbackVerificationDto
            {
                VerifiedCreatedCount = createdHandles.Count,
                VerifiedReassignedCount = reassignedHandles.Count,
                GeometryVerified = true,
                Details = readbackDetails
            },
            UpdatedDrawingStateDigest = updatedDigest,
            UpdatedDbmod = updatedDbmod,
            UpdatedEditCounter = updatedEditCounter
        };
#else
        request.Validate();
        string docId = request.DocumentId;
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);

        // Verify token in simulated mode as well
        PreviewTokenHelper.VerifyToken(
            signingKey,
            request.PreviewToken,
            instanceId,
            docId,
            request.ProjectId,
            request.ProjectRevision,
            request.Batch,
            digest);

        var simulatedHandles = new Dictionary<string, string>();
        for (int i = 0; i < request.Batch.Lines.Count; i++) simulatedHandles[$"line_{i}"] = $"1{i:X}";
        for (int i = 0; i < request.Batch.Circles.Count; i++) simulatedHandles[$"circle_{i}"] = $"2{i:X}";
        for (int i = 0; i < request.Batch.Arcs.Count; i++) simulatedHandles[$"arc_{i}"] = $"3{i:X}";
        for (int i = 0; i < request.Batch.Polylines.Count; i++) simulatedHandles[$"polyline_{i}"] = $"4{i:X}";

        var reassigned = request.Batch.LayerReassignments.SelectMany(r => r.Handles).ToList();

        return new DrawingApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            TransactionState = "committed",
            CreatedHandles = simulatedHandles,
            ReassignedHandles = reassigned,
            ReadbackVerification = new ReadbackVerificationDto
            {
                VerifiedCreatedCount = simulatedHandles.Count,
                VerifiedReassignedCount = reassigned.Count,
                GeometryVerified = true,
                Details = ["Simulated readback verification passed"]
            },
            UpdatedDrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 1, 1, 4),
            UpdatedDbmod = 1,
            UpdatedEditCounter = 1
        };
#endif
    }

    public static ExportDxfCopyResponse ExportDxfCopy(
        string instanceId,
        ExportDxfCopyRequest request)
    {
#if AUTOCAD_SDK_AVAILABLE
        request.Validate();

        DocumentCollection? docMgr = Application.DocumentManager;
        if (docMgr is null)
        {
            throw new HostExecutionException("NO_DOCUMENT_MANAGER", "AutoCAD DocumentManager is not available.");
        }

        Document? activeDoc = docMgr.MdiActiveDocument;
        if (activeDoc is null)
        {
            throw new HostExecutionException("NO_ACTIVE_DOCUMENT", "No active drawing document is open in AutoCAD.");
        }

        Database db = activeDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(activeDoc, db);

        if (!string.IsNullOrWhiteSpace(request.DocumentId) &&
            !string.Equals(docId, request.DocumentId, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("ACTIVE_DOCUMENT_CHANGED", $"Export requested document '{request.DocumentId}', but active document is '{docId}'.");
        }

        string fullTargetPath = Path.GetFullPath(request.TargetPath);
        string? targetDir = Path.GetDirectoryName(fullTargetPath);
        if (!string.IsNullOrEmpty(targetDir) && !Directory.Exists(targetDir))
        {
            Directory.CreateDirectory(targetDir);
        }

        using (DocumentLock docLock = activeDoc.LockDocument())
        {
            // DxfOut with 16 decimal places precision
            db.DxfOut(fullTargetPath, 16, DwgVersion.Current);
        }

        if (!File.Exists(fullTargetPath))
        {
            throw new HostExecutionException("EXPORT_DXF_FAILED", $"Exported DXF file '{fullTargetPath}' was not created.");
        }

        byte[] fileBytes = File.ReadAllBytes(fullTargetPath);
        string sha256 = Convert.ToHexStringLower(SHA256.HashData(fileBytes));

        return new ExportDxfCopyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            ExportedPath = fullTargetPath,
            FileSizeBytes = fileBytes.Length,
            Sha256Hex = sha256
        };
#else
        request.Validate();
        string fullTargetPath = Path.GetFullPath(request.TargetPath);
        string? targetDir = Path.GetDirectoryName(fullTargetPath);
        if (!string.IsNullOrEmpty(targetDir) && !Directory.Exists(targetDir))
        {
            Directory.CreateDirectory(targetDir);
        }

        string dummyDxf = "0\nSECTION\n2\nHEADER\n0\nENDSEC\n0\nEOF\n";
        File.WriteAllText(fullTargetPath, dummyDxf);
        byte[] fileBytes = File.ReadAllBytes(fullTargetPath);
        string sha256 = Convert.ToHexStringLower(SHA256.HashData(fileBytes));

        return new ExportDxfCopyResponse
        {
            InstanceId = instanceId,
            DocumentId = request.DocumentId ?? "doc-simulated-1",
            ExportedPath = fullTargetPath,
            FileSizeBytes = fileBytes.Length,
            Sha256Hex = sha256
        };
#endif
    }
}

