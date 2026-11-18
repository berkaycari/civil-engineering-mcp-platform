using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

public sealed class Sap2000WorkerEngine
{
    private readonly ISap2000Session _session;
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
                                    : "SAP2000 worker ready (live COM probe mode)",
                            },
                            ["active_operations"] = 0,
                        },
                    }));
                    break;
                case "operation_request":
                    HandleOperationRequest(output, corrId, opId, body);
                    break;
                case "cancellation_request":
                    WriteEnvelope(output, MakeEnvelope(corrId, opId, new JsonObject
                    {
                        ["kind"] = "cancellation_ack",
                        ["body"] = new JsonObject
                        {
                            ["state"] = "cancelled",
                            ["external_side_effects_possible"] = false,
                            ["detail"] = "SAP2000 operation cancelled",
                        },
                    }));
                    break;
                case "shutdown_request":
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
        return 0;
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

        try
        {
            var dataNode = DispatchCapability(capId, payloadJson);
            var respBody = new JsonObject
            {
                ["capability_id"] = capId,
                ["state"] = "succeeded",
                ["verification_level"] = "ContractVerified",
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
            WriteFailedOp(output, corrId, opId, capId, "Called", ex.ErrorCode, ex.Message);
        }
        catch (Exception ex)
        {
            WriteFailedOp(output, corrId, opId, capId, "Called", "ERR_SAP2000_OPERATION_FAILED", ex.Message);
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
                    ?? throw new InvalidOperationException("Invalid analysis.run request payload.");
                var res = _session.RunAnalysis(req);
                return JsonSerializer.SerializeToNode(res, Sap2000ProtocolConstants.StrictJsonOptions)!;
            }
            case Sap2000ProtocolConstants.CapResultsExtract:
            {
                var req = JsonSerializer.Deserialize<Sap2000ResultsExtractRequest>(payloadJson, Sap2000ProtocolConstants.StrictJsonOptions)
                    ?? throw new InvalidOperationException("Invalid results.extract request payload.");
                var res = _session.ExtractResults(req);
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
                Cap(Sap2000ProtocolConstants.CapAnalysisPreview, "Preview or execute bounded SAP2000 analysis cases.", "MutationPreview", false, true, "cemp.sap2000.analysis.run.in.v1", "cemp.sap2000.analysis.run.out.v1", "non_idempotent_analysis", "reconciliation_required_before_retry"),
                Cap(Sap2000ProtocolConstants.CapResultsExtract, "Extract typed joint displacements and frame forces in SI units.", "ReadOnly", false, false, "cemp.sap2000.results.extract.in.v1", "cemp.sap2000.results.extract.out.v1", "idempotent_read_only", "safe_read_only_retry")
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

    private static void WriteFailedOp(TextWriter output, string corrId, string? opId, string capId, string verLevel, string code, string msg)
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

    private static void WriteEnvelope(TextWriter output, JsonObject envelope)
    {
        output.WriteLine(envelope.ToJsonString());
        output.Flush();
    }
}
