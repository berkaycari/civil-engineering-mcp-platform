using System.Globalization;
using System.Text.RegularExpressions;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.DocumentLifecycle;

public sealed class AuditMeasurementResult
{
    public bool Succeeded { get; init; }
    public string AuditStatus { get; init; } = "unavailable"; // "measured" | "unavailable" | "failed"
    public bool FixErrorsEnabled { get; init; }
    public int? ErrorsFound { get; init; }
    public int? ErrorsFixed { get; init; }
    public string EvidenceSource { get; init; } = "none";
    public string ParseStatus { get; init; } = "unavailable";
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
            Summary = Summary
        };
    }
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
            Summary = $"AutoCAD AUDIT failed (fixErrors={fixErrors}): {reason}"
        };
    }
}
