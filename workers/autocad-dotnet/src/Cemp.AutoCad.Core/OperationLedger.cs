using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core;

public sealed class OperationLedgerEntry
{
    public required string OperationId { get; init; }
    public required string CapabilityId { get; init; }
    public required string CorrelationId { get; init; }
    public string State { get; set; } = "running";
    public string VerificationLevel { get; set; } = "Unverified";
    public string? EvidenceSha256 { get; set; }
    public string? Detail { get; set; }
    public DateTimeOffset UpdatedAtUtc { get; set; } = DateTimeOffset.UtcNow;
    public CancellationTokenSource? CancellationSource { get; set; }
}

public sealed class OperationLedger
{
    private readonly object _sync = new();
    private readonly Dictionary<string, OperationLedgerEntry> _entries = new(StringComparer.Ordinal);
    private readonly Queue<string> _completedOrder = new();
    private readonly int _maxEntries;

    public OperationLedger(int maxEntries = 512)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(maxEntries, 16);
        _maxEntries = maxEntries;
    }

    public int ActiveCount
    {
        get
        {
            lock (_sync)
            {
                return _entries.Values.Count(e => e.State == "running");
            }
        }
    }

    public CancellationTokenSource BeginOperation(
        string operationId,
        string capabilityId,
        string correlationId,
        ulong timeoutMs)
    {
        lock (_sync)
        {
            if (_entries.TryGetValue(operationId, out OperationLedgerEntry? existing))
            {
                throw new HostExecutionException(
                    "DUPLICATE_OPERATION_ID",
                    $"Operation '{operationId}' already exists in ledger with state '{existing.State}'.",
                    retryable: false);
            }

            var cts = timeoutMs > 0
                ? new CancellationTokenSource(TimeSpan.FromMilliseconds(timeoutMs))
                : new CancellationTokenSource();

            var entry = new OperationLedgerEntry
            {
                OperationId = operationId,
                CapabilityId = capabilityId,
                CorrelationId = correlationId,
                State = "running",
                VerificationLevel = "Unverified",
                CancellationSource = cts,
                UpdatedAtUtc = DateTimeOffset.UtcNow
            };

            _entries[operationId] = entry;
            return cts;
        }
    }

    public void CompleteOperation(
        string operationId,
        string state,
        string verificationLevel = "ContractVerified",
        string? evidenceSha256 = null,
        string? detail = null)
    {
        lock (_sync)
        {
            if (!_entries.TryGetValue(operationId, out OperationLedgerEntry? entry))
            {
                return;
            }

            entry.State = state;
            entry.VerificationLevel = verificationLevel;
            entry.EvidenceSha256 = evidenceSha256;
            entry.Detail = detail;
            entry.UpdatedAtUtc = DateTimeOffset.UtcNow;
            entry.CancellationSource?.Dispose();
            entry.CancellationSource = null;

            _completedOrder.Enqueue(operationId);
            while (_entries.Count > _maxEntries && _completedOrder.Count > 0)
            {
                string oldestId = _completedOrder.Dequeue();
                if (_entries.TryGetValue(oldestId, out OperationLedgerEntry? candidate) && candidate.State != "running")
                {
                    _entries.Remove(oldestId);
                }
            }
        }
    }

    public CancellationAckPayload RequestCancellation(string operationId, string reason)
    {
        lock (_sync)
        {
            if (!_entries.TryGetValue(operationId, out OperationLedgerEntry? entry))
            {
                return new CancellationAckPayload
                {
                    State = "not_found",
                    ExternalSideEffectsPossible = false,
                    Detail = $"Operation '{operationId}' was not found in the worker ledger."
                };
            }

            if (entry.State == "running" && entry.CancellationSource is not null)
            {
                try
                {
                    entry.CancellationSource.Cancel();
                }
                catch
                {
                    // Ignore already disposed CTS
                }
                entry.State = "cancelled";
                entry.Detail = $"Cancelled: {reason}";
                entry.UpdatedAtUtc = DateTimeOffset.UtcNow;

                return new CancellationAckPayload
                {
                    State = "cancelled",
                    ExternalSideEffectsPossible = false,
                    Detail = entry.Detail
                };
            }

            return new CancellationAckPayload
            {
                State = "completed_before_cancel",
                ExternalSideEffectsPossible = entry.State == "succeeded",
                Detail = $"Operation already finished in state '{entry.State}'."
            };
        }
    }

    public OperationStatusResponsePayload QueryStatus(string operationId, string requestedCapabilityId)
    {
        lock (_sync)
        {
            if (!_entries.TryGetValue(operationId, out OperationLedgerEntry? entry))
            {
                return new OperationStatusResponsePayload
                {
                    CapabilityId = requestedCapabilityId,
                    State = "unknown_operation",
                    VerificationLevel = "Unverified",
                    Detail = $"Operation '{operationId}' is not recorded in the worker ledger."
                };
            }

            return new OperationStatusResponsePayload
            {
                CapabilityId = entry.CapabilityId,
                State = entry.State,
                VerificationLevel = entry.VerificationLevel,
                EvidenceSha256 = entry.EvidenceSha256,
                Detail = entry.Detail
            };
        }
    }

    public bool IsCancellationAcknowledged(string operationId)
    {
        lock (_sync)
        {
            return _entries.TryGetValue(operationId, out OperationLedgerEntry? entry) && entry.State == "cancelled";
        }
    }
}
