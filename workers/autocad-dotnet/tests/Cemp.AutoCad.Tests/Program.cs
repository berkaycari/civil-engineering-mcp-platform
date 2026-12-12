using System.Diagnostics;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.DocumentLifecycle;
using Cemp.AutoCad.Core.Inspection;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Worker;

namespace Cemp.AutoCad.Tests;

internal sealed class FakeDrawingSession : IDrawingSession
{
    public string InstanceId { get; init; } = "acad-fake-1";
    public List<AutoCadDocumentSummary> Documents { get; init; } = [];
    public string? ActiveDocumentId { get; init; }
    public DrawingInspectResponse? InspectResponse { get; init; }

    public DocumentListResponse ListDocuments() => new()
    {
        InstanceId = InstanceId,
        ActiveDocumentId = ActiveDocumentId,
        Documents = Documents
    };

    public DrawingInspectResponse InspectDrawing(DrawingInspectRequest request) =>
        InspectResponse ?? new DrawingInspectResponse
        {
            ProductName = "AutoCAD Fake",
            ProductVersion = "26.0.0",
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DocumentName = "test.dwg",
            IsActive = true,
            IsReadOnly = false,
            InsunitsCode = 4,
            InsunitsName = "Millimeters",
            UnitSource = "INSUNITS",
            CoordinateSystem = "WCS",
            Dbmod = 0,
            EditCounter = 0,
            DrawingStateDigest = "testdigest123456",
            Layers = [new AutoCadLayerSummary { Name = "0", ColorIndex = 7, Linetype = "Continuous" }],
            Counts = new InspectionEntityCounts
            {
                TotalEntities = 1,
                SupportedEntities = 1,
                UnsupportedEntities = 0,
                SkippedEntities = 0,
                CountsByType = new Dictionary<string, int> { ["LINE"] = 1 }
            },
            Entities =
            [
                new RawAutoCadEntityDto
                {
                    Handle = "1A",
                    Type = "LINE",
                    Layer = "0",
                    Line = new RawLineEntityDto
                    {
                        Start = [0.0, 0.0, 0.0],
                        End = [100.0, 0.0, 0.0]
                    }
                }
            ],
            UnsupportedEntities = [],
            HasMore = false,
            ContinuationToken = null
        };

    public DrawingPreviewResponse? PreviewResponse { get; set; }
    public DrawingApplyResponse? ApplyResponse { get; set; }
    public ExportDxfCopyResponse? ExportResponse { get; set; }

    public DrawingPreviewResponse PreviewChanges(DrawingPreviewRequest request) =>
        PreviewResponse ?? new DrawingPreviewResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DocumentName = "test.dwg",
            DrawingStateDigest = "testdigest123456",
            Dbmod = 0,
            EditCounter = 0,
            PreviewToken = "ptok.v1.mock_token.sig",
            TokenExpiresUtc = DateTime.UtcNow.AddMinutes(5).ToString("O"),
            PlannedOperationsCount = request.Batch.TotalOperationsCount,
            OperationsSummary = ["Planned mock operations"],
            DiffSummary = $"Plan: {request.Batch.TotalOperationsCount} operations",
            Warnings = null
        };

    public DrawingApplyResponse ApplyChanges(DrawingApplyRequest request) =>
        ApplyResponse ?? new DrawingApplyResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId,
            TransactionState = "committed",
            CreatedHandles = new Dictionary<string, string> { ["line_0"] = "2B" },
            ReassignedHandles = [],
            ReadbackVerification = new ReadbackVerificationDto
            {
                VerifiedCreatedCount = 1,
                VerifiedReassignedCount = 0,
                GeometryVerified = true,
                Details = ["Verified line_0 handle 2B"]
            },
            UpdatedDrawingStateDigest = "testdigest123456_updated",
            UpdatedDbmod = 1,
            UpdatedEditCounter = 1,
            Warnings = null
        };

    public ExportDxfCopyResponse ExportDxfCopy(ExportDxfCopyRequest request) =>
        ExportResponse ?? new ExportDxfCopyResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            ExportedPath = request.TargetPath,
            FileSizeBytes = 1024,
            Sha256Hex = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        };

    public AutoCadQueryEntitiesResponse? QueryEntitiesResponse { get; set; }
    public AutoCadAnnotationsAndBlocksResponse? AnnotationsResponse { get; set; }
    public AutoCadEditPreviewResponse? EditPreviewResponse { get; set; }
    public AutoCadEditApplyResponse? EditApplyResponse { get; set; }
    public AutoCadDocumentPreviewResponse? DocumentPreviewResponse { get; set; }
    public AutoCadDocumentApplyResponse? DocumentApplyResponse { get; set; }

    public AutoCadQueryEntitiesResponse QueryEntities(AutoCadQueryEntitiesRequest request) =>
        QueryEntitiesResponse ?? new AutoCadQueryEntitiesResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DocumentName = "test.dwg",
            InsunitsCode = 4,
            InsunitsName = "Millimeters",
            DrawingStateDigest = "testdigest123456",
            TotalEntities = 0,
            TotalMatched = 0,
            Offset = request.Offset ?? 0,
            Limit = request.Limit ?? 200,
            HasMore = false,
            Entities = []
        };

    public AutoCadAnnotationsAndBlocksResponse InspectAnnotationsAndBlocks(AutoCadAnnotationsAndBlocksRequest request) =>
        AnnotationsResponse ?? new AutoCadAnnotationsAndBlocksResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DocumentName = "test.dwg",
            DrawingStateDigest = "testdigest123456"
        };

    public AutoCadEditPreviewResponse PreviewEdit(AutoCadEditPreviewRequest request) =>
        EditPreviewResponse ?? new AutoCadEditPreviewResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DocumentName = "test.dwg",
            DrawingStateDigest = "testdigest123456",
            PlanSha256 = "0".PadRight(64, '0'),
            PreviewToken = "ptok.v1.mock.sig",
            TokenExpiresUtc = DateTime.UtcNow.AddMinutes(5).ToString("O"),
            TotalOperations = request.Operations.Count,
            ChunkSize = request.ChunkSize ?? 500,
            PlannedChunkCount = (request.Operations.Count + (request.ChunkSize ?? 500) - 1) / (request.ChunkSize ?? 500),
            GloballyAtomic = request.Operations.Count <= (request.ChunkSize ?? 500),
            DiffSummary = $"Fake preview {request.Operations.Count} ops"
        };

    public AutoCadEditApplyResponse ApplyEdit(AutoCadEditApplyRequest request) =>
        EditApplyResponse ?? new AutoCadEditApplyResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId,
            TransactionState = "committed",
            GloballyAtomic = true,
            ReadbackVerified = true,
            ChunkCount = 1,
            UpdatedDrawingStateDigest = "testdigest123456_updated"
        };

    public AutoCadDocumentPreviewResponse PreviewDocumentLifecycle(AutoCadDocumentLifecycleRequest request) =>
        DocumentPreviewResponse ?? new AutoCadDocumentPreviewResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            Action = request.Action,
            DrawingStateDigest = "testdigest123456",
            PlanSha256 = "0".PadRight(64, '0'),
            PreviewToken = "ptok.v1.mock.sig",
            TokenExpiresUtc = DateTime.UtcNow.AddMinutes(5).ToString("O"),
            Summary = $"Fake preview {request.Action}"
        };

    public AutoCadDocumentApplyResponse ApplyDocumentLifecycle(AutoCadDocumentApplyRequest request) =>
        DocumentApplyResponse ?? new AutoCadDocumentApplyResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId,
            Action = request.Request.Action,
            Succeeded = true,
            Summary = $"Fake apply {request.Request.Action}"
        };

    public AutoCadMeasureAndAnalyzeResponse? MeasureAndAnalyzeResponse { get; set; }
    public AutoCadQaAndCompareResponse? QaAndCompareResponse { get; set; }

    public AutoCadMeasureAndAnalyzeResponse MeasureAndAnalyze(AutoCadMeasureAndAnalyzeRequest request)
    {
        request.Validate();
        return MeasureAndAnalyzeResponse ?? new AutoCadMeasureAndAnalyzeResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DrawingStateDigest = "testdigest123456",
            InsunitsCode = 6,
            Action = request.Action,
            AnalyzedHandles = request.Handles ?? ["1A", "1B"],
            PairwiseIntersections =
            [
                new AutoCadCurveIntersectionDto { HandleA = "1A", HandleB = "1B", Kind = "on_both_operands", Point = [5.0, 0.0, 0.0], ParamA = 0.5, ParamB = 0.5 }
            ],
            OsnapPoints =
            [
                new AutoCadOsnapPointDto { Handle = "1A", EntityType = "LINE", OsnapKind = "endpoint", Point = [0.0, 0.0, 0.0] }
            ]
        };
    }

    public AutoCadQaAndCompareResponse QaAndCompare(AutoCadQaAndCompareRequest request)
    {
        request.Validate();
        return QaAndCompareResponse ?? new AutoCadQaAndCompareResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DrawingStateDigest = "testdigest123456",
            InsunitsCode = 6,
            Action = request.Action,
            EvaluatedEntities = 4,
            TotalFindings = 0,
            IsClean = true
        };
    }

    public AutoCadLayerStylePreviewResponse PreviewLayerStyle(AutoCadLayerStylePreviewRequest request)
    {
        request.Validate();
        return new AutoCadLayerStylePreviewResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DrawingStateDigest = "testdigest123456",
            PlanSha256 = "0".PadRight(64, '0'),
            PreviewToken = "ptok.v1.mock_ls.sig",
            TokenExpiresUtc = DateTime.UtcNow.AddMinutes(5).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Fake preview {request.Operations.Count} layer/style op(s)"
        };
    }

    public AutoCadLayerStyleApplyResponse ApplyLayerStyle(AutoCadLayerStyleApplyRequest request)
    {
        request.Validate();
        return new AutoCadLayerStyleApplyResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId,
            TransactionState = "committed",
            ReadbackVerified = true,
            AffectedCount = request.Operations.Count,
            UpdatedDrawingStateDigest = "testdigest123456_updated",
            Results = request.Operations.Select(o => $"fake {o.Op}").ToList()
        };
    }

    public AutoCadBlockXrefPreviewResponse PreviewBlockXref(AutoCadBlockXrefPreviewRequest request)
    {
        request.Validate();
        return new AutoCadBlockXrefPreviewResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-fake-1",
            DrawingStateDigest = "testdigest123456",
            PlanSha256 = "0".PadRight(64, '0'),
            PreviewToken = "ptok.v1.mock_bx.sig",
            TokenExpiresUtc = DateTime.UtcNow.AddMinutes(5).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Fake preview {request.Operations.Count} block/xref op(s)"
        };
    }

    public AutoCadBlockXrefApplyResponse ApplyBlockXref(AutoCadBlockXrefApplyRequest request)
    {
        request.Validate();
        return new AutoCadBlockXrefApplyResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId,
            TransactionState = "committed",
            ReadbackVerified = true,
            UpdatedDrawingStateDigest = "testdigest123456_updated",
            Results = request.Operations.Select(o => $"fake {o.Op}").ToList()
        };
    }

    public AutoCadSelectAndFilterResponse SelectAndFilter(AutoCadSelectAndFilterRequest request)
    {
        request.Validate();
        return new AutoCadSelectAndFilterResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-1",
            DrawingStateDigest = "testdigest123456",
            InsunitsCode = 6,
            Mode = request.Mode,
            MatchedCount = 1,
            MatchedHandles = ["A1"],
            SelectionDigest = AutoCadPostconditionVerifier.ComputeSelectionHandlesSha256(["A1"]),
            CountsByType = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase) { ["LINE"] = 1 }
        };
    }

    public AutoCadLayoutViewportPreviewResponse PreviewLayoutViewport(AutoCadLayoutViewportPreviewRequest request)
    {
        request.Validate();
        return new AutoCadLayoutViewportPreviewResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId ?? ActiveDocumentId ?? "doc-1",
            DrawingStateDigest = "testdigest123456",
            PlanSha256 = "0".PadRight(64, '0'),
            PreviewToken = "ptok.v1.mock_lv.sig",
            TokenExpiresUtc = DateTime.UtcNow.AddMinutes(5).ToString("O"),
            PlannedOperations = request.Operations.Count,
            DiffSummary = $"Fake preview {request.Operations.Count} layout/viewport op(s)"
        };
    }

    public AutoCadLayoutViewportApplyResponse ApplyLayoutViewport(AutoCadLayoutViewportApplyRequest request)
    {
        request.Validate();
        return new AutoCadLayoutViewportApplyResponse
        {
            InstanceId = InstanceId,
            DocumentId = request.DocumentId,
            TransactionState = "committed",
            ReadbackVerified = true,
            UpdatedDrawingStateDigest = "testdigest123456_updated",
            Results = request.Operations.Select(o => $"fake {o.Op}").ToList()
        };
    }
}

internal sealed class ConfigurableDispatcher : IMainThreadDispatcher
{
    public int MainThreadId => Environment.CurrentManagedThreadId;
    public bool SimulateBusy { get; set; }
    public bool WrapFailure { get; set; }
    public int ArtificialDelayMs { get; set; }

    public async Task<T> InvokeOnMainThreadAsync<T>(Func<T> action, CancellationToken cancellationToken)
    {
        if (ArtificialDelayMs > 0)
        {
            await Task.Delay(ArtificialDelayMs, cancellationToken).ConfigureAwait(false);
        }

        if (WrapFailure)
            throw new System.Reflection.TargetInvocationException(new InvalidOperationException("private path"));

        if (SimulateBusy)
        {
            throw new HostExecutionException("HOST_BUSY", "Simulated AutoCAD busy state (CMDACTIVE > 0).", retryable: true);
        }

        return action();
    }
}

public static class Program
{
    private static Task TestDrawingRecovery()
    {
        var dir = Directory.CreateTempSubdirectory("cemp-recovery-test-");
        try
        {
            string source = Path.Combine(dir.FullName, "source.dxf");
            string dest = Path.Combine(dir.FullName, "result.dwg");
            File.WriteAllText(source, "source");
            File.WriteAllText(dest, "original");
            string digest = DrawingRecovery.Digest(source, dest, "state");
            (int, int) Write(string path) { File.WriteAllText(path, "new"); return (123, 4); }
            foreach (var mismatch in new[] { (122, 4), (123, 5) })
            {
                try
                {
                    DrawingRecovery.Publish(source, dest, true, "state", digest, Write, _ => mismatch);
                    throw new InvalidOperationException("Incorrect recovery accepted");
                }
                catch (HostExecutionException ex) when (ex.ErrorCode == "READBACK_MISMATCH") { }
                Assert(File.ReadAllText(dest) == "original" && dir.GetFiles().Length == 2, "Preserve target and clean staging");
            }
            DrawingRecovery.Publish(source, dest, true, "state", digest, Write, _ => (123, 4));
            Assert(File.ReadAllText(dest) == "new" && File.ReadAllText(source) == "source", "Publish verified copy");
            try
            {
                DrawingRecovery.Publish(source, dest, true, "state", digest, Write, _ => (123, 4));
                throw new InvalidOperationException("Stale preview accepted");
            }
            catch (HostExecutionException ex) when (ex.ErrorCode == "STALE_DRAWING_CONTEXT") { }
        }
        finally { dir.Delete(recursive: true); }
        return Task.CompletedTask;
    }

    public static async Task<int> Main()
    {
        Environment.SetEnvironmentVariable("CEMP_AUTOCAD_ALLOW_TEST_HOST", "1");
        var tests = new List<(string Name, Func<Task> Run)>
        {
            ("DtoRoundTripAndStrictUnknownFieldRejection", TestDtoRoundTripAndUnknownFieldRejectionAsync),
            ("FramingLimitsAndEmbeddedNewlines", TestFramingLimitsAndNewlinesAsync),
            ("InstanceRecordValidationAndSelection", TestInstanceRecordValidationAndSelectionAsync),
            ("DrawingRecovery", TestDrawingRecovery),
            ("NamedPipeBridgeAuthAndCommands", TestNamedPipeBridgeAuthAndCommandsAsync),
            ("NamedPipeBridgeBusyAndTimeout", TestNamedPipeBridgeBusyAndTimeoutAsync),
            ("OperationLedgerLifecycle", TestOperationLedgerLifecycleAsync),
            ("InspectionDtoRoundTripAndStrictValidation", TestInspectionDtoRoundTripAndStrictValidationAsync),
            ("ContinuationTokenAndStaleDetection", TestContinuationTokenAndStaleDetectionAsync),
            ("InspectionCountsReconciliation", TestInspectionCountsReconciliationAsync),
            ("DrawingStateDigestDeterminism", TestDrawingStateDigestDeterminismAsync),
            ("WorkerHostEndToEndWithFakeBridge", TestWorkerHostEndToEndAsync),
            ("WorkerHostConcurrentOperationsCorrelationDeterministic", TestWorkerHostConcurrentOperationsCorrelationDeterministicAsync),
            ("MutationPlanningTokenBindingAndStaleDetection", TestMutationPlanningTokenBindingAndStaleDetectionAsync),
            ("WorkerHostEndToEndDrawingMutation", TestWorkerHostEndToEndDrawingMutationAsync),
            ("StaleInstanceCleanupOnProcessExit", TestStaleInstanceCleanupOnProcessExitAsync),
            ("MultiInstanceStrictRouting", TestMultiInstanceStrictRoutingAsync),
            ("WorkerHostDisconnectClassifiesMutationAsUncertain", TestWorkerHostDisconnectClassifiesMutationAsUncertainAsync),
            ("PackageManifestAndChecksumIntegrity", TestPackageManifestAndChecksumIntegrityAsync),
            ("H3ContractsAndRichEntityRoundTrip", TestH3ContractsAndRichEntityRoundTripAsync),
            ("H3HashBoundTokenAndSingleUseReplayProtection", TestH3HashBoundTokenAndReplayProtectionAsync),
            ("H3WorkerHostEndToEndEditLifecycleAndArtifactTransportV1", TestH3WorkerHostEditLifecycleAndArtifactTransportAsync),
            ("H3FixAPostconditionVerificationSuite", TestH3FixAPostconditionVerificationAsync),
            ("H3FixBAuditMeasurementSuite", TestH3FixBAuditMeasurementAsync),
            ("H3FixDLayerMutationValidationSuite", TestH3FixDLayerMutationValidationAsync),
            ("H3Cf7ADimensionVerificationSuite", TestH3Cf7ADimensionVerificationAsync),
            ("H3Cf7BOffsetVerificationSuite", TestH3Cf7BOffsetVerificationAsync),
            ("H3Cf7CStrictMissingFieldReadbackSuite", TestH3Cf7CStrictMissingFieldReadbackAsync),
            ("H3Cf7EAuditFreshnessAndStaleProtectionSuite", TestH3Cf7EAuditFreshnessAndStaleProtectionAsync),
            ("CadX1GeometrySolverPostconditionAndIpcSuite", CadX1Tests.RunAsync),
            ("CadX2LayerStyleBlockXrefAndDocUtilitiesSuite", CadX2Tests.RunAsync),
            ("CadX3SelectionAnnotationsTablesHatchesSuite", CadX3Tests.RunAsync),
            ("CadX4LayoutViewportPlotAndNamedViewsSuite", CadX4Tests.RunAsync),
            ("CadX5MeasurementsSectionPropsAndCrosscheckSuite", CadX5Tests.RunAsync),
            ("CadX6QaStandardsDimensionTruthDiffAndCheckpointsSuite", CadX6Tests.RunAsync),
            ("CadX7CivilStructural2dDraftingWorkflowsSuite", CadX7Tests.RunAsync),
            ("Wf02DwgCoverageReportAndNestedTransformSuite", DwgCoverageReportTests.RunAsync),
            ("Pr10DynamicBlockAnd3dSolidSuite", Pr10DynamicBlockAnd3dSolidTests.RunAsync)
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

    private static void Assert([System.Diagnostics.CodeAnalysis.DoesNotReturnIf(false)] bool condition, string message)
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
        dispatcher.WrapFailure = true;
        var failed = await NamedPipeBridgeClient.SendRequestAsync(record, new BridgeCommandRequest
        {
            CorrelationId = "corr-inner",
            OperationId = "op-inner",
            Command = BridgeProtocolConstants.CmdDocumentList,
            TimeoutMs = 2000,
            Payload = JsonSerializer.SerializeToElement(new DocumentListRequest())
        }).ConfigureAwait(false);
        Assert(!failed.Succeeded && failed.Error?.Code == "PLUGIN_EXECUTION_ERROR"
            && failed.Error.Message.Contains("InvalidOperationException")
            && !failed.Error.Message.Contains("private path"), "Report only sanitized native cause");
        dispatcher.WrapFailure = false;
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

    private static Task TestInspectionDtoRoundTripAndStrictValidationAsync()
    {
        var req = new DrawingInspectRequest
        {
            InstanceId = "acad-test-1",
            DocumentId = "doc-test-1",
            PageSize = 250,
            ContinuationToken = "test_token",
            EntityCap = 5000,
            UnitOverride = "Millimeters"
        };
        string reqJson = JsonSerializer.Serialize(req, JsonFraming.DefaultOptions);
        var reqRoundTrip = JsonSerializer.Deserialize<DrawingInspectRequest>(reqJson, JsonFraming.DefaultOptions);
        Assert(reqRoundTrip != null && reqRoundTrip.PageSize == 250, "DrawingInspectRequest round-trip failed.");

        bool rejectedUnknown = false;
        try
        {
            string badJson = "{\"instance_id\":\"acad-1\",\"unknown_field\":\"surprise\"}";
            _ = JsonSerializer.Deserialize<DrawingInspectRequest>(badJson, JsonFraming.DefaultOptions);
        }
        catch (JsonException)
        {
            rejectedUnknown = true;
        }
        Assert(rejectedUnknown, "DrawingInspectRequest must reject unknown fields.");

        var resp = new DrawingInspectResponse
        {
            ProductName = "AutoCAD 2027",
            ProductVersion = "26.0.0",
            InstanceId = "acad-test-1",
            DocumentId = "doc-1",
            DocumentName = "site.dwg",
            IsActive = true,
            IsReadOnly = false,
            InsunitsCode = 4,
            InsunitsName = "Millimeters",
            UnitSource = "INSUNITS",
            CoordinateSystem = "WCS",
            Dbmod = 0,
            EditCounter = 42,
            DrawingStateDigest = "abcdef123456",
            Layers = [new AutoCadLayerSummary { Name = "FOUNDATIONS", ColorIndex = 1, Linetype = "Continuous", IsOff = false, IsFrozen = false, IsLocked = false }],
            Counts = new InspectionEntityCounts
            {
                TotalEntities = 4,
                SupportedEntities = 3,
                UnsupportedEntities = 1,
                SkippedEntities = 0,
                CountsByType = new Dictionary<string, int> { ["LINE"] = 1, ["CIRCLE"] = 1, ["ARC"] = 1, ["TEXT"] = 1 }
            },
            Entities =
            [
                new RawAutoCadEntityDto
                {
                    Handle = "10",
                    Type = "LINE",
                    Layer = "FOUNDATIONS",
                    CoordinateSpace = "WCS",
                    Line = new RawLineEntityDto { Start = [0.0, 0.0, 0.0], End = [10.0, 0.0, 0.0] }
                },
                new RawAutoCadEntityDto
                {
                    Handle = "11",
                    Type = "CIRCLE",
                    Layer = "FOUNDATIONS",
                    CoordinateSpace = "WCS",
                    Circle = new RawCircleEntityDto { Center = [5.0, 5.0, 0.0], Radius = 2.5, Normal = [0.0, 0.0, 1.0] }
                },
                new RawAutoCadEntityDto
                {
                    Handle = "12",
                    Type = "ARC",
                    Layer = "FOUNDATIONS",
                    CoordinateSpace = "WCS",
                    Arc = new RawArcEntityDto
                    {
                        Center = [0.0, 0.0, 0.0],
                        Radius = 5.0,
                        StartAngleRad = 0.0,
                        EndAngleRad = 1.57079632679,
                        StartPoint = [5.0, 0.0, 0.0],
                        EndPoint = [0.0, 5.0, 0.0],
                        Normal = [0.0, 0.0, 1.0]
                    }
                }
            ],
            UnsupportedEntities =
            [
                new UnsupportedEntityDiagnosticDto
                {
                    Handle = "13",
                    Type = "TEXT",
                    Layer = "FOUNDATIONS",
                    ReasonCode = "UNSUPPORTED_ENTITY_TYPE",
                    Message = "Text not supported"
                }
            ],
            HasMore = false
        };

        string respJson = JsonSerializer.Serialize(resp, JsonFraming.DefaultOptions);
        var respRoundTrip = JsonSerializer.Deserialize<DrawingInspectResponse>(respJson, JsonFraming.DefaultOptions);
        Assert(respRoundTrip != null && respRoundTrip.Entities.Count == 3, "DrawingInspectResponse round-trip failed.");
        Assert(respRoundTrip!.Counts.Reconciles(), "Counts must reconcile.");

        return Task.CompletedTask;
    }

    private static Task TestContinuationTokenAndStaleDetectionAsync()
    {
        string token = ContinuationTokenHelper.Encode("acad-1", "doc-1", 0, 5, 100);
        var payload = ContinuationTokenHelper.Decode(token, "acad-1", "doc-1", 0, 5);
        Assert(payload.Offset == 100, "ContinuationToken offset mismatch");

        bool instanceMismatch = false;
        try { ContinuationTokenHelper.Decode(token, "acad-2", "doc-1", 0, 5); }
        catch (HostExecutionException ex) when (ex.ErrorCode == "STALE_CONTINUATION_TOKEN") { instanceMismatch = true; }
        Assert(instanceMismatch, "Must throw STALE_CONTINUATION_TOKEN on instance mismatch");

        bool docMismatch = false;
        try { ContinuationTokenHelper.Decode(token, "acad-1", "doc-2", 0, 5); }
        catch (HostExecutionException ex) when (ex.ErrorCode == "STALE_CONTINUATION_TOKEN") { docMismatch = true; }
        Assert(docMismatch, "Must throw STALE_CONTINUATION_TOKEN on doc mismatch");

        bool dbmodMismatch = false;
        try { ContinuationTokenHelper.Decode(token, "acad-1", "doc-1", 1, 5); }
        catch (HostExecutionException ex) when (ex.ErrorCode == "STALE_CONTINUATION_TOKEN") { dbmodMismatch = true; }
        Assert(dbmodMismatch, "Must throw STALE_CONTINUATION_TOKEN on dbmod mismatch");

        bool editCounterMismatch = false;
        try { ContinuationTokenHelper.Decode(token, "acad-1", "doc-1", 0, 6); }
        catch (HostExecutionException ex) when (ex.ErrorCode == "STALE_CONTINUATION_TOKEN") { editCounterMismatch = true; }
        Assert(editCounterMismatch, "Must throw STALE_CONTINUATION_TOKEN on edit counter mismatch");

        bool invalidToken = false;
        try { ContinuationTokenHelper.Decode("not_base64_json", "acad-1", "doc-1", 0, 5); }
        catch (HostExecutionException ex) when (ex.ErrorCode == "INVALID_CONTINUATION_TOKEN") { invalidToken = true; }
        Assert(invalidToken, "Must throw INVALID_CONTINUATION_TOKEN on garbage input");

        return Task.CompletedTask;
    }

    private static Task TestInspectionCountsReconciliationAsync()
    {
        var countsValid = new InspectionEntityCounts
        {
            TotalEntities = 15,
            SupportedEntities = 10,
            UnsupportedEntities = 4,
            SkippedEntities = 1
        };
        Assert(countsValid.Reconciles(), "10 + 4 + 1 == 15 must reconcile.");

        var countsInvalid = new InspectionEntityCounts
        {
            TotalEntities = 15,
            SupportedEntities = 10,
            UnsupportedEntities = 4,
            SkippedEntities = 0
        };
        Assert(!countsInvalid.Reconciles(), "10 + 4 + 0 != 15 must NOT reconcile.");

        return Task.CompletedTask;
    }

    private static Task TestDrawingStateDigestDeterminismAsync()
    {
        string d1 = DrawingStateDigest.ComputeDigest("doc-1", 0, 10, ["LINE:1:0", "ARC:2:0"]);
        string d2 = DrawingStateDigest.ComputeDigest("doc-1", 0, 10, ["LINE:1:0", "ARC:2:0"]);
        Assert(d1 == d2, "Identical inputs must yield identical digest.");

        string d3 = DrawingStateDigest.ComputeDigest("doc-1", 1, 10, ["LINE:1:0", "ARC:2:0"]);
        Assert(d1 != d3, "Modified dbmod must alter digest.");

        string d4 = DrawingStateDigest.ComputeDigest("doc-1", 0, 11, ["LINE:1:0", "ARC:2:0"]);
        Assert(d1 != d4, "Modified edit counter must alter digest.");

        string d5 = DrawingStateDigest.ComputeDigest("doc-1", 0, 10, ["LINE:1:0"]);
        Assert(d1 != d5, "Modified entity signatures must alter digest.");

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
                    EffectiveCapabilities = [WorkerProtocolConstants.CapInstanceList, WorkerProtocolConstants.CapDocumentList, WorkerProtocolConstants.CapDrawingInspect],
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

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-op-inspect-1",
                OperationId = "op-inspect-1",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingInspect,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 3000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new DrawingInspectRequest { PageSize = 100 })
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            byte[] inBytes = Encoding.UTF8.GetBytes(inputSb.ToString());
            using var inStream = new MemoryStream(inBytes);
            using var outStream = new MemoryStream();
            using var errWriter = new StringWriter();

            var host = new AutoCadWorkerHost(inStream, outStream, errWriter, tempDir, allowTestHostProcess: true);
            int exitCode = await host.RunAsync().ConfigureAwait(false);
            Assert(exitCode == 0, $"WorkerHost RunAsync should return 0 on EOF, got {exitCode}");

            // Wait for all expected frames to be written to outStream
            var sw = Stopwatch.StartNew();
            string outputText = "";
            string[] lines = [];
            while (sw.ElapsedMilliseconds < 5000)
            {
                outputText = Encoding.UTF8.GetString(outStream.ToArray());
                lines = outputText.Split('\n', StringSplitOptions.RemoveEmptyEntries);
                if (lines.Length >= 3)
                {
                    break;
                }
                await Task.Delay(50).ConfigureAwait(false);
            }
            Assert(lines.Length >= 3, $"Expected at least 3 output frames (worker_hello + 2 operation_responses), got {lines.Length}");

            WorkerMessageEnvelopeDto helloEnv = JsonFraming.ParseEnvelopeFrame(lines[0], WorkerProtocolConstants.DefaultMaxFrameBytes);
            Assert(helloEnv.Message.Kind == "worker_hello", "First frame must be worker_hello");

            var responsesByCorrelation = new Dictionary<string, WorkerMessageEnvelopeDto>();
            for (int i = 1; i < lines.Length; i++)
            {
                WorkerMessageEnvelopeDto env = JsonFraming.ParseEnvelopeFrame(lines[i], WorkerProtocolConstants.DefaultMaxFrameBytes);
                Assert(env.Message.Kind == "operation_response", $"Frame {i} must be operation_response, got {env.Message.Kind}");
                Assert(!responsesByCorrelation.ContainsKey(env.CorrelationId), $"Duplicate response received for correlation '{env.CorrelationId}'");
                responsesByCorrelation[env.CorrelationId] = env;
            }

            Assert(responsesByCorrelation.ContainsKey("corr-op-doc-1"), "Missing response for corr-op-doc-1");
            WorkerMessageEnvelopeDto opDocEnv = responsesByCorrelation["corr-op-doc-1"];
            Assert(opDocEnv.OperationId == "op-doc-1", $"OperationId must match 'op-doc-1', got '{opDocEnv.OperationId}'");
            var docResp = opDocEnv.Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
            Assert(docResp is not null, "Document list response body was null");
            Assert(docResp.State == "succeeded", "Document list operation must succeed");
            Assert(docResp.CapabilityId == WorkerProtocolConstants.CapDocumentList, $"CapabilityId must match CapDocumentList, got '{docResp.CapabilityId}'");

            Assert(responsesByCorrelation.ContainsKey("corr-op-inspect-1"), "Missing response for corr-op-inspect-1");
            WorkerMessageEnvelopeDto opInspectEnv = responsesByCorrelation["corr-op-inspect-1"];
            Assert(opInspectEnv.OperationId == "op-inspect-1", $"OperationId must match 'op-inspect-1', got '{opInspectEnv.OperationId}'");
            var inspectResp = opInspectEnv.Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
            Assert(inspectResp is not null, "Drawing inspect response body was null");
            Assert(inspectResp.State == "succeeded", "Drawing inspect operation must succeed");
            Assert(inspectResp.CapabilityId == WorkerProtocolConstants.CapDrawingInspect, $"CapabilityId must match CapDrawingInspect, got '{inspectResp.CapabilityId}'");
        }
        finally
        {
            Directory.Delete(tempDir, recursive: true);
        }
    }

    private static async Task TestWorkerHostConcurrentOperationsCorrelationDeterministicAsync()
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"cemp-acad-conc-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);

        try
        {
            using Process self = Process.GetCurrentProcess();
            string pipeName = $"cemp-acad-conc-pipe-{Guid.NewGuid():N}";
            string nonceHex = InstanceDiscovery.GenerateNonceHex();

            var session = new FakeDrawingSession
            {
                InstanceId = "acad-conc-1",
                ActiveDocumentId = "doc-conc-1",
                Documents =
                [
                    new AutoCadDocumentSummary
                    {
                        DocumentId = "doc-conc-1",
                        Name = "ConcurrentTest.dwg",
                        IsActive = true,
                        InsunitsCode = 4,
                        InsunitsName = "Millimeters",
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

            var inputSb = new StringBuilder();
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-conc-hs",
                Message = WorkerMessageDto.Create("host_handshake", new HostHandshakePayload
                {
                    ExpectedWorkerId = WorkerProtocolConstants.WorkerId,
                    HostProtocolRange = new ProtocolVersionRange { Major = 1, MinMinor = 0, MaxMinor = 0 },
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-conc-hs-ack",
                Message = WorkerMessageDto.Create("host_handshake_response", new HostHandshakeResponsePayload
                {
                    WorkerId = WorkerProtocolConstants.WorkerId,
                    EffectiveCapabilities = [WorkerProtocolConstants.CapInstanceList, WorkerProtocolConstants.CapDocumentList, WorkerProtocolConstants.CapDrawingInspect],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            const int batchCount = 6;
            for (int i = 0; i < batchCount; i++)
            {
                bool isInspect = (i % 2 == 1);
                string cap = isInspect ? WorkerProtocolConstants.CapDrawingInspect : WorkerProtocolConstants.CapDocumentList;
                object payload = isInspect ? (object)new DrawingInspectRequest { PageSize = 50 } : new DocumentListRequest();

                inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
                {
                    CorrelationId = $"corr-batch-{i}",
                    OperationId = $"op-batch-{i}",
                    Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                    {
                        CapabilityId = cap,
                        Deadline = new OperationDeadlineDto { TimeoutMs = 5000, CancellationGraceMs = 500 },
                        Payload = JsonSerializer.SerializeToElement(payload)
                    })
                }, WorkerProtocolConstants.DefaultMaxFrameBytes));
            }

            byte[] inBytes = Encoding.UTF8.GetBytes(inputSb.ToString());
            using var inStream = new MemoryStream(inBytes);
            using var outStream = new MemoryStream();
            using var errWriter = new StringWriter();

            var host = new AutoCadWorkerHost(inStream, outStream, errWriter, tempDir, allowTestHostProcess: true);
            int exitCode = await host.RunAsync().ConfigureAwait(false);
            Assert(exitCode == 0, $"WorkerHost RunAsync should return 0 on EOF, got {exitCode}");

            var sw = Stopwatch.StartNew();
            string outputText = "";
            string[] lines = [];
            while (sw.ElapsedMilliseconds < 5000)
            {
                outputText = Encoding.UTF8.GetString(outStream.ToArray());
                lines = outputText.Split('\n', StringSplitOptions.RemoveEmptyEntries);
                if (lines.Length >= batchCount + 1)
                {
                    break;
                }
                await Task.Delay(50).ConfigureAwait(false);
            }
            Assert(lines.Length >= batchCount + 1, $"Expected at least {batchCount + 1} frames, got {lines.Length}");

            WorkerMessageEnvelopeDto helloEnv = JsonFraming.ParseEnvelopeFrame(lines[0], WorkerProtocolConstants.DefaultMaxFrameBytes);
            Assert(helloEnv.Message.Kind == "worker_hello", "First frame must be worker_hello");

            var responses = new Dictionary<string, WorkerMessageEnvelopeDto>();
            for (int i = 1; i < lines.Length; i++)
            {
                WorkerMessageEnvelopeDto env = JsonFraming.ParseEnvelopeFrame(lines[i], WorkerProtocolConstants.DefaultMaxFrameBytes);
                Assert(env.Message.Kind == "operation_response", $"Frame {i} must be operation_response, got {env.Message.Kind}");
                Assert(!responses.ContainsKey(env.CorrelationId), $"Duplicate response received for correlation '{env.CorrelationId}'");
                responses[env.CorrelationId] = env;
            }

            Assert(responses.Count == batchCount, $"Expected exactly {batchCount} operation responses, got {responses.Count}");
            for (int i = 0; i < batchCount; i++)
            {
                string expectedCorr = $"corr-batch-{i}";
                string expectedOp = $"op-batch-{i}";
                bool isInspect = (i % 2 == 1);
                string expectedCap = isInspect ? WorkerProtocolConstants.CapDrawingInspect : WorkerProtocolConstants.CapDocumentList;

                Assert(responses.ContainsKey(expectedCorr), $"Missing response for '{expectedCorr}'");
                WorkerMessageEnvelopeDto env = responses[expectedCorr];
                Assert(env.CorrelationId == expectedCorr, $"CorrelationId must match '{expectedCorr}', got '{env.CorrelationId}'");
                Assert(env.OperationId == expectedOp, $"OperationId must match '{expectedOp}', got '{env.OperationId}'");

                var resp = env.Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
                Assert(resp is not null, $"Response body for '{expectedOp}' was null");
                Assert(resp.State == "succeeded", $"Response for '{expectedOp}' must succeed, got state '{resp.State}'");
                Assert(resp.CapabilityId == expectedCap, $"CapabilityId for '{expectedOp}' must be '{expectedCap}', got '{resp.CapabilityId}'");
            }
        }
        finally
        {
            Directory.Delete(tempDir, recursive: true);
        }
    }

    private static Task TestMutationPlanningTokenBindingAndStaleDetectionAsync()
    {
        byte[] key = Encoding.UTF8.GetBytes("test-signing-key-32-bytes-long!!");
        string instanceId = "acad-test-inst";
        string docId = "doc-test-1";
        string digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 10, 4);

        var batch = new DrawingMutationBatchDto
        {
            Layers =
            [
                new CreateLayerMutationDto { Name = "TEST_LAYER", ColorIndex = 1 }
            ],
            Lines =
            [
                new CreateLineMutationDto { Start = [0, 0, 0], End = [100, 100, 0], Layer = "TEST_LAYER" }
            ]
        };

        // 1. Issue and verify valid token
        string token = PreviewTokenHelper.IssueToken(key, instanceId, docId, digest, "proj-1", "rev-1", batch, TimeSpan.FromMinutes(5));
        var payload = PreviewTokenHelper.VerifyToken(key, token, instanceId, docId, "proj-1", "rev-1", batch, digest);
        Assert(payload is not null && payload.InstanceId == instanceId, "Valid token must verify");

        // 2. Reject mismatched instance
        bool threwBadInst = false;
        try { PreviewTokenHelper.VerifyToken(key, token, "other-inst", docId, "proj-1", "rev-1", batch, digest); }
        catch (HostExecutionException) { threwBadInst = true; }
        Assert(threwBadInst, "Mismatched instance must fail verification");

        // 3. Reject mismatched doc
        bool threwBadDoc = false;
        try { PreviewTokenHelper.VerifyToken(key, token, instanceId, "other-doc", "proj-1", "rev-1", batch, digest); }
        catch (HostExecutionException) { threwBadDoc = true; }
        Assert(threwBadDoc, "Mismatched doc must fail verification");

        // 4. Reject mismatched drawing state digest (e.g. DBMOD changed)
        string staleDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 1, 11, 4);
        bool threwStale = false;
        try { PreviewTokenHelper.VerifyToken(key, token, instanceId, docId, "proj-1", "rev-1", batch, staleDigest); }
        catch (HostExecutionException) { threwStale = true; }
        Assert(threwStale, "Stale drawing state digest must fail verification");

        // 5. Reject tampered batch
        var tamperedBatch = new DrawingMutationBatchDto
        {
            Layers = batch.Layers,
            Lines =
            [
                new CreateLineMutationDto { Start = [0, 0, 0], End = [200, 200, 0], Layer = "TEST_LAYER" }
            ]
        };
        bool threwTampered = false;
        try { PreviewTokenHelper.VerifyToken(key, token, instanceId, docId, "proj-1", "rev-1", tamperedBatch, digest); }
        catch (HostExecutionException) { threwTampered = true; }
        Assert(threwTampered, "Tampered batch must fail verification");

        // 6. Reject expired token
        string expiredToken = PreviewTokenHelper.IssueToken(key, instanceId, docId, digest, "proj-1", "rev-1", batch, TimeSpan.FromMilliseconds(-100));
        bool threwExpired = false;
        try { PreviewTokenHelper.VerifyToken(key, expiredToken, instanceId, docId, "proj-1", "rev-1", batch, digest); }
        catch (HostExecutionException) { threwExpired = true; }
        Assert(threwExpired, "Expired token must fail verification");

        // 7. Batch validation rules
        var emptyBatch = new DrawingMutationBatchDto();
        bool threwEmpty = false;
        try { emptyBatch.Validate(); } catch (ProtocolValidationException) { threwEmpty = true; }
        Assert(threwEmpty, "Empty batch must throw ProtocolValidationException");

        var degenBatch = new DrawingMutationBatchDto
        {
            Lines = [new CreateLineMutationDto { Start = [10, 10, 0], End = [10, 10, 0], Layer = "0" }]
        };
        bool threwDegen = false;
        try { degenBatch.Validate(); } catch (ProtocolValidationException) { threwDegen = true; }
        Assert(threwDegen, "Degenerate line must throw ProtocolValidationException");

        return Task.CompletedTask;
    }

    private static async Task TestWorkerHostEndToEndDrawingMutationAsync()
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"cemp-acad-mut-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        string pipeName = $"cemp-test-mut-pipe-{Guid.NewGuid():N}";
        string nonceHex = "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff";

        var fakeSession = new FakeDrawingSession
        {
            InstanceId = "acad-mut-inst-1",
            ActiveDocumentId = "doc-mut-1",
            Documents =
            [
                new AutoCadDocumentSummary
                {
                    DocumentId = "doc-mut-1",
                    Name = "mut_test.dwg",
                    IsActive = true,
                    InsunitsCode = 4,
                    InsunitsName = "Millimeters"
                }
            ]
        };

        var dispatcher = new ConfigurableDispatcher();
        await using var server = new NamedPipeBridgeServer(fakeSession, dispatcher, pipeName, nonceHex);

        try
        {
            using var self = Process.GetCurrentProcess();
            var record = new AutoCadInstanceRecord
            {
                InstanceId = "acad-mut-inst-1",
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                PipeName = pipeName,
                HandshakeNonceHex = nonceHex
            };
            _ = InstanceDiscovery.WriteInstanceRecord(record, tempDir);

            var batch = new DrawingMutationBatchDto
            {
                Layers = [new CreateLayerMutationDto { Name = "NEW_LAYER", ColorIndex = 3 }],
                Lines = [new CreateLineMutationDto { Start = [0, 0, 0], End = [50, 50, 0], Layer = "NEW_LAYER" }]
            };

            var inputSb = new StringBuilder();
            // 1. Handshake
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-mut-hs",
                Message = WorkerMessageDto.Create("host_handshake", new HostHandshakePayload
                {
                    ExpectedWorkerId = WorkerProtocolConstants.WorkerId,
                    HostProtocolRange = new ProtocolVersionRange { Major = 1, MinMinor = 0, MaxMinor = 0 },
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-mut-hs-ack",
                Message = WorkerMessageDto.Create("host_handshake_response", new HostHandshakeResponsePayload
                {
                    WorkerId = WorkerProtocolConstants.WorkerId,
                    EffectiveCapabilities =
                    [
                        WorkerProtocolConstants.CapDrawingPreviewChange,
                        WorkerProtocolConstants.CapDrawingApplyChange,
                        WorkerProtocolConstants.CapDrawingExportDxfCopy
                    ],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            // 2. Preview Request
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-mut-preview",
                OperationId = "op-mut-preview",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingPreviewChange,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 3000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new DrawingPreviewRequest
                    {
                        DocumentId = "doc-mut-1",
                        Batch = batch
                    })
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            // 3. Apply Request without approval (Must fail)
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-mut-apply-unapproved",
                OperationId = "op-mut-apply-unapproved",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingApplyChange,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 3000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new DrawingApplyRequest
                    {
                        DocumentId = "doc-mut-1",
                        PreviewToken = "ptok.v1.mock_token.sig",
                        Approved = false,
                        ApprovalReference = "audit-mut-fail",
                        Batch = batch
                    })
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            // 4. Apply Request with approval (Must succeed)
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-mut-apply-approved",
                OperationId = "op-mut-apply-approved",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingApplyChange,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 3000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new DrawingApplyRequest
                    {
                        DocumentId = "doc-mut-1",
                        PreviewToken = "ptok.v1.mock_token.sig",
                        Approved = true,
                        ApprovalReference = "audit-mut-ok",
                        Batch = batch
                    })
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            // 5. Export DXF copy Request
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-mut-export",
                OperationId = "op-mut-export",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingExportDxfCopy,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 3000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new ExportDxfCopyRequest
                    {
                        DocumentId = "doc-mut-1",
                        TargetPath = Path.Combine(tempDir, "copy.dxf")
                    })
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            byte[] inBytes = Encoding.UTF8.GetBytes(inputSb.ToString());
            using var inStream = new MemoryStream(inBytes);
            using var outStream = new MemoryStream();
            using var errWriter = new StringWriter();

            var host = new AutoCadWorkerHost(inStream, outStream, errWriter, tempDir, allowTestHostProcess: true);
            int exitCode = await host.RunAsync().ConfigureAwait(false);
            Assert(exitCode == 0, $"WorkerHost RunAsync should return 0 on EOF, got {exitCode}");

            // Wait for all 5 expected frames (worker_hello + 4 responses)
            var sw = Stopwatch.StartNew();
            string outputText = "";
            string[] lines = [];
            while (sw.ElapsedMilliseconds < 5000)
            {
                outputText = Encoding.UTF8.GetString(outStream.ToArray());
                lines = outputText.Split('\n', StringSplitOptions.RemoveEmptyEntries);
                if (lines.Length >= 5)
                {
                    break;
                }
                await Task.Delay(50).ConfigureAwait(false);
            }
            Assert(lines.Length >= 5, $"Expected at least 5 frames, got {lines.Length}");

            var responses = new Dictionary<string, WorkerMessageEnvelopeDto>();
            for (int i = 1; i < lines.Length; i++)
            {
                var env = JsonFraming.ParseEnvelopeFrame(lines[i], WorkerProtocolConstants.DefaultMaxFrameBytes);
                responses[env.CorrelationId] = env;
            }

            // Verify Preview
            Assert(responses.ContainsKey("corr-mut-preview"), "Missing preview response");
            var previewResp = responses["corr-mut-preview"].Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
            Assert(previewResp is not null && previewResp.State == "succeeded", "Preview must succeed");

            // Verify Unapproved Apply fails
            Assert(responses.ContainsKey("corr-mut-apply-unapproved"), "Missing unapproved apply response");
            var unapprovedResp = responses["corr-mut-apply-unapproved"].Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
            Assert(unapprovedResp is not null && unapprovedResp.State == "failed", "Unapproved apply must fail");

            // Verify Approved Apply succeeds
            Assert(responses.ContainsKey("corr-mut-apply-approved"), "Missing approved apply response");
            var approvedResp = responses["corr-mut-apply-approved"].Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
            Assert(approvedResp is not null && approvedResp.State == "succeeded", "Approved apply must succeed");

            // Verify Export DXF succeeds
            Assert(responses.ContainsKey("corr-mut-export"), "Missing export response");
            var exportResp = responses["corr-mut-export"].Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
            Assert(exportResp is not null && exportResp.State == "succeeded", "Export DXF must succeed");
        }
        finally
        {
            Directory.Delete(tempDir, recursive: true);
        }
    }

    private static async Task TestStaleInstanceCleanupOnProcessExitAsync()
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"cemp-test-stale-clean-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            int deadPid = 9999999;
            var deadRecord = new AutoCadInstanceRecord
            {
                InstanceId = "acad-dead-1",
                Pid = deadPid,
                ProcessStartTimeUtcFileTime = 130000000000000000L,
                ProcessStartTimeUtc = DateTimeOffset.UtcNow.ToString("O"),
                ExecutablePath = @"D:\Autocad\AutoCAD 2027\acad.exe",
                ProductName = "AutoCAD 2027",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0.0",
                HostedRuntime = ".NET 10.0",
                PipeName = $"cemp-acad-dead-{Guid.NewGuid():N}",
                HandshakeNonceHex = InstanceDiscovery.GenerateNonceHex()
            };
            string writtenPath = InstanceDiscovery.WriteInstanceRecord(deadRecord, tempDir);
            Assert(File.Exists(writtenPath), "Dead instance record file must exist initially");

            var (valid, skipped) = InstanceDiscovery.DiscoverValidRecords(tempDir, allowTestHostProcess: true, cleanupStaleRecords: true);
            Assert(valid.Count == 0, "Dead record must not be in valid list");
            Assert(skipped.Any(s => s.ReasonCode == "PROCESS_NOT_RUNNING"), "Must report PROCESS_NOT_RUNNING in skipped diagnostics");
            Assert(!File.Exists(writtenPath), "Dead instance record file must be cleaned up (deleted) from disk");
        }
        finally
        {
            if (Directory.Exists(tempDir))
            {
                Directory.Delete(tempDir, recursive: true);
            }
        }
        await Task.CompletedTask;
    }

    private static async Task TestMultiInstanceStrictRoutingAsync()
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"cemp-test-multi-inst-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            using var self = Process.GetCurrentProcess();
            string nonce1 = InstanceDiscovery.GenerateNonceHex();
            string nonce2 = InstanceDiscovery.GenerateNonceHex();

            var inst1 = new AutoCadInstanceRecord
            {
                InstanceId = "acad-multi-1",
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                ProductName = "AutoCAD 2027",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0.0",
                HostedRuntime = ".NET 10.0",
                PipeName = $"cemp-acad-multi-1-{Guid.NewGuid():N}",
                HandshakeNonceHex = nonce1
            };
            var inst2 = new AutoCadInstanceRecord
            {
                InstanceId = "acad-multi-2",
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                ProductName = "AutoCAD 2027",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0.0",
                HostedRuntime = ".NET 10.0",
                PipeName = $"cemp-acad-multi-2-{Guid.NewGuid():N}",
                HandshakeNonceHex = nonce2
            };

            InstanceDiscovery.WriteInstanceRecord(inst1, tempDir);
            InstanceDiscovery.WriteInstanceRecord(inst2, tempDir);

            // Ambiguous when instance_id omitted
            try
            {
                InstanceDiscovery.SelectTargetInstance(null, tempDir, allowTestHostProcess: true);
                Assert(false, "Should throw AMBIGUOUS_INSTANCE when 2 instances active and target omitted");
            }
            catch (HostExecutionException ex)
            {
                Assert(ex.ErrorCode == "AMBIGUOUS_INSTANCE", $"Expected AMBIGUOUS_INSTANCE, got {ex.ErrorCode}");
            }

            // Explicit target 1 routes to inst1
            var target1 = InstanceDiscovery.SelectTargetInstance("acad-multi-1", tempDir, allowTestHostProcess: true);
            Assert(target1.InstanceId == "acad-multi-1", "Must route to inst1");

            // Explicit target 2 routes to inst2
            var target2 = InstanceDiscovery.SelectTargetInstance("acad-multi-2", tempDir, allowTestHostProcess: true);
            Assert(target2.InstanceId == "acad-multi-2", "Must route to inst2");

            // Unknown target throws INSTANCE_NOT_FOUND
            try
            {
                InstanceDiscovery.SelectTargetInstance("acad-nonexistent", tempDir, allowTestHostProcess: true);
                Assert(false, "Should throw INSTANCE_NOT_FOUND for unknown target");
            }
            catch (HostExecutionException ex)
            {
                Assert(ex.ErrorCode == "INSTANCE_NOT_FOUND", $"Expected INSTANCE_NOT_FOUND, got {ex.ErrorCode}");
            }
        }
        finally
        {
            if (Directory.Exists(tempDir))
            {
                Directory.Delete(tempDir, recursive: true);
            }
        }
        await Task.CompletedTask;
    }

    private static async Task TestWorkerHostDisconnectClassifiesMutationAsUncertainAsync()
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"cemp-test-disconnect-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            using var self = Process.GetCurrentProcess();
            string validNonce = InstanceDiscovery.GenerateNonceHex();
            string deadPipe = $"cemp-dead-pipe-{Guid.NewGuid():N}";
            var deadPipeRecord = new AutoCadInstanceRecord
            {
                InstanceId = "acad-deadpipe-1",
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                ProductName = "AutoCAD 2027",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0.0",
                HostedRuntime = ".NET 10.0",
                PipeName = deadPipe,
                HandshakeNonceHex = validNonce
            };
            InstanceDiscovery.WriteInstanceRecord(deadPipeRecord, tempDir);

            // 1. Handshake
            var hsPayload = new HostHandshakePayload
            {
                HostProtocolRange = new ProtocolVersionRange
                {
                    ProtocolId = WorkerProtocolConstants.ProtocolId,
                    Major = WorkerProtocolConstants.CurrentMajor,
                    MinMinor = 0,
                    MaxMinor = WorkerProtocolConstants.CurrentMinor
                },
                ExpectedWorkerId = WorkerProtocolConstants.WorkerId,
                MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
            };
            var hsEnv = new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-hs",
                Message = WorkerMessageDto.Create("host_handshake", hsPayload)
            };

            var hsAckEnv = new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-hs-ack",
                Message = WorkerMessageDto.Create("host_handshake_response", new HostHandshakeResponsePayload
                {
                    WorkerId = WorkerProtocolConstants.WorkerId,
                    EffectiveCapabilities =
                    [
                        WorkerProtocolConstants.CapDrawingInspect,
                        WorkerProtocolConstants.CapDrawingApplyChange
                    ],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            };

            // 2. Read-only inspection on dead pipe -> fails with State == "failed", Retryable == true
            var inspectReq = new VersionedOperationRequestDto
            {
                CapabilityId = WorkerProtocolConstants.CapDrawingInspect,
                Deadline = new OperationDeadlineDto { TimeoutMs = 3000 },
                Payload = JsonSerializer.SerializeToElement(new DrawingInspectRequest { InstanceId = "acad-deadpipe-1" })
            };
            var inspectEnv = new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-dead-inspect",
                OperationId = "op-dead-inspect",
                Message = WorkerMessageDto.Create("operation_request", inspectReq)
            };

            // 3. Mutation apply on dead pipe -> classifies with State == "uncertain", Retryable == false
            var applyReq = new VersionedOperationRequestDto
            {
                CapabilityId = WorkerProtocolConstants.CapDrawingApplyChange,
                Deadline = new OperationDeadlineDto { TimeoutMs = 3000 },
                Payload = JsonSerializer.SerializeToElement(new DrawingApplyRequest
                {
                    InstanceId = "acad-deadpipe-1",
                    DocumentId = "doc-1",
                    PreviewToken = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                    Approved = true,
                    ApprovalReference = "REF-RELIABILITY-TEST-1",
                    Batch = new DrawingMutationBatchDto
                    {
                        Lines = [new CreateLineMutationDto { Start = [0, 0, 0], End = [1, 1, 0], Layer = "0" }]
                    }
                })
            };
            var applyEnv = new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-dead-apply",
                OperationId = "op-dead-apply",
                Message = WorkerMessageDto.Create("operation_request", applyReq)
            };

            var inputSb = new StringBuilder();
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(hsEnv, WorkerProtocolConstants.DefaultMaxFrameBytes));
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(hsAckEnv, WorkerProtocolConstants.DefaultMaxFrameBytes));
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(inspectEnv, WorkerProtocolConstants.DefaultMaxFrameBytes));
            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(applyEnv, WorkerProtocolConstants.DefaultMaxFrameBytes));

            byte[] inBytes = Encoding.UTF8.GetBytes(inputSb.ToString());
            using var inStream = new MemoryStream(inBytes);
            using var outStream = new MemoryStream();
            using var errWriter = new StringWriter();

            var host = new AutoCadWorkerHost(inStream, outStream, errWriter, tempDir, allowTestHostProcess: true);
            int exitCode = await host.RunAsync().ConfigureAwait(false);
            Assert(exitCode == 0, $"WorkerHost RunAsync should return 0, got {exitCode}. Diagnostic: {errWriter}");

            var sw = Stopwatch.StartNew();
            string outputText = "";
            string[] lines = [];
            while (sw.ElapsedMilliseconds < 10000)
            {
                outputText = Encoding.UTF8.GetString(outStream.ToArray());
                lines = outputText.Split('\n', StringSplitOptions.RemoveEmptyEntries);
                if (lines.Length >= 3)
                {
                    break;
                }
                await Task.Delay(50).ConfigureAwait(false);
            }
            Assert(lines.Length >= 3, $"Expected at least 3 frames, got {lines.Length}. Output: {outputText}");

            var responses = new Dictionary<string, WorkerMessageEnvelopeDto>();
            for (int i = 1; i < lines.Length; i++)
            {
                var env = JsonFraming.ParseEnvelopeFrame(lines[i], WorkerProtocolConstants.DefaultMaxFrameBytes);
                responses[env.CorrelationId] = env;
            }

            // Inspect on dead pipe
            Assert(responses.ContainsKey("corr-dead-inspect"), "Missing dead inspect response");
            var inspectResp = responses["corr-dead-inspect"].Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
            Assert(inspectResp is not null, "Inspect response parsed");
            Assert(inspectResp.State == "failed", $"Read-only inspect state must be 'failed', got '{inspectResp.State}'");
            Assert(inspectResp.Error is not null && inspectResp.Error.Retryable, "Read-only inspect error must be retryable");

            // Apply on dead pipe -> MUST BE UNCERTAIN and NOT RETRYABLE
            Assert(responses.ContainsKey("corr-dead-apply"), "Missing dead apply response");
            var applyResp = responses["corr-dead-apply"].Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions);
            Assert(applyResp is not null, "Apply response parsed");
            Assert(applyResp.State == "uncertain", $"Mutation apply state must be 'uncertain', got '{applyResp.State}'");
            Assert(applyResp.Error is not null && !applyResp.Error.Retryable, "Mutation apply error must NOT be retryable");
        }
        finally
        {
            if (Directory.Exists(tempDir))
            {
                Directory.Delete(tempDir, recursive: true);
            }
        }
    }

    private static async Task TestPackageManifestAndChecksumIntegrityAsync()
    {
        string manifestPath = Path.Combine(AppContext.BaseDirectory, "../../../../../dist/package-manifest.json");
        if (!File.Exists(manifestPath))
        {
            manifestPath = Path.Combine(AppContext.BaseDirectory, "../../../../../../workers/autocad-dotnet/dist/package-manifest.json");
        }

        if (File.Exists(manifestPath))
        {
            string json = await File.ReadAllTextAsync(manifestPath).ConfigureAwait(false);
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            Assert(root.TryGetProperty("package_name", out var pkgName) && pkgName.GetString() == "CEMP.AutoCad.bundle", "package_name must be CEMP.AutoCad.bundle");
            Assert(root.TryGetProperty("files", out var filesProp) && filesProp.ValueKind == JsonValueKind.Array, "files array must be present");

            string packageDir = Path.GetDirectoryName(manifestPath)!;
            string bundleDir = Path.Combine(packageDir, "CEMP.AutoCad.bundle");
            if (Directory.Exists(bundleDir))
            {
                foreach (var fileElem in filesProp.EnumerateArray())
                {
                    string relPath = fileElem.GetProperty("path").GetString()!;
                    string expectedSha = fileElem.GetProperty("sha256").GetString()!;
                    string fullPath = Path.Combine(bundleDir, relPath);
                    Assert(File.Exists(fullPath), $"Packaged file '{relPath}' must exist on disk");

                    byte[] fileBytes = await File.ReadAllBytesAsync(fullPath).ConfigureAwait(false);
                    byte[] hashBytes = System.Security.Cryptography.SHA256.HashData(fileBytes);
                    string actualSha = Convert.ToHexString(hashBytes).ToLowerInvariant();
                    Assert(string.Equals(actualSha, expectedSha, StringComparison.OrdinalIgnoreCase), $"SHA256 mismatch for {relPath}: expected {expectedSha}, got {actualSha}");
                }
            }
        }
        await Task.CompletedTask;
    }

    private static Task TestH3ContractsAndRichEntityRoundTripAsync()
    {
        var req = new AutoCadQueryEntitiesRequest
        {
            Layer = "STRUCT",
            EntityTypes = ["TEXT", "DIMENSION", "HATCH", "SPLINE", "3DFACE", "3DPOLY"],
            Bbox = new AutoCadBboxFilterDto { MinX = 0, MinY = 0, MaxX = 100, MaxY = 100, MinZ = -5, MaxZ = 20 },
            Offset = 0,
            Limit = 200
        };
        var (offset, limit) = req.Validate();
        Assert(offset == 0 && limit == 200, "Query validate returns expected bounds");

        var richResp = new AutoCadQueryEntitiesResponse
        {
            InstanceId = "acad-test-1",
            DocumentId = "doc-test-1",
            DocumentName = "frame.dwg",
            InsunitsCode = 4,
            InsunitsName = "Millimeters",
            DrawingStateDigest = "digest_h3_1",
            TotalEntities = 3,
            TotalMatched = 3,
            Offset = 0,
            Limit = 200,
            HasMore = false,
            Entities =
            [
                new AutoCadRichEntityDto
                {
                    Handle = "1A",
                    Type = "DIMENSION",
                    Layer = "STRUCT",
                    Dimension = new RawDimensionEntityDto
                    {
                        Subtype = "linear_or_aligned",
                        ActualMeasurement = 5000.0,
                        OverrideText = "OVERRIDE_9999",
                        IsTextOverridden = true,
                        TextPosition = [2500.0, 200.0, 0.0],
                        DefinitionPoints = [[0.0, 0.0, 0.0], [5000.0, 0.0, 0.0]]
                    }
                },
                new AutoCadRichEntityDto
                {
                    Handle = "1B",
                    Type = "HATCH",
                    Layer = "SLAB",
                    Hatch = new RawHatchEntityDto { PatternName = "ANSI31", SolidFill = false, Associative = true, LoopCount = 1, Area = 25000.0 }
                },
                new AutoCadRichEntityDto
                {
                    Handle = "1C",
                    Type = "3DFACE",
                    Layer = "SHELL",
                    Face3d = new RawFace3dEntityDto { Corners = [[0, 0, 0], [100, 0, 0], [100, 100, 50], [0, 100, 50]] }
                }
            ]
        };

        string json = JsonSerializer.Serialize(richResp, JsonFraming.DefaultOptions);
        var roundTrip = JsonSerializer.Deserialize<AutoCadQueryEntitiesResponse>(json, JsonFraming.DefaultOptions)!;
        Assert(roundTrip.Entities.Count == 3, "All 3 rich entities round-tripped");
        Assert(roundTrip.Entities[0].Dimension!.ActualMeasurement == 5000.0, "Geometric measurement preserved independently from override text");
        Assert(roundTrip.Entities[2].Face3d!.Corners[2][2] == 50.0, "3D Z coordinate preserved");

        bool invalidOpRejected = false;
        try
        {
            new AutoCadEditOpDto { Op = "send_command_raw" }.Validate();
        }
        catch (ProtocolValidationException)
        {
            invalidOpRejected = true;
        }
        Assert(invalidOpRejected, "Arbitrary command op rejected");
        return Task.CompletedTask;
    }

    private static Task TestH3HashBoundTokenAndReplayProtectionAsync()
    {
        byte[] key = System.Security.Cryptography.RandomNumberGenerator.GetBytes(32);
        var nonces = new HashSet<string>(StringComparer.Ordinal);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { op = "create_line", count = 5 });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            key, "acad-1", "doc-1", "digest-1", "PROJ-1", "3", planSha, TimeSpan.FromMinutes(5));

        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            key, nonces, token, "acad-1", "doc-1", "PROJ-1", "3", planSha, "digest-1");

        bool replayBlocked = false;
        try
        {
            PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
                key, nonces, token, "acad-1", "doc-1", "PROJ-1", "3", planSha, "digest-1");
        }
        catch (HostExecutionException ex) when (ex.ErrorCode == "REPLAY_DETECTED")
        {
            replayBlocked = true;
        }
        Assert(replayBlocked, "Reusing single-use token nonce must throw REPLAY_DETECTED");

        // Containment rejection on parent traversal in ArtifactTransportHelper
        string root = Path.Combine(Path.GetTempPath(), $"cemp_acad_contain_{Guid.NewGuid():N}");
        Directory.CreateDirectory(root);
        try
        {
            bool traversalBlocked = false;
            try
            {
                ArtifactTransportHelper.ResolveSafeContainedPath(root, "../escape.json");
            }
            catch (ProtocolValidationException)
            {
                traversalBlocked = true;
            }
            Assert(traversalBlocked, "Path traversal outside artifact_root rejected");
        }
        finally
        {
            if (Directory.Exists(root)) Directory.Delete(root, recursive: true);
        }

        return Task.CompletedTask;
    }

    private static async Task TestH3WorkerHostEditLifecycleAndArtifactTransportAsync()
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"cemp_acad_h3_{Guid.NewGuid():N}");
        string artifactRoot = Path.Combine(tempDir, "artifacts");
        Directory.CreateDirectory(tempDir);
        Directory.CreateDirectory(artifactRoot);
        Environment.SetEnvironmentVariable(InstanceDiscovery.InstanceDirEnvVar, tempDir);

        try
        {
            using var proc = Process.GetCurrentProcess();
            string pipeName = $"cemp-acad-h3-{Guid.NewGuid():N}";
            string nonceHex = InstanceDiscovery.GenerateNonceHex();

            // Populate > 5 MiB of entities so query_entities exercises v1.1 ArtifactTransport offload cleanly
            var largeEntities = new List<AutoCadRichEntityDto>(18000);
            for (int i = 0; i < 18000; i++)
            {
                largeEntities.Add(new AutoCadRichEntityDto
                {
                    Handle = $"H{i:X5}",
                    Type = "TEXT",
                    Layer = "NOTES_LARGE_LAYER_NAME_FOR_PAYLOAD_TEST",
                    Text = new RawTextEntityDto
                    {
                        Value = $"ELEMENT_MARKER_TAG_{i:D5}_ABCDEFGHIJKLMNOPQRSTUVWXYZ",
                        Location = [i * 1.5, 10.0, 0.0],
                        Height = 250.0,
                        RotationDeg = 0.0
                    }
                });
            }

            var fakeSession = new FakeDrawingSession
            {
                InstanceId = $"acad-{proc.Id}-h3test",
                ActiveDocumentId = "doc-h3-1",
                QueryEntitiesResponse = new AutoCadQueryEntitiesResponse
                {
                    InstanceId = $"acad-{proc.Id}-h3test",
                    DocumentId = "doc-h3-1",
                    DocumentName = "large.dwg",
                    InsunitsCode = 4,
                    InsunitsName = "Millimeters",
                    DrawingStateDigest = "digest-large-1",
                    TotalEntities = largeEntities.Count,
                    TotalMatched = largeEntities.Count,
                    Offset = 0,
                    Limit = 2000,
                    HasMore = false,
                    Entities = largeEntities
                }
            };

            var dispatcher = new ConfigurableDispatcher();
            await using var server = new NamedPipeBridgeServer(
                fakeSession, dispatcher, pipeName, nonceHex,
                maxFrameBytes: BridgeProtocolConstants.MaxAllowedBridgeFrameBytes,
                allowTestFallback: true);

            InstanceDiscovery.WriteInstanceRecord(new AutoCadInstanceRecord
            {
                SchemaVersion = "1.0",
                InstanceId = fakeSession.InstanceId,
                Pid = proc.Id,
                ProcessStartTimeUtcFileTime = proc.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = proc.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                ProductName = "AutoCAD Test Host",
                ProductSeries = "R26.0",
                ProductVersion = "26.0.0",
                HostedRuntime = ".NET 10",
                PipeName = pipeName,
                HandshakeNonceHex = nonceHex
            }, tempDir);

            // Build input requests to AutoCadWorkerHost (v1.1 handshake + query_entities with output_slot + document apply)
            var inputRequests = new StringBuilder();
            inputRequests.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-hs-h3",
                Message = WorkerMessageDto.Create("host_handshake", new HostHandshakePayload
                {
                    ExpectedWorkerId = WorkerProtocolConstants.WorkerId,
                    HostProtocolRange = new ProtocolVersionRange { Major = 1, MinMinor = 0, MaxMinor = 1 },
                    SupportedFeatures = [WorkerProtocolConstants.FeatureArtifactTransportV1],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputRequests.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-ack-h3",
                Message = WorkerMessageDto.Create("host_handshake_response", new HostHandshakeResponsePayload
                {
                    WorkerId = WorkerProtocolConstants.WorkerId,
                    NegotiatedVersion = ProtocolVersion.Current(),
                    EffectiveCapabilities = [WorkerProtocolConstants.CapDrawingQueryEntities, WorkerProtocolConstants.CapDocumentLifecycleApply],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputRequests.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-q-large",
                OperationId = "op-q-large",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingQueryEntities,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 15000, CancellationGraceMs = 500 },
                    ArtifactRoot = artifactRoot,
                    OutputSlots =
                    [
                        new AuthorizedOutputSlotDto
                        {
                            ArtifactId = "query_out",
                            MediaType = "application/json",
                            RelativePath = "responses/large_query.json",
                            MaxByteLength = 32 * 1024 * 1024
                        }
                    ],
                    Payload = JsonSerializer.SerializeToElement(new AutoCadQueryEntitiesRequest
                    {
                        InstanceId = fakeSession.InstanceId,
                        Limit = 2000
                    }, JsonFraming.DefaultOptions)
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            using var inStream = new MemoryStream(Encoding.UTF8.GetBytes(inputRequests.ToString()));
            using var outStream = new MemoryStream();
            using var diagWriter = new StringWriter();

            var worker = new AutoCadWorkerHost(inStream, outStream, diagWriter, tempDir, allowTestHostProcess: true);
            int exitCode = await worker.RunAsync().ConfigureAwait(false);
            Assert(exitCode == 0, $"Worker exited with {exitCode}: {diagWriter}");

            var waitSw = Stopwatch.StartNew();
            string[] lines = [];
            while (waitSw.ElapsedMilliseconds < 5000)
            {
                lines = Encoding.UTF8.GetString(outStream.ToArray()).Split('\n', StringSplitOptions.RemoveEmptyEntries);
                if (lines.Length >= 2 && lines.Any(l => l.Contains("corr-q-large"))) break;
                await Task.Delay(25).ConfigureAwait(false);
            }
            // Hello (1.1), Query response (offloaded!)
            WorkerMessageEnvelopeDto? queryEnv = lines
                .Select(l => JsonFraming.ParseEnvelopeFrame(l, WorkerProtocolConstants.DefaultMaxFrameBytes))
                .FirstOrDefault(e => e.CorrelationId == "corr-q-large");
            Assert(queryEnv is not null, $"Received query_entities envelope within 1 MiB NDJSON limit (lines={lines.Length}, raw=[{string.Join(" | ", lines)}], diag={diagWriter})");
            Assert(queryEnv.ProtocolVersion.Minor == 1, $"Expected negotiated v1.1, got 1.{queryEnv.ProtocolVersion.Minor}");

            var opResp = queryEnv.Message.Body.Deserialize<VersionedOperationResponseDto>(JsonFraming.DefaultOptions)!;
            Assert(opResp.State == "succeeded", $"Query state={opResp.State} err={opResp.Error?.Message}");
            Assert(opResp.OutputArtifacts is { Count: 1 }, "Large >5MiB payload offloaded via cemp.artifact_transport.v1");
            Assert(opResp.OutputArtifacts![0].ByteLength > 1_000_000UL, "Offloaded JSON artifact > 1 MiB");

            string artifactPath = ArtifactTransportHelper.ResolveSafeContainedPath(artifactRoot, opResp.OutputArtifacts[0].RelativePath);
            byte[] fileBytes = await File.ReadAllBytesAsync(artifactPath).ConfigureAwait(false);
            string actualSha = ArtifactTransportHelper.ComputeBytesSha256Hex(fileBytes);
            Assert(string.Equals(actualSha, opResp.OutputArtifacts[0].Sha256, StringComparison.OrdinalIgnoreCase), "Offloaded artifact SHA-256 verified");

            var decodedLarge = JsonSerializer.Deserialize<AutoCadQueryEntitiesResponse>(fileBytes, JsonFraming.DefaultOptions)!;
            Assert(decodedLarge.Entities.Count == 18000, $"Expected 18,000 entities in artifact, got {decodedLarge.Entities.Count}");
        }
        finally
        {
            Environment.SetEnvironmentVariable(InstanceDiscovery.InstanceDirEnvVar, null);
            if (Directory.Exists(tempDir)) Directory.Delete(tempDir, recursive: true);
        }
    }

    private sealed class FakeReadbackSource : IAutoCadReadbackSource
    {
        public Dictionary<string, EntityPostconditionSnapshot> Entities { get; } = new(StringComparer.OrdinalIgnoreCase);
        public Dictionary<string, LayerPostconditionSnapshot> Layers { get; } = new(StringComparer.OrdinalIgnoreCase);
        public HashSet<string> LiveHandles { get; } = new(StringComparer.OrdinalIgnoreCase);

        public EntityPostconditionSnapshot? TryGetEntity(string handle) =>
            LiveHandles.Contains(handle) && Entities.TryGetValue(handle, out var e) ? e : null;

        public LayerPostconditionSnapshot? TryGetLayer(string layerName) =>
            Layers.TryGetValue(layerName, out var l) ? l : null;

        public bool IsEntityLive(string handle) => LiveHandles.Contains(handle);
    }

    private static Task TestH3FixAPostconditionVerificationAsync()
    {
        // 1. Created entity exists but has incorrect geometry -> mismatch
        {
            var ops = new List<AutoCadEditOpDto>
            {
                new() { Op = "create_line", Layer = "0", Start = [0, 0, 0], End = [10, 0, 0] }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, ["10A"], [], []);
            var src = new FakeReadbackSource();
            src.LiveHandles.Add("10A");
            src.Entities["10A"] = new EntityPostconditionSnapshot
            {
                Handle = "10A",
                EntityType = "LINE",
                Layer = "0",
                Start = [0, 0, 0],
                End = [9.5, 0, 0] // wrong!
            };
            var res = AutoCadPostconditionVerifier.Verify(manifest, src, 6);
            Assert(!res.Verified && res.Mismatches.Any(m => m.Field == "end"), "Created entity wrong geometry must fail readback");
        }

        // 2-5. Move, Rotate, Scale postcondition comparison + wrong coord / wrong layer / wrong color detection
        {
            var preEnts = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["20A"] = new EntityPostconditionSnapshot
                {
                    Handle = "20A",
                    EntityType = "LINE",
                    Layer = "OLD_LAYER",
                    ColorIndex = 7,
                    Visible = true,
                    Normal = [0.0, 0.0, 1.0],
                    Start = [1.0, 0.0, 0.0],
                    End = [3.0, 0.0, 0.0]
                }
            };
            var ops = new List<AutoCadEditOpDto>
            {
                new() { Op = "move", Handles = ["20A"], Delta = [2.0, 1.0, 0.0] },
                new() { Op = "rotate", Handles = ["20A"], BasePoint = [3.0, 1.0, 0.0], AngleDeg = 90.0 },
                new() { Op = "scale", Handles = ["20A"], BasePoint = [3.0, 1.0, 0.0], Factor = 2.0 },
                new() { Op = "set_properties", Handles = ["20A"], TargetLayer = "BEAMS", ColorIndex = 1 }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                preEnts, new Dictionary<string, LayerPostconditionSnapshot>(), ops, [], ["20A"], []);

            // After move(2,1): (3,1)->(5,1); rotate 90deg around (3,1): (3,1)->(3,3); scale 2x around (3,1): (3,1)->(3,5)
            var goodSrc = new FakeReadbackSource();
            goodSrc.LiveHandles.Add("20A");
            goodSrc.Entities["20A"] = new EntityPostconditionSnapshot
            {
                Handle = "20A",
                EntityType = "LINE",
                Layer = "BEAMS",
                ColorIndex = 1,
                Visible = true,
                Normal = [0.0, 0.0, 1.0],
                Start = [3.0, 1.0, 0.0],
                End = [3.0, 5.0, 0.0]
            };
            var okRes = AutoCadPostconditionVerifier.Verify(manifest, goodSrc, 6);
            Assert(okRes.Verified, $"Move/Rotate/Scale/SetProperties postcondition failed: {string.Join("; ", okRes.Mismatches.Select(m => m.Message))}");

            // Wrong coordinate
            var badCoord = new FakeReadbackSource();
            badCoord.LiveHandles.Add("20A");
            badCoord.Entities["20A"] = goodSrc.Entities["20A"].Clone();
            badCoord.Entities["20A"].End = [3.0, 5.05, 0.0];
            Assert(!AutoCadPostconditionVerifier.Verify(manifest, badCoord, 6).Verified, "Modified wrong coordinate must fail");

            // Wrong layer
            var badLayer = new FakeReadbackSource();
            badLayer.LiveHandles.Add("20A");
            badLayer.Entities["20A"] = goodSrc.Entities["20A"].Clone();
            badLayer.Entities["20A"].Layer = "WRONG";
            Assert(!AutoCadPostconditionVerifier.Verify(manifest, badLayer, 6).Verified, "Modified wrong layer must fail");

            // Wrong color
            var badColor = new FakeReadbackSource();
            badColor.LiveHandles.Add("20A");
            badColor.Entities["20A"] = goodSrc.Entities["20A"].Clone();
            badColor.Entities["20A"].ColorIndex = 5;
            Assert(!AutoCadPostconditionVerifier.Verify(manifest, badColor, 6).Verified, "Modified wrong color must fail");
        }

        // 6. Block insertion transform & attributes
        {
            var ops = new List<AutoCadEditOpDto>
            {
                new()
                {
                    Op = "insert_block",
                    BlockName = "COL_SYM",
                    Layer = "COLS",
                    InsertionPoint = [100.0, 200.0, 0.0],
                    RotationDeg = 45.0,
                    Scale = [1.5, 1.5, 1.0],
                    Attributes = new Dictionary<string, string> { ["MARK"] = "C1" }
                }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, ["30A"], [], []);
            var src = new FakeReadbackSource();
            src.LiveHandles.Add("30A");
            src.Entities["30A"] = new EntityPostconditionSnapshot
            {
                Handle = "30A",
                EntityType = "INSERT",
                Layer = "COLS",
                BlockName = "COL_SYM",
                InsertionPoint = [100.0, 200.0, 0.0],
                RotationDeg = 45.0,
                Scale = [1.5, 1.5, 1.0],
                Attributes = new Dictionary<string, string> { ["MARK"] = "WRONG" }
            };
            var res = AutoCadPostconditionVerifier.Verify(manifest, src, 4);
            Assert(!res.Verified && res.Mismatches.Any(m => m.Kind == "attribute"), "Block attribute mismatch must fail readback");
        }

        // 7. Erased entity remains unexpectedly live
        {
            var ops = new List<AutoCadEditOpDto> { new() { Op = "erase", Handles = ["40A"] } };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, [], [], ["40A"]);
            var src = new FakeReadbackSource();
            src.LiveHandles.Add("40A");
            var res = AutoCadPostconditionVerifier.Verify(manifest, src, 4);
            Assert(!res.Verified && res.Mismatches.Any(m => m.Kind == "erased_entity"), "Erased entity remaining live must fail readback");
        }

        // 8. Layer mutation mismatch
        {
            var ops = new List<AutoCadEditOpDto>
            {
                new() { Op = "create_layer", Name = "STEEL", ColorIndex = 2, IsFrozen = true, IsLocked = true, IsOff = true }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, [], ["LAYER:STEEL"], []);
            var src = new FakeReadbackSource();
            src.Layers["STEEL"] = new LayerPostconditionSnapshot
            {
                Name = "STEEL",
                ColorIndex = 2,
                IsFrozen = false, // mismatch!
                IsLocked = true,
                IsOff = true
            };
            var res = AutoCadPostconditionVerifier.Verify(manifest, src, 4);
            Assert(!res.Verified && res.Mismatches.Any(m => m.Kind == "layer" && m.Field == "is_frozen"), "Layer flag mismatch must fail readback");
        }

        // 9-10. Committed-unverified / readback_mismatch DTO serialization (never falsely claims rolled_back)
        {
            var resp = new AutoCadEditApplyResponse
            {
                InstanceId = "acad-1",
                DocumentId = "doc-1",
                TransactionState = "readback_mismatch",
                GloballyAtomic = true,
                ReconciliationRequired = true,
                ReadbackVerified = false,
                ReadbackMismatches =
                [
                    new ReadbackMismatchDto { Kind = "modified_entity", Target = "20A", Field = "end", Expected = "[3,5,0]", Actual = "[3,4,0]", Message = "mismatch" }
                ]
            };
            string json = JsonSerializer.Serialize(resp, JsonFraming.DefaultOptions);
            Assert(json.Contains("\"transaction_state\":\"readback_mismatch\"") && json.Contains("\"reconciliation_required\":true"), "Readback mismatch response semantics must serialize cleanly");
        }

        // 11. Tolerance acceptance vs out-of-tolerance rejection
        {
            var tol = new CadVerificationTolerance(6); // Meters -> 1e-5
            Assert(tol.LengthEquals(10.0, 10.0 + 5e-6), "Within scale-aware tolerance should pass");
            Assert(!tol.LengthEquals(10.0, 10.0 + 5e-4), "Out-of-tolerance drift must fail");
        }

        // 12. ReadbackVerified cannot be true when any mandatory postcondition is missing
        {
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                [], ["UNTRACKED_HANDLE"], [], []);
            var res = AutoCadPostconditionVerifier.Verify(manifest, new FakeReadbackSource(), 6);
            Assert(!res.Verified && res.Mismatches.Any(m => m.Kind == "missing_postcondition"), "Missing postcondition must block ReadbackVerified");
        }

        return Task.CompletedTask;
    }

    private static Task TestH3FixBAuditMeasurementAsync()
    {
        // 1. Measured clean audit (fix_errors = false)
        var measuredZero = AuditResultHelper.ParseAuditOutput(
            "Auditing Header\nAudited 42 objects\nTotal errors found 0 fixed 0\n",
            fixErrors: false,
            "autocad_command_log");
        Assert(measuredZero.Succeeded && measuredZero.AuditStatus == "measured"
            && measuredZero.ErrorsFound == 0 && measuredZero.ErrorsFixed == 0 && !measuredZero.FixErrorsEnabled,
            "Clean measured audit must report 0/0 measured");

        // 2-3. Nonzero measured errors and measured fixed counts (fix_errors = true)
        var measuredNonZero = AuditResultHelper.ParseAuditOutput(
            "Auditing Entities\nTotal errors found 5 fixed 3\n",
            fixErrors: true,
            "autocad_command_log");
        Assert(measuredNonZero.Succeeded && measuredNonZero.AuditStatus == "measured"
            && measuredNonZero.ErrorsFound == 5 && measuredNonZero.ErrorsFixed == 3 && measuredNonZero.FixErrorsEnabled,
            "Nonzero measured audit must report 5 found / 3 fixed");

        // 4. Audit operation failure
        var failed = AuditResultHelper.Failed(true, "Database locked");
        Assert(!failed.Succeeded && failed.AuditStatus == "failed"
            && failed.ErrorsFound is null && failed.ErrorsFixed is null,
            "Failed audit must set Succeeded=false and null counts (never fabricate 0)");

        // 5-6. Counts unavailable & missing/malformed output -> must NEVER fabricate 0
        var emptyOut = AuditResultHelper.ParseAuditOutput("", fixErrors: false, "autocad_command_log");
        Assert(emptyOut.Succeeded && emptyOut.AuditStatus == "unavailable"
            && emptyOut.ErrorsFound is null && emptyOut.ErrorsFixed is null,
            "Empty audit output must be unavailable with null counts, not 0");

        var malformed = AuditResultHelper.ParseAuditOutput("Command completed.", fixErrors: true, "autocad_command_log");
        Assert(malformed.Succeeded && malformed.AuditStatus == "unavailable"
            && malformed.ErrorsFound is null && malformed.ErrorsFixed is null,
            "Malformed audit output must be unavailable with null counts, not 0");

        // 7. Contradictory output (fixed > 0 while fix_errors=false) rejected
        var contradictory = AuditResultHelper.ParseAuditOutput("Total errors found 2 fixed 2", fixErrors: false, "autocad_command_log");
        Assert(contradictory.AuditStatus == "unavailable" && contradictory.ErrorsFound is null,
            "Contradictory fixed>0 when fix_errors=false must not be accepted as measured");

        // 8-9. Response serialization preserves nullable counts and new status fields cleanly
        var respUnavailable = emptyOut.ToResponse("acad-1", "doc-1");
        string jsonUnavailable = JsonSerializer.Serialize(respUnavailable, JsonFraming.DefaultOptions);
        Assert(jsonUnavailable.Contains("\"audit_status\":\"unavailable\"")
            && !jsonUnavailable.Contains("\"audit_errors_found\"")
            && !jsonUnavailable.Contains("\"audit_errors_fixed\""),
            "Unavailable audit response must omit null counts rather than serializing 0");

        var respMeasured = measuredNonZero.ToResponse("acad-1", "doc-1");
        string jsonMeasured = JsonSerializer.Serialize(respMeasured, JsonFraming.DefaultOptions);
        var roundTrip = JsonSerializer.Deserialize<AutoCadDocumentApplyResponse>(jsonMeasured, JsonFraming.DefaultOptions)!;
        Assert(roundTrip.AuditStatus == "measured" && roundTrip.AuditErrorsFound == 5 && roundTrip.AuditErrorsFixed == 3 && roundTrip.AuditFixErrorsEnabled == true,
            "Measured audit response must round-trip cleanly");

        return Task.CompletedTask;
    }

    private static Task TestH3FixDLayerMutationValidationAsync()
    {
        // Reject invalid lineweight & empty linetype
        bool lwFailed = false;
        try
        {
            new AutoCadEditOpDto { Op = "set_layer_properties", Name = "STEEL", Lineweight = 999 }.Validate();
        }
        catch (ProtocolValidationException ex)
        {
            lwFailed = ex.Message.Contains("lineweight", StringComparison.OrdinalIgnoreCase);
        }
        Assert(lwFailed, "Invalid lineweight must throw ProtocolValidationException");

        bool ltFailed = false;
        try
        {
            new AutoCadEditOpDto { Op = "set_layer_properties", Name = "STEEL", Linetype = "   " }.Validate();
        }
        catch (ProtocolValidationException ex)
        {
            ltFailed = ex.Message.Contains("linetype", StringComparison.OrdinalIgnoreCase);
        }
        Assert(ltFailed, "Empty linetype must throw ProtocolValidationException");

        // Partial layer update must preserve unspecified properties in postcondition manifest
        var preLayers = new Dictionary<string, LayerPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
        {
            ["WALLS"] = new LayerPostconditionSnapshot
            {
                Name = "WALLS",
                ColorIndex = 3,
                Linetype = "DASHED",
                LineweightHundredthsMm = 35,
                IsFrozen = false,
                IsLocked = true,
                IsOff = false
            }
        };
        var ops = new List<AutoCadEditOpDto>
        {
            new() { Op = "set_layer_properties", Name = "WALLS", IsOff = true }
        };
        var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
            new Dictionary<string, EntityPostconditionSnapshot>(), preLayers, ops, [], ["LAYER:WALLS"], []);
        var src = new FakeReadbackSource();
        src.Layers["WALLS"] = new LayerPostconditionSnapshot
        {
            Name = "WALLS",
            ColorIndex = 3,
            Linetype = "DASHED",
            LineweightHundredthsMm = 35,
            IsFrozen = false,
            IsLocked = true,
            IsOff = true
        };
        var res = AutoCadPostconditionVerifier.Verify(manifest, src, 4);
        Assert(res.Verified, "Partial set_layer_properties must preserve unspecified properties and verify cleanly");

        return Task.CompletedTask;
    }

    private static Task TestH3Cf7ADimensionVerificationAsync()
    {
        // 1. Linear/aligned dimension creation passes when DefinitionPoints, DimensionLinePoint & Measurement match
        {
            var ops = new List<AutoCadEditOpDto>
            {
                new()
                {
                    Op = "create_dimension",
                    Layer = "DIMS",
                    DimensionSubtype = "aligned",
                    Start = [0, 0, 0],
                    End = [300, 400, 0],
                    Center = [150, 250, 0]
                }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, ["D1"], [], []);
            var src = new FakeReadbackSource();
            src.LiveHandles.Add("D1");
            src.Entities["D1"] = new EntityPostconditionSnapshot
            {
                Handle = "D1",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, 1],
                DimensionSubtype = "linear_or_aligned",
                DefinitionPoints = [[0, 0, 0], [300, 400, 0]],
                DimensionLinePoint = [276, 418, 0],
                DimensionMeasurement = 500.0
            };
            var res = AutoCadPostconditionVerifier.Verify(manifest, src, 4);
            Assert(res.Verified, "Aligned dimension matching defpoints, dimline point & measurement must verify");
        }

        // 2. Rotated dimension (30 deg) matches projected measurement & rotation
        {
            double[] p1 = [0, 0, 0];
            double[] p2 = [100, 100, 0];
            double rotRad = Math.PI / 6.0;
            double nx = -Math.Sin(rotRad), ny = Math.Cos(rotRad);
            double off = (50.0 - p2[0]) * nx + (140.0 - p2[1]) * ny;
            double[] expectedDlp = [p2[0] + off * nx, p2[1] + off * ny, 0];
            double expectedProj = Math.Abs(100.0 * Math.Cos(rotRad) + 100.0 * Math.Sin(rotRad));
            var ops = new List<AutoCadEditOpDto>
            {
                new()
                {
                    Op = "create_dimension",
                    Layer = "DIMS",
                    DimensionSubtype = "rotated",
                    Start = p1,
                    End = p2,
                    Center = [50, 140, 0],
                    RotationDeg = 30.0
                }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, ["D2"], [], []);
            var src = new FakeReadbackSource();
            src.LiveHandles.Add("D2");
            src.Entities["D2"] = new EntityPostconditionSnapshot
            {
                Handle = "D2",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, 1],
                DimensionSubtype = "rotated",
                DefinitionPoints = [p1, p2],
                DimensionLinePoint = expectedDlp,
                DimensionRotationDeg = 30.0,
                DimensionMeasurement = expectedProj
            };
            var res = AutoCadPostconditionVerifier.Verify(manifest, src, 4);
            Assert(res.Verified, "Rotated dimension must match projected measurement & rotation");
        }

        // 3. Radial dimension matches Center, ChordPoint & radial measurement
        {
            var ops = new List<AutoCadEditOpDto>
            {
                new()
                {
                    Op = "create_dimension",
                    Layer = "DIMS",
                    DimensionSubtype = "radial",
                    Start = [10, 20, 0],
                    End = [40, 60, 0]
                }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, ["D3"], [], []);
            var src = new FakeReadbackSource();
            src.LiveHandles.Add("D3");
            src.Entities["D3"] = new EntityPostconditionSnapshot
            {
                Handle = "D3",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, 1],
                DimensionSubtype = "radial",
                DefinitionPoints = [[10, 20, 0], [40, 60, 0]],
                DimensionMeasurement = 50.0
            };
            var res = AutoCadPostconditionVerifier.Verify(manifest, src, 4);
            Assert(res.Verified, "Radial dimension must verify Center, ChordPoint & radius measurement");
        }

        // 4. Diameter dimension matches ChordPoint, FarChordPoint & diameter measurement
        {
            var ops = new List<AutoCadEditOpDto>
            {
                new()
                {
                    Op = "create_dimension",
                    Layer = "DIMS",
                    DimensionSubtype = "diameter",
                    Start = [0, 0, 0],
                    End = [0, 200, 0]
                }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, ["D4"], [], []);
            var src = new FakeReadbackSource();
            src.LiveHandles.Add("D4");
            src.Entities["D4"] = new EntityPostconditionSnapshot
            {
                Handle = "D4",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, 1],
                DimensionSubtype = "diameter",
                DefinitionPoints = [[0, 0, 0], [0, 200, 0]],
                DimensionMeasurement = 200.0
            };
            var res = AutoCadPostconditionVerifier.Verify(manifest, src, 4);
            Assert(res.Verified, "Diameter dimension must verify chord points & diameter measurement");
        }

        // 5-8. Mismatched Measurement, DefinitionPoints, DimensionLinePoint, DimensionRotationDeg fail
        {
            var ops = new List<AutoCadEditOpDto>
            {
                new()
                {
                    Op = "create_dimension",
                    Layer = "DIMS",
                    DimensionSubtype = "rotated",
                    Start = [0, 0, 0],
                    End = [100, 0, 0],
                    Center = [50, 25, 0],
                    RotationDeg = 0.0
                }
            };
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                ops, ["D5"], [], []);

            EntityPostconditionSnapshot MakeValid() => new()
            {
                Handle = "D5",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, 1],
                DimensionSubtype = "rotated",
                DefinitionPoints = [[0, 0, 0], [100, 0, 0]],
                DimensionLinePoint = [100, 25, 0],
                DimensionRotationDeg = 0.0,
                DimensionMeasurement = 100.0
            };

            var badMeas = new FakeReadbackSource();
            badMeas.LiveHandles.Add("D5");
            badMeas.Entities["D5"] = MakeValid();
            badMeas.Entities["D5"].DimensionMeasurement = 101.0;
            Assert(AutoCadPostconditionVerifier.Verify(manifest, badMeas, 4).Mismatches.Any(m => m.Field == "dimension_measurement"),
                "Case 5: Fake dimension_measurement must fail verification");

            var badDef = new FakeReadbackSource();
            badDef.LiveHandles.Add("D5");
            badDef.Entities["D5"] = MakeValid();
            badDef.Entities["D5"].DefinitionPoints = [[0, 0, 0], [102, 0, 0]];
            Assert(AutoCadPostconditionVerifier.Verify(manifest, badDef, 4).Mismatches.Any(m => m.Field == "definition_points[1]"),
                "Case 6: Wrong definition_points must fail verification");

            var badLinePt = new FakeReadbackSource();
            badLinePt.LiveHandles.Add("D5");
            badLinePt.Entities["D5"] = MakeValid();
            badLinePt.Entities["D5"].DimensionLinePoint = [50, 99, 0];
            Assert(AutoCadPostconditionVerifier.Verify(manifest, badLinePt, 4).Mismatches.Any(m => m.Field == "dimension_line_point"),
                "Case 7: Wrong dimension_line_point must fail verification");

            var badRot = new FakeReadbackSource();
            badRot.LiveHandles.Add("D5");
            badRot.Entities["D5"] = MakeValid();
            badRot.Entities["D5"].DimensionRotationDeg = 15.0;
            Assert(AutoCadPostconditionVerifier.Verify(manifest, badRot, 4).Mismatches.Any(m => m.Field == "dimension_rotation_deg"),
                "Case 8: Wrong dimension_rotation_deg must fail verification");
        }

        // 9-12. Transforms on dimensions: move, rotate, scale, mirror
        {
            var pre = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["D6"] = new EntityPostconditionSnapshot
                {
                    Handle = "D6",
                    EntityType = "DIMENSION",
                    Layer = "DIMS",
                    Visible = true,
                    Normal = [0, 0, 1],
                    DimensionSubtype = "rotated",
                    DefinitionPoints = [[0, 0, 0], [100, 0, 0]],
                    DimensionLinePoint = [50, 20, 0],
                    DimensionRotationDeg = 0.0,
                    DimensionMeasurement = 100.0
                }
            };

            // Case 9: Move by (10, 20, 0)
            var moveManifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "move", Handles = ["D6"], Delta = [10, 20, 0] }],
                [], ["D6"], []);
            var moveSrc = new FakeReadbackSource();
            moveSrc.LiveHandles.Add("D6");
            moveSrc.Entities["D6"] = new EntityPostconditionSnapshot
            {
                Handle = "D6",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, 1],
                DimensionSubtype = "rotated",
                DefinitionPoints = [[10, 20, 0], [110, 20, 0]],
                DimensionLinePoint = [60, 40, 0],
                DimensionRotationDeg = 0.0,
                DimensionMeasurement = 100.0
            };
            Assert(AutoCadPostconditionVerifier.Verify(moveManifest, moveSrc, 4).Verified, "Case 9: Moved dimension must verify");
            moveSrc.Entities["D6"].DimensionMeasurement = 105.0;
            Assert(!AutoCadPostconditionVerifier.Verify(moveManifest, moveSrc, 4).Verified, "Case 9b: Moved dimension with drifted measurement must fail");

            // Case 10: Rotate +90 deg around (0,0,0)
            var rotManifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "rotate", Handles = ["D6"], BasePoint = [0, 0, 0], AngleDeg = 90.0 }],
                [], ["D6"], []);
            var rotSrc = new FakeReadbackSource();
            rotSrc.LiveHandles.Add("D6");
            rotSrc.Entities["D6"] = new EntityPostconditionSnapshot
            {
                Handle = "D6",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, 1],
                DimensionSubtype = "rotated",
                DefinitionPoints = [[0, 0, 0], [0, 100, 0]],
                DimensionLinePoint = [-20, 50, 0],
                DimensionRotationDeg = 90.0,
                DimensionMeasurement = 100.0
            };
            Assert(AutoCadPostconditionVerifier.Verify(rotManifest, rotSrc, 4).Verified, "Case 10: Rotated dimension must verify");
            rotSrc.Entities["D6"].DimensionRotationDeg = 0.0;
            Assert(!AutoCadPostconditionVerifier.Verify(rotManifest, rotSrc, 4).Verified, "Case 10b: Rotated dimension with unrotated angle must fail");

            // Case 11: Scale x2 around (0,0,0)
            var scaleManifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "scale", Handles = ["D6"], BasePoint = [0, 0, 0], Factor = 2.0 }],
                [], ["D6"], []);
            var scaleSrc = new FakeReadbackSource();
            scaleSrc.LiveHandles.Add("D6");
            scaleSrc.Entities["D6"] = new EntityPostconditionSnapshot
            {
                Handle = "D6",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, 1],
                DimensionSubtype = "rotated",
                DefinitionPoints = [[0, 0, 0], [200, 0, 0]],
                DimensionLinePoint = [100, 40, 0],
                DimensionRotationDeg = 0.0,
                DimensionMeasurement = 200.0
            };
            Assert(AutoCadPostconditionVerifier.Verify(scaleManifest, scaleSrc, 4).Verified, "Case 11: Scaled dimension must verify scaled measurement");
            scaleSrc.Entities["D6"].DimensionMeasurement = 100.0;
            Assert(!AutoCadPostconditionVerifier.Verify(scaleManifest, scaleSrc, 4).Verified, "Case 11b: Scaled dimension without scaled measurement must fail");

            // Case 12: Mirror across X axis (y=0) for aligned dimension
            var preAligned = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["D7"] = new EntityPostconditionSnapshot
                {
                    Handle = "D7",
                    EntityType = "DIMENSION",
                    Layer = "DIMS",
                    Visible = true,
                    Normal = [0, 0, 1],
                    DimensionSubtype = "linear_or_aligned",
                    DefinitionPoints = [[0, 10, 0], [100, 10, 0]],
                    DimensionLinePoint = [50, 30, 0],
                    DimensionMeasurement = 100.0
                }
            };
            var mirrorManifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                preAligned, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "mirror", Handles = ["D7"], AxisP1 = [0, 0, 0], AxisP2 = [100, 0, 0], EraseSource = false }],
                ["D8"], [], []);
            var mirrorSrc = new FakeReadbackSource();
            mirrorSrc.LiveHandles.Add("D8");
            mirrorSrc.Entities["D8"] = new EntityPostconditionSnapshot
            {
                Handle = "D8",
                EntityType = "DIMENSION",
                Layer = "DIMS",
                Visible = true,
                Normal = [0, 0, -1],
                DimensionSubtype = "linear_or_aligned",
                DefinitionPoints = [[0, -10, 0], [100, -10, 0]],
                DimensionLinePoint = [50, -30, 0],
                DimensionMeasurement = 100.0
            };
            Assert(AutoCadPostconditionVerifier.Verify(mirrorManifest, mirrorSrc, 4).Verified, "Case 12: Mirrored aligned dimension must verify");
        }

        // 13. Zero-length / degenerate create_dimension rejected
        {
            string? errCode = null;
            try
            {
                new AutoCadEditOpDto
                {
                    Op = "create_dimension",
                    Layer = "DIMS",
                    DimensionSubtype = "aligned",
                    Start = [10, 10, 0],
                    End = [10, 10, 0]
                }.Validate();
            }
            catch (ProtocolValidationException ex)
            {
                errCode = ex.ErrorCode;
            }
            Assert(errCode == "ERR_INVALID_DIMENSION_GEOMETRY", $"Case 13: Coincident create_dimension must fail with ERR_INVALID_DIMENSION_GEOMETRY, got '{errCode}'");
        }

        // 14. Unsupported dimension_subtype rejected + transforming existing unsupported dimension blocked
        {
            string? errCode = null;
            try
            {
                new AutoCadEditOpDto
                {
                    Op = "create_dimension",
                    Layer = "DIMS",
                    DimensionSubtype = "angular",
                    Start = [0, 0, 0],
                    End = [10, 0, 0]
                }.Validate();
            }
            catch (ProtocolValidationException ex)
            {
                errCode = ex.ErrorCode;
            }
            Assert(errCode == "ERR_UNSUPPORTED_DIMENSION_SUBTYPE", $"Case 14a: Unsupported subtype must fail with ERR_UNSUPPORTED_DIMENSION_SUBTYPE, got '{errCode}'");

            var preUnsupported = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["DU"] = new EntityPostconditionSnapshot
                {
                    Handle = "DU",
                    EntityType = "DIMENSION",
                    Layer = "DIMS",
                    DimensionSubtype = "unsupported"
                }
            };
            var m = AutoCadPostconditionVerifier.BuildExpectedManifest(
                preUnsupported, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "move", Handles = ["DU"], Delta = [10, 0, 0] }],
                [], ["DU"], []);
            var res = AutoCadPostconditionVerifier.Verify(m, new FakeReadbackSource(), 4);
            Assert(!res.Verified && m.MissingPostconditions.Contains("DU"),
                "Case 14b: Transforming unsupported existing dimension must record MissingPostconditions and fail");
        }

        return Task.CompletedTask;
    }

    private static Task TestH3Cf7BOffsetVerificationAsync()
    {
        // 1-3. LINE +d, -d, and wrong distance/side mismatch
        {
            var pre = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["L1"] = new EntityPostconditionSnapshot
                {
                    Handle = "L1",
                    EntityType = "LINE",
                    Layer = "WALL",
                    Normal = [0, 0, 1],
                    Start = [0, 0, 0],
                    End = [100, 0, 0]
                }
            };
            var mPos = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["L1"], OffsetDistance = 10.0 }],
                ["L1_POS"], [], []);
            var srcPos = new FakeReadbackSource();
            srcPos.LiveHandles.Add("L1_POS");
            srcPos.Entities["L1_POS"] = new EntityPostconditionSnapshot
            {
                Handle = "L1_POS",
                EntityType = "LINE",
                Layer = "WALL",
                Visible = true,
                Normal = [0, 0, 1],
                Start = [0, 10, 0],
                End = [100, 10, 0]
            };
            Assert(AutoCadPostconditionVerifier.Verify(mPos, srcPos, 4).Verified, "Case 1: LINE +10 offset must verify along left normal");

            // Wrong side
            srcPos.Entities["L1_POS"].Start = [0, -10, 0];
            srcPos.Entities["L1_POS"].End = [100, -10, 0];
            Assert(!AutoCadPostconditionVerifier.Verify(mPos, srcPos, 4).Verified, "Case 3: LINE wrong offset side must fail verification");

            // Negative offset
            var mNeg = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["L1"], OffsetDistance = -10.0 }],
                ["L1_NEG"], [], []);
            var srcNeg = new FakeReadbackSource();
            srcNeg.LiveHandles.Add("L1_NEG");
            srcNeg.Entities["L1_NEG"] = new EntityPostconditionSnapshot
            {
                Handle = "L1_NEG",
                EntityType = "LINE",
                Layer = "WALL",
                Visible = true,
                Normal = [0, 0, 1],
                Start = [0, -10, 0],
                End = [100, -10, 0]
            };
            Assert(AutoCadPostconditionVerifier.Verify(mNeg, srcNeg, 4).Verified, "Case 2: LINE -10 offset must verify along right normal");
        }

        // 4-6. CIRCLE outward, inward, non-positive radius rejection, wrong radius
        {
            var pre = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["C1"] = new EntityPostconditionSnapshot
                {
                    Handle = "C1",
                    EntityType = "CIRCLE",
                    Layer = "COL",
                    Normal = [0, 0, 1],
                    Center = [10, 20, 0],
                    Radius = 50.0
                }
            };
            var mOut = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["C1"], OffsetDistance = 15.0 }],
                ["C_OUT"], [], []);
            var srcOut = new FakeReadbackSource();
            srcOut.LiveHandles.Add("C_OUT");
            srcOut.Entities["C_OUT"] = new EntityPostconditionSnapshot
            {
                Handle = "C_OUT",
                EntityType = "CIRCLE",
                Layer = "COL",
                Visible = true,
                Normal = [0, 0, 1],
                Center = [10, 20, 0],
                Radius = 65.0
            };
            Assert(AutoCadPostconditionVerifier.Verify(mOut, srcOut, 4).Verified, "Case 4: CIRCLE +15 offset must verify R=65");

            srcOut.Entities["C_OUT"].Radius = 50.0;
            Assert(AutoCadPostconditionVerifier.Verify(mOut, srcOut, 4).Mismatches.Any(m => m.Field == "radius"),
                "Case 6: CIRCLE un-offset radius must fail verification");

            var mIn = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["C1"], OffsetDistance = -15.0 }],
                ["C_IN"], [], []);
            var srcIn = new FakeReadbackSource();
            srcIn.LiveHandles.Add("C_IN");
            srcIn.Entities["C_IN"] = new EntityPostconditionSnapshot
            {
                Handle = "C_IN",
                EntityType = "CIRCLE",
                Layer = "COL",
                Visible = true,
                Normal = [0, 0, 1],
                Center = [10, 20, 0],
                Radius = 35.0
            };
            Assert(AutoCadPostconditionVerifier.Verify(mIn, srcIn, 4).Verified, "Case 5a: CIRCLE -15 offset must verify R=35");

            var mBad = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["C1"], OffsetDistance = -50.0 }],
                ["C_BAD"], [], []);
            Assert(!AutoCadPostconditionVerifier.Verify(mBad, new FakeReadbackSource(), 4).Verified
                && mBad.MissingPostconditions.Any(s => s.StartsWith("C_BAD:", StringComparison.Ordinal)),
                "Case 5b: CIRCLE inward offset yielding R<=0 must fail closed");
        }

        // 7. ARC offset preserves angles and updates radius
        {
            var pre = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["A1"] = new EntityPostconditionSnapshot
                {
                    Handle = "A1",
                    EntityType = "ARC",
                    Layer = "ARC_L",
                    Normal = [0, 0, 1],
                    Center = [0, 0, 0],
                    Radius = 50.0,
                    StartAngleRad = 0.0,
                    EndAngleRad = Math.PI * 0.5
                }
            };
            var mArc = AutoCadPostconditionVerifier.BuildExpectedManifest(
                pre, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["A1"], OffsetDistance = 10.0 }],
                ["A_OUT"], [], []);
            var srcArc = new FakeReadbackSource();
            srcArc.LiveHandles.Add("A_OUT");
            srcArc.Entities["A_OUT"] = new EntityPostconditionSnapshot
            {
                Handle = "A_OUT",
                EntityType = "ARC",
                Layer = "ARC_L",
                Visible = true,
                Normal = [0, 0, 1],
                Center = [0, 0, 0],
                Radius = 60.0,
                StartAngleRad = 0.0,
                EndAngleRad = Math.PI * 0.5
            };
            Assert(AutoCadPostconditionVerifier.Verify(mArc, srcArc, 4).Verified, "Case 7a: ARC +10 offset must verify R=60 and angles");
            srcArc.Entities["A_OUT"].EndAngleRad = Math.PI;
            Assert(!AutoCadPostconditionVerifier.Verify(mArc, srcArc, 4).Verified, "Case 7b: ARC wrong end angle must fail");
        }

        // 8-10. Closed CCW & open LWPOLYLINE mitered offsets + collapsed inward rejection
        {
            var prePl = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["PL_CLOSED"] = new EntityPostconditionSnapshot
                {
                    Handle = "PL_CLOSED",
                    EntityType = "LWPOLYLINE",
                    Layer = "SLAB",
                    Normal = [0, 0, 1],
                    Elevation = 0.0,
                    IsClosed = true,
                    Vertices =
                    [
                        new() { X = 0, Y = 0 },
                        new() { X = 100, Y = 0 },
                        new() { X = 100, Y = 100 },
                        new() { X = 0, Y = 100 }
                    ]
                },
                ["PL_OPEN"] = new EntityPostconditionSnapshot
                {
                    Handle = "PL_OPEN",
                    EntityType = "LWPOLYLINE",
                    Layer = "WALL",
                    Normal = [0, 0, 1],
                    Elevation = 0.0,
                    IsClosed = false,
                    Vertices =
                    [
                        new() { X = 0, Y = 0 },
                        new() { X = 100, Y = 0 },
                        new() { X = 100, Y = 100 }
                    ]
                }
            };
            var mClosed = AutoCadPostconditionVerifier.BuildExpectedManifest(
                prePl, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["PL_CLOSED"], OffsetDistance = 10.0 }],
                ["PL_C_OUT"], [], []);
            var srcPl = new FakeReadbackSource();
            srcPl.LiveHandles.Add("PL_C_OUT");
            srcPl.Entities["PL_C_OUT"] = new EntityPostconditionSnapshot
            {
                Handle = "PL_C_OUT",
                EntityType = "LWPOLYLINE",
                Layer = "SLAB",
                Visible = true,
                Normal = [0, 0, 1],
                Elevation = 0.0,
                IsClosed = true,
                Vertices =
                [
                    new() { X = -10, Y = -10 },
                    new() { X = 110, Y = -10 },
                    new() { X = 110, Y = 110 },
                    new() { X = -10, Y = 110 }
                ]
            };
            Assert(AutoCadPostconditionVerifier.Verify(mClosed, srcPl, 4).Verified, "Case 8a: Closed CCW LWPOLYLINE +10 outward miter must verify");

            srcPl.Entities["PL_C_OUT"].Vertices![1].X = 115.0;
            Assert(!AutoCadPostconditionVerifier.Verify(mClosed, srcPl, 4).Verified, "Case 8b: LWPOLYLINE wrong vertex coordinate must fail");

            var mOpen = AutoCadPostconditionVerifier.BuildExpectedManifest(
                prePl, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["PL_OPEN"], OffsetDistance = 10.0 }],
                ["PL_O_OUT"], [], []);
            var srcOpen = new FakeReadbackSource();
            srcOpen.LiveHandles.Add("PL_O_OUT");
            srcOpen.Entities["PL_O_OUT"] = new EntityPostconditionSnapshot
            {
                Handle = "PL_O_OUT",
                EntityType = "LWPOLYLINE",
                Layer = "WALL",
                Visible = true,
                Normal = [0, 0, 1],
                Elevation = 0.0,
                IsClosed = false,
                Vertices =
                [
                    new() { X = 0, Y = -10 },
                    new() { X = 110, Y = -10 },
                    new() { X = 110, Y = 100 }
                ]
            };
            Assert(AutoCadPostconditionVerifier.Verify(mOpen, srcOpen, 4).Verified, "Case 9: Open LWPOLYLINE +10 mitered offset must verify");

            var mCollapse = AutoCadPostconditionVerifier.BuildExpectedManifest(
                prePl, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["PL_CLOSED"], OffsetDistance = -60.0 }],
                ["PL_COLLAPSE"], [], []);
            Assert(!AutoCadPostconditionVerifier.Verify(mCollapse, new FakeReadbackSource(), 4).Verified
                && mCollapse.MissingPostconditions.Any(s => s.StartsWith("PL_COLLAPSE:", StringComparison.Ordinal)),
                "Case 10: Collapsed inward LWPOLYLINE offset must fail closed");
        }

        // 11-12. Bulged LWPOLYLINE and unsupported entity fail closed
        {
            var preBad = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
            {
                ["PL_BULGE"] = new EntityPostconditionSnapshot
                {
                    Handle = "PL_BULGE",
                    EntityType = "LWPOLYLINE",
                    Layer = "0",
                    IsClosed = false,
                    Vertices = [new() { X = 0, Y = 0, Bulge = 0.5 }, new() { X = 10, Y = 0 }]
                },
                ["TXT1"] = new EntityPostconditionSnapshot
                {
                    Handle = "TXT1",
                    EntityType = "TEXT",
                    Layer = "0",
                    TextPosition = [0, 0, 0],
                    TextValue = "HELLO",
                    TextHeight = 2.5
                }
            };
            var mBulge = AutoCadPostconditionVerifier.BuildExpectedManifest(
                preBad, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["PL_BULGE"], OffsetDistance = 5.0 }],
                ["B1"], [], []);
            Assert(!AutoCadPostconditionVerifier.Verify(mBulge, new FakeReadbackSource(), 4).Verified
                && mBulge.MissingPostconditions.Any(s => s.StartsWith("B1:", StringComparison.Ordinal)),
                "Case 11: Bulged LWPOLYLINE offset must fail closed");

            var mUnsupp = AutoCadPostconditionVerifier.BuildExpectedManifest(
                preBad, new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "offset", Handles = ["TXT1"], OffsetDistance = 5.0 }],
                ["U1"], [], []);
            Assert(!AutoCadPostconditionVerifier.Verify(mUnsupp, new FakeReadbackSource(), 4).Verified
                && mUnsupp.MissingPostconditions.Any(s => s.StartsWith("U1:", StringComparison.Ordinal)),
                "Case 12: Unsupported entity type offset must fail closed");
        }

        return Task.CompletedTask;
    }

    private static Task TestH3Cf7CStrictMissingFieldReadbackAsync()
    {
        static void AssertMissingFails(
            AutoCadEditOpDto op,
            EntityPostconditionSnapshot validReadback,
            Action<EntityPostconditionSnapshot> nullOutField,
            string expectedFieldName)
        {
            var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                [op], [validReadback.Handle], [], []);

            var okSrc = new FakeReadbackSource();
            okSrc.LiveHandles.Add(validReadback.Handle);
            okSrc.Entities[validReadback.Handle] = validReadback.Clone();
            var okRes = AutoCadPostconditionVerifier.Verify(manifest, okSrc, 4);
            Assert(okRes.Verified && okRes.CompletenessVerified && okRes.MissingFieldCount == 0 && okRes.RequiredPostconditions > 0,
                $"Complete {validReadback.EntityType} readback baseline before nulling '{expectedFieldName}' must verify: {string.Join("; ", okRes.Mismatches.Select(m => m.Message))}");

            var badSnap = validReadback.Clone();
            nullOutField(badSnap);
            var badSrc = new FakeReadbackSource();
            badSrc.LiveHandles.Add(validReadback.Handle);
            badSrc.Entities[validReadback.Handle] = badSnap;
            var badRes = AutoCadPostconditionVerifier.Verify(manifest, badSrc, 4);
            Assert(!badRes.Verified
                && !badRes.CompletenessVerified
                && badRes.MissingFieldCount > 0
                && badRes.Mismatches.Any(m => m.Field == expectedFieldName && m.Kind == "incomplete_readback"),
                $"Null/missing '{expectedFieldName}' on {validReadback.EntityType} readback must fail closed");
        }

        // LINE missing Visible, Normal, Start, End
        var lineOp = new AutoCadEditOpDto { Op = "create_line", Layer = "0", Start = [0, 0, 0], End = [10, 0, 0] };
        var lineSnap = new EntityPostconditionSnapshot
        {
            Handle = "C_L", EntityType = "LINE", Layer = "0", Visible = true, Normal = [0, 0, 1], Start = [0, 0, 0], End = [10, 0, 0]
        };
        AssertMissingFails(lineOp, lineSnap, s => s.Visible = null, "visible");
        AssertMissingFails(lineOp, lineSnap, s => s.Normal = null, "normal");
        AssertMissingFails(lineOp, lineSnap, s => s.Start = null, "start");
        AssertMissingFails(lineOp, lineSnap, s => s.End = null, "end");

        // CIRCLE missing Center, Radius
        var circOp = new AutoCadEditOpDto { Op = "create_circle", Layer = "0", Center = [5, 5, 0], Radius = 3.0 };
        var circSnap = new EntityPostconditionSnapshot
        {
            Handle = "C_C", EntityType = "CIRCLE", Layer = "0", Visible = true, Normal = [0, 0, 1], Center = [5, 5, 0], Radius = 3.0
        };
        AssertMissingFails(circOp, circSnap, s => s.Center = null, "center");
        AssertMissingFails(circOp, circSnap, s => s.Radius = null, "radius");

        // ARC missing StartAngleRad, EndAngleRad
        var arcOp = new AutoCadEditOpDto { Op = "create_arc", Layer = "0", Center = [0, 0, 0], Radius = 5.0, StartAngleRad = 0.0, EndAngleRad = 1.5 };
        var arcSnap = new EntityPostconditionSnapshot
        {
            Handle = "C_A", EntityType = "ARC", Layer = "0", Visible = true, Normal = [0, 0, 1], Center = [0, 0, 0], Radius = 5.0, StartAngleRad = 0.0, EndAngleRad = 1.5
        };
        AssertMissingFails(arcOp, arcSnap, s => s.StartAngleRad = null, "start_angle_rad");
        AssertMissingFails(arcOp, arcSnap, s => s.EndAngleRad = null, "end_angle_rad");

        // LWPOLYLINE missing Vertices, IsClosed, Elevation
        var plOp = new AutoCadEditOpDto
        {
            Op = "create_lwpolyline", Layer = "0", IsClosed = true,
            Vertices = [new() { X = 0, Y = 0 }, new() { X = 10, Y = 0 }, new() { X = 10, Y = 10 }]
        };
        var plSnap = new EntityPostconditionSnapshot
        {
            Handle = "C_PL", EntityType = "LWPOLYLINE", Layer = "0", Visible = true, Normal = [0, 0, 1], Elevation = 0.0, IsClosed = true,
            Vertices = [new() { X = 0, Y = 0 }, new() { X = 10, Y = 0 }, new() { X = 10, Y = 10 }]
        };
        AssertMissingFails(plOp, plSnap, s => s.Vertices = null, "vertices");
        AssertMissingFails(plOp, plSnap, s => s.IsClosed = null, "is_closed");
        AssertMissingFails(plOp, plSnap, s => s.Elevation = null, "elevation");

        // INSERT missing BlockName, InsertionPoint, Scale, RotationDeg, Attributes
        var insOp = new AutoCadEditOpDto
        {
            Op = "insert_block", Layer = "0", BlockName = "B1", InsertionPoint = [1, 2, 0], Scale = [1, 1, 1], RotationDeg = 0.0,
            Attributes = new Dictionary<string, string> { ["TAG"] = "V1" }
        };
        var insSnap = new EntityPostconditionSnapshot
        {
            Handle = "C_I", EntityType = "INSERT", Layer = "0", Visible = true, Normal = [0, 0, 1],
            BlockName = "B1", InsertionPoint = [1, 2, 0], Scale = [1, 1, 1], RotationDeg = 0.0,
            Attributes = new Dictionary<string, string> { ["TAG"] = "V1" }
        };
        AssertMissingFails(insOp, insSnap, s => s.BlockName = null, "block_name");
        AssertMissingFails(insOp, insSnap, s => s.InsertionPoint = null, "insertion_point");
        AssertMissingFails(insOp, insSnap, s => s.Scale = null, "scale");
        AssertMissingFails(insOp, insSnap, s => s.RotationDeg = null, "rotation_deg");
        AssertMissingFails(insOp, insSnap, s => s.Attributes = null, "attributes");

        // TEXT missing TextPosition, TextValue, TextHeight, RotationDeg
        var txtOp = new AutoCadEditOpDto { Op = "create_text", Layer = "0", Center = [0, 0, 0], TextValue = "HI", TextHeight = 2.5, RotationDeg = 0.0 };
        var txtSnap = new EntityPostconditionSnapshot
        {
            Handle = "C_T", EntityType = "TEXT", Layer = "0", Visible = true, Normal = [0, 0, 1],
            TextPosition = [0, 0, 0], TextValue = "HI", TextHeight = 2.5, RotationDeg = 0.0
        };
        AssertMissingFails(txtOp, txtSnap, s => s.TextPosition = null, "text_position");
        AssertMissingFails(txtOp, txtSnap, s => s.TextValue = null, "text_value");
        AssertMissingFails(txtOp, txtSnap, s => s.TextHeight = null, "text_height");
        AssertMissingFails(txtOp, txtSnap, s => s.RotationDeg = null, "rotation_deg");

        // DIMENSION missing Subtype, DefinitionPoints, DimensionLinePoint, DimensionRotationDeg, DimensionMeasurement
        var dimOp = new AutoCadEditOpDto
        {
            Op = "create_dimension", Layer = "0", DimensionSubtype = "rotated", Start = [0, 0, 0], End = [50, 0, 0], Center = [25, 10, 0], RotationDeg = 0.0
        };
        var dimSnap = new EntityPostconditionSnapshot
        {
            Handle = "C_D", EntityType = "DIMENSION", Layer = "0", Visible = true, Normal = [0, 0, 1],
            DimensionSubtype = "rotated", DefinitionPoints = [[0, 0, 0], [50, 0, 0]], DimensionLinePoint = [50, 10, 0],
            DimensionRotationDeg = 0.0, DimensionMeasurement = 50.0
        };
        AssertMissingFails(dimOp, dimSnap, s => s.DimensionSubtype = null, "dimension_subtype");
        AssertMissingFails(dimOp, dimSnap, s => s.DefinitionPoints = null, "definition_points");
        AssertMissingFails(dimOp, dimSnap, s => s.DimensionLinePoint = null, "dimension_line_point");
        AssertMissingFails(dimOp, dimSnap, s => s.DimensionRotationDeg = null, "dimension_rotation_deg");
        AssertMissingFails(dimOp, dimSnap, s => s.DimensionMeasurement = null, "dimension_measurement");

        // LAYER missing linetype fails completeness
        {
            var mLayer = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                [new AutoCadEditOpDto { Op = "create_layer", Name = "L_REQ", Linetype = "Continuous" }],
                [], ["LAYER:L_REQ"], []);
            var badLayerSrc = new FakeReadbackSource();
            badLayerSrc.Layers["L_REQ"] = new LayerPostconditionSnapshot { Name = "L_REQ", Linetype = "" };
            var lRes = AutoCadPostconditionVerifier.Verify(mLayer, badLayerSrc, 4);
            Assert(!lRes.Verified && !lRes.CompletenessVerified && lRes.MissingFieldCount > 0,
                "Layer readback with missing linetype must fail completeness check");
        }

        // Completeness metrics report VerifiedEntityTypes accurately
        {
            var mMulti = AutoCadPostconditionVerifier.BuildExpectedManifest(
                new Dictionary<string, EntityPostconditionSnapshot>(),
                new Dictionary<string, LayerPostconditionSnapshot>(),
                [lineOp, circOp], ["ML", "MC"], [], []);
            var srcMulti = new FakeReadbackSource();
            srcMulti.LiveHandles.Add("ML");
            srcMulti.Entities["ML"] = lineSnap.Clone();
            srcMulti.Entities["ML"].Handle = "ML";
            srcMulti.LiveHandles.Add("MC");
            srcMulti.Entities["MC"] = circSnap.Clone();
            srcMulti.Entities["MC"].Handle = "MC";
            var multiRes = AutoCadPostconditionVerifier.Verify(mMulti, srcMulti, 4);
            Assert(multiRes.Verified
                && multiRes.CompletenessVerified
                && multiRes.MissingFieldCount == 0
                && multiRes.RequiredPostconditions >= 12
                && multiRes.VerifiedEntityTypes.Contains("LINE")
                && multiRes.VerifiedEntityTypes.Contains("CIRCLE"),
                "Complete multi-entity readback must report accurate completeness metrics and VerifiedEntityTypes");
        }

        return Task.CompletedTask;
    }

    private static Task TestH3Cf7EAuditFreshnessAndStaleProtectionAsync()
    {
        DateTime start = new(2026, 11, 16, 12, 0, 0, DateTimeKind.Utc);
        DateTime end = start.AddSeconds(2);
        byte[] cleanBytes = Encoding.UTF8.GetBytes("Audited 42 objects\nTotal errors found 0 fixed 0\n");
        string cleanSha = ArtifactTransportHelper.ComputeBytesSha256Hex(cleanBytes);
        AuditArtifactBaseline noBaseline = new() { ExistedBefore = false };

        // 1. Fresh .adt within execution window succeeds with full provenance
        var fresh = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-01", start, end, fixErrors: false, noBaseline,
            candidateExists: true, cleanBytes, start.AddSeconds(1));
        Assert(fresh.AuditStatus == "measured"
            && fresh.ErrorsFound == 0
            && fresh.ErrorsFixed == 0
            && fresh.AuditFreshnessStatus == "verified_fresh"
            && fresh.AuditExecutionId == "aud-01"
            && string.Equals(fresh.AuditEvidenceSha256, cleanSha, StringComparison.OrdinalIgnoreCase)
            && !string.IsNullOrWhiteSpace(fresh.AuditStartedAtUtc)
            && !string.IsNullOrWhiteSpace(fresh.AuditCompletedAtUtc)
            && !string.IsNullOrWhiteSpace(fresh.AuditEvidenceWriteTimeUtc),
            "Case 1: Fresh .adt within execution window must verify and record full provenance");

        // 2. Identical pre-existing unmoved .adt (same hash and writeTime <= baseline) rejected
        var staleBaseline = new AuditArtifactBaseline
        {
            ExistedBefore = true,
            PreExistingMovedAside = false,
            SizeBefore = cleanBytes.Length,
            LastWriteUtcBefore = start.AddSeconds(1),
            Sha256Before = cleanSha
        };
        var stalePreExisting = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-02", start, end, fixErrors: false, staleBaseline,
            candidateExists: true, cleanBytes, start.AddSeconds(1));
        Assert(stalePreExisting.AuditStatus == "unavailable"
            && stalePreExisting.ErrorsFound is null
            && stalePreExisting.ErrorsFixed is null
            && stalePreExisting.AuditFreshnessStatus == "stale_preexisting_artifact",
            "Case 2: Unmoved identical pre-existing .adt must be rejected as stale");

        // 3. Old timestamp before execution window rejected
        var tooOld = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-03", start, end, fixErrors: false, noBaseline,
            candidateExists: true, cleanBytes, start.AddSeconds(-30));
        Assert(tooOld.AuditStatus == "unavailable"
            && tooOld.ErrorsFound is null
            && tooOld.AuditFreshnessStatus == "timestamp_outside_execution_window",
            "Case 3: Stale .adt timestamped before execution window must be rejected");

        // 4. Future timestamp past execution window rejected
        var tooNew = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-04", start, end, fixErrors: false, noBaseline,
            candidateExists: true, cleanBytes, end.AddSeconds(60));
        Assert(tooNew.AuditStatus == "unavailable"
            && tooNew.ErrorsFound is null
            && tooNew.AuditFreshnessStatus == "timestamp_outside_execution_window",
            "Case 4: Future .adt timestamped beyond execution window must be rejected");

        // 5. Missing .adt rejected fail closed
        var missing = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-05", start, end, fixErrors: false, noBaseline,
            candidateExists: false, null, null);
        Assert(missing.AuditStatus == "unavailable"
            && missing.ErrorsFound is null
            && missing.AuditFreshnessStatus == "missing_adt_artifact",
            "Case 5: Missing .adt must return unavailable with null counts");

        // 6. Empty 0-byte .adt rejected
        var empty = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-06", start, end, fixErrors: false, noBaseline,
            candidateExists: true, [], start.AddSeconds(1));
        Assert(empty.AuditStatus == "unavailable"
            && empty.ErrorsFound is null
            && empty.AuditFreshnessStatus == "missing_adt_artifact",
            "Case 6: Empty 0-byte .adt must return unavailable with null counts");

        // 7. Unparseable .adt content rejected
        var corrupt = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-07", start, end, fixErrors: false, noBaseline,
            candidateExists: true, Encoding.UTF8.GetBytes("GARBAGE AUDIT CONTENT"), start.AddSeconds(1));
        Assert(corrupt.AuditStatus == "unavailable"
            && corrupt.ErrorsFound is null
            && corrupt.ErrorsFixed is null
            && corrupt.AuditFreshnessStatus == "unparseable_audit_summary",
            "Case 7: Unparseable .adt must fail closed with unparseable_audit_summary");

        // 8. Ambiguous multiple candidate artifacts rejected
        var ambiguous = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-08", start, end, fixErrors: false, noBaseline,
            candidateExists: true, cleanBytes, start.AddSeconds(1), candidateArtifactCount: 2);
        Assert(ambiguous.AuditStatus == "unavailable"
            && ambiguous.ErrorsFound is null
            && ambiguous.AuditFreshnessStatus == "ambiguous_multiple_artifacts",
            "Case 8: Multiple matching audit artifacts must be rejected as ambiguous");

        // 9. Consecutive repeated clean audit where prior .adt was moved aside succeeds
        var movedAsideBaseline = new AuditArtifactBaseline
        {
            ExistedBefore = true,
            PreExistingMovedAside = true,
            SizeBefore = cleanBytes.Length,
            LastWriteUtcBefore = start.AddSeconds(-10),
            Sha256Before = cleanSha
        };
        var repeatedClean = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-09", start, end, fixErrors: false, movedAsideBaseline,
            candidateExists: true, cleanBytes, start.AddSeconds(1));
        Assert(repeatedClean.AuditStatus == "measured"
            && repeatedClean.AuditFreshnessStatus == "verified_fresh"
            && repeatedClean.ErrorsFound == 0,
            "Case 9: Repeated clean audit after backing up pre-existing .adt must verify fresh");

        // 10. Real filesystem backup -> fresh write -> restore preserves pre-existing .adt
        {
            string tmpDir = Path.Combine(Path.GetTempPath(), $"cemp_cf7e_{Guid.NewGuid():N}");
            Directory.CreateDirectory(tmpDir);
            try
            {
                string adtPath = Path.Combine(tmpDir, "test_drawing.adt");
                string bakPath = $"{adtPath}.cemp-preaudit.bak";
                byte[] preExistingBytes = Encoding.UTF8.GetBytes("STALE_SENTINEL\nTotal errors found 99 fixed 0\n");
                File.WriteAllBytes(adtPath, preExistingBytes);
                DateTime oldTime = new(2024, 1, 1, 0, 0, 0, DateTimeKind.Utc);
                File.SetLastWriteTimeUtc(adtPath, oldTime);

                DateTime winStart = DateTime.UtcNow;
                string preSha = ArtifactTransportHelper.ComputeBytesSha256Hex(File.ReadAllBytes(adtPath));
                File.Move(adtPath, bakPath, overwrite: true);

                File.WriteAllBytes(adtPath, cleanBytes);
                DateTime winEnd = DateTime.UtcNow;
                var res10 = AuditResultHelper.EvaluateCandidateArtifact(
                    "aud-10", winStart, winEnd, fixErrors: false,
                    new AuditArtifactBaseline
                    {
                        ExistedBefore = true,
                        PreExistingMovedAside = true,
                        LastWriteUtcBefore = oldTime,
                        Sha256Before = preSha
                    },
                    File.Exists(adtPath), File.ReadAllBytes(adtPath), File.GetLastWriteTimeUtc(adtPath));
                File.Move(bakPath, adtPath, overwrite: true);

                Assert(res10.AuditStatus == "measured" && res10.ErrorsFound == 0 && res10.AuditFreshnessStatus == "verified_fresh",
                    "Case 10a: Fresh audit must measure new file, not stale 99 sentinel");
                Assert(File.ReadAllBytes(adtPath).SequenceEqual(preExistingBytes) && !File.Exists(bakPath),
                    "Case 10b: Pre-existing .adt must be restored cleanly after audit finishes");
            }
            finally
            {
                if (Directory.Exists(tmpDir)) Directory.Delete(tmpDir, recursive: true);
            }
        }

        // 11. Non-zero measured counts with fixErrors=true
        byte[] nonZeroBytes = Encoding.UTF8.GetBytes("Total errors found 3 fixed 2\n");
        var resNonZero = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-11", start, end, fixErrors: true, noBaseline,
            candidateExists: true, nonZeroBytes, start.AddSeconds(1));
        Assert(resNonZero.AuditStatus == "measured"
            && resNonZero.ErrorsFound == 3
            && resNonZero.ErrorsFixed == 2
            && resNonZero.AuditFreshnessStatus == "verified_fresh",
            "Case 11: Non-zero fixed counts with fix_errors=true must verify cleanly");

        // 12. Contradictory fixed > 0 when fix_errors=false inside valid window fails closed
        var resContradictory = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-12", start, end, fixErrors: false, noBaseline,
            candidateExists: true, nonZeroBytes, start.AddSeconds(1));
        Assert(resContradictory.AuditStatus == "unavailable"
            && resContradictory.ErrorsFound is null
            && resContradictory.AuditFreshnessStatus == "unparseable_audit_summary",
            "Case 12: Contradictory fixed > 0 with fix_errors=false must fail closed");

        // 13. Bounded clock skew (-1s before start / +3s after end) tolerated when fresh
        var resSkew = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-13", start, end, fixErrors: false, noBaseline,
            candidateExists: true, cleanBytes, start.AddSeconds(-1));
        Assert(resSkew.AuditStatus == "measured" && resSkew.AuditFreshnessStatus == "verified_fresh",
            "Case 13: Small filesystem clock skew within tolerance must be accepted");

        // 14. Command log fallback verifies freshness cleanly
        var resLog = AuditResultHelper.EvaluateCandidateArtifact(
            "aud-14", start, end, fixErrors: false, noBaseline,
            candidateExists: true, cleanBytes, start.AddSeconds(1), 1, "autocad_command_log");
        Assert(resLog.AuditStatus == "measured"
            && resLog.EvidenceSource == "autocad_command_log"
            && resLog.AuditFreshnessStatus == "verified_fresh"
            && resLog.AuditEvidenceSha256 == cleanSha,
            "Case 14: Command log path must enforce freshness and record SHA-256");

        // 15. Full JSON round-trip of all provenance/freshness fields & null omission when unavailable
        {
            var resp = fresh.ToResponse("acad-1", "doc-1");
            string json = JsonSerializer.Serialize(resp, JsonFraming.DefaultOptions);
            var rt = JsonSerializer.Deserialize<AutoCadDocumentApplyResponse>(json, JsonFraming.DefaultOptions)!;
            Assert(rt.AuditExecutionId == "aud-01"
                && rt.AuditFreshnessStatus == "verified_fresh"
                && string.Equals(rt.AuditEvidenceSha256, cleanSha, StringComparison.OrdinalIgnoreCase)
                && rt.AuditStartedAtUtc == fresh.AuditStartedAtUtc
                && rt.AuditCompletedAtUtc == fresh.AuditCompletedAtUtc
                && rt.AuditEvidenceWriteTimeUtc == fresh.AuditEvidenceWriteTimeUtc,
                "Case 15a: Audit provenance/freshness fields must round-trip cleanly via JSON");

            string staleJson = JsonSerializer.Serialize(stalePreExisting.ToResponse("acad-1", "doc-1"), JsonFraming.DefaultOptions);
            Assert(staleJson.Contains("\"audit_freshness_status\":\"stale_preexisting_artifact\"")
                && !staleJson.Contains("\"audit_errors_found\"")
                && !staleJson.Contains("\"audit_errors_fixed\""),
                "Case 15b: Stale rejection JSON must keep counts omitted and record freshness status");
        }

        return Task.CompletedTask;
    }
}
