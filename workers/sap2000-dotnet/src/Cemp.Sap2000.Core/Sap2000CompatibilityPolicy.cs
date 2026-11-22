using System.Globalization;
using System.Runtime.InteropServices;

namespace Cemp.Sap2000.Core;

public enum Sap2000CompatibilityStatus
{
    VERIFIED,
    SUPPORTED,
    UNVERIFIED,
    UNSUPPORTED,
    BLOCKED,
}

public sealed record Sap2000CompatibilityReport(
    Sap2000CompatibilityStatus Status,
    string Detail,
    bool IsRemoteApiDisabledInV26,
    string VerifiedProductPrefix,
    double MinimumOapiVersion);

/// <summary>
/// Centralizes CSI SAP2000 version, OAPI version, OS/arch, and Remote API compatibility rules.
/// </summary>
public static class Sap2000CompatibilityPolicy
{
    public const string VerifiedProductPrefix = "26.2.";
    public const string SupportedMajorPrefix = "26.";
    public const double MinimumOapiVersion = 2.006;

    public static Sap2000CompatibilityReport Evaluate(
        bool isWindows,
        Architecture architecture,
        bool sap2000Installed,
        string? productVersion,
        double? oapiVersion)
    {
        if (!isWindows || architecture != Architecture.X64)
        {
            return new Sap2000CompatibilityReport(
                Sap2000CompatibilityStatus.UNSUPPORTED,
                $"CSI SAP2000 COM requires Windows x64 (detected {RuntimeInformation.OSDescription}, {architecture}).",
                IsRemoteApiDisabledInV26: true,
                VerifiedProductPrefix,
                MinimumOapiVersion);
        }

        if (!sap2000Installed)
        {
            return new Sap2000CompatibilityReport(
                Sap2000CompatibilityStatus.BLOCKED,
                "CSI SAP2000 is not installed or COM ProgID is not registered.",
                IsRemoteApiDisabledInV26: true,
                VerifiedProductPrefix,
                MinimumOapiVersion);
        }

        if (oapiVersion is < MinimumOapiVersion)
        {
            return new Sap2000CompatibilityReport(
                Sap2000CompatibilityStatus.UNSUPPORTED,
                $"CSI OAPI version {oapiVersion.Value.ToString("F3", CultureInfo.InvariantCulture)} is below required minimum {MinimumOapiVersion.ToString("F3", CultureInfo.InvariantCulture)}.",
                IsRemoteApiDisabledInV26: true,
                VerifiedProductPrefix,
                MinimumOapiVersion);
        }

        if (!string.IsNullOrWhiteSpace(productVersion))
        {
            var trimmed = productVersion.Trim();
            if (trimmed.StartsWith(VerifiedProductPrefix, StringComparison.Ordinal))
            {
                return new Sap2000CompatibilityReport(
                    Sap2000CompatibilityStatus.VERIFIED,
                    $"SAP2000 {trimmed} (OAPI {oapiVersion?.ToString("F3", CultureInfo.InvariantCulture) ?? "unprobed"}) matches verified v26.2 baseline (Remote API disabled in v26+).",
                    IsRemoteApiDisabledInV26: true,
                    VerifiedProductPrefix,
                    MinimumOapiVersion);
            }

            if (trimmed.StartsWith(SupportedMajorPrefix, StringComparison.Ordinal))
            {
                return new Sap2000CompatibilityReport(
                    Sap2000CompatibilityStatus.SUPPORTED,
                    $"SAP2000 {trimmed} is in supported v26 family (untested minor build).",
                    IsRemoteApiDisabledInV26: true,
                    VerifiedProductPrefix,
                    MinimumOapiVersion);
            }

            return new Sap2000CompatibilityReport(
                Sap2000CompatibilityStatus.UNVERIFIED,
                $"SAP2000 {trimmed} is outside verified v26.2 baseline.",
                IsRemoteApiDisabledInV26: true,
                VerifiedProductPrefix,
                MinimumOapiVersion);
        }

        if (oapiVersion is >= MinimumOapiVersion)
        {
            return new Sap2000CompatibilityReport(
                Sap2000CompatibilityStatus.VERIFIED,
                $"CSI OAPI {oapiVersion:F3} verified via SAP2000v1.Helper.",
                IsRemoteApiDisabledInV26: true,
                VerifiedProductPrefix,
                MinimumOapiVersion);
        }

        return new Sap2000CompatibilityReport(
            Sap2000CompatibilityStatus.UNVERIFIED,
            "SAP2000 COM ProgID detected, but product and OAPI versions have not been verified yet.",
            IsRemoteApiDisabledInV26: true,
            VerifiedProductPrefix,
            MinimumOapiVersion);
    }

    /// <summary>
    /// Nonlinear static / direct-integration capabilities require CSI SAP2000 Advanced or Ultimate license tiers.
    /// Fails closed (returns false) for Basic, Plus, or unknown license tiers.
    /// </summary>
    public static bool SupportsNonlinearAnalysis(string? programLevel)
    {
        if (string.IsNullOrWhiteSpace(programLevel))
        {
            return false;
        }
        var trimmed = programLevel.Trim();
        return string.Equals(trimmed, "Advanced", StringComparison.OrdinalIgnoreCase)
            || string.Equals(trimmed, "Ultimate", StringComparison.OrdinalIgnoreCase);
    }
}
