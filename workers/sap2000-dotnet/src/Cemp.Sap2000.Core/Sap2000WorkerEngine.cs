using System.Collections.Concurrent;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

public sealed class Sap2000WorkerEngine
{
    private sealed class TrackedOperation
    {
        public required string CapabilityId { get; init; }
        public required bool MayHaveSideEffects { get; init; }
        public string State { get; set; } = "running";
        public string VerificationLevel { get; set; } = "Called";
        public string? Detail { get; set; }
    }

    private readonly ISap2000Session _session;
    private readonly object _outputLock = new();
    private readonly SemaphoreSlim _singleFlightGate = new(1, 1);
    private readonly ConcurrentDictionary<string, TrackedOperation> _operations = new();
    private readonly List<Task> _inFlightTasks = [];
    private readonly object _taskListLock = new();
    private int _negotiatedMaxFrameBytes = Sap2000ProtocolConstants.DefaultMaxFrameBytes;
    private int _negotiatedMinor = Sap2000ProtocolConstants.IpcMinor;

    public Sap2000WorkerEngine(ISap2000Session session)
    {
        _session = session;
    }

    public int RunLoop(TextReader input, TextWriter output)
    {
        string? line;
        while ((line = input.ReadLine()) is not null)
        {
            var trimmed = line.Trim();
            if (trimmed.Length == 0)
            {
                continue;
            }

            if (Encoding.UTF8.GetByteCount(trimmed) > _negotiatedMaxFrameBytes)
            {
                WriteEnvelope(output, MakeProtocolError("corr-frame", null, "ERR_FRAME_LIMIT_EXCEEDED", "Incoming IPC frame exceeds max_frame_bytes."));
                continue;
            }

            JsonObject? envelope;
            try
            {
                envelope = JsonNode.Parse(trimmed) as JsonObject;
                if (envelope is null)
                {
                    throw new InvalidOperationException("IPC frame must be a JSON object.");
                }
            }
            catch (Exception ex)
            {
                WriteEnvelope(output, MakeProtocolError("corr-parse", null, "ERR_PROTOCOL_VALIDATION", ex.Message));
                continue;
            }

            var corrId = envelope["correlation_id"]?.GetValue<string>() ?? "corr-unknown";
            var opId = envelope["operation_id"]?.GetValue<string>();
            var msg = envelope["message"] as JsonObject;
            var kind = msg?["kind"]?.GetValue<string>();
            var body = msg?["body"] as JsonObject;

            if (string.IsNullOrEmpty(kind) || body is null)
            {
                WriteEnvelope(output, MakeProtocolError(corrId, opId, "ERR_INVALID_ENVELOPE", "Missing message.kind or message.body."));
                continue;
            }

            switch (kind)
            {
                case "host_handshake":
                    HandleHostHandshake(output, corrId, body);
                    break;
                case "host_handshake_response":
                    if (body["negotiated_version"]?["minor"] is JsonValue mv && mv.TryGetValue<int>(out var m))
                    {
                        _negotiatedMinor = Math.Min(Sap2000ProtocolConstants.IpcMinor, m);
                    }
                    break;
                case "handshake_rejection":
                    return 2;
                case "health_query":
                {
                    var activeCount = _operations.Values.Count(o => o.State == "running");
                    WriteEnvelope(output, MakeEnvelope(corrId, null, new JsonObject
                    {
                        ["kind"] = "health_response",
                        ["body"] = new JsonObject
                        {
                            ["worker_id"] = Sap2000ProtocolConstants.WorkerId,
                            ["health"] = new JsonObject
                            {
                                ["state"] = "healthy",
                                ["detail"] = _session.IsMockMode
                                    ? "SAP2000 worker ready (mock host mode)"
                                    : "SAP2000 worker ready (persistent STA OAPI mode)",
                            },
                            ["active_operations"] = activeCount,
                        },
                    }));
                    break;
                }
                case "operation_request":
                {
                    var task = Task.Run(() => HandleOperationRequest(output, corrId, opId, body));
                    lock (_taskListLock)
                    {
                        _inFlightTasks.RemoveAll(t => t.IsCompleted);
                        _inFlightTasks.Add(task);
                    }
                    break;
                }
                case "operation_status_query":
                {
                    var capId = body["capability_id"]?.GetValue<string>() ?? "";
                    if (!string.IsNullOrEmpty(opId) && _operations.TryGetValue(opId, out var tracked))
                    {
                        WriteEnvelope(output, MakeEnvelope(corrId, opId, new JsonObject
                        {
                            ["kind"] = "operation_status_response",
                            ["body"] = new JsonObject
                            {
                                ["capability_id"] = tracked.CapabilityId,
                                ["state"] = tracked.State,
                                ["verification_level"] = tracked.VerificationLevel,
                                ["detail"] = tracked.Detail ?? $"Operation state: {tracked.State}",
                            },
                        }));
                    }
                    else
                    {
                        WriteEnvelope(output, MakeEnvelope(corrId, opId, new JsonObject
                        {
                            ["kind"] = "operation_status_response",
                            ["body"] = new JsonObject
                            {
                                ["capability_id"] = capId,
                                ["state"] = "uncertain",
                                ["verification_level"] = "Documented",
                                ["detail"] = "Operation ID is unknown to this worker instance; reconciliation required.",
                            },
                        }));
                    }
                    break;
                }
                case "cancellation_request":
                {
                    var sideEffects = false;
                    var state = "cancelled";
                    var detail = "SAP2000 operation cancelled";
                    if (!string.IsNullOrEmpty(opId) && _operations.TryGetValue(opId, out var tracked))
                    {
                        sideEffects = tracked.MayHaveSideEffects;
                        if (tracked.State == "running")
                        {
                            state = tracked.MayHaveSideEffects ? "uncertain" : "cancelled";
                            tracked.State = state;
                            detail = tracked.MayHaveSideEffects
                                ? "Cancellation requested while COM operation may already be executing; reconciliation required."
                                : "Read-only SAP2000 operation cancellation acknowledged.";
                        }
                    }

                    WriteEnvelope(output, MakeEnvelope(corrId, opId, new JsonObject
                    {
                        ["kind"] = "cancellation_ack",
                        ["body"] = new JsonObject
                        {
                            ["state"] = state,
                            ["external_side_effects_possible"] = sideEffects,
                            ["detail"] = detail,
                        },
                    }));
                    break;
                }
                case "shutdown_request":
                    WaitInFlightTasks();
                    WriteEnvelope(output, MakeEnvelope(corrId, null, new JsonObject
                    {
                        ["kind"] = "shutdown_ack",
                        ["body"] = new JsonObject
                        {
                            ["worker_id"] = Sap2000ProtocolConstants.WorkerId,
                            ["clean_exit"] = true,
                        },
                    }));
                    return 0;
                default:
                    WriteEnvelope(output, MakeProtocolError(corrId, opId, "ERR_UNSUPPORTED_MESSAGE_KIND", $"Unsupported message kind '{kind}'."));
                    break;
            }
        }

        WaitInFlightTasks();
        return 0;
    }

    private void WaitInFlightTasks()
    {
        Task[] pending;
        lock (_taskListLock)
        {
            pending = _inFlightTasks.Where(t => !t.IsCompleted).ToArray();
        }
        if (pending.Length > 0)
        {
            Task.WaitAll(pending, TimeSpan.FromSeconds(5));
        }
    }

    private void HandleHostHandshake(TextWriter output, string corrId, JsonObject body)
    {
        var hostMax = body["max_frame_bytes"]?.GetValue<int>() ?? Sap2000ProtocolConstants.DefaultMaxFrameBytes;
        _negotiatedMaxFrameBytes = Math.Clamp(hostMax, 4096, Sap2000ProtocolConstants.HardMaxFrameBytes);
        if (body["host_protocol_range"]?["max_minor"] is JsonValue mm && mm.TryGetValue<int>(out var maxMinor))
        {
            _negotiatedMinor = Math.Min(Sap2000ProtocolConstants.IpcMinor, maxMinor);
        }

        var descriptor = BuildWorkerDescriptor();
        var resp = MakeEnvelope(corrId, null, new JsonObject
        {
            ["kind"] = "worker_hello",
            ["body"] = new JsonObject
            {
                ["descriptor"] = descriptor,
                ["required_features"] = new JsonArray(),
            },
        });
        WriteEnvelope(output, resp);
    }

    private void HandleOperationRequest(TextWriter output, string corrId, string? opId, JsonObject body)
    {
        var capId = body["capability_id"]?.GetValue<string>() ?? "";
        var payloadNode = body["payload"];
        var artifactRoot = body["artifact_root"]?.GetValue<string>();
        var inputArtifacts = body["input_artifacts"] as JsonArray;
        var outputSlots = body["output_slots"] as JsonArray;

        if ((inputArtifacts is { Count: > 0 } || outputSlots is { Count: > 0 }) && _negotiatedMinor < 1)
        {
            WriteFailedOp(output, corrId, opId, capId, "Documented", "ERR_PROTOCOL_VALIDATION", "Artifact transport requires cemp.worker.ipc v1.1+.");
            return;
        }

        if (inputArtifacts is { Count: > 0 })
        {
            if (string.IsNullOrWhiteSpace(artifactRoot) || string.IsNullOrWhiteSpace(opId))
            {
                WriteFailedOp(output, corrId, opId, capId, "Documented", "ERR_PROTOCOL_VALIDATION", "artifact_root and operation_id required for artifact transport.");
                return;
            }
            try
            {
                var firstRef = JsonSerializer.Deserialize<ArtifactRefDto>(inputArtifacts[0]!.ToJsonString(), Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Null input artifact reference.");
                using var doc = ArtifactTransport.LoadInputJson(artifactRoot, firstRef, opId);
                payloadNode = JsonNode.Parse(doc.RootElement.GetRawText());
            }
            catch (Exception ex)
            {
                WriteFailedOp(output, corrId, opId, capId, "Documented", "ERR_ARTIFACT_TRANSPORT_INVALID", ex.Message);
                return;
            }
        }

        var payloadJson = payloadNode?.ToJsonString() ?? "{}";
        var mayHaveSideEffects = string.Equals(capId, Sap2000ProtocolConstants.CapAnalysisRun, StringComparison.Ordinal);
        TrackedOperation? tracked = null;
        if (!string.IsNullOrEmpty(opId))
        {
            tracked = new TrackedOperation
            {
                CapabilityId = capId,
                MayHaveSideEffects = mayHaveSideEffects,
            };
            _operations[opId] = tracked;
        }

        _singleFlightGate.Wait();
        try
        {
            var dataNode = DispatchCapability(capId, payloadJson);
            var verLevel = dataNode["verification_level"]?.GetValue<string>() ?? "ContractVerified";
            if (tracked is not null)
            {
                tracked.State = "succeeded";
                tracked.VerificationLevel = verLevel;
                tracked.Detail = "Operation completed.";
            }

            var respBody = new JsonObject
            {
                ["capability_id"] = capId,
                ["state"] = "succeeded",
                ["verification_level"] = verLevel,
                ["data"] = dataNode,
            };

            var previewBytes = Encoding.UTF8.GetByteCount(MakeEnvelope(corrId, opId, new JsonObject
            {
                ["kind"] = "operation_response",
                ["body"] = respBody.DeepClone(),
            }).ToJsonString());

            var offloadThreshold = Math.Max(4096, _negotiatedMaxFrameBytes / 2);
            if (previewBytes > offloadThreshold)
            {
                if (_negotiatedMinor >= 1 && outputSlots is { Count: > 0 } && !string.IsNullOrWhiteSpace(artifactRoot) && !string.IsNullOrWhiteSpace(opId))
                {
                    var slot = JsonSerializer.Deserialize<OutputArtifactSlotDto>(outputSlots[0]!.ToJsonString(), Sap2000ProtocolConstants.StrictJsonOptions)
                        ?? throw new InvalidOperationException("Invalid output slot.");
                    var dataBytes = Encoding.UTF8.GetBytes(dataNode.ToJsonString());
                    var outRef = ArtifactTransport.WriteOutputJson(artifactRoot, slot, dataBytes, opId);
                    respBody.Remove("data");
                    respBody["output_artifacts"] = new JsonArray(JsonSerializer.SerializeToNode(outRef, Sap2000ProtocolConstants.StrictJsonOptions));
                }
                else if (previewBytes > _negotiatedMaxFrameBytes)
                {
                    WriteFailedOp(output, corrId, opId, capId, "Called", "ERR_FRAME_LIMIT_EXCEEDED", "Response exceeds max_frame_bytes without authorized output slot.");
                    return;
                }
            }

            WriteEnvelope(output, MakeEnvelope(corrId, opId, new JsonObject
            {
                ["kind"] = "operation_response",
                ["body"] = respBody,
            }));
        }
        catch (Sap2000BlockedException ex)
        {
            if (tracked is not null)
            {
                tracked.State = "failed";
                tracked.VerificationLevel = "Called";
                tracked.Detail = ex.Message;
            }
            WriteFailedOp(output, corrId, opId, capId, "Called", ex.ErrorCode, ex.Message);
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"SAP2000 worker operation '{capId}' failed: {ex}");
            if (tracked is not null)
            {
                tracked.State = "failed";
                tracked.VerificationLevel = "Called";
                tracked.Detail = ex.Message;
            }
            WriteFailedOp(output, corrId, opId, capId, "Called", "ERR_SAP2000_OPERATION_FAILED", ex.Message);
        }
        finally
        {
            _singleFlightGate.Release();
        }
    }

    private JsonNode DispatchCapability(string capabilityId, string payloadJson)
    {
        switch (capabilityId)
        {
            case Sap2000ProtocolConstants.CapHealth:
            {
                var req = JsonSerializer.Deserialize<Sap2000HealthRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions) ?? new Sap2000HealthRequest();
                var res = _session.ProbeHealth(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapModelInspect:
            {
                var req = JsonSerializer.Deserialize<Sap2000ModelInspectRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid model.inspect request payload.");
                var res = _session.InspectModel(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapAnalysisPreview:
            {
                var req = JsonSerializer.Deserialize<Sap2000AnalysisRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid analysis.preview request payload.");
                var res = _session.RunAnalysis(req with { DryRun = true });
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapAnalysisRun:
            {
                var req = JsonSerializer.Deserialize<Sap2000AnalysisRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid analysis.run request payload.");
                var res = _session.RunAnalysis(req with { DryRun = false });
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapAnalysisReconcile:
            {
                var req = JsonSerializer.Deserialize<Sap2000AnalysisReconcileRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid analysis.reconcile request payload.");
                var res = _session.ReconcileAnalysis(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapResultsPreview:
            {
                var req = JsonSerializer.Deserialize<Sap2000ResultsExtractRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid results.preview request payload.");
                var res = _session.ExtractResults(req with { DryRun = true });
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapResultsExtract:
            {
                var req = JsonSerializer.Deserialize<Sap2000ResultsExtractRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid results.extract request payload.");
                var res = _session.ExtractResults(req with { DryRun = false });
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapModelApply:
            {
                var req = JsonSerializer.Deserialize<Sap2000ModelApplyRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid model.apply request payload.");
                var res = _session.ApplyModel(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapTableQuery:
            {
                var req = JsonSerializer.Deserialize<Sap2000TableQueryIpcRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid table.query request payload.");
                var res = _session.QueryTable(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapPreservingEditApply:
            {
                var req = JsonSerializer.Deserialize<Sap2000PreservingEditIpcRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid preserving_edit.apply request payload.");
                var res = _session.ApplyPreservingEdit(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapDesignRun:
            {
                var req = JsonSerializer.Deserialize<Sap2000DesignRunIpcRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid design.run request payload.");
                var res = _session.RunDesign(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapVariantRun:
            {
                var req = JsonSerializer.Deserialize<Sap2000VariantRunIpcRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid variant.run request payload.");
                var res = _session.RunVariants(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            default:
                throw new InvalidOperationException($"Capability '{capabilityId}' is not registered on SAP2000 worker.");
        }
    }

    private static JsonObject BuildWorkerDescriptor()
    {
        var os = OperatingSystem.IsWindows() ? "windows" : OperatingSystem.IsLinux() ? "linux" : "macos";
        var arch = System.Runtime.InteropServices.RuntimeInformation.OSArchitecture switch
        {
            System.Runtime.InteropServices.Architecture.Arm64 => "aarch64",
            _ => "x86_64",
        };
        return new JsonObject
        {
            ["worker_id"] = Sap2000ProtocolConstants.WorkerId,
            ["display_name"] = "CEMP CSI SAP2000 .NET Worker",
            ["implementation_version"] = "0.1.0",
            ["runtime"] = "DotNet",
            ["target"] = new JsonObject { ["Sap2000"] = new JsonObject { ["version_hint"] = null } },
            ["supported_platforms"] = new JsonArray(new JsonObject { ["os"] = os, ["arch"] = arch }),
            ["protocol_range"] = new JsonObject
            {
                ["protocol_id"] = Sap2000ProtocolConstants.IpcProtocolId,
                ["major"] = Sap2000ProtocolConstants.IpcMajor,
                ["min_minor"] = 0,
                ["max_minor"] = Sap2000ProtocolConstants.IpcMinor,
            },
            ["startup_requirements"] = new JsonObject
            {
                ["requires_installed_application"] = false,
                ["required_runtime_version"] = ".NET 10.0",
                ["single_flight_only"] = true,
                ["max_frame_bytes"] = Sap2000ProtocolConstants.DefaultMaxFrameBytes,
            },
            ["capabilities"] = new JsonArray(
                Cap(Sap2000ProtocolConstants.CapHealth, "Probe local CSI SAP2000 COM registration and worker health.", "ReadOnly", false, false, "cemp.sap2000.health.in.v1", "cemp.sap2000.health.out.v1", "idempotent_read_only", "safe_read_only_retry"),
                Cap(Sap2000ProtocolConstants.CapModelInspect, "Inspect SAP2000 model metadata, units, and load cases.", "ReadOnly", false, false, "cemp.sap2000.model.inspect.in.v1", "cemp.sap2000.model.inspect.out.v1", "idempotent_read_only", "safe_read_only_retry"),
                Cap(Sap2000ProtocolConstants.CapAnalysisPreview, "Read-only preview of SAP2000 analysis cases and solver options.", "ReadOnly", false, true, "cemp.sap2000.analysis.preview.in.v1", "cemp.sap2000.analysis.preview.out.v1", "idempotent_read_only", "safe_read_only_retry"),
                Cap(Sap2000ProtocolConstants.CapAnalysisRun, "Execute bounded SAP2000 analysis cases on authorized scratch .sdb.", "MutationApply", true, true, "cemp.sap2000.analysis.run.in.v1", "cemp.sap2000.analysis.run.out.v1", "non_idempotent_analysis", "reconciliation_required_before_retry"),
                Cap(Sap2000ProtocolConstants.CapAnalysisReconcile, "Read-only reconcile SAP2000 model lock and case status after interrupted run.", "ReadOnly", false, false, "cemp.sap2000.analysis.reconcile.in.v1", "cemp.sap2000.analysis.reconcile.out.v1", "idempotent_read_only", "safe_read_only_retry"),
                Cap(Sap2000ProtocolConstants.CapResultsPreview, "Read-only preview of available finished SAP2000 result cases and model lock state.", "ReadOnly", false, true, "cemp.sap2000.results.preview.in.v1", "cemp.sap2000.results.preview.out.v1", "idempotent_read_only", "safe_read_only_retry"),
                Cap(Sap2000ProtocolConstants.CapResultsExtract, "Extract typed static and modal SAP2000 results in locked unit preset.", "ReadOnly", false, false, "cemp.sap2000.results.extract.in.v1", "cemp.sap2000.results.extract.out.v1", "idempotent_read_only", "safe_read_only_retry"),
                Cap(Sap2000ProtocolConstants.CapModelApply, "Create or populate an isolated SAP2000 .sdb model from typed SI spec.", "MutationApply", true, true, "cemp.sap2000.model.apply.in.v1", "cemp.sap2000.model.apply.out.v1", "non_idempotent_mutation", "never_retry_automatically"),
                Cap(Sap2000ProtocolConstants.CapTableQuery, "Query SAP2000 model DatabaseTables through persistent STA session.", "ReadOnly", false, false, "cemp.sap2000.table.query.in.v1", "cemp.sap2000.table.query.out.v1", "idempotent_read_only", "safe_read_only_retry"),
                Cap(Sap2000ProtocolConstants.CapPreservingEditApply, "Apply preserving edits to an isolated SAP2000 .sdb clone with reopen verification.", "MutationApply", true, true, "cemp.sap2000.preserving_edit.apply.in.v1", "cemp.sap2000.preserving_edit.apply.out.v1", "non_idempotent_mutation", "never_retry_automatically"),
                Cap(Sap2000ProtocolConstants.CapDesignRun, "Execute SAP2000 steel/concrete design checks and return governing member summary.", "AnalysisRun", true, false, "cemp.sap2000.design.run.in.v1", "cemp.sap2000.design.run.out.v1", "non_idempotent_analysis", "reconciliation_required_before_retry"),
                Cap(Sap2000ProtocolConstants.CapVariantRun, "Clone baseline .sdb into isolated variants, solve, and compare outcomes.", "AnalysisRun", true, true, "cemp.sap2000.variant.run.in.v1", "cemp.sap2000.variant.run.out.v1", "non_idempotent_analysis", "reconciliation_required_before_retry")
            ),
            ["health"] = new JsonObject
            {
                ["state"] = "healthy",
                ["detail"] = "SAP2000 .NET worker initialized",
            },
        };
    }

    private static JsonObject Cap(
        string id,
        string desc,
        string perm,
        bool requiresApproval,
        bool supportsPreview,
        string inSchema,
        string outSchema,
        string idemp,
        string retry) => new()
    {
        ["id"] = id,
        ["description"] = desc,
        ["required_permission"] = perm,
        ["requires_approval"] = requiresApproval,
        ["supports_preview"] = supportsPreview,
        ["input_schema_id"] = inSchema,
        ["output_schema_id"] = outSchema,
        ["idempotency"] = idemp,
        ["retry_policy"] = retry,
        ["platform_constraints"] = new JsonArray(),
    };

    private void WriteFailedOp(TextWriter output, string corrId, string? opId, string capId, string verLevel, string code, string msg)
    {
        WriteEnvelope(output, MakeEnvelope(corrId, opId, new JsonObject
        {
            ["kind"] = "operation_response",
            ["body"] = new JsonObject
            {
                ["capability_id"] = capId,
                ["state"] = "failed",
                ["verification_level"] = verLevel,
                ["error"] = new JsonObject
                {
                    ["code"] = code,
                    ["message"] = msg,
                    ["retryable"] = false,
                },
            },
        }));
    }

    private static JsonObject MakeProtocolError(string corrId, string? opId, string code, string msg) =>
        MakeEnvelope(corrId, opId, new JsonObject
        {
            ["kind"] = "protocol_error",
            ["body"] = new JsonObject
            {
                ["code"] = code,
                ["message"] = msg,
                ["retryable"] = false,
            },
        });

    private static JsonObject MakeEnvelope(string corrId, string? opId, JsonObject message)
    {
        var env = new JsonObject
        {
            ["protocol_version"] = new JsonObject
            {
                ["protocol_id"] = Sap2000ProtocolConstants.IpcProtocolId,
                ["major"] = Sap2000ProtocolConstants.IpcMajor,
                ["minor"] = Sap2000ProtocolConstants.IpcMinor,
                ["patch"] = 0,
            },
            ["correlation_id"] = corrId,
            ["message"] = message,
        };
        if (!string.IsNullOrEmpty(opId))
        {
            env["operation_id"] = opId;
        }
        return env;
    }

    private void WriteEnvelope(TextWriter output, JsonObject envelope)
    {
        var line = envelope.ToJsonString();
        lock (_outputLock)
        {
            output.WriteLine(line);
            output.Flush();
        }
    }
}
