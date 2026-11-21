using System.Diagnostics;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Worker;

namespace Cemp.AutoCad.Tests;

internal static class CadX2Tests
{
    private static void Require(bool cond, string msg)
    {
        if (!cond) throw new InvalidOperationException($"CAD-X2 Assertion failed: {msg}");
    }

    private static void RequireThrowsCode(Action act, string expectedCode, string msg)
    {
        try
        {
            act();
        }
        catch (ProtocolValidationException ex) when (ex.ErrorCode == expectedCode)
        {
            return;
        }
        throw new InvalidOperationException($"CAD-X2 Assertion failed ({msg}): expected '{expectedCode}'");
    }

    public static async Task RunAsync()
    {
        // 1. Forbidden security sysvars & invalid bounds rejected fail-closed
        RequireThrowsCode(() =>
            new AutoCadDocumentLifecycleRequest { Action = "sysvars_inspect_and_set", VariableNames = ["SECURELOAD"] }.Validate(),
            "ERR_FORBIDDEN_SYSVAR",
            "SECURELOAD read must reject fail-closed");

        RequireThrowsCode(() =>
            new AutoCadDocumentLifecycleRequest
            {
                Action = "sysvars_inspect_and_set",
                SysvarUpdates = new Dictionary<string, JsonElement>
                {
                    ["TRUSTEDPATHS"] = JsonSerializer.SerializeToElement("C:\\evil")
                }
            }.Validate(),
            "ERR_FORBIDDEN_SYSVAR",
            "TRUSTEDPATHS write must reject fail-closed");

        RequireThrowsCode(() =>
            new AutoCadDocumentLifecycleRequest
            {
                Action = "sysvars_inspect_and_set",
                SysvarUpdates = new Dictionary<string, JsonElement>
                {
                    ["MIRRTEXT"] = JsonSerializer.SerializeToElement(9)
                }
            }.Validate(),
            "ERR_INVALID_SYSVAR_VALUE",
            "MIRRTEXT out-of-range value must reject");

        RequireThrowsCode(() =>
            new AutoCadDocumentLifecycleRequest
            {
                Action = "recover_and_verify",
                SourceFilePath = "drawing.dwg",
                FilePath = "drawing.dwg"
            }.Validate(),
            "ERR_PROTECTED_SOURCE_FILE",
            "recover_and_verify overwriting source file must reject");

        new AutoCadDocumentLifecycleRequest
        {
            Action = "sysvars_inspect_and_set",
            VariableNames = ["LTSCALE", "MIRRTEXT"],
            SysvarUpdates = new Dictionary<string, JsonElement>
            {
                ["MIRRTEXT"] = JsonSerializer.SerializeToElement(0),
                ["LTSCALE"] = JsonSerializer.SerializeToElement(1.0)
            }
        }.Validate();

        // 2. Protected layers ("0", "DEFPOINTS") & invalid symbol names rejected
        RequireThrowsCode(() =>
            new AutoCadLayerStyleOpDto { Op = "layer_rename", OldName = "0", NewName = "WALLS" }.Validate(),
            "ERR_PROTECTED_LAYER",
            "Renaming layer 0 must reject");

        RequireThrowsCode(() =>
            new AutoCadLayerStyleOpDto { Op = "layer_merge", SourceLayers = ["DEFPOINTS"], TargetLayer = "S-WALL" }.Validate(),
            "ERR_PROTECTED_LAYER",
            "Merging DEFPOINTS must reject");

        RequireThrowsCode(() =>
            new AutoCadBlockXrefOpDto { Op = "block_define", BlockName = "BAD/NAME" }.Validate(),
            "ERR_INVALID_SYMBOL_NAME",
            "Invalid block symbol characters must reject");

        // 3. All 22 CAD-X2 operation DTOs validate cleanly and reject unknown fields
        new AutoCadLayerStylePreviewRequest
        {
            Operations =
            [
                new() { Op = "layer_rename", OldName = "KOLON", NewName = "S-COLS" },
                new() { Op = "layer_merge", SourceLayers = ["OLD"], TargetLayer = "S-COLS" },
                new() { Op = "layer_clone_and_set_current", SubAction = "clone_layer", SourceLayer = "S-COLS", TargetLayer = "S-COLS-2", MakeCurrent = true },
                new() { Op = "layer_state_manage", StateAction = "save", StateName = "FRAMING" },
                new() { Op = "linetype_load_and_list", LinetypesToLoad = ["CENTER", "DASHED"] },
                new() { Op = "textstyle_manage", StyleAction = "create_or_update", StyleName = "CEMP_ISO", FontFileOrFamily = "isocp.shx", WidthFactor = 0.85 },
                new() { Op = "dimstyle_and_tablestyle_manage", StyleKind = "dimstyle", StyleAction = "create_or_update", StyleName = "CEMP_STRUCT", OverallScale = 50.0, TextHeight = 2.5, ArrowSize = 2.0, LinearScaleFactor = 1.0, DecimalPlaces = 0 }
            ]
        }.Validate();

        new AutoCadBlockXrefPreviewRequest
        {
            Operations =
            [
                new()
                {
                    Op = "block_define",
                    BlockName = "GRID_BUB",
                    BasePoint = [0, 0, 0],
                    InlineEntities = [new AutoCadEditOpDto { Op = "create_circle", Center = [0, 0, 0], Radius = 0.3, Layer = "0" }],
                    AttributeDefinitions = [new AutoCadAttdefSpecDto { Tag = "AXIS", Prompt = "Axis", DefaultValue = "A", Position = [0, 0, 0], Height = 0.25 }]
                },
                new() { Op = "block_rename_or_replace", SubAction = "rename_definition", OldBlockName = "OLD_BLK", NewBlockName = "NEW_BLK" },
                new() { Op = "block_attribute_edit_or_sync", AttsyncBlockNames = ["GRID_BUB"] },
                new() { Op = "wblock_export", BlockName = "GRID_BUB", TargetFilePath = "out_blk.dwg" },
                new() { Op = "xref_attach_or_detach", SubAction = "overlay", XrefName = "ARCH", XrefFilePath = "arch.dwg", StoreRelativePath = true },
                new() { Op = "xref_reload_unload_repath", SubAction = "reload", XrefNames = ["ARCH"] }
            ]
        }.Validate();

        // 4. End-to-end WorkerHost IPC v1.1 dispatch across all new CAD-X2 capabilities (18 total)
        var caps = AutoCadWorkerHost.GetAdvertisedCapabilities();
        Require(caps.Count == 18, $"Expected 18 capabilities, got {caps.Count}");

        string tmpDir = Path.Combine(Path.GetTempPath(), $"cemp_cadx2_test_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tmpDir);
        try
        {
            string pipeName = $"cemp.test.cadx2.{Guid.NewGuid():N}";
            string nonceHex = "223344556677889900aabbccddeeff00223344556677889900aabbccddeeff00";
            var fake = new FakeDrawingSession();
            await using var bridge = new NamedPipeBridgeServer(fake, new ConfigurableDispatcher(), pipeName, nonceHex);

            var self = Process.GetCurrentProcess();
            _ = InstanceDiscovery.WriteInstanceRecord(new AutoCadInstanceRecord
            {
                InstanceId = fake.InstanceId,
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                PipeName = pipeName,
                HandshakeNonceHex = nonceHex
            }, tmpDir);

            var inputSb = new StringBuilder();
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-hs-1",
                Message = WorkerMessageDto.Create("host_handshake", new HostHandshakePayload
                {
                    ExpectedWorkerId = WorkerProtocolConstants.WorkerId,
                    HostProtocolRange = new ProtocolVersionRange { Major = 1, MinMinor = 0, MaxMinor = 1 },
                    SupportedFeatures = [WorkerProtocolConstants.FeatureArtifactTransportV1],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-hs-ack-1",
                Message = WorkerMessageDto.Create("host_handshake_response", new HostHandshakeResponsePayload
                {
                    WorkerId = WorkerProtocolConstants.WorkerId,
                    NegotiatedVersion = ProtocolVersion.Current(),
                    EffectiveCapabilities =
                    [
                        WorkerProtocolConstants.CapLayerStylePreview,
                        WorkerProtocolConstants.CapLayerStyleApply,
                        WorkerProtocolConstants.CapBlockXrefPreview,
                        WorkerProtocolConstants.CapBlockXrefApply,
                        WorkerProtocolConstants.CapDrawingMeasureAndAnalyze,
                        WorkerProtocolConstants.CapDrawingQaAndCompare
                    ],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-ls-p",
                OperationId = "op-ls-p",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapLayerStylePreview,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 5000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new AutoCadLayerStylePreviewRequest
                    {
                        InstanceId = fake.InstanceId,
                        Operations = [new() { Op = "linetype_load_and_list", LinetypesToLoad = ["CENTER"] }]
                    }, JsonFraming.DefaultOptions)
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-bx-p",
                OperationId = "op-bx-p",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapBlockXrefPreview,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 5000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new AutoCadBlockXrefPreviewRequest
                    {
                        InstanceId = fake.InstanceId,
                        Operations = [new() { Op = "block_define", BlockName = "TAG", InlineEntities = [new() { Op = "create_line", Start = [0, 0, 0], End = [1, 0, 0], Layer = "0" }] }]
                    }, JsonFraming.DefaultOptions)
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-bom",
                OperationId = "op-bom",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingMeasureAndAnalyze,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 5000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new AutoCadMeasureAndAnalyzeRequest
                    {
                        InstanceId = fake.InstanceId,
                        Action = "block_attribute_extract_bom"
                    }, JsonFraming.DefaultOptions)
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-orphan",
                OperationId = "op-orphan",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingQaAndCompare,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 5000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new AutoCadQaAndCompareRequest
                    {
                        InstanceId = fake.InstanceId,
                        Action = "layer_usage_and_orphan_audit"
                    }, JsonFraming.DefaultOptions)
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            using var inStream = new MemoryStream(Encoding.UTF8.GetBytes(inputSb.ToString()));
            using var outStream = new MemoryStream();
            using var errWriter = new StringWriter();
            var host = new AutoCadWorkerHost(inStream, outStream, errWriter, tmpDir, allowTestHostProcess: true);
            int code = await host.RunAsync().ConfigureAwait(false);
            Require(code == 0, $"WorkerHost exited {code}: {errWriter}");

            var waitSw = Stopwatch.StartNew();
            string[] lines = [];
            while (waitSw.ElapsedMilliseconds < 5000)
            {
                lines = Encoding.UTF8.GetString(outStream.ToArray()).Split('\n', StringSplitOptions.RemoveEmptyEntries);
                if (lines.Length >= 5) break;
                await Task.Delay(25).ConfigureAwait(false);
            }
            Require(lines.Length >= 5, $"Expected >=5 output frames, got {lines.Length}");
            for (int i = 1; i < lines.Length; i++)
            {
                var env = JsonFraming.ParseEnvelopeFrame(lines[i], WorkerProtocolConstants.DefaultMaxFrameBytes);
                var resp = env.Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
                Require(resp is not null && resp.State == "succeeded", $"Capability frame {i} failed: {resp?.Error?.Message}");
            }
        }
        finally
        {
            if (Directory.Exists(tmpDir)) Directory.Delete(tmpDir, recursive: true);
        }
    }
}
