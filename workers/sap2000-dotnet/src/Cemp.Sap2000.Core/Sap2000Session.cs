using System.Runtime.Versioning;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

public sealed class Sap2000BlockedException : Exception
{
    public string ErrorCode { get; }

    public Sap2000BlockedException(string errorCode, string message) : base(message)
    {
        ErrorCode = errorCode;
    }
}

public interface ISap2000Session
{
    bool IsMockMode { get; }
    Sap2000HealthResponse ProbeHealth(Sap2000HealthRequest request);
    Sap2000ModelInspectResponse InspectModel(Sap2000ModelInspectRequest request);
    Sap2000AnalysisResponse RunAnalysis(Sap2000AnalysisRequest request);
    Sap2000ResultsExtractResponse ExtractResults(Sap2000ResultsExtractRequest request);
}

public static class Sap2000UnitPresetMapper
{
    public static int ToEUnitsCode(string unitPreset) => unitPreset switch
    {
        "lb_in_f" => 1,
        "lb_ft_f" => 2,
        "kip_in_f" => 3,
        "kip_ft_f" => 4,
        "kn_mm_c" => 5,
        "kn_meter_c" => 6,
        "kgf_mm_c" => 7,
        "kgf_meter_c" => 8,
        "n_mm_c" => 9,
        "n_meter_c" => 10,
        "ton_mm_c" => 11,
        "ton_meter_c" => 12,
        "kn_cm_c" => 13,
        "kgf_cm_c" => 14,
        "n_cm_c" => 15,
        "ton_cm_c" => 16,
        _ => throw new InvalidOperationException($"Unsupported SAP2000 unit_preset '{unitPreset}'.")
    };

    public static string FromEUnitsCode(int code) => code switch
    {
        1 => "lb_in_f",
        2 => "lb_ft_f",
        3 => "kip_in_f",
        4 => "kip_ft_f",
        5 => "kn_mm_c",
        6 => "kn_meter_c",
        7 => "kgf_mm_c",
        8 => "kgf_meter_c",
        9 => "n_mm_c",
        10 => "n_meter_c",
        11 => "ton_mm_c",
        12 => "ton_meter_c",
        13 => "kn_cm_c",
        14 => "kgf_cm_c",
        15 => "n_cm_c",
        16 => "ton_cm_c",
        _ => throw new InvalidOperationException($"Unsupported SAP2000 eUnits code '{code}'.")
    };
}

/// <summary>
/// Isolates Windows STA COM discovery/dispatch for CSI.SAP2000.API.SapObject.
/// Fails closed with BLOCKED (SAP2000 not installed) when SAP2000 is absent.
/// </summary>
public sealed class StaComSap2000Session : ISap2000Session
{
    public const string Sap2000ProgId = "CSI.SAP2000.API.SapObject";

    public bool IsMockMode => false;

    public Sap2000HealthResponse ProbeHealth(Sap2000HealthRequest request)
    {
        var (installed, detail) = ProbeComProgId();
        return new Sap2000HealthResponse
        {
            WorkerId = Sap2000ProtocolConstants.WorkerId,
            Sap2000Installed = installed,
            ComProgId = Sap2000ProgId,
            Status = installed ? "available" : "BLOCKED",
            Detail = detail,
            IsMockData = false,
            VerificationLevel = "ContractVerified",
        };
    }

    public Sap2000ModelInspectResponse InspectModel(Sap2000ModelInspectRequest request)
    {
        _ = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        EnsureInstalledOrThrow();
        throw new Sap2000BlockedException(
            "SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED",
            "SAP2000 COM ProgID detected, but live interactive SAP2000 model execution requires an operator-attached session.");
    }

    public Sap2000AnalysisResponse RunAnalysis(Sap2000AnalysisRequest request)
    {
        EnsureInstalledOrThrow();
        throw new Sap2000BlockedException(
            "SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED",
            "SAP2000 COM ProgID detected, but live SAP2000 analysis execution requires an operator-attached session.");
    }

    public Sap2000ResultsExtractResponse ExtractResults(Sap2000ResultsExtractRequest request)
    {
        _ = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        EnsureInstalledOrThrow();
        throw new Sap2000BlockedException(
            "SAP2000_LIVE_AUTOMATION_UNIMPLEMENTED",
            "SAP2000 COM ProgID detected, but live SAP2000 result extraction requires an operator-attached session.");
    }

    private static void EnsureInstalledOrThrow()
    {
        var (installed, detail) = ProbeComProgId();
        if (!installed)
        {
            throw new Sap2000BlockedException("SAP2000_NOT_INSTALLED", detail);
        }
    }

    private static (bool Installed, string Detail) ProbeComProgId()
    {
        if (!OperatingSystem.IsWindows())
        {
            return (false, "BLOCKED (SAP2000 not installed): Windows STA COM is unavailable on non-Windows hosts.");
        }
        return ProbeWindowsComOnStaThread();
    }

    [SupportedOSPlatform("windows")]
    private static (bool Installed, string Detail) ProbeWindowsComOnStaThread()
    {
        var installed = false;
        var detail = $"BLOCKED (SAP2000 not installed): COM ProgID '{Sap2000ProgId}' not found.";
        var thread = new Thread(() =>
        {
            try
            {
                var comType = Type.GetTypeFromProgID(Sap2000ProgId, throwOnError: false);
                if (comType is not null)
                {
                    installed = true;
                    detail = $"SAP2000 COM ProgID '{Sap2000ProgId}' registered on Windows host.";
                }
            }
            catch (Exception ex)
            {
                installed = false;
                detail = $"BLOCKED (SAP2000 not installed): COM probe failed ({ex.Message}).";
            }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        thread.Join(TimeSpan.FromSeconds(5));
        return (installed, detail);
    }
}

/// <summary>
/// Deterministic offline mock session enabled ONLY when --allow-mock-host is explicitly passed.
/// Always marks responses with is_mock_data=true and verification_level="ContractVerified".
/// </summary>
public sealed class MockSap2000Session : ISap2000Session
{
    public bool IsMockMode => true;

    public Sap2000HealthResponse ProbeHealth(Sap2000HealthRequest request) => new()
    {
        WorkerId = Sap2000ProtocolConstants.WorkerId,
        Sap2000Installed = false,
        ComProgId = StaComSap2000Session.Sap2000ProgId,
        Status = "mock_offline_contract",
        Detail = "Mock SAP2000 host active (--allow-mock-host); live SAP2000 COM is not attached.",
        IsMockData = true,
        VerificationLevel = "ContractVerified",
    };

    public Sap2000ModelInspectResponse InspectModel(Sap2000ModelInspectRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        var eunits = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        return new Sap2000ModelInspectResponse
        {
            ModelFile = request.ModelFile,
            UnitPreset = request.UnitPreset,
            Sap2000EUnitsCode = eunits,
            JointCount = 12,
            FrameCount = 18,
            AreaCount = 4,
            LoadPatterns = ["DEAD", "LIVE", "EQX"],
            LoadCases = ["DEAD", "LIVE", "MODAL", "EQX"],
            LoadCombos = ["1.4DEAD", "1.2DEAD+1.6LIVE"],
            IsMockData = true,
            VerificationLevel = "ContractVerified",
        };
    }

    public Sap2000AnalysisResponse RunAnalysis(Sap2000AnalysisRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        var cases = request.LoadCases is { Count: > 0 }
            ? request.LoadCases
            : ["DEAD", "LIVE", "MODAL"];
        return new Sap2000AnalysisResponse
        {
            ModelFile = request.ModelFile,
            AnalysisStatus = request.DryRun ? "mock_preview_ready" : "mock_completed",
            CasesExecuted = cases,
            IsMockData = true,
            VerificationLevel = "ContractVerified",
        };
    }

    public Sap2000ResultsExtractResponse ExtractResults(Sap2000ResultsExtractRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        _ = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        var combo = request.LoadCombos is { Count: > 0 } ? request.LoadCombos[0] : "1.2DEAD+1.6LIVE";
        return new Sap2000ResultsExtractResponse
        {
            ModelFile = request.ModelFile,
            UnitSystem = "SI (kN, m, kNm)",
            JointDisplacements =
            [
                new Sap2000JointDisplacementDto("J-ROOF-1", combo, 0.0124, 0.0011, -0.0042),
                new Sap2000JointDisplacementDto("J-ROOF-2", combo, 0.0121, 0.0010, -0.0039),
            ],
            FrameForces =
            [
                new Sap2000FrameForceDto("C-101", combo, -1420.5, 42.3, 118.6),
                new Sap2000FrameForceDto("B-201", combo, -15.2, 88.4, 245.1),
            ],
            IsMockData = true,
            VerificationLevel = "ContractVerified",
        };
    }

    private static void ValidateModelFileName(string modelFile)
    {
        if (string.IsNullOrWhiteSpace(modelFile) || modelFile.Contains("..") || modelFile.Contains('\0'))
        {
            throw new InvalidOperationException($"Invalid SAP2000 model_file '{modelFile}'.");
        }
    }
}
