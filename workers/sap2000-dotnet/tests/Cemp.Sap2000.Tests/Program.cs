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
        var sample = new AdditionalCaseResults(6, [new("B", "Mode", 1, 2.5, null, null)],
            [new("X", "Max", 0, -0.001, "D1", "Translation"), new("X", "Min", 0, -0.002, "D1", "Translation")], []);
        var preview = JsonSerializer.Deserialize<AdditionalCaseResults>(JsonSerializer.Serialize(sample.Preview(1)))!;
        Assert(preview.Truncated && preview.Displacements.Single().Name == "D1" && preview.Factors.Single().Value == 2.5
            && sample.Displacements.Count == 2 && !sample.Truncated, "Compact case data retains provenance and marks truncation.");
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
        TestIssue1And5InspectParityAndLogParser();
        TestIssue2CompactSummaryAndRawDiskOffload();
        TestRectangular6x6mmSectionContractAndLiveRoundtrip();
        TestWf04WorkerTableQueryAndPreservingEdit();
        TestWf05DesignAndVariantRuns();
        TestPr01DesignReadbackStagingAndBudgetRegressions();
        TestPr11MixedBatchAndExpandedPreservingEdits();
        Console.WriteLine("Cemp.Sap2000.Tests: all 20 tests passed.");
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

        // 6. Unconverted engineering nu passed directly as CSI U for strongly orthotropic balsa -> blocked
        AssertBlocked(new Sap2000ModelBuildSpecDto
        {
            Materials = [new Sap2000MaterialDto
            {
                Name = "BALSA_UNCONVERTED_U",
                MatType = "Other",
                SymType = 1,
                UnitWeight = 1471.0,
                MassDensity = 150.0,
                EOrtho = [3.2e9, 1.6e8, 9.0e7],
                NuOrtho = [0.3, 0.28, 0.24],
                GOrtho = [1.8e8, 1.6e8, 4.5e7],
            }],
        }, "SAP2000_ORTHOTROPIC_NOT_POSITIVE_DEFINITE");

        // 7. Zero-thickness AreaSection -> blocked
        AssertBlocked(new Sap2000ModelBuildSpecDto
        {
            AreaSections = [new Sap2000AreaSectionDto
            {
                Name = "CONTOUR_ZERO",
                PropTypeCode = 1,
                ShellTypeCode = 1,
                IncludeDrillingDof = true,
                MaterialName = "STEEL",
                MatAngleDeg = 0.0,
                Thickness = 0.0,
                BendingThickness = 0.0,
            }],
        }, "SAP2000_ZERO_THICKNESS_AREA_SECTION");

        // 8. Valid complete CSI-converted orthotropic + partial fixity + twin-tower diaphragm + 2-node link + TH spec passes
        Sap2000ModelBuilder.ValidateBuildSpec(new Sap2000ModelBuildSpecDto
        {
            Joints =
            [
                new Sap2000JointDto { Name = "1", X = -2.0, Y = 0.0, Z = 0.0, Restraint = [true, true, true, true, true, true], Spring = new double[6], Mass = new double[6], LocalAxesDeg = new double[3] },
                new Sap2000JointDto { Name = "2", X = -2.0, Y = 0.0, Z = 3.0, Restraint = new bool[6], Spring = new double[6], Mass = new double[6], LocalAxesDeg = new double[3] },
                new Sap2000JointDto { Name = "3", X = 2.0, Y = 0.0, Z = 3.0, Restraint = new bool[6], Spring = new double[6], Mass = new double[6], LocalAxesDeg = new double[3] },
                new Sap2000JointDto { Name = "4", X = 2.0, Y = 0.0, Z = 0.0, Restraint = [true, true, true, true, true, true], Spring = new double[6], Mass = new double[6], LocalAxesDeg = new double[3] },
            ],
            Frames =
            [
                new Sap2000FrameDto
                {
                    Name = "COL1",
                    Point1 = "1",
                    Point2 = "2",
                    SectionName = "BSEC",
                    ReleaseI = [false, false, false, false, true, false],
                    ReleaseJ = [false, false, false, false, false, false],
                    ReleaseStartStiffness = [0.0, 0.0, 0.0, 0.0, 2.5e4, 0.0],
                    ReleaseEndStiffness = new double[6],
                    LocalAxisAngleDeg = 0.0,
                },
            ],
            LinkProperties =
            [
                new Sap2000LinkPropertyDto
                {
                    Name = "TIE_LINK",
                    PropType = "Linear",
                    Dof = [true, false, false, false, false, false],
                    Fixed = new bool[6],
                    Ke = [1.0e6, 0.0, 0.0, 0.0, 0.0, 0.0],
                    Ce = new double[6],
                },
            ],
            Links =
            [
                new Sap2000LinkDto { Name = "L1", Point1 = "2", Point2 = "3", PropertyName = "TIE_LINK" },
            ],
            DiaphragmGroups =
            [
                new Sap2000DiaphragmGroupDto { Name = "D_TOWER_A_1", Tower = "TowerA", Axis = "Z", JointNames = ["1", "2"] },
                new Sap2000DiaphragmGroupDto { Name = "D_TOWER_B_1", Tower = "TowerB", Axis = "Z", JointNames = ["3", "4"] },
            ],
            Materials = [new Sap2000MaterialDto
            {
                Name = "BALSA_ORTHO",
                MatType = "Other",
                SymType = 1,
                UnitWeight = 1471.0,
                MassDensity = 150.0,
                EOrtho = [3.2e9, 1.6e8, 9.0e7],
                NuOrtho = [0.3 * 1.6e8 / 3.2e9, 0.28 * 9.0e7 / 3.2e9, 0.24 * 9.0e7 / 1.6e8],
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

    private static void TestIssue1And5InspectParityAndLogParser()
    {
        var mock = new MockSap2000Session();
        var summary = mock.InspectModel(new Sap2000ModelInspectRequest
        {
            ModelFile = @"\\?\D:\scratch\twin_tower.sdb",
            UnitPreset = "kn_meter_c",
            IncludeModelData = false,
        });
        var full = mock.InspectModel(new Sap2000ModelInspectRequest
        {
            ModelFile = @"\\?\D:\scratch\twin_tower.sdb",
            UnitPreset = "kn_meter_c",
            IncludeModelData = true,
        });
        Assert(summary.ModelFile == @"D:\scratch\twin_tower.sdb", $"Expected normalized path, got '{summary.ModelFile}'");
        Assert(summary.JointCount == full.JointCount && full.JointCount == full.ModelSnapshot!.Joints.Count, "JointCount summary/snapshot mismatch.");
        Assert(summary.FrameCount == full.FrameCount && full.FrameCount == full.ModelSnapshot!.Frames.Count, "FrameCount summary/snapshot mismatch.");
        Assert(summary.AreaCount == full.AreaCount && full.AreaCount == full.ModelSnapshot!.Areas.Count, "AreaCount summary/snapshot mismatch.");
        Assert(summary.LinkCount == full.LinkCount && full.LinkCount == full.ModelSnapshot!.Links.Count, "LinkCount summary/snapshot mismatch.");
        Assert(summary.RestraintCount == full.RestraintCount && summary.RestraintCount == 1, "RestraintCount mismatch.");
        var unusedDefault = full.ModelSnapshot!.Materials.FirstOrDefault(m => m.Name == "4000Psi");
        Assert(unusedDefault is not null && unusedDefault.IsReferenced == false && unusedDefault.AssignedElementCount == 0,
            "Unused SAP2000 default 4000Psi must be marked IsReferenced=false.");

        var logText = """
             NUMBER OF EQUILIBRIUM EQUATIONS        =       18036
             NUMBER OF NEGATIVE STIFFNESS EIGENVALUES =        431
            * * * WARNING * * *
            THE STRUCTURE IS UNSTABLE OR ILL-CONDITIONED AT JOINT 2045 RZ
             NUMBER OF DIAGONAL STIFFNESS TERMS LOST = 12
            """;
        var parsed = Sap2000LogParser.ParseLogText(logText, @"\\?\D:\scratch\twin_tower.LOG", new string('b', 64));
        Assert(parsed.LogFile == @"D:\scratch\twin_tower.LOG", "Log path must strip \\\\?\\ prefix.");
        Assert(parsed.EquilibriumEquations == 18036, $"Expected 18036 eqs, got {parsed.EquilibriumEquations}");
        Assert(parsed.NegativeEigenvalues == 431, $"Expected 431 neg eigenvalues, got {parsed.NegativeEigenvalues}");
        Assert(parsed.Warnings.Count >= 2 && parsed.Mechanisms.Count >= 1, "Expected warnings and mechanisms parsed from .LOG.");
    }

    private static void TestIssue2CompactSummaryAndRawDiskOffload()
    {
        var tempDir = Path.Combine(Path.GetTempPath(), $"cemp_sap_sum_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            var rawOut = Path.Combine(tempDir, "r06_raw.json");
            var mock = new MockSap2000Session();
            var resp = mock.ExtractResults(new Sap2000ResultsExtractRequest
            {
                ModelFile = Path.Combine(tempDir, "r06_twin.sdb"),
                UnitPreset = "kn_meter_c",
                DetailLevel = "summary",
                RawOutputPath = @"\\?\" + rawOut,
                LoadCases = ["DEAD"],
            });
            Assert(resp.DetailLevel == "summary", "Expected summary detail_level.");
            Assert(resp.JointDisplRows is null && resp.FrameForceRows is null, "Compact mode with disk offload must omit raw row arrays from IPC.");
            Assert(resp.RawOutputFile is not null && File.Exists(resp.RawOutputFile.Path), "Raw output file must exist on disk.");
            Assert(resp.RawOutputFile!.Sha256.Length == 64 && resp.RawOutputFile.ByteLength > 0, "Raw output SHA-256 and ByteLength required.");
            Assert(resp.AnalysisSummary is not null && resp.AnalysisSummary.SchemaVersion == "cemp.sap2000.analysis_summary.v1",
                "AnalysisSummary v1 must be populated.");
            Assert(resp.AnalysisSummary!.ModalTable.Count == 1 && resp.AnalysisSummary.ModalTable[0].SumUx > 0.8,
                "Modal table must include participating mass ratios.");
            Assert(resp.AnalysisSummary.CriticalElementEnvelopes.Frames.Count > 0,
                "Critical element envelopes must be populated.");
        }
        finally
        {
            if (Directory.Exists(tempDir)) Directory.Delete(tempDir, recursive: true);
        }
    }

    private static void TestRectangular6x6mmSectionContractAndLiveRoundtrip()
    {
        // 1. Contract serialization + fail-closed validation of DepthM/BreadthM
        var dto = new Sap2000FrameSectionDto
        {
            Name = "S6",
            PropType = "Rectangular",
            MaterialName = "BALSA",
            Area = 3.6e-5,
            As2 = 3.0e-5,
            As3 = 3.0e-5,
            Torsion = 1.825e-10,
            I22 = 1.08e-10,
            I33 = 1.08e-10,
            DepthM = 0.006,
            BreadthM = 0.006,
        };
        var json = JsonSerializer.Serialize(dto, Sap2000ProtocolConstants.StrictJsonOptions);
        var roundtrip = JsonSerializer.Deserialize<Sap2000FrameSectionDto>(json, Sap2000ProtocolConstants.StrictJsonOptions)!;
        Assert(roundtrip.DepthM == 0.006 && roundtrip.BreadthM == 0.006, "DepthM/BreadthM roundtrip mismatch.");

        var badThrew = false;
        try
        {
            Sap2000ModelBuilder.ValidateBuildSpec(new Sap2000ModelBuildSpecDto
            {
                FrameSections = [dto with { DepthM = 0.0 }],
            });
        }
        catch (Sap2000BlockedException ex)
        {
            badThrew = ex.ErrorCode == "SAP2000_INVALID_FRAME_SECTION";
        }
        Assert(badThrew, "ValidateBuildSpec must reject non-positive DepthM.");

        // 2. Live SAP2000 SetRectangle + GetRectangle readback when SAP2000 is installed
        using var session = new StaComSap2000Session();
        var health = session.ProbeHealth(new Sap2000HealthRequest());
        if (!health.Sap2000Installed)
        {
            return;
        }

        var tempDir = Path.Combine(Path.GetTempPath(), $"cemp_sap_rect6_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            var sdbPath = Path.Combine(tempDir, "rect_6x6.sdb");
            var spec = new Sap2000ModelBuildSpecDto
            {
                MergeTolM = 1.0e-4,
                Materials =
                [
                    new Sap2000MaterialDto
                    {
                        Name = "BALSA_ISO",
                        MatType = "Other",
                        SymType = 0,
                        UnitWeight = 1471.0,
                        MassDensity = 150.0,
                        E = 3.2e9,
                        Nu = 0.3,
                        Alpha = 0.0,
                    },
                ],
                FrameSections =
                [
                    new Sap2000FrameSectionDto
                    {
                        Name = "S6_RECT",
                        PropType = "Rectangular",
                        MaterialName = "BALSA_ISO",
                        Area = 3.6e-5,
                        As2 = 3.0e-5,
                        As3 = 3.0e-5,
                        Torsion = 1.8252e-10,
                        I22 = 1.08e-10,
                        I33 = 1.08e-10,
                        DepthM = 0.006,
                        BreadthM = 0.006,
                    },
                    new Sap2000FrameSectionDto
                    {
                        Name = "S4x8_GEN",
                        PropType = "General",
                        MaterialName = "BALSA_ISO",
                        Area = 3.2e-5,
                        As2 = 2.667e-5,
                        As3 = 2.667e-5,
                        Torsion = 1.16e-10,
                        I22 = 4.267e-11,
                        I33 = 1.707e-10,
                    },
                ],
                Joints =
                [
                    new Sap2000JointDto { Name = "1", X = 0.0, Y = 0.0, Z = 0.0, Restraint = [true, true, true, true, true, true], Spring = new double[6], Mass = new double[6], LocalAxesDeg = new double[3] },
                    new Sap2000JointDto { Name = "2", X = 0.0, Y = 0.0, Z = 0.1, Restraint = new bool[6], Spring = new double[6], Mass = new double[6], LocalAxesDeg = new double[3] },
                    new Sap2000JointDto { Name = "3", X = 0.1, Y = 0.0, Z = 0.1, Restraint = new bool[6], Spring = new double[6], Mass = new double[6], LocalAxesDeg = new double[3] },
                ],
                Frames =
                [
                    new Sap2000FrameDto { Name = "F_COL", Point1 = "1", Point2 = "2", SectionName = "S6_RECT", ReleaseI = new bool[6], ReleaseJ = new bool[6], ReleaseStartStiffness = new double[6], ReleaseEndStiffness = new double[6], LocalAxisAngleDeg = 0.0 },
                    new Sap2000FrameDto { Name = "F_BEAM", Point1 = "2", Point2 = "3", SectionName = "S4x8_GEN", ReleaseI = new bool[6], ReleaseJ = new bool[6], ReleaseStartStiffness = new double[6], ReleaseEndStiffness = new double[6], LocalAxisAngleDeg = 0.0 },
                ],
            };
            var applyResp = session.ApplyModel(new Sap2000ModelApplyRequest
            {
                ModelFile = sdbPath,
                Spec = spec,
                Overwrite = true,
            });
            Assert(!applyResp.IsMockData && File.Exists(sdbPath), "Live ApplyModel must write .sdb.");

            var inspectResp = session.InspectModel(new Sap2000ModelInspectRequest
            {
                ModelFile = sdbPath,
                UnitPreset = "n_meter_c",
                IncludeModelData = true,
            });
            var rectRead = inspectResp.ModelSnapshot!.FrameSections.First(s => s.Name == "S6_RECT");
            Assert(rectRead.PropType == "Rectangular", $"Expected PropType=Rectangular, got {rectRead.PropType}");
            Assert(rectRead.DepthM is double rd && Math.Abs(rd - 0.006) < 1e-9, $"Expected T3=0.006 m, got {rectRead.DepthM}");
            Assert(rectRead.BreadthM is double rb && Math.Abs(rb - 0.006) < 1e-9, $"Expected T2=0.006 m, got {rectRead.BreadthM}");
            Assert(Math.Abs(rectRead.Area - 3.6e-5) < 1e-9, $"Expected Area=3.6e-5 m^2, got {rectRead.Area}");

            var genRead = inspectResp.ModelSnapshot!.FrameSections.First(s => s.Name == "S4x8_GEN");
            Assert(genRead.PropType == "General", $"Expected PropType=General, got {genRead.PropType}");
            Assert(Math.Abs(genRead.Area - 3.2e-5) < 1e-9, $"Expected General Area=3.2e-5 m^2, got {genRead.Area}");
        }
        finally
        {
            if (Directory.Exists(tempDir)) Directory.Delete(tempDir, recursive: true);
        }
    }

    private static void TestWf04WorkerTableQueryAndPreservingEdit()
    {
        var mock = new MockSap2000Session();
        var tempDir = Path.Combine(Path.GetTempPath(), $"cemp_wf04_cs_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            var srcSdb = Path.Combine(tempDir, "baseline.sdb");
            var dstSdb = Path.Combine(tempDir, "edited_clone.sdb");
            var csvPath = Path.Combine(tempDir, "frames.csv");
            File.WriteAllText(srcSdb, "; SAP2000 baseline fixture\n");
            var srcSha = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(srcSdb))).ToLowerInvariant();

            var q = mock.QueryTable(new Sap2000TableQueryIpcRequest
            {
                ModelFile = srcSdb,
                TableKey = "Frame Section Assignments",
                CsvOutputPath = csvPath,
            });
            Assert(q.TotalRows == 3 && q.RowSource == "worker_mock" && q.CsvSha256 is not null, "Table query failed.");

            var editResp = mock.ApplyPreservingEdit(new Sap2000PreservingEditIpcRequest
            {
                SourceModelFile = srcSdb,
                TargetModelFile = dstSdb,
                ExpectedSourceSha256 = srcSha,
                Edits = [new Sap2000PreservingEditOpDto { TableKey = "Frame Section Assignments", ObjectName = "C1", FieldKey = "AnalSect", NewValue = "C50X50" }],
            });
            Assert(editResp.SourcePreservedUnchanged && editResp.AppliedCount == 1 && editResp.ResultsInvalidated, "Preserving edit failed.");

            var readback = mock.QueryTable(new Sap2000TableQueryIpcRequest { ModelFile = dstSdb, TableKey = "Frame Section Assignments" });
            Assert(readback.Rows.First(r => r["Frame"] == "C1")["AnalSect"] == "C50X50", "Second readback did not persist C50X50.");

            var staleThrew = false;
            try
            {
                mock.ApplyPreservingEdit(new Sap2000PreservingEditIpcRequest
                {
                    SourceModelFile = srcSdb,
                    TargetModelFile = Path.Combine(tempDir, "stale.sdb"),
                    ExpectedSourceSha256 = new string('f', 64),
                    Edits = [new Sap2000PreservingEditOpDto { TableKey = "Frame Section Assignments", ObjectName = "C1", FieldKey = "AnalSect", NewValue = "C60X60" }],
                });
            }
            catch (Sap2000BlockedException ex) { staleThrew = ex.ErrorCode == "SAP2000_STALE_SOURCE"; }
            Assert(staleThrew, "Expected SAP2000_STALE_SOURCE rejection.");
        }
        finally
        {
            if (Directory.Exists(tempDir)) Directory.Delete(tempDir, recursive: true);
        }
    }

    private static void TestWf05DesignAndVariantRuns()
    {
        var mock = new MockSap2000Session();
        var tempDir = Path.Combine(Path.GetTempPath(), $"cemp_wf05_cs_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            var baseSdb = Path.Combine(tempDir, "base.sdb");
            File.WriteAllText(baseSdb, "; SAP2000 WF-05 baseline\n");
            var baseSha = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(baseSdb))).ToLowerInvariant();

            var steel = mock.RunDesign(new Sap2000DesignRunIpcRequest
            {
                ModelFile = baseSdb,
                DesignKind = "steel",
                CodeName = "AISC 360-16",
                ExpectedAnalysisSha256 = baseSha,
            });
            Assert(steel.EvidenceSource == "worker_mock" && steel.GoverningMember == "B1" && steel.GoverningRatio > 0.8, "Steel design check failed.");

            var conc = mock.RunDesign(new Sap2000DesignRunIpcRequest
            {
                ModelFile = baseSdb,
                DesignKind = "concrete",
                CodeName = "ACI 318-19",
                ExpectedAnalysisSha256 = baseSha,
            });
            Assert(conc.EvidenceSource == "worker_mock" && conc.GoverningMember == "B1", "Concrete design check failed.");

            var variants = mock.RunVariants(new Sap2000VariantRunIpcRequest
            {
                BaselineModelFile = baseSdb,
                ExpectedBaselineSha256 = baseSha,
                Variants =
                [
                    new Sap2000VariantSpecDto
                    {
                        VariantId = "V1",
                        TargetModelFile = Path.Combine(tempDir, "v1.sdb"),
                        Edits = [new Sap2000PreservingEditOpDto { TableKey = "Frame Section Assignments", ObjectName = "C1", FieldKey = "AnalSect", NewValue = "C50X50" }],
                        CasesToRun = ["DEAD", "MODAL"],
                    },
                    new Sap2000VariantSpecDto
                    {
                        VariantId = "V2",
                        TargetModelFile = Path.Combine(tempDir, "v2.sdb"),
                        Edits = [new Sap2000PreservingEditOpDto { TableKey = "Frame Section Assignments", ObjectName = "C1", FieldKey = "AnalSect", NewValue = "C60X60" }],
                        CasesToRun = ["DEAD", "MODAL"],
                    },
                ],
            });
            Assert(variants.BaselinePreservedUnchanged && variants.Outcomes.Count == 2, "Variant run failed.");
            Assert(variants.Outcomes[0].MaxDisplacementM > variants.Outcomes[1].MaxDisplacementM, "Expected V2 stiffer displacement reduction.");
        }
        finally
        {
            if (Directory.Exists(tempDir)) Directory.Delete(tempDir, recursive: true);
        }
    }

    private static void TestPr01DesignReadbackStagingAndBudgetRegressions()
    {
        // 1. Empty summary table must fail readback explicitly (never Pass/0.0)
        var emptyParsed = Sap2000DesignSummaryParser.ParseSummaryRows([], ["1.2D+1.6L"]);
        Assert(emptyParsed.ReadbackStatus == "failed" && emptyParsed.Rows.Count == 0 && emptyParsed.Diagnostics.Count > 0,
            "Empty design summary table must produce failed readback.");

        // 2. Malformed / NaN / non-finite ratios must never default to 0.0 / Pass
        var badRows = new List<Dictionary<string, string>>
        {
            new() { ["Frame"] = "C1", ["Ratio"] = "NaN", ["Combo"] = "1.2D+1.6L" },
            new() { ["Frame"] = "C2", ["Ratio"] = "not-a-number", ["Combo"] = "1.2D+1.6L" },
        };
        var badParsed = Sap2000DesignSummaryParser.ParseSummaryRows(badRows, []);
        Assert(badParsed.ReadbackStatus == "failed" && badParsed.Rows.Count == 0 && badParsed.Diagnostics.Count >= 2,
            "Malformed/NaN ratios must fail readback instead of defaulting to 0.0 Pass.");

        // 3. Partial malformed row marks incomplete readback
        var mixedRows = new List<Dictionary<string, string>>
        {
            new() { ["Frame"] = "C1", ["Ratio"] = "0.65", ["Combo"] = "1.2D+1.6L", ["Status"] = "Pass" },
            new() { ["Frame"] = "B1", ["Ratio"] = "Infinity", ["Combo"] = "1.2D+1.6L" },
        };
        var mixedParsed = Sap2000DesignSummaryParser.ParseSummaryRows(mixedRows, []);
        Assert(mixedParsed.ReadbackStatus == "incomplete" && mixedParsed.Rows.Count == 1,
            "Mixed valid + Infinity row must mark readback incomplete.");

        // 4. Governing row beyond 500 rows (e.g., row 625) must be captured cleanly
        var largeRows = new List<Dictionary<string, string>>(650);
        for (int i = 0; i < 650; i++)
        {
            var ratio = i == 624 ? "0.987" : "0.450";
            largeRows.Add(new Dictionary<string, string>
            {
                ["Frame"] = $"F{i + 1}",
                ["Ratio"] = ratio,
                ["Combo"] = "1.2D+1.6L",
                ["Status"] = "Pass",
                ["Location"] = "0.00",
            });
        }
        var largeParsed = Sap2000DesignSummaryParser.ParseSummaryRows(largeRows, ["1.2D+1.6L"]);
        Assert(largeParsed.ReadbackStatus == "verified" && largeParsed.Rows.Count == 650,
            "All 650 design rows beyond 500 must be parsed.");
        var gov = largeParsed.Rows.OrderByDescending(r => r.Ratio).First();
        Assert(gov.FrameName == "F625" && Math.Abs(gov.Ratio - 0.987) < 1e-9,
            $"Expected governing member F625 after row 500, got {gov.FrameName} ({gov.Ratio}).");

        // 5. Existing target conflict, approval-bound overwrite, staged working copy, and unsupported combo
        var mock = new MockSap2000Session();
        var tempDir = Path.Combine(Path.GetTempPath(), $"cemp_pr01_cs_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            var srcSdb = Path.Combine(tempDir, "base.sdb");
            var dstSdb = Path.Combine(tempDir, "existing_target.sdb");
            File.WriteAllText(srcSdb, "; PR-01 base\n");
            File.WriteAllText(dstSdb, "; Existing destination file\n");
            var srcSha = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(srcSdb))).ToLowerInvariant();
            var dstShaBefore = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(dstSdb))).ToLowerInvariant();

            var targetBlocked = false;
            try
            {
                mock.ApplyPreservingEdit(new Sap2000PreservingEditIpcRequest
                {
                    SourceModelFile = srcSdb,
                    TargetModelFile = dstSdb,
                    ExpectedSourceSha256 = srcSha,
                    Edits = [new Sap2000PreservingEditOpDto { TableKey = "Frame Section Assignments", ObjectName = "C1", FieldKey = "AnalSect", NewValue = "C50X50" }],
                });
            }
            catch (Sap2000BlockedException ex) { targetBlocked = ex.ErrorCode == "SAP2000_TARGET_EXISTS"; }
            Assert(targetBlocked, "Expected SAP2000_TARGET_EXISTS when destination exists without AllowOverwriteTarget.");
            Assert(dstShaBefore == Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(dstSdb))).ToLowerInvariant(),
                "Existing target file must remain untouched on rejection.");

            var overwriteWithoutTokenBlocked = false;
            try
            {
                mock.ApplyPreservingEdit(new Sap2000PreservingEditIpcRequest
                {
                    SourceModelFile = srcSdb,
                    TargetModelFile = dstSdb,
                    ExpectedSourceSha256 = srcSha,
                    AllowOverwriteTarget = true,
                    Edits = [new Sap2000PreservingEditOpDto { TableKey = "Frame Section Assignments", ObjectName = "C1", FieldKey = "AnalSect", NewValue = "C50X50" }],
                });
            }
            catch (Sap2000BlockedException ex) { overwriteWithoutTokenBlocked = ex.ErrorCode == "SAP2000_OVERWRITE_APPROVAL_REQUIRED"; }
            Assert(overwriteWithoutTokenBlocked, "Expected SAP2000_OVERWRITE_APPROVAL_REQUIRED without ApprovalToken.");

            var authorizedEdit = mock.ApplyPreservingEdit(new Sap2000PreservingEditIpcRequest
            {
                SourceModelFile = srcSdb,
                TargetModelFile = dstSdb,
                ExpectedSourceSha256 = srcSha,
                AllowOverwriteTarget = true,
                ApprovalToken = "tok-pr01-authorized",
                Edits = [new Sap2000PreservingEditOpDto { TableKey = "Frame Section Assignments", ObjectName = "C1", FieldKey = "AnalSect", NewValue = "C50X50" }],
            });
            Assert(authorizedEdit.StagedWorkingCopyUsed && authorizedEdit.AppliedCount == 1, "Authorized staged overwrite failed.");
            Assert(!Directory.EnumerateFiles(tempDir, "*.cemp-stage-*").Any(), "Stage working copy must be cleaned up after promotion.");

            var comboRejected = false;
            try
            {
                mock.RunDesign(new Sap2000DesignRunIpcRequest
                {
                    ModelFile = srcSdb,
                    DesignKind = "steel",
                    CodeName = "AISC 360-16",
                    ComboNames = ["UNSUPPORTED_COMBO_X"],
                    ExpectedAnalysisSha256 = srcSha,
                });
            }
            catch (Sap2000BlockedException ex) { comboRejected = ex.ErrorCode == "SAP2000_DESIGN_COMBO_UNSUPPORTED"; }
            Assert(comboRejected, "Expected SAP2000_DESIGN_COMBO_UNSUPPORTED for unsupported combo.");

            var budgetQuery = mock.QueryTable(new Sap2000TableQueryIpcRequest
            {
                ModelFile = srcSdb,
                TableKey = "Frame Section Assignments",
                Offset = 0,
                Limit = 2,
                MaxRowsBudget = 2,
            });
            Assert(budgetQuery.Truncated && !budgetQuery.HasMore && budgetQuery.Rows.Count == 2,
                "Expected Truncated=true when 3-row table is queried under MaxRowsBudget=2.");
        }
        finally
        {
            if (Directory.Exists(tempDir)) Directory.Delete(tempDir, recursive: true);
        }
    }

    private static void TestPr11MixedBatchAndExpandedPreservingEdits()
    {
        var mock = new MockSap2000Session();
        var tempDir = Path.Combine(Path.GetTempPath(), $"cemp_pr11_cs_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            var srcSdb = Path.Combine(tempDir, "src_pr11.sdb");
            var dstSdb = Path.Combine(tempDir, "dst_pr11.sdb");
            File.WriteAllText(srcSdb, "PR11_SRC_SDB");
            var srcSha = Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(srcSdb))).ToLowerInvariant();

            var mixedRes = mock.ApplyPreservingEdit(new Sap2000PreservingEditIpcRequest
            {
                SourceModelFile = srcSdb,
                TargetModelFile = dstSdb,
                ExpectedSourceSha256 = srcSha,
                Edits =
                [
                    new() { TableKey = "Joint Coordinates", ObjectName = "J2", FieldKey = "Z", NewValue = "3.5" },
                    new() { TableKey = "Joint Restraint Assignments", ObjectName = "J1", FieldKey = "R3", NewValue = "No" },
                    new() { TableKey = "Frame Section Assignments", ObjectName = "C1", FieldKey = "AnalSect", NewValue = "C55X55" },
                    new() { TableKey = "Frame Releases And Partial Fixity", ObjectName = "B1", FieldKey = "M3J", NewValue = "Yes" },
                    new() { TableKey = "Area Section Assignments", ObjectName = "S1", FieldKey = "Section", NewValue = "SLAB20" },
                    new() { TableKey = "Group Assignments", ObjectName = "Frame:C2", FieldKey = "GroupName", NewValue = "SHEAR_FRAME" },
                    new() { TableKey = "Frame Loads - Distributed", ObjectName = "B1|LIVE", FieldKey = "LoadValue", NewValue = "-18.0" },
                    new() { TableKey = "Load Pattern Definitions", ObjectName = "LIVE", FieldKey = "SelfWtMult", NewValue = "0.0" },
                    new() { TableKey = "Combination Definitions", ObjectName = "1.2D+1.6L", FieldKey = "ScaleFactor", NewValue = "1.4" },
                ],
            });
            Assert(mixedRes.AppliedCount == 9 && mixedRes.RequestedCount == 9 && mixedRes.RejectedCount == 0,
                $"Expected 9/9 applied with 0 rejected, got {mixedRes.AppliedCount}/{mixedRes.RequestedCount}");
            Assert(mixedRes.SourcePreservedUnchanged, "Source SDB must remain unchanged.");
            Assert(mixedRes.ReopenedTablesVerified is not null && mixedRes.ReopenedTablesVerified.Count == 9,
                "All 9 touched tables must be verified on reopen.");
        }
        finally
        {
            if (Directory.Exists(tempDir)) Directory.Delete(tempDir, recursive: true);
        }
    }

    private static void Assert(bool cond, string message)
    {
        if (!cond)
        {
            throw new InvalidOperationException($"Test assertion failed: {message}");
        }
    }
}
