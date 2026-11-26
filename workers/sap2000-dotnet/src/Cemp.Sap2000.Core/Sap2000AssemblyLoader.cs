using System.Diagnostics;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Runtime.Versioning;
using Microsoft.Win32;

namespace Cemp.Sap2000.Core;

/// <summary>
/// Discovers the local SAP2000 installation and dynamically loads CSI's .NET Standard 2.0
/// <c>SAP2000v1.dll</c> without committing proprietary CSI binaries to the repository.
/// </summary>
public sealed class Sap2000ApiBinding
{
    public required Assembly Assembly { get; init; }
    public required string DllPath { get; init; }
    public required Type HelperClass { get; init; }
    public required Type HelperInterface { get; init; }
    public required Type OapiInterface { get; init; }
    public required Type SapModelInterface { get; init; }
    public required Type FileInterface { get; init; }
    public required Type AnalyzeInterface { get; init; }
    public required Type PointObjInterface { get; init; }
    public required Type FrameObjInterface { get; init; }
    public required Type AreaObjInterface { get; init; }
    public required Type LinkObjInterface { get; init; }
    public required Type PropMaterialInterface { get; init; }
    public required Type PropFrameInterface { get; init; }
    public required Type PropAreaInterface { get; init; }
    public required Type PropLinkInterface { get; init; }
    public required Type ConstraintInterface { get; init; }
    public required Type LoadPatternsInterface { get; init; }
    public required Type LoadCasesInterface { get; init; }
    public required Type ComboInterface { get; init; }
    public required Type MassSourceInterface { get; init; }
    public required Type DatabaseTablesInterface { get; init; }
    public required Type ResultsInterface { get; init; }
    public required Type ResultsSetupInterface { get; init; }
    public required Type UnitsEnum { get; init; }
    public required Type ItemTypeElmEnum { get; init; }
    public required Type MatTypeEnum { get; init; }
    public required Type FramePropTypeEnum { get; init; }
    public required Type LinkPropTypeEnum { get; init; }
    public required Type ConstraintTypeEnum { get; init; }
    public required Type ConstraintAxisEnum { get; init; }
    public required Type LoadPatternTypeEnum { get; init; }
    public required Type LoadCaseTypeEnum { get; init; }
    public required Type CNameTypeEnum { get; init; }
}

public static class Sap2000AssemblyLoader
{
    public const string Sap2000ProgId = "CSI.SAP2000.API.SapObject";
    public const string Sap2000HelperProgId = "SAP2000v1.Helper";
    private const string Sap2000Clsid = "{B6B21850-FB75-41DE-85EC-BC9DBEC69BD3}";

    private static readonly object Sync = new();
    private static Sap2000ApiBinding? _cachedBinding;

    public static (string? ExePath, string? ExeVersion, string? DllPath) DiscoverInstallation()
    {
        if (!OperatingSystem.IsWindows())
        {
            return (null, null, null);
        }

        string? exePath = null;

        var envExe = Environment.GetEnvironmentVariable("CEMP_SAP2000_EXE");
        if (!string.IsNullOrWhiteSpace(envExe) && File.Exists(envExe.Trim()))
        {
            exePath = Path.GetFullPath(envExe.Trim());
        }

        if (exePath is null)
        {
            var envDir = Environment.GetEnvironmentVariable("CEMP_SAP2000_INSTALL_DIR");
            if (!string.IsNullOrWhiteSpace(envDir))
            {
                var cand = Path.Combine(envDir.Trim(), "SAP2000.exe");
                if (File.Exists(cand))
                {
                    exePath = Path.GetFullPath(cand);
                }
            }
        }

        if (exePath is null)
        {
            exePath = TryReadRegistryLocalServer32();
        }

        if (exePath is null)
        {
            foreach (var drive in DriveInfo.GetDrives().Where(d => d.DriveType == DriveType.Fixed && d.IsReady))
            {
                var root = drive.RootDirectory.FullName;
                foreach (var direct in new[]
                {
                    Path.Combine(root, "SAP2000.exe"),
                    Path.Combine(root, "SAP2000", "SAP2000.exe"),
                })
                {
                    if (File.Exists(direct))
                    {
                        exePath = direct;
                        break;
                    }
                }
                if (exePath is not null)
                {
                    break;
                }

                foreach (var csiRoot in new[]
                {
                    Path.Combine(root, "Program Files", "Computers and Structures"),
                    Path.Combine(root, "Program Files (x86)", "Computers and Structures"),
                    Path.Combine(root, "Computers and Structures"),
                    Path.Combine(root, "CSI"),
                })
                {
                    if (!Directory.Exists(csiRoot))
                    {
                        continue;
                    }
                    foreach (var dir in Directory.GetDirectories(csiRoot, "SAP2000*").OrderDescending())
                    {
                        var cand = Path.Combine(dir, "SAP2000.exe");
                        if (File.Exists(cand))
                        {
                            exePath = cand;
                            break;
                        }
                    }
                    if (exePath is not null)
                    {
                        break;
                    }
                }
                if (exePath is not null)
                {
                    break;
                }
            }
        }

        string? exeVersion = null;
        string? dllPath = null;
        if (exePath is not null && File.Exists(exePath))
        {
            var fvi = FileVersionInfo.GetVersionInfo(exePath);
            exeVersion = !string.IsNullOrWhiteSpace(fvi.FileVersion)
                ? fvi.FileVersion.Trim()
                : fvi.ProductVersion?.Trim();

            var dir = Path.GetDirectoryName(exePath);
            if (dir is not null)
            {
                var dllCand = Path.Combine(dir, "SAP2000v1.dll");
                if (File.Exists(dllCand))
                {
                    dllPath = dllCand;
                }
            }
        }

        return (exePath, exeVersion, dllPath);
    }

    [SupportedOSPlatform("windows")]
    private static string? TryReadRegistryLocalServer32()
    {
        try
        {
            using var key = Registry.ClassesRoot.OpenSubKey($@"CLSID\{Sap2000Clsid}\LocalServer32");
            var raw = key?.GetValue(null) as string;
            if (string.IsNullOrWhiteSpace(raw))
            {
                return null;
            }
            var trimmed = raw.Trim().Trim('"').Trim();
            return File.Exists(trimmed) ? trimmed : null;
        }
        catch
        {
            return null;
        }
    }

    public static Sap2000ApiBinding LoadOrGetBinding(string dllPath)
    {
        lock (Sync)
        {
            if (_cachedBinding is not null && string.Equals(_cachedBinding.DllPath, dllPath, StringComparison.OrdinalIgnoreCase))
            {
                return _cachedBinding;
            }

            if (!File.Exists(dllPath))
            {
                throw new Sap2000BlockedException("SAP2000_API_ASSEMBLY_MISSING", $"SAP2000v1.dll not found at '{dllPath}'.");
            }

            var asm = AssemblyLoadContext.Default.LoadFromAssemblyPath(dllPath);
            var binding = new Sap2000ApiBinding
            {
                Assembly = asm,
                DllPath = dllPath,
                HelperClass = RequireType(asm, "SAP2000v1.Helper"),
                HelperInterface = RequireType(asm, "SAP2000v1.cHelper"),
                OapiInterface = RequireType(asm, "SAP2000v1.cOAPI"),
                SapModelInterface = RequireType(asm, "SAP2000v1.cSapModel"),
                FileInterface = RequireType(asm, "SAP2000v1.cFile"),
                AnalyzeInterface = RequireType(asm, "SAP2000v1.cAnalyze"),
                PointObjInterface = RequireType(asm, "SAP2000v1.cPointObj"),
                FrameObjInterface = RequireType(asm, "SAP2000v1.cFrameObj"),
                AreaObjInterface = RequireType(asm, "SAP2000v1.cAreaObj"),
                LinkObjInterface = RequireType(asm, "SAP2000v1.cLinkObj"),
                PropMaterialInterface = RequireType(asm, "SAP2000v1.cPropMaterial"),
                PropFrameInterface = RequireType(asm, "SAP2000v1.cPropFrame"),
                PropAreaInterface = RequireType(asm, "SAP2000v1.cPropArea"),
                PropLinkInterface = RequireType(asm, "SAP2000v1.cPropLink"),
                ConstraintInterface = RequireType(asm, "SAP2000v1.cConstraint"),
                LoadPatternsInterface = RequireType(asm, "SAP2000v1.cLoadPatterns"),
                LoadCasesInterface = RequireType(asm, "SAP2000v1.cLoadCases"),
                ComboInterface = RequireType(asm, "SAP2000v1.cCombo"),
                MassSourceInterface = RequireType(asm, "SAP2000v1.cMassSource"),
                DatabaseTablesInterface = RequireType(asm, "SAP2000v1.cDatabaseTables"),
                ResultsInterface = RequireType(asm, "SAP2000v1.cAnalysisResults"),
                ResultsSetupInterface = RequireType(asm, "SAP2000v1.cAnalysisResultsSetup"),
                UnitsEnum = RequireType(asm, "SAP2000v1.eUnits"),
                ItemTypeElmEnum = RequireType(asm, "SAP2000v1.eItemTypeElm"),
                MatTypeEnum = RequireType(asm, "SAP2000v1.eMatType"),
                FramePropTypeEnum = RequireType(asm, "SAP2000v1.eFramePropType"),
                LinkPropTypeEnum = RequireType(asm, "SAP2000v1.eLinkPropType"),
                ConstraintTypeEnum = RequireType(asm, "SAP2000v1.eConstraintType"),
                ConstraintAxisEnum = RequireType(asm, "SAP2000v1.eConstraintAxis"),
                LoadPatternTypeEnum = RequireType(asm, "SAP2000v1.eLoadPatternType"),
                LoadCaseTypeEnum = RequireType(asm, "SAP2000v1.eLoadCaseType"),
                CNameTypeEnum = RequireType(asm, "SAP2000v1.eCNameType"),
            };

            _cachedBinding = binding;
            return binding;
        }
    }

    private static Type RequireType(Assembly asm, string fullName) =>
        asm.GetType(fullName)
        ?? throw new InvalidOperationException($"Type '{fullName}' was not found in '{asm.Location}'.");

    public static object? InvokeMethod(Type interfaceType, object target, string methodName, params object?[] args)
    {
        var method = interfaceType.GetMethod(methodName)
            ?? throw new MissingMethodException(interfaceType.FullName, methodName);
        try
        {
            return method.Invoke(target, args);
        }
        catch (TargetInvocationException tie) when (tie.InnerException is not null)
        {
            throw new InvalidOperationException(
                $"CSI OAPI call '{interfaceType.Name}.{methodName}' failed: {tie.InnerException.Message}",
                tie.InnerException);
        }
    }

    public static int InvokeIntReturn(Type interfaceType, object target, string methodName, params object?[] args)
    {
        var ret = InvokeMethod(interfaceType, target, methodName, args);
        if (ret is not int code)
        {
            throw new InvalidOperationException($"Expected Int32 return from '{interfaceType.Name}.{methodName}', got '{ret?.GetType().Name ?? "null"}'.");
        }
        if (code != 0)
        {
            throw new InvalidOperationException($"CSI OAPI call '{interfaceType.Name}.{methodName}' returned nonzero error code {code}.");
        }
        return code;
    }

    public static void SafeFinalReleaseComObject(object? comObject)
    {
        if (comObject is not null && OperatingSystem.IsWindows() && Marshal.IsComObject(comObject))
        {
            try
            {
                Marshal.FinalReleaseComObject(comObject);
            }
            catch
            {
                // Best-effort RCW cleanup on STA thread.
            }
        }
    }
}
