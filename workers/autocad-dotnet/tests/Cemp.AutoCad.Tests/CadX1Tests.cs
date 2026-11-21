using System.Diagnostics;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Worker;

namespace Cemp.AutoCad.Tests;

internal static class CadX1Tests
{
    private static void Require(bool cond, string msg)
    {
        if (!cond) throw new InvalidOperationException($"CAD-X1 Assertion failed: {msg}");
    }

    private sealed class DictReadback(Dictionary<string, EntityPostconditionSnapshot> map) : IAutoCadReadbackSource
    {
        public EntityPostconditionSnapshot? TryGetEntity(string handle) => map.TryGetValue(handle, out var v) ? v : null;
        public LayerPostconditionSnapshot? TryGetLayer(string layerName) => new() { Name = layerName, Linetype = "Continuous" };
        public bool IsEntityLive(string handle) => map.ContainsKey(handle);
    }

    public static async Task RunAsync()
    {
        // 1. Fillet radius=0 allowed while create_circle radius=0 rejected
        new AutoCadEditOpDto { Op = "fillet_curves", Handles = ["10", "11"], Radius = 0.0 }.Validate();
        bool circleZeroFailed = false;
        try { new AutoCadEditOpDto { Op = "create_circle", Center = [0, 0, 0], Radius = 0.0, Layer = "0" }.Validate(); }
        catch (ProtocolValidationException) { circleZeroFailed = true; }
        Require(circleZeroFailed, "create_circle must still reject radius=0");

        // 2. Geometry2dSolver unit math checks
        var fillet = CadGeometry2dSolver.FilletLines(new(0, 0), new(10, 0), new(0, 0), new(0, 10), 2.0, true, new(5, 0), new(0, 5));
        Require(fillet.FilletArc is not null && Math.Abs(fillet.FilletArc.Radius - 2.0) < 1e-9, "FilletLines must produce radius=2 arc");
        var hits = CadGeometry2dSolver.ComputeCurveIntersections(new Curve2d.Line(new(0, 0), new(4, 0)), new Curve2d.Line(new(6, -2), new(6, -5)), "extend_both", 1e-6);
        Require(hits.Count == 1 && hits[0].Kind == "extended" && Math.Abs(hits[0].Point.X - 6.0) < 1e-6, "Extended line intersection at x=6");
        var areaPerim = CadGeometry2dSolver.TryComputeClosedLoopAreaAndPerimeter(new Curve2d.Circle(new(0, 0), 3.0));
        Require(areaPerim.HasValue && Math.Abs(areaPerim.Value.Area - Math.PI * 9.0) < 1e-9, "Analytical circle area");

        // 3. PostconditionVerifier handles all new entity types (missing_fields == 0) & clean overkill
        var pre = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase)
        {
            ["100"] = new EntityPostconditionSnapshot { Handle = "100", EntityType = "LINE", Layer = "0", Visible = true, Normal = [0, 0, 1], Start = [0, 0, 0], End = [10, 0, 0] },
            ["101"] = new EntityPostconditionSnapshot { Handle = "101", EntityType = "LINE", Layer = "0", Visible = true, Normal = [0, 0, 1], Start = [0, 0, 0], End = [0, 10, 0] },
            ["102"] = new EntityPostconditionSnapshot { Handle = "102", EntityType = "CIRCLE", Layer = "0", Visible = true, Normal = [0, 0, 1], Center = [5, 5, 0], Radius = 2.0 }
        };
        var ops = new List<AutoCadEditOpDto>
        {
            new() { Op = "create_point_or_divide", Points = [[1, 2, 0]], Layer = "0" },
            new() { Op = "create_ellipse", Center = [5, 5, 0], MajorAxis = [3, 0, 0], RadiusRatio = 0.5, Layer = "0" },
            new() { Op = "create_ray_or_xline", SubKind = "xline", BasePoint = [0, 0, 0], AngleDeg = 45.0, Layer = "0" },
            new() { Op = "create_donut_or_solid2d", SubKind = "solid2d", Corners = [[0, 0, 0], [2, 0, 0], [2, 1, 0], [0, 1, 0]], Layer = "0" },
            new() { Op = "create_region_2d", OuterCurveHandles = ["102"], KeepSourceCurves = true, Layer = "0" },
            new() { Op = "fillet_curves", Handles = ["100", "101"], Radius = 1.0, TrimInputs = true, FirstPickPoint = [5, 0, 0], SecondPickPoint = [0, 5, 0] }
        };
        var emptyLayers = new Dictionary<string, LayerPostconditionSnapshot>();
        var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(pre, emptyLayers, ops, ["A1", "A2", "A3", "A4", "A5", "A6"], ["100", "101"], []);
        var post = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
        foreach (var c in manifest.CreatedEntities)
        {
            var cc = c.Clone();
            if (cc.EntityType == "REGION") { cc.BboxMin = [3, 3, 0]; cc.BboxMax = [7, 7, 0]; }
            post[cc.Handle] = cc;
        }
        foreach (var kv in manifest.ModifiedEntities) post[kv.Key] = kv.Value.Clone();
        var ver = AutoCadPostconditionVerifier.Verify(manifest, new DictReadback(post), 6);
        Require(ver.Verified && ver.MissingFieldCount == 0 && ver.CheckedPostconditions == 8, $"All CAD-X1 postconditions verified cleanly (mismatches={ver.Mismatches.Count}, missing={ver.MissingFieldCount})");

        // Clean overkill (no edits) still passes postcondition verification without empty checkedCount!
        var cleanManifest = AutoCadPostconditionVerifier.BuildExpectedManifest(pre, emptyLayers, [new AutoCadEditOpDto { Op = "overkill_and_snap_endpoints" }], [], [], []);
        var cleanVer = AutoCadPostconditionVerifier.Verify(cleanManifest, new DictReadback(pre), 6);
        Require(cleanVer.Verified && cleanVer.MissingFieldCount == 0 && cleanVer.CheckedPostconditions == 3, "Clean overkill verification passes");

        // 4. WorkerHost end-to-end IPC dispatch & advertised capabilities == 19
        Require(AutoCadWorkerHost.GetAdvertisedCapabilities().Count == 19, "Expected 19 advertised AutoCAD worker capabilities");
        string tmpDir = Path.Combine(Path.GetTempPath(), $"cemp_cadx1_test_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tmpDir);
        try
        {
            string pipeName = $"cemp.test.cadx1.{Guid.NewGuid():N}";
            string nonceHex = "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff";
            var fake = new FakeDrawingSession();
            await using var bridge = new NamedPipeBridgeServer(fake, new ConfigurableDispatcher(), pipeName, nonceHex);

            var self = Process.GetCurrentProcess();
            var rec = new AutoCadInstanceRecord
            {
                InstanceId = fake.InstanceId,
                Pid = self.Id,
                ProcessStartTimeUtcFileTime = self.StartTime.ToFileTimeUtc(),
                ProcessStartTimeUtc = self.StartTime.ToUniversalTime().ToString("O"),
                ExecutablePath = Environment.ProcessPath ?? "dotnet.exe",
                PipeName = pipeName,
                HandshakeNonceHex = nonceHex
            };
            _ = InstanceDiscovery.WriteInstanceRecord(rec, tmpDir);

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
                    EffectiveCapabilities = [WorkerProtocolConstants.CapDrawingMeasureAndAnalyze, WorkerProtocolConstants.CapDrawingQaAndCompare],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-op-meas",
                OperationId = "op-meas",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingMeasureAndAnalyze,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 5000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new AutoCadMeasureAndAnalyzeRequest { InstanceId = fake.InstanceId, Action = "compute_intersections_and_osnaps", ExtendMode = "none" }, JsonFraming.DefaultOptions)
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
            {
                CorrelationId = "corr-op-qa",
                OperationId = "op-qa",
                Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                {
                    CapabilityId = WorkerProtocolConstants.CapDrawingQaAndCompare,
                    Deadline = new OperationDeadlineDto { TimeoutMs = 5000, CancellationGraceMs = 500 },
                    Payload = JsonSerializer.SerializeToElement(new AutoCadQaAndCompareRequest { InstanceId = fake.InstanceId, Action = "topology_gaps_overlaps_and_collisions" }, JsonFraming.DefaultOptions)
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
                if (lines.Length >= 3) break;
                await Task.Delay(25).ConfigureAwait(false);
            }
            Require(lines.Length >= 3, $"Expected >=3 output frames, got {lines.Length}");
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
