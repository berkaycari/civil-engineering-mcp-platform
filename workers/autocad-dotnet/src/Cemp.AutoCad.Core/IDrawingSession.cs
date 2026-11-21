using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core;

public sealed class HostExecutionException : Exception
{
    public string ErrorCode { get; }
    public bool Retryable { get; }

    public HostExecutionException(string errorCode, string message, bool retryable = false)
        : base(message)
    {
        ErrorCode = errorCode;
        Retryable = retryable;
    }
}

public interface IMainThreadDispatcher
{
    int MainThreadId { get; }

    Task<T> InvokeOnMainThreadAsync<T>(Func<T> action, CancellationToken cancellationToken);
}

public sealed class DirectThreadDispatcher : IMainThreadDispatcher
{
    public int MainThreadId => Environment.CurrentManagedThreadId;

    public Task<T> InvokeOnMainThreadAsync<T>(Func<T> action, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult(action());
    }
}

public interface IDrawingSession
{
    string InstanceId { get; }

    DocumentListResponse ListDocuments();

    DrawingInspectResponse InspectDrawing(DrawingInspectRequest request);

    DrawingPreviewResponse PreviewChanges(DrawingPreviewRequest request);

    DrawingApplyResponse ApplyChanges(DrawingApplyRequest request);

    ExportDxfCopyResponse ExportDxfCopy(ExportDxfCopyRequest request);

    AutoCadQueryEntitiesResponse QueryEntities(AutoCadQueryEntitiesRequest request);

    AutoCadAnnotationsAndBlocksResponse InspectAnnotationsAndBlocks(AutoCadAnnotationsAndBlocksRequest request);

    AutoCadEditPreviewResponse PreviewEdit(AutoCadEditPreviewRequest request);

    AutoCadEditApplyResponse ApplyEdit(AutoCadEditApplyRequest request);

    AutoCadDocumentPreviewResponse PreviewDocumentLifecycle(AutoCadDocumentLifecycleRequest request);

    AutoCadDocumentApplyResponse ApplyDocumentLifecycle(AutoCadDocumentApplyRequest request);

    AutoCadMeasureAndAnalyzeResponse MeasureAndAnalyze(AutoCadMeasureAndAnalyzeRequest request);

    AutoCadQaAndCompareResponse QaAndCompare(AutoCadQaAndCompareRequest request);

    AutoCadLayerStylePreviewResponse PreviewLayerStyle(AutoCadLayerStylePreviewRequest request);

    AutoCadLayerStyleApplyResponse ApplyLayerStyle(AutoCadLayerStyleApplyRequest request);

    AutoCadBlockXrefPreviewResponse PreviewBlockXref(AutoCadBlockXrefPreviewRequest request);

    AutoCadBlockXrefApplyResponse ApplyBlockXref(AutoCadBlockXrefApplyRequest request);

    AutoCadSelectAndFilterResponse SelectAndFilter(AutoCadSelectAndFilterRequest request);

    AutoCadLayoutViewportPreviewResponse PreviewLayoutViewport(AutoCadLayoutViewportPreviewRequest request);

    AutoCadLayoutViewportApplyResponse ApplyLayoutViewport(AutoCadLayoutViewportApplyRequest request);
}
