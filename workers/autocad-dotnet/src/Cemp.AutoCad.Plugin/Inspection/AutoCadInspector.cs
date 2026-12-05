using System.Collections.Concurrent;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Inspection;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.Inspection;

public static class AutoCadInspector
{
    public static DrawingInspectResponse Inspect(
        string instanceId,
        DrawingInspectRequest request,
        ConcurrentDictionary<string, long> editCounters)
    {
#if AUTOCAD_SDK_AVAILABLE
        DocumentCollection? docMgr = Application.DocumentManager;
        if (docMgr is null)
        {
            throw new HostExecutionException("NO_DOCUMENT_MANAGER", "AutoCAD DocumentManager is not available.");
        }

        Document? targetDoc = null;
        if (!string.IsNullOrWhiteSpace(request.DocumentId))
        {
            foreach (Document? doc in docMgr)
            {
                if (doc is not null && !doc.IsDisposed &&
                    string.Equals(AutoCadDrawingSession.ComputeDocumentId(doc, doc.Database), request.DocumentId, StringComparison.OrdinalIgnoreCase))
                {
                    targetDoc = doc;
                    break;
                }
            }

            if (targetDoc is null)
            {
                throw new HostExecutionException("DOCUMENT_NOT_FOUND", $"Document '{request.DocumentId}' was not found in open AutoCAD documents.");
            }
        }
        else
        {
            targetDoc = docMgr.MdiActiveDocument;
            if (targetDoc is null)
            {
                throw new HostExecutionException("NO_ACTIVE_DOCUMENT", "No active drawing document is open in AutoCAD.");
            }
        }

        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, docMgr.MdiActiveDocument);

        int dbmodBefore = 0;
        try
        {
            if (isActive)
            {
                dbmodBefore = Convert.ToInt32(Application.GetSystemVariable("DBMOD"));
            }
        }
        catch
        {
            dbmodBefore = 0;
        }

        long editCounterBefore = editCounters.GetOrAdd(docId, 0L);

        int offset = 0;
        if (!string.IsNullOrWhiteSpace(request.ContinuationToken))
        {
            var tokenPayload = ContinuationTokenHelper.Decode(
                request.ContinuationToken,
                instanceId,
                docId,
                dbmodBefore,
                editCounterBefore);
            offset = tokenPayload.Offset;
        }

        int pageSize = Math.Clamp(request.PageSize.GetValueOrDefault(InspectionConstants.DefaultPageSize), 1, InspectionConstants.MaxPageSize);
        int entityCap = Math.Clamp(request.EntityCap.GetValueOrDefault(InspectionConstants.MaxEntityCap), 1, InspectionConstants.MaxEntityCap);

        int insunitsCode = (int)db.Insunits;
        string insunitsName = db.Insunits.ToString();

        var layers = new List<AutoCadLayerSummary>();
        var entities = new List<RawAutoCadEntityDto>();
        var unsupported = new List<UnsupportedEntityDiagnosticDto>();
        var countsByType = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);

        int supportedCount = 0;
        int unsupportedCount = 0;
        int skippedCount = 0;
        int currentIndex = offset;
        bool hasMore = false;

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            // 1. Read layer table
            LayerTable lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
            foreach (ObjectId layerId in lt)
            {
                LayerTableRecord ltr = (LayerTableRecord)tr.GetObject(layerId, OpenMode.ForRead);
                string linetypeName = "Continuous";
                try
                {
                    if (ltr.LinetypeObjectId != ObjectId.Null && ltr.LinetypeObjectId.IsValid)
                    {
                        LinetypeTableRecord ltrLtype = (LinetypeTableRecord)tr.GetObject(ltr.LinetypeObjectId, OpenMode.ForRead);
                        linetypeName = ltrLtype.Name;
                    }
                }
                catch
                {
                    linetypeName = "Continuous";
                }

                layers.Add(new AutoCadLayerSummary
                {
                    Name = ltr.Name,
                    IsOff = ltr.IsOff,
                    IsFrozen = ltr.IsFrozen,
                    IsLocked = ltr.IsLocked,
                    ColorIndex = (short)ltr.Color.ColorIndex,
                    Linetype = linetypeName
                });
            }

            // 2. Read model space entities
            BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            BlockTableRecord btr = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
            ObjectId[] allIds = btr.Cast<ObjectId>().ToArray();

            while (currentIndex < allIds.Length && (entities.Count + unsupported.Count) < pageSize && (currentIndex - offset) < entityCap)
            {
                ObjectId id = allIds[currentIndex++];
                if (!id.IsValid || id.IsErased)
                {
                    skippedCount++;
                    continue;
                }

                DBObject obj;
                try
                {
                    obj = tr.GetObject(id, OpenMode.ForRead);
                }
                catch
                {
                    skippedCount++;
                    continue;
                }

                if (obj is not Entity ent)
                {
                    skippedCount++;
                    continue;
                }

                string handleStr = ent.Handle.ToString();
                string layer = ent.Layer ?? "0";
                string typeName = ent.GetType().Name.ToUpperInvariant();
                countsByType[typeName] = countsByType.GetValueOrDefault(typeName, 0) + 1;

                short? colorIdx = ent.Color.IsByLayer ? null : (short?)ent.Color.ColorIndex;

                if (ent is Line line)
                {
                    if (Math.Abs(line.StartPoint.Z - line.EndPoint.Z) > 1e-6)
                    {
                        unsupportedCount++;
                        unsupported.Add(new UnsupportedEntityDiagnosticDto
                        {
                            Handle = handleStr,
                            Type = "LINE",
                            Layer = layer,
                            ReasonCode = "NON_PLANAR_LINE",
                            Message = $"Line start Z ({line.StartPoint.Z}) does not equal end Z ({line.EndPoint.Z})."
                        });
                    }
                    else
                    {
                        supportedCount++;
                        entities.Add(new RawAutoCadEntityDto
                        {
                            Handle = handleStr,
                            Type = "LINE",
                            Layer = layer,
                            ColorIndex = colorIdx,
                            CoordinateSpace = "WCS",
                            Line = new RawLineEntityDto
                            {
                                Start = [line.StartPoint.X, line.StartPoint.Y, line.StartPoint.Z],
                                End = [line.EndPoint.X, line.EndPoint.Y, line.EndPoint.Z]
                            }
                        });
                    }
                }
                else if (ent is Circle circle)
                {
                    if (Math.Abs(circle.Normal.X) > 1e-6 || Math.Abs(circle.Normal.Y) > 1e-6 || Math.Abs(circle.Normal.Z - 1.0) > 1e-6)
                    {
                        unsupportedCount++;
                        unsupported.Add(new UnsupportedEntityDiagnosticDto
                        {
                            Handle = handleStr,
                            Type = "CIRCLE",
                            Layer = layer,
                            ReasonCode = "NON_PLANAR_CIRCLE",
                            Message = $"Circle normal ({circle.Normal.X}, {circle.Normal.Y}, {circle.Normal.Z}) is not parallel to WCS +Z."
                        });
                    }
                    else
                    {
                        supportedCount++;
                        entities.Add(new RawAutoCadEntityDto
                        {
                            Handle = handleStr,
                            Type = "CIRCLE",
                            Layer = layer,
                            ColorIndex = colorIdx,
                            CoordinateSpace = "WCS",
                            Circle = new RawCircleEntityDto
                            {
                                Center = [circle.Center.X, circle.Center.Y, circle.Center.Z],
                                Radius = circle.Radius,
                                Normal = [circle.Normal.X, circle.Normal.Y, circle.Normal.Z]
                            }
                        });
                    }
                }
                else if (ent is Arc arc)
                {
                    if (Math.Abs(arc.Normal.X) > 1e-6 || Math.Abs(arc.Normal.Y) > 1e-6 || Math.Abs(arc.Normal.Z - 1.0) > 1e-6)
                    {
                        unsupportedCount++;
                        unsupported.Add(new UnsupportedEntityDiagnosticDto
                        {
                            Handle = handleStr,
                            Type = "ARC",
                            Layer = layer,
                            ReasonCode = "NON_PLANAR_ARC",
                            Message = $"Arc normal ({arc.Normal.X}, {arc.Normal.Y}, {arc.Normal.Z}) is not parallel to WCS +Z."
                        });
                    }
                    else
                    {
                        supportedCount++;
                        entities.Add(new RawAutoCadEntityDto
                        {
                            Handle = handleStr,
                            Type = "ARC",
                            Layer = layer,
                            ColorIndex = colorIdx,
                            CoordinateSpace = "WCS",
                            Arc = new RawArcEntityDto
                            {
                                Center = [arc.Center.X, arc.Center.Y, arc.Center.Z],
                                Radius = arc.Radius,
                                StartAngleRad = arc.StartAngle,
                                EndAngleRad = arc.EndAngle,
                                StartPoint = [arc.StartPoint.X, arc.StartPoint.Y, arc.StartPoint.Z],
                                EndPoint = [arc.EndPoint.X, arc.EndPoint.Y, arc.EndPoint.Z],
                                Normal = [arc.Normal.X, arc.Normal.Y, arc.Normal.Z]
                            }
                        });
                    }
                }
                else if (ent is Polyline pline)
                {
                    if (Math.Abs(pline.Normal.X) > 1e-6 || Math.Abs(pline.Normal.Y) > 1e-6 || Math.Abs(pline.Normal.Z - 1.0) > 1e-6)
                    {
                        unsupportedCount++;
                        unsupported.Add(new UnsupportedEntityDiagnosticDto
                        {
                            Handle = handleStr,
                            Type = "LWPOLYLINE",
                            Layer = layer,
                            ReasonCode = "NON_PLANAR_POLYLINE",
                            Message = $"Polyline normal ({pline.Normal.X}, {pline.Normal.Y}, {pline.Normal.Z}) is not parallel to WCS +Z."
                        });
                    }
                    else
                    {
                        bool hasVariableWidth = false;
                        int numVerts = pline.NumberOfVertices;
                        for (int v = 0; v < numVerts; v++)
                        {
                            double sw = pline.GetStartWidthAt(v);
                            double ew = pline.GetEndWidthAt(v);
                            if (Math.Abs(sw - ew) > 1e-6)
                            {
                                hasVariableWidth = true;
                                break;
                            }
                        }

                        if (hasVariableWidth)
                        {
                            unsupportedCount++;
                            unsupported.Add(new UnsupportedEntityDiagnosticDto
                            {
                                Handle = handleStr,
                                Type = "LWPOLYLINE",
                                Layer = layer,
                                ReasonCode = "VARIABLE_WIDTH_POLYLINE",
                                Message = "Polyline segments have varying start and end widths."
                            });
                        }
                        else
                        {
                            var vertices = new List<RawPolylineVertexDto>(numVerts);
                            for (int v = 0; v < numVerts; v++)
                            {
                                Point2d pt2d = pline.GetPoint2dAt(v);
                                double bulge = pline.GetBulgeAt(v);
                                vertices.Add(new RawPolylineVertexDto
                                {
                                    X = pt2d.X,
                                    Y = pt2d.Y,
                                    Bulge = bulge
                                });
                            }

                            supportedCount++;
                            entities.Add(new RawAutoCadEntityDto
                            {
                                Handle = handleStr,
                                Type = "LWPOLYLINE",
                                Layer = layer,
                                ColorIndex = colorIdx,
                                CoordinateSpace = "WCS",
                                Polyline = new RawPolylineEntityDto
                                {
                                    Vertices = vertices,
                                    IsClosed = pline.Closed,
                                    Elevation = pline.Elevation,
                                    ConstantWidth = pline.ConstantWidth,
                                    Normal = [pline.Normal.X, pline.Normal.Y, pline.Normal.Z]
                                }
                            });
                        }
                    }
                }
                else
                {
                    unsupportedCount++;
                    unsupported.Add(new UnsupportedEntityDiagnosticDto
                    {
                        Handle = handleStr,
                        Type = typeName,
                        Layer = layer,
                        ReasonCode = "UNSUPPORTED_ENTITY_TYPE",
                        Message = $"Entity type '{typeName}' is not supported for 2D inspection in M5.3."
                    });
                }
            }

            hasMore = currentIndex < allIds.Length;
        }

        // Strict read-only invariant checks
        int dbmodAfter = 0;
        try
        {
            if (isActive)
            {
                dbmodAfter = Convert.ToInt32(Application.GetSystemVariable("DBMOD"));
            }
        }
        catch
        {
            dbmodAfter = 0;
        }

        long editCounterAfter = editCounters.GetOrAdd(docId, 0L);

        if (dbmodAfter != dbmodBefore)
        {
            throw new HostExecutionException(
                "READ_ONLY_VIOLATION",
                $"DBMOD changed from {dbmodBefore} to {dbmodAfter} during inspection.",
                retryable: false);
        }

        if (editCounterAfter != editCounterBefore)
        {
            throw new HostExecutionException(
                "READ_ONLY_VIOLATION",
                $"Edit counter changed from {editCounterBefore} to {editCounterAfter} during inspection.",
                retryable: false);
        }

        string? nextContinuationToken = hasMore
            ? ContinuationTokenHelper.Encode(instanceId, docId, dbmodAfter, editCounterAfter, currentIndex)
            : null;

        int totalBatchEntities = supportedCount + unsupportedCount + skippedCount;
        var counts = new InspectionEntityCounts
        {
            TotalEntities = totalBatchEntities,
            SupportedEntities = supportedCount,
            UnsupportedEntities = unsupportedCount,
            SkippedEntities = skippedCount,
            CountsByType = countsByType
        };

        string digest = DrawingStateDigest.ComputeDigest(
            docId,
            dbmodAfter,
            editCounterAfter,
            entities.Select(e => $"{e.Type}:{e.Handle}:{e.Layer}"));

        string? docPath = string.IsNullOrWhiteSpace(db.Filename) ? null : db.Filename;

        return new DrawingInspectResponse
        {
            ProductName = "AutoCAD",
            ProductVersion = Application.Version.ToString(),
            InstanceId = instanceId,
            DocumentId = docId,
            DocumentName = targetDoc.Name ?? string.Empty,
            DocumentPath = docPath,
            IsActive = isActive,
            IsReadOnly = targetDoc.IsReadOnly,
            InsunitsCode = insunitsCode,
            InsunitsName = insunitsName,
            UnitSource = "INSUNITS",
            CoordinateSystem = "WCS",
            Dbmod = dbmodAfter,
            EditCounter = editCounterAfter,
            DrawingStateDigest = digest,
            Layers = layers,
            Counts = counts,
            Entities = entities,
            UnsupportedEntities = unsupported,
            HasMore = hasMore,
            ContinuationToken = nextContinuationToken
        };
#else
        return new DrawingInspectResponse
        {
            ProductName = "AutoCAD (Stub)",
            ProductVersion = "0.0.0",
            InstanceId = instanceId,
            DocumentId = request.DocumentId ?? "doc-stub",
            DocumentName = "stub.dwg",
            IsActive = true,
            IsReadOnly = true,
            InsunitsCode = 4, // mm
            InsunitsName = "Millimeters",
            UnitSource = "INSUNITS",
            CoordinateSystem = "WCS",
            Dbmod = 0,
            EditCounter = 0,
            DrawingStateDigest = DrawingStateDigest.ComputeDigest(request.DocumentId ?? "doc-stub", 0, 0, []),
            Layers = [],
            Counts = new InspectionEntityCounts(),
            Entities = [],
            UnsupportedEntities = [],
            HasMore = false,
            ContinuationToken = null
        };
#endif
    }

    public static DwgCoverageReportDto InspectReadOnlyCoverage(
        string? dwgPath,
        string? documentId,
        int maxDepth = 8,
        int maxOccurrences = 5000)
    {
#if AUTOCAD_SDK_AVAILABLE
        Database? sideDb = null;
        Database db;
        string sourceHash;

        if (!string.IsNullOrWhiteSpace(dwgPath))
        {
            if (!File.Exists(dwgPath))
            {
                throw new HostExecutionException("DWG_NOT_FOUND", $"DWG file '{dwgPath}' does not exist.");
            }
            sourceHash = CoverageReportBuilder.ComputeFileSha256(dwgPath);
            sideDb = new Database(false, true);
            try
            {
                sideDb.ReadDwgFile(dwgPath, FileOpenMode.OpenForReadAndAllShare, true, null);
            }
            catch (Autodesk.AutoCAD.Runtime.Exception ex)
            {
                sideDb.Dispose();
                string msg = ex.Message ?? string.Empty;
                string code = msg.Contains("password", StringComparison.OrdinalIgnoreCase)
                    ? "DWG_PASSWORD_PROTECTED"
                    : "DWG_UNREADABLE";
                throw new HostExecutionException(code, $"Failed to open DWG read-only: {msg}");
            }
            db = sideDb;
        }
        else
        {
            DocumentCollection? docMgr = Application.DocumentManager;
            Document? targetDoc = docMgr?.MdiActiveDocument;
            if (targetDoc is null)
            {
                throw new HostExecutionException("NO_ACTIVE_DOCUMENT", "No active document and no dwg_path supplied.");
            }
            db = targetDoc.Database;
            sourceHash = !string.IsNullOrWhiteSpace(db.Filename) && File.Exists(db.Filename)
                ? CoverageReportBuilder.ComputeFileSha256(db.Filename)
                : AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        }

        try
        {
            var spacesWalked = new List<string>();
            var entities = new List<CoverageEntityRecord>();
            var blockGraph = new Dictionary<string, List<CoverageBlockInsertNode>>(StringComparer.OrdinalIgnoreCase);
            var topInserts = new List<(string LayoutName, CoverageBlockInsertNode Insert)>();
            var xrefs = new List<XrefDependencyStatusDto>();
            var dynProps = new List<DynamicBlockPropertyDto>();
            var geom3d = new List<Geometry3dSummaryDto>();
            var customObjs = new List<Civil3dCustomObjectCapabilityDto>();

            using XrefGraph xg = db.GetHostDwgXrefGraph(true);
            for (int i = 0; i < xg.NumNodes; i++)
            {
                XrefGraphNode node = xg.GetXrefNode(i);
                if (node.IsNested && node.Database == db) continue;
                if (string.Equals(node.Name, "*Model_Space", StringComparison.OrdinalIgnoreCase)) continue;
                string resState = node.XrefStatus switch
                {
                    XrefStatus.Resolved => "Resolved",
                    XrefStatus.Unloaded => "Unloaded",
                    XrefStatus.FileNotFound or XrefStatus.Unresolved => "Unresolved",
                    XrefStatus.Unreferenced => "Unreferenced",
                    _ => node.XrefStatus.ToString()
                };
                string? depPath = node.Database?.Filename;
                string? depSha = (!string.IsNullOrWhiteSpace(depPath) && File.Exists(depPath))
                    ? CoverageReportBuilder.ComputeFileSha256(depPath)
                    : null;
                if (!string.IsNullOrWhiteSpace(node.Name) && node.BlockTableRecordId != db.CurrentSpaceId)
                {
                    xrefs.Add(new XrefDependencyStatusDto
                    {
                        Name = node.Name,
                        Path = depPath,
                        DependencySha256 = depSha,
                        ResolutionState = resState,
                        RecoveryRoute = resState == "Resolved"
                            ? null
                            : "Locate and repath or reload the external reference DWG."
                    });
                }
            }

            using (Transaction tr = db.TransactionManager.StartTransaction())
            {
                BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                foreach (ObjectId btrId in bt)
                {
                    if (tr.GetObject(btrId, OpenMode.ForRead) is not BlockTableRecord btr) continue;
                    if (btr.IsFromExternalReference || btr.IsFromOverlayReference) continue;

                    if (btr.IsLayout)
                    {
                        string layoutName = btr.Name;
                        if (tr.GetObject(btr.LayoutId, OpenMode.ForRead) is Layout layout)
                        {
                            layoutName = layout.LayoutName;
                        }
                        spacesWalked.Add(layoutName);
                        foreach (ObjectId entId in btr)
                        {
                            if (entId.IsNull || entId.IsErased) continue;
                            if (tr.GetObject(entId, OpenMode.ForRead) is not Entity ent) continue;
                            string typeName = ent.GetType().Name.ToUpperInvariant();
                            string handleStr = ent.Handle.ToString();
                            DwgCoverageStatus status = ent switch
                            {
                                Line or Circle or Arc or Polyline or Polyline2d or Polyline3d or DBText or MText or Dimension or Hatch or BlockReference or Solid3d or SubDMesh => DwgCoverageStatus.NativeDecoded,
                                ProxyEntity => DwgCoverageStatus.Unavailable,
                                _ => DwgCoverageStatus.DisplayGeometryOnly
                            };
                            entities.Add(new CoverageEntityRecord(typeName, layoutName, handleStr, status));
                            if (ent is BlockReference br)
                            {
                                string blkName = br.IsDynamicBlock && br.DynamicBlockTableRecord.IsValid
                                    ? ((BlockTableRecord)tr.GetObject(br.DynamicBlockTableRecord, OpenMode.ForRead)).Name
                                    : br.Name;
                                topInserts.Add((layoutName, new CoverageBlockInsertNode(
                                    handleStr, blkName, br.Position.X, br.Position.Y, br.Position.Z,
                                    br.ScaleFactors.X, br.ScaleFactors.Y, br.ScaleFactors.Z, br.Rotation)));
                                if (br.IsDynamicBlock)
                                {
                                    foreach (DynamicBlockReferenceProperty prop in br.DynamicBlockReferencePropertyCollection)
                                    {
                                        dynProps.Add(new DynamicBlockPropertyDto
                                        {
                                            Handle = handleStr,
                                            BlockName = blkName,
                                            PropertyName = prop.PropertyName ?? string.Empty,
                                            Value = prop.Value?.ToString() ?? string.Empty,
                                            UnitType = prop.UnitsType.ToString(),
                                            ReadOnly = prop.ReadOnly,
                                            AllowedValues = prop.GetAllowedValues()?.Select(v => v?.ToString() ?? "").ToList() ?? []
                                        });
                                    }
                                }
                            }
                            else if (ent is Solid3d s3d)
                            {
                                try
                                {
                                    var ext = s3d.GeometricExtents;
                                    var mp = s3d.MassProperties;
                                    geom3d.Add(new Geometry3dSummaryDto
                                    {
                                        Handle = handleStr,
                                        EntityType = "3DSOLID",
                                        Dimensionality = "3D",
                                        CoordinateSystem = "WCS",
                                        BboxMinXyz = [ext.MinPoint.X, ext.MinPoint.Y, ext.MinPoint.Z],
                                        BboxMaxXyz = [ext.MaxPoint.X, ext.MaxPoint.Y, ext.MaxPoint.Z],
                                        Volume = mp.Volume,
                                        TessellationPolicy = "analytic_acis_preserved",
                                        ErrorBound = 1e-6,
                                        AnalyticalModelDistinct = true
                                    });
                                }
                                catch
                                {
                                    // Non-solid / degenerate ACIS bounds skipped safely.
                                }
                            }
                            else if (ent is SubDMesh mesh)
                            {
                                try
                                {
                                    var ext = mesh.GeometricExtents;
                                    geom3d.Add(new Geometry3dSummaryDto
                                    {
                                        Handle = handleStr,
                                        EntityType = "MESH",
                                        Dimensionality = "3D",
                                        CoordinateSystem = "WCS",
                                        BboxMinXyz = [ext.MinPoint.X, ext.MinPoint.Y, ext.MinPoint.Z],
                                        BboxMaxXyz = [ext.MaxPoint.X, ext.MaxPoint.Y, ext.MaxPoint.Z],
                                        TessellationPolicy = "mesh_faces_preserved",
                                        ErrorBound = 1e-4,
                                        AnalyticalModelDistinct = true
                                    });
                                }
                                catch
                                {
                                }
                            }
                            else if (ent is ProxyEntity proxy)
                            {
                                var proxyDxfName = proxy.OriginalDxfName ?? "ACAD_PROXY_ENTITY";
                                var loadedAsmNames = AppDomain.CurrentDomain.GetAssemblies()
                                    .Select(a => a.GetName().Name ?? string.Empty)
                                    .ToArray();
                                string? hostProduct = null;
                                try
                                {
                                    hostProduct = Autodesk.AutoCAD.DatabaseServices.HostApplicationServices.Current?.Product;
                                }
                                catch
                                {
                                }
                                bool rxClassPresent = false;
                                try
                                {
                                    rxClassPresent = Autodesk.AutoCAD.Runtime.SystemObjects.ClassDictionary.Contains(proxyDxfName);
                                }
                                catch
                                {
                                }
                                var (c3dHostActive, enablerActive) = CoverageReportBuilder.ProbeCivil3dAndEnablerRuntime(
                                    proxyDxfName,
                                    loadedAsmNames,
                                    hostProduct,
                                    rxClassPresent);
                                customObjs.Add(CoverageReportBuilder.EvaluateCustomObjectCapability(
                                    handleStr,
                                    proxyDxfName,
                                    civil3dHostActive: c3dHostActive,
                                    enablerInstalled: enablerActive));
                            }
                        }
                    }
                    else if (!btr.IsAnonymous)
                    {
                        var children = new List<CoverageBlockInsertNode>();
                        foreach (ObjectId entId in btr)
                        {
                            if (entId.IsNull || entId.IsErased) continue;
                            if (tr.GetObject(entId, OpenMode.ForRead) is BlockReference nestedBr)
                            {
                                children.Add(new CoverageBlockInsertNode(
                                    nestedBr.Handle.ToString(),
                                    nestedBr.Name,
                                    nestedBr.Position.X,
                                    nestedBr.Position.Y,
                                    nestedBr.Position.Z,
                                    nestedBr.ScaleFactors.X,
                                    nestedBr.ScaleFactors.Y,
                                    nestedBr.ScaleFactors.Z,
                                    nestedBr.Rotation));
                            }
                        }
                        blockGraph[btr.Name] = children;
                    }
                }
                tr.Commit();
            }

            return CoverageReportBuilder.Build(
                sourceHash,
                (int)db.Insunits,
                db.Insunits.ToString(),
                spacesWalked,
                entities,
                blockGraph,
                topInserts,
                xrefs,
                maxDepth,
                maxOccurrences,
                dynProps,
                geom3d,
                customObjs);
        }
        finally
        {
            sideDb?.Dispose();
        }
#else
        string fallbackSha = (!string.IsNullOrWhiteSpace(dwgPath) && File.Exists(dwgPath))
            ? CoverageReportBuilder.ComputeFileSha256(dwgPath)
            : new string('0', 64);
        return CoverageReportBuilder.Build(
            fallbackSha,
            4,
            "Millimeters",
            ["Model"],
            [],
            new Dictionary<string, List<CoverageBlockInsertNode>>(),
            [],
            [],
            maxDepth,
            maxOccurrences);
#endif
    }
}

