using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;

namespace Cemp.AutoCad.Worker;

public sealed class AutoCadWorkerHost
{
    private readonly Stream _input;
    private readonly Stream _output;
    private readonly TextWriter _diagnosticWriter;
    private readonly string? _instanceDirOverride;
    private readonly bool _allowTestHostProcess;
    private readonly OperationLedger _ledger = new();
    private readonly SemaphoreSlim _outputLock = new(1, 1);
    private readonly SemaphoreSlim _bridgeLock = new(1, 1);

    private int _negotiatedMaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes;
    private ushort _negotiatedMinorVersion = WorkerProtocolConstants.CurrentMinor;
    private bool _handshakeCompleted;

    public AutoCadWorkerHost(
        Stream input,
        Stream output,
        TextWriter diagnosticWriter,
        string? instanceDirOverride = null,
        bool allowTestHostProcess = false)
    {
        _input = input ?? throw new ArgumentNullException(nameof(input));
        _output = output ?? throw new ArgumentNullException(nameof(output));
        _diagnosticWriter = diagnosticWriter ?? throw new ArgumentNullException(nameof(diagnosticWriter));
        _instanceDirOverride = instanceDirOverride;
        _allowTestHostProcess = allowTestHostProcess;
    }

    public static List<CapabilityContractDto> GetAdvertisedCapabilities() =>
    [
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapInstanceList,
            Description = "List running AutoCAD instances with the CEMP in-process plugin loaded.",
            RequiredPermission = "ReadOnly",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.instance.list.in.v1",
            OutputSchemaId = "cemp.autocad.instance.list.out.v1",
            Idempotency = "idempotent_read_only",
            RetryPolicy = "safe_read_only_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDocumentList,
            Description = "List open documents and drawing state in a running AutoCAD instance.",
            RequiredPermission = "ReadOnly",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.document.list.in.v1",
            OutputSchemaId = "cemp.autocad.document.list.out.v1",
            Idempotency = "idempotent_read_only",
            RetryPolicy = "safe_read_only_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingInspect,
            Description = "Perform typed, bounded, read-only inspection of AutoCAD drawing entities and layer state.",
            RequiredPermission = "ReadOnly",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.inspect.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.inspect.out.v1",
            Idempotency = "idempotent_read_only",
            RetryPolicy = "safe_read_only_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingPreviewChange,
            Description = "Preview and cryptographically bind safe, closed drawing mutation operations on active AutoCAD drawing.",
            RequiredPermission = "MutationPreview",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.preview_change.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.preview_change.out.v1",
            Idempotency = "idempotent_mutation",
            RetryPolicy = "never_retry_automatically"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingApplyChange,
            Description = "Apply approved, verified drawing mutation operations to active AutoCAD drawing with in-process readback.",
            RequiredPermission = "MutationApply",
            RequiresApproval = true,
            SupportsPreview = true,
            InputSchemaId = "cemp.autocad.drawing.apply_change.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.apply_change.out.v1",
            Idempotency = "non_idempotent_mutation",
            RetryPolicy = "reconciliation_required_before_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingExportDxfCopy,
            Description = "Export a copy of active AutoCAD drawing to DXF in staging directory for host-side verification.",
            RequiredPermission = "DeliverableExport",
            RequiresApproval = true,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.export_dxf_copy.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.export_dxf_copy.out.v1",
            Idempotency = "idempotent_mutation",
            RetryPolicy = "never_retry_automatically"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingQueryEntities,
            Description = "Query AutoCAD drawing entities with pagination, spatial bbox, layer, type, and handle filters.",
            RequiredPermission = "ReadOnly",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.query_entities.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.query_entities.out.v1",
            Idempotency = "idempotent_read_only",
            RetryPolicy = "safe_read_only_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapAnnotationsAndBlocksInspect,
            Description = "Inspect layers (frozen/locked/visual), blocks, cyclic references, annotations, layouts, and xrefs.",
            RequiredPermission = "ReadOnly",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.annotations_and_blocks_inspect.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.annotations_and_blocks_inspect.out.v1",
            Idempotency = "idempotent_read_only",
            RetryPolicy = "safe_read_only_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingEditPreview,
            Description = "Preview chunked AutoCAD drafting mutations and issue single-use HMAC-SHA256 preview token.",
            RequiredPermission = "MutationPreview",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.edit_preview.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.edit_preview.out.v1",
            Idempotency = "idempotent_mutation",
            RetryPolicy = "never_retry_automatically"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingEditApply,
            Description = "Apply approved AutoCAD drafting mutations in transactional chunks with readback verification.",
            RequiredPermission = "MutationApply",
            RequiresApproval = true,
            SupportsPreview = true,
            InputSchemaId = "cemp.autocad.drawing.edit_apply.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.edit_apply.out.v1",
            Idempotency = "non_idempotent_mutation",
            RetryPolicy = "reconciliation_required_before_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDocumentLifecyclePreview,
            Description = "Preview AutoCAD document lifecycle operation (open/save/save_as/layout/plot_pdf/purge/audit/xrefs).",
            RequiredPermission = "MutationPreview",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.document.preview.in.v1",
            OutputSchemaId = "cemp.autocad.document.preview.out.v1",
            Idempotency = "idempotent_mutation",
            RetryPolicy = "never_retry_automatically"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDocumentLifecycleApply,
            Description = "Apply approved AutoCAD document lifecycle operation with verified backups and artifact hashing.",
            RequiredPermission = "MutationApply",
            RequiresApproval = true,
            SupportsPreview = true,
            InputSchemaId = "cemp.autocad.document.apply.in.v1",
            OutputSchemaId = "cemp.autocad.document.apply.out.v1",
            Idempotency = "non_idempotent_mutation",
            RetryPolicy = "reconciliation_required_before_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingMeasureAndAnalyze,
            Description = "Compute exact pairwise 2D intersections and OSNAP points across selected AutoCAD entities.",
            RequiredPermission = "ReadOnly",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.measure_and_analyze.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.measure_and_analyze.out.v1",
            Idempotency = "idempotent_read_only",
            RetryPolicy = "safe_read_only_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapDrawingQaAndCompare,
            Description = "Run automated 2D spatial topology QA audit (duplicates, overlaps, near-gaps, overshoots, annotation collisions).",
            RequiredPermission = "ReadOnly",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.qa_and_compare.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.qa_and_compare.out.v1",
            Idempotency = "idempotent_read_only",
            RetryPolicy = "safe_read_only_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapLayerStylePreview,
            Description = "Preview AutoCAD layer governance, layer state, linetype, textstyle, dimstyle, mleaderstyle, and tablestyle mutations.",
            RequiredPermission = "MutationPreview",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.layer_style.preview.in.v1",
            OutputSchemaId = "cemp.autocad.layer_style.preview.out.v1",
            Idempotency = "idempotent_mutation",
            RetryPolicy = "never_retry_automatically"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapLayerStyleApply,
            Description = "Apply approved AutoCAD layer and style governance mutations with post-commit readback verification.",
            RequiredPermission = "MutationApply",
            RequiresApproval = true,
            SupportsPreview = true,
            InputSchemaId = "cemp.autocad.layer_style.apply.in.v1",
            OutputSchemaId = "cemp.autocad.layer_style.apply.out.v1",
            Idempotency = "non_idempotent_mutation",
            RetryPolicy = "reconciliation_required_before_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapBlockXrefPreview,
            Description = "Preview AutoCAD block definition, attribute sync, WBLOCK export, and workspace-contained XREF mutations.",
            RequiredPermission = "MutationPreview",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.block_xref.preview.in.v1",
            OutputSchemaId = "cemp.autocad.block_xref.preview.out.v1",
            Idempotency = "idempotent_mutation",
            RetryPolicy = "never_retry_automatically"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapBlockXrefApply,
            Description = "Apply approved AutoCAD block, attribute, WBLOCK, and XREF operations with readback verification.",
            RequiredPermission = "MutationApply",
            RequiresApproval = true,
            SupportsPreview = true,
            InputSchemaId = "cemp.autocad.block_xref.apply.in.v1",
            OutputSchemaId = "cemp.autocad.block_xref.apply.out.v1",
            Idempotency = "non_idempotent_mutation",
            RetryPolicy = "reconciliation_required_before_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapSelectAndFilter,
            Description = "Select and filter AutoCAD entities by window/polygon/fence, visual properties, annotation predicates, or deep text search.",
            RequiredPermission = "ReadOnly",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.drawing.select_and_filter.in.v1",
            OutputSchemaId = "cemp.autocad.drawing.select_and_filter.out.v1",
            Idempotency = "idempotent_read_only",
            RetryPolicy = "safe_read_only_retry"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapLayoutViewportPreview,
            Description = "Preview PaperSpace layout lifecycle, tab order and page setup, viewport creation/inspection/scale/lock, change_space, and multi-layout PDF plotting.",
            RequiredPermission = "MutationPreview",
            RequiresApproval = false,
            SupportsPreview = false,
            InputSchemaId = "cemp.autocad.layout_viewport.preview.in.v1",
            OutputSchemaId = "cemp.autocad.layout_viewport.preview.out.v1",
            Idempotency = "idempotent_mutation",
            RetryPolicy = "never_retry_automatically"
        },
        new CapabilityContractDto
        {
            Id = WorkerProtocolConstants.CapLayoutViewportApply,
            Description = "Apply approved PaperSpace layout, page setup, viewport, change_space, and multi-layout PDF batch plot operations with readback and PDF /MediaBox verification.",
            RequiredPermission = "MutationApply",
            RequiresApproval = true,
            SupportsPreview = true,
            InputSchemaId = "cemp.autocad.layout_viewport.apply.in.v1",
            OutputSchemaId = "cemp.autocad.layout_viewport.apply.out.v1",
            Idempotency = "non_idempotent_mutation",
            RetryPolicy = "reconciliation_required_before_retry"
        }
    ];

    public async Task<int> RunAsync(CancellationToken cancellationToken = default)
    {
        var inputReader = new BoundedStreamLineReader(_input, _negotiatedMaxFrameBytes);
        while (!cancellationToken.IsCancellationRequested)
        {
            string? rawLine;
            try
            {
                rawLine = await inputReader.ReadLineAsync(_negotiatedMaxFrameBytes, cancellationToken)
                    .ConfigureAwait(false);
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch (ProtocolValidationException pve)
            {
                await LogDiagnosticAsync($"frame_error code={pve.ErrorCode} msg={pve.Message}").ConfigureAwait(false);
                return 2;
            }

            if (rawLine is null)
            {
                break;
            }

            WorkerMessageEnvelopeDto envelope;
            try
            {
                envelope = JsonFraming.ParseEnvelopeFrame(rawLine, _negotiatedMaxFrameBytes);
            }
            catch (ProtocolValidationException pve)
            {
                await LogDiagnosticAsync($"envelope_parse_error code={pve.ErrorCode} msg={pve.Message}").ConfigureAwait(false);
                return 2;
            }

            switch (envelope.Message.Kind)
            {
                case "host_handshake":
                {
                    bool ok = await HandleHostHandshakeAsync(envelope, cancellationToken).ConfigureAwait(false);
                    if (!ok)
                    {
                        return 3;
                    }
                    break;
                }

                case "host_handshake_response":
                {
                    HostHandshakeResponsePayload? ack = envelope.Message.Body.Deserialize<HostHandshakeResponsePayload>(JsonFraming.DefaultOptions);
                    if (ack is not null && ack.MaxFrameBytes > 0)
                    {
                        _negotiatedMaxFrameBytes = Math.Clamp(ack.MaxFrameBytes, 1024, WorkerProtocolConstants.MaxAllowedFrameBytes);
                    }
                    _handshakeCompleted = true;
                    break;
                }

                case "handshake_rejection":
                {
                    await LogDiagnosticAsync("host rejected handshake; exiting").ConfigureAwait(false);
                    return 4;
                }

                case "health_query":
                {
                    await HandleHealthQueryAsync(envelope, cancellationToken).ConfigureAwait(false);
                    break;
                }

                case "operation_request":
                {
                    if (!_handshakeCompleted)
                    {
                        await LogDiagnosticAsync("operation_request received before handshake completion").ConfigureAwait(false);
                        return 5;
                    }
                    // Dispatch asynchronously so incoming cancellation_request messages can be processed concurrently
                    _ = Task.Run(() => HandleOperationRequestAsync(envelope, cancellationToken), CancellationToken.None);
                    break;
                }

                case "cancellation_request":
                {
                    await HandleCancellationRequestAsync(envelope, cancellationToken).ConfigureAwait(false);
                    break;
                }

                case "operation_status_query":
                {
                    await HandleOperationStatusQueryAsync(envelope, cancellationToken).ConfigureAwait(false);
                    break;
                }

                case "shutdown_request":
                {
                    await HandleShutdownRequestAsync(envelope, cancellationToken).ConfigureAwait(false);
                    return 0;
                }

                default:
                {
                    await LogDiagnosticAsync($"unexpected message kind '{envelope.Message.Kind}'").ConfigureAwait(false);
                    return 6;
                }
            }
        }

        return 0;
    }

    private async Task<bool> HandleHostHandshakeAsync(WorkerMessageEnvelopeDto envelope, CancellationToken cancellationToken)
    {
        HostHandshakePayload? hs;
        try
        {
            hs = envelope.Message.Body.Deserialize<HostHandshakePayload>(JsonFraming.DefaultOptions);
            if (hs is null)
            {
                throw new ProtocolValidationException("ERR_MALFORMED_HANDSHAKE", "HostHandshake payload was null.");
            }
            hs.HostProtocolRange.Validate();
        }
        catch (Exception ex)
        {
            await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
            {
                CorrelationId = envelope.CorrelationId,
                Message = WorkerMessageDto.Create("handshake_rejection", new HandshakeRejectionPayload
                {
                    ReasonCode = "ERR_MALFORMED_HANDSHAKE",
                    Message = ex.Message
                })
            }, cancellationToken).ConfigureAwait(false);
            return false;
        }

        if (!string.Equals(hs.ExpectedWorkerId, WorkerProtocolConstants.WorkerId, StringComparison.Ordinal))
        {
            await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
            {
                CorrelationId = envelope.CorrelationId,
                Message = WorkerMessageDto.Create("handshake_rejection", new HandshakeRejectionPayload
                {
                    ReasonCode = "ERR_WORKER_ID_MISMATCH",
                    Message = $"Expected '{WorkerProtocolConstants.WorkerId}', host requested '{hs.ExpectedWorkerId}'."
                })
            }, cancellationToken).ConfigureAwait(false);
            return false;
        }

        if (hs.MaxFrameBytes > 0)
        {
            _negotiatedMaxFrameBytes = Math.Clamp(hs.MaxFrameBytes, 1024, WorkerProtocolConstants.MaxAllowedFrameBytes);
        }
        _negotiatedMinorVersion = Math.Min(hs.HostProtocolRange.MaxMinor, WorkerProtocolConstants.CurrentMinor);

        WorkerHealthStatusDto health = await EvaluateCurrentHealthAsync(cancellationToken).ConfigureAwait(false);

        var descriptor = new WorkerDescriptorDto
        {
            WorkerId = WorkerProtocolConstants.WorkerId,
            DisplayName = "CEMP AutoCAD .NET Worker Shim",
            ImplementationVersion = "0.1.0",
            Runtime = "DotNet",
            Target = ApplicationTargetDto.ForAutoCad(null),
            SupportedPlatforms =
            [
                new PlatformConstraint { Os = "windows", Arch = "x86_64" }
            ],
            ProtocolRange = new ProtocolVersionRange
            {
                ProtocolId = WorkerProtocolConstants.ProtocolId,
                Major = WorkerProtocolConstants.CurrentMajor,
                MinMinor = 0,
                MaxMinor = WorkerProtocolConstants.CurrentMinor
            },
            StartupRequirements = new WorkerStartupRequirementsDto
            {
                RequiresInstalledApplication = true,
                RequiredRuntimeVersion = ".NET 10.0",
                SingleFlightOnly = true,
                MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
            },
            Capabilities = GetAdvertisedCapabilities(),
            Health = health
        };

        var hello = new WorkerHelloPayload
        {
            Descriptor = descriptor
        };

        await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
        {
            CorrelationId = envelope.CorrelationId,
            TimestampUtc = DateTimeOffset.UtcNow.ToString("O"),
            Message = WorkerMessageDto.Create("worker_hello", hello)
        }, cancellationToken).ConfigureAwait(false);

        return true;
    }

    private async Task HandleHealthQueryAsync(WorkerMessageEnvelopeDto envelope, CancellationToken cancellationToken)
    {
        _ = envelope.Message.Body.Deserialize<HealthQueryPayload>(JsonFraming.DefaultOptions);
        WorkerHealthStatusDto health = await EvaluateCurrentHealthAsync(cancellationToken).ConfigureAwait(false);

        var resp = new HealthResponsePayload
        {
            WorkerId = WorkerProtocolConstants.WorkerId,
            Health = health,
            ActiveOperations = _ledger.ActiveCount
        };

        await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
        {
            CorrelationId = envelope.CorrelationId,
            TimestampUtc = DateTimeOffset.UtcNow.ToString("O"),
            Message = WorkerMessageDto.Create("health_response", resp)
        }, cancellationToken).ConfigureAwait(false);
    }

    private async Task<WorkerHealthStatusDto> EvaluateCurrentHealthAsync(CancellationToken cancellationToken)
    {
        var (validRecords, _) = InstanceDiscovery.DiscoverValidRecords(_instanceDirOverride, _allowTestHostProcess);
        if (validRecords.Count == 0)
        {
            return WorkerHealthStatusDto.Degraded("No AutoCAD instance with CEMP plugin attached.");
        }

        int reachableCount = 0;
        foreach (AutoCadInstanceRecord rec in validRecords)
        {
            if (await NamedPipeBridgeClient.ProbeReachabilityAsync(rec, 400, cancellationToken, _allowTestHostProcess).ConfigureAwait(false))
            {
                reachableCount++;
            }
        }

        if (reachableCount == 0)
        {
            return WorkerHealthStatusDto.Degraded($"Discovered {validRecords.Count} AutoCAD instance record(s), but bridge pipe is unreachable.");
        }

        return WorkerHealthStatusDto.Healthy($"Attached to {reachableCount} reachable AutoCAD instance(s).");
    }

    private async Task HandleOperationRequestAsync(WorkerMessageEnvelopeDto envelope, CancellationToken hostToken)
    {
        string operationId = envelope.OperationId!;
        string correlationId = envelope.CorrelationId;

        VersionedOperationRequestDto? req;
        try
        {
            req = envelope.Message.Body.Deserialize<VersionedOperationRequestDto>(JsonFraming.DefaultOptions);
            if (req is null)
            {
                throw new ProtocolValidationException("ERR_MALFORMED_OPERATION_REQUEST", "Operation request body was null.");
            }
        }
        catch (Exception ex)
        {
            await SendOperationFailureAsync(
                correlationId,
                operationId,
                "unknown",
                "ERR_MALFORMED_OPERATION_REQUEST",
                ex.Message,
                retryable: false,
                hostToken).ConfigureAwait(false);
            return;
        }

        string capabilityId = req.CapabilityId;
        ulong timeoutMs = req.Deadline.TimeoutMs > 0 ? req.Deadline.TimeoutMs : 5000UL;

        CancellationTokenSource opCts;
        try
        {
            opCts = _ledger.BeginOperation(operationId, capabilityId, correlationId, timeoutMs);
        }
        catch (HostExecutionException hex)
        {
            await SendOperationFailureAsync(
                correlationId,
                operationId,
                capabilityId,
                hex.ErrorCode,
                hex.Message,
                hex.Retryable,
                hostToken).ConfigureAwait(false);
            return;
        }

        using var linkedCts = CancellationTokenSource.CreateLinkedTokenSource(hostToken, opCts.Token);

        try
        {
            VersionedOperationResponseDto response = await DispatchCapabilityAsync(
                operationId,
                correlationId,
                req,
                timeoutMs,
                linkedCts.Token).ConfigureAwait(false);

            if (_ledger.IsCancellationAcknowledged(operationId))
            {
                // Cancellation was requested and acknowledged via HandleCancellationRequestAsync
                return;
            }

            _ledger.CompleteOperation(
                operationId,
                response.State,
                response.VerificationLevel,
                response.EvidenceSha256,
                response.Error?.Message);

            await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
            {
                CorrelationId = correlationId,
                OperationId = operationId,
                TimestampUtc = DateTimeOffset.UtcNow.ToString("O"),
                Message = WorkerMessageDto.Create("operation_response", response)
            }, hostToken).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (_ledger.IsCancellationAcknowledged(operationId))
        {
            // Cancelled via cancellation_request
            _ledger.CompleteOperation(operationId, "cancelled", "Called", null, "Operation cancelled.");
        }
        catch (HostExecutionException hex)
        {
            if (_ledger.IsCancellationAcknowledged(operationId))
            {
                return;
            }
            bool isMutation = string.Equals(capabilityId, WorkerProtocolConstants.CapDrawingApplyChange, StringComparison.Ordinal);
            bool isDisconnectOrTimeout = hex.ErrorCode is "BRIDGE_DISCONNECTED" or "BRIDGE_CONNECT_TIMEOUT" or "BRIDGE_DISPATCH_TIMEOUT";
            string state = (isMutation && isDisconnectOrTimeout) ? "uncertain" : "failed";
            bool retryable = (isMutation && isDisconnectOrTimeout) ? false : hex.Retryable;

            _ledger.CompleteOperation(operationId, state, "Called", null, hex.Message);
            await SendOperationFailureAsync(
                correlationId,
                operationId,
                capabilityId,
                hex.ErrorCode,
                hex.Message,
                retryable: retryable,
                hostToken,
                state: state).ConfigureAwait(false);
        }
        catch (ProtocolValidationException pve)
        {
            if (_ledger.IsCancellationAcknowledged(operationId))
            {
                return;
            }
            _ledger.CompleteOperation(operationId, "failed", "Called", null, pve.Message);
            await SendOperationFailureAsync(
                correlationId,
                operationId,
                capabilityId,
                pve.ErrorCode,
                pve.Message,
                retryable: false,
                hostToken).ConfigureAwait(false);
        }
        catch (Exception ex)
        {
            if (_ledger.IsCancellationAcknowledged(operationId))
            {
                return;
            }
            bool isMutation = string.Equals(capabilityId, WorkerProtocolConstants.CapDrawingApplyChange, StringComparison.Ordinal);
            string state = isMutation ? "uncertain" : "failed";

            _ledger.CompleteOperation(operationId, state, "Called", null, ex.Message);
            await SendOperationFailureAsync(
                correlationId,
                operationId,
                capabilityId,
                "WORKER_EXECUTION_ERROR",
                ex.Message,
                retryable: false,
                hostToken,
                state: state).ConfigureAwait(false);
        }
    }

    private async Task<VersionedOperationResponseDto> DispatchCapabilityAsync(
        string operationId,
        string correlationId,
        VersionedOperationRequestDto req,
        ulong timeoutMs,
        CancellationToken cancellationToken)
    {
        switch (req.CapabilityId)
        {
            case WorkerProtocolConstants.CapInstanceList:
            {
                InstanceListRequest listReq;
                try
                {
                    listReq = req.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new InstanceListRequest()
                        : req.Payload.Deserialize<InstanceListRequest>(JsonFraming.DefaultOptions) ?? new InstanceListRequest();
                }
                catch (JsonException ex)
                {
                    throw new ProtocolValidationException("ERR_INVALID_PAYLOAD", $"Invalid payload for {req.CapabilityId}: {ex.Message}");
                }

                var (validRecords, skippedRecords) = InstanceDiscovery.DiscoverValidRecords(_instanceDirOverride, _allowTestHostProcess, cleanupStaleRecords: true);
                var summaries = new List<DiscoveredInstanceSummary>(validRecords.Count);

                foreach (AutoCadInstanceRecord rec in validRecords)
                {
                    bool reachable = await NamedPipeBridgeClient.ProbeReachabilityAsync(rec, 500, cancellationToken, _allowTestHostProcess).ConfigureAwait(false);
                    if (reachable || listReq.IncludeUnreachable)
                    {
                        summaries.Add(new DiscoveredInstanceSummary
                        {
                            InstanceId = rec.InstanceId,
                            Pid = rec.Pid,
                            ProcessStartTimeUtc = rec.ProcessStartTimeUtc,
                            ExecutablePath = rec.ExecutablePath,
                            ProductName = rec.ProductName,
                            ProductSeries = rec.ProductSeries,
                            ProductVersion = rec.ProductVersion,
                            HostedRuntime = rec.HostedRuntime,
                            PluginVersion = rec.PluginVersion,
                            BridgeReachable = reachable
                        });
                    }
                    else
                    {
                        skippedRecords.Add(new SkippedInstanceDiagnostic
                        {
                            RecordFile = $"instance-{rec.Pid}-{rec.InstanceId}.json",
                            ReasonCode = "BRIDGE_PIPE_UNREACHABLE",
                            Message = $"Process PID {rec.Pid} is alive, but Named Pipe '{rec.PipeName}' did not respond."
                        });
                    }
                }

                var output = new InstanceListResponse
                {
                    Instances = summaries,
                    SkippedRecords = skippedRecords
                };

                return new VersionedOperationResponseDto
                {
                    CapabilityId = req.CapabilityId,
                    State = "succeeded",
                    Data = JsonSerializer.SerializeToElement(output, JsonFraming.DefaultOptions),
                    VerificationLevel = "ContractVerified"
                };
            }

            case WorkerProtocolConstants.CapDocumentList:
            {
                DocumentListRequest docReq;
                try
                {
                    docReq = req.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new DocumentListRequest()
                        : req.Payload.Deserialize<DocumentListRequest>(JsonFraming.DefaultOptions) ?? new DocumentListRequest();
                }
                catch (JsonException ex)
                {
                    throw new ProtocolValidationException("ERR_INVALID_PAYLOAD", $"Invalid payload for {req.CapabilityId}: {ex.Message}");
                }

                AutoCadInstanceRecord target = InstanceDiscovery.SelectTargetInstance(
                    docReq.InstanceId,
                    _instanceDirOverride,
                    _allowTestHostProcess);

                var bridgeReq = new BridgeCommandRequest
                {
                    CorrelationId = $"br-{correlationId}",
                    OperationId = operationId,
                    Command = BridgeProtocolConstants.CmdDocumentList,
                    TimeoutMs = timeoutMs,
                    Payload = JsonSerializer.SerializeToElement(docReq, JsonFraming.DefaultOptions)
                };

                BridgeCommandResponse bridgeResp;
                await _bridgeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
                try
                {
                    bridgeResp = await NamedPipeBridgeClient.SendRequestAsync(
                        target,
                        bridgeReq,
                        connectTimeoutMs: (int)Math.Clamp(timeoutMs / 2, 300UL, 3000UL),
                        cancellationToken: cancellationToken,
                        allowTestFallback: _allowTestHostProcess).ConfigureAwait(false);
                }
                finally
                {
                    _bridgeLock.Release();
                }

                if (!bridgeResp.Succeeded)
                {
                    StructuredWorkerErrorDto err = bridgeResp.Error
                        ?? StructuredWorkerErrorDto.Create("BRIDGE_COMMAND_FAILED", "AutoCAD plugin reported command failure.");
                    return new VersionedOperationResponseDto
                    {
                        CapabilityId = req.CapabilityId,
                        State = "failed",
                        Error = err,
                        Warnings = bridgeResp.Warnings,
                        VerificationLevel = "Called"
                    };
                }

                return new VersionedOperationResponseDto
                {
                    CapabilityId = req.CapabilityId,
                    State = "succeeded",
                    Data = bridgeResp.Data,
                    Warnings = bridgeResp.Warnings,
                    VerificationLevel = "ContractVerified"
                };
            }

            case WorkerProtocolConstants.CapDrawingInspect:
            {
                DrawingInspectRequest inspectReq;
                try
                {
                    inspectReq = req.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new DrawingInspectRequest()
                        : req.Payload.Deserialize<DrawingInspectRequest>(JsonFraming.DefaultOptions) ?? new DrawingInspectRequest();
                }
                catch (JsonException ex)
                {
                    throw new ProtocolValidationException("ERR_INVALID_PAYLOAD", $"Invalid payload for {req.CapabilityId}: {ex.Message}");
                }

                if (inspectReq.PageSize.HasValue && (inspectReq.PageSize.Value <= 0 || inspectReq.PageSize.Value > InspectionConstants.MaxPageSize))
                {
                    throw new ProtocolValidationException("ERR_INVALID_PAGE_SIZE", $"page_size must be between 1 and {InspectionConstants.MaxPageSize}");
                }
                if (inspectReq.EntityCap.HasValue && (inspectReq.EntityCap.Value <= 0 || inspectReq.EntityCap.Value > InspectionConstants.MaxEntityCap))
                {
                    throw new ProtocolValidationException("ERR_INVALID_ENTITY_CAP", $"entity_cap must be between 1 and {InspectionConstants.MaxEntityCap}");
                }

                AutoCadInstanceRecord target = InstanceDiscovery.SelectTargetInstance(
                    inspectReq.InstanceId,
                    _instanceDirOverride,
                    _allowTestHostProcess);

                var bridgeReq = new BridgeCommandRequest
                {
                    CorrelationId = $"br-{correlationId}",
                    OperationId = operationId,
                    Command = BridgeProtocolConstants.CmdDrawingInspect,
                    TimeoutMs = timeoutMs,
                    Payload = JsonSerializer.SerializeToElement(inspectReq, JsonFraming.DefaultOptions)
                };

                BridgeCommandResponse bridgeResp;
                await _bridgeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
                try
                {
                    bridgeResp = await NamedPipeBridgeClient.SendRequestAsync(
                        target,
                        bridgeReq,
                        connectTimeoutMs: (int)Math.Clamp(timeoutMs / 2, 300UL, 5000UL),
                        cancellationToken: cancellationToken,
                        allowTestFallback: _allowTestHostProcess).ConfigureAwait(false);
                }
                finally
                {
                    _bridgeLock.Release();
                }

                if (!bridgeResp.Succeeded)
                {
                    StructuredWorkerErrorDto err = bridgeResp.Error
                        ?? StructuredWorkerErrorDto.Create("BRIDGE_COMMAND_FAILED", "AutoCAD plugin reported inspect failure.");
                    return new VersionedOperationResponseDto
                    {
                        CapabilityId = req.CapabilityId,
                        State = "failed",
                        Error = err,
                        Warnings = bridgeResp.Warnings,
                        VerificationLevel = "Called"
                    };
                }

                return new VersionedOperationResponseDto
                {
                    CapabilityId = req.CapabilityId,
                    State = "succeeded",
                    Data = bridgeResp.Data,
                    Warnings = bridgeResp.Warnings,
                    VerificationLevel = "ContractVerified"
                };
            }

            case WorkerProtocolConstants.CapDrawingPreviewChange:
            {
                DrawingPreviewRequest previewReq;
                try
                {
                    previewReq = req.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new DrawingPreviewRequest()
                        : req.Payload.Deserialize<DrawingPreviewRequest>(JsonFraming.DefaultOptions) ?? new DrawingPreviewRequest();
                    previewReq.Validate();
                }
                catch (ProtocolValidationException)
                {
                    throw;
                }
                catch (JsonException ex)
                {
                    throw new ProtocolValidationException("ERR_INVALID_PAYLOAD", $"Invalid payload for {req.CapabilityId}: {ex.Message}");
                }

                AutoCadInstanceRecord target = InstanceDiscovery.SelectTargetInstance(
                    previewReq.InstanceId,
                    _instanceDirOverride,
                    _allowTestHostProcess);

                var bridgeReq = new BridgeCommandRequest
                {
                    CorrelationId = $"br-{correlationId}",
                    OperationId = operationId,
                    Command = BridgeProtocolConstants.CmdDrawingPreviewChange,
                    TimeoutMs = timeoutMs,
                    Payload = JsonSerializer.SerializeToElement(previewReq, JsonFraming.DefaultOptions)
                };

                BridgeCommandResponse bridgeResp;
                await _bridgeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
                try
                {
                    bridgeResp = await NamedPipeBridgeClient.SendRequestAsync(
                        target,
                        bridgeReq,
                        connectTimeoutMs: (int)Math.Clamp(timeoutMs / 2, 300UL, 5000UL),
                        cancellationToken: cancellationToken,
                        allowTestFallback: _allowTestHostProcess).ConfigureAwait(false);
                }
                finally
                {
                    _bridgeLock.Release();
                }

                if (!bridgeResp.Succeeded)
                {
                    StructuredWorkerErrorDto err = bridgeResp.Error
                        ?? StructuredWorkerErrorDto.Create("BRIDGE_COMMAND_FAILED", "AutoCAD plugin reported preview failure.");
                    return new VersionedOperationResponseDto
                    {
                        CapabilityId = req.CapabilityId,
                        State = "failed",
                        Error = err,
                        Warnings = bridgeResp.Warnings,
                        VerificationLevel = "Called"
                    };
                }

                return new VersionedOperationResponseDto
                {
                    CapabilityId = req.CapabilityId,
                    State = "succeeded",
                    Data = bridgeResp.Data,
                    Warnings = bridgeResp.Warnings,
                    VerificationLevel = "ContractVerified"
                };
            }

            case WorkerProtocolConstants.CapDrawingApplyChange:
            {
                DrawingApplyRequest applyReq;
                try
                {
                    applyReq = req.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new DrawingApplyRequest()
                        : req.Payload.Deserialize<DrawingApplyRequest>(JsonFraming.DefaultOptions) ?? new DrawingApplyRequest();
                    applyReq.Validate();
                }
                catch (ProtocolValidationException)
                {
                    throw;
                }
                catch (JsonException ex)
                {
                    throw new ProtocolValidationException("ERR_INVALID_PAYLOAD", $"Invalid payload for {req.CapabilityId}: {ex.Message}");
                }

                AutoCadInstanceRecord target = InstanceDiscovery.SelectTargetInstance(
                    applyReq.InstanceId,
                    _instanceDirOverride,
                    _allowTestHostProcess);

                var bridgeReq = new BridgeCommandRequest
                {
                    CorrelationId = $"br-{correlationId}",
                    OperationId = operationId,
                    Command = BridgeProtocolConstants.CmdDrawingApplyChange,
                    TimeoutMs = timeoutMs,
                    Payload = JsonSerializer.SerializeToElement(applyReq, JsonFraming.DefaultOptions)
                };

                BridgeCommandResponse bridgeResp;
                await _bridgeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
                try
                {
                    bridgeResp = await NamedPipeBridgeClient.SendRequestAsync(
                        target,
                        bridgeReq,
                        connectTimeoutMs: (int)Math.Clamp(timeoutMs / 2, 300UL, 5000UL),
                        cancellationToken: cancellationToken,
                        allowTestFallback: _allowTestHostProcess).ConfigureAwait(false);
                }
                finally
                {
                    _bridgeLock.Release();
                }

                if (!bridgeResp.Succeeded)
                {
                    StructuredWorkerErrorDto err = bridgeResp.Error
                        ?? StructuredWorkerErrorDto.Create("BRIDGE_COMMAND_FAILED", "AutoCAD plugin reported apply failure.");
                    return new VersionedOperationResponseDto
                    {
                        CapabilityId = req.CapabilityId,
                        State = "failed",
                        Error = err,
                        Warnings = bridgeResp.Warnings,
                        VerificationLevel = "Called"
                    };
                }

                return new VersionedOperationResponseDto
                {
                    CapabilityId = req.CapabilityId,
                    State = "succeeded",
                    Data = bridgeResp.Data,
                    Warnings = bridgeResp.Warnings,
                    VerificationLevel = "ContractVerified"
                };
            }

            case WorkerProtocolConstants.CapDrawingExportDxfCopy:
            {
                ExportDxfCopyRequest exportReq;
                try
                {
                    exportReq = req.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                        ? new ExportDxfCopyRequest()
                        : req.Payload.Deserialize<ExportDxfCopyRequest>(JsonFraming.DefaultOptions) ?? new ExportDxfCopyRequest();
                    exportReq.Validate();
                }
                catch (ProtocolValidationException)
                {
                    throw;
                }
                catch (JsonException ex)
                {
                    throw new ProtocolValidationException("ERR_INVALID_PAYLOAD", $"Invalid payload for {req.CapabilityId}: {ex.Message}");
                }

                AutoCadInstanceRecord target = InstanceDiscovery.SelectTargetInstance(
                    exportReq.InstanceId,
                    _instanceDirOverride,
                    _allowTestHostProcess);

                var bridgeReq = new BridgeCommandRequest
                {
                    CorrelationId = $"br-{correlationId}",
                    OperationId = operationId,
                    Command = BridgeProtocolConstants.CmdDrawingExportDxfCopy,
                    TimeoutMs = timeoutMs,
                    Payload = JsonSerializer.SerializeToElement(exportReq, JsonFraming.DefaultOptions)
                };

                BridgeCommandResponse bridgeResp;
                await _bridgeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
                try
                {
                    bridgeResp = await NamedPipeBridgeClient.SendRequestAsync(
                        target,
                        bridgeReq,
                        connectTimeoutMs: (int)Math.Clamp(timeoutMs / 2, 300UL, 5000UL),
                        cancellationToken: cancellationToken,
                        allowTestFallback: _allowTestHostProcess).ConfigureAwait(false);
                }
                finally
                {
                    _bridgeLock.Release();
                }

                if (!bridgeResp.Succeeded)
                {
                    StructuredWorkerErrorDto err = bridgeResp.Error
                        ?? StructuredWorkerErrorDto.Create("BRIDGE_COMMAND_FAILED", "AutoCAD plugin reported export failure.");
                    return new VersionedOperationResponseDto
                    {
                        CapabilityId = req.CapabilityId,
                        State = "failed",
                        Error = err,
                        Warnings = bridgeResp.Warnings,
                        VerificationLevel = "Called"
                    };
                }

                return new VersionedOperationResponseDto
                {
                    CapabilityId = req.CapabilityId,
                    State = "succeeded",
                    Data = bridgeResp.Data,
                    VerificationLevel = "ContractVerified"
                };
            }

            case WorkerProtocolConstants.CapDrawingQueryEntities:
                return await DispatchH3BridgeCapabilityAsync<AutoCadQueryEntitiesRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdDrawingQueryEntities,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapAnnotationsAndBlocksInspect:
                return await DispatchH3BridgeCapabilityAsync<AutoCadAnnotationsAndBlocksRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdAnnotationsAndBlocksInspect,
                    r => r.InstanceId,
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapDrawingEditPreview:
                return await DispatchH3BridgeCapabilityAsync<AutoCadEditPreviewRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdDrawingEditPreview,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapDrawingEditApply:
                return await DispatchH3BridgeCapabilityAsync<AutoCadEditApplyRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdDrawingEditApply,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapDocumentLifecyclePreview:
                return await DispatchH3BridgeCapabilityAsync<AutoCadDocumentLifecycleRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdDocumentLifecyclePreview,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapDocumentLifecycleApply:
                return await DispatchH3BridgeCapabilityAsync<AutoCadDocumentApplyRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdDocumentLifecycleApply,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapDrawingMeasureAndAnalyze:
                return await DispatchH3BridgeCapabilityAsync<AutoCadMeasureAndAnalyzeRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdMeasureAndAnalyze,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapDrawingQaAndCompare:
                return await DispatchH3BridgeCapabilityAsync<AutoCadQaAndCompareRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdQaAndCompare,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapLayerStylePreview:
                return await DispatchH3BridgeCapabilityAsync<AutoCadLayerStylePreviewRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdLayerStylePreview,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapLayerStyleApply:
                return await DispatchH3BridgeCapabilityAsync<AutoCadLayerStyleApplyRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdLayerStyleApply,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapBlockXrefPreview:
                return await DispatchH3BridgeCapabilityAsync<AutoCadBlockXrefPreviewRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdBlockXrefPreview,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapBlockXrefApply:
                return await DispatchH3BridgeCapabilityAsync<AutoCadBlockXrefApplyRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdBlockXrefApply,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapSelectAndFilter:
                return await DispatchH3BridgeCapabilityAsync<AutoCadSelectAndFilterRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdSelectAndFilter,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapLayoutViewportPreview:
                return await DispatchH3BridgeCapabilityAsync<AutoCadLayoutViewportPreviewRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdLayoutViewportPreview,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            case WorkerProtocolConstants.CapLayoutViewportApply:
                return await DispatchH3BridgeCapabilityAsync<AutoCadLayoutViewportApplyRequest>(
                    operationId, correlationId, req, timeoutMs,
                    BridgeProtocolConstants.CmdLayoutViewportApply,
                    r => { r.Validate(); return r.InstanceId; },
                    cancellationToken).ConfigureAwait(false);

            default:
                throw new HostExecutionException(
                    "ERR_UNSUPPORTED_CAPABILITY",
                    $"Capability '{req.CapabilityId}' is not supported by {WorkerProtocolConstants.WorkerId}.",
                    retryable: false);
        }
    }

    private async Task<VersionedOperationResponseDto> DispatchH3BridgeCapabilityAsync<TReq>(
        string operationId,
        string correlationId,
        VersionedOperationRequestDto req,
        ulong timeoutMs,
        string bridgeCommand,
        Func<TReq, string?> validateAndGetInstanceId,
        CancellationToken cancellationToken) where TReq : class, new()
    {
        TReq typedReq;
        try
        {
            if (req.InputArtifacts is { Count: > 0 })
            {
                typedReq = ArtifactTransportHelper.ReadVerifiedJsonInputArtifact<TReq>(
                    req.ArtifactRoot ?? string.Empty,
                    req.InputArtifacts[0],
                    operationId);
            }
            else
            {
                typedReq = req.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
                    ? new TReq()
                    : req.Payload.Deserialize<TReq>(JsonFraming.DefaultOptions) ?? new TReq();
            }
        }
        catch (ProtocolValidationException)
        {
            throw;
        }
        catch (JsonException ex)
        {
            throw new ProtocolValidationException("ERR_INVALID_PAYLOAD", $"Invalid payload for {req.CapabilityId}: {ex.Message}");
        }

        string? instanceId = validateAndGetInstanceId(typedReq);

        AutoCadInstanceRecord target = InstanceDiscovery.SelectTargetInstance(
            instanceId,
            _instanceDirOverride,
            _allowTestHostProcess);

        var bridgeReq = new BridgeCommandRequest
        {
            CorrelationId = $"br-{correlationId}",
            OperationId = operationId,
            Command = bridgeCommand,
            TimeoutMs = timeoutMs,
            Payload = JsonSerializer.SerializeToElement(typedReq, JsonFraming.DefaultOptions)
        };

        BridgeCommandResponse bridgeResp;
        await _bridgeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            bridgeResp = await NamedPipeBridgeClient.SendRequestAsync(
                target,
                bridgeReq,
                connectTimeoutMs: (int)Math.Clamp(timeoutMs / 2, 300UL, 5000UL),
                maxFrameBytes: BridgeProtocolConstants.MaxAllowedBridgeFrameBytes,
                cancellationToken: cancellationToken,
                allowTestFallback: _allowTestHostProcess).ConfigureAwait(false);
        }
        finally
        {
            _bridgeLock.Release();
        }

        if (!bridgeResp.Succeeded)
        {
            StructuredWorkerErrorDto err = bridgeResp.Error
                ?? StructuredWorkerErrorDto.Create("BRIDGE_COMMAND_FAILED", $"AutoCAD plugin reported '{bridgeCommand}' failure.");
            return new VersionedOperationResponseDto
            {
                CapabilityId = req.CapabilityId,
                State = "failed",
                Error = err,
                Warnings = bridgeResp.Warnings,
                VerificationLevel = "Called"
            };
        }

        // cemp.artifact_transport.v1 offload: keep NDJSON frames well under maxFrameBytes when output_slots are provided.
        if (bridgeResp.Data.HasValue && req.OutputSlots is { Count: > 0 } && !string.IsNullOrWhiteSpace(req.ArtifactRoot))
        {
            byte[] utf8 = JsonSerializer.SerializeToUtf8Bytes(bridgeResp.Data.Value, JsonFraming.DefaultOptions);
            int inlineThreshold = Math.Min(ArtifactTransportHelper.DefaultInlineOffloadThresholdBytes, Math.Max(16384, _negotiatedMaxFrameBytes - 32768));
            if (utf8.Length > inlineThreshold)
            {
                ArtifactFileRefDto outRef = ArtifactTransportHelper.WriteVerifiedBytesOutputArtifact(
                    req.ArtifactRoot!,
                    req.OutputSlots[0],
                    operationId,
                    utf8);
                return new VersionedOperationResponseDto
                {
                    CapabilityId = req.CapabilityId,
                    State = "succeeded",
                    Data = JsonSerializer.SerializeToElement(new
                    {
                        offloaded_to_artifact = true,
                        artifact_id = outRef.ArtifactId,
                        byte_length = outRef.ByteLength,
                        sha256 = outRef.Sha256
                    }, JsonFraming.DefaultOptions),
                    Warnings = bridgeResp.Warnings,
                    VerificationLevel = "ContractVerified",
                    EvidenceSha256 = outRef.Sha256,
                    OutputArtifacts = [outRef]
                };
            }
        }

        return new VersionedOperationResponseDto
        {
            CapabilityId = req.CapabilityId,
            State = "succeeded",
            Data = bridgeResp.Data,
            Warnings = bridgeResp.Warnings,
            VerificationLevel = "ContractVerified"
        };
    }

    private async Task SendOperationFailureAsync(
        string correlationId,
        string operationId,
        string capabilityId,
        string errorCode,
        string message,
        bool retryable,
        CancellationToken cancellationToken,
        string state = "failed")
    {
        var resp = new VersionedOperationResponseDto
        {
            CapabilityId = capabilityId,
            State = state,
            Error = StructuredWorkerErrorDto.Create(errorCode, message, retryable),
            VerificationLevel = "Called"
        };

        await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
        {
            CorrelationId = correlationId,
            OperationId = operationId,
            TimestampUtc = DateTimeOffset.UtcNow.ToString("O"),
            Message = WorkerMessageDto.Create("operation_response", resp)
        }, cancellationToken).ConfigureAwait(false);
    }

    private async Task HandleCancellationRequestAsync(WorkerMessageEnvelopeDto envelope, CancellationToken cancellationToken)
    {
        string operationId = envelope.OperationId!;
        CancellationRequestPayload? req = envelope.Message.Body.Deserialize<CancellationRequestPayload>(JsonFraming.DefaultOptions);
        CancellationAckPayload ack = _ledger.RequestCancellation(operationId, req?.Reason ?? "host requested cancellation");

        await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
        {
            CorrelationId = envelope.CorrelationId,
            OperationId = operationId,
            TimestampUtc = DateTimeOffset.UtcNow.ToString("O"),
            Message = WorkerMessageDto.Create("cancellation_ack", ack)
        }, cancellationToken).ConfigureAwait(false);
    }

    private async Task HandleOperationStatusQueryAsync(WorkerMessageEnvelopeDto envelope, CancellationToken cancellationToken)
    {
        string operationId = envelope.OperationId!;
        OperationStatusQueryPayload? query = envelope.Message.Body.Deserialize<OperationStatusQueryPayload>(JsonFraming.DefaultOptions);
        OperationStatusResponsePayload status = _ledger.QueryStatus(operationId, query?.CapabilityId ?? "unknown");

        await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
        {
            CorrelationId = envelope.CorrelationId,
            OperationId = operationId,
            TimestampUtc = DateTimeOffset.UtcNow.ToString("O"),
            Message = WorkerMessageDto.Create("operation_status_response", status)
        }, cancellationToken).ConfigureAwait(false);
    }

    private async Task HandleShutdownRequestAsync(WorkerMessageEnvelopeDto envelope, CancellationToken cancellationToken)
    {
        _ = envelope.Message.Body.Deserialize<ShutdownRequestPayload>(JsonFraming.DefaultOptions);
        var ack = new ShutdownAckPayload
        {
            WorkerId = WorkerProtocolConstants.WorkerId,
            CleanExit = true
        };

        await SendEnvelopeAsync(new WorkerMessageEnvelopeDto
        {
            CorrelationId = envelope.CorrelationId,
            TimestampUtc = DateTimeOffset.UtcNow.ToString("O"),
            Message = WorkerMessageDto.Create("shutdown_ack", ack)
        }, cancellationToken).ConfigureAwait(false);
    }

    private async Task SendEnvelopeAsync(WorkerMessageEnvelopeDto envelope, CancellationToken cancellationToken)
    {
        envelope.ProtocolVersion.Minor = _negotiatedMinorVersion;
        string frame = JsonFraming.SerializeEnvelopeFrame(envelope, _negotiatedMaxFrameBytes);
        byte[] bytes = Encoding.UTF8.GetBytes(frame);

        await _outputLock.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await _output.WriteAsync(bytes, cancellationToken).ConfigureAwait(false);
            await _output.FlushAsync(cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _outputLock.Release();
        }
    }

    private async Task LogDiagnosticAsync(string message)
    {
        try
        {
            await _diagnosticWriter.WriteLineAsync($"[cemp-autocad-worker] {message}").ConfigureAwait(false);
            await _diagnosticWriter.FlushAsync().ConfigureAwait(false);
        }
        catch
        {
            // Ignore stderr write errors
        }
    }
}
