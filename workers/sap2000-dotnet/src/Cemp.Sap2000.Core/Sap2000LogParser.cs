using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

/// <summary>
/// Normalizes SAP2000 model paths (stripping Windows verbatim \\?\ prefixes) and parses
/// CSI SAP2000 solver .LOG output files with SHA-256 provenance.
/// </summary>
public static class Sap2000LogParser
{
    public static string NormalizeModelPath(string rawPath)
    {
        if (string.IsNullOrWhiteSpace(rawPath))
        {
            return rawPath;
        }
        var trimmed = rawPath.Trim();
        if (trimmed.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase))
        {
            return @"\\" + trimmed.Substring(8);
        }
        if (trimmed.StartsWith(@"\\?\", StringComparison.Ordinal))
        {
            return trimmed.Substring(4);
        }
        return trimmed;
    }

    public static Sap2000LogSummaryDto? ParseLogFile(string modelFile)
    {
        var normalized = NormalizeModelPath(modelFile);
        if (string.IsNullOrWhiteSpace(normalized))
        {
            return null;
        }

        var logUpper = Path.ChangeExtension(normalized, ".LOG");
        var logLower = Path.ChangeExtension(normalized, ".log");
        string? logPath = null;
        if (!string.IsNullOrEmpty(logUpper) && File.Exists(logUpper))
        {
            logPath = logUpper;
        }
        else if (!string.IsNullOrEmpty(logLower) && File.Exists(logLower))
        {
            logPath = logLower;
        }
        if (logPath is null)
        {
            return null;
        }

        byte[] bytes = File.ReadAllBytes(logPath);
        string sha256 = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();
        string text = Encoding.UTF8.GetString(bytes);
        return ParseLogText(text, NormalizeModelPath(logPath), sha256);
    }

    public static Sap2000LogSummaryDto ParseLogText(string logText, string? logFile, string? logSha256)
    {
        ulong? equilibriumEquations = null;
        ulong? negativeEigenvalues = null;
        var warnings = new List<string>();
        var errors = new List<string>();
        var mechanisms = new List<string>();

        using var reader = new StringReader(logText);
        string? rawLine;
        while ((rawLine = reader.ReadLine()) is not null)
        {
            var line = rawLine.Trim();
            if (line.Length == 0)
            {
                continue;
            }

            var upper = line.ToUpperInvariant();
            if (upper.Contains("NUMBER OF EQUILIBRIUM EQUATIONS", StringComparison.Ordinal))
            {
                var val = ParseFirstTrailingUInt64(line);
                if (val.HasValue)
                {
                    equilibriumEquations = val.Value;
                }
            }
            else if (upper.Contains("NUMBER OF NEGATIVE STIFFNESS EIGENVALUES", StringComparison.Ordinal)
                     || upper.Contains("NEGATIVE EIGENVALUE", StringComparison.Ordinal))
            {
                var val = ParseFirstTrailingUInt64(line);
                if (val.HasValue)
                {
                    negativeEigenvalues = val.Value;
                }
            }

            if (upper.Contains("* * * WARNING", StringComparison.Ordinal)
                || upper.StartsWith("WARNING", StringComparison.Ordinal))
            {
                warnings.Add(line);
            }
            else if ((upper.Contains("ZERO STIFFNESS", StringComparison.Ordinal)
                      && !upper.Contains("NON-ZERO STIFFNESS", StringComparison.Ordinal)
                      && !upper.Contains("NONZERO STIFFNESS", StringComparison.Ordinal))
                     || upper.Contains("LOST", StringComparison.Ordinal)
                     || upper.Contains("ILL-CONDITIONED", StringComparison.Ordinal)
                     || (upper.Contains("INSTABILITY", StringComparison.Ordinal)
                         && !upper.Contains("LIMITED INSTABILITY INFORMATION", StringComparison.Ordinal)))
            {
                warnings.Add(line);
                mechanisms.Add(line);
            }
            else if (upper.Contains("* * * ERROR", StringComparison.Ordinal)
                     || upper.StartsWith("ERROR", StringComparison.Ordinal)
                     || upper.Contains("ANALYSIS INCOMPLETE", StringComparison.Ordinal)
                     || upper.Contains("SOLUTION TERMINATED", StringComparison.Ordinal))
            {
                errors.Add(line);
            }
        }

        return new Sap2000LogSummaryDto
        {
            LogFile = logFile is null ? null : NormalizeModelPath(logFile),
            LogSha256 = logSha256,
            EquilibriumEquations = equilibriumEquations,
            NegativeEigenvalues = negativeEigenvalues,
            Warnings = warnings,
            Errors = errors,
            Mechanisms = mechanisms,
        };
    }

    private static ulong? ParseFirstTrailingUInt64(string line)
    {
        var idx = line.IndexOf('=');
        var slice = idx >= 0 ? line[(idx + 1)..] : line;
        var sb = new StringBuilder();
        foreach (char ch in slice)
        {
            if (char.IsAsciiDigit(ch))
            {
                sb.Append(ch);
            }
            else if (sb.Length > 0)
            {
                break;
            }
        }
        if (sb.Length > 0 && ulong.TryParse(sb.ToString(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var parsed))
        {
            return parsed;
        }
        return null;
    }
}
