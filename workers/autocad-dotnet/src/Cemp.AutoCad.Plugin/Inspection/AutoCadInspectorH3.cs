using System.Collections.Concurrent;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.Inspection;

public static partial class AutoCadInspectorH3
{
    public static AutoCadQueryEntitiesResponse QueryEntities(
        string instanceId,
        AutoCadQueryEntitiesRequest request,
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

        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(
            docId,
            dbmod,
            editCounter,
            (int)db.Insunits);

        if (!string.IsNullOrWhiteSpace(request.ExpectedDrawingStateDigest)
            && !string.Equals(request.ExpectedDrawingStateDigest, currentDigest, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException(
                "STALE_DRAWING_CONTEXT",
                $"Drawing state changed between paginated query calls ({request.ExpectedDrawingStateDigest} -> {currentDigest}).",
                retryable: false);
        }

        var layerSet = BuildStringFilterSet(request.Layer, request.Layers, StringComparer.OrdinalIgnoreCase);
        var typeSet = BuildStringFilterSet(null, request.EntityTypes, StringComparer.OrdinalIgnoreCase);
        var handleSet = BuildHandleFilterSet(request.Handles);

        var countsByType = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var matchedCountsByType = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var entities = new List<AutoCadRichEntityDto>(Math.Min(limit, 256));

        int totalEntities = 0;
        int totalMatched = 0;

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);

            foreach (ObjectId objId in ms)
            {
                if (objId.IsNull || objId.IsErased) continue;
                if (tr.GetObject(objId, OpenMode.ForRead) is not Entity ent) continue;

                totalEntities++;
                AutoCadRichEntityDto dto = ExtractRichEntity(tr, ent);
                countsByType[dto.Type] = countsByType.TryGetValue(dto.Type, out int c) ? c + 1 : 1;

                if (!MatchesFilters(dto, layerSet, typeSet, handleSet, request.Bbox, request.TextContains, request.BlockName))
                {
                    continue;
                }

                matchedCountsByType[dto.Type] = matchedCountsByType.TryGetValue(dto.Type, out int mc) ? mc + 1 : 1;

                int matchedIdx = totalMatched++;
                if (matchedIdx >= offset && entities.Count < limit)
                {
                    entities.Add(dto);
                }
            }

            tr.Commit();
        }

        bool hasMore = offset + entities.Count < totalMatched;
        return new AutoCadQueryEntitiesResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DocumentName = targetDoc.Name ?? string.Empty,
            DocumentPath = string.IsNullOrWhiteSpace(db.Filename) ? null : db.Filename,
            InsunitsCode = (int)db.Insunits,
            InsunitsName = db.Insunits.ToString(),
            DrawingStateDigest = currentDigest,
            Dbmod = dbmod,
            EditCounter = editCounter,
            TotalEntities = totalEntities,
            TotalMatched = totalMatched,
            Offset = offset,
            Limit = limit,
            HasMore = hasMore,
            NextOffset = hasMore ? offset + entities.Count : null,
            CountsByType = countsByType,
            MatchedCountsByType = matchedCountsByType,
            Entities = entities
        };
#else
        string docId = request.DocumentId ?? "doc-simulated-1";
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 4);
        if (!string.IsNullOrWhiteSpace(request.ExpectedDrawingStateDigest)
            && !string.Equals(request.ExpectedDrawingStateDigest, digest, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", "Simulated drawing digest mismatch.");
        }

        return new AutoCadQueryEntitiesResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DocumentName = "simulated.dwg",
            InsunitsCode = 4,
            InsunitsName = "Millimeters",
            DrawingStateDigest = digest,
            TotalEntities = 0,
            TotalMatched = 0,
            Offset = offset,
            Limit = limit,
            HasMore = false,
            Entities = []
        };
#endif
    }

    public static AutoCadAnnotationsAndBlocksResponse InspectAnnotationsAndBlocks(
        string instanceId,
        AutoCadAnnotationsAndBlocksRequest request,
        ConcurrentDictionary<string, long> editCounters)
    {
        int blockOffset = Math.Max(0, request.BlockOffset.GetValueOrDefault(0));
        int blockLimit = Math.Clamp(request.BlockLimit.GetValueOrDefault(200), 1, InspectionConstants.MaxPageSize);
        int layerOffset = Math.Max(0, request.LayerOffset.GetValueOrDefault(0));
        int layerLimit = Math.Clamp(request.LayerLimit.GetValueOrDefault(500), 1, InspectionConstants.MaxPageSize);

#if AUTOCAD_SDK_AVAILABLE
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        var allLayers = new List<AutoCadLayerSummary>();
        var allBlocks = new List<AutoCadBlockDefinitionDto>();
        var annotationCounts = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var layouts = new List<AutoCadLayoutInfoDto>();

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            LayerTable lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
            foreach (ObjectId lid in lt)
            {
                if (tr.GetObject(lid, OpenMode.ForRead) is not LayerTableRecord ltr) continue;
                string ltype = "Continuous";
                if (ltr.LinetypeObjectId != ObjectId.Null && ltr.LinetypeObjectId.IsValid)
                {
                    if (tr.GetObject(ltr.LinetypeObjectId, OpenMode.ForRead) is LinetypeTableRecord lrec)
                    {
                        ltype = lrec.Name;
                    }
                }
                allLayers.Add(new AutoCadLayerSummary
                {
                    Name = ltr.Name,
                    IsOff = ltr.IsOff,
                    IsFrozen = ltr.IsFrozen,
                    IsLocked = ltr.IsLocked,
                    ColorIndex = ltr.Color.ColorIndex,
                    Linetype = ltype,
                    Lineweight = ltr.LineWeight.ToString(),
                    IsPlotted = ltr.IsPlottable
                });
            }

            BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr) continue;
                if (btr.IsLayout) continue;

                var blockCounts = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
                var attdefs = new List<AutoCadAttdefDto>();
                var nested = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

                foreach (ObjectId eid in btr)
                {
                    if (tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                    string tname = ClassifyEntityType(ent);
                    blockCounts[tname] = blockCounts.TryGetValue(tname, out int c) ? c + 1 : 1;

                    if (ent is AttributeDefinition ad)
                    {
                        attdefs.Add(new AutoCadAttdefDto
                        {
                            Tag = ad.Tag,
                            Prompt = ad.Prompt,
                            DefaultValue = ad.TextString,
                            Location = [ad.Position.X, ad.Position.Y, ad.Position.Z]
                        });
                    }
                    else if (ent is BlockReference bref)
                    {
                        BlockTableRecord? targetRec = tr.GetObject(bref.BlockTableRecord, OpenMode.ForRead) as BlockTableRecord;
                        if (targetRec is not null)
                        {
                            nested.Add(targetRec.Name);
                        }
                    }
                }

                allBlocks.Add(new AutoCadBlockDefinitionDto
                {
                    Name = btr.Name,
                    IsAnonymous = btr.IsAnonymous,
                    IsXref = btr.IsFromExternalReference || btr.IsFromOverlayReference,
                    XrefPath = string.IsNullOrWhiteSpace(btr.PathName) ? null : btr.PathName,
                    EntityCount = blockCounts.Values.Sum(),
                    CountsByType = blockCounts,
                    AttributeDefinitions = attdefs,
                    NestedBlockNames = [.. nested.OrderBy(n => n, StringComparer.Ordinal)]
                });
            }

            // Count ModelSpace annotations & complex entities
            BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
            foreach (ObjectId eid in ms)
            {
                if (tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                string tname = ClassifyEntityType(ent);
                if (tname is "TEXT" or "MTEXT" or "INSERT" or "DIMENSION" or "HATCH" or "SPLINE" or "ELLIPSE" or "3DFACE" or "3DPOLY")
                {
                    annotationCounts[tname] = annotationCounts.TryGetValue(tname, out int ac) ? ac + 1 : 1;
                }
            }

            // Read PaperSpace / Model Layouts
            if (db.LayoutDictionaryId != ObjectId.Null)
            {
                DBDictionary layoutDict = (DBDictionary)tr.GetObject(db.LayoutDictionaryId, OpenMode.ForRead);
                foreach (DBDictionaryEntry entry in layoutDict)
                {
                    if (tr.GetObject(entry.Value, OpenMode.ForRead) is not Layout layout) continue;
                    int vpCount = 0;
                    if (layout.BlockTableRecordId != ObjectId.Null)
                    {
                        if (tr.GetObject(layout.BlockTableRecordId, OpenMode.ForRead) is BlockTableRecord lbtr)
                        {
                            foreach (ObjectId leid in lbtr)
                            {
                                if (tr.GetObject(leid, OpenMode.ForRead) is Viewport) vpCount++;
                            }
                        }
                    }

                    layouts.Add(new AutoCadLayoutInfoDto
                    {
                        Name = layout.LayoutName,
                        TabOrder = layout.TabOrder,
                        IsModelType = layout.ModelType,
                        CanonicalMediaName = layout.CanonicalMediaName,
                        PlotConfigurationName = layout.PlotConfigurationName,
                        ViewportCount = vpCount
                    });
                }
            }

            tr.Commit();
        }

        List<List<string>> cycles = DetectBlockCycles(allBlocks);
        List<AutoCadXrefInfoDto> xrefs = InspectXrefsInternal(db);

        return new AutoCadAnnotationsAndBlocksResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DocumentName = targetDoc.Name ?? string.Empty,
            DrawingStateDigest = digest,
            TotalLayers = allLayers.Count,
            Layers = allLayers.OrderBy(l => l.Name, StringComparer.Ordinal).Skip(layerOffset).Take(layerLimit).ToList(),
            TotalBlocks = allBlocks.Count,
            Blocks = allBlocks.OrderBy(b => b.Name, StringComparer.Ordinal).Skip(blockOffset).Take(blockLimit).ToList(),
            CyclicBlockReferences = cycles,
            AnnotationCountsByType = annotationCounts,
            Layouts = layouts.OrderBy(l => l.TabOrder).ToList(),
            Xrefs = xrefs
        };
#else
        return new AutoCadAnnotationsAndBlocksResponse
        {
            InstanceId = instanceId,
            DocumentId = request.DocumentId ?? "doc-simulated-1",
            DocumentName = "simulated.dwg",
            DrawingStateDigest = PreviewTokenHelper.ComputeDrawingStateDigest(request.DocumentId ?? "doc-simulated-1", 0, 0, 4),
            Layers = [],
            Blocks = [],
            CyclicBlockReferences = [],
            Layouts = [],
            Xrefs = []
        };
#endif
    }

    public static List<List<string>> DetectBlockCycles(List<AutoCadBlockDefinitionDto> blocks)
    {
        var map = blocks.ToDictionary(b => b.Name, b => b.NestedBlockNames, StringComparer.OrdinalIgnoreCase);
        var cycles = new List<List<string>>();
        var stack = new List<string>();
        var visited = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        foreach (var b in blocks)
        {
            DfsCycles(b.Name, map, stack, visited, cycles, 0);
        }

        return cycles;
    }

    private static void DfsCycles(
        string current,
        Dictionary<string, List<string>> map,
        List<string> stack,
        HashSet<string> visited,
        List<List<string>> cycles,
        int depth)
    {
        if (depth > 64) return;
        int pos = stack.FindIndex(n => string.Equals(n, current, StringComparison.OrdinalIgnoreCase));
        if (pos >= 0)
        {
            var cycle = stack.Skip(pos).Append(current).ToList();
            cycles.Add(cycle);
            return;
        }
        if (!visited.Add(current) || !map.TryGetValue(current, out var children)) return;

        stack.Add(current);
        foreach (string child in children)
        {
            DfsCycles(child, map, stack, visited, cycles, depth + 1);
        }
        stack.RemoveAt(stack.Count - 1);
    }

#if AUTOCAD_SDK_AVAILABLE
    internal static Document ResolveTargetDocument(string? documentId, bool requireActive)
    {
        DocumentCollection? docMgr = Application.DocumentManager;
        if (docMgr is null)
        {
            throw new HostExecutionException("NO_DOCUMENT_MANAGER", "AutoCAD DocumentManager is not available.");
        }

        Document? activeDoc = docMgr.MdiActiveDocument;
        if (requireActive)
        {
            if (activeDoc is null)
            {
                throw new HostExecutionException("NO_ACTIVE_DOCUMENT", "No active drawing document is open in AutoCAD.");
            }
            if (!string.IsNullOrWhiteSpace(documentId))
            {
                string activeId = AutoCadDrawingSession.ComputeDocumentId(activeDoc, activeDoc.Database);
                if (!string.Equals(activeId, documentId, StringComparison.OrdinalIgnoreCase))
                {
                    throw new HostExecutionException("ACTIVE_DOCUMENT_CHANGED", $"Target '{documentId}' is not active '{activeId}'.");
                }
            }
            return activeDoc;
        }

        if (!string.IsNullOrWhiteSpace(documentId))
        {
            foreach (Document? d in docMgr)
            {
                if (d is not null && !d.IsDisposed
                    && string.Equals(AutoCadDrawingSession.ComputeDocumentId(d, d.Database), documentId, StringComparison.OrdinalIgnoreCase))
                {
                    return d;
                }
            }
            throw new HostExecutionException("DOCUMENT_NOT_FOUND", $"Document '{documentId}' was not found.");
        }

        return activeDoc ?? throw new HostExecutionException("NO_ACTIVE_DOCUMENT", "No active drawing document is open.");
    }

    internal static int ReadDbmod(bool isActive)
    {
        try
        {
            return isActive ? Convert.ToInt32(Application.GetSystemVariable("DBMOD")) : 0;
        }
        catch
        {
            return 0;
        }
    }

    internal static List<AutoCadXrefInfoDto> InspectXrefsInternal(Database db)
    {
        var list = new List<AutoCadXrefInfoDto>();
        try
        {
            XrefGraph graph = db.GetHostDwgXrefGraph(true);
            for (int i = 0; i < graph.NumNodes; i++)
            {
                if (graph.GetXrefNode(i) is not XrefGraphNode node || (node.IsNested && i == 0)) continue;
                if (node.Database is not null && ReferenceEquals(node.Database, db)) continue;
                string path = node.BlockTableRecordId.IsValid ? GetXrefPath(db, node.BlockTableRecordId) : string.Empty;
                list.Add(new AutoCadXrefInfoDto
                {
                    Name = node.Name ?? string.Empty,
                    Path = path,
                    Status = node.XrefStatus.ToString(),
                    IsResolved = node.XrefStatus == XrefStatus.Resolved,
                    IsNested = node.IsNested
                });
            }
        }
        catch
        {
            // Host drawing may have no xrefs
        }
        return list;
    }

    private static string GetXrefPath(Database db, ObjectId btrId)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        return tr.GetObject(btrId, OpenMode.ForRead) is BlockTableRecord btr ? btr.PathName ?? string.Empty : string.Empty;
    }

    private static string ClassifyEntityType(Entity ent) => ent switch
    {
        Line => "LINE",
        Circle => "CIRCLE",
        Arc => "ARC",
        Polyline => "LWPOLYLINE",
        Polyline3d => "3DPOLY",
        AttributeDefinition => "ATTDEF",
        DBText => "TEXT",
        MText => "MTEXT",
        Table => "ACAD_TABLE",
        BlockReference => "INSERT",
        Dimension => "DIMENSION",
        Hatch => "HATCH",
        Spline => "SPLINE",
        Ellipse => "ELLIPSE",
        Face => "3DFACE",
        DBPoint => "POINT",
        Wipeout => "WIPEOUT",
        MLeader => "MLEADER",
        Leader => "LEADER",
        _ => ent.GetRXClass()?.DxfName?.ToUpperInvariant() ?? ent.GetType().Name.ToUpperInvariant()
    };

    private static AutoCadRichEntityDto ExtractRichEntity(Transaction tr, Entity ent)
    {
        string handle = ent.Handle.ToString();
        string layer = string.IsNullOrEmpty(ent.Layer) ? "0" : ent.Layer;
        short? color = ent.Color.IsByLayer ? null : ent.Color.ColorIndex;
        string tname = ClassifyEntityType(ent);

        double[]? bboxMin = null;
        double[]? bboxMax = null;
        try
        {
            Extents3d ext = ent.GeometricExtents;
            bboxMin = [ext.MinPoint.X, ext.MinPoint.Y, ext.MinPoint.Z];
            bboxMax = [ext.MaxPoint.X, ext.MaxPoint.Y, ext.MaxPoint.Z];
        }
        catch
        {
            // Some empty or proxy entities do not define GeometricExtents
        }

        var dto = new AutoCadRichEntityDto
        {
            Handle = handle,
            Type = tname,
            Layer = layer,
            ColorIndex = color,
            BboxMin = bboxMin,
            BboxMax = bboxMax
        };

        switch (ent)
        {
            case Line ln:
                dto.Line = new RawLineEntityDto
                {
                    Start = [ln.StartPoint.X, ln.StartPoint.Y, ln.StartPoint.Z],
                    End = [ln.EndPoint.X, ln.EndPoint.Y, ln.EndPoint.Z]
                };
                break;

            case Circle cir:
                dto.CoordinateSpace = IsWcsNormal(cir.Normal) ? "WCS" : "OCS";
                dto.Circle = new RawCircleEntityDto
                {
                    Center = [cir.Center.X, cir.Center.Y, cir.Center.Z],
                    Radius = cir.Radius,
                    Normal = [cir.Normal.X, cir.Normal.Y, cir.Normal.Z]
                };
                break;

            case Arc arc:
                dto.CoordinateSpace = IsWcsNormal(arc.Normal) ? "WCS" : "OCS";
                dto.Arc = new RawArcEntityDto
                {
                    Center = [arc.Center.X, arc.Center.Y, arc.Center.Z],
                    Radius = arc.Radius,
                    StartAngleRad = arc.StartAngle,
                    EndAngleRad = arc.EndAngle,
                    StartPoint = [arc.StartPoint.X, arc.StartPoint.Y, arc.StartPoint.Z],
                    EndPoint = [arc.EndPoint.X, arc.EndPoint.Y, arc.EndPoint.Z],
                    Normal = [arc.Normal.X, arc.Normal.Y, arc.Normal.Z]
                };
                break;

            case Polyline pl:
            {
                dto.CoordinateSpace = IsWcsNormal(pl.Normal) ? "WCS" : "OCS";
                var verts = new List<RawPolylineVertexDto>(pl.NumberOfVertices);
                for (int i = 0; i < pl.NumberOfVertices; i++)
                {
                    Point2d pt = pl.GetPoint2dAt(i);
                    verts.Add(new RawPolylineVertexDto { X = pt.X, Y = pt.Y, Bulge = pl.GetBulgeAt(i) });
                }
                dto.Polyline = new RawPolylineEntityDto
                {
                    Vertices = verts,
                    IsClosed = pl.Closed,
                    Elevation = pl.Elevation,
                    ConstantWidth = pl.ConstantWidth,
                    Normal = [pl.Normal.X, pl.Normal.Y, pl.Normal.Z]
                };
                break;
            }

            case Polyline3d p3d:
            {
                var verts = new List<double[]>();
                foreach (ObjectId vid in p3d)
                {
                    if (tr.GetObject(vid, OpenMode.ForRead) is PolylineVertex3d v3)
                    {
                        verts.Add([v3.Position.X, v3.Position.Y, v3.Position.Z]);
                    }
                }
                dto.Polyline3d = new RawPolyline3dEntityDto
                {
                    Vertices = verts,
                    IsClosed = p3d.Closed,
                    PolyType = p3d.PolyType.ToString()
                };
                break;
            }

            case DBText txt:
                dto.CoordinateSpace = IsWcsNormal(txt.Normal) ? "WCS" : "OCS";
                dto.Text = new RawTextEntityDto
                {
                    Value = txt.TextString ?? string.Empty,
                    Location = [txt.Position.X, txt.Position.Y, txt.Position.Z],
                    AlignmentPoint = [txt.AlignmentPoint.X, txt.AlignmentPoint.Y, txt.AlignmentPoint.Z],
                    Height = txt.Height,
                    RotationDeg = txt.Rotation * (180.0 / Math.PI),
                    Style = txt.TextStyleName ?? "STANDARD",
                    Normal = [txt.Normal.X, txt.Normal.Y, txt.Normal.Z]
                };
                break;

            case MText mt:
                dto.CoordinateSpace = IsWcsNormal(mt.Normal) ? "WCS" : "OCS";
                dto.MText = new RawMTextEntityDto
                {
                    RawText = mt.Contents ?? string.Empty,
                    PlainText = mt.Text ?? string.Empty,
                    Location = [mt.Location.X, mt.Location.Y, mt.Location.Z],
                    Height = mt.TextHeight,
                    Width = mt.Width,
                    RotationRad = mt.Rotation,
                    Attachment = mt.Attachment.ToString(),
                    Style = mt.TextStyleName ?? "STANDARD",
                    Normal = [mt.Normal.X, mt.Normal.Y, mt.Normal.Z]
                };
                break;

            case Table:
            case Wipeout:
            case MLeader:
            case Leader:
                dto.CoordinateSpace = "WCS";
                break;

            case BlockReference bref:
            {
                dto.CoordinateSpace = IsWcsNormal(bref.Normal) ? "WCS" : "OCS";
                string bname = bref.Name;
                try
                {
                    if (tr.GetObject(bref.BlockTableRecord, OpenMode.ForRead) is BlockTableRecord btr)
                    {
                        bname = btr.Name;
                    }
                }
                catch { }
                var atts = new List<RawAttributeDto>();
                foreach (ObjectId attId in bref.AttributeCollection)
                {
                    if (tr.GetObject(attId, OpenMode.ForRead) is AttributeReference ar)
                    {
                        atts.Add(new RawAttributeDto
                        {
                            Tag = ar.Tag ?? string.Empty,
                            Value = ar.TextString ?? string.Empty,
                            Location = [ar.Position.X, ar.Position.Y, ar.Position.Z],
                            Height = ar.Height
                        });
                    }
                }
                dto.Insert = new RawBlockInsertDto
                {
                    BlockName = bname,
                    InsertionPoint = [bref.Position.X, bref.Position.Y, bref.Position.Z],
                    Scale = [bref.ScaleFactors.X, bref.ScaleFactors.Y, bref.ScaleFactors.Z],
                    RotationDeg = bref.Rotation * (180.0 / Math.PI),
                    Normal = [bref.Normal.X, bref.Normal.Y, bref.Normal.Z],
                    Attributes = atts
                };
                break;
            }

            case Dimension dim:
            {
                dto.CoordinateSpace = IsWcsNormal(dim.Normal) ? "WCS" : "OCS";
                string subtype = dim switch
                {
                    RadialDimension => "radial",
                    DiametricDimension => "diameter",
                    ArcDimension => "arc_length",
                    Point3AngularDimension => "angular_3point",
                    LineAngularDimension2 => "angular_2line",
                    OrdinateDimension ord => ord.UsingXAxis ? "ordinate_x" : "ordinate_y",
                    _ => "linear_or_aligned"
                };
                string? ov = string.IsNullOrWhiteSpace(dim.DimensionText) || dim.DimensionText.Trim() == "<>"
                    ? null
                    : dim.DimensionText;
                var defPts = new List<double[]>();
                if (dim is AlignedDimension al)
                {
                    defPts.Add([al.XLine1Point.X, al.XLine1Point.Y, al.XLine1Point.Z]);
                    defPts.Add([al.XLine2Point.X, al.XLine2Point.Y, al.XLine2Point.Z]);
                }
                else if (dim is RotatedDimension rot)
                {
                    defPts.Add([rot.XLine1Point.X, rot.XLine1Point.Y, rot.XLine1Point.Z]);
                    defPts.Add([rot.XLine2Point.X, rot.XLine2Point.Y, rot.XLine2Point.Z]);
                }
                else if (dim is RadialDimension rd)
                {
                    defPts.Add([rd.Center.X, rd.Center.Y, rd.Center.Z]);
                    defPts.Add([rd.ChordPoint.X, rd.ChordPoint.Y, rd.ChordPoint.Z]);
                }
                else if (dim is DiametricDimension dd)
                {
                    defPts.Add([dd.ChordPoint.X, dd.ChordPoint.Y, dd.ChordPoint.Z]);
                    defPts.Add([dd.FarChordPoint.X, dd.FarChordPoint.Y, dd.FarChordPoint.Z]);
                }
                else if (dim is Point3AngularDimension p3)
                {
                    defPts.Add([p3.CenterPoint.X, p3.CenterPoint.Y, p3.CenterPoint.Z]);
                    defPts.Add([p3.XLine1Point.X, p3.XLine1Point.Y, p3.XLine1Point.Z]);
                    defPts.Add([p3.XLine2Point.X, p3.XLine2Point.Y, p3.XLine2Point.Z]);
                }
                else if (dim is LineAngularDimension2 la)
                {
                    defPts.Add([la.XLine1Start.X, la.XLine1Start.Y, la.XLine1Start.Z]);
                    defPts.Add([la.XLine1End.X, la.XLine1End.Y, la.XLine1End.Z]);
                    defPts.Add([la.XLine2Start.X, la.XLine2Start.Y, la.XLine2Start.Z]);
                    defPts.Add([la.XLine2End.X, la.XLine2End.Y, la.XLine2End.Z]);
                }
                else if (dim is OrdinateDimension od)
                {
                    defPts.Add([od.Origin.X, od.Origin.Y, od.Origin.Z]);
                    defPts.Add([od.DefiningPoint.X, od.DefiningPoint.Y, od.DefiningPoint.Z]);
                    defPts.Add([od.LeaderEndPoint.X, od.LeaderEndPoint.Y, od.LeaderEndPoint.Z]);
                }
                else if (dim is ArcDimension ad)
                {
                    defPts.Add([ad.CenterPoint.X, ad.CenterPoint.Y, ad.CenterPoint.Z]);
                    defPts.Add([ad.XLine1Point.X, ad.XLine1Point.Y, ad.XLine1Point.Z]);
                    defPts.Add([ad.XLine2Point.X, ad.XLine2Point.Y, ad.XLine2Point.Z]);
                }

                dto.Dimension = new RawDimensionEntityDto
                {
                    Subtype = subtype,
                    ActualMeasurement = dim.Measurement,
                    OverrideText = ov,
                    IsTextOverridden = ov is not null,
                    TextPosition = [dim.TextPosition.X, dim.TextPosition.Y, dim.TextPosition.Z],
                    DefinitionPoints = defPts,
                    DimensionStyle = dim.DimensionStyleName ?? "STANDARD",
                    Normal = [dim.Normal.X, dim.Normal.Y, dim.Normal.Z]
                };
                break;
            }

            case Hatch h:
            {
                dto.CoordinateSpace = IsWcsNormal(h.Normal) ? "WCS" : "OCS";
                double? area = null;
                try { area = h.Area; } catch { }
                dto.Hatch = new RawHatchEntityDto
                {
                    PatternName = h.PatternName ?? string.Empty,
                    SolidFill = h.IsSolidFill,
                    Associative = h.Associative,
                    PatternAngleDeg = h.PatternAngle * (180.0 / Math.PI),
                    PatternScale = h.PatternScale,
                    Elevation = h.Elevation,
                    LoopCount = h.NumberOfLoops,
                    Area = area,
                    Normal = [h.Normal.X, h.Normal.Y, h.Normal.Z]
                };
                break;
            }

            case Spline sp:
            {
                var ctrl = new List<double[]>(sp.NumControlPoints);
                for (int i = 0; i < sp.NumControlPoints; i++)
                {
                    Point3d p = sp.GetControlPointAt(i);
                    ctrl.Add([p.X, p.Y, p.Z]);
                }
                var fit = new List<double[]>(sp.NumFitPoints);
                for (int i = 0; i < sp.NumFitPoints; i++)
                {
                    Point3d p = sp.GetFitPointAt(i);
                    fit.Add([p.X, p.Y, p.Z]);
                }
                NurbsData nd = sp.NurbsData;
                dto.Spline = new RawSplineEntityDto
                {
                    Degree = sp.Degree,
                    IsClosed = sp.Closed,
                    IsPeriodic = sp.IsPeriodic,
                    IsRational = sp.IsRational,
                    ControlPoints = ctrl,
                    FitPoints = fit,
                    Knots = [.. nd.GetKnots().Cast<double>()]
                };
                break;
            }

            case Ellipse el:
                dto.CoordinateSpace = IsWcsNormal(el.Normal) ? "WCS" : "OCS";
                dto.Ellipse = new RawEllipseEntityDto
                {
                    Center = [el.Center.X, el.Center.Y, el.Center.Z],
                    MajorAxis = [el.MajorAxis.X, el.MajorAxis.Y, el.MajorAxis.Z],
                    RadiusRatio = el.RadiusRatio,
                    StartAngle = el.StartAngle,
                    EndAngle = el.EndAngle,
                    IsClosed = el.Closed,
                    Normal = [el.Normal.X, el.Normal.Y, el.Normal.Z]
                };
                break;

            case Face face:
            {
                var corners = new List<double[]>(4);
                for (short i = 0; i < 4; i++)
                {
                    Point3d c = face.GetVertexAt(i);
                    corners.Add([c.X, c.Y, c.Z]);
                }
                dto.Face3d = new RawFace3dEntityDto { Corners = corners };
                break;
            }

            case DBPoint pt:
                dto.Point = [pt.Position.X, pt.Position.Y, pt.Position.Z];
                break;

            case Ray ray:
                dto.Ray = new RawRayXlineEntityDto
                {
                    BasePoint = [ray.BasePoint.X, ray.BasePoint.Y, ray.BasePoint.Z],
                    DirectionVector = [ray.UnitDir.X, ray.UnitDir.Y, ray.UnitDir.Z]
                };
                break;

            case Xline xl:
                dto.Xline = new RawRayXlineEntityDto
                {
                    BasePoint = [xl.BasePoint.X, xl.BasePoint.Y, xl.BasePoint.Z],
                    DirectionVector = [xl.UnitDir.X, xl.UnitDir.Y, xl.UnitDir.Z]
                };
                break;

            case Solid sol:
            {
                dto.CoordinateSpace = IsWcsNormal(sol.Normal) ? "WCS" : "OCS";
                var c0 = sol.GetPointAt(0);
                var c1 = sol.GetPointAt(1);
                var c2r = sol.GetPointAt(2);
                var c3r = sol.GetPointAt(3);
                List<double[]> corners = c2r.DistanceTo(c3r) <= 1e-9
                    ? [[c0.X, c0.Y, c0.Z], [c1.X, c1.Y, c1.Z], [c2r.X, c2r.Y, c2r.Z]]
                    : [[c0.X, c0.Y, c0.Z], [c1.X, c1.Y, c1.Z], [c3r.X, c3r.Y, c3r.Z], [c2r.X, c2r.Y, c2r.Z]];
                dto.Solid2d = new RawSolid2dEntityDto
                {
                    Corners = corners,
                    Thickness = sol.Thickness,
                    Normal = [sol.Normal.X, sol.Normal.Y, sol.Normal.Z]
                };
                break;
            }

            case Region reg:
                dto.CoordinateSpace = IsWcsNormal(reg.Normal) ? "WCS" : "OCS";
                dto.Region2d = new RawRegion2dEntityDto
                {
                    Area = reg.Area,
                    Perimeter = reg.Perimeter,
                    Normal = [reg.Normal.X, reg.Normal.Y, reg.Normal.Z]
                };
                break;

            default:
                dto.UnsupportedReason = $"Entity type '{tname}' is reported transparently without silent flattening.";
                break;
        }

        return dto;
    }

    private static bool IsWcsNormal(Vector3d n) =>
        Math.Abs(n.X) <= 1e-6 && Math.Abs(n.Y) <= 1e-6 && Math.Abs(n.Z - 1.0) <= 1e-6;
#endif

    private static HashSet<string>? BuildStringFilterSet(string? single, List<string>? many, StringComparer cmp)
    {
        var set = new HashSet<string>(cmp);
        if (!string.IsNullOrWhiteSpace(single)) set.Add(single);
        if (many is not null)
        {
            foreach (string s in many)
            {
                if (!string.IsNullOrWhiteSpace(s)) set.Add(s);
            }
        }
        return set.Count == 0 ? null : set;
    }

    private static HashSet<string>? BuildHandleFilterSet(List<string>? handles)
    {
        if (handles is null || handles.Count == 0) return null;
        var set = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (string h in handles)
        {
            string trimmed = h.Trim();
            if (trimmed.StartsWith("0x", StringComparison.OrdinalIgnoreCase)) trimmed = trimmed[2..];
            if (!string.IsNullOrEmpty(trimmed)) set.Add(trimmed);
        }
        return set.Count == 0 ? null : set;
    }

    private static bool MatchesFilters(
        AutoCadRichEntityDto dto,
        HashSet<string>? layers,
        HashSet<string>? types,
        HashSet<string>? handles,
        AutoCadBboxFilterDto? bbox,
        string? textContains,
        string? blockName)
    {
        if (layers is not null && !layers.Contains(dto.Layer)) return false;
        if (types is not null && !types.Contains(dto.Type)) return false;
        if (handles is not null && !handles.Contains(dto.Handle)) return false;
        if (bbox is not null)
        {
            if (dto.BboxMin is null || dto.BboxMax is null) return false;
            if (dto.BboxMin[0] > bbox.MaxX || dto.BboxMax[0] < bbox.MinX ||
                dto.BboxMin[1] > bbox.MaxY || dto.BboxMax[1] < bbox.MinY)
            {
                return false;
            }
            if (bbox.MinZ.HasValue && dto.BboxMax[2] < bbox.MinZ.Value) return false;
            if (bbox.MaxZ.HasValue && dto.BboxMin[2] > bbox.MaxZ.Value) return false;
        }
        if (!string.IsNullOrEmpty(blockName) && !string.Equals(dto.Insert?.BlockName, blockName, StringComparison.OrdinalIgnoreCase))
        {
            return false;
        }
        if (!string.IsNullOrEmpty(textContains))
        {
            string hay = $"{dto.Text?.Value} {dto.MText?.RawText} {dto.MText?.PlainText} {dto.Dimension?.OverrideText} " +
                         string.Join(' ', dto.Insert?.Attributes.Select(a => $"{a.Tag} {a.Value}") ?? []);
            if (!hay.Contains(textContains, StringComparison.OrdinalIgnoreCase)) return false;
        }
        return true;
    }
}
