using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Cemp.Sap2000.Contracts;
using Cemp.Sap2000.Core;

namespace Cemp.Sap2000.Tests;

public static class Program
{
    public static int Main()
    {
        TestLiveComProbeReportsBlockedOrAvailableDeterministically();
        TestAllSixteenEUnitsPresetsRoundTripAndRejectInvalid();
        TestStaDispatcherSingleThreadAffinityAndShutdown();
        TestCompatibilityPolicyEvaluatesBaselineAndFailures();
        TestOwnershipGuardNeverExitsUserOwnedSessions();
        TestAsyncIpcHandlesHealthAndStatusQuery();
        TestMockHostIpcHandshakeHealthInspectAnalysisAndResults();
        TestStrictJsonRejectsUnknownFields();
        TestArtifactTransportRoundtripAndTamperRejection();
        TestMockModelInspectIncludesSnapshot();
        TestProgramLevelNonlinearGating();
        TestMockRsModelApplyRoundtrip();
        TestBuilderFailClosedSpecValidation();
        Console.WriteLine("Cemp.Sap2000.Tests: all 13 tests passed.");
        return 0;
    }

    private static void TestLiveComProbeReportsBlockedOrAvailableDeterministically()
    {
        using var session = new StaComSap2000Session();
        var health = session.ProbeHealth(new Sap2000HealthRequest());
        Assert(!health.IsMockData, "Live probe must never claim mock data.");
        if (!health.Sap2000Installed)
        {
            Assert(health.Status == "BLOCKED", $"Expected BLOCKED, got {health.Status}");
            Assert(health.Detail.Contains("SAP2000 not installed", StringComparison.Ordinal), "Detail must state SAP2000 not installed.");
            var threw = false;
            try
            {
                session.InspectModel(new Sap2000ModelInspectRequest { ModelFile = "model.sdb" });
            }
            catch (Sap2000BlockedException ex)
            {
                threw = ex.ErrorCode == "SAP2000_NOT_INSTALLED";
            }
            Assert(threw, "Live InspectModel must fail closed with SAP2000_NOT_INSTALLED.");
        }
        else
        {
            Assert(health.Status == "available", $"Expected available when installed, got {health.Status}");
            Assert(health.OapiVersion is >= 2.006, $"Expected OapiVersion >= 2.006, got {health.OapiVersion}");
            var threwMissing = false;
            try
            {
                session.RunAnalysis(new Sap2000AnalysisRequest { ModelFile = "missing_model.sdb", DryRun = true });
            }
            catch (Sap2000BlockedException ex)
            {
                threwMissing = ex.ErrorCode == "SAP2000_MODEL_FILE_NOT_FOUND";
            }
            Assert(threwMissing, "Live RunAnalysis on missing file must fail closed with SAP2000_MODEL_FILE_NOT_FOUND.");

            var threw = false;
            try
            {
                session.ExtractResults(new Sap2000ResultsExtractRequest { ModelFile = "model.sdb", UnitPreset = "kn_meter_c" });
            }
            catch (Sap2000BlockedException ex)
            {
                threw = ex.ErrorCode == "SAP2000_MODEL_FILE_NOT_FOUND";
            }
            Assert(threw, "Live ExtractResults must fail closed with SAP2000_MODEL_FILE_NOT_FOUND when model is missing.");
        }
    }

    private static void TestStaDispatcherSingleThreadAffinityAndShutdown()
    {
        using var dispatcher = new StaDispatcher("TestSta");
        var capturedThreadId = dispatcher.Invoke(() =>
        {
            dispatcher.AssertOnStaThread();
            if (OperatingSystem.IsWindows())
            {
                Assert(Thread.CurrentThread.GetApartmentState() == ApartmentState.STA, "Dispatcher thread must be STA on Windows.");
            }
            return Environment.CurrentManagedThreadId;
        });
        Assert(capturedThreadId == dispatcher.StaThreadId, "Invoke must execute on dedicated STA thread.");
        Assert(capturedThreadId != Environment.CurrentManagedThreadId, "STA thread must be distinct from caller thread.");
    }

    private static void TestCompatibilityPolicyEvaluatesBaselineAndFailures()
    {
        var verified = Sap2000CompatibilityPolicy.Evaluate(
            isWindows: true,
            System.Runtime.InteropServices.Architecture.X64,
            sap2000Installed: true,
            productVersion: "26.2.0.3006",
            oapiVersion: 2.006);
        Assert(verified.Status == Sap2000CompatibilityStatus.VERIFIED, $"Expected VERIFIED, got {verified.Status}");
        Assert(verified.IsRemoteApiDisabledInV26, "Remote API must be flagged disabled in v26+.");

        var unsupportedOs = Sap2000CompatibilityPolicy.Evaluate(
            isWindows: false,
            System.Runtime.InteropServices.Architecture.X64,
            sap2000Installed: false,
            productVersion: null,
            oapiVersion: null);
        Assert(unsupportedOs.Status == Sap2000CompatibilityStatus.UNSUPPORTED, "Non-Windows must be UNSUPPORTED.");

        var oldOapi = Sap2000CompatibilityPolicy.Evaluate(
            isWindows: true,
            System.Runtime.InteropServices.Architecture.X64,
            sap2000Installed: true,
            productVersion: "26.2.0.3006",
            oapiVersion: 1.9);
        Assert(oldOapi.Status == Sap2000CompatibilityStatus.UNSUPPORTED, "Old OAPI < 2.006 must be UNSUPPORTED.");
    }

    private static void TestOwnershipGuardNeverExitsUserOwnedSessions()
    {
        Assert(!Sap2000OwnershipGuard.ShouldCallApplicationExit(Sap2000SessionOwnership.None), "None must not call ApplicationExit.");
        Assert(!Sap2000OwnershipGuard.ShouldCallApplicationExit(Sap2000SessionOwnership.AttachedUserOwned), "AttachedUserOwned must NEVER call ApplicationExit.");
        Assert(Sap2000OwnershipGuard.ShouldCallApplicationExit(Sap2000SessionOwnership.CempLaunchedOwned), "CempLaunchedOwned must call ApplicationExit.");
    }

    private static void TestAsyncIpcHandlesHealthAndStatusQuery()
    {
        var engine = new Sap2000WorkerEngine(new MockSap2000Session());
        var frames = new[]
        {
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-1","message":{"kind":"host_handshake","body":{"expected_worker_id":"cemp-sap2000-worker","host_protocol_range":{"protocol_id":"cemp.worker.ipc","major":1,"min_minor":0,"max_minor":1},"supported_features":["cemp.artifact_transport.v1"],"max_frame_bytes":1048576}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-2","message":{"kind":"health_query","body":{}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-3","operation_id":"op-unknown-1","message":{"kind":"operation_status_query","body":{"capability_id":"cemp.sap2000.analysis.run.v1"}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-4","message":{"kind":"shutdown_request","body":{"reason":"test","grace_period_ms":500}}}""",
        };

        using var reader = new StringReader(string.Join('\n', frames) + "\n");
        using var writer = new StringWriter();
        var exitCode = engine.RunLoop(reader, writer);
        Assert(exitCode == 0, $"Expected exitCode 0, got {exitCode}");

        var lines = writer.ToString().Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        Assert(lines.Length == 4, $"Expected 4 response frames, got {lines.Length}");
        var statusMsg = JsonNode.Parse(lines[2])!.AsObject()["message"]!.AsObject();
        Assert(statusMsg["kind"]!.GetValue<string>() == "operation_status_response", "Expected operation_status_response.");
        Assert(statusMsg["body"]!["state"]!.GetValue<string>() == "uncertain", "Unknown operation_id must report uncertain.");
    }

    private static void TestAllSixteenEUnitsPresetsRoundTripAndRejectInvalid()
    {
        for (var code = 1; code <= 16; code++)
        {
            var preset = Sap2000UnitPresetMapper.FromEUnitsCode(code);
            var roundTrip = Sap2000UnitPresetMapper.ToEUnitsCode(preset);
            Assert(roundTrip == code, $"eUnits roundtrip failed for code {code}: preset={preset}, got={roundTrip}");
        }

        foreach (var badCode in new[] { 0, 17, -1 })
        {
            var threw = false;
            try
            {
                Sap2000UnitPresetMapper.FromEUnitsCode(badCode);
            }
            catch (InvalidOperationException)
            {
                threw = true;
            }
            Assert(threw, $"FromEUnitsCode must reject invalid code {badCode}.");
        }

        var unknownThrew = false;
        try
        {
            Sap2000UnitPresetMapper.ToEUnitsCode("unknown_unit");
        }
        catch (InvalidOperationException)
        {
            unknownThrew = true;
        }
        Assert(unknownThrew, "ToEUnitsCode must reject unknown unit preset.");
    }

    private static void TestMockHostIpcHandshakeHealthInspectAnalysisAndResults()
    {
        var engine = new Sap2000WorkerEngine(new MockSap2000Session());
        var frames = new[]
        {
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-1","message":{"kind":"host_handshake","body":{"expected_worker_id":"cemp-sap2000-worker","host_protocol_range":{"protocol_id":"cemp.worker.ipc","major":1,"min_minor":0,"max_minor":1},"supported_features":["cemp.artifact_transport.v1"],"max_frame_bytes":1048576}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-1","message":{"kind":"host_handshake_response","body":{"worker_id":"cemp-sap2000-worker","negotiated_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"effective_capabilities":["cemp.sap2000.health.v1"],"max_frame_bytes":1048576}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-2","operation_id":"op-1","message":{"kind":"operation_request","body":{"capability_id":"cemp.sap2000.health.v1","operation_context":{},"permission_context":{"granted_scope":"ReadOnly","approved":false},"deadline":{"timeout_ms":5000,"cancellation_grace_ms":500},"payload":{}}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-3","operation_id":"op-2","message":{"kind":"operation_request","body":{"capability_id":"cemp.sap2000.model.inspect.v1","operation_context":{},"permission_context":{"granted_scope":"ReadOnly","approved":false},"deadline":{"timeout_ms":5000,"cancellation_grace_ms":500},"payload":{"model_file":"tower.sdb","unit_preset":"kn_meter_c"}}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-4","operation_id":"op-3","message":{"kind":"operation_request","body":{"capability_id":"cemp.sap2000.analysis.preview.v1","operation_context":{},"permission_context":{"granted_scope":"ReadOnly","approved":false},"deadline":{"timeout_ms":5000,"cancellation_grace_ms":500},"payload":{"model_file":"tower.sdb","dry_run":true}}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-4b","operation_id":"op-3b","message":{"kind":"operation_request","body":{"capability_id":"cemp.sap2000.analysis.reconcile.v1","operation_context":{},"permission_context":{"granted_scope":"ReadOnly","approved":false},"deadline":{"timeout_ms":5000,"cancellation_grace_ms":500},"payload":{"model_file":"tower.sdb","target_cases":["DEAD"]}}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-5","operation_id":"op-4","message":{"kind":"operation_request","body":{"capability_id":"cemp.sap2000.results.extract.v1","operation_context":{},"permission_context":{"granted_scope":"ReadOnly","approved":false},"deadline":{"timeout_ms":5000,"cancellation_grace_ms":500},"payload":{"model_file":"tower.sdb","unit_preset":"kn_meter_c"}}}}""",
            """{"protocol_version":{"protocol_id":"cemp.worker.ipc","major":1,"minor":1,"patch":0},"correlation_id":"c-6","message":{"kind":"shutdown_request","body":{"reason":"test","grace_period_ms":500}}}""",
        };

        using var reader = new StringReader(string.Join('\n', frames) + "\n");
        using var writer = new StringWriter();
        var exitCode = engine.RunLoop(reader, writer);
        Assert(exitCode == 0, $"Expected exitCode 0, got {exitCode}");

        var lines = writer.ToString().Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        Assert(lines.Length == 7, $"Expected 7 response frames, got {lines.Length}");

        for (var i = 1; i <= 5; i++)
        {
            var obj = JsonNode.Parse(lines[i])!.AsObject();
            var body = obj["message"]!["body"]!.AsObject();
            Assert(body["state"]!.GetValue<string>() == "succeeded", $"Frame {i} failed: {lines[i]}");
            Assert(body["verification_level"]!.GetValue<string>() == "ContractVerified", "Must report ContractVerified.");
            Assert(body["data"]!["is_mock_data"]!.GetValue<bool>(), "Mock mode must set is_mock_data=true.");
        }
    }

    private static void TestStrictJsonRejectsUnknownFields()
    {
        var threw = false;
        try
        {
            JsonSerializer.Deserialize<Sap2000ModelInspectRequest>(
                """{"model_file":"a.sdb","unexpected_field":123}""",
                Sap2000ProtocolConstants.StrictJsonOptions);
        }
        catch (JsonException)
        {
            threw = true;
        }
        Assert(threw, "StrictJsonOptions must reject unmapped fields.");
    }

    private static void TestArtifactTransportRoundtripAndTamperRejection()
    {
        var tempRoot = Path.Combine(Path.GetTempPath(), $"cemp_sap2000_art_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempRoot);
        try
        {
            Directory.CreateDirectory(Path.Combine(tempRoot, "in"));
            var payload = Encoding.UTF8.GetBytes("""{"model_file":"large.sdb","unit_preset":"kn_meter_c"}""");
            File.WriteAllBytes(Path.Combine(tempRoot, "in", "req.json"), payload);
            var sha = Convert.ToHexStringLower(SHA256.HashData(payload));

            var validRef = new ArtifactRefDto("req_1", "application/json", "in/req.json", payload.LongLength, sha, "host_input_to_worker", "op-art-1");
            using var doc = ArtifactTransport.LoadInputJson(tempRoot, validRef, "op-art-1");
            Assert(doc.RootElement.GetProperty("model_file").GetString() == "large.sdb", "Artifact roundtrip mismatch.");

            var badHashRef = validRef with { Sha256 = new string('0', 64) };
            var rejected = false;
            try
            {
                ArtifactTransport.LoadInputJson(tempRoot, badHashRef, "op-art-1");
            }
            catch (InvalidOperationException)
            {
                rejected = true;
            }
            Assert(rejected, "Tampered SHA-256 must be rejected.");
        }
        finally
        {
            if (Directory.Exists(tempRoot))
            {
                Directory.Delete(tempRoot, recursive: true);
            }
        }
    }

    private static void TestMockModelInspectIncludesSnapshot()
    {
        var mock = new MockSap2000Session();
        var resp = mock.InspectModel(new Sap2000ModelInspectRequest
        {
            ModelFile = "tower.sdb",
            UnitPreset = "kn_meter_c",
            IncludeModelData = true,
        });
        Assert(resp.ModelSnapshot is not null, "Mock inspect with IncludeModelData=true must populate ModelSnapshot.");
        Assert(resp.ModelSnapshot!.Joints.Count == 2, "Expected 2 mock joints.");
        Assert(resp.ModelSnapshot!.Frames.Count == 1, "Expected 1 mock frame.");
        var json = JsonSerializer.Serialize(resp, Sap2000ProtocolConstants.StrictJsonOptions);
        var roundtrip = JsonSerializer.Deserialize<Sap2000ModelInspectResponse>(json, Sap2000ProtocolConstants.StrictJsonOptions);
        Assert(roundtrip?.ModelSnapshot?.Frames.Count == 1, "StrictJsonOptions roundtrip failed.");
    }

    private static void TestProgramLevelNonlinearGating()
    {
        Assert(Sap2000CompatibilityPolicy.SupportsNonlinearAnalysis("Ultimate"), "Ultimate must allow nonlinear.");
        Assert(Sap2000CompatibilityPolicy.SupportsNonlinearAnalysis("advanced"), "Advanced must allow nonlinear.");
        Assert(!Sap2000CompatibilityPolicy.SupportsNonlinearAnalysis("Plus"), "Plus must fail-closed on nonlinear.");
        Assert(!Sap2000CompatibilityPolicy.SupportsNonlinearAnalysis("Basic"), "Basic must fail-closed on nonlinear.");
        Assert(!Sap2000CompatibilityPolicy.SupportsNonlinearAnalysis(null), "Null license tier must fail-closed.");
    }

    private static void TestMockRsModelApplyRoundtrip()
    {
        var mock = new MockSap2000Session();
        var req = new Sap2000ModelApplyRequest
        {
            ModelFile = "rs_test.sdb",
            Spec = new Sap2000ModelBuildSpecDto
            {
                RsFunctions = [new Sap2000BuildRsFuncDto { Name = "EK_C", PeriodsS = [0.0, 0.4, 2.0], ValuesG = [0.4, 1.0, 0.25], FuncDamp = 0.02 }],
                RsCases = [new Sap2000BuildRsCaseDto { Name = "RS-X", ModalCaseName = "MODAL", RsFuncName = "EK_C", DirectionDof = "U1", ScaleFactor = 9.80665 }],
            },
        };
        var resp = mock.ApplyModel(req);
        Assert(resp.RsCaseCount == 1, $"Expected RsCaseCount=1, got {resp.RsCaseCount}");
        Assert(resp.IsMockData, "Mock ApplyModel must set IsMockData=true.");
    }

    private static void TestBuilderFailClosedSpecValidation()
    {
        static void AssertBlocked(Sap2000ModelBuildSpecDto badSpec, string expectedCode)
        {
            try
            {
                Sap2000ModelBuilder.ValidateBuildSpec(badSpec);
                throw new InvalidOperationException($"Expected Sap2000BlockedException ({expectedCode}), but validation succeeded.");
            }
            catch (Sap2000BlockedException ex)
            {
                Assert(ex.ErrorCode == expectedCode, $"Expected error code '{expectedCode}', got '{ex.ErrorCode}': {ex.Message}");
            }
        }

        // 1. Orthotropic missing GOrtho -> blocked (no isotropic/steel fallback)
        AssertBlocked(new Sap2000ModelBuildSpecDto
        {
            Materials = [new Sap2000MaterialDto
            {
                Name = "BALSA_ORTHO",
                MatType = "Other",
                SymType = 1,
                UnitWeight = 1500.0,
                MassDensity = 150.0,
                EOrtho = [3.2e9, 1.6e8, 9.0e7],
                NuOrtho = [0.3, 0.28, 0.24],
                GOrtho = null,
            }],
        }, "SAP2000_INCOMPLETE_ORTHOTROPIC_MATERIAL");

        // 2. Isotropic missing E -> blocked (no 2.1e11 steel fallback)
        AssertBlocked(new Sap2000ModelBuildSpecDto
        {
            Materials = [new Sap2000MaterialDto
            {
                Name = "BALSA_MISSING_E",
                MatType = "Other",
                SymType = 0,
                UnitWeight = 1500.0,
                MassDensity = 150.0,
                E = null,
                Nu = 0.3,
            }],
        }, "SAP2000_INCOMPLETE_ISOTROPIC_MATERIAL");

        // 3. TH function with non-increasing timestamp -> blocked
        AssertBlocked(new Sap2000ModelBuildSpecDto
        {
            ThFunctions = [new Sap2000BuildThFuncDto
            {
                Name = "DUP_TIME",
                TimesS = [0.0, 0.005, 0.005],
                ValuesMps2 = [0.0, 1.0, 0.5],
            }],
        }, "SAP2000_INVALID_TH_FUNCTION");

        // 4. TH case with non-positive dt -> blocked
        AssertBlocked(new Sap2000ModelBuildSpecDto
        {
            ThCases = [new Sap2000BuildThCaseDto
            {
                Name = "TH_BAD_DT",
                ThFuncName = "KYH1",
                DirectionDof = "U1",
                ScaleFactor = 1.0,
                NumSteps = 100,
                StepSizeS = 0.0,
            }],
        }, "SAP2000_INVALID_TH_CASE");

        // 5. Decoupled MassFromElements=false + MassFromMasses=true -> blocked (CSI UI/OAPI couples both)
        AssertBlocked(new Sap2000ModelBuildSpecDto
        {
            MassSources = [new Sap2000MassSourceDto
            {
                Name = "MSSSRC1",
                MassFromElements = false,
                MassFromMasses = true,
                MassFromLoads = false,
                IsDefault = true,
                Loads = [],
            }],
        }, "SAP2000_UNSUPPORTED_DECOUPLED_MASS_SOURCE");

        // 5. Valid complete orthotropic + TH spec passes
        Sap2000ModelBuilder.ValidateBuildSpec(new Sap2000ModelBuildSpecDto
        {
            Materials = [new Sap2000MaterialDto
            {
                Name = "BALSA_ORTHO",
                MatType = "Other",
                SymType = 1,
                UnitWeight = 1471.0,
                MassDensity = 150.0,
                EOrtho = [3.2e9, 1.6e8, 9.0e7],
                NuOrtho = [0.3, 0.28, 0.24],
                GOrtho = [1.8e8, 1.6e8, 4.5e7],
            }],
            ThFunctions = [new Sap2000BuildThFuncDto
            {
                Name = "SYN_EQ",
                TimesS = [0.0, 0.005, 0.010],
                ValuesMps2 = [0.0, 1.5, -0.8],
            }],
            ThCases = [new Sap2000BuildThCaseDto
            {
                Name = "TH-SYN",
                ThFuncName = "SYN_EQ",
                DirectionDof = "U1",
                ScaleFactor = 1.0,
                NumSteps = 2,
                StepSizeS = 0.005,
            }],
        });
    }

    private static void Assert(bool cond, string message)
    {
        if (!cond)
        {
            throw new InvalidOperationException($"Test assertion failed: {message}");
        }
    }
}
