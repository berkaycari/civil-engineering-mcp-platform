using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.DocumentLifecycle;

public sealed class AuditArtifactBaseline
{
    public bool ExistedBefore { get; init; }
    public bool PreExistingMovedAside { get; init; }
    public long? SizeBefore { get; init; }
    public DateTime? LastWriteUtcBefore { get; init; }
    public string? Sha256Before { get; init; }
}

public sealed class AuditMeasurementResult
{
    public bool Succeeded { get; init; }
    public string AuditStatus { get; init; } = "unavailable"; // "measured" | "unavailable" | "failed"
    public bool FixErrorsEnabled { get; init; }
    public int? ErrorsFound { get; init; }
    public int? ErrorsFixed { get; init; }
    public string EvidenceSource { get; init; } = "none";
    public string ParseStatus { get; init; } = "unavailable";
    public string? AuditExecutionId { get; init; }
    public string? AuditStartedAtUtc { get; init; }
    public string? AuditCompletedAtUtc { get; init; }
    public string? AuditEvidenceSha256 { get; init; }
    public string? AuditEvidenceWriteTimeUtc { get; init; }
    public string? AuditFreshnessStatus { get; init; }
    public string Summary { get; init; } = string.Empty;

    public AutoCadDocumentApplyResponse ToResponse(string instanceId, string documentId)
    {
        return new AutoCadDocumentApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = documentId,
            Action = "audit",
            Succeeded = Succeeded,
            AuditStatus = AuditStatus,
            AuditFixErrorsEnabled = FixErrorsEnabled,
            AuditErrorsFound = ErrorsFound,
            AuditErrorsFixed = ErrorsFixed,
            AuditEvidenceSource = EvidenceSource,
            AuditParseStatus = ParseStatus,
            AuditExecutionId = AuditExecutionId,
            AuditStartedAtUtc = AuditStartedAtUtc,
            AuditCompletedAtUtc = AuditCompletedAtUtc,
            AuditEvidenceSha256 = AuditEvidenceSha256,
            AuditEvidenceWriteTimeUtc = AuditEvidenceWriteTimeUtc,
            AuditFreshnessStatus = AuditFreshnessStatus,
            Summary = Summary
        };
    }

    public AuditMeasurementResult WithProvenance(
        string? executionId,
        DateTime? startedAtUtc,
        DateTime? completedAtUtc,
        string? sha256,
        DateTime? writeTimeUtc,
        string freshnessStatus) => new()
        {
            Succeeded = Succeeded,
            AuditStatus = AuditStatus,
            FixErrorsEnabled = FixErrorsEnabled,
            ErrorsFound = ErrorsFound,
            ErrorsFixed = ErrorsFixed,
            EvidenceSource = EvidenceSource,
            ParseStatus = ParseStatus,
            AuditExecutionId = executionId ?? AuditExecutionId,
            AuditStartedAtUtc = startedAtUtc?.ToString("O") ?? AuditStartedAtUtc,
            AuditCompletedAtUtc = completedAtUtc?.ToString("O") ?? AuditCompletedAtUtc,
            AuditEvidenceSha256 = sha256 ?? AuditEvidenceSha256,
            AuditEvidenceWriteTimeUtc = writeTimeUtc?.ToString("O") ?? AuditEvidenceWriteTimeUtc,
            AuditFreshnessStatus = freshnessStatus,
            Summary = Summary
        };
}

public static partial class AuditResultHelper
{
    // Matches canonical AutoCAD AUDIT summary line:
    //   "Total errors found 0 fixed 0"
    //   "Total errors found 3 fixed 2"
    [GeneratedRegex(@"Total\s+errors\s+found\s+(\d+)\s+fixed\s+(\d+)", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex TotalErrorsRegex();

    // Matches alternate structured audit report lines:
    //   "Errors found: 2, Errors fixed: 1" or "2 errors found, 2 fixed"
    [GeneratedRegex(@"(\d+)\s+errors?\s+found[,;\s]+(\d+)\s+(?:errors?\s+)?fixed", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex AltErrorsRegex();

    public static AuditMeasurementResult ParseAuditOutput(
        string? rawOutput,
        bool fixErrors,
        string evidenceSource)
    {
        if (string.IsNullOrWhiteSpace(rawOutput))
        {
            return Unavailable(fixErrors, evidenceSource, "missing_output",
                $"Audit executed (fixErrors={fixErrors}), but audit output was empty; counts unavailable.");
        }

        var matches = TotalErrorsRegex().Matches(rawOutput);
        if (matches.Count == 0)
        {
            matches = AltErrorsRegex().Matches(rawOutput);
        }

        if (matches.Count == 0)
        {
            return Unavailable(fixErrors, evidenceSource, "malformed_or_unrecognized_output",
                $"Audit executed (fixErrors={fixErrors}), but aggregate counts could not be parsed from '{evidenceSource}'.");
        }

        if (matches.Count > 1)
        {
            // Multiple summary lines: check if they agree or are ambiguous; use last ONLY if unambiguous?
            // Safer: reject ambiguous multi-summary output if counts differ.
            var parsedSet = new HashSet<(int, int)>();
            foreach (Match m in matches)
            {
                if (int.TryParse(m.Groups[1].Value, NumberStyles.None, CultureInfo.InvariantCulture, out int f)
                    && int.TryParse(m.Groups[2].Value, NumberStyles.None, CultureInfo.InvariantCulture, out int x))
                {
                    parsedSet.Add((f, x));
                }
            }
            if (parsedSet.Count != 1)
            {
                return Unavailable(fixErrors, evidenceSource, "ambiguous_multiple_summaries",
                    $"Audit executed (fixErrors={fixErrors}), but multiple conflicting summaries were found in '{evidenceSource}'.");
            }
        }

        Match match = matches[^1];
        if (!int.TryParse(match.Groups[1].Value, NumberStyles.None, CultureInfo.InvariantCulture, out int found)
            || !int.TryParse(match.Groups[2].Value, NumberStyles.None, CultureInfo.InvariantCulture, out int fixedCount)
            || found < 0
            || fixedCount < 0)
        {
            return Unavailable(fixErrors, evidenceSource, "invalid_numeric_counts",
                $"Audit executed (fixErrors={fixErrors}), but parsed counts were invalid.");
        }

        if (fixedCount > found)
        {
            return Unavailable(fixErrors, evidenceSource, "inconsistent_fixed_gt_found",
                $"Audit output reported fixed ({fixedCount}) > found ({found}); rejecting malformed counts.");
        }

        if (!fixErrors && fixedCount > 0)
        {
            return Unavailable(fixErrors, evidenceSource, "inconsistent_fix_disabled",
                $"Audit output reported fixed ({fixedCount}) while fix_errors=false; rejecting malformed counts.");
        }

        return new AuditMeasurementResult
        {
            Succeeded = true,
            AuditStatus = "measured",
            FixErrorsEnabled = fixErrors,
            ErrorsFound = found,
            ErrorsFixed = fixedCount,
            EvidenceSource = evidenceSource,
            ParseStatus = "parsed",
            Summary = $"Measured AutoCAD AUDIT (fixErrors={fixErrors}): found={found}, fixed={fixedCount} via {evidenceSource}."
        };
    }

    public static AuditMeasurementResult Unavailable(
        bool fixErrors,
        string evidenceSource,
        string parseStatus,
        string summary)
    {
        return new AuditMeasurementResult
        {
            Succeeded = true,
            AuditStatus = "unavailable",
            FixErrorsEnabled = fixErrors,
            ErrorsFound = null,
            ErrorsFixed = null,
            EvidenceSource = evidenceSource,
            ParseStatus = parseStatus,
            Summary = summary
        };
    }

    public static AuditMeasurementResult Failed(bool fixErrors, string reason)
    {
        return new AuditMeasurementResult
        {
            Succeeded = false,
            AuditStatus = "failed",
            FixErrorsEnabled = fixErrors,
            ErrorsFound = null,
            ErrorsFixed = null,
            EvidenceSource = "none",
            ParseStatus = "execution_failed",
            AuditFreshnessStatus = "execution_failed",
            Summary = $"AutoCAD AUDIT failed (fixErrors={fixErrors}): {reason}"
        };
    }

    public static AuditMeasurementResult EvaluateCandidateArtifact(
        string executionId,
        DateTime startedAtUtc,
        DateTime completedAtUtc,
        bool fixErrors,
        AuditArtifactBaseline baseline,
        bool candidateExists,
        byte[]? candidateBytes,
        DateTime? candidateWriteUtc,
        int candidateArtifactCount = 1,
        string evidenceSource = "autocad_adt_file")
    {
        DateTime startUtc = startedAtUtc.ToUniversalTime();
        DateTime endUtc = completedAtUtc.ToUniversalTime();
        // Allow bounded filesystem timestamp skew (-2s before start, +5s after end).
        DateTime windowMin = startUtc.AddSeconds(-2);
        DateTime windowMax = endUtc.AddSeconds(5);

        if (candidateArtifactCount > 1)
        {
            return Unavailable(
                fixErrors,
                evidenceSource,
                "ambiguous_multiple_artifacts",
                $"Audit executed (id={executionId}), but {candidateArtifactCount} candidate audit artifacts matched in execution window; rejecting ambiguous evidence.")
                .WithProvenance(executionId, startUtc, endUtc, null, candidateWriteUtc, "ambiguous_multiple_artifacts");
        }

        if (!candidateExists || candidateBytes is null || candidateBytes.Length == 0 || !candidateWriteUtc.HasValue)
        {
            return Unavailable(
                fixErrors,
                evidenceSource,
                "missing_adt_artifact",
                $"Audit executed (id={executionId}), but no non-empty '{evidenceSource}' artifact was produced during this execution.")
                .WithProvenance(executionId, startUtc, endUtc, null, null, "missing_adt_artifact");
        }

        DateTime writeUtc = candidateWriteUtc.Value.ToUniversalTime();
        string sha256 = ArtifactTransportHelper.ComputeBytesSha256Hex(candidateBytes);

        if (baseline.ExistedBefore && !baseline.PreExistingMovedAside)
        {
            if (baseline.LastWriteUtcBefore.HasValue && writeUtc <= baseline.LastWriteUtcBefore.Value.ToUniversalTime())
            {
                return Unavailable(
                    fixErrors,
                    evidenceSource,
                    "stale_preexisting_artifact",
                    $"Audit artifact timestamp ({writeUtc:O}) is not newer than pre-existing baseline ({baseline.LastWriteUtcBefore.Value:O}); rejecting stale evidence.")
                    .WithProvenance(executionId, startUtc, endUtc, sha256, writeUtc, "stale_preexisting_artifact");
            }
            if (!string.IsNullOrWhiteSpace(baseline.Sha256Before)
                && string.Equals(baseline.Sha256Before, sha256, StringComparison.OrdinalIgnoreCase))
            {
                return Unavailable(
                    fixErrors,
                    evidenceSource,
                    "stale_preexisting_artifact",
                    "Audit artifact remained byte-identical to an unmoved pre-existing file; rejecting unverified stale evidence.")
                    .WithProvenance(executionId, startUtc, endUtc, sha256, writeUtc, "stale_preexisting_artifact");
            }
        }

        if (writeUtc < windowMin || writeUtc > windowMax)
        {
            return Unavailable(
                fixErrors,
                evidenceSource,
                "timestamp_outside_execution_window",
                $"Audit artifact write time ({writeUtc:O}) falls outside current execution window [{windowMin:O} .. {windowMax:O}]; rejecting stale/foreign artifact.")
                .WithProvenance(executionId, startUtc, endUtc, sha256, writeUtc, "timestamp_outside_execution_window");
        }

        string text = Encoding.UTF8.GetString(candidateBytes);
        AuditMeasurementResult parsed = ParseAuditOutput(text, fixErrors, evidenceSource);
        if (parsed.AuditStatus == "measured")
        {
            return parsed.WithProvenance(executionId, startUtc, endUtc, sha256, writeUtc, "verified_fresh");
        }

        return Unavailable(
            fixErrors,
            evidenceSource,
            parsed.ParseStatus,
            parsed.Summary)
            .WithProvenance(executionId, startUtc, endUtc, sha256, writeUtc, "unparseable_audit_summary");
    }
}
