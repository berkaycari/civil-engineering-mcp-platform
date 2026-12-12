using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core;

public static class Win32PipeProcessHelper
{
    public static int? TryGetClientProcessId(PipeStream pipe)
    {
        if (!OperatingSystem.IsWindows())
        {
            return null;
        }

        if (GetNamedPipeClientProcessId(pipe.SafePipeHandle.DangerousGetHandle(), out uint clientPid))
        {
            return (int)clientPid;
        }

        return null;
    }

    public static int? TryGetServerProcessId(PipeStream pipe)
    {
        if (!OperatingSystem.IsWindows())
        {
            return null;
        }

        if (GetNamedPipeServerProcessId(pipe.SafePipeHandle.DangerousGetHandle(), out uint serverPid))
        {
            return (int)serverPid;
        }

        return null;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetNamedPipeClientProcessId(nint pipe, out uint clientProcessId);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetNamedPipeServerProcessId(nint pipe, out uint serverProcessId);
}

public sealed class BridgeDiagnosticsSnapshot
{
    public required string InstanceId { get; init; }
    public required string PipeName { get; init; }
    public required string ProtocolVersion { get; init; }
    public required string PluginVersion { get; init; }
    public bool IsListening { get; init; }
    public bool IsClientConnected { get; init; }
    public long TotalConnectionsAccepted { get; init; }
    public long TotalUnauthorizedRejections { get; init; }
    public long TotalCommandsExecuted { get; init; }
    public string? LastCorrelationId { get; init; }
    public string? LastCommand { get; init; }
    public string? LastStatus { get; init; }
    public string? LastErrorCode { get; init; }
}

public sealed class NamedPipeBridgeServer : IAsyncDisposable, IDisposable
{
    private readonly IDrawingSession _session;
    private readonly IMainThreadDispatcher _dispatcher;
    private readonly string _pipeName;
    private readonly byte[] _expectedNonceBytes;
    private readonly int _maxFrameBytes;
    private readonly bool _allowTestFallback;
    private readonly CancellationTokenSource _shutdownCts = new();
    private readonly Task _acceptLoopTask;

    private volatile bool _isListening;
    private volatile bool _isClientConnected;
    private long _totalConnectionsAccepted;
    private long _totalUnauthorizedRejections;
    private long _totalCommandsExecuted;
    private string? _lastCorrelationId;
    private string? _lastCommand;
    private string? _lastStatus;
    private string? _lastErrorCode;

    public NamedPipeBridgeServer(
        IDrawingSession session,
        IMainThreadDispatcher dispatcher,
        string pipeName,
        string expectedNonceHex,
        int maxFrameBytes = BridgeProtocolConstants.DefaultMaxBridgeFrameBytes,
        bool allowTestFallback = false)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
        _dispatcher = dispatcher ?? throw new ArgumentNullException(nameof(dispatcher));
        if (string.IsNullOrWhiteSpace(pipeName))
        {
            throw new ArgumentException("Pipe name cannot be empty.", nameof(pipeName));
        }
        _pipeName = pipeName;
        _expectedNonceBytes = Convert.FromHexString(expectedNonceHex);
        if (_expectedNonceBytes.Length != 32)
        {
            throw new ArgumentException("Handshake nonce must be 32 bytes (64 hex chars).", nameof(expectedNonceHex));
        }
        _maxFrameBytes = Math.Clamp(maxFrameBytes, 1024, BridgeProtocolConstants.MaxAllowedBridgeFrameBytes);
        _allowTestFallback = allowTestFallback
            || string.Equals(Environment.GetEnvironmentVariable("CEMP_AUTOCAD_ALLOW_TEST_HOST"), "1", StringComparison.Ordinal);
        _acceptLoopTask = _allowTestFallback
            ? Task.WhenAll(
                Task.Run(() => AcceptLoopAsync(_shutdownCts.Token)),
                Task.Run(() => AcceptSandboxFallbackLoopAsync(_shutdownCts.Token)))
            : Task.Run(() => AcceptLoopAsync(_shutdownCts.Token));
    }

    public string PipeName => _pipeName;

    public BridgeDiagnosticsSnapshot GetDiagnostics() => new()
    {
        InstanceId = _session.InstanceId,
        PipeName = _pipeName,
        ProtocolVersion = BridgeProtocolConstants.ProtocolId,
        PluginVersion = BridgeProtocolConstants.PluginVersion,
        IsListening = _isListening,
        IsClientConnected = _isClientConnected,
        TotalConnectionsAccepted = Interlocked.Read(ref _totalConnectionsAccepted),
        TotalUnauthorizedRejections = Interlocked.Read(ref _totalUnauthorizedRejections),
        TotalCommandsExecuted = Interlocked.Read(ref _totalCommandsExecuted),
        LastCorrelationId = _lastCorrelationId,
        LastCommand = _lastCommand,
        LastStatus = _lastStatus,
        LastErrorCode = _lastErrorCode
    };

    internal static async Task<byte[]> ReadSandboxMessageAsync(string path, CancellationToken cancellationToken)
    {
        var deadline = System.Diagnostics.Stopwatch.StartNew();
        while (true)
        {
            try
            {
                return await File.ReadAllBytesAsync(path, cancellationToken).ConfigureAwait(false);
            }
            catch (IOException ex) when ((ex.HResult & 0xffff) == 32 && deadline.ElapsedMilliseconds < 500)
            {
                // Windows may briefly lock a newly published file. Retry the read only.
                await Task.Delay(15, cancellationToken).ConfigureAwait(false);
            }
        }
    }

    internal static string GetSandboxChannelDir(string pipeName) =>
        Path.Combine(Path.GetTempPath(), "cemp-acad-sandbox-pipes", pipeName);

    internal static bool IsAccessDeniedPipeException(Exception ex) =>
        ex is UnauthorizedAccessException
        || (ex is IOException ioEx && (ioEx.HResult == unchecked((int)0x80070005)
            || ioEx.Message.Contains("Access to the path is denied", StringComparison.OrdinalIgnoreCase)));

    private async Task AcceptLoopAsync(CancellationToken cancellationToken)
    {
        while (!cancellationToken.IsCancellationRequested)
        {
            NamedPipeServerStream? serverPipe = null;
            try
            {
                serverPipe = new NamedPipeServerStream(
                    _pipeName,
                    PipeDirection.InOut,
                    maxNumberOfServerInstances: 1,
                    PipeTransmissionMode.Byte,
                    PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);

                _isListening = true;
                await serverPipe.WaitForConnectionAsync(cancellationToken).ConfigureAwait(false);
                _isClientConnected = true;

                int? kernelClientPid = Win32PipeProcessHelper.TryGetClientProcessId(serverPipe);
                await HandleClientSessionAsync(serverPipe, kernelClientPid, cancellationToken).ConfigureAwait(false);
            }
            catch (Exception ex) when (_allowTestFallback && IsAccessDeniedPipeException(ex))
            {
                // AppContainer sandbox blocks \\.\pipe\ creation; run test-only file-backed transport with identical protocol
                await AcceptSandboxFallbackLoopAsync(cancellationToken).ConfigureAwait(false);
                break;
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
            {
                break;
            }
            catch
            {
                await Task.Delay(50, CancellationToken.None).ConfigureAwait(false);
            }
            finally
            {
                _isClientConnected = false;
                _isListening = false;
                if (serverPipe is not null)
                {
                    try
                    {
                        if (serverPipe.IsConnected)
                        {
                            serverPipe.Disconnect();
                        }
                    }
                    catch
                    {
                        // Ignore disconnect error
                    }
                    await serverPipe.DisposeAsync().ConfigureAwait(false);
                }
            }
        }
    }

    private async Task AcceptSandboxFallbackLoopAsync(CancellationToken cancellationToken)
    {
        string dir = GetSandboxChannelDir(_pipeName);
        Directory.CreateDirectory(dir);
        _isListening = true;

        try
        {
            while (!cancellationToken.IsCancellationRequested)
            {
                string[] reqFiles = Directory.GetFiles(dir, "*.req");
                if (reqFiles.Length == 0)
                {
                    await Task.Delay(15, cancellationToken).ConfigureAwait(false);
                    continue;
                }

                Array.Sort(reqFiles, StringComparer.Ordinal);
                foreach (string reqFile in reqFiles)
                {
                    if (cancellationToken.IsCancellationRequested)
                    {
                        break;
                    }

                    string basePath = reqFile[..^4];
                    string respTmp = basePath + ".resp.tmp";
                    string respFile = basePath + ".resp";

                    try
                    {
                        byte[] requestBytes = await ReadSandboxMessageAsync(reqFile, cancellationToken).ConfigureAwait(false);
                        File.Delete(reqFile);

                        using var inStream = new MemoryStream(requestBytes);
                        using var outStream = new MemoryStream();

                        _isClientConnected = true;
                        await HandleClientSessionAsync(
                            new DuplexMemoryStream(inStream, outStream),
                            Environment.ProcessId,
                            cancellationToken).ConfigureAwait(false);
                        _isClientConnected = false;

                        await File.WriteAllBytesAsync(respTmp, outStream.ToArray(), cancellationToken).ConfigureAwait(false);
                        File.Move(respTmp, respFile, overwrite: true);
                    }
                    catch
                    {
                        // Ignore transient sandbox file errors
                    }
                }
            }
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            // Normal shutdown
        }
        finally
        {
            _isListening = false;
            _isClientConnected = false;
            try
            {
                if (Directory.Exists(dir))
                {
                    Directory.Delete(dir, recursive: true);
                }
            }
            catch
            {
                // Best-effort cleanup
            }
        }
    }

    private async Task HandleClientSessionAsync(Stream stream, int? kernelClientPid, CancellationToken serverToken)
    {
        using var handshakeCts = CancellationTokenSource.CreateLinkedTokenSource(serverToken);
        handshakeCts.CancelAfter(TimeSpan.FromMilliseconds(3000));

        var reader = new BoundedStreamLineReader(stream, _maxFrameBytes);
        string? handshakeLine;
        try
        {
            handshakeLine = await reader.ReadLineAsync(_maxFrameBytes, handshakeCts.Token).ConfigureAwait(false);
        }
        catch (Exception ex)
        {
            Interlocked.Increment(ref _totalUnauthorizedRejections);
            _lastStatus = "handshake_failed";
            _lastErrorCode = ex is ProtocolValidationException pve ? pve.ErrorCode : "ERR_HANDSHAKE_READ_FAILED";
            return;
        }

        if (handshakeLine is null)
        {
            return;
        }

        BridgeHandshakeRequest handshake;
        try
        {
            handshake = JsonFraming.ParseLine<BridgeHandshakeRequest>(handshakeLine, _maxFrameBytes);
        }
        catch (ProtocolValidationException ex)
        {
            Interlocked.Increment(ref _totalUnauthorizedRejections);
            _lastStatus = "handshake_rejected";
            _lastErrorCode = ex.ErrorCode;
            await WriteLineSafeAsync(stream, new BridgeHandshakeResponse
            {
                CorrelationId = "invalid",
                Accepted = false,
                ErrorCode = ex.ErrorCode,
                ErrorMessage = ex.Message
            }, serverToken).ConfigureAwait(false);
            return;
        }

        if (!ValidateClientHandshake(kernelClientPid, handshake, out string? authErrorCode, out string? authErrorMessage))
        {
            Interlocked.Increment(ref _totalUnauthorizedRejections);
            _lastCorrelationId = handshake.CorrelationId;
            _lastStatus = "handshake_rejected";
            _lastErrorCode = authErrorCode;
            await WriteLineSafeAsync(stream, new BridgeHandshakeResponse
            {
                CorrelationId = handshake.CorrelationId,
                Accepted = false,
                ErrorCode = authErrorCode,
                ErrorMessage = authErrorMessage
            }, serverToken).ConfigureAwait(false);

            if (stream is PipeStream pipeStream)
            {
                try
                {
                    if (OperatingSystem.IsWindows())
                    {
                        pipeStream.WaitForPipeDrain();
                    }
                    await Task.Delay(50, serverToken).ConfigureAwait(false);
                }
                catch
                {
                    // Ignore drain errors on rejected client
                }
            }
            return;
        }

        Interlocked.Increment(ref _totalConnectionsAccepted);
        await WriteLineSafeAsync(stream, new BridgeHandshakeResponse
        {
            CorrelationId = handshake.CorrelationId,
            Accepted = true,
            InstanceId = _session.InstanceId,
            PluginVersion = BridgeProtocolConstants.PluginVersion
        }, serverToken).ConfigureAwait(false);

        while (!serverToken.IsCancellationRequested)
        {
            if (stream is PipeStream ps && !ps.IsConnected)
            {
                break;
            }

            string? rawCommandLine;
            try
            {
                rawCommandLine = await reader.ReadLineAsync(_maxFrameBytes, serverToken).ConfigureAwait(false);
            }
            catch (ProtocolValidationException pve)
            {
                _lastStatus = "frame_rejected";
                _lastErrorCode = pve.ErrorCode;
                await WriteLineSafeAsync(stream, new BridgeCommandResponse
                {
                    CorrelationId = "frame_error",
                    OperationId = "frame_error",
                    Command = "unknown",
                    Succeeded = false,
                    Error = StructuredWorkerErrorDto.Create(pve.ErrorCode, pve.Message, retryable: false),
                    ExecutedThreadId = Environment.CurrentManagedThreadId
                }, serverToken).ConfigureAwait(false);
                break;
            }

            if (rawCommandLine is null)
            {
                break;
            }

            BridgeCommandResponse response = await ProcessCommandLineAsync(rawCommandLine, serverToken).ConfigureAwait(false);
            await WriteLineSafeAsync(stream, response, serverToken).ConfigureAwait(false);
        }
    }

    private bool ValidateClientHandshake(
        int? kernelClientPid,
        BridgeHandshakeRequest handshake,
        out string? errorCode,
        out string? errorMessage)
    {
        if (handshake.ProtocolId != BridgeProtocolConstants.ProtocolId)
        {
            errorCode = "ERR_BRIDGE_PROTOCOL_MISMATCH";
            errorMessage = $"Expected protocol '{BridgeProtocolConstants.ProtocolId}', got '{handshake.ProtocolId}'.";
            return false;
        }

        if (!WorkerProtocolConstants.IsValidIdentifier(handshake.CorrelationId))
        {
            errorCode = "ERR_INVALID_CORRELATION_ID";
            errorMessage = "Invalid handshake correlation_id.";
            return false;
        }

        byte[] providedNonce;
        try
        {
            providedNonce = Convert.FromHexString(handshake.HandshakeNonceHex ?? string.Empty);
        }
        catch
        {
            errorCode = "UNAUTHORIZED_PIPE_CLIENT";
            errorMessage = "Malformed handshake nonce hex.";
            return false;
        }

        if (providedNonce.Length != _expectedNonceBytes.Length
            || !CryptographicOperations.FixedTimeEquals(_expectedNonceBytes, providedNonce))
        {
            errorCode = "UNAUTHORIZED_PIPE_CLIENT";
            errorMessage = "Handshake nonce verification failed.";
            return false;
        }

        if (kernelClientPid.HasValue && handshake.WorkerPid > 0 && kernelClientPid.Value != handshake.WorkerPid)
        {
            errorCode = "UNAUTHORIZED_PIPE_CLIENT";
            errorMessage = $"Kernel pipe client PID ({kernelClientPid.Value}) does not match declared worker_pid ({handshake.WorkerPid}).";
            return false;
        }

        errorCode = null;
        errorMessage = null;
        return true;
    }

    private async Task<BridgeCommandResponse> ProcessCommandLineAsync(string rawCommandLine, CancellationToken serverToken)
    {
        BridgeCommandRequest request;
        try
        {
            request = JsonFraming.ParseLine<BridgeCommandRequest>(rawCommandLine, _maxFrameBytes);
            request.Validate();
        }
        catch (ProtocolValidationException pve)
        {
            _lastStatus = "validation_failed";
            _lastErrorCode = pve.ErrorCode;
            return new BridgeCommandResponse
            {
                CorrelationId = "invalid",
                OperationId = "invalid",
                Command = "invalid",
                Succeeded = false,
                Error = StructuredWorkerErrorDto.Create(pve.ErrorCode, pve.Message, retryable: false),
                ExecutedThreadId = Environment.CurrentManagedThreadId
            };
        }

        _lastCorrelationId = request.CorrelationId;
        _lastCommand = request.Command;

        using var cmdCts = CancellationTokenSource.CreateLinkedTokenSource(serverToken);
        cmdCts.CancelAfter(TimeSpan.FromMilliseconds(Math.Clamp(request.TimeoutMs, 50UL, 120_000UL)));

        try
        {
            BridgeCommandResponse response = await _dispatcher.InvokeOnMainThreadAsync(() =>
            {
                Interlocked.Increment(ref _totalCommandsExecuted);
                return ExecuteOnMainThread(request);
            }, cmdCts.Token).ConfigureAwait(false);

            _lastStatus = response.Succeeded ? "succeeded" : "failed";
            _lastErrorCode = response.Error?.Code;
            return response;
        }
        catch (HostExecutionException hex)
        {
            _lastStatus = "failed";
            _lastErrorCode = hex.ErrorCode;
            return new BridgeCommandResponse
            {
                CorrelationId = request.CorrelationId,
                OperationId = request.OperationId,
                Command = request.Command,
                Succeeded = false,
                Error = StructuredWorkerErrorDto.Create(hex.ErrorCode, hex.Message, hex.Retryable),
                ExecutedThreadId = Environment.CurrentManagedThreadId
            };
        }
        catch (OperationCanceledException)
        {
            _lastStatus = "timed_out";
            _lastErrorCode = "BRIDGE_DISPATCH_TIMEOUT";
            return new BridgeCommandResponse
            {
                CorrelationId = request.CorrelationId,
                OperationId = request.OperationId,
                Command = request.Command,
                Succeeded = false,
                Error = StructuredWorkerErrorDto.Create(
                    "BRIDGE_DISPATCH_TIMEOUT",
                    $"Main-thread dispatch for '{request.Command}' timed out after {request.TimeoutMs} ms.",
                    retryable: true),
                ExecutedThreadId = Environment.CurrentManagedThreadId
            };
        }
        catch (Exception ex)
        {
            _lastStatus = "failed";
            _lastErrorCode = "PLUGIN_EXECUTION_ERROR";
            return new BridgeCommandResponse
            {
                CorrelationId = request.CorrelationId,
                OperationId = request.OperationId,
                Command = request.Command,
                Succeeded = false,
                // Reflection wrappers hide the native cause. Never forward paths, arguments or stack traces.
                Error = StructuredWorkerErrorDto.Create("PLUGIN_EXECUTION_ERROR",
                    $"Plugin dispatch failed ({ex.GetType().Name}, cause: {ex.GetBaseException().GetType().Name}, HRESULT: 0x{ex.GetBaseException().HResult:X8}).",
                    retryable: false),
                ExecutedThreadId = Environment.CurrentManagedThreadId
            };
        }
    }

    private BridgeCommandResponse ExecuteOnMainThread(BridgeCommandRequest request)
    {
        int threadId = Environment.CurrentManagedThreadId;

        switch (request.Command)
        {
            case BridgeProtocolConstants.CmdPing:
            {
                var data = JsonSerializer.SerializeToElement(new
                {
                    instance_id = _session.InstanceId,
                    plugin_version = BridgeProtocolConstants.PluginVersion,
                    main_thread_id = threadId
                }, JsonFraming.DefaultOptions);

                return new BridgeCommandResponse
                {
                    CorrelationId = request.CorrelationId,
                    OperationId = request.OperationId,
                    Command = request.Command,
                    Succeeded = true,
                    Data = data,
                    ExecutedThreadId = threadId
                };
            }

            case BridgeProtocolConstants.CmdDocumentList:
            {
                DocumentListResponse docs = _session.ListDocuments();
                return new BridgeCommandResponse
                {
                    CorrelationId = request.CorrelationId,
                    OperationId = request.OperationId,
                    Command = request.Command,
                    Succeeded = true,
                    Data = JsonSerializer.SerializeToElement(docs, JsonFraming.DefaultOptions),
                    ExecutedThreadId = threadId
                };
            }

            case BridgeProtocolConstants.CmdDrawingInspect:
            {
                DrawingInspectRequest inspectReq;
                try
                {
                    inspectReq = request.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new DrawingInspectRequest()
                        : request.Payload.Deserialize<DrawingInspectRequest>(JsonFraming.DefaultOptions) ?? new DrawingInspectRequest();
                }
                catch (Exception ex)
                {
                    throw new HostExecutionException("ERR_INVALID_INSPECT_PAYLOAD", $"Failed to deserialize inspect request: {ex.Message}");
                }

                DrawingInspectResponse inspectResp = _session.InspectDrawing(inspectReq);
                return new BridgeCommandResponse
                {
                    CorrelationId = request.CorrelationId,
                    OperationId = request.OperationId,
                    Command = request.Command,
                    Succeeded = true,
                    Data = JsonSerializer.SerializeToElement(inspectResp, JsonFraming.DefaultOptions),
                    ExecutedThreadId = threadId
                };
            }

            case BridgeProtocolConstants.CmdDrawingPreviewChange:
            {
                DrawingPreviewRequest previewReq;
                try
                {
                    previewReq = request.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new DrawingPreviewRequest()
                        : request.Payload.Deserialize<DrawingPreviewRequest>(JsonFraming.DefaultOptions) ?? new DrawingPreviewRequest();
                }
                catch (Exception ex)
                {
                    throw new HostExecutionException("ERR_INVALID_PREVIEW_PAYLOAD", $"Failed to deserialize preview request: {ex.Message}");
                }

                DrawingPreviewResponse previewResp = _session.PreviewChanges(previewReq);
                return new BridgeCommandResponse
                {
                    CorrelationId = request.CorrelationId,
                    OperationId = request.OperationId,
                    Command = request.Command,
                    Succeeded = true,
                    Data = JsonSerializer.SerializeToElement(previewResp, JsonFraming.DefaultOptions),
                    Warnings = previewResp.Warnings,
                    ExecutedThreadId = threadId
                };
            }

            case BridgeProtocolConstants.CmdDrawingApplyChange:
            {
                DrawingApplyRequest applyReq;
                try
                {
                    applyReq = request.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new DrawingApplyRequest()
                        : request.Payload.Deserialize<DrawingApplyRequest>(JsonFraming.DefaultOptions) ?? new DrawingApplyRequest();
                }
                catch (Exception ex)
                {
                    throw new HostExecutionException("ERR_INVALID_APPLY_PAYLOAD", $"Failed to deserialize apply request: {ex.Message}");
                }

                DrawingApplyResponse applyResp = _session.ApplyChanges(applyReq);
                return new BridgeCommandResponse
                {
                    CorrelationId = request.CorrelationId,
                    OperationId = request.OperationId,
                    Command = request.Command,
                    Succeeded = true,
                    Data = JsonSerializer.SerializeToElement(applyResp, JsonFraming.DefaultOptions),
                    Warnings = applyResp.Warnings,
                    ExecutedThreadId = threadId
                };
            }

            case BridgeProtocolConstants.CmdDrawingExportDxfCopy:
            {
                ExportDxfCopyRequest exportReq;
                try
                {
                    exportReq = request.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new ExportDxfCopyRequest()
                        : request.Payload.Deserialize<ExportDxfCopyRequest>(JsonFraming.DefaultOptions) ?? new ExportDxfCopyRequest();
                }
                catch (Exception ex)
                {
                    throw new HostExecutionException("ERR_INVALID_EXPORT_PAYLOAD", $"Failed to deserialize export request: {ex.Message}");
                }

                ExportDxfCopyResponse exportResp = _session.ExportDxfCopy(exportReq);
                return new BridgeCommandResponse
                {
                    CorrelationId = request.CorrelationId,
                    OperationId = request.OperationId,
                    Command = request.Command,
                    Succeeded = true,
                    Data = JsonSerializer.SerializeToElement(exportResp, JsonFraming.DefaultOptions),
                    ExecutedThreadId = threadId
                };
            }

            case BridgeProtocolConstants.CmdDrawingQueryEntities:
                return DispatchTypedBridgeCommand<AutoCadQueryEntitiesRequest, AutoCadQueryEntitiesResponse>(
                    request, threadId, _session.QueryEntities);

            case BridgeProtocolConstants.CmdAnnotationsAndBlocksInspect:
                return DispatchTypedBridgeCommand<AutoCadAnnotationsAndBlocksRequest, AutoCadAnnotationsAndBlocksResponse>(
                    request, threadId, _session.InspectAnnotationsAndBlocks);

            case BridgeProtocolConstants.CmdDrawingEditPreview:
                return DispatchTypedBridgeCommand<AutoCadEditPreviewRequest, AutoCadEditPreviewResponse>(
                    request, threadId, _session.PreviewEdit);

            case BridgeProtocolConstants.CmdDrawingEditApply:
                return DispatchTypedBridgeCommand<AutoCadEditApplyRequest, AutoCadEditApplyResponse>(
                    request, threadId, _session.ApplyEdit);

            case BridgeProtocolConstants.CmdDocumentLifecyclePreview:
                return DispatchTypedBridgeCommand<AutoCadDocumentLifecycleRequest, AutoCadDocumentPreviewResponse>(
                    request, threadId, _session.PreviewDocumentLifecycle);

            case BridgeProtocolConstants.CmdDocumentLifecycleApply:
                return DispatchTypedBridgeCommand<AutoCadDocumentApplyRequest, AutoCadDocumentApplyResponse>(
                    request, threadId, _session.ApplyDocumentLifecycle);

            case BridgeProtocolConstants.CmdMeasureAndAnalyze:
                return DispatchTypedBridgeCommand<AutoCadMeasureAndAnalyzeRequest, AutoCadMeasureAndAnalyzeResponse>(
                    request, threadId, _session.MeasureAndAnalyze);

            case BridgeProtocolConstants.CmdQaAndCompare:
                return DispatchTypedBridgeCommand<AutoCadQaAndCompareRequest, AutoCadQaAndCompareResponse>(
                    request, threadId, _session.QaAndCompare);

            case BridgeProtocolConstants.CmdLayerStylePreview:
                return DispatchTypedBridgeCommand<AutoCadLayerStylePreviewRequest, AutoCadLayerStylePreviewResponse>(
                    request, threadId, _session.PreviewLayerStyle);

            case BridgeProtocolConstants.CmdLayerStyleApply:
                return DispatchTypedBridgeCommand<AutoCadLayerStyleApplyRequest, AutoCadLayerStyleApplyResponse>(
                    request, threadId, _session.ApplyLayerStyle);

            case BridgeProtocolConstants.CmdBlockXrefPreview:
                return DispatchTypedBridgeCommand<AutoCadBlockXrefPreviewRequest, AutoCadBlockXrefPreviewResponse>(
                    request, threadId, _session.PreviewBlockXref);

            case BridgeProtocolConstants.CmdBlockXrefApply:
                return DispatchTypedBridgeCommand<AutoCadBlockXrefApplyRequest, AutoCadBlockXrefApplyResponse>(
                    request, threadId, _session.ApplyBlockXref);

            case BridgeProtocolConstants.CmdSelectAndFilter:
                return DispatchTypedBridgeCommand<AutoCadSelectAndFilterRequest, AutoCadSelectAndFilterResponse>(
                    request, threadId, _session.SelectAndFilter);

            case BridgeProtocolConstants.CmdLayoutViewportPreview:
                return DispatchTypedBridgeCommand<AutoCadLayoutViewportPreviewRequest, AutoCadLayoutViewportPreviewResponse>(
                    request, threadId, _session.PreviewLayoutViewport);

            case BridgeProtocolConstants.CmdLayoutViewportApply:
                return DispatchTypedBridgeCommand<AutoCadLayoutViewportApplyRequest, AutoCadLayoutViewportApplyResponse>(
                    request, threadId, _session.ApplyLayoutViewport);

            default:
                throw new HostExecutionException(
                    "ERR_UNSUPPORTED_BRIDGE_COMMAND",
                    $"Unsupported command '{request.Command}'.",
                    retryable: false);
        }
    }

    private static BridgeCommandResponse DispatchTypedBridgeCommand<TReq, TResp>(
        BridgeCommandRequest request,
        int threadId,
        Func<TReq, TResp> handler) where TReq : new()
    {
        TReq typedReq;
        try
        {
            typedReq = request.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                ? new TReq()
                : request.Payload.Deserialize<TReq>(JsonFraming.DefaultOptions) ?? new TReq();
        }
        catch (Exception ex)
        {
            throw new HostExecutionException("ERR_INVALID_COMMAND_PAYLOAD", $"Failed to deserialize payload for '{request.Command}': {ex.Message}");
        }

        TResp resp = handler(typedReq);
        return new BridgeCommandResponse
        {
            CorrelationId = request.CorrelationId,
            OperationId = request.OperationId,
            Command = request.Command,
            Succeeded = true,
            Data = JsonSerializer.SerializeToElement(resp, JsonFraming.DefaultOptions),
            ExecutedThreadId = threadId
        };
    }

    private async Task WriteLineSafeAsync<T>(Stream stream, T payload, CancellationToken cancellationToken)
    {
        try
        {
            string line = JsonFraming.SerializeLine(payload, _maxFrameBytes);
            byte[] bytes = Encoding.UTF8.GetBytes(line);
            await stream.WriteAsync(bytes, cancellationToken).ConfigureAwait(false);
            await stream.FlushAsync(cancellationToken).ConfigureAwait(false);
        }
        catch
        {
            // Ignore write errors on broken pipe
        }
    }

    public async ValueTask DisposeAsync()
    {
        _shutdownCts.Cancel();
        try
        {
            await _acceptLoopTask.WaitAsync(TimeSpan.FromSeconds(2)).ConfigureAwait(false);
        }
        catch
        {
            // Best-effort shutdown
        }
        _shutdownCts.Dispose();
    }

    public void Dispose()
    {
        DisposeAsync().AsTask().GetAwaiter().GetResult();
    }

    private sealed class DuplexMemoryStream(Stream readStream, Stream writeStream) : Stream
    {
        public override bool CanRead => true;
        public override bool CanSeek => false;
        public override bool CanWrite => true;
        public override long Length => throw new NotSupportedException();
        public override long Position
        {
            get => throw new NotSupportedException();
            set => throw new NotSupportedException();
        }
        public override void Flush() => writeStream.Flush();
        public override Task FlushAsync(CancellationToken cancellationToken) => writeStream.FlushAsync(cancellationToken);
        public override int Read(byte[] buffer, int offset, int count) => readStream.Read(buffer, offset, count);
        public override ValueTask<int> ReadAsync(Memory<byte> buffer, CancellationToken cancellationToken = default) =>
            readStream.ReadAsync(buffer, cancellationToken);
        public override long Seek(long offset, SeekOrigin origin) => throw new NotSupportedException();
        public override void SetLength(long value) => throw new NotSupportedException();
        public override void Write(byte[] buffer, int offset, int count) => writeStream.Write(buffer, offset, count);
        public override ValueTask WriteAsync(ReadOnlyMemory<byte> buffer, CancellationToken cancellationToken = default) =>
            writeStream.WriteAsync(buffer, cancellationToken);
    }
}

public static class NamedPipeBridgeClient
{
    public static async Task<bool> ProbeReachabilityAsync(
        AutoCadInstanceRecord record,
        int timeoutMs = 600,
        CancellationToken cancellationToken = default,
        bool allowTestFallback = false)
    {
        try
        {
            var req = new BridgeCommandRequest
            {
                CorrelationId = $"probe-{Guid.NewGuid():N}",
                OperationId = $"op-probe-{Guid.NewGuid():N}",
                Command = BridgeProtocolConstants.CmdPing,
                TimeoutMs = (ulong)Math.Max(100, timeoutMs),
                Payload = JsonSerializer.SerializeToElement(new { })
            };
            BridgeCommandResponse resp = await SendRequestAsync(
                record,
                req,
                timeoutMs,
                cancellationToken,
                allowTestFallback: allowTestFallback).ConfigureAwait(false);
            return resp.Succeeded;
        }
        catch
        {
            return false;
        }
    }

    public static async Task<BridgeCommandResponse> SendRequestAsync(
        AutoCadInstanceRecord record,
        BridgeCommandRequest request,
        int connectTimeoutMs = 1500,
        CancellationToken cancellationToken = default,
        int maxFrameBytes = BridgeProtocolConstants.DefaultMaxBridgeFrameBytes,
        bool allowTestFallback = false)
    {
        record.ValidateSyntax();
        request.Validate();

        bool canFallback = allowTestFallback
            || string.Equals(Environment.GetEnvironmentVariable("CEMP_AUTOCAD_ALLOW_TEST_HOST"), "1", StringComparison.Ordinal);

        using var totalCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        ulong totalBudgetMs = Math.Clamp(request.TimeoutMs + (ulong)Math.Max(200, connectTimeoutMs), 200UL, 125_000UL);
        totalCts.CancelAfter(TimeSpan.FromMilliseconds(totalBudgetMs));

        NamedPipeClientStream? client = null;
        try
        {
            client = new NamedPipeClientStream(
                ".",
                record.PipeName,
                PipeDirection.InOut,
                PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
            await client.ConnectAsync(connectTimeoutMs, totalCts.Token).ConfigureAwait(false);
        }
        catch (Exception ex) when (canFallback && NamedPipeBridgeServer.IsAccessDeniedPipeException(ex))
        {
            client?.Dispose();
            return await SendSandboxFallbackRequestAsync(record, request, connectTimeoutMs, maxFrameBytes, totalCts.Token)
                .ConfigureAwait(false);
        }
        catch (TimeoutException)
        {
            client?.Dispose();
            throw new HostExecutionException(
                "BRIDGE_CONNECT_TIMEOUT",
                $"Timed out connecting to AutoCAD Named Pipe '{record.PipeName}' for instance '{record.InstanceId}'.",
                retryable: true);
        }
        catch (OperationCanceledException) when (!cancellationToken.IsCancellationRequested)
        {
            client?.Dispose();
            throw new HostExecutionException(
                "BRIDGE_CONNECT_TIMEOUT",
                $"Timed out connecting to AutoCAD Named Pipe '{record.PipeName}' for instance '{record.InstanceId}'.",
                retryable: true);
        }
        catch (Exception ex)
        {
            client?.Dispose();
            throw new HostExecutionException(
                "BRIDGE_CONNECT_FAILED",
                $"Failed to connect to AutoCAD Named Pipe '{record.PipeName}': {ex.Message}",
                retryable: true);
        }

        using (client)
        {
            int? serverPid = Win32PipeProcessHelper.TryGetServerProcessId(client);
            if (serverPid.HasValue && serverPid.Value != record.Pid)
            {
                throw new HostExecutionException(
                    "BRIDGE_SERVER_PID_MISMATCH",
                    $"Named Pipe server PID ({serverPid.Value}) does not match expected AutoCAD PID ({record.Pid}).",
                    retryable: false);
            }

            return await ExchangeOverStreamAsync(client, record, request, maxFrameBytes, totalCts.Token).ConfigureAwait(false);
        }
    }

    private static async Task<BridgeCommandResponse> ExchangeOverStreamAsync(
        Stream stream,
        AutoCadInstanceRecord record,
        BridgeCommandRequest request,
        int maxFrameBytes,
        CancellationToken cancellationToken)
    {
        var handshakeReq = new BridgeHandshakeRequest
        {
            CorrelationId = request.CorrelationId,
            HandshakeNonceHex = record.HandshakeNonceHex,
            WorkerPid = Environment.ProcessId
        };

        string handshakeLine = JsonFraming.SerializeLine(handshakeReq, maxFrameBytes);
        byte[] handshakeBytes = Encoding.UTF8.GetBytes(handshakeLine);
        await stream.WriteAsync(handshakeBytes, cancellationToken).ConfigureAwait(false);
        await stream.FlushAsync(cancellationToken).ConfigureAwait(false);

        var reader = new BoundedStreamLineReader(stream, maxFrameBytes);
        string? rawHandshakeResp = await reader.ReadLineAsync(maxFrameBytes, cancellationToken).ConfigureAwait(false);
        if (rawHandshakeResp is null)
        {
            throw new HostExecutionException(
                "BRIDGE_DISCONNECTED",
                "AutoCAD Named Pipe closed during handshake.",
                retryable: true);
        }

        BridgeHandshakeResponse handshakeResp = JsonFraming.ParseLine<BridgeHandshakeResponse>(rawHandshakeResp, maxFrameBytes);
        if (!handshakeResp.Accepted)
        {
            throw new HostExecutionException(
                handshakeResp.ErrorCode ?? "UNAUTHORIZED_PIPE_CLIENT",
                handshakeResp.ErrorMessage ?? "AutoCAD bridge rejected handshake.",
                retryable: false);
        }

        string cmdLine = JsonFraming.SerializeLine(request, maxFrameBytes);
        byte[] cmdBytes = Encoding.UTF8.GetBytes(cmdLine);
        await stream.WriteAsync(cmdBytes, cancellationToken).ConfigureAwait(false);
        await stream.FlushAsync(cancellationToken).ConfigureAwait(false);

        string? rawCmdResp = await reader.ReadLineAsync(maxFrameBytes, cancellationToken).ConfigureAwait(false);
        if (rawCmdResp is null)
        {
            throw new HostExecutionException(
                "BRIDGE_DISCONNECTED",
                "AutoCAD Named Pipe closed while awaiting command response.",
                retryable: true);
        }

        BridgeCommandResponse cmdResp = JsonFraming.ParseLine<BridgeCommandResponse>(rawCmdResp, maxFrameBytes);
        if (cmdResp.CorrelationId != request.CorrelationId)
        {
            throw new HostExecutionException(
                "BRIDGE_CORRELATION_MISMATCH",
                $"Bridge response correlation_id '{cmdResp.CorrelationId}' did not match request '{request.CorrelationId}'.",
                retryable: false);
        }

        return cmdResp;
    }

    private static async Task<BridgeCommandResponse> SendSandboxFallbackRequestAsync(
        AutoCadInstanceRecord record,
        BridgeCommandRequest request,
        int connectTimeoutMs,
        int maxFrameBytes,
        CancellationToken cancellationToken)
    {
        string dir = NamedPipeBridgeServer.GetSandboxChannelDir(record.PipeName);
        var waitSw = System.Diagnostics.Stopwatch.StartNew();
        while (!Directory.Exists(dir))
        {
            if (waitSw.ElapsedMilliseconds >= connectTimeoutMs)
            {
                throw new HostExecutionException(
                    "BRIDGE_CONNECT_TIMEOUT",
                    $"Timed out connecting to AutoCAD bridge '{record.PipeName}' for instance '{record.InstanceId}'.",
                    retryable: true);
            }
            await Task.Delay(15, cancellationToken).ConfigureAwait(false);
        }

        var handshakeReq = new BridgeHandshakeRequest
        {
            CorrelationId = request.CorrelationId,
            HandshakeNonceHex = record.HandshakeNonceHex,
            WorkerPid = Environment.ProcessId
        };

        string payload = JsonFraming.SerializeLine(handshakeReq, maxFrameBytes)
            + JsonFraming.SerializeLine(request, maxFrameBytes);

        string sessionBase = Path.Combine(dir, $"msg-{Guid.NewGuid():N}");
        string reqTmp = sessionBase + ".req.tmp";
        string reqFile = sessionBase + ".req";
        string respFile = sessionBase + ".resp";

        await File.WriteAllBytesAsync(reqTmp, Encoding.UTF8.GetBytes(payload), cancellationToken).ConfigureAwait(false);
        File.Move(reqTmp, reqFile, overwrite: true);

        while (!File.Exists(respFile))
        {
            await Task.Delay(15, cancellationToken).ConfigureAwait(false);
        }

        byte[] respBytes = await NamedPipeBridgeServer.ReadSandboxMessageAsync(respFile, cancellationToken).ConfigureAwait(false);
        try
        {
            File.Delete(respFile);
        }
        catch
        {
            // Ignore cleanup race
        }

        using var respStream = new MemoryStream(respBytes);
        string? rawHandshakeResp = await JsonFraming.ReadBoundedLineAsync(respStream, maxFrameBytes, cancellationToken).ConfigureAwait(false);
        if (rawHandshakeResp is null)
        {
            throw new HostExecutionException("BRIDGE_DISCONNECTED", "Bridge closed during handshake.", retryable: true);
        }

        BridgeHandshakeResponse handshakeResp = JsonFraming.ParseLine<BridgeHandshakeResponse>(rawHandshakeResp, maxFrameBytes);
        if (!handshakeResp.Accepted)
        {
            throw new HostExecutionException(
                handshakeResp.ErrorCode ?? "UNAUTHORIZED_PIPE_CLIENT",
                handshakeResp.ErrorMessage ?? "AutoCAD bridge rejected handshake.",
                retryable: false);
        }

        string? rawCmdResp = await JsonFraming.ReadBoundedLineAsync(respStream, maxFrameBytes, cancellationToken).ConfigureAwait(false);
        if (rawCmdResp is null)
        {
            throw new HostExecutionException("BRIDGE_DISCONNECTED", "Bridge closed before command response.", retryable: true);
        }

        return JsonFraming.ParseLine<BridgeCommandResponse>(rawCmdResp, maxFrameBytes);
    }
}
