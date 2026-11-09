using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core;

public static class InstanceDiscovery
{
    public const string InstanceDirEnvVar = "CEMP_AUTOCAD_INSTANCE_DIR";

    private static readonly HashSet<string> AllowedHostBinaries = new(StringComparer.OrdinalIgnoreCase)
    {
        "acad.exe",
        "accoreconsole.exe",
        // Permitted in automated test suites when explicitly enabled via CEMP_AUTOCAD_ALLOW_TEST_HOST=1
        "Cemp.AutoCad.Tests.exe",
        "dotnet.exe"
    };

    private static readonly HashSet<string> RejectedLtOrVerticalBinaries = new(StringComparer.OrdinalIgnoreCase)
    {
        "acadlt.exe",
        "aclt.exe"
    };

    private static readonly HashSet<string> SupportedProductSeries = new(StringComparer.OrdinalIgnoreCase)
    {
        "R25.0",
        "R26.0"
    };

    public static string GetInstanceDirectory(string? overrideDirectory = null)
    {
        if (!string.IsNullOrWhiteSpace(overrideDirectory))
        {
            return overrideDirectory;
        }

        string? envDir = Environment.GetEnvironmentVariable(InstanceDirEnvVar);
        if (!string.IsNullOrWhiteSpace(envDir))
        {
            return envDir;
        }

        string localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        return Path.Combine(localAppData, "cemp", "autocad", "instances");
    }

    public static string GenerateNonceHex()
    {
        byte[] bytes = RandomNumberGenerator.GetBytes(32);
        return Convert.ToHexStringLower(bytes);
    }

    public static string WriteInstanceRecord(AutoCadInstanceRecord record, string? overrideDirectory = null)
    {
        record.ValidateSyntax();
        string dir = GetInstanceDirectory(overrideDirectory);
        Directory.CreateDirectory(dir);

        string filePath = Path.Combine(dir, $"instance-{record.Pid}-{record.InstanceId}.json");
        string tempPath = Path.Combine(dir, $".tmp-{Guid.NewGuid():N}.json");
        string json = JsonSerializer.Serialize(record, new JsonSerializerOptions
        {
            WriteIndented = true
        });

        File.WriteAllText(tempPath, json, Encoding.UTF8);
        File.Move(tempPath, filePath, overwrite: true);
        return filePath;
    }

    public static void DeleteInstanceRecord(string? filePath)
    {
        if (string.IsNullOrWhiteSpace(filePath))
        {
            return;
        }

        try
        {
            if (File.Exists(filePath))
            {
                File.Delete(filePath);
            }
        }
        catch
        {
            // Best-effort cleanup on shutdown; stale records are safely detected by PID + start time.
        }
    }

    public static (List<AutoCadInstanceRecord> ValidRecords, List<SkippedInstanceDiagnostic> Skipped) DiscoverValidRecords(
        string? overrideDirectory = null,
        bool allowTestHostProcess = false,
        bool cleanupStaleRecords = false)
    {
        string dir = GetInstanceDirectory(overrideDirectory);
        var valid = new List<AutoCadInstanceRecord>();
        var skipped = new List<SkippedInstanceDiagnostic>();

        if (!Directory.Exists(dir))
        {
            return (valid, skipped);
        }

        bool allowTestHost = allowTestHostProcess
            || string.Equals(Environment.GetEnvironmentVariable("CEMP_AUTOCAD_ALLOW_TEST_HOST"), "1", StringComparison.Ordinal);

        string[] files = Directory.GetFiles(dir, "*.json", SearchOption.TopDirectoryOnly);
        Array.Sort(files, StringComparer.Ordinal);

        foreach (string file in files)
        {
            string fileName = Path.GetFileName(file);
            if (fileName.StartsWith('.'))
            {
                continue;
            }

            AutoCadInstanceRecord? record;
            try
            {
                string raw = File.ReadAllText(file, Encoding.UTF8);
                record = JsonSerializer.Deserialize<AutoCadInstanceRecord>(raw, JsonFraming.DefaultOptions);
                if (record is null)
                {
                    skipped.Add(new SkippedInstanceDiagnostic
                    {
                        RecordFile = fileName,
                        ReasonCode = "MALFORMED_INSTANCE_RECORD",
                        Message = "Deserialized instance record was null."
                    });
                    continue;
                }
                record.ValidateSyntax();
            }
            catch (Exception ex)
            {
                skipped.Add(new SkippedInstanceDiagnostic
                {
                    RecordFile = fileName,
                    ReasonCode = "MALFORMED_INSTANCE_RECORD",
                    Message = ex.Message
                });
                continue;
            }

            if (ValidateHostBinaryAndSeries(record, allowTestHost, out string? rejectCode, out string? rejectMessage))
            {
                // Valid binary and series; now verify live process & start time
            }
            else
            {
                skipped.Add(new SkippedInstanceDiagnostic
                {
                    RecordFile = fileName,
                    ReasonCode = rejectCode ?? "UNSUPPORTED_HOST_PRODUCT",
                    Message = rejectMessage ?? "Unsupported host binary or series."
                });
                continue;
            }

            if (!VerifyLiveProcessIdentity(record, allowTestHost, out string? pidCode, out string? pidMessage))
            {
                if (cleanupStaleRecords && pidCode == "PROCESS_NOT_RUNNING")
                {
                    DeleteInstanceRecord(file);
                }
                skipped.Add(new SkippedInstanceDiagnostic
                {
                    RecordFile = fileName,
                    ReasonCode = pidCode ?? "STALE_INSTANCE_PROCESS",
                    Message = pidMessage ?? "Process is no longer alive or PID was recycled."
                });
                continue;
            }

            valid.Add(record);
        }

        return (valid, skipped);
    }

    public static bool ValidateHostBinaryAndSeries(
        AutoCadInstanceRecord record,
        bool allowTestHost,
        out string? errorCode,
        out string? errorMessage)
    {
        string exeName = Path.GetFileName(record.ExecutablePath);
        if (string.IsNullOrWhiteSpace(exeName))
        {
            errorCode = "INVALID_EXECUTABLE_PATH";
            errorMessage = "Instance record executable_path is empty.";
            return false;
        }

        if (RejectedLtOrVerticalBinaries.Contains(exeName)
            || record.ProductName.Contains("AutoCAD LT", StringComparison.OrdinalIgnoreCase))
        {
            errorCode = "UNSUPPORTED_HOST_PRODUCT";
            errorMessage = $"Host product '{record.ProductName}' ({exeName}) is not supported; full AutoCAD is required.";
            return false;
        }

        bool isProdHost = string.Equals(exeName, "acad.exe", StringComparison.OrdinalIgnoreCase)
            || string.Equals(exeName, "accoreconsole.exe", StringComparison.OrdinalIgnoreCase);

        if (!isProdHost && !(allowTestHost && AllowedHostBinaries.Contains(exeName)))
        {
            errorCode = "UNSUPPORTED_HOST_PRODUCT";
            errorMessage = $"Host executable '{exeName}' is not an approved AutoCAD executable.";
            return false;
        }

        if (!SupportedProductSeries.Contains(record.ProductSeries))
        {
            errorCode = "UNSUPPORTED_HOST_VERSION";
            errorMessage = $"AutoCAD series '{record.ProductSeries}' is not in the verified compatibility set (R25.0, R26.0).";
            return false;
        }

        errorCode = null;
        errorMessage = null;
        return true;
    }

    public static bool VerifyLiveProcessIdentity(
        AutoCadInstanceRecord record,
        bool allowTestHost,
        out string? errorCode,
        out string? errorMessage)
    {
        Process process;
        try
        {
            process = Process.GetProcessById(record.Pid);
        }
        catch (ArgumentException)
        {
            errorCode = "PROCESS_NOT_RUNNING";
            errorMessage = $"Process PID {record.Pid} is not running.";
            return false;
        }
        catch (Exception ex)
        {
            errorCode = "PROCESS_QUERY_FAILED";
            errorMessage = ex.Message;
            return false;
        }

        using (process)
        {
            try
            {
                if (process.HasExited)
                {
                    errorCode = "PROCESS_NOT_RUNNING";
                    errorMessage = $"Process PID {record.Pid} has exited.";
                    return false;
                }

                long actualStartFileTime = process.StartTime.ToFileTimeUtc();
                // Allow up to 10ms (100_000 filetime ticks) tolerance for OS clock granularity
                if (Math.Abs(actualStartFileTime - record.ProcessStartTimeUtcFileTime) > 100_000)
                {
                    errorCode = "STALE_PID_REUSED";
                    errorMessage = $"Process PID {record.Pid} start time mismatch (recorded {record.ProcessStartTimeUtcFileTime}, actual {actualStartFileTime}).";
                    return false;
                }

                string? actualImagePath = TryGetProcessImagePath(record.Pid);
                if (!string.IsNullOrWhiteSpace(actualImagePath))
                {
                    string actualExeName = Path.GetFileName(actualImagePath);
                    string expectedExeName = Path.GetFileName(record.ExecutablePath);
                    if (!string.Equals(actualExeName, expectedExeName, StringComparison.OrdinalIgnoreCase)
                        && !(allowTestHost && AllowedHostBinaries.Contains(actualExeName)))
                    {
                        errorCode = "PROCESS_IMAGE_MISMATCH";
                        errorMessage = $"Process PID {record.Pid} executable '{actualExeName}' does not match recorded '{expectedExeName}'.";
                        return false;
                    }
                }
            }
            catch (Exception ex)
            {
                errorCode = "PROCESS_VALIDATION_ERROR";
                errorMessage = ex.Message;
                return false;
            }
        }

        errorCode = null;
        errorMessage = null;
        return true;
    }

    public static AutoCadInstanceRecord SelectTargetInstance(
        string? requestedInstanceId,
        string? overrideDirectory = null,
        bool allowTestHostProcess = false)
    {
        var (valid, skipped) = DiscoverValidRecords(overrideDirectory, allowTestHostProcess);

        if (!string.IsNullOrWhiteSpace(requestedInstanceId))
        {
            AutoCadInstanceRecord? match = valid.FirstOrDefault(
                r => string.Equals(r.InstanceId, requestedInstanceId, StringComparison.Ordinal));
            if (match is not null)
            {
                return match;
            }

            throw new HostExecutionException(
                "INSTANCE_NOT_FOUND",
                $"Requested AutoCAD instance '{requestedInstanceId}' was not found among {valid.Count} active instance(s).",
                retryable: false);
        }

        if (valid.Count == 0)
        {
            // Check if a record was skipped specifically due to UNSUPPORTED_HOST_PRODUCT or UNSUPPORTED_HOST_VERSION
            SkippedInstanceDiagnostic? unsupported = skipped.FirstOrDefault(
                s => s.ReasonCode is "UNSUPPORTED_HOST_PRODUCT" or "UNSUPPORTED_HOST_VERSION");
            if (unsupported is not null)
            {
                throw new HostExecutionException(unsupported.ReasonCode, unsupported.Message, retryable: false);
            }

            throw new HostExecutionException(
                "NO_AUTOCAD_INSTANCE",
                "No running AutoCAD instance with the CEMP plugin loaded was discovered.",
                retryable: true);
        }

        if (valid.Count > 1)
        {
            string ids = string.Join(", ", valid.Select(v => v.InstanceId));
            throw new HostExecutionException(
                "AMBIGUOUS_INSTANCE",
                $"Multiple AutoCAD instances ({valid.Count}: {ids}) are active; specify instance_id explicitly.",
                retryable: false);
        }

        return valid[0];
    }

    public static string? TryGetProcessImagePath(int pid)
    {
        if (!OperatingSystem.IsWindows())
        {
            return null;
        }

        nint handle = OpenProcess(ProcessQueryLimitedInformation, false, (uint)pid);
        if (handle == nint.Zero)
        {
            return null;
        }

        try
        {
            var sb = new StringBuilder(1024);
            uint size = (uint)sb.Capacity;
            if (QueryFullProcessImageNameW(handle, 0, sb, ref size))
            {
                return sb.ToString(0, (int)size);
            }
            return null;
        }
        finally
        {
            _ = CloseHandle(handle);
        }
    }

    private const uint ProcessQueryLimitedInformation = 0x1000;

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern nint OpenProcess(uint dwDesiredAccess, bool bInheritHandle, uint dwProcessId);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool QueryFullProcessImageNameW(
        nint hProcess,
        uint dwFlags,
        StringBuilder lpExeName,
        ref uint lpdwSize);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(nint hObject);
}
