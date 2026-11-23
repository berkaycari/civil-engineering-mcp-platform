using System.Diagnostics;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Worker;

namespace Cemp.AutoCad.Tests;

internal static class CadX4Tests
{
    private static void Require(bool cond, string msg)
    {
        if (!cond) throw new InvalidOperationException($"CAD-X4 Assertion failed: {msg}");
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
        throw new InvalidOperationException($"CAD-X4 Assertion failed ({msg}): expected '{expectedCode}'");
    }

    public static async Task RunAsync()
    {
        // 1. Capability count = 21, Doc actions = 16
        var caps = AutoCadWorkerHost.GetAdvertisedCapabilities();
        Require(caps.Count == 21, $"Expected 21 worker capabilities, got {caps.Count}");
        Require(caps.Any(c => c.Id == WorkerProtocolConstants.CapLayoutViewportPreview && !c.RequiresApproval), "CapLayoutViewportPreview advertised read-only");
        Require(caps.Any(c => c.Id == WorkerProtocolConstants.CapLayoutViewportApply && c.RequiresApproval), "CapLayoutViewportApply advertised approval-gated");
        Require(AutoCadDocumentLifecycleRequest.AllowedActions.Count == 17, $"Expected 17 doc actions, got {AutoCadDocumentLifecycleRequest.AllowedActions.Count}");
        Require(AutoCadDocumentLifecycleRequest.AllowedActions.Contains("named_view_manage"), "named_view_manage present in AllowedActions");
        Require(AutoCadDocumentLifecycleRequest.AllowedActions.Contains("checkpoint_manage"), "checkpoint_manage present in AllowedActions");

        // 2. Scale ratio & viewport model bbox math
        var (csMeters, lblM) = CadX4ValidationHelper.ParseScaleRatio("1:50", null, 6);
        Require(Math.Abs(csMeters - 20.0) < 1e-9 && lblM == "1:50", $"1:50 in meters -> 20.0 (got {csMeters})");
        var (csMm, _) = CadX4ValidationHelper.ParseScaleRatio("1:50", null, 4);
        Require(Math.Abs(csMm - 0.02) < 1e-9, $"1:50 in mm -> 0.02 (got {csMm})");
        var (csCm, _) = CadX4ValidationHelper.ParseScaleRatio("1:20", null, 5);
        Require(Math.Abs(csCm - 0.5) < 1e-9, $"1:20 in cm -> 0.5 (got {csCm})");
        RequireThrowsCode(() => CadX4ValidationHelper.ParseScaleRatio("1:50", null, 0), "ERR_UNITLESS_SCALE_AMBIGUOUS", "unitless standard scale fails closed");
        var bbox = CadX4ValidationHelper.ComputeViewportModelFootprint(400.0, 200.0, [10.0, 5.0], 20.0);
        Require(Math.Abs(bbox[0] - 0.0) < 1e-9 && Math.Abs(bbox[2] - 20.0) < 1e-9 && Math.Abs(bbox[1] - 0.0) < 1e-9 && Math.Abs(bbox[3] - 10.0) < 1e-9,
            "model bbox equals [0, 0, 20, 10]");

        // 3. PDF /MediaBox & multi-page parser
        // A3 landscape: 420mm = 1190.5512 pt, 297mm = 841.8898 pt
        byte[] samplePdf2Pages = Encoding.ASCII.GetBytes(
            "%PDF-1.4\n1 0 obj << /Type /Page /MediaBox [0 0 1190.5512 841.8898] >> endobj\n" +
            "2 0 obj << /Type /Page /MediaBox [0 0 595.2756 841.8898] >> endobj\n%%EOF\n");
        var parsedPdf = CadX4ValidationHelper.ParsePdfMediaBoxMm(samplePdf2Pages);
        Require(parsedPdf.PageCount == 2, $"2-page PDF parsed (got {parsedPdf.PageCount})");
        Require(Math.Abs((parsedPdf.FirstWidthMm ?? 0) - 420.0) < 0.05 && Math.Abs((parsedPdf.FirstHeightMm ?? 0) - 297.0) < 0.05,
            $"A3 landscape /MediaBox -> 420x297mm (got {parsedPdf.FirstWidthMm}x{parsedPdf.FirstHeightMm})");
        Require(Math.Abs(parsedPdf.PageMediaBoxesMm[1].WidthMm - 210.0) < 0.05, "page 2 A4 width ~210mm");
        RequireThrowsCode(() => CadX4ValidationHelper.ParsePdfMediaBoxMm("NOT_PDF"u8.ToArray()), "ERR_INVALID_PDF", "non-PDF bytes fail");

        // 3b. Merge two classic xref single-page PDFs (including stream objects) into multi-page PDF
        string pdfTmp = Path.Combine(Path.GetTempPath(), $"cemp_pdf_merge_{Guid.NewGuid():N}");
        Directory.CreateDirectory(pdfTmp);
        try
        {
            static byte[] BuildClassicSinglePagePdf(string box)
            {
                var sb = new StringBuilder();
                sb.Append("%PDF-1.7\n");
                var offs = new List<int>();
                void AddObj(int id, string body)
                {
                    offs.Add(sb.Length);
                    sb.Append($"{id} 0 obj\n{body}\nendobj\n");
                }
                AddObj(1, "<< /Type /Catalog /Pages 2 0 R >>");
                AddObj(2, "<< /Type /Pages /Count 1 /Kids [3 0 R] >>");
                AddObj(3, $"<< /Type /Page /Parent 2 0 R /MediaBox {box} /Contents 4 0 R >>");
                AddObj(4, "<< /Length 8 >>\nstream\nq 1 w Q\nendstream");
                int xrefPos = sb.Length;
                sb.Append($"xref\n0 5\n0000000000 65535 f \n");
                foreach (int o in offs) sb.Append($"{o:D10} 00000 n \n");
                sb.Append($"trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xrefPos}\n%%EOF\n");
                return Encoding.Latin1.GetBytes(sb.ToString());
            }
            string pA = Path.Combine(pdfTmp, "a.pdf");
            string pB = Path.Combine(pdfTmp, "b.pdf");
            string pM = Path.Combine(pdfTmp, "merged.pdf");
            File.WriteAllBytes(pA, BuildClassicSinglePagePdf("[0 0 1190.5512 841.8898]"));
            File.WriteAllBytes(pB, BuildClassicSinglePagePdf("[0 0 841.8898 595.2756]"));
            AutoCadPdfCombiner.MergePdfFiles([pA, pB], pM);
            var mergedSummary = CadX4ValidationHelper.ParsePdfMediaBoxMm(File.ReadAllBytes(pM));
            Require(mergedSummary.PageCount == 2 && mergedSummary.PageMediaBoxesMm.Count == 2, "merged PDF has 2 pages");
            Require(Math.Abs(mergedSummary.PageMediaBoxesMm[0].WidthMm - 420.0) < 0.1
                && Math.Abs(mergedSummary.PageMediaBoxesMm[1].WidthMm - 297.0) < 0.1,
                "merged PDF preserves distinct A3 & A4 page MediaBoxes");
        }
        finally
        {
            try { Directory.Delete(pdfTmp, true); } catch { }
        }

        // 4. Contract validation & fail-closed guards + strict JSON unknown-field rejection
        RequireThrowsCode(() => new AutoCadLayoutViewportOpDto { Op = "layout_lifecycle", SubAction = "delete", LayoutName = "Model" }.Validate(),
            "ERR_PROTECTED_LAYOUT", "cannot delete Model");
        RequireThrowsCode(() => new AutoCadLayoutViewportOpDto { Op = "layout_reorder_and_page_setup", LayoutName = "S-101", Orientation = "diagonal" }.Validate(),
            "ERR_INVALID_ORIENTATION", "bad orientation");
        RequireThrowsCode(() => new AutoCadLayoutViewportOpDto { Op = "change_space", LayoutName = "S-101", Direction = "diagonal", ViewportHandle = "1A", SourceHandles = ["1B"] }.Validate(),
            "ERR_INVALID_DIRECTION", "bad change_space direction");
        RequireThrowsCode(() => new AutoCadDocumentLifecycleRequest { Action = "named_view_manage", ViewAction = "save", ViewName = "V1" }.Validate(),
            "ERR_MISSING_VIEW_EXTENTS", "named_view_manage save requires extents");

        bool rejectedUnknown = false;
        try
        {
            JsonSerializer.Deserialize<AutoCadLayoutViewportPreviewRequest>("{\"instance_id\":\"i1\",\"operations\":[],\"bad\":1}", JsonFraming.DefaultOptions);
        }
        catch (JsonException) { rejectedUnknown = true; }
        Require(rejectedUnknown, "strict JSON rejects unknown field on preview request");

        // 5. End-to-end IPC dispatch through WorkerHost + NamedPipeBridgeServer for CapLayoutViewportPreview/Apply & named_view_manage
        string tmpDir = Path.Combine(Path.GetTempPath(), $"cemp_cadx4_test_{Guid.NewGuid():N}");
        Directory.CreateDirectory(tmpDir);
        try
        {
            string pipeName = $"cemp.test.cadx4.{Guid.NewGuid():N}";
            string nonceHex = "3344556677889900aabbccddeeff11223344556677889900aabbccddeeff1122";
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
                        WorkerProtocolConstants.CapDocumentLifecyclePreview,
                        WorkerProtocolConstants.CapLayoutViewportPreview,
                        WorkerProtocolConstants.CapLayoutViewportApply
                    ],
                    MaxFrameBytes = WorkerProtocolConstants.DefaultMaxFrameBytes
                })
            }, WorkerProtocolConstants.DefaultMaxFrameBytes));

            void WriteReq(string opId, string corrId, string capId, object payload)
            {
                inputSb.Append(JsonFraming.SerializeEnvelopeFrame(new WorkerMessageEnvelopeDto
                {
                    OperationId = opId,
                    CorrelationId = corrId,
                    Message = WorkerMessageDto.Create("operation_request", new VersionedOperationRequestDto
                    {
                        CapabilityId = capId,
                        Deadline = new OperationDeadlineDto { TimeoutMs = 5000, CancellationGraceMs = 500 },
                        Payload = JsonSerializer.SerializeToElement(payload, JsonFraming.DefaultOptions)
                    })
                }, WorkerProtocolConstants.DefaultMaxFrameBytes));
            }

            WriteReq("op-cx4-1", "corr-cx4-1", WorkerProtocolConstants.CapLayoutViewportPreview, new AutoCadLayoutViewportPreviewRequest
            {
                InstanceId = fake.InstanceId,
                DocumentId = "doc-1",
                Operations =
                [
                    new AutoCadLayoutViewportOpDto { Op = "layout_lifecycle", SubAction = "create", LayoutName = "S-101" },
                    new AutoCadLayoutViewportOpDto { Op = "viewport_create", LayoutName = "S-101", PaperCenterMm = [200, 140], PaperWidthMm = 300, PaperHeightMm = 200, ModelViewCenter = [10, 8], StandardScaleRatio = "1:50", Locked = true }
                ]
            });
            WriteReq("op-cx4-2", "corr-cx4-2", WorkerProtocolConstants.CapLayoutViewportApply, new AutoCadLayoutViewportApplyRequest
            {
                InstanceId = fake.InstanceId,
                DocumentId = "doc-1",
                ExpectedDrawingStateDigest = "testdigest123456",
                PreviewToken = "ptok.v1.mock_lv.sig",
                Approved = true,
                ApprovalReference = "CAD-X4-TEST",
                Operations = [new AutoCadLayoutViewportOpDto { Op = "layout_lifecycle", SubAction = "create", LayoutName = "S-101" }]
            });
            WriteReq("op-cx4-3", "corr-cx4-3", WorkerProtocolConstants.CapDocumentLifecyclePreview, new AutoCadDocumentLifecycleRequest
            {
                InstanceId = fake.InstanceId,
                DocumentId = "doc-1",
                Action = "named_view_manage",
                ViewAction = "save",
                ViewName = "GRID_A1_B4",
                ViewBbox = [0, 0, 20, 15]
            });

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
                if (lines.Length >= 4) break;
                await Task.Delay(25).ConfigureAwait(false);
            }
            Require(lines.Length >= 4, $"Expected >=4 output frames (handshake + 3 ops), got {lines.Length}; stderr={errWriter}; raw={Encoding.UTF8.GetString(outStream.ToArray())}");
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
