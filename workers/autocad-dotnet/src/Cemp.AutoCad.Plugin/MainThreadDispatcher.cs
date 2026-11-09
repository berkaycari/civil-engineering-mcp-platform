using System.Collections.Concurrent;
using Cemp.AutoCad.Core;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
#endif

namespace Cemp.AutoCad.Plugin;

public sealed class MainThreadDispatcher : IMainThreadDispatcher, IDisposable
{
    private sealed class QueuedWorkItem
    {
        public required Action Execute { get; init; }
        public required Action<Exception> Fail { get; init; }
    }

    private readonly int _mainThreadId;
    private readonly System.Threading.SynchronizationContext? _mainSyncContext;
    private readonly ConcurrentQueue<QueuedWorkItem> _queue = new();
    private volatile bool _disposed;
    private volatile bool _simulateBusyForTesting;

    public MainThreadDispatcher(int mainThreadId, System.Threading.SynchronizationContext? mainSyncContext)
    {
        _mainThreadId = mainThreadId;
        _mainSyncContext = mainSyncContext;
#if AUTOCAD_SDK_AVAILABLE
        Application.Idle += OnApplicationIdle;
#endif
    }

    public int MainThreadId => _mainThreadId;

    public bool SimulateBusyForTesting
    {
        get => _simulateBusyForTesting;
        set => _simulateBusyForTesting = value;
    }

    public Task<T> InvokeOnMainThreadAsync<T>(Func<T> action, CancellationToken cancellationToken)
    {
        if (_disposed)
        {
            throw new HostExecutionException("PLUGIN_SHUTTING_DOWN", "AutoCAD plugin is shutting down.", retryable: false);
        }

        if (Environment.CurrentManagedThreadId == _mainThreadId)
        {
            EnsureHostReadyForDispatch();
            return Task.FromResult(action());
        }

        var tcs = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        using CancellationTokenRegistration reg = cancellationToken.Register(() => tcs.TrySetCanceled(cancellationToken));

        var item = new QueuedWorkItem
        {
            Execute = () =>
            {
                if (cancellationToken.IsCancellationRequested)
                {
                    tcs.TrySetCanceled(cancellationToken);
                    return;
                }

                try
                {
                    EnsureHostReadyForDispatch();
                    T result = action();
                    tcs.TrySetResult(result);
                }
                catch (Exception ex)
                {
                    tcs.TrySetException(ex);
                }
            },
            Fail = ex => tcs.TrySetException(ex)
        };

        _queue.Enqueue(item);
        _mainSyncContext?.Post(_ => DrainQueueOnMainThread(), null);

        return tcs.Task;
    }

    public void DrainQueueOnMainThread()
    {
        if (Environment.CurrentManagedThreadId != _mainThreadId)
        {
            return;
        }

        while (_queue.TryDequeue(out QueuedWorkItem? item))
        {
            if (_disposed)
            {
                item.Fail(new HostExecutionException("PLUGIN_SHUTTING_DOWN", "AutoCAD plugin is shutting down.", retryable: false));
                continue;
            }

            item.Execute();
        }
    }

    private void EnsureHostReadyForDispatch()
    {
        if (Environment.CurrentManagedThreadId != _mainThreadId)
        {
            throw new HostExecutionException(
                "THREAD_AFFINITY_VIOLATION",
                $"AutoCAD API call attempted on thread {Environment.CurrentManagedThreadId} instead of main thread {_mainThreadId}.",
                retryable: false);
        }

        if (_simulateBusyForTesting)
        {
            throw new HostExecutionException(
                "HOST_BUSY",
                "AutoCAD host is currently busy (simulated busy state).",
                retryable: true);
        }

#if AUTOCAD_SDK_AVAILABLE
        try
        {
            int cmdActive = Convert.ToInt32(Application.GetSystemVariable("CMDACTIVE"));
            // Bit 8 = modal dialog active
            if ((cmdActive & 8) != 0)
            {
                throw new HostExecutionException(
                    "HOST_BUSY",
                    $"AutoCAD has an active modal dialog (CMDACTIVE={cmdActive}).",
                    retryable: true);
            }

            Document? activeDoc = Application.DocumentManager?.MdiActiveDocument;
            if (activeDoc is not null)
            {
                string cmdInProgress = activeDoc.CommandInProgress ?? string.Empty;
                bool isAllowedPumpCmd = string.IsNullOrEmpty(cmdInProgress)
                    || string.Equals(cmdInProgress, "CEMP_AUTOCAD_WAIT_REQUESTS", StringComparison.OrdinalIgnoreCase)
                    || string.Equals(cmdInProgress, "CEMP_AUTOCAD_BRIDGE_STATUS", StringComparison.OrdinalIgnoreCase);

                if (!isAllowedPumpCmd)
                {
                    throw new HostExecutionException(
                        "HOST_BUSY",
                        $"AutoCAD has an interactive command in progress ('{cmdInProgress}', CMDACTIVE={cmdActive}).",
                        retryable: true);
                }
            }
        }
        catch (HostExecutionException)
        {
            throw;
        }
        catch (Exception ex)
        {
            throw new HostExecutionException("HOST_STATE_CHECK_FAILED", ex.Message, retryable: true);
        }
#endif
    }

#if AUTOCAD_SDK_AVAILABLE
    private void OnApplicationIdle(object? sender, EventArgs e)
    {
        DrainQueueOnMainThread();
    }
#endif

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;

#if AUTOCAD_SDK_AVAILABLE
        try
        {
            Application.Idle -= OnApplicationIdle;
        }
        catch
        {
            // Ignore detach error during host shutdown
        }
#endif

        while (_queue.TryDequeue(out QueuedWorkItem? item))
        {
            item.Fail(new HostExecutionException("PLUGIN_SHUTTING_DOWN", "AutoCAD plugin shut down before request ran.", retryable: false));
        }
    }
}
