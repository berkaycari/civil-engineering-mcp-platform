using System.Collections.Concurrent;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Mutation;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
#endif

namespace Cemp.AutoCad.Plugin.Inspection;

public static partial class AutoCadInspectorH3
{
#if AUTOCAD_SDK_AVAILABLE
    private static AutoCadMeasureAndAnalyzeResponse MeasureBlockAttributeExtractBom(
        string instanceId,
        AutoCadMeasureAndAnalyzeRequest request,
        ConcurrentDictionary<string, long> editCounters)
    {
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        HashSet<string>? blockFilter = request.BlockNames is { Count: > 0 }
            ? request.BlockNames.ToHashSet(StringComparer.OrdinalIgnoreCase)
            : null;
        HashSet<string>? layerFilter = request.LayerFilter is { Count: > 0 }
            ? request.LayerFilter.ToHashSet(StringComparer.OrdinalIgnoreCase)
            : null;
        string targetSpace = request.Space ?? "Model";
        bool includeNested = request.IncludeNestedBlocks ?? false;
        var instances = new List<AutoCadExtractedBlockInstanceDto>();

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord spaceRec || !spaceRec.IsLayout) continue;
                bool isModel = string.Equals(spaceRec.Name, BlockTableRecord.ModelSpace, StringComparison.OrdinalIgnoreCase);
                if (targetSpace == "Model" && !isModel) continue;
                if (targetSpace == "PaperSpace" && isModel) continue;

                string spaceLabel = isModel ? "Model" : GetLayoutDisplayName(tr, spaceRec);
                CollectBlockInstancesFromBtr(tr, spaceRec, spaceLabel, blockFilter, layerFilter, includeNested, 0, instances);
            }
            tr.Commit();
        }

        List<string> groupTags = request.GroupByAttributeTags ?? [];
        var groups = new Dictionary<string, AutoCadBomGroupRowDto>(StringComparer.OrdinalIgnoreCase);
        foreach (var inst in instances)
        {
            var groupAttrs = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            var keyParts = new List<string> { inst.BlockName };
            foreach (string tag in groupTags)
            {
                string val = inst.Attributes.TryGetValue(tag, out string? v) ? v : string.Empty;
                groupAttrs[tag] = val;
                keyParts.Add($"{tag}={val}");
            }
            string gk = string.Join("|", keyParts);
            if (!groups.TryGetValue(gk, out var row))
            {
                row = new AutoCadBomGroupRowDto
                {
                    BlockName = inst.BlockName,
                    GroupAttributes = groupAttrs,
                    Count = 0,
                    SampleHandles = []
                };
                groups[gk] = row;
            }
            row.Count++;
            if (row.SampleHandles.Count < 10) row.SampleHandles.Add(inst.Handle);
        }

        return new AutoCadMeasureAndAnalyzeResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = currentDigest,
            InsunitsCode = (int)db.Insunits,
            Action = request.Action,
            AnalyzedHandles = instances.Select(i => i.Handle).ToList(),
            TotalInstances = instances.Count,
            Instances = instances,
            AggregatedBomRows = groups.Values.OrderBy(r => r.BlockName, StringComparer.OrdinalIgnoreCase).ToList()
        };
    }

    private static void CollectBlockInstancesFromBtr(
        Transaction tr,
        BlockTableRecord container,
        string spaceLabel,
        HashSet<string>? blockFilter,
        HashSet<string>? layerFilter,
        bool includeNested,
        int depth,
        List<AutoCadExtractedBlockInstanceDto> output)
    {
        if (depth > 32) return;
        foreach (ObjectId eid in container)
        {
            if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not BlockReference bref) continue;
            if (bref.BlockTableRecord.IsNull || tr.GetObject(bref.BlockTableRecord, OpenMode.ForRead) is not BlockTableRecord bdef) continue;
            if (bdef.IsAnonymous || bdef.IsFromExternalReference) continue;

            string bname = bdef.Name;
            bool matchBlock = blockFilter is null || blockFilter.Contains(bname);
            bool matchLayer = layerFilter is null || layerFilter.Contains(bref.Layer);
            if (matchBlock && matchLayer)
            {
                var attrs = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                foreach (ObjectId aid in bref.AttributeCollection)
                {
                    if (!aid.IsNull && !aid.IsErased && tr.GetObject(aid, OpenMode.ForRead) is AttributeReference ar)
                    {
                        attrs[ar.Tag] = ar.TextString ?? string.Empty;
                    }
                }
                output.Add(new AutoCadExtractedBlockInstanceDto
                {
                    Handle = bref.Handle.ToString(),
                    BlockName = bname,
                    Layer = bref.Layer,
                    Space = spaceLabel,
                    InsertionPoint = [bref.Position.X, bref.Position.Y, bref.Position.Z],
                    Scale = [bref.ScaleFactors.X, bref.ScaleFactors.Y, bref.ScaleFactors.Z],
                    RotationDeg = bref.Rotation * (180.0 / Math.PI),
                    Attributes = attrs
                });
            }

            if (includeNested)
            {
                CollectBlockInstancesFromBtr(tr, bdef, spaceLabel, blockFilter, layerFilter, true, depth + 1, output);
            }
        }
    }

    private static string GetLayoutDisplayName(Transaction tr, BlockTableRecord layoutBtr)
    {
        if (!layoutBtr.LayoutId.IsNull && tr.GetObject(layoutBtr.LayoutId, OpenMode.ForRead) is Layout layout)
        {
            return layout.LayoutName;
        }
        return layoutBtr.Name;
    }

    private static AutoCadQaAndCompareResponse QaLayerUsageAndOrphanAudit(
        string instanceId,
        AutoCadQaAndCompareRequest request,
        ConcurrentDictionary<string, long> editCounters,
        int limit)
    {
        Document targetDoc = ResolveTargetDocument(request.DocumentId, requireActive: false);
        Database db = targetDoc.Database;
        string docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
        bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = ReadDbmod(isActive);
        long editCounter = editCounters.GetOrAdd(docId, 0L);
        string currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

        var layerMap = new Dictionary<string, AutoCadLayerUsageRecordDto>(StringComparer.OrdinalIgnoreCase);
        var layerIdToName = new Dictionary<ObjectId, string>();
        var purgeableIds = new ObjectIdCollection();
        int totalModelspace = 0;

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
            foreach (ObjectId lid in lt)
            {
                if (tr.GetObject(lid, OpenMode.ForRead) is not LayerTableRecord ltr) continue;
                layerIdToName[lid] = ltr.Name;
                purgeableIds.Add(lid);
                layerMap[ltr.Name] = new AutoCadLayerUsageRecordDto
                {
                    Name = ltr.Name,
                    IsLocked = ltr.IsLocked,
                    IsFrozen = ltr.IsFrozen,
                    IsOff = ltr.IsOff,
                    IsPlotted = ltr.IsPlottable
                };
            }

            db.Purge(purgeableIds);
            var purgeableSet = new HashSet<ObjectId>();
            foreach (ObjectId pid in purgeableIds) purgeableSet.Add(pid);
            foreach (var kv in layerIdToName)
            {
                if (purgeableSet.Contains(kv.Key)) layerMap[kv.Value].IsPurgeable = true;
            }

            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            foreach (ObjectId bid in bt)
            {
                if (tr.GetObject(bid, OpenMode.ForRead) is not BlockTableRecord btr) continue;
                bool isModel = string.Equals(btr.Name, BlockTableRecord.ModelSpace, StringComparison.OrdinalIgnoreCase);
                bool isLayout = btr.IsLayout;

                foreach (ObjectId eid in btr)
                {
                    if (eid.IsNull || eid.IsErased || tr.GetObject(eid, OpenMode.ForRead) is not Entity ent) continue;
                    if (!layerMap.TryGetValue(ent.Layer, out var rec)) continue;
                    if (isModel)
                    {
                        rec.ModelspaceCount++;
                        totalModelspace++;
                    }
                    else if (isLayout)
                    {
                        rec.PaperspaceCount++;
                    }
                    else
                    {
                        rec.BlockDefCount++;
                        if (!rec.ReferencingBlocks.Contains(btr.Name, StringComparer.OrdinalIgnoreCase))
                        {
                            rec.ReferencingBlocks.Add(btr.Name);
                        }
                    }
                }
            }
            tr.Commit();
        }

        var emptyPurgeable = new List<string>();
        var emptyBlockRef = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase);
        var rows = new List<AutoCadLayerUsageRecordDto>();

        foreach (var rec in layerMap.Values.OrderBy(r => r.Name, StringComparer.OrdinalIgnoreCase))
        {
            if (rec.ModelspaceCount == 0 && rec.PaperspaceCount == 0 && rec.BlockDefCount == 0 && rec.IsPurgeable)
            {
                emptyPurgeable.Add(rec.Name);
            }
            else if (rec.ModelspaceCount == 0 && rec.PaperspaceCount == 0 && rec.BlockDefCount > 0)
            {
                emptyBlockRef[rec.Name] = rec.ReferencingBlocks;
            }

            if (request.IncludeEmptyOnly == true && (rec.ModelspaceCount + rec.PaperspaceCount + rec.BlockDefCount) > 0)
            {
                continue;
            }
            if (rows.Count < limit)
            {
                rows.Add(rec);
            }
        }

        return new AutoCadQaAndCompareResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            DrawingStateDigest = currentDigest,
            InsunitsCode = (int)db.Insunits,
            Action = request.Action,
            EvaluatedEntities = totalModelspace,
            TotalFindings = emptyPurgeable.Count,
            IsClean = emptyPurgeable.Count == 0,
            TotalLayers = layerMap.Count,
            TotalModelspaceEntities = totalModelspace,
            EmptyPurgeableLayers = emptyPurgeable,
            EmptyBlockReferencedLayers = emptyBlockRef,
            LayerUsage = rows
        };
    }
#endif
}
