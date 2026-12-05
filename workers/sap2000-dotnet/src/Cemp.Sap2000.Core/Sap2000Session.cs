using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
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

public enum Sap2000SessionOwnership
{
    None,
    AttachedUserOwned,
    CempLaunchedOwned,
}

public interface ISap2000Session
{
    bool IsMockMode { get; }
    Sap2000HealthResponse ProbeHealth(Sap2000HealthRequest request);
    Sap2000ModelInspectResponse InspectModel(Sap2000ModelInspectRequest request);
    Sap2000AnalysisResponse RunAnalysis(Sap2000AnalysisRequest request);
    Sap2000AnalysisReconcileResponse ReconcileAnalysis(Sap2000AnalysisReconcileRequest request);
    Sap2000ResultsExtractResponse ExtractResults(Sap2000ResultsExtractRequest request);
    Sap2000ModelApplyResponse ApplyModel(Sap2000ModelApplyRequest request);
    Sap2000TableQueryIpcResponse QueryTable(Sap2000TableQueryIpcRequest request);
    Sap2000PreservingEditIpcResponse ApplyPreservingEdit(Sap2000PreservingEditIpcRequest request);
    Sap2000DesignRunIpcResponse RunDesign(Sap2000DesignRunIpcRequest request);
    Sap2000VariantRunIpcResponse RunVariants(Sap2000VariantRunIpcRequest request);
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
/// Evaluates strict SessionOwnership exit rules without touching COM.
/// CEMP must NEVER call ApplicationExit() on AttachedUserOwned or None sessions.
/// </summary>
public static class Sap2000OwnershipGuard
{
    public static bool ShouldCallApplicationExit(Sap2000SessionOwnership ownership) =>
        ownership == Sap2000SessionOwnership.CempLaunchedOwned;
}

/// <summary>
/// Persistent STA-isolated COM session for CSI SAP2000 v26+ (SAP2000v1.dll / .NET Standard 2.0).
/// All COM objects are created, invoked, and released exclusively on the internal <see cref="StaDispatcher"/>.
/// </summary>
public sealed class StaComSap2000Session : ISap2000Session, IDisposable
{
    public const string Sap2000ProgId = Sap2000AssemblyLoader.Sap2000ProgId;
    private readonly StaDispatcher _sta = new();
    private Sap2000ApiBinding? _ownedBinding;
    private object? _ownedHelper;
    private object? _ownedSapObj;
    private string? _ownedModelPath;
    private string? _ownedModelSha;
    private HashSet<int>? _ownedPreLaunchPids;

    public bool IsMockMode => false;

    public Sap2000HealthResponse ProbeHealth(Sap2000HealthRequest request)
    {
        if (!OperatingSystem.IsWindows())
        {
            var report = Sap2000CompatibilityPolicy.Evaluate(
                isWindows: false,
                RuntimeInformation.OSArchitecture,
                sap2000Installed: false,
                productVersion: null,
                oapiVersion: null);
            return new Sap2000HealthResponse
            {
                WorkerId = Sap2000ProtocolConstants.WorkerId,
                Sap2000Installed = false,
                ComProgId = Sap2000ProgId,
                Status = "BLOCKED",
                Detail = report.Detail,
                IsMockData = false,
                VerificationLevel = "ContractVerified",
                CompatibilityStatus = report.Status.ToString(),
                SessionOwnership = nameof(Sap2000SessionOwnership.None),
                RunningProcessCount = 0,
            };
        }

        return _sta.Invoke(() =>
            OperatingSystem.IsWindows()
                ? ProbeHealthOnSta(request)
                : throw new PlatformNotSupportedException());
    }

    public Sap2000ModelInspectResponse InspectModel(Sap2000ModelInspectRequest request)
    {
        var eunits = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);

        if (!OperatingSystem.IsWindows())
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                "BLOCKED (SAP2000 not installed): Windows STA COM is unavailable on non-Windows hosts.");
        }

        return _sta.Invoke(() =>
            OperatingSystem.IsWindows()
                ? InspectModelOnSta(request, eunits)
                : throw new PlatformNotSupportedException());
    }

    public Sap2000AnalysisResponse RunAnalysis(Sap2000AnalysisRequest request)
    {
        if (!OperatingSystem.IsWindows())
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                "BLOCKED (SAP2000 not installed): Windows STA COM is unavailable on non-Windows hosts.");
        }

        return _sta.Invoke(() =>
            OperatingSystem.IsWindows()
                ? RunAnalysisOnSta(request)
                : throw new PlatformNotSupportedException());
    }

    public Sap2000AnalysisReconcileResponse ReconcileAnalysis(Sap2000AnalysisReconcileRequest request)
    {
        if (!OperatingSystem.IsWindows())
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                "BLOCKED (SAP2000 not installed): Windows STA COM is unavailable on non-Windows hosts.");
        }

        return _sta.Invoke(() =>
            OperatingSystem.IsWindows()
                ? ReconcileAnalysisOnSta(request)
                : throw new PlatformNotSupportedException());
    }

    public Sap2000ResultsExtractResponse ExtractResults(Sap2000ResultsExtractRequest request)
    {
        var eunits = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        if (!OperatingSystem.IsWindows())
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                "BLOCKED (SAP2000 not installed): Windows STA COM is unavailable on non-Windows hosts.");
        }

        return _sta.Invoke(() =>
            OperatingSystem.IsWindows()
                ? ExtractResultsOnSta(request, eunits)
                : throw new PlatformNotSupportedException());
    }

    public Sap2000ModelApplyResponse ApplyModel(Sap2000ModelApplyRequest request)
    {
        if (!OperatingSystem.IsWindows())
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                "BLOCKED (SAP2000 not installed): Windows STA COM is unavailable on non-Windows hosts.");
        }

        return _sta.Invoke(() =>
            OperatingSystem.IsWindows()
                ? ApplyModelOnSta(request)
                : throw new PlatformNotSupportedException());
    }

    [SupportedOSPlatform("windows")]
    private Sap2000HealthResponse ProbeHealthOnSta(Sap2000HealthRequest request)
    {
        _sta.AssertOnStaThread();

        var progIdRegistered = Type.GetTypeFromProgID(Sap2000ProgId, throwOnError: false) is not null;
        var (exePath, exeVersion, dllPath) = Sap2000AssemblyLoader.DiscoverInstallation();
        var runningProcesses = Process.GetProcessesByName("SAP2000");
        var runningCount = runningProcesses.Length;
        string? processStartUtc = TryGetProcessStartUtc(runningProcesses, request.ProcessId);
        foreach (var p in runningProcesses)
        {
            p.Dispose();
        }

        var installed = progIdRegistered || (exePath is not null && File.Exists(exePath));
        if (!installed)
        {
            var blockedReport = Sap2000CompatibilityPolicy.Evaluate(
                isWindows: true,
                RuntimeInformation.OSArchitecture,
                sap2000Installed: false,
                productVersion: null,
                oapiVersion: null);
            return new Sap2000HealthResponse
            {
                WorkerId = Sap2000ProtocolConstants.WorkerId,
                Sap2000Installed = false,
                ComProgId = Sap2000ProgId,
                Status = "BLOCKED",
                Detail = $"BLOCKED (SAP2000 not installed): COM ProgID '{Sap2000ProgId}' not found.",
                IsMockData = false,
                VerificationLevel = "ContractVerified",
                CompatibilityStatus = blockedReport.Status.ToString(),
                SessionOwnership = nameof(Sap2000SessionOwnership.None),
                RunningProcessCount = runningCount,
            };
        }

        double? oapiVersion = null;
        string? programLevel = null;
        string? activeModelFile = null;
        var ownership = Sap2000SessionOwnership.None;
        var notes = new List<string>();

        if (request.IncludeComProbe && request.VerifyOapiVersion && dllPath is not null)
        {
            object? helper = null;
            try
            {
                var binding = Sap2000AssemblyLoader.LoadOrGetBinding(dllPath);
                helper = Activator.CreateInstance(binding.HelperClass)
                    ?? throw new InvalidOperationException("Failed to instantiate SAP2000v1.Helper.");
                if (Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetOAPIVersionNumber") is double ver)
                {
                    oapiVersion = ver;
                    notes.Add($"OAPI {ver.ToString("F3", CultureInfo.InvariantCulture)}");
                }

                if (request.AttachToRunning)
                {
                    object? sapObj = null;
                    object? sapModel = null;
                    try
                    {
                        sapObj = request.ProcessId is int pid
                            ? Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetObjectProcess", Sap2000ProgId, pid)
                            : Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetObject", Sap2000ProgId);

                        if (sapObj is not null)
                        {
                            ownership = Sap2000SessionOwnership.AttachedUserOwned;
                            sapModel = binding.OapiInterface.GetProperty("SapModel")?.GetValue(sapObj);
                            if (sapModel is not null)
                            {
                                var infoArgs = new object?[] { "", "", "" };
                                if (Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetProgramInfo", infoArgs) is int rc && rc == 0)
                                {
                                    programLevel = (infoArgs[2] as string)?.Trim();
                                }
                                activeModelFile = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetModelFilename", true) as string;
                            }
                            notes.Add("attached read-only to running SAP2000");
                        }
                        else
                        {
                            notes.Add(runningCount > 0
                                ? "running SAP2000 process did not expose a COM ROT object (GetObject returned null)"
                                : "no running SAP2000 instance to attach");
                        }
                    }
                    finally
                    {
                        Sap2000AssemblyLoader.SafeFinalReleaseComObject(sapModel);
                        Sap2000AssemblyLoader.SafeFinalReleaseComObject(sapObj);
                    }
                }
            }
            catch (Exception ex)
            {
                notes.Add($"OAPI probe warning: {ex.Message}");
            }
            finally
            {
                Sap2000AssemblyLoader.SafeFinalReleaseComObject(helper);
            }
        }

        var compat = Sap2000CompatibilityPolicy.Evaluate(
            isWindows: true,
            RuntimeInformation.OSArchitecture,
            sap2000Installed: true,
            productVersion: exeVersion,
            oapiVersion: oapiVersion);

        var detailPrefix = exePath is not null
            ? $"SAP2000 ({exeVersion ?? "unknown"}) detected at '{exePath}'"
            : $"SAP2000 COM ProgID '{Sap2000ProgId}' registered on Windows host";
        var detail = notes.Count > 0
            ? $"{detailPrefix}; {string.Join("; ", notes)}."
            : $"{detailPrefix}.";

        return new Sap2000HealthResponse
        {
            WorkerId = Sap2000ProtocolConstants.WorkerId,
            Sap2000Installed = true,
            ComProgId = Sap2000ProgId,
            Status = compat.Status is Sap2000CompatibilityStatus.UNSUPPORTED or Sap2000CompatibilityStatus.BLOCKED
                ? "BLOCKED"
                : "available",
            Detail = detail,
            IsMockData = false,
            VerificationLevel = "ContractVerified",
            Sap2000ExePath = exePath,
            Sap2000Version = exeVersion,
            OapiVersion = oapiVersion,
            ProgramLevel = programLevel,
            SessionOwnership = ownership.ToString(),
            CompatibilityStatus = compat.Status.ToString(),
            RunningProcessCount = runningCount,
            ActiveModelFile = activeModelFile,
            ProcessStartUtc = processStartUtc,
            SessionQuarantined = false,
            StateRestored = true,
        };
    }

    private static string? TryGetProcessStartUtc(Process[] processes, int? targetPid)
    {
        foreach (var p in processes)
        {
            if (targetPid is int pid && p.Id != pid)
            {
                continue;
            }
            try
            {
                return p.StartTime.ToUniversalTime().ToString("O", CultureInfo.InvariantCulture);
            }
            catch
            {
                // Access denied or exited process; return null cleanly.
            }
        }
        return null;
    }

    [SupportedOSPlatform("windows")]
    private Sap2000ModelInspectResponse InspectModelOnSta(Sap2000ModelInspectRequest request, int requestedEUnits)
    {
        _sta.AssertOnStaThread();

        var (exePath, exeVersion, dllPath) = Sap2000AssemblyLoader.DiscoverInstallation();
        var progIdRegistered = Type.GetTypeFromProgID(Sap2000ProgId, throwOnError: false) is not null;
        if (!progIdRegistered && (exePath is null || !File.Exists(exePath)))
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                $"BLOCKED (SAP2000 not installed): COM ProgID '{Sap2000ProgId}' not found.");
        }

        if (dllPath is null || !File.Exists(dllPath))
        {
            throw new Sap2000BlockedException(
                "SAP2000_API_ASSEMBLY_MISSING",
                "SAP2000 executable detected, but SAP2000v1.dll was not found beside it.");
        }

        if (!request.AttachToRunning)
        {
            if (string.IsNullOrWhiteSpace(request.ModelFile) || request.ModelFile.Contains('\0'))
            {
                throw new InvalidOperationException("Invalid model_file path.");
            }
            if (!Path.IsPathRooted(request.ModelFile) && request.ModelFile.Contains(".."))
            {
                throw new InvalidOperationException($"Path traversal is not allowed in model_file '{request.ModelFile}'.");
            }
            if (!File.Exists(request.ModelFile))
            {
                throw new Sap2000BlockedException(
                    "SAP2000_MODEL_FILE_NOT_FOUND",
                    $"SAP2000 model file '{request.ModelFile}' does not exist on disk.");
            }
        }

        var binding = Sap2000AssemblyLoader.LoadOrGetBinding(dllPath);
        object? helper = null;
        object? sapObj = null;
        object? sapModel = null;
        object? fileObj = null;
        object? pointObj = null;
        object? frameObj = null;
        object? areaObj = null;
        var ownership = Sap2000SessionOwnership.None;
        HashSet<int>? preLaunchPids = null;

        try
        {
            helper = Activator.CreateInstance(binding.HelperClass)
                ?? throw new InvalidOperationException("Failed to instantiate SAP2000v1.Helper.");
            var oapiVersion = Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetOAPIVersionNumber") as double?;

            var compat = Sap2000CompatibilityPolicy.Evaluate(
                isWindows: true,
                RuntimeInformation.OSArchitecture,
                sap2000Installed: true,
                productVersion: exeVersion,
                oapiVersion: oapiVersion);
            if (compat.Status is Sap2000CompatibilityStatus.UNSUPPORTED or Sap2000CompatibilityStatus.BLOCKED)
            {
                throw new Sap2000BlockedException("SAP2000_UNSUPPORTED_VERSION", compat.Detail);
            }

            if (request.AttachToRunning)
            {
                sapObj = request.ProcessId is int pid
                    ? Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetObjectProcess", Sap2000ProgId, pid)
                    : Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetObject", Sap2000ProgId);
                if (sapObj is null)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_ATTACH_FAILED",
                        "No attachable running SAP2000 COM ROT instance was found.");
                }
                ownership = Sap2000SessionOwnership.AttachedUserOwned;
            }
            else
            {
                if (exePath is null)
                {
                    throw new Sap2000BlockedException("SAP2000_NOT_INSTALLED", "SAP2000.exe path could not be resolved.");
                }
                preLaunchPids = Process.GetProcessesByName("SAP2000").Select(p => p.Id).ToHashSet();
                sapObj = Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "CreateObject", exePath)
                    ?? throw new Sap2000BlockedException("SAP2000_LAUNCH_FAILED", $"CreateObject('{exePath}') returned null.");
                ownership = Sap2000SessionOwnership.CempLaunchedOwned;

                var unitsVal = Enum.ToObject(binding.UnitsEnum, requestedEUnits);
                Sap2000AssemblyLoader.InvokeIntReturn(binding.OapiInterface, sapObj, "ApplicationStart", unitsVal, false, "");
            }

            sapModel = binding.OapiInterface.GetProperty("SapModel")?.GetValue(sapObj)
                ?? throw new InvalidOperationException("cOAPI.SapModel returned null.");

            var fullModelPathForHash = !request.AttachToRunning
                ? Sap2000LogParser.NormalizeModelPath(Path.GetFullPath(request.ModelFile))
                : null;
            var sdbShaBefore = Sap2000ModelInspector.TryComputeFileSha256(fullModelPathForHash);

            if (ownership == Sap2000SessionOwnership.CempLaunchedOwned)
            {
                var fullModelPath = Sap2000LogParser.NormalizeModelPath(Path.GetFullPath(request.ModelFile));
                fileObj = binding.SapModelInterface.GetProperty("File")?.GetValue(sapModel)
                    ?? throw new InvalidOperationException("cSapModel.File returned null.");
                Sap2000AssemblyLoader.InvokeIntReturn(binding.FileInterface, fileObj, "OpenFile", fullModelPath);

                var unitsVal = Enum.ToObject(binding.UnitsEnum, requestedEUnits);
                Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "SetPresentUnits", unitsVal);
            }

            var infoArgs = new object?[] { "", "", "" };
            string? programName = null;
            string? programVersion = null;
            string? programLevel = null;
            if (Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetProgramInfo", infoArgs) is int infoRc && infoRc == 0)
            {
                programName = (infoArgs[0] as string)?.Trim();
                programVersion = (infoArgs[1] as string)?.Trim();
                programLevel = (infoArgs[2] as string)?.Trim();
            }

            var rawModelPath = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetModelFilename", true) as string
                ?? request.ModelFile;
            var modelPath = Sap2000LogParser.NormalizeModelPath(rawModelPath);
            var dbUnits = Convert.ToInt32(Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetDatabaseUnits"));
            var presentUnits = Convert.ToInt32(Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetPresentUnits"));
            var isLocked = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetModelIsLocked") as bool?;
            var coordSys = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetPresentCoordSystem") as string ?? "GLOBAL";

            var (jointCount, frameCount, areaCount, linkCount, restraintCount) =
                Sap2000ModelInspector.ExtractSummaryCounts(binding, sapModel);

            Sap2000ExtractedSnapshot? snapshot = null;
            if (request.IncludeModelData)
            {
                snapshot = Sap2000ModelInspector.Extract(binding, sapModel, dbUnits, presentUnits, coordSys);
                var snapRestraints = snapshot.Joints.Count(j => j.Restraint.Any(r => r));
                if (jointCount != snapshot.Joints.Count
                    || frameCount != snapshot.Frames.Count
                    || areaCount != snapshot.Areas.Count
                    || linkCount != snapshot.Links.Count
                    || restraintCount != snapRestraints)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_INSPECT_COUNT_MISMATCH",
                        $"Inspect summary counts ({jointCount}/{frameCount}/{areaCount}/{linkCount}/{restraintCount}) disagree with full OAPI readback ({snapshot.Joints.Count}/{snapshot.Frames.Count}/{snapshot.Areas.Count}/{snapshot.Links.Count}/{snapRestraints}).");
                }
            }

            var sdbShaAfter = Sap2000ModelInspector.TryComputeFileSha256(fullModelPathForHash);
            var verifiedUnitsAfter = Convert.ToInt32(Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetPresentUnits"));
            var stateRestored = ownership != Sap2000SessionOwnership.AttachedUserOwned || verifiedUnitsAfter == presentUnits;

            return new Sap2000ModelInspectResponse
            {
                ModelFile = modelPath,
                UnitPreset = request.UnitPreset,
                Sap2000EUnitsCode = presentUnits,
                JointCount = jointCount,
                FrameCount = frameCount,
                AreaCount = areaCount,
                LinkCount = linkCount,
                RestraintCount = restraintCount,
                LoadPatterns = snapshot?.LoadPatterns.Select(p => p.Name).ToList() ?? [],
                LoadCases = snapshot?.LoadCases.Select(c => c.Name).ToList() ?? [],
                LoadCombos = snapshot?.LoadCombos.Select(c => c.Name).ToList() ?? [],
                IsMockData = false,
                VerificationLevel = "ApiSuccess",
                ProgramName = programName,
                ProgramVersion = programVersion,
                ProgramLevel = programLevel,
                OapiVersion = oapiVersion,
                SessionOwnership = ownership.ToString(),
                DatabaseEUnitsCode = dbUnits,
                PresentEUnitsCode = presentUnits,
                IsLocked = isLocked,
                CoordSystem = coordSys,
                SdbSha256Before = sdbShaBefore,
                SdbSha256After = sdbShaAfter,
                ModelSnapshot = snapshot,
                SessionQuarantined = !stateRestored,
                StateRestored = stateRestored,
            };
        }
        finally
        {
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(areaObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(frameObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(pointObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(fileObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(sapModel);

            if (sapObj is not null && Sap2000OwnershipGuard.ShouldCallApplicationExit(ownership))
            {
                try
                {
                    Sap2000AssemblyLoader.InvokeMethod(binding.OapiInterface, sapObj, "ApplicationExit", false);
                }
                catch
                {
                    // Best-effort exit on CEMP-owned scratch instance.
                }
            }
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(sapObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(helper);

            if (preLaunchPids is not null && Sap2000OwnershipGuard.ShouldCallApplicationExit(ownership))
            {
                foreach (var proc in Process.GetProcessesByName("SAP2000"))
                {
                    if (!preLaunchPids.Contains(proc.Id))
                    {
                        try
                        {
                            proc.WaitForExit(10_000);
                        }
                        catch
                        {
                            // Best-effort wait for CEMP-launched SAP2000 process flush.
                        }
                    }
                    proc.Dispose();
                }
            }
        }
    }

    [SupportedOSPlatform("windows")]
    private T ExecuteWithModelSessionOnSta<T>(
        string modelFile,
        bool attachToRunning,
        int? processId,
        int initialUnitsCode,
        Func<Sap2000ApiBinding, object, object?, string, string?, string?, double?, Sap2000SessionOwnership, T> action)
    {
        _sta.AssertOnStaThread();

        var (exePath, exeVersion, dllPath) = Sap2000AssemblyLoader.DiscoverInstallation();
        var progIdRegistered = Type.GetTypeFromProgID(Sap2000ProgId, throwOnError: false) is not null;
        if (!progIdRegistered && (exePath is null || !File.Exists(exePath)))
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                $"BLOCKED (SAP2000 not installed): COM ProgID '{Sap2000ProgId}' not found.");
        }
        if (dllPath is null || !File.Exists(dllPath))
        {
            throw new Sap2000BlockedException(
                "SAP2000_API_ASSEMBLY_MISSING",
                "SAP2000 executable detected, but SAP2000v1.dll was not found beside it.");
        }

        string fullModelPath = modelFile;
        if (!attachToRunning)
        {
            if (string.IsNullOrWhiteSpace(modelFile) || modelFile.Contains('\0'))
            {
                throw new InvalidOperationException("Invalid model_file path.");
            }
            if (!Path.IsPathRooted(modelFile) && modelFile.Contains(".."))
            {
                throw new InvalidOperationException($"Path traversal is not allowed in model_file '{modelFile}'.");
            }
            if (!File.Exists(modelFile))
            {
                throw new Sap2000BlockedException(
                    "SAP2000_MODEL_FILE_NOT_FOUND",
                    $"SAP2000 model file '{modelFile}' does not exist on disk.");
            }
            fullModelPath = Sap2000LogParser.NormalizeModelPath(Path.GetFullPath(modelFile));
        }

        var binding = Sap2000AssemblyLoader.LoadOrGetBinding(dllPath);
        object? helper = null;
        object? sapObj = null;
        object? sapModel = null;
        object? fileObj = null;
        var ownership = Sap2000SessionOwnership.None;

        try
        {
            var sdbShaBefore = !attachToRunning
                ? Sap2000ModelInspector.TryComputeFileSha256(fullModelPath)
                : null;

            if (attachToRunning)
            {
                helper = Activator.CreateInstance(binding.HelperClass)
                    ?? throw new InvalidOperationException("Failed to instantiate SAP2000v1.Helper.");
                var oapiVersion = Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetOAPIVersionNumber") as double?;

                var compat = Sap2000CompatibilityPolicy.Evaluate(
                    isWindows: true,
                    RuntimeInformation.OSArchitecture,
                    sap2000Installed: true,
                    productVersion: exeVersion,
                    oapiVersion: oapiVersion);
                if (compat.Status is Sap2000CompatibilityStatus.UNSUPPORTED or Sap2000CompatibilityStatus.BLOCKED)
                {
                    throw new Sap2000BlockedException("SAP2000_UNSUPPORTED_VERSION", compat.Detail);
                }

                sapObj = processId is int pid
                    ? Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetObjectProcess", Sap2000ProgId, pid)
                    : Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, helper, "GetObject", Sap2000ProgId);
                if (sapObj is null)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_ATTACH_FAILED",
                        "No attachable running SAP2000 COM ROT instance was found.");
                }
                ownership = Sap2000SessionOwnership.AttachedUserOwned;
                sapModel = binding.OapiInterface.GetProperty("SapModel")?.GetValue(sapObj)
                    ?? throw new InvalidOperationException("cOAPI.SapModel returned null.");

                var infoArgs = new object?[] { "", "", "" };
                string? programVersion = null;
                if (Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetProgramInfo", infoArgs) is int infoRc && infoRc == 0)
                {
                    programVersion = (infoArgs[1] as string)?.Trim();
                }

                return action(binding, sapModel, fileObj, fullModelPath, sdbShaBefore, programVersion, oapiVersion, ownership);
            }
            else
            {
                if (exePath is null)
                {
                    throw new Sap2000BlockedException("SAP2000_NOT_INSTALLED", "SAP2000.exe path could not be resolved.");
                }

                // Reuse persistent CEMP-launched SAP2000 instance on the STA thread across inspect/preview/run/extract.
                if (_ownedSapObj is not null)
                {
                    try
                    {
                        _ = binding.OapiInterface.GetProperty("SapModel")?.GetValue(_ownedSapObj);
                    }
                    catch
                    {
                        CloseOwnedSessionOnSta();
                    }
                }

                if (_ownedSapObj is null)
                {
                    _ownedHelper = Activator.CreateInstance(binding.HelperClass)
                        ?? throw new InvalidOperationException("Failed to instantiate SAP2000v1.Helper.");
                    var oapiVerCheck = Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, _ownedHelper, "GetOAPIVersionNumber") as double?;
                    var compat = Sap2000CompatibilityPolicy.Evaluate(
                        isWindows: true,
                        RuntimeInformation.OSArchitecture,
                        sap2000Installed: true,
                        productVersion: exeVersion,
                        oapiVersion: oapiVerCheck);
                    if (compat.Status is Sap2000CompatibilityStatus.UNSUPPORTED or Sap2000CompatibilityStatus.BLOCKED)
                    {
                        throw new Sap2000BlockedException("SAP2000_UNSUPPORTED_VERSION", compat.Detail);
                    }

                    _ownedPreLaunchPids = Process.GetProcessesByName("SAP2000").Select(p => p.Id).ToHashSet();
                    _ownedSapObj = Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, _ownedHelper, "CreateObject", exePath)
                        ?? throw new Sap2000BlockedException("SAP2000_LAUNCH_FAILED", $"CreateObject('{exePath}') returned null.");
                    _ownedBinding = binding;
                    _ownedModelPath = null;
                    _ownedModelSha = null;

                    var unitsVal = Enum.ToObject(binding.UnitsEnum, initialUnitsCode);
                    Sap2000AssemblyLoader.InvokeIntReturn(binding.OapiInterface, _ownedSapObj, "ApplicationStart", unitsVal, false, "");
                }

                ownership = Sap2000SessionOwnership.CempLaunchedOwned;
                var oapiVersion = _ownedHelper is not null
                    ? Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, _ownedHelper, "GetOAPIVersionNumber") as double?
                    : null;

                sapModel = binding.OapiInterface.GetProperty("SapModel")?.GetValue(_ownedSapObj)
                    ?? throw new InvalidOperationException("cOAPI.SapModel returned null.");
                fileObj = binding.SapModelInterface.GetProperty("File")?.GetValue(sapModel)
                    ?? throw new InvalidOperationException("cSapModel.File returned null.");

                var alreadyOpenSameFile =
                    string.Equals(_ownedModelPath, fullModelPath, StringComparison.OrdinalIgnoreCase)
                    && string.Equals(_ownedModelSha, sdbShaBefore, StringComparison.OrdinalIgnoreCase);

                if (!alreadyOpenSameFile)
                {
                    Sap2000AssemblyLoader.InvokeIntReturn(binding.FileInterface, fileObj, "OpenFile", fullModelPath);
                    _ownedModelPath = fullModelPath;
                    _ownedModelSha = sdbShaBefore;
                }

                var infoArgs = new object?[] { "", "", "" };
                string? programVersion = null;
                if (Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetProgramInfo", infoArgs) is int infoRc && infoRc == 0)
                {
                    programVersion = (infoArgs[1] as string)?.Trim();
                }

                var result = action(binding, sapModel, fileObj, fullModelPath, sdbShaBefore, programVersion, oapiVersion, ownership);
                _ownedModelSha = Sap2000ModelInspector.TryComputeFileSha256(fullModelPath);
                return result;
            }
        }
        finally
        {
            if (ownership == Sap2000SessionOwnership.AttachedUserOwned)
            {
                Sap2000AssemblyLoader.SafeFinalReleaseComObject(fileObj);
                Sap2000AssemblyLoader.SafeFinalReleaseComObject(sapModel);
                Sap2000AssemblyLoader.SafeFinalReleaseComObject(sapObj);
                Sap2000AssemblyLoader.SafeFinalReleaseComObject(helper);
            }
        }
    }

    [SupportedOSPlatform("windows")]
    private Sap2000AnalysisResponse RunAnalysisOnSta(Sap2000AnalysisRequest request) =>
        ExecuteWithModelSessionOnSta(
            request.ModelFile,
            request.AttachToRunning,
            request.ProcessId,
            6,
            (binding, sapModel, fileObj, fullModelPath, sdbShaBefore, programVersion, oapiVersion, ownership) =>
                Sap2000AnalysisRunner.Execute(
                    binding,
                    sapModel,
                    fileObj,
                    request,
                    fullModelPath,
                    sdbShaBefore,
                    programVersion,
                    oapiVersion,
                    ownership));

    [SupportedOSPlatform("windows")]
    private Sap2000AnalysisReconcileResponse ReconcileAnalysisOnSta(Sap2000AnalysisReconcileRequest request) =>
        ExecuteWithModelSessionOnSta(
            request.ModelFile,
            request.AttachToRunning,
            request.ProcessId,
            6,
            (binding, sapModel, _, fullModelPath, sdbShaCurrent, _, _, _) =>
                Sap2000AnalysisRunner.Reconcile(
                    binding,
                    sapModel,
                    request,
                    fullModelPath,
                    sdbShaCurrent));

    [SupportedOSPlatform("windows")]
    private Sap2000ResultsExtractResponse ExtractResultsOnSta(Sap2000ResultsExtractRequest request, int requestedEUnits) =>
        ExecuteWithModelSessionOnSta(
            request.ModelFile,
            request.AttachToRunning,
            request.ProcessId,
            requestedEUnits,
            (binding, sapModel, _, fullModelPath, sdbShaCurrent, programVersion, oapiVersion, ownership) =>
                Sap2000ResultsExtractor.Extract(
                    binding,
                    sapModel,
                    request,
                    fullModelPath,
                    sdbShaCurrent,
                    programVersion,
                    oapiVersion,
                    ownership));

    [SupportedOSPlatform("windows")]
    private Sap2000ModelApplyResponse ApplyModelOnSta(Sap2000ModelApplyRequest request)
    {
        if (string.IsNullOrWhiteSpace(request.ModelFile) || request.ModelFile.Contains('\0'))
        {
            throw new InvalidOperationException("Invalid model_file path.");
        }

        var fullModelPath = Sap2000LogParser.NormalizeModelPath(Path.GetFullPath(request.ModelFile));

        if (File.Exists(fullModelPath) && !request.Overwrite)
        {
            throw new Sap2000BlockedException(
                "SAP2000_MODEL_EXISTS",
                $"Target model '{fullModelPath}' already exists and overwrite=false.");
        }

        var (exePath, exeVersion, dllPath) = Sap2000AssemblyLoader.DiscoverInstallation();
        if (dllPath is null || exePath is null)
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                "BLOCKED (SAP2000 not installed): SAP2000.exe or SAP2000v1.dll not found.");
        }

        var binding = Sap2000AssemblyLoader.LoadOrGetBinding(dllPath);
        if (_ownedSapObj is not null)
        {
            try
            {
                _ = binding.OapiInterface.GetProperty("SapModel")?.GetValue(_ownedSapObj);
            }
            catch
            {
                CloseOwnedSessionOnSta();
            }
        }

        if (_ownedSapObj is null)
        {
            _ownedHelper = Activator.CreateInstance(binding.HelperClass)
                ?? throw new InvalidOperationException("Failed to instantiate SAP2000v1.Helper.");
            var oapiVerCheck = Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, _ownedHelper, "GetOAPIVersionNumber") as double?;
            var compat = Sap2000CompatibilityPolicy.Evaluate(
                isWindows: true,
                RuntimeInformation.OSArchitecture,
                sap2000Installed: true,
                productVersion: exeVersion,
                oapiVersion: oapiVerCheck);
            if (compat.Status is Sap2000CompatibilityStatus.UNSUPPORTED or Sap2000CompatibilityStatus.BLOCKED)
            {
                throw new Sap2000BlockedException("SAP2000_UNSUPPORTED_VERSION", compat.Detail);
            }

            _ownedPreLaunchPids = Process.GetProcessesByName("SAP2000").Select(p => p.Id).ToHashSet();
            _ownedSapObj = Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, _ownedHelper, "CreateObject", exePath)
                ?? throw new Sap2000BlockedException("SAP2000_LAUNCH_FAILED", $"CreateObject('{exePath}') returned null.");
            _ownedBinding = binding;

            var unitsVal = Enum.ToObject(binding.UnitsEnum, 10); // N_m_C
            Sap2000AssemblyLoader.InvokeIntReturn(binding.OapiInterface, _ownedSapObj, "ApplicationStart", unitsVal, false, "");
        }

        var oapiVersion = _ownedHelper is not null
            ? Sap2000AssemblyLoader.InvokeMethod(binding.HelperInterface, _ownedHelper, "GetOAPIVersionNumber") as double?
            : null;
        var sapModel = binding.OapiInterface.GetProperty("SapModel")?.GetValue(_ownedSapObj)
            ?? throw new InvalidOperationException("cOAPI.SapModel returned null.");
        var fileObj = binding.SapModelInterface.GetProperty("File")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.File returned null.");

        var infoArgs = new object?[] { "", "", "" };
        string? programVersion = exeVersion;
        try
        {
            Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "GetProgramInfo", infoArgs);
            if (infoArgs[1] is string reportedVersion && !string.IsNullOrWhiteSpace(reportedVersion))
            {
                programVersion = reportedVersion.Trim();
            }
        }
        catch (InvalidOperationException ex)
        {
            // Program metadata is advisory for model saving. The host version was verified above.
            Console.Error.WriteLine($"SAP2000 model apply metadata warning: {ex.Message}");
        }

        var res = Sap2000ModelBuilder.BuildAndSave(
            binding,
            sapModel,
            fileObj,
            request,
            fullModelPath,
            programVersion,
            oapiVersion);

        _ownedModelPath = fullModelPath;
        _ownedModelSha = res.SdbSha256After;
        return res;
    }

    public const int MaxNativeTableRowsBudget = 50_000;

    public Sap2000TableQueryIpcResponse QueryTable(Sap2000TableQueryIpcRequest request)
    {
        EnsureInstalledOnStaOrThrow();
        var unitCode = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        return _sta.Invoke(() => OperatingSystem.IsWindows()
            ? ExecuteWithModelSessionOnSta(
                request.ModelFile,
                attachToRunning: false,
                processId: null,
                unitCode,
                (binding, sapModel, fileObj, fullModelPath, sdbSha, programVersion, oapiVersion, ownership) =>
            {
                if (!OperatingSystem.IsWindows())
                {
                    throw new PlatformNotSupportedException();
                }

                var unitsVal = Enum.ToObject(binding.UnitsEnum, unitCode);
                Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "SetPresentUnits", unitsVal);
                var dbTables = binding.SapModelInterface.GetProperty("DatabaseTables")?.GetValue(sapModel)
                    ?? throw new InvalidOperationException("cSapModel.DatabaseTables returned null.");

                var reqFields = request.FieldKeys.Count > 0 ? request.FieldKeys.ToArray() : Array.Empty<string>();
                var args = new object?[]
                {
                    request.TableKey,
                    reqFields,
                    request.GroupName,
                    0,
                    Array.Empty<string>(),
                    0,
                    Array.Empty<string>(),
                };
                var ret = Sap2000AssemblyLoader.InvokeMethod(binding.DatabaseTablesInterface, dbTables, "GetTableForDisplayArray", args);
                if (ret is not int rc || rc != 0)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_TABLE_UNAVAILABLE",
                        $"DatabaseTables.GetTableForDisplayArray('{request.TableKey}') returned code {ret}.");
                }

                var fields = args[4] as string[] ?? [];
                var numRecords = args[5] is int nr ? nr : 0;
                var tableData = args[6] as string[] ?? [];

                var budget = Math.Clamp(request.MaxRowsBudget ?? MaxNativeTableRowsBudget, 1, MaxNativeTableRowsBudget);
                var offset = Math.Max(0, request.Offset);
                var limit = Math.Clamp(request.Limit, 1, 2000);
                if (numRecords > 0 && offset >= budget)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_TABLE_BUDGET_EXCEEDED",
                        $"Requested offset {offset} exceeds native table budget ceiling ({budget} rows).");
                }

                var cappedRecords = Math.Min(numRecords, budget);
                var truncated = numRecords > budget;
                var windowEnd = Math.Min(cappedRecords, offset + limit);
                var pagedRows = new List<Dictionary<string, string>>(Math.Max(0, windowEnd - offset));
                for (var r = offset; r < windowEnd; r++)
                {
                    var row = new Dictionary<string, string>(fields.Length, StringComparer.Ordinal);
                    for (var c = 0; c < fields.Length; c++)
                    {
                        var idx = r * fields.Length + c;
                        row[fields[c]] = idx < tableData.Length ? tableData[idx] ?? "" : "";
                    }
                    pagedRows.Add(row);
                }

                var hasMore = windowEnd < cappedRecords;
                int? nextOffset = hasMore ? windowEnd : null;
                string? csvSha = null;
                if (!string.IsNullOrWhiteSpace(request.CsvOutputPath))
                {
                    csvSha = StreamFlatTableCsvAtomic(request.CsvOutputPath, fields, tableData, cappedRecords);
                }

                return new Sap2000TableQueryIpcResponse
                {
                    ModelFile = fullModelPath,
                    SdbSha256 = sdbSha ?? "",
                    TableKey = request.TableKey,
                    UnitPreset = request.UnitPreset,
                    FieldKeys = fields.ToList(),
                    TotalRows = numRecords,
                    Offset = offset,
                    HasMore = hasMore,
                    Truncated = truncated,
                    NextOffset = nextOffset,
                    NativeAllocationCeilingRows = budget,
                    Rows = pagedRows,
                    CsvOutputPath = request.CsvOutputPath,
                    CsvSha256 = csvSha,
                    IsMockData = false,
                    RowSource = "worker_native",
                    VerificationLevel = "ApiSuccess",
                };
            })
            : throw new PlatformNotSupportedException());
    }

    internal static string StreamFlatTableCsvAtomic(string outputPath, IReadOnlyList<string> fields, IReadOnlyList<string> flatData, int recordCount)
    {
        var dir = Path.GetDirectoryName(outputPath);
        if (!string.IsNullOrWhiteSpace(dir)) Directory.CreateDirectory(dir);
        var tmpPath = $"{outputPath}.tmp-{Guid.NewGuid():N}";
        try
        {
            using (var stream = new FileStream(tmpPath, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            using (var hasher = IncrementalHash.CreateHash(HashAlgorithmName.SHA256))
            {
                void WriteLineHashed(string line)
                {
                    var bytes = Encoding.UTF8.GetBytes(line + Environment.NewLine);
                    stream.Write(bytes, 0, bytes.Length);
                    hasher.AppendData(bytes);
                }

                WriteLineHashed(string.Join(",", fields.Select(CsvEscape)));
                for (var r = 0; r < recordCount; r++)
                {
                    var cols = new string[fields.Count];
                    for (var c = 0; c < fields.Count; c++)
                    {
                        var idx = r * fields.Count + c;
                        cols[c] = CsvEscape(idx < flatData.Count ? flatData[idx] ?? "" : "");
                    }
                    WriteLineHashed(string.Join(",", cols));
                }
                stream.Flush();
                var sha = Convert.ToHexString(hasher.GetHashAndReset()).ToLowerInvariant();
                stream.Close();
                File.Move(tmpPath, outputPath, overwrite: true);
                return sha;
            }
        }
        finally
        {
            if (File.Exists(tmpPath))
            {
                try { File.Delete(tmpPath); } catch { /* best-effort cleanup */ }
            }
        }
    }

    public Sap2000PreservingEditIpcResponse ApplyPreservingEdit(Sap2000PreservingEditIpcRequest request)
    {
        EnsureInstalledOnStaOrThrow();
        var sourceFull = Path.GetFullPath(request.SourceModelFile);
        var targetFull = Path.GetFullPath(request.TargetModelFile);
        if (string.Equals(sourceFull, targetFull, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException("SAP2000_ISOLATION_REQUIRED", "target_model_file must differ from source_model_file.");
        }
        if (!File.Exists(sourceFull))
        {
            throw new Sap2000BlockedException("SAP2000_SOURCE_MISSING", $"Source .sdb '{sourceFull}' does not exist.");
        }
        if (File.Exists(targetFull))
        {
            if (!request.AllowOverwriteTarget)
            {
                throw new Sap2000BlockedException("SAP2000_TARGET_EXISTS", $"Target .sdb '{targetFull}' already exists; explicit overwrite authorization is required.");
            }
            if (string.IsNullOrWhiteSpace(request.ApprovalToken))
            {
                throw new Sap2000BlockedException("SAP2000_OVERWRITE_APPROVAL_REQUIRED", "Overwriting an existing target .sdb requires a bound approval_token.");
            }
        }
        var shaBefore = Sap2000ModelInspector.TryComputeFileSha256(sourceFull) ?? "";
        if (!string.Equals(shaBefore, request.ExpectedSourceSha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException("SAP2000_STALE_SOURCE", $"Source SHA-256 mismatch: expected {request.ExpectedSourceSha256}, found {shaBefore}.");
        }

        var targetDir = Path.GetDirectoryName(targetFull) ?? Path.GetTempPath();
        Directory.CreateDirectory(targetDir);
        var stagePath = Path.Combine(
            targetDir,
            $"{Path.GetFileNameWithoutExtension(targetFull)}.cemp-stage-{Guid.NewGuid():N}{Path.GetExtension(targetFull)}");

        try
        {
            File.Copy(sourceFull, stagePath, overwrite: false);
            var stageCopySha = Sap2000ModelInspector.TryComputeFileSha256(stagePath) ?? "";
            if (!string.Equals(stageCopySha, shaBefore, StringComparison.OrdinalIgnoreCase))
            {
                throw new Sap2000BlockedException("SAP2000_STAGE_COPY_MISMATCH", "Staged working copy SHA-256 did not match verified source .sdb.");
            }

            var unitCode = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
            var applied = _sta.Invoke(() => OperatingSystem.IsWindows()
                ? ExecuteWithModelSessionOnSta(
                    stagePath,
                    attachToRunning: false,
                    processId: null,
                    unitCode,
                    (binding, sapModel, fileObj, fullModelPath, _, _, _, _) =>
                {
                    if (!OperatingSystem.IsWindows())
                    {
                        throw new PlatformNotSupportedException();
                    }

                    var unitsVal = Enum.ToObject(binding.UnitsEnum, unitCode);
                    Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "SetPresentUnits", unitsVal);
                    Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "SetModelIsLocked", false);

                    var pointObj = binding.SapModelInterface.GetProperty("PointObj")?.GetValue(sapModel);
                    var frameObj = binding.SapModelInterface.GetProperty("FrameObj")?.GetValue(sapModel);
                    var areaObj = binding.SapModelInterface.GetProperty("AreaObj")?.GetValue(sapModel);
                    var dbTables = binding.SapModelInterface.GetProperty("DatabaseTables")?.GetValue(sapModel);
                    var itemType = Enum.ToObject(binding.ItemTypeElmEnum, 0);
                    int count = 0;

                    var tableBatches = new Dictionary<string, List<Sap2000PreservingEditOpDto>>(StringComparer.Ordinal);
                    foreach (var edit in request.Edits)
                    {
                        if (edit.TableKey == "Frame Section Assignments" && edit.FieldKey == "AnalSect" && frameObj is not null)
                        {
                            Sap2000AssemblyLoader.InvokeIntReturn(binding.FrameObjInterface, frameObj, "SetSection", edit.ObjectName, edit.NewValue, itemType);
                            count++;
                        }
                        else if (edit.TableKey == "Area Section Assignments" && edit.FieldKey == "Section" && areaObj is not null)
                        {
                            Sap2000AssemblyLoader.InvokeIntReturn(binding.AreaObjInterface, areaObj, "SetProperty", edit.ObjectName, edit.NewValue, itemType);
                            count++;
                        }
                        else if (edit.TableKey == "Group Assignments" && (edit.FieldKey == "GroupName" || edit.FieldKey == "ReplaceGroup"))
                        {
                            var parts = edit.ObjectName.Split(':', 2);
                            var kind = parts.Length == 2 ? parts[0].Trim() : "Frame";
                            var name = parts.Length == 2 ? parts[1].Trim() : edit.ObjectName;
                            var remove = false;
                            if (kind.Equals("Joint", StringComparison.OrdinalIgnoreCase) && pointObj is not null)
                            {
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.PointObjInterface, pointObj, "SetGroupAssign", name, edit.NewValue, remove, itemType);
                            }
                            else if (kind.Equals("Area", StringComparison.OrdinalIgnoreCase) && areaObj is not null)
                            {
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.AreaObjInterface, areaObj, "SetGroupAssign", name, edit.NewValue, remove, itemType);
                            }
                            else if (frameObj is not null)
                            {
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.FrameObjInterface, frameObj, "SetGroupAssign", name, edit.NewValue, remove, itemType);
                            }
                            else
                            {
                                throw new Sap2000BlockedException("SAP2000_EDIT_UNSUPPORTED", $"Unsupported group target '{edit.ObjectName}'.");
                            }
                            count++;
                        }
                        else if (edit.TableKey == "Object Rename" && edit.FieldKey == "NewName")
                        {
                            var parts = edit.ObjectName.Split(':', 2);
                            var kind = parts.Length == 2 ? parts[0].Trim() : "Frame";
                            var oldName = parts.Length == 2 ? parts[1].Trim() : edit.ObjectName;
                            if (kind.Equals("Joint", StringComparison.OrdinalIgnoreCase) && pointObj is not null)
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.PointObjInterface, pointObj, "ChangeName", oldName, edit.NewValue);
                            else if (kind.Equals("Area", StringComparison.OrdinalIgnoreCase) && areaObj is not null)
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.AreaObjInterface, areaObj, "ChangeName", oldName, edit.NewValue);
                            else if (frameObj is not null)
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.FrameObjInterface, frameObj, "ChangeName", oldName, edit.NewValue);
                            else
                                throw new Sap2000BlockedException("SAP2000_EDIT_UNSUPPORTED", $"Unsupported rename target '{edit.ObjectName}'.");
                            count++;
                        }
                        else if (edit.TableKey == "Object Delete" && edit.FieldKey == "Delete")
                        {
                            var parts = edit.ObjectName.Split(':', 2);
                            var kind = parts.Length == 2 ? parts[0].Trim() : "Frame";
                            var objName = parts.Length == 2 ? parts[1].Trim() : edit.ObjectName;
                            if (kind.Equals("Joint", StringComparison.OrdinalIgnoreCase) && pointObj is not null)
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.PointObjInterface, pointObj, "DeleteSpecialPoint", objName, itemType);
                            else if (kind.Equals("Area", StringComparison.OrdinalIgnoreCase) && areaObj is not null)
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.AreaObjInterface, areaObj, "Delete", objName, itemType);
                            else if (frameObj is not null)
                                Sap2000AssemblyLoader.InvokeIntReturn(binding.FrameObjInterface, frameObj, "Delete", objName, itemType);
                            else
                                throw new Sap2000BlockedException("SAP2000_EDIT_UNSUPPORTED", $"Unsupported delete target '{edit.ObjectName}'.");
                            count++;
                        }
                        else if (dbTables is not null && IsPreservingTableSupported(edit.TableKey))
                        {
                            if (!tableBatches.TryGetValue(edit.TableKey, out var list))
                            {
                                list = new List<Sap2000PreservingEditOpDto>();
                                tableBatches[edit.TableKey] = list;
                            }
                            list.Add(edit);
                        }
                        else
                        {
                            throw new Sap2000BlockedException("SAP2000_EDIT_UNSUPPORTED", $"Unsupported preserving edit target '{edit.TableKey}.{edit.FieldKey}'.");
                        }
                    }

                    foreach (var batch in tableBatches)
                    {
                        var editTableArgs = new object?[]
                        {
                            batch.Key,
                            0,
                            Array.Empty<string>(),
                            0,
                            Array.Empty<string>(),
                        };
                        var getRc = Sap2000AssemblyLoader.InvokeMethod(binding.DatabaseTablesInterface, dbTables!, "GetTableForEditingArray", editTableArgs);
                        if (getRc is not int rcGet || rcGet != 0)
                        {
                            throw new Sap2000BlockedException("SAP2000_TABLE_UNAVAILABLE", $"GetTableForEditingArray('{batch.Key}') returned {getRc}.");
                        }
                        var fields = editTableArgs[2] as string[] ?? [];
                        var numRecords = editTableArgs[3] is int nRec ? nRec : 0;
                        var tableData = editTableArgs[4] as string[] ?? [];
                        if (fields.Length == 0 || numRecords == 0)
                        {
                            throw new Sap2000BlockedException("SAP2000_TABLE_EMPTY", $"Table '{batch.Key}' has no editable rows.");
                        }
                        foreach (var edit in batch.Value)
                        {
                            var colIdx = Array.FindIndex(fields, f => string.Equals(f, edit.FieldKey, StringComparison.OrdinalIgnoreCase));
                            if (colIdx < 0)
                                throw new Sap2000BlockedException("SAP2000_FIELD_NOT_FOUND", $"Field '{edit.FieldKey}' not found in '{batch.Key}'.");
                            var targetRow = FindTableRowIndex(fields, numRecords, tableData, edit.ObjectName);
                            if (targetRow < 0)
                                throw new Sap2000BlockedException("SAP2000_OBJECT_NOT_FOUND", $"Object '{edit.ObjectName}' not found in '{batch.Key}'.");
                            tableData[targetRow * fields.Length + colIdx] = edit.NewValue;
                            count++;
                        }
                        var setArgs = new object?[] { batch.Key, 0, fields, numRecords, tableData };
                        Sap2000AssemblyLoader.InvokeIntReturn(binding.DatabaseTablesInterface, dbTables!, "SetTableForEditingArray", setArgs);
                    }
                    if (tableBatches.Count > 0)
                    {
                        var applyArgs = new object?[] { true, 0, 0, 0, 0, "" };
                        var applyRet = Sap2000AssemblyLoader.InvokeMethod(binding.DatabaseTablesInterface, dbTables!, "ApplyEditedTables", applyArgs);
                        if (applyRet is not int rcApply || rcApply != 0)
                            throw new Sap2000BlockedException("SAP2000_APPLY_TABLES_FAILED", $"ApplyEditedTables returned {applyRet}.");
                    }

                    var nonNullFile = fileObj ?? throw new InvalidOperationException("cSapModel.File returned null.");
                    Sap2000AssemblyLoader.InvokeIntReturn(binding.FileInterface, nonNullFile, "Save", stagePath);
                    return count;
                })
                : throw new PlatformNotSupportedException());

            // Reopen staged working copy in a fresh pass for all touched readable tables BEFORE promoting to destination.
            var readbackTables = CollectQueryableReadbackTables(request.Edits);
            var mergedReadbackRows = new List<Dictionary<string, string>>();
            var verifiedTables = new List<string>();
            foreach (var tbl in readbackTables)
            {
                var readback = QueryTable(new Sap2000TableQueryIpcRequest
                {
                    ModelFile = stagePath,
                    TableKey = tbl,
                    UnitPreset = request.UnitPreset,
                    Offset = 0,
                    Limit = 500,
                });
                mergedReadbackRows.AddRange(readback.Rows);
                verifiedTables.Add(tbl);
            }
            if (applied != request.Edits.Count)
            {
                throw new Sap2000BlockedException("SAP2000_EDIT_INCOMPLETE", $"Applied {applied} of {request.Edits.Count} requested edits.");
            }

            File.Move(stagePath, targetFull, overwrite: request.AllowOverwriteTarget);

            var shaAfterSource = Sap2000ModelInspector.TryComputeFileSha256(sourceFull) ?? "";
            var shaAfterTarget = Sap2000ModelInspector.TryComputeFileSha256(targetFull) ?? "";

            return new Sap2000PreservingEditIpcResponse
            {
                SourceModelFile = sourceFull,
                TargetModelFile = targetFull,
                SourceSha256Before = shaBefore,
                SourceSha256After = shaAfterSource,
                TargetSha256After = shaAfterTarget,
                SourcePreservedUnchanged = string.Equals(shaBefore, shaAfterSource, StringComparison.OrdinalIgnoreCase),
                StagedWorkingCopyUsed = true,
                AppliedCount = applied,
                RequestedCount = request.Edits.Count,
                RejectedCount = 0,
                ReopenedTablesVerified = verifiedTables,
                ResultsInvalidated = true,
                ReadbackRows = mergedReadbackRows,
                ImportWarnings = [],
                IsMockData = false,
                VerificationLevel = "WorkflowVerified",
            };
        }
        finally
        {
            if (File.Exists(stagePath))
            {
                try { File.Delete(stagePath); } catch { /* best-effort stage cleanup */ }
            }
        }
    }

    internal static bool IsPreservingTableSupported(string tableKey) => tableKey is
        "Joint Coordinates"
        or "Joint Restraint Assignments"
        or "Frame Section Assignments"
        or "Frame Releases And Partial Fixity"
        or "Area Section Assignments"
        or "Joint Loads - Force"
        or "Frame Loads - Distributed"
        or "Area Loads - Uniform"
        or "Group Assignments"
        or "Load Pattern Definitions"
        or "Load Case Definitions"
        or "Combination Definitions";

    internal static List<string> CollectQueryableReadbackTables(IReadOnlyList<Sap2000PreservingEditOpDto> edits)
    {
        var seen = new HashSet<string>(StringComparer.Ordinal);
        var list = new List<string>();
        foreach (var edit in edits)
        {
            var mapped = edit.TableKey switch
            {
                "Object Rename" or "Object Delete" => edit.ObjectName.StartsWith("Joint:", StringComparison.OrdinalIgnoreCase)
                    ? "Joint Coordinates"
                    : edit.ObjectName.StartsWith("Area:", StringComparison.OrdinalIgnoreCase)
                        ? "Area Section Assignments"
                        : "Frame Section Assignments",
                _ => edit.TableKey
            };
            if (seen.Add(mapped))
            {
                list.Add(mapped);
            }
        }
        if (list.Count == 0)
        {
            list.Add("Frame Section Assignments");
        }
        return list;
    }

    private static int FindTableRowIndex(string[] fields, int numRecords, string[] tableData, string objectKey)
    {
        var baseKey = objectKey.Contains('|', StringComparison.Ordinal)
            ? objectKey.Split('|', 2)[0]
            : objectKey;
        var patKey = objectKey.Contains('|', StringComparison.Ordinal)
            ? objectKey.Split('|', 2)[1]
            : null;
        for (int r = 0; r < numRecords; r++)
        {
            bool matchObj = false;
            bool matchPat = patKey is null;
            for (int c = 0; c < fields.Length; c++)
            {
                int idx = r * fields.Length + c;
                string cell = idx < tableData.Length ? tableData[idx] ?? "" : "";
                if (string.Equals(cell, baseKey, StringComparison.OrdinalIgnoreCase)) matchObj = true;
                if (patKey is not null && string.Equals(cell, patKey, StringComparison.OrdinalIgnoreCase)) matchPat = true;
            }
            if (matchObj && matchPat) return r;
        }
        return -1;
    }

    internal static byte[] BuildCsvBytes(IReadOnlyList<string> headers, IReadOnlyList<Dictionary<string, string>> rows)
    {
        var sb = new StringBuilder();
        sb.AppendLine(string.Join(",", headers.Select(CsvEscape)));
        foreach (var row in rows)
        {
            sb.AppendLine(string.Join(",", headers.Select(h => CsvEscape(row.TryGetValue(h, out var v) ? v : ""))));
        }
        return Encoding.UTF8.GetBytes(sb.ToString());
    }

    private static string CsvEscape(string s) =>
        s.Contains(',') || s.Contains('"') || s.Contains('\n')
            ? $"\"{s.Replace("\"", "\"\"")}\""
            : s;

    public Sap2000DesignRunIpcResponse RunDesign(Sap2000DesignRunIpcRequest request)
    {
        EnsureInstalledOnStaOrThrow();
        var unitCode = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        return _sta.Invoke(() => OperatingSystem.IsWindows()
            ? ExecuteWithModelSessionOnSta(
                request.ModelFile,
                attachToRunning: false,
                processId: null,
                unitCode,
                (binding, sapModel, fileObj, fullModelPath, sdbSha, _, _, _) =>
                {
                    if (!OperatingSystem.IsWindows())
                    {
                        throw new PlatformNotSupportedException();
                    }
                    if (!string.IsNullOrWhiteSpace(request.ExpectedModelSha256)
                        && !string.Equals(request.ExpectedModelSha256, sdbSha, StringComparison.OrdinalIgnoreCase))
                    {
                        throw new Sap2000BlockedException(
                            "SAP2000_DESIGN_STALE_MODEL",
                            $"Design requires current model SHA-256 {request.ExpectedModelSha256}, found {sdbSha}.");
                    }
                    if (!string.IsNullOrWhiteSpace(request.ExpectedAnalysisSha256)
                        && !string.Equals(request.ExpectedAnalysisSha256, sdbSha, StringComparison.OrdinalIgnoreCase))
                    {
                        throw new Sap2000BlockedException(
                            "SAP2000_DESIGN_STALE_ANALYSIS",
                            $"Design requires current analysis SHA-256 {request.ExpectedAnalysisSha256}, found {sdbSha}.");
                    }

                    var unitsVal = Enum.ToObject(binding.UnitsEnum, unitCode);
                    Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "SetPresentUnits", unitsVal);

                    var kind = request.DesignKind.Trim().ToLowerInvariant();
                    var propName = kind switch
                    {
                        "steel" => "DesignSteel",
                        "concrete" => "DesignConcrete",
                        _ => throw new Sap2000BlockedException("SAP2000_DESIGN_KIND_INVALID", $"Unsupported design_kind '{request.DesignKind}'."),
                    };
                    var designObj = binding.SapModelInterface.GetProperty(propName)?.GetValue(sapModel)
                        ?? throw new Sap2000BlockedException("SAP2000_DESIGN_UNAVAILABLE", $"cSapModel.{propName} returned null.");
                    var ifaceName = kind == "steel" ? "SAP2000v1.cDesignSteel" : "SAP2000v1.cDesignConcrete";
                    var designIface = binding.Assembly.GetType(ifaceName)
                        ?? throw new Sap2000BlockedException("SAP2000_DESIGN_UNAVAILABLE", $"Interface '{ifaceName}' unavailable.");

                    if (!string.IsNullOrWhiteSpace(request.CodeName))
                    {
                        Sap2000AssemblyLoader.InvokeIntReturn(designIface, designObj, "SetCode", request.CodeName);
                    }

                    var appliedCombos = new List<string>();
                    if (request.ComboNames.Count > 0)
                    {
                        var comboArgs = new object?[] { 0, Array.Empty<string>() };
                        var comboRc = Sap2000AssemblyLoader.InvokeMethod(designIface, designObj, "GetComboStrength", comboArgs);
                        var existingCombos = (comboRc is int cr && cr == 0 && comboArgs[1] is string[] arr)
                            ? new HashSet<string>(arr, StringComparer.OrdinalIgnoreCase)
                            : new HashSet<string>(StringComparer.OrdinalIgnoreCase);

                        var unsupported = request.ComboNames
                            .Where(c => !existingCombos.Contains(c))
                            .ToList();
                        if (unsupported.Count > 0)
                        {
                            throw new Sap2000BlockedException(
                                "SAP2000_DESIGN_COMBO_UNSUPPORTED",
                                $"Requested design combination(s) unavailable in OAPI strength combos: [{string.Join(", ", unsupported)}]. Available: [{string.Join(", ", existingCombos)}].");
                        }

                        foreach (var c in existingCombos)
                        {
                            var selected = request.ComboNames.Contains(c, StringComparer.OrdinalIgnoreCase);
                            Sap2000AssemblyLoader.InvokeIntReturn(designIface, designObj, "SetComboStrength", c, selected);
                            if (selected) appliedCombos.Add(c);
                        }
                    }

                    Sap2000AssemblyLoader.InvokeIntReturn(designIface, designObj, "StartDesign");

                    var tableKey = kind == "steel" ? "Steel Design 1 - Summary Data" : "Concrete Design 1 - Summary Data";
                    var allRawRows = new List<Dictionary<string, string>>();
                    var truncated = false;
                    var diagnostics = new List<string>();
                    string readbackStatus;
                    List<Sap2000DesignSummaryRowDto> rows;

                    try
                    {
                        var offset = 0;
                        while (true)
                        {
                            var tblRes = QueryTable(new Sap2000TableQueryIpcRequest
                            {
                                ModelFile = fullModelPath,
                                TableKey = tableKey,
                                UnitPreset = request.UnitPreset,
                                Offset = offset,
                                Limit = 500,
                            });
                            allRawRows.AddRange(tblRes.Rows);
                            truncated = truncated || tblRes.Truncated;
                            if (!tblRes.HasMore || tblRes.Rows.Count == 0)
                            {
                                break;
                            }
                            offset = tblRes.NextOffset ?? (offset + tblRes.Rows.Count);
                        }

                        var parsed = Sap2000DesignSummaryParser.ParseSummaryRows(allRawRows, request.ComboNames);
                        rows = parsed.Rows;
                        readbackStatus = parsed.ReadbackStatus;
                        diagnostics.AddRange(parsed.Diagnostics);
                        if (truncated && readbackStatus == "verified")
                        {
                            readbackStatus = "incomplete";
                            diagnostics.Add("Design summary table exceeded native row budget and was truncated.");
                        }
                    }
                    catch (Exception ex)
                    {
                        rows = [];
                        readbackStatus = "failed";
                        diagnostics.Add($"Design summary table readback failed: {ex.Message}");
                    }

                    var verified = string.Equals(readbackStatus, "verified", StringComparison.Ordinal);
                    var gov = verified ? rows.OrderByDescending(r => r.Ratio).FirstOrDefault() : null;
                    return new Sap2000DesignRunIpcResponse
                    {
                        ModelFile = fullModelPath,
                        DesignKind = kind,
                        CodeName = request.CodeName,
                        UnitPreset = request.UnitPreset,
                        SdbSha256 = sdbSha ?? "",
                        ExecutionStatus = "executed",
                        ReadbackStatus = readbackStatus,
                        AppliedCombos = appliedCombos,
                        TotalSummaryRows = rows.Count,
                        Truncated = truncated,
                        Diagnostics = diagnostics,
                        GoverningMember = gov?.FrameName,
                        GoverningRatio = gov?.Ratio,
                        GoverningCombo = gov?.GoverningCombo,
                        SummaryRows = rows,
                        IsMockData = false,
                        EvidenceSource = "worker_native",
                        VerificationLevel = verified ? "ApiSuccess" : "ReadbackFailed",
                    };
                })
            : throw new PlatformNotSupportedException());
    }

    public Sap2000VariantRunIpcResponse RunVariants(Sap2000VariantRunIpcRequest request)
    {
        EnsureInstalledOnStaOrThrow();
        var baseFull = Path.GetFullPath(request.BaselineModelFile);
        var baseShaBefore = Sap2000ModelInspector.TryComputeFileSha256(baseFull) ?? "";
        if (!string.Equals(baseShaBefore, request.ExpectedBaselineSha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException("SAP2000_STALE_BASELINE", $"Baseline SHA-256 mismatch: expected {request.ExpectedBaselineSha256}, found {baseShaBefore}.");
        }

        var outcomes = new List<Sap2000VariantOutcomeDto>();
        foreach (var variant in request.Variants)
        {
            var editResp = ApplyPreservingEdit(new Sap2000PreservingEditIpcRequest
            {
                SourceModelFile = baseFull,
                TargetModelFile = variant.TargetModelFile,
                ExpectedSourceSha256 = baseShaBefore,
                UnitPreset = request.UnitPreset,
                Edits = variant.Edits,
            });
            var runResp = RunAnalysis(new Sap2000AnalysisRequest
            {
                ModelFile = editResp.TargetModelFile,
                LoadCases = variant.CasesToRun,
                DryRun = false,
                AllowUnlockBeforeRun = true,
            });
            var extResp = ExtractResults(new Sap2000ResultsExtractRequest
            {
                ModelFile = editResp.TargetModelFile,
                LoadCases = variant.CasesToRun,
                UnitPreset = request.UnitPreset,
                DryRun = false,
            });
            var maxDisp = extResp.JointDisplacements.Select(d => Math.Max(Math.Abs(d.U1Meters), Math.Abs(d.U2Meters))).DefaultIfEmpty(0.0).Max();
            var t1 = extResp.ModalPeriodRows?.FirstOrDefault()?.PeriodS ?? 0.0;
            outcomes.Add(new Sap2000VariantOutcomeDto
            {
                VariantId = variant.VariantId,
                TargetModelFile = editResp.TargetModelFile,
                TargetSha256 = Sap2000ModelInspector.TryComputeFileSha256(editResp.TargetModelFile) ?? editResp.TargetSha256After,
                SolveStatus = runResp.AnalysisStatus,
                CompletedCases = runResp.CasesExecuted,
                MaxDisplacementM = maxDisp,
                FundamentalPeriodS = t1,
                IsMockData = false,
            });
        }

        var baseShaAfter = Sap2000ModelInspector.TryComputeFileSha256(baseFull) ?? "";
        return new Sap2000VariantRunIpcResponse
        {
            BaselineModelFile = baseFull,
            BaselineSha256Before = baseShaBefore,
            BaselineSha256After = baseShaAfter,
            BaselinePreservedUnchanged = string.Equals(baseShaBefore, baseShaAfter, StringComparison.OrdinalIgnoreCase),
            Outcomes = outcomes,
            IsMockData = false,
            EvidenceSource = "worker_native",
            VerificationLevel = "WorkflowVerified",
        };
    }

    private void EnsureInstalledOnStaOrThrow()
    {
        if (!OperatingSystem.IsWindows())
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                "BLOCKED (SAP2000 not installed): Windows STA COM is unavailable on non-Windows hosts.");
        }

        var installed = _sta.Invoke(() =>
        {
            var progIdRegistered = OperatingSystem.IsWindows()
                && Type.GetTypeFromProgID(Sap2000ProgId, throwOnError: false) is not null;
            var (exePath, _, _) = Sap2000AssemblyLoader.DiscoverInstallation();
            return progIdRegistered || (exePath is not null && File.Exists(exePath));
        });

        if (!installed)
        {
            throw new Sap2000BlockedException(
                "SAP2000_NOT_INSTALLED",
                $"BLOCKED (SAP2000 not installed): COM ProgID '{Sap2000ProgId}' not found.");
        }
    }

    private void CloseOwnedSessionOnSta()
    {
        if (_ownedSapObj is not null && _ownedBinding is not null)
        {
            try
            {
                Sap2000AssemblyLoader.InvokeMethod(_ownedBinding.OapiInterface, _ownedSapObj, "ApplicationExit", false);
            }
            catch
            {
                // Best-effort exit on CEMP-owned scratch instance.
            }
        }
        Sap2000AssemblyLoader.SafeFinalReleaseComObject(_ownedSapObj);
        Sap2000AssemblyLoader.SafeFinalReleaseComObject(_ownedHelper);
        _ownedSapObj = null;
        _ownedHelper = null;
        _ownedBinding = null;
        _ownedModelPath = null;
        _ownedModelSha = null;

        if (_ownedPreLaunchPids is not null && OperatingSystem.IsWindows())
        {
            foreach (var proc in Process.GetProcessesByName("SAP2000"))
            {
                if (!_ownedPreLaunchPids.Contains(proc.Id))
                {
                    try
                    {
                        proc.WaitForExit(10_000);
                    }
                    catch
                    {
                        // Best-effort wait for CEMP-launched SAP2000 process flush.
                    }
                }
                proc.Dispose();
            }
            _ownedPreLaunchPids = null;
        }
    }

    public void Dispose()
    {
        try
        {
            _sta.Invoke(() =>
            {
                CloseOwnedSessionOnSta();
                return true;
            });
        }
        catch
        {
            // Ignore STA teardown errors during shutdown.
        }
        _sta.Dispose();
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
        ComProgId = Sap2000ProgId,
        Status = "mock_offline_contract",
        Detail = "Mock SAP2000 host active (--allow-mock-host); live SAP2000 COM is not attached.",
        IsMockData = true,
        VerificationLevel = "ContractVerified",
        SessionOwnership = nameof(Sap2000SessionOwnership.None),
    };

    private const string Sap2000ProgId = StaComSap2000Session.Sap2000ProgId;

    private static Sap2000ExtractedSnapshot BuildMockSnapshot(int eunits) => new()
    {
        DatabaseEUnitsCode = eunits,
        PresentEUnitsCode = eunits,
        CoordSystem = "GLOBAL",
        Joints =
        [
            new Sap2000JointDto { Name = "1", X = 0.0, Y = 0.0, Z = 0.0, Restraint = [true, true, true, true, true, true], Spring = new double[6], Mass = new double[6], LocalAxesDeg = new double[3] },
            new Sap2000JointDto { Name = "2", X = 0.0, Y = 0.0, Z = 3.0, Restraint = new bool[6], Spring = new double[6], Mass = [10.0, 10.0, 0.0, 0.0, 0.0, 0.0], LocalAxesDeg = new double[3] },
        ],
        Frames =
        [
            new Sap2000FrameDto { Name = "1", Point1 = "1", Point2 = "2", SectionName = "W10X49", ReleaseI = new bool[6], ReleaseJ = new bool[6], ReleaseStartStiffness = new double[6], ReleaseEndStiffness = new double[6], LocalAxisAngleDeg = 0.0 },
        ],
        Areas = [],
        Links = [],
        Materials =
        [
            new Sap2000MaterialDto { Name = "A992Fy50", MatType = "Steel", SymType = 0, UnitWeight = 76.9729, MassDensity = 7.849, E = 199947978.0, Nu = 0.3, Alpha = 1.17e-5, G = 76903068.0, IsReferenced = true, AssignedElementCount = 1 },
            new Sap2000MaterialDto { Name = "4000Psi", MatType = "Concrete", SymType = 0, UnitWeight = 23.56, MassDensity = 2.403, E = 24855578.0, Nu = 0.2, Alpha = 9.9e-6, G = 10356490.0, IsReferenced = false, AssignedElementCount = 0 },
        ],
        FrameSections =
        [
            new Sap2000FrameSectionDto { Name = "W10X49", PropType = "I", MaterialName = "A992Fy50", Area = 0.00929, As2 = 0.00219, As3 = 0.00599, Torsion = 5.78e-7, I22 = 3.89e-5, I33 = 1.13e-4, IsReferenced = true, AssignedElementCount = 1 },
        ],
        AreaSections = [],
        LinkProperties = [],
        DiaphragmGroups = [],
        LoadPatterns =
        [
            new Sap2000LoadPatternDto { Name = "DEAD", PatternType = "Dead", SelfWeightMultiplier = 1.0 },
        ],
        LoadCases =
        [
            new Sap2000LoadCaseDto { Name = "DEAD", CaseType = "LinearStatic", SubType = 1 },
            new Sap2000LoadCaseDto { Name = "MODAL", CaseType = "Modal", SubType = 1 },
        ],
        LoadCombos =
        [
            new Sap2000LoadComboDto { Name = "1.4DEAD", ComboTypeCode = 0, Items = [new Sap2000LoadComboItemDto { CNameType = "LoadCase", CName = "DEAD", ScaleFactor = 1.4 }] },
        ],
        MassSources = [],
        ThFunctions = [],
        ThCaseDetails = [],
        RsCaseDetails = [],
        UnsupportedNotices = [],
    };

    public Sap2000ModelInspectResponse InspectModel(Sap2000ModelInspectRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        var normalizedModel = Sap2000LogParser.NormalizeModelPath(request.ModelFile);
        var eunits = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        var fullSnapshot = BuildMockSnapshot(eunits);
        Sap2000ExtractedSnapshot? snapshot = request.IncludeModelData ? fullSnapshot : null;
        return new Sap2000ModelInspectResponse
        {
            ModelFile = normalizedModel,
            UnitPreset = request.UnitPreset,
            Sap2000EUnitsCode = eunits,
            JointCount = fullSnapshot.Joints.Count,
            FrameCount = fullSnapshot.Frames.Count,
            AreaCount = fullSnapshot.Areas.Count,
            LinkCount = fullSnapshot.Links.Count,
            RestraintCount = fullSnapshot.Joints.Count(j => j.Restraint.Any(r => r)),
            LoadPatterns = fullSnapshot.LoadPatterns.Select(p => p.Name).ToList(),
            LoadCases = fullSnapshot.LoadCases.Select(c => c.Name).ToList(),
            LoadCombos = fullSnapshot.LoadCombos.Select(c => c.Name).ToList(),
            IsMockData = true,
            VerificationLevel = "ContractVerified",
            DatabaseEUnitsCode = eunits,
            PresentEUnitsCode = eunits,
            CoordSystem = "GLOBAL",
            ModelSnapshot = snapshot,
        };
    }

    public Sap2000AnalysisResponse RunAnalysis(Sap2000AnalysisRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        var normalizedModel = Sap2000LogParser.NormalizeModelPath(request.ModelFile);
        var cases = request.LoadCases is { Count: > 0 }
            ? request.LoadCases
            : ["DEAD", "LIVE", "MODAL"];
        var statuses = cases.Select(c => new Sap2000CaseStatusDto
        {
            CaseName = c,
            StatusCode = request.DryRun ? 1 : 4,
            StatusLabel = request.DryRun ? "NotRun" : "Finished",
            RunFlag = true,
        }).ToList();
        var logSummary = Sap2000LogParser.ParseLogFile(normalizedModel)
            ?? new Sap2000LogSummaryDto
            {
                EquilibriumEquations = 12,
                NegativeEigenvalues = 0,
                Warnings = [],
                Errors = [],
                Mechanisms = [],
            };
        var sdbShaBefore = Sap2000ModelInspector.TryComputeFileSha256(normalizedModel);
        string? sdbShaAfter = request.DryRun
            ? null
            : (Sap2000ModelInspector.TryComputeFileSha256(normalizedModel)
                ?? ComputeDeterministicMockSha256($"{normalizedModel}|{string.Join(",", cases)}"));

        return new Sap2000AnalysisResponse
        {
            ModelFile = normalizedModel,
            AnalysisStatus = request.DryRun ? "mock_preview_ready" : "mock_completed",
            CasesExecuted = cases,
            CaseStatuses = statuses,
            IsLocked = !request.DryRun,
            SdbSha256Before = sdbShaBefore,
            SdbSha256After = sdbShaAfter,
            IsMockData = true,
            VerificationLevel = "ContractVerified",
            SessionOwnership = nameof(Sap2000SessionOwnership.CempLaunchedOwned),
            LogFile = logSummary.LogFile,
            LogSha256 = logSummary.LogSha256,
            LogSummary = logSummary,
        };
    }

    private static string ComputeDeterministicMockSha256(string seed)
    {
        var bytes = System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(seed));
        return Convert.ToHexString(bytes).ToLowerInvariant();
    }

    public Sap2000AnalysisReconcileResponse ReconcileAnalysis(Sap2000AnalysisReconcileRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        var normalizedModel = Sap2000LogParser.NormalizeModelPath(request.ModelFile);
        var cases = request.TargetCases is { Count: > 0 }
            ? request.TargetCases
            : ["DEAD"];
        var statuses = cases.Select(c => new Sap2000CaseStatusDto
        {
            CaseName = c,
            StatusCode = 4,
            StatusLabel = "Finished",
            RunFlag = true,
        }).ToList();
        return new Sap2000AnalysisReconcileResponse
        {
            ModelFile = normalizedModel,
            ReconciledOutcome = "MOCK_RECONCILED_COMPLETED",
            IsLocked = true,
            AllTargetCasesFinished = true,
            CaseStatuses = statuses,
            Detail = "Mock reconciliation verified finished case statuses.",
            IsMockData = true,
            VerificationLevel = "ContractVerified",
        };
    }

    public Sap2000ResultsExtractResponse ExtractResults(Sap2000ResultsExtractRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        var normalizedModel = Sap2000LogParser.NormalizeModelPath(request.ModelFile);
        var detailLevel = (request.DetailLevel ?? "full").Trim().ToLowerInvariant();
        if (detailLevel != "summary" && detailLevel != "envelope" && detailLevel != "full")
        {
            throw new Sap2000BlockedException("SAP2000_INVALID_DETAIL_LEVEL", $"Invalid detail_level '{detailLevel}'.");
        }
        var eunits = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        var combo = request.LoadCombos is { Count: > 0 } ? request.LoadCombos[0] : "1.2DEAD+1.6LIVE";
        var caseName = request.LoadCases is { Count: > 0 } ? request.LoadCases[0] : "DEAD";
        var jointDisplRows = new List<Sap2000RawJointDisplRowDto>
        {
            new() { JointName = "1", LoadCase = caseName, U1 = 0.0, U2 = 0.0, U3 = 0.0 },
            new() { JointName = "2", LoadCase = caseName, U1 = 0.0124, U2 = 0.0, U3 = -0.0012 },
        };
        var jointReactRows = new List<Sap2000RawJointReactRowDto>
        {
            new() { JointName = "1", LoadCase = caseName, F1 = 0.0, F2 = 0.0, F3 = 100.0 },
        };
        var baseReactRows = new List<Sap2000RawBaseReactRowDto>
        {
            new() { LoadCase = caseName, Fz = 100.0 },
        };
        var frameForceRows = request.IncludeElementForces
            ? new List<Sap2000RawFrameForceRowDto>
            {
                new() { FrameName = "1", Station = 0.0, LoadCase = caseName, P = -100.0, V2 = 10.0, M3 = 20.0 },
            }
            : [];
        var areaForceRows = new List<Sap2000RawAreaForceShellRowDto>();
        var linkForceRows = new List<Sap2000RawLinkForceRowDto>();
        var omittedSections = request.IncludeElementForces
            ? new List<string>()
            : new List<string> { "frame_forces", "area_forces", "link_forces", "critical_element_envelopes" };
        var modalPeriodRows = new List<Sap2000RawModalPeriodRowDto>
        {
            new() { LoadCase = "MODAL", ModeNum = 1, PeriodS = 0.5, FrequencyHz = 2.0, CircFreqRadS = 12.5663706, EigenValue = 157.91367, Ux = 0.85, SumUx = 0.85 },
        };
        var jointAccAbsRows = new List<Sap2000RawJointAccAbsRowDto>
        {
            new() { JointName = "2", LoadCase = caseName, StepType = "StepByStep", StepNum = 0.0, U1 = 0.0, U2 = 0.0, U3 = 0.0 },
            new() { JointName = "2", LoadCase = caseName, StepType = "StepByStep", StepNum = 0.5, U1 = 2.45, U2 = 0.0, U3 = 0.0 },
        };

        var logSummary = Sap2000LogParser.ParseLogFile(normalizedModel);
        var sdbShaCurrent = Sap2000ModelInspector.TryComputeFileSha256(normalizedModel)
            ?? ComputeDeterministicMockSha256($"{normalizedModel}|extract");
        if (!string.IsNullOrWhiteSpace(request.ExpectedSdbSha256)
            && File.Exists(normalizedModel)
            && !string.Equals(request.ExpectedSdbSha256.Trim(), sdbShaCurrent, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException(
                "SAP2000_SDB_HASH_MISMATCH",
                $"SAP2000 results extraction blocked: expected sdb_sha256 '{request.ExpectedSdbSha256}', actual '{sdbShaCurrent}'.");
        }
        Sap2000RawOutputFileRefDto? rawOutputFile = null;
        if (!request.DryRun && !string.IsNullOrWhiteSpace(request.RawOutputPath))
        {
            var rowCounts = new Dictionary<string, int>(StringComparer.Ordinal)
            {
                ["joint_displ_rows"] = jointDisplRows.Count,
                ["joint_react_rows"] = jointReactRows.Count,
                ["base_react_rows"] = baseReactRows.Count,
                ["frame_force_rows"] = frameForceRows.Count,
                ["area_force_rows"] = areaForceRows.Count,
                ["link_force_rows"] = linkForceRows.Count,
                ["modal_period_rows"] = modalPeriodRows.Count,
                ["joint_acc_abs_rows"] = jointAccAbsRows.Count,
            };
            rawOutputFile = Sap2000SummaryBuilder.WriteRawJsonAtomically(
                request.RawOutputPath,
                new
                {
                    model_file = normalizedModel,
                    present_eunits_code = eunits,
                    include_element_forces = request.IncludeElementForces,
                    omitted_sections = omittedSections,
                    joint_displ_rows = jointDisplRows,
                    joint_react_rows = jointReactRows,
                    base_react_rows = baseReactRows,
                    frame_force_rows = frameForceRows,
                    area_force_rows = areaForceRows,
                    link_force_rows = linkForceRows,
                    modal_period_rows = modalPeriodRows,
                    joint_acc_abs_rows = jointAccAbsRows,
                },
                rowCounts);
        }

        var analysisSummary = request.DryRun ? null : Sap2000SummaryBuilder.Build(
            normalizedModel,
            eunits,
            null,
            detailLevel,
            logSummary,
            [new Sap2000CaseStatusDto { CaseName = caseName, StatusCode = 4, StatusLabel = "Finished", RunFlag = true }],
            [],
            null,
            new Dictionary<string, double[]>(StringComparer.Ordinal)
            {
                ["1"] = [0.0, 0.0, 0.0],
                ["2"] = [0.0, 0.0, 3.0],
            },
            new Dictionary<string, string>(StringComparer.Ordinal),
            jointDisplRows,
            jointAccAbsRows,
            jointReactRows,
            baseReactRows,
            frameForceRows,
            areaForceRows,
            linkForceRows,
            modalPeriodRows,
            request.TopCriticalCount,
            rawOutputFile,
            request.IncludeElementForces);

        var omitRaw = request.DryRun || detailLevel != "full" || rawOutputFile is not null;
        var omitElementForceArrays = omitRaw || !request.IncludeElementForces;
        return new Sap2000ResultsExtractResponse
        {
            ModelFile = normalizedModel,
            UnitSystem = "SI (kN, m, kNm)",
            JointDisplacements =
            [
                new Sap2000JointDisplacementDto("J-ROOF-1", combo, 0.0124, 0.0011, -0.0042),
                new Sap2000JointDisplacementDto("J-ROOF-2", combo, 0.0121, 0.0010, -0.0039),
            ],
            FrameForces = request.IncludeElementForces
                ? [
                    new Sap2000FrameForceDto("C-101", combo, -1420.5, 42.3, 118.6),
                    new Sap2000FrameForceDto("B-201", combo, -15.2, 88.4, 245.1),
                ]
                : [],
            IsMockData = true,
            VerificationLevel = "ContractVerified",
            PresentEUnitsCode = eunits,
            IsLocked = true,
            SdbSha256 = sdbShaCurrent,
            PreviewOnly = request.DryRun,
            SelectedCases = [caseName],
            SelectedCombos = [combo],
            AvailableFinishedCases = [caseName, "MODAL"],
            AvailableCombos = [combo],
            JointDisplRows = omitRaw ? null : jointDisplRows,
            JointReactRows = omitRaw ? null : jointReactRows,
            BaseReactRows = omitRaw ? null : baseReactRows,
            FrameForceRows = omitElementForceArrays ? null : frameForceRows,
            AreaForceRows = omitElementForceArrays ? null : areaForceRows,
            LinkForceRows = omitElementForceArrays ? null : linkForceRows,
            ModalPeriodRows = omitRaw ? null : modalPeriodRows,
            ModeShapeRows = omitRaw ? null : [],
            JointAccAbsRows = omitRaw ? null : jointAccAbsRows,
            DetailLevel = detailLevel,
            ElementForcesIncluded = request.IncludeElementForces,
            OmittedSections = omittedSections,
            LogSummary = logSummary,
            RawOutputFile = rawOutputFile,
            AnalysisSummary = analysisSummary,
        };
    }

    public Sap2000ModelApplyResponse ApplyModel(Sap2000ModelApplyRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        Sap2000ModelBuilder.ValidateBuildSpec(request.Spec);
        return new Sap2000ModelApplyResponse
        {
            ModelFile = Sap2000LogParser.NormalizeModelPath(request.ModelFile),
            IsMockData = true,
            VerificationLevel = "ContractVerified",
            ProgramVersion = "26.2.0-mock",
            OapiVersion = 2.006,
            SdbSha256After = "0".PadRight(64, '0'),
            JointCount = request.Spec.Joints.Count,
            FrameCount = request.Spec.Frames.Count,
            AreaCount = request.Spec.Areas.Count,
            LinkCount = request.Spec.Links.Count,
            DiaphragmGroupCount = request.Spec.DiaphragmGroups.Count,
            ModalCaseCount = request.Spec.ModalCases.Count,
            ThCaseCount = request.Spec.ThCases.Count,
            RsCaseCount = request.Spec.RsCases.Count,
            MergeTolM = request.Spec.MergeTolM,
        };
    }

    private static readonly HashSet<string> AllowlistedEditableTables = new(StringComparer.Ordinal)
    {
        "Joint Coordinates",
        "Joint Restraint Assignments",
        "Frame Section Assignments",
        "Frame Releases And Partial Fixity",
        "Area Section Assignments",
        "Joint Loads - Force",
        "Frame Loads - Distributed",
        "Area Loads - Uniform",
        "Group Assignments",
        "Load Pattern Definitions",
        "Load Case Definitions",
        "Combination Definitions",
        "Object Rename",
        "Object Delete",
    };

    private static string MockSidecarPath(string modelPath) => $"{modelPath}.cemp-mock-tables.json";

    private static Dictionary<string, List<Dictionary<string, string>>> LoadOrSeedMockTables(string modelFile)
    {
        var sidecar = MockSidecarPath(modelFile);
        if (File.Exists(sidecar))
        {
            var raw = File.ReadAllText(sidecar);
            var parsed = JsonSerializer.Deserialize<Dictionary<string, List<Dictionary<string, string>>>>(raw);
            if (parsed is not null) return parsed;
        }
        return new Dictionary<string, List<Dictionary<string, string>>>(StringComparer.Ordinal)
        {
            ["Frame Section Assignments"] =
            [
                new() { ["Frame"] = "C1", ["AnalSect"] = "C40X40", ["Group"] = "COLUMNS" },
                new() { ["Frame"] = "C2", ["AnalSect"] = "C40X40", ["Group"] = "COLUMNS" },
                new() { ["Frame"] = "B1", ["AnalSect"] = "B30X60", ["Group"] = "BEAMS" },
            ],
            ["Area Section Assignments"] =
            [
                new() { ["Area"] = "S1", ["Section"] = "SLAB15", ["Group"] = "SLABS" },
            ],
            ["Joint Coordinates"] =
            [
                new() { ["Joint"] = "J1", ["XorR"] = "0.0", ["Y"] = "0.0", ["Z"] = "0.0" },
                new() { ["Joint"] = "J2", ["XorR"] = "0.0", ["Y"] = "0.0", ["Z"] = "3.0" },
            ],
            ["Joint Restraint Assignments"] =
            [
                new() { ["Joint"] = "J1", ["U1"] = "Yes", ["U2"] = "Yes", ["U3"] = "Yes", ["R1"] = "Yes", ["R2"] = "Yes", ["R3"] = "Yes" },
            ],
            ["Frame Releases And Partial Fixity"] =
            [
                new() { ["Frame"] = "B1", ["PI"] = "No", ["V2I"] = "No", ["V3I"] = "No", ["TI"] = "No", ["M2I"] = "No", ["M3I"] = "No", ["M3J"] = "No" },
            ],
            ["Joint Loads - Force"] =
            [
                new() { ["Joint"] = "J2", ["LoadPat"] = "DEAD", ["F1"] = "0.0", ["F2"] = "0.0", ["F3"] = "-25.0", ["LoadValue"] = "-25.0" },
            ],
            ["Frame Loads - Distributed"] =
            [
                new() { ["Frame"] = "B1", ["LoadPat"] = "LIVE", ["LoadValue"] = "-12.0" },
            ],
            ["Area Loads - Uniform"] =
            [
                new() { ["Area"] = "S1", ["LoadPat"] = "DEAD", ["LoadValue"] = "-4.5" },
            ],
            ["Group Assignments"] =
            [
                new() { ["GroupName"] = "COLUMNS", ["ObjectType"] = "Frame", ["ObjectName"] = "C1" },
                new() { ["GroupName"] = "BEAMS", ["ObjectType"] = "Frame", ["ObjectName"] = "B1" },
            ],
            ["Load Pattern Definitions"] =
            [
                new() { ["LoadPat"] = "DEAD", ["DesignType"] = "Dead", ["SelfWtMult"] = "1.0" },
                new() { ["LoadPat"] = "LIVE", ["DesignType"] = "Live", ["SelfWtMult"] = "0.0" },
            ],
            ["Load Case Definitions"] =
            [
                new() { ["Case"] = "DEAD", ["Type"] = "LinStatic", ["ScaleFactor"] = "1.0" },
                new() { ["Case"] = "MODAL", ["Type"] = "Modal", ["MaxModes"] = "12" },
            ],
            ["Combination Definitions"] =
            [
                new() { ["ComboName"] = "1.2D+1.6L", ["ComboType"] = "Linear Add", ["CaseName"] = "DEAD", ["ScaleFactor"] = "1.2" },
            ],
        };
    }

    public Sap2000TableQueryIpcResponse QueryTable(Sap2000TableQueryIpcRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        var tables = LoadOrSeedMockTables(request.ModelFile);
        if (!tables.TryGetValue(request.TableKey, out var allRows))
        {
            throw new Sap2000BlockedException("SAP2000_TABLE_NOT_FOUND", $"Table '{request.TableKey}' not found in SAP2000 model.");
        }
        var fields = allRows.Count > 0 ? allRows[0].Keys.ToList() : [];
        var budget = Math.Clamp(request.MaxRowsBudget ?? StaComSap2000Session.MaxNativeTableRowsBudget, 1, StaComSap2000Session.MaxNativeTableRowsBudget);
        var offset = Math.Max(0, request.Offset);
        var limit = Math.Clamp(request.Limit, 1, 2000);
        if (allRows.Count > 0 && offset >= budget)
        {
            throw new Sap2000BlockedException("SAP2000_TABLE_BUDGET_EXCEEDED", $"Requested offset {offset} exceeds table budget ceiling ({budget} rows).");
        }
        var cappedTotal = Math.Min(allRows.Count, budget);
        var windowEnd = Math.Min(cappedTotal, offset + limit);
        var paged = new List<Dictionary<string, string>>(Math.Max(0, windowEnd - offset));
        for (var r = offset; r < windowEnd; r++)
        {
            paged.Add(new Dictionary<string, string>(allRows[r], StringComparer.Ordinal));
        }
        var hasMore = windowEnd < cappedTotal;
        int? nextOffset = hasMore ? windowEnd : null;

        var sdbSha = File.Exists(request.ModelFile)
            ? Sap2000ModelInspector.TryComputeFileSha256(request.ModelFile) ?? new string('a', 64)
            : new string('a', 64);

        string? csvSha = null;
        if (!string.IsNullOrWhiteSpace(request.CsvOutputPath))
        {
            var csvBytes = StaComSap2000Session.BuildCsvBytes(fields, allRows.Take(cappedTotal).ToList());
            var dir = Path.GetDirectoryName(request.CsvOutputPath);
            if (!string.IsNullOrWhiteSpace(dir)) Directory.CreateDirectory(dir);
            File.WriteAllBytes(request.CsvOutputPath, csvBytes);
            csvSha = Convert.ToHexString(SHA256.HashData(csvBytes)).ToLowerInvariant();
        }

        return new Sap2000TableQueryIpcResponse
        {
            ModelFile = Sap2000LogParser.NormalizeModelPath(request.ModelFile),
            SdbSha256 = sdbSha,
            TableKey = request.TableKey,
            UnitPreset = request.UnitPreset,
            FieldKeys = fields,
            TotalRows = allRows.Count,
            Offset = offset,
            HasMore = hasMore,
            Truncated = allRows.Count > budget,
            NextOffset = nextOffset,
            NativeAllocationCeilingRows = budget,
            Rows = paged,
            CsvOutputPath = request.CsvOutputPath,
            CsvSha256 = csvSha,
            IsMockData = true,
            RowSource = "worker_mock",
            VerificationLevel = "ContractVerified",
        };
    }

    public Sap2000PreservingEditIpcResponse ApplyPreservingEdit(Sap2000PreservingEditIpcRequest request)
    {
        ValidateModelFileName(request.SourceModelFile);
        ValidateModelFileName(request.TargetModelFile);
        var srcFull = Path.GetFullPath(request.SourceModelFile);
        var dstFull = Path.GetFullPath(request.TargetModelFile);
        if (string.Equals(srcFull, dstFull, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException("SAP2000_ISOLATION_REQUIRED", "target_model_file must differ from source_model_file.");
        }
        if (!File.Exists(request.SourceModelFile))
        {
            throw new Sap2000BlockedException("SAP2000_SOURCE_MISSING", $"Source .sdb '{request.SourceModelFile}' does not exist.");
        }
        if (File.Exists(request.TargetModelFile))
        {
            if (!request.AllowOverwriteTarget)
            {
                throw new Sap2000BlockedException("SAP2000_TARGET_EXISTS", $"Target .sdb '{request.TargetModelFile}' already exists; explicit overwrite authorization is required.");
            }
            if (string.IsNullOrWhiteSpace(request.ApprovalToken))
            {
                throw new Sap2000BlockedException("SAP2000_OVERWRITE_APPROVAL_REQUIRED", "Overwriting an existing target .sdb requires a bound approval_token.");
            }
        }
        var shaBefore = Sap2000ModelInspector.TryComputeFileSha256(request.SourceModelFile) ?? "";
        if (!string.Equals(shaBefore, request.ExpectedSourceSha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException("SAP2000_STALE_SOURCE", $"Source SHA-256 mismatch: expected {request.ExpectedSourceSha256}, found {shaBefore}.");
        }

        var tables = LoadOrSeedMockTables(request.SourceModelFile);
        int applied = 0;
        foreach (var edit in request.Edits)
        {
            if (!AllowlistedEditableTables.Contains(edit.TableKey))
            {
                throw new Sap2000BlockedException("SAP2000_DISALLOWED_TABLE", $"Table '{edit.TableKey}' is not allowlisted for preserving edits.");
            }
            if (edit.TableKey == "Object Rename" && edit.FieldKey == "NewName")
            {
                var parts = edit.ObjectName.Split(':', 2);
                var kind = parts.Length == 2 ? parts[0].Trim() : "Frame";
                var oldName = parts.Length == 2 ? parts[1].Trim() : edit.ObjectName;
                var primaryTable = kind.Equals("Joint", StringComparison.OrdinalIgnoreCase)
                    ? "Joint Coordinates"
                    : kind.Equals("Area", StringComparison.OrdinalIgnoreCase)
                        ? "Area Section Assignments"
                        : "Frame Section Assignments";
                if (!tables.TryGetValue(primaryTable, out var pRows))
                    throw new Sap2000BlockedException("SAP2000_TABLE_NOT_FOUND", $"Table '{primaryTable}' not found.");
                var col = kind.Equals("Joint", StringComparison.OrdinalIgnoreCase)
                    ? "Joint"
                    : kind.Equals("Area", StringComparison.OrdinalIgnoreCase) ? "Area" : "Frame";
                var target = pRows.FirstOrDefault(r => r.TryGetValue(col, out var v) && string.Equals(v, oldName, StringComparison.OrdinalIgnoreCase))
                    ?? throw new Sap2000BlockedException("SAP2000_OBJECT_NOT_FOUND", $"Object '{oldName}' not found in '{primaryTable}'.");
                target[col] = edit.NewValue;
                applied++;
                continue;
            }
            if (edit.TableKey == "Object Delete" && edit.FieldKey == "Delete")
            {
                var parts = edit.ObjectName.Split(':', 2);
                var kind = parts.Length == 2 ? parts[0].Trim() : "Frame";
                var objName = parts.Length == 2 ? parts[1].Trim() : edit.ObjectName;
                var primaryTable = kind.Equals("Joint", StringComparison.OrdinalIgnoreCase)
                    ? "Joint Coordinates"
                    : kind.Equals("Area", StringComparison.OrdinalIgnoreCase)
                        ? "Area Section Assignments"
                        : "Frame Section Assignments";
                if (!tables.TryGetValue(primaryTable, out var pRows))
                    throw new Sap2000BlockedException("SAP2000_TABLE_NOT_FOUND", $"Table '{primaryTable}' not found.");
                var col = kind.Equals("Joint", StringComparison.OrdinalIgnoreCase)
                    ? "Joint"
                    : kind.Equals("Area", StringComparison.OrdinalIgnoreCase) ? "Area" : "Frame";
                int removed = pRows.RemoveAll(r => r.TryGetValue(col, out var v) && string.Equals(v, objName, StringComparison.OrdinalIgnoreCase));
                if (removed == 0)
                    throw new Sap2000BlockedException("SAP2000_OBJECT_NOT_FOUND", $"Object '{objName}' not found in '{primaryTable}'.");
                applied++;
                continue;
            }
            if (!tables.TryGetValue(edit.TableKey, out var rows))
            {
                throw new Sap2000BlockedException("SAP2000_TABLE_NOT_FOUND", $"Table '{edit.TableKey}' not found.");
            }
            if (edit.TableKey == "Group Assignments" && edit.ObjectName.Contains(':', StringComparison.Ordinal))
            {
                var parts = edit.ObjectName.Split(':', 2);
                var objKind = parts[0].Trim();
                var objName = parts[1].Trim();
                if (edit.FieldKey == "ReplaceGroup")
                {
                    rows.RemoveAll(r =>
                        r.TryGetValue("ObjectType", out var t) && t.Equals(objKind, StringComparison.OrdinalIgnoreCase)
                        && r.TryGetValue("ObjectName", out var n) && n.Equals(objName, StringComparison.OrdinalIgnoreCase));
                }
                if (!rows.Any(r =>
                    r.TryGetValue("GroupName", out var g) && g.Equals(edit.NewValue, StringComparison.OrdinalIgnoreCase)
                    && r.TryGetValue("ObjectType", out var t) && t.Equals(objKind, StringComparison.OrdinalIgnoreCase)
                    && r.TryGetValue("ObjectName", out var n) && n.Equals(objName, StringComparison.OrdinalIgnoreCase)))
                {
                    rows.Add(new Dictionary<string, string>(StringComparer.Ordinal)
                    {
                        ["GroupName"] = edit.NewValue,
                        ["ObjectType"] = objKind,
                        ["ObjectName"] = objName,
                    });
                }
                applied++;
                continue;
            }

            Dictionary<string, string>? row;
            if (edit.ObjectName.Contains('|', StringComparison.Ordinal))
            {
                var parts = edit.ObjectName.Split('|', 2);
                var obj = parts[0].Trim();
                var pat = parts[1].Trim();
                row = rows.FirstOrDefault(r =>
                    r.Values.Any(v => string.Equals(v, obj, StringComparison.OrdinalIgnoreCase))
                    && r.Values.Any(v => string.Equals(v, pat, StringComparison.OrdinalIgnoreCase)))
                    ?? throw new Sap2000BlockedException("SAP2000_OBJECT_NOT_FOUND", $"Object '{edit.ObjectName}' not found in '{edit.TableKey}'.");
            }
            else
            {
                row = rows.FirstOrDefault(r => r.Values.Any(v => string.Equals(v, edit.ObjectName, StringComparison.OrdinalIgnoreCase)))
                    ?? throw new Sap2000BlockedException("SAP2000_OBJECT_NOT_FOUND", $"Object '{edit.ObjectName}' not found in '{edit.TableKey}'.");
            }
            if (!row.ContainsKey(edit.FieldKey))
            {
                throw new Sap2000BlockedException("SAP2000_FIELD_NOT_FOUND", $"Field '{edit.FieldKey}' not found in '{edit.TableKey}'.");
            }
            row[edit.FieldKey] = edit.NewValue;
            applied++;
        }

        var targetDir = Path.GetDirectoryName(dstFull) ?? Path.GetTempPath();
        Directory.CreateDirectory(targetDir);
        var stagePath = Path.Combine(
            targetDir,
            $"{Path.GetFileNameWithoutExtension(dstFull)}.cemp-stage-{Guid.NewGuid():N}{Path.GetExtension(dstFull)}");
        var stageSidecar = MockSidecarPath(stagePath);
        try
        {
            File.Copy(request.SourceModelFile, stagePath, overwrite: false);
            var stageSha = Sap2000ModelInspector.TryComputeFileSha256(stagePath) ?? "";
            if (!string.Equals(stageSha, shaBefore, StringComparison.OrdinalIgnoreCase))
            {
                throw new Sap2000BlockedException("SAP2000_STAGE_COPY_MISMATCH", "Staged copy SHA-256 mismatch.");
            }
            // Append deterministic marker comment byte to clone so target SHA differs from source while source remains untouched.
            File.AppendAllText(stagePath, $"\n; CEMP_EDIT_APPLIED={applied}\n");
            File.WriteAllText(stageSidecar, JsonSerializer.Serialize(tables));

            var readbackTables = StaComSap2000Session.CollectQueryableReadbackTables(request.Edits);
            var mergedReadbackRows = new List<Dictionary<string, string>>();
            var verifiedTables = new List<string>();
            foreach (var tbl in readbackTables)
            {
                var readback = QueryTable(new Sap2000TableQueryIpcRequest
                {
                    ModelFile = stagePath,
                    TableKey = tbl,
                    UnitPreset = request.UnitPreset,
                    Offset = 0,
                    Limit = 500,
                });
                mergedReadbackRows.AddRange(readback.Rows);
                verifiedTables.Add(tbl);
            }
            File.Move(stagePath, dstFull, overwrite: request.AllowOverwriteTarget);
            File.Move(stageSidecar, MockSidecarPath(dstFull), overwrite: true);

            var shaAfterSource = Sap2000ModelInspector.TryComputeFileSha256(request.SourceModelFile) ?? "";
            var shaAfterTarget = Sap2000ModelInspector.TryComputeFileSha256(request.TargetModelFile) ?? "";

            return new Sap2000PreservingEditIpcResponse
            {
                SourceModelFile = request.SourceModelFile,
                TargetModelFile = request.TargetModelFile,
                SourceSha256Before = shaBefore,
                SourceSha256After = shaAfterSource,
                TargetSha256After = shaAfterTarget,
                SourcePreservedUnchanged = string.Equals(shaBefore, shaAfterSource, StringComparison.OrdinalIgnoreCase),
                StagedWorkingCopyUsed = true,
                AppliedCount = applied,
                RequestedCount = request.Edits.Count,
                RejectedCount = 0,
                ReopenedTablesVerified = verifiedTables,
                ResultsInvalidated = true,
                ReadbackRows = mergedReadbackRows,
                ImportWarnings = [],
                IsMockData = true,
                VerificationLevel = "ContractVerified",
            };
        }
        finally
        {
            if (File.Exists(stagePath))
            {
                try { File.Delete(stagePath); } catch { /* cleanup */ }
            }
            if (File.Exists(stageSidecar))
            {
                try { File.Delete(stageSidecar); } catch { /* cleanup */ }
            }
        }
    }

    public Sap2000DesignRunIpcResponse RunDesign(Sap2000DesignRunIpcRequest request)
    {
        ValidateModelFileName(request.ModelFile);
        var kind = request.DesignKind.Trim().ToLowerInvariant();
        if (kind is not ("steel" or "concrete"))
        {
            throw new Sap2000BlockedException("SAP2000_DESIGN_KIND_INVALID", $"Unsupported design_kind '{request.DesignKind}'.");
        }
        var sdbSha = File.Exists(request.ModelFile)
            ? Sap2000ModelInspector.TryComputeFileSha256(request.ModelFile) ?? new string('a', 64)
            : new string('a', 64);
        if (!string.IsNullOrWhiteSpace(request.ExpectedModelSha256)
            && !string.Equals(request.ExpectedModelSha256, sdbSha, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException("SAP2000_DESIGN_STALE_MODEL", "Design blocked: model SHA-256 is stale.");
        }
        if (!string.IsNullOrWhiteSpace(request.ExpectedAnalysisSha256)
            && !string.Equals(request.ExpectedAnalysisSha256, sdbSha, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException("SAP2000_DESIGN_STALE_ANALYSIS", "Design blocked: analysis SHA-256 is stale.");
        }
        var unsupportedCombos = request.ComboNames
            .Where(c => c.StartsWith("UNSUPPORTED", StringComparison.OrdinalIgnoreCase)
                     || c.StartsWith("MISSING_", StringComparison.OrdinalIgnoreCase))
            .ToList();
        if (unsupportedCombos.Count > 0)
        {
            throw new Sap2000BlockedException(
                "SAP2000_DESIGN_COMBO_UNSUPPORTED",
                $"Requested design combination(s) unsupported: [{string.Join(", ", unsupportedCombos)}].");
        }

        var rows = kind == "steel"
            ? new List<Sap2000DesignSummaryRowDto>
            {
                new() { FrameName = "C1", Ratio = 0.742, GoverningCombo = "1.2D+1.6L", Status = "Pass", Location = "0.00" },
                new() { FrameName = "B1", Ratio = 0.865, GoverningCombo = "1.2D+1.0E+1.0L", Status = "Pass", Location = "3.00" },
            }
            : new List<Sap2000DesignSummaryRowDto>
            {
                new() { FrameName = "C1", Ratio = 0.680, GoverningCombo = "1.4D+1.6L", Status = "Pass", Location = "0.00" },
                new() { FrameName = "B1", Ratio = 0.912, GoverningCombo = "1.0D+1.0E+0.3L", Status = "Pass", Location = "0.00" },
            };
        var gov = rows.OrderByDescending(r => r.Ratio).First();

        return new Sap2000DesignRunIpcResponse
        {
            ModelFile = Sap2000LogParser.NormalizeModelPath(request.ModelFile),
            DesignKind = kind,
            CodeName = request.CodeName,
            UnitPreset = request.UnitPreset,
            SdbSha256 = sdbSha,
            ExecutionStatus = "executed",
            ReadbackStatus = "verified",
            AppliedCombos = request.ComboNames.ToList(),
            TotalSummaryRows = rows.Count,
            Truncated = false,
            Diagnostics = [],
            GoverningMember = gov.FrameName,
            GoverningRatio = gov.Ratio,
            GoverningCombo = gov.GoverningCombo,
            SummaryRows = rows,
            IsMockData = true,
            EvidenceSource = "worker_mock",
            VerificationLevel = "ContractVerified",
        };
    }

    public Sap2000VariantRunIpcResponse RunVariants(Sap2000VariantRunIpcRequest request)
    {
        ValidateModelFileName(request.BaselineModelFile);
        if (!File.Exists(request.BaselineModelFile))
        {
            throw new Sap2000BlockedException("SAP2000_SOURCE_MISSING", $"Baseline .sdb '{request.BaselineModelFile}' not found.");
        }
        var baseShaBefore = Sap2000ModelInspector.TryComputeFileSha256(request.BaselineModelFile) ?? "";
        if (!string.Equals(baseShaBefore, request.ExpectedBaselineSha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException("SAP2000_STALE_BASELINE", $"Baseline SHA-256 mismatch: expected {request.ExpectedBaselineSha256}, found {baseShaBefore}.");
        }

        var outcomes = new List<Sap2000VariantOutcomeDto>();
        for (int i = 0; i < request.Variants.Count; i++)
        {
            var variant = request.Variants[i];
            var editResp = ApplyPreservingEdit(new Sap2000PreservingEditIpcRequest
            {
                SourceModelFile = request.BaselineModelFile,
                TargetModelFile = variant.TargetModelFile,
                ExpectedSourceSha256 = baseShaBefore,
                UnitPreset = request.UnitPreset,
                Edits = variant.Edits,
            });
            var cases = variant.CasesToRun.Count > 0 ? variant.CasesToRun : ["DEAD", "MODAL"];
            var disp = Math.Round(0.0124 * Math.Pow(0.85, i + 1), 6);
            var period = Math.Round(0.420 * Math.Pow(0.92, i + 1), 4);
            outcomes.Add(new Sap2000VariantOutcomeDto
            {
                VariantId = variant.VariantId,
                TargetModelFile = editResp.TargetModelFile,
                TargetSha256 = editResp.TargetSha256After,
                SolveStatus = "finished",
                CompletedCases = cases,
                MaxDisplacementM = disp,
                FundamentalPeriodS = period,
                IsMockData = true,
            });
        }

        var baseShaAfter = Sap2000ModelInspector.TryComputeFileSha256(request.BaselineModelFile) ?? "";
        return new Sap2000VariantRunIpcResponse
        {
            BaselineModelFile = request.BaselineModelFile,
            BaselineSha256Before = baseShaBefore,
            BaselineSha256After = baseShaAfter,
            BaselinePreservedUnchanged = string.Equals(baseShaBefore, baseShaAfter, StringComparison.OrdinalIgnoreCase),
            Outcomes = outcomes,
            IsMockData = true,
            EvidenceSource = "worker_mock",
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

public static class Sap2000DesignSummaryParser
{
    public static (List<Sap2000DesignSummaryRowDto> Rows, string ReadbackStatus, List<string> Diagnostics) ParseSummaryRows(
        IReadOnlyList<Dictionary<string, string>> rawRows,
        IReadOnlyList<string> requestedCombos)
    {
        var rows = new List<Sap2000DesignSummaryRowDto>(rawRows.Count);
        var diagnostics = new List<string>();
        if (rawRows.Count == 0)
        {
            diagnostics.Add("Design summary table returned zero rows.");
            return (rows, "failed", diagnostics);
        }

        int invalidCount = 0;
        for (int i = 0; i < rawRows.Count; i++)
        {
            var r = rawRows[i];
            var frame = (r.GetValueOrDefault("Frame") ?? r.GetValueOrDefault("FrameName") ?? "").Trim();
            if (string.IsNullOrWhiteSpace(frame))
            {
                invalidCount++;
                diagnostics.Add($"Summary row {i} is missing Frame/FrameName column.");
                continue;
            }
            var ratioRaw = (r.GetValueOrDefault("Ratio") ?? r.GetValueOrDefault("PMMRatio") ?? "").Trim();
            if (string.IsNullOrWhiteSpace(ratioRaw)
                || !double.TryParse(ratioRaw, NumberStyles.Float, CultureInfo.InvariantCulture, out var ratio)
                || !double.IsFinite(ratio)
                || ratio < 0.0)
            {
                invalidCount++;
                diagnostics.Add($"Summary row {i} (Frame '{frame}') has invalid or non-finite Ratio '{ratioRaw}'.");
                continue;
            }
            var combo = (r.GetValueOrDefault("Combo") ?? r.GetValueOrDefault("DesignCombo") ?? "").Trim();
            var status = (r.GetValueOrDefault("Status") ?? (ratio <= 1.0 ? "Pass" : "Fail")).Trim();
            var loc = (r.GetValueOrDefault("Location") ?? "0").Trim();
            rows.Add(new Sap2000DesignSummaryRowDto
            {
                FrameName = frame,
                Ratio = ratio,
                GoverningCombo = combo,
                Status = status,
                Location = loc,
            });
        }

        if (rows.Count == 0)
        {
            return (rows, "failed", diagnostics);
        }
        if (invalidCount > 0)
        {
            return (rows, "incomplete", diagnostics);
        }
        if (requestedCombos.Count > 0)
        {
            var observedCombos = rows
                .Select(x => x.GoverningCombo)
                .Where(c => !string.IsNullOrWhiteSpace(c))
                .ToHashSet(StringComparer.OrdinalIgnoreCase);
            if (observedCombos.Count > 0 && !observedCombos.Any(c => requestedCombos.Contains(c, StringComparer.OrdinalIgnoreCase)))
            {
                diagnostics.Add($"Observed governing combos [{string.Join(", ", observedCombos)}] did not match requested combos [{string.Join(", ", requestedCombos)}].");
            }
        }
        return (rows, "verified", diagnostics);
    }
}
