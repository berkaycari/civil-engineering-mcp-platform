using System.Collections.Concurrent;
using System.Security.Cryptography;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Plugin.DocumentLifecycle;
using Cemp.AutoCad.Plugin.Inspection;
using Cemp.AutoCad.Plugin.Mutation;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
#endif

namespace Cemp.AutoCad.Plugin;

public sealed class AutoCadDrawingSession : IDrawingSession, IDisposable
{
    private readonly string _instanceId;
    private readonly byte[] _signingKey = RandomNumberGenerator.GetBytes(32);
    private readonly ConcurrentDictionary<string, long> _editCounters = new(StringComparer.Ordinal);
    private readonly HashSet<string> _consumedNonces = new(StringComparer.Ordinal);
#if AUTOCAD_SDK_AVAILABLE
    private readonly HashSet<nint> _hookedDatabases = [];
#endif

    public AutoCadDrawingSession(string instanceId)
    {
        _instanceId = instanceId;
#if AUTOCAD_SDK_AVAILABLE
        AttachDocumentManagerEvents();
#endif
    }

    public string InstanceId => _instanceId;

    public DocumentListResponse ListDocuments()
    {
#if AUTOCAD_SDK_AVAILABLE
        DocumentCollection? docMgr = Application.DocumentManager;
        if (docMgr is null)
        {
            return new DocumentListResponse
            {
                InstanceId = _instanceId,
                ActiveDocumentId = null,
                Documents = []
            };
        }

        Document? activeDoc = docMgr.MdiActiveDocument;
        string? activeDocId = null;
        var list = new List<AutoCadDocumentSummary>();

        foreach (Document? doc in docMgr)
        {
            if (doc is null || doc.IsDisposed)
            {
                continue;
            }

            Database db = doc.Database;
            EnsureDatabaseHooked(db);

            string docId = ComputeDocumentId(doc, db);
            bool isActive = ReferenceEquals(doc, activeDoc);
            if (isActive)
            {
                activeDocId = docId;
            }

            int dbmod = 0;
            try
            {
                if (isActive)
                {
                    dbmod = Convert.ToInt32(Application.GetSystemVariable("DBMOD"));
                }
            }
            catch
            {
                dbmod = 0;
            }

            string? fullPath = string.IsNullOrWhiteSpace(db.Filename) ? null : db.Filename;
            long editCounter = _editCounters.GetOrAdd(docId, 0L);

            list.Add(new AutoCadDocumentSummary
            {
                DocumentId = docId,
                Name = doc.Name ?? string.Empty,
                FullPath = fullPath,
                IsActive = isActive,
                IsReadOnly = doc.IsReadOnly,
                InsunitsCode = (int)db.Insunits,
                InsunitsName = db.Insunits.ToString(),
                Dbmod = dbmod,
                EditCounter = editCounter,
                IsQuiescent = string.IsNullOrEmpty(doc.CommandInProgress),
                CommandInProgress = doc.CommandInProgress ?? string.Empty
            });
        }

        return new DocumentListResponse
        {
            InstanceId = _instanceId,
            ActiveDocumentId = activeDocId,
            Documents = list
        };
#else
        return new DocumentListResponse
        {
            InstanceId = _instanceId,
            ActiveDocumentId = null,
            Documents = []
        };
#endif
    }

    public DrawingInspectResponse InspectDrawing(DrawingInspectRequest request)
    {
        return AutoCadInspector.Inspect(_instanceId, request, _editCounters);
    }

    public DrawingPreviewResponse PreviewChanges(DrawingPreviewRequest request)
    {
        return AutoCadDrawingMutator.PreviewChanges(_instanceId, request, _editCounters, _signingKey);
    }

    public DrawingApplyResponse ApplyChanges(DrawingApplyRequest request)
    {
        return AutoCadDrawingMutator.ApplyChanges(_instanceId, request, _editCounters, _signingKey);
    }

    public ExportDxfCopyResponse ExportDxfCopy(ExportDxfCopyRequest request)
    {
        return AutoCadDrawingMutator.ExportDxfCopy(_instanceId, request);
    }

    public AutoCadQueryEntitiesResponse QueryEntities(AutoCadQueryEntitiesRequest request)
    {
        return AutoCadInspectorH3.QueryEntities(_instanceId, request, _editCounters);
    }

    public AutoCadAnnotationsAndBlocksResponse InspectAnnotationsAndBlocks(AutoCadAnnotationsAndBlocksRequest request)
    {
        return AutoCadInspectorH3.InspectAnnotationsAndBlocks(_instanceId, request, _editCounters);
    }

    public AutoCadEditPreviewResponse PreviewEdit(AutoCadEditPreviewRequest request)
    {
        return AutoCadMutatorH3.PreviewEdit(_instanceId, request, _editCounters, _signingKey);
    }

    public AutoCadEditApplyResponse ApplyEdit(AutoCadEditApplyRequest request)
    {
        return AutoCadMutatorH3.ApplyEdit(_instanceId, request, _editCounters, _signingKey, _consumedNonces);
    }

    public AutoCadDocumentPreviewResponse PreviewDocumentLifecycle(AutoCadDocumentLifecycleRequest request)
    {
        return AutoCadDocumentLifecycleManager.Preview(_instanceId, request, _editCounters, _signingKey);
    }

    public AutoCadDocumentApplyResponse ApplyDocumentLifecycle(AutoCadDocumentApplyRequest request)
    {
        return AutoCadDocumentLifecycleManager.Apply(_instanceId, request, _editCounters, _signingKey, _consumedNonces);
    }

    public AutoCadMeasureAndAnalyzeResponse MeasureAndAnalyze(AutoCadMeasureAndAnalyzeRequest request)
    {
        return AutoCadInspectorH3.MeasureAndAnalyze(_instanceId, request, _editCounters);
    }

    public AutoCadQaAndCompareResponse QaAndCompare(AutoCadQaAndCompareRequest request)
    {
        return AutoCadInspectorH3.QaAndCompare(_instanceId, request, _editCounters);
    }

    public AutoCadLayerStylePreviewResponse PreviewLayerStyle(AutoCadLayerStylePreviewRequest request)
    {
        return AutoCadLayerStyleManager.Preview(_instanceId, request, _editCounters, _signingKey);
    }

    public AutoCadLayerStyleApplyResponse ApplyLayerStyle(AutoCadLayerStyleApplyRequest request)
    {
        return AutoCadLayerStyleManager.Apply(_instanceId, request, _editCounters, _signingKey, _consumedNonces);
    }

    public AutoCadBlockXrefPreviewResponse PreviewBlockXref(AutoCadBlockXrefPreviewRequest request)
    {
        return AutoCadBlockXrefManager.Preview(_instanceId, request, _editCounters, _signingKey);
    }

    public AutoCadBlockXrefApplyResponse ApplyBlockXref(AutoCadBlockXrefApplyRequest request)
    {
        return AutoCadBlockXrefManager.Apply(_instanceId, request, _editCounters, _signingKey, _consumedNonces);
    }

    public AutoCadSelectAndFilterResponse SelectAndFilter(AutoCadSelectAndFilterRequest request)
    {
        return AutoCadInspectorH3.SelectAndFilter(_instanceId, request, _editCounters);
    }

    public AutoCadLayoutViewportPreviewResponse PreviewLayoutViewport(AutoCadLayoutViewportPreviewRequest request)
    {
        return Mutation.AutoCadLayoutViewportManager.Preview(_instanceId, request, _editCounters, _signingKey);
    }

    public AutoCadLayoutViewportApplyResponse ApplyLayoutViewport(AutoCadLayoutViewportApplyRequest request)
    {
        return Mutation.AutoCadLayoutViewportManager.Apply(_instanceId, request, _editCounters, _signingKey, _consumedNonces);
    }

#if AUTOCAD_SDK_AVAILABLE
    public static string ComputeDocumentId(Document doc, Database db)
    {
        string raw = !string.IsNullOrWhiteSpace(db.FingerprintGuid)
            ? db.FingerprintGuid.Trim('{', '}')
            : $"{doc.Name}-{db.UnmanagedObject:X}";

        var sb = new System.Text.StringBuilder("doc-");
        foreach (char c in raw)
        {
            if (char.IsLetterOrDigit(c) || c is '-' or '_')
            {
                sb.Append(char.ToLowerInvariant(c));
            }
        }
        return sb.ToString();
    }

    private void AttachDocumentManagerEvents()
    {
        try
        {
            DocumentCollection? docMgr = Application.DocumentManager;
            if (docMgr is null)
            {
                return;
            }

            docMgr.DocumentCreated += OnDocumentCreated;
            foreach (Document? doc in docMgr)
            {
                if (doc is not null && !doc.IsDisposed)
                {
                    EnsureDatabaseHooked(doc.Database);
                }
            }
        }
        catch
        {
            // Ignore hook errors if host is not ready
        }
    }

    private void OnDocumentCreated(object? sender, DocumentCollectionEventArgs e)
    {
        if (e.Document is not null && !e.Document.IsDisposed)
        {
            EnsureDatabaseHooked(e.Document.Database);
        }
    }

    private void EnsureDatabaseHooked(Database db)
    {
        if (db is null || db.IsDisposed)
        {
            return;
        }

        nint key = db.UnmanagedObject;
        lock (_hookedDatabases)
        {
            if (!_hookedDatabases.Add(key))
            {
                return;
            }
        }

        db.ObjectAppended += OnDatabaseObjectMutated;
        db.ObjectModified += OnDatabaseObjectMutated;
        db.ObjectErased += OnDatabaseObjectErased;
    }

    private void OnDatabaseObjectMutated(object? sender, ObjectEventArgs e)
    {
        if (sender is Database db && !db.IsDisposed)
        {
            IncrementEditCounterForDatabase(db);
        }
    }

    private void OnDatabaseObjectErased(object? sender, ObjectErasedEventArgs e)
    {
        if (sender is Database db && !db.IsDisposed)
        {
            IncrementEditCounterForDatabase(db);
        }
    }

    private void IncrementEditCounterForDatabase(Database db)
    {
        try
        {
            DocumentCollection? docMgr = Application.DocumentManager;
            if (docMgr is null)
            {
                return;
            }
            foreach (Document? doc in docMgr)
            {
                if (doc is not null && !doc.IsDisposed && ReferenceEquals(doc.Database, db))
                {
                    string docId = ComputeDocumentId(doc, db);
                    _editCounters.AddOrUpdate(docId, 1L, (_, prev) => prev + 1L);
                    break;
                }
            }
        }
        catch
        {
            // Ignore counter update exception
        }
    }
#endif

    public void Dispose()
    {
#if AUTOCAD_SDK_AVAILABLE
        try
        {
            DocumentCollection? docMgr = Application.DocumentManager;
            if (docMgr is not null)
            {
                docMgr.DocumentCreated -= OnDocumentCreated;
            }
        }
        catch
        {
            // Ignore detach error during shutdown
        }
#endif
    }
}
