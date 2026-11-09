using System.Diagnostics;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Worker;

namespace Cemp.AutoCad.Tests;

internal sealed class FakeDrawingSession : IDrawingSession
{
    public string InstanceId { get; init; } = "acad-fake-1";
    public List<AutoCadDocumentSummary> Documents { get; init; } = [];
    public string? ActiveDocumentId { get; init; }

    public DocumentListResponse ListDocuments() => new()
    {
        InstanceId = InstanceId,
        ActiveDocumentId = ActiveDocumentId,
        Documents = Documents
    };
}

internal sealed class ConfigurableDispatcher : IMainThreadDispatcher
{
    public int MainThreadId => Environment.CurrentManagedThreadId;
    public bool SimulateBusy { get; set; }
    public int ArtificialDelayMs { get; set; }

    public async Task<T> InvokeOnMainThreadAsync<T>(Func<T> action, CancellationToken cancellationToken)
    {
        if (ArtificialDelayMs > 0)
        {
            await Task.Delay(ArtificialDelayMs, cancellationToken).ConfigureAwait(false);
        }

        if (SimulateBusy)
        {
            throw new HostExecutionException("HOST_BUSY", "Simulated AutoCAD busy state (CMDACTIVE > 0).", retryable: true);
        }

        return action();
    }
}

public static class Program
{
    public static async Task<int> Main()
    {
        Environment.SetEnvironmentVariable("CEMP_AUTOCAD_ALLOW_TEST_HOST", "1");
        var tests = new List<(string Name, Func<Task> Run)>
        {
            ("DtoRoundTripAndStrictUnknownFieldRejection", TestDtoRoundTripAndUnknownFieldRejectionAsync),
            ("FramingLimitsAndEmbeddedNewlines", TestFramingLimitsAndNewlinesAsync),
            ("InstanceRecordValidationAndSelection", TestInstanceRecordValidationAndSelectionAsync),
            ("NamedPipeBridgeAuthAndCommands", TestNamedPipeBridgeAuthAndCommandsAsync),
            ("NamedPipeBridgeBusyAndTimeout", TestNamedPipeBridgeBusyAndTimeoutAsync),
            ("OperationLedgerLifecycle", TestOperationLedgerLifecycleAsync),
            ("WorkerHostEndToEndWithFakeBridge", TestWorkerHostEndToEndAsync)
        };

        int passed = 0;
        foreach (var (name, run) in tests)
        {
            try
            {
                await run().ConfigureAwait(false);
                Console.WriteLine($"[PASS] {name}");
                passed++;
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[FAIL] {name}: {ex}");
                return 1;
            }
        }

        Console.WriteLine($"All {passed}/{tests.Count} Cemp.AutoCad.Tests suites passed.");
        return 0;
    }

    private static void Assert(bool condition, string message)
    {
        if (!condition)
        {
            throw new InvalidOperationException($"Assertion failed: {message}");
        }
    }

    private static Task TestDtoRoundTripAndUnknownFieldRejectionAsync()
    {
        var env = new WorkerMessageEnvelopeDto
        {
            CorrelationId = "corr-test-1",
            OperationId = "op-test-1",
            Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
            {
                CapabilityId = WorkerProtocolConstants.CapInstanceList,
                Deadline = new OperationDeadlineDto { TimeoutMs = 2000, CancellationGraceMs = 500 },
                Payload = JsonSerializer.SerializeToElement(new InstanceListRequest { IncludeUnreachable = true }, JsonFraming.DefaultOptions)
            })
        };

        string line = JsonFraming.SerializeEnvelopeFrame(env, WorkerProtocolConstants.DefaultMaxFrameBytes);
        WorkerMessageEnvelopeDto parsed = JsonFraming.ParseEnvelopeFrame(line, WorkerProtocolConstants.DefaultMaxFrameBytes);
        Assert(parsed.CorrelationId == "corr-test-1", "correlation_id round-trip");
        Assert(parsed.OperationId == "op-test-1", "operation_id round-trip");
        Assert(parsed.Message.Kind == "operation_request", "message.kind round-trip");

        // Unknown field in envelope must be rejected
        string unknownFieldJson = """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":0},"correlation_id":"corr-1","unexpected_field":123,"message":{"kind":"health_query","body":{"include_diagnostics":true}}}""";
        bool rejectedUnknown = false;
        try
        {
            _ = JsonFraming.ParseEnvelopeFrame(unknownFieldJson, 4096);
        }
        catch (ProtocolValidationException pve)
        {
            rejectedUnknown = pve.ErrorCode == "ERR_MALFORMED_JSON";
        }
        Assert(rejectedUnknown, "Envelope with unknown field must be rejected");

        // Identical correlation_id and operation_id must be rejected
        bool rejectedIdentical = false;
        try
        {
            var invalidEnv = new WorkerMessageEnvelopeDto
            {
                CorrelationId = "same-id",
                OperationId = "same-id",
                Message = WorkerMessageDto.Create("operation_status_query", new OperationStatusQueryPayload { CapabilityId = "autocad.instance.list" })
            };
            _ = JsonFraming.SerializeEnvelopeFrame(invalidEnv, 4096);
        }
        catch (ProtocolValidationException pve)
        {
            rejectedIdentical = pve.ErrorCode == "ERR_IDENTICAL_IDS";
        }
        Assert(rejectedIdentical, "Identical correlation_id and operation_id must be rejected");

        return Task.CompletedTask;
    }

    private static async Task TestFramingLimitsAndNewlinesAsync()
    {
        var env = new WorkerMessageEnvelopeDto
        {
            CorrelationId = "corr-size-1",
            Message = WorkerMessageDto.Create("health_query", new HealthQueryPayload { IncludeDiagnostics = true })
        };

        bool oversizeRejected = false;
        try
        {
            _ = JsonFraming.SerializeEnvelopeFrame(env, 32);
        }
        catch (ProtocolValidationException pve)
        {
            oversizeRejected = pve.ErrorCode == "ERR_FRAME_TOO_LARGE";
        }
        Assert(oversizeRejected, "Oversize serialize frame must throw ERR_FRAME_TOO_LARGE");

        byte[] largeBytes = Encoding.UTF8.GetBytes(new string('a', 512) + "\n");
        using var ms = new MemoryStream(largeBytes);
        bool streamOversizeRejected = false;
        try
        {
            _ = await JsonFraming.ReadBoundedLineAsync(ms, 128, CancellationToken.None).ConfigureAwait(false);
        }
        catch (ProtocolValidationException pve)
        {
            streamOversizeRejected = pve.ErrorCode == "ERR_FRAME_TOO_LARGE";
        }
        Assert(streamOversizeRejected, "Oversize incoming stream frame must throw ERR_FRAME_TOO_LARGE");
    }

    private static Task TestInstanceRecordValidationAndSelectionAsync()
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"cemp-acad-test-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);

        try
        {
            // 0 instances -> NO_AUTOCAD_INSTANCE
            bool threwNoInstance = false;
            try
            {
                _ = InstanceDiscovery.SelectTargetInstance(null, tempDir, allowTestHostProcess: true);
            }
            catch (HostExecutionException hex)
            {
                threwNoInstance = hex.ErrorCode == "NO_AUTOCAD_INSTANCE";
            }
            Assert(threwNoInstance, "Empty directory must throw NO_AUTOCAD_INSTANCE");

            using Process self = Process.GetCurrentProcess();
            string validNonce = InstanceDiscovery.GenerateNonceHex();

            // Write stale PID reuse record (wrong start time)
            var staleRecord = new AutoCadInstanceRecord
            {
                InstanceId = "acad-stale-1",
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc() - 999_999_999L,
                ProcessStartTimeUtc = DateTimeOffset.UtcNow.AddHours(-3).ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                ProductName = "AutoCAD 2027",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0.0",
                HostedRuntime = ".NET 10.0",
                PipeName = $"cemp-acad-stale-{Guid.NewGuid():N}",
                HandshakeNonceHex = validNonce
            };
            _ = InstanceDiscovery.WriteInstanceRecord(staleRecord, tempDir);

            // Write unsupported AutoCAD LT record
            var ltRecord = new AutoCadInstanceRecord
            {
                InstanceId = "acad-lt-1",
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = @"C:\Program Files\Autodesk\AutoCAD LT 2027\acadlt.exe",
                ProductName = "AutoCAD LT 2027",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0.0",
                HostedRuntime = ".NET 10.0",
                PipeName = $"cemp-acad-lt-{Guid.NewGuid():N}",
                HandshakeNonceHex = validNonce
            };
            _ = InstanceDiscovery.WriteInstanceRecord(ltRecord, tempDir);

            var (validAfterStaleAndLt, skipped) = InstanceDiscovery.DiscoverValidRecords(tempDir, allowTestHostProcess: true);
            Assert(validAfterStaleAndLt.Count == 0, "Stale and LT records must not be accepted");
            Assert(skipped.Any(s => s.ReasonCode == "STALE_PID_REUSED"), "Must report STALE_PID_REUSED");
            Assert(skipped.Any(s => s.ReasonCode == "UNSUPPORTED_HOST_PRODUCT"), "Must report UNSUPPORTED_HOST_PRODUCT");

            // Write 2 valid records -> AMBIGUOUS_INSTANCE when instance_id is omitted
            var valid1 = new AutoCadInstanceRecord
            {
                InstanceId = "acad-live-1",
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                ProductName = "AutoCAD 2027",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0.0",
                HostedRuntime = ".NET 10.0",
                PipeName = $"cemp-acad-1-{Guid.NewGuid():N}",
                HandshakeNonceHex = validNonce
            };
            var valid2 = new AutoCadInstanceRecord
            {
                InstanceId = "acad-live-2",
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                ProductName = "AutoCAD 2027",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0.0",
                HostedRuntime = ".NET 10.0",
                PipeName = $"cemp-acad-2-{Guid.NewGuid():N}",
                HandshakeNonceHex = validNonce
            };
            _ = InstanceDiscovery.WriteInstanceRecord(valid1, tempDir);
            _ = InstanceDiscovery.WriteInstanceRecord(valid2, tempDir);

            bool threwAmbiguous = false;
            try
            {
                _ = InstanceDiscovery.SelectTargetInstance(null, tempDir, allowTestHostProcess: true);
            }
            catch (HostExecutionException hex)
            {
                threwAmbiguous = hex.ErrorCode == "AMBIGUOUS_INSTANCE";
            }
            Assert(threwAmbiguous, "Multiple valid instances without instance_id must throw AMBIGUOUS_INSTANCE");

            AutoCadInstanceRecord explicitTarget = InstanceDiscovery.SelectTargetInstance("acad-live-2", tempDir, allowTestHostProcess: true);
            Assert(explicitTarget.InstanceId == "acad-live-2", "Explicit instance_id must select matching instance");
        }
        finally
        {
            Directory.Delete(tempDir, recursive: true);
        }

        return Task.CompletedTask;
    }

    private static async Task TestNamedPipeBridgeAuthAndCommandsAsync()
    {
        using Process self = Process.GetCurrentProcess();
        string pipeName = $"cemp-acad-test-{Guid.NewGuid():N}";
        string nonceHex = InstanceDiscovery.GenerateNonceHex();

        var session = new FakeDrawingSession
        {
            InstanceId = "acad-test-inst",
            ActiveDocumentId = "doc-1",
            Documents =
            [
                new AutoCadDocumentSummary
                {
                    DocumentId = "doc-1",
                    Name = "BridgeTest.dwg",
                    FullPath = @"C:\Drawings\BridgeTest.dwg",
                    IsActive = true,
                    IsReadOnly = false,
                    InsunitsCode = 4,
                    InsunitsName = "Millimeters",
                    Dbmod = 0,
                    EditCounter = 0,
                    IsQuiescent = true,
                    CommandInProgress = string.Empty
                }
            ]
        };

        var dispatcher = new ConfigurableDispatcher();
        await using var server = new NamedPipeBridgeServer(session, dispatcher, pipeName, nonceHex);

        var validRecord = new AutoCadInstanceRecord
        {
            InstanceId = session.InstanceId,
            Pid = self.Id,
            ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
            ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
            ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
            PipeName = pipeName,
            HandshakeNonceHex = nonceHex
        };

        // 1. Unauthorized client with wrong nonce must be rejected
        var wrongNonceRecord = new AutoCadInstanceRecord
        {
            InstanceId = session.InstanceId,
            Pid = self.Id,
            ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
            ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
            ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
            PipeName = pipeName,
            HandshakeNonceHex = new string('f', 64)
        };

        bool unauthorizedRejected = false;
        string? actualAuthError = null;
        try
        {
            _ = await NamedPipeBridgeClient.SendRequestAsync(
                wrongNonceRecord,
                new BridgeCommandRequest
                {
                    CorrelationId = "corr-unauth-1",
                    OperationId = "op-unauth-1",
                    Command = BridgeProtocolConstants.CmdDocumentList,
                    TimeoutMs = 2000,
                    Payload = JsonSerializer.SerializeToElement(new DocumentListRequest())
                }).ConfigureAwait(false);
        }
        catch (HostExecutionException hex)
        {
            actualAuthError = $"{hex.ErrorCode}: {hex.Message}";
            unauthorizedRejected = hex.ErrorCode == "UNAUTHORIZED_PIPE_CLIENT";
        }
        Assert(unauthorizedRejected, $"Wrong nonce must be rejected with UNAUTHORIZED_PIPE_CLIENT (actual: {actualAuthError})");

        // 2. Valid client executes autocad.document.list
        BridgeCommandResponse resp = await NamedPipeBridgeClient.SendRequestAsync(
            validRecord,
            new BridgeCommandRequest
            {
                CorrelationId = "corr-doc-1",
                OperationId = "op-doc-1",
                Command = BridgeProtocolConstants.CmdDocumentList,
                TimeoutMs = 2000,
                Payload = JsonSerializer.SerializeToElement(new DocumentListRequest())
            }).ConfigureAwait(false);

        Assert(resp.Succeeded, "Valid bridge command must succeed");
        DocumentListResponse? docs = resp.Data?.Deserialize<DocumentListResponse>(JsonFraming.DefaultOptions);
        Assert(docs is not null && docs.Documents.Count == 1, "Must return 1 document");
        Assert(docs!.Documents[0].Name == "BridgeTest.dwg", "Document name must match");

        BridgeDiagnosticsSnapshot diag = server.GetDiagnostics();
        Assert(diag.TotalUnauthorizedRejections == 1, "Diagnostics must record 1 unauthorized rejection");
        Assert(diag.TotalCommandsExecuted >= 1, "Diagnostics must record executed command");
    }

    private static async Task TestNamedPipeBridgeBusyAndTimeoutAsync()
    {
        using Process self = Process.GetCurrentProcess();
        string pipeName = $"cemp-acad-busy-{Guid.NewGuid():N}";
        string nonceHex = InstanceDiscovery.GenerateNonceHex();

        var session = new FakeDrawingSession { InstanceId = "acad-busy-inst" };
        var dispatcher = new ConfigurableDispatcher { SimulateBusy = true };
        await using var server = new NamedPipeBridgeServer(session, dispatcher, pipeName, nonceHex);

        var record = new AutoCadInstanceRecord
        {
            InstanceId = session.InstanceId,
            Pid = self.Id,
            ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
            ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
            ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
            PipeName = pipeName,
            HandshakeNonceHex = nonceHex
        };

        BridgeCommandResponse busyResp = await NamedPipeBridgeClient.SendRequestAsync(
            record,
            new BridgeCommandRequest
            {
                CorrelationId = "corr-busy-1",
                OperationId = "op-busy-1",
                Command = BridgeProtocolConstants.CmdDocumentList,
                TimeoutMs = 2000,
                Payload = JsonSerializer.SerializeToElement(new DocumentListRequest())
            }).ConfigureAwait(false);

        Assert(!busyResp.Succeeded && busyResp.Error?.Code == "HOST_BUSY", "Busy host must return HOST_BUSY");

        // Now test dispatch timeout
        dispatcher.SimulateBusy = false;
        dispatcher.ArtificialDelayMs = 400;

        BridgeCommandResponse timeoutResp = await NamedPipeBridgeClient.SendRequestAsync(
            record,
            new BridgeCommandRequest
            {
                CorrelationId = "corr-to-1",
                OperationId = "op-to-1",
                Command = BridgeProtocolConstants.CmdDocumentList,
                TimeoutMs = 80,
                Payload = JsonSerializer.SerializeToElement(new DocumentListRequest())
            }).ConfigureAwait(false);

        Assert(!timeoutResp.Succeeded && timeoutResp.Error?.Code == "BRIDGE_DISPATCH_TIMEOUT", "Slow dispatch must return BRIDGE_DISPATCH_TIMEOUT");
    }

    private static Task TestOperationLedgerLifecycleAsync()
    {
        var ledger = new OperationLedger();
        using CancellationTokenSource cts = ledger.BeginOperation("op-1", WorkerProtocolConstants.CapInstanceList, "corr-1", 5000);
        Assert(ledger.ActiveCount == 1, "ActiveCount must be 1");

        bool duplicateRejected = false;
        try
        {
            _ = ledger.BeginOperation("op-1", WorkerProtocolConstants.CapInstanceList, "corr-2", 5000);
        }
        catch (HostExecutionException hex)
        {
            duplicateRejected = hex.ErrorCode == "DUPLICATE_OPERATION_ID";
        }
        Assert(duplicateRejected, "Duplicate operation_id must be rejected");

        ledger.CompleteOperation("op-1", "succeeded", "ContractVerified");
        Assert(ledger.ActiveCount == 0, "ActiveCount must be 0 after completion");

        OperationStatusResponsePayload status = ledger.QueryStatus("op-1", WorkerProtocolConstants.CapInstanceList);
        Assert(status.State == "succeeded", "Ledger status must be succeeded");

        return Task.CompletedTask;
    }

    private static async Task TestWorkerHostEndToEndAsync()
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"cemp-acad-host-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);

        try
        {
            using Process self = Process.GetCurrentProcess();
            string pipeName = $"cemp-acad-e2e-{Guid.NewGuid():N}";
            string nonceHex = InstanceDiscovery.GenerateNonceHex();

            var session = new FakeDrawingSession
            {
                InstanceId = "acad-e2e-1",
                ActiveDocumentId = "doc-e2e-1",
                Documents =
                [
                    new AutoCadDocumentSummary
                    {
                        DocumentId = "doc-e2e-1",
                        Name = "StructuralPlan.dwg",
                        IsActive = true,
                        InsunitsCode = 6,
                        InsunitsName = "Meters",
                        IsQuiescent = true
                    }
                ]
            };
            var dispatcher = new ConfigurableDispatcher();
            await using var server = new NamedPipeBridgeServer(session, dispatcher, pipeName, nonceHex);

            var record = new AutoCadInstanceRecord
            {
                InstanceId = session.InstanceId,
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                PipeName = pipeName,
                HandshakeNonceHex = nonceHex
            };
            _ = InstanceDiscovery.WriteInstanceRecord(record, tempDir);

            // Build input stream with handshake -> ack -> instance.list -> document.list -> shutdown
            var inputSb = new StringBuilder();
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-hs-1",
                Message = WorkerMessageDto.Create("host_handshake", new HostHandshakePayload
                {
                    ExpectedWorkerId = WorkerProtocolConstants.WorkerId,
                    HostProtocolRange = new ProtocolVersionRange { Major = 1, MinMinor = 0, MaxMinor = 0 },
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-hs-ack-1",
                Message = WorkerMessageDto.Create("host_handshake_response", new HostHandshakeResponsePayload
                {
                    WorkerId = WorkerProtocolConstants.WorkerId,
                    EffectiveCapabilities = [WorkerProtocolConstants.CapInstanceList, WorkerProtocolConstants.CapDocumentList],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-op-doc-1",
                OperationId = "op-doc-1",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDocumentList,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 3000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new DocumentListRequest())
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            byte[] inBytes = Encoding.UTF8.GetBytes(inputSb.ToString());
            using var inStream = new MemoryStream(inBytes);
            using var outStream = new MemoryStream();
            using var errWriter = new StringWriter();

            var host = new AutoCadWorkerHost(inStream, outStream, errWriter, tempDir, allowTestHostProcess: true);
            int exitCode = await host.RunAsync().ConfigureAwait(false);
            Assert(exitCode == 0, $"WorkerHost RunAsync should return 0 on EOF, got {exitCode}");

            // Wait briefly for async operation task if needed
            await Task.Delay(250).ConfigureAwait(false);

            string outputText = Encoding.UTF8.GetString(outStream.ToArray());
            string[] lines = outputText.Split('\n', StringSplitOptions.RemoveEmptyEntries);
            Assert(lines.Length >= 2, $"Expected at least 2 output frames (worker_hello + operation_response), got {lines.Length}");

            WorkerMessageEnvelopeDto helloEnv = JsonFraming.ParseEnvelopeFrame(lines[0], WorkerProtocolConstants.DefaultMaxFrameBytes);
            Assert(helloEnv.Message.Kind == "worker_hello", "First frame must be worker_hello");

            WorkerMessageEnvelopeDto opEnv = JsonFraming.ParseEnvelopeFrame(lines[1], WorkerProtocolConstants.DefaultMaxFrameBytes);
            Assert(opEnv.Message.Kind == "operation_response", "Second frame must be operation_response");
            Assert(opEnv.CorrelationId == "corr-op-doc-1", "CorrelationId must match");
        }
        finally
        {
            Directory.Delete(tempDir, recursive: true);
        }
    }
}
