using System.Collections.Concurrent;

namespace Cemp.Sap2000.Core;

/// <summary>
/// Dedicated single-thread persistent STA dispatcher.
/// Every COM object (cHelper, cOAPI, cSapModel) must be created, invoked, and released
/// exclusively on this STA thread to prevent cross-apartment marshaling faults.
/// </summary>
public sealed class StaDispatcher : IDisposable
{
    private sealed class WorkItem
    {
        public required Func<object?> Action { get; init; }
        public required TaskCompletionSource<object?> Completion { get; init; }
        public required CancellationToken CancellationToken { get; init; }
    }

    private readonly BlockingCollection<WorkItem> _queue = new();
    private readonly Thread _staThread;
    private readonly int _staThreadId;
    private volatile bool _disposed;

    public StaDispatcher(string threadName = "CempSap2000StaDispatcher")
    {
        using var started = new ManualResetEventSlim(false);
        var threadId = 0;

        _staThread = new Thread(() =>
        {
            threadId = Environment.CurrentManagedThreadId;
            started.Set();
            RunPump();
        })
        {
            Name = threadName,
            IsBackground = true,
        };

        if (OperatingSystem.IsWindows())
        {
            _staThread.SetApartmentState(ApartmentState.STA);
        }

        _staThread.Start();
        started.Wait();
        _staThreadId = threadId;
    }

    public int StaThreadId => _staThreadId;

    public bool IsOnStaThread => Environment.CurrentManagedThreadId == _staThreadId;

    public void AssertOnStaThread()
    {
        if (!IsOnStaThread)
        {
            throw new InvalidOperationException(
                $"COM STA affinity violation: expected thread {_staThreadId}, running on {Environment.CurrentManagedThreadId}.");
        }
    }

    public T Invoke<T>(Func<T> action, CancellationToken cancellationToken = default)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        if (IsOnStaThread)
        {
            return action();
        }

        var tcs = new TaskCompletionSource<object?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var item = new WorkItem
        {
            Action = () => action(),
            Completion = tcs,
            CancellationToken = cancellationToken,
        };

        try
        {
            _queue.Add(item, cancellationToken);
        }
        catch (InvalidOperationException ex)
        {
            throw new ObjectDisposedException(nameof(StaDispatcher), ex.Message);
        }

        using var reg = cancellationToken.Register(() => tcs.TrySetCanceled(cancellationToken));
        var result = tcs.Task.GetAwaiter().GetResult();
        return (T)result!;
    }

    public void Invoke(Action action, CancellationToken cancellationToken = default)
    {
        Invoke<object?>(() =>
        {
            action();
            return null;
        }, cancellationToken);
    }

    private void RunPump()
    {
        foreach (var item in _queue.GetConsumingEnumerable())
        {
            if (item.CancellationToken.IsCancellationRequested)
            {
                item.Completion.TrySetCanceled(item.CancellationToken);
                continue;
            }

            try
            {
                var result = item.Action();
                item.Completion.TrySetResult(result);
            }
            catch (OperationCanceledException oce)
            {
                item.Completion.TrySetCanceled(oce.CancellationToken);
            }
            catch (Exception ex)
            {
                item.Completion.TrySetException(ex);
            }
        }
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _queue.CompleteAdding();
        if (!IsOnStaThread && _staThread.IsAlive)
        {
            _staThread.Join(TimeSpan.FromSeconds(5));
        }
        _queue.Dispose();
    }
}
