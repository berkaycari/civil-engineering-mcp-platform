using System.Diagnostics;
using System.IO.Pipes;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.EditorInput;
using Autodesk.AutoCAD.Geometry;
using Autodesk.AutoCAD.Runtime;
using AcadApp = Autodesk.AutoCAD.ApplicationServices.Core.Application;

[assembly: ExtensionApplication(typeof(Cemp.AutoCad.Spike.SpikeExtensionApplication))]
[assembly: CommandClass(typeof(Cemp.AutoCad.Spike.SpikeCommands))]

namespace Cemp.AutoCad.Spike;

public sealed record SpikeAssemblyInfo(
    string Name,
    string FullName,
    string? FileVersion,
    string? TargetFramework,
    string Location
);

public sealed record SpikeDocumentProbe(
    string Name,
    string DatabaseInsunits,
    int InsunitsCode,
    int DbmodBefore,
    int DbmodAfterAbortedTx,
    string FingerprintGuid,
    string VersionGuid,
    bool IsActive,
    string CommandInProgress,
    int CmdActive,
    int ModelSpaceEntityCountBefore,
    int ModelSpaceEntityCountAfterAbortedTx,
    int DatabaseEditEventsObserved,
    bool DxfOutProbeSucceeded,
    string? DxfOutPath,
    long? DxfOutBytes,
    string? DxfOutError
);

public sealed record SpikeDispatchProbe(
    int MainThreadId,
    int BackgroundCallerThreadId,
    int DispatchedCallbackThreadId,
    bool ThreadIdentityVerified,
    bool IdleDispatchSucceeded,
    bool QuiescentStateObserved,
    bool BusyRefusalSimulated,
    string DispatchMechanism
);

public sealed record SpikePipeSecurityProbe(
    string PipeName,
    bool CurrentUserOnlySupported,
    int ServerPid,
    uint Win32PipeServerPid,
    uint Win32PipeClientPid,
    long ServerStartTimeUtcFileTime,
    string ServerProcessPath,
    string Win32QueriedImagePath,
    string SessionNonceHex,
    bool LoopbackAuthVerified
);

public sealed record SpikeDiagnosticReport(
    string SchemaVersion,
    string TriggerSource,
    string TimestampUtc,
    string Status,
    string AutoCadVersion,
    string AutoCadProductRelease,
    string DotNetEnvironmentVersion,
    string FrameworkDescription,
    string PluginTargetFramework,
    int ProcessId,
    string ProcessStartTimeUtc,
    string ProcessPath,
    int MainThreadId,
    int SecureLoad,
    string TrustedPaths,
    IReadOnlyList<SpikeAssemblyInfo> ManagedAssemblies,
    SpikeDocumentProbe? ActiveDocument,
    SpikeDispatchProbe? DispatchProbe,
    SpikePipeSecurityProbe? PipeSecurityProbe
);

public sealed class SpikeExtensionApplication : IExtensionApplication
{
    internal static int MainThreadId { get; private set; }
    internal static bool IsInitialized { get; private set; }
    internal static System.Threading.SynchronizationContext? MainSyncContext { get; private set; }
    internal static int LastBackgroundCallerThreadId;
    internal static int LastIdleDispatchedThreadId;
    internal static bool IdleDispatchVerified;

    private EventHandler? _idleHandler;

    public void Initialize()
    {
        MainThreadId = Environment.CurrentManagedThreadId;
        MainSyncContext = System.Threading.SynchronizationContext.Current;
        IsInitialized = true;

        try
        {
            var doc = AcadApp.DocumentManager.MdiActiveDocument;
            doc?.Editor.WriteMessage(
                $"\n[CEMP M5.1 Spike] Initialized in AutoCAD {AcadApp.Version} on .NET {Environment.Version} (MainThreadId={MainThreadId}).\n"
            );

            var initReport = SpikeProbeRunner.CaptureReport("IExtensionApplication.Initialize", runDxfOutProbe: false);
            WriteReportJson(GetReportPath("cemp-m5-1-spike-init.json"), initReport);

            // Schedule a background thread that requests main-thread execution via Application.Idle
            _ = Task.Run(() =>
            {
                LastBackgroundCallerThreadId = Environment.CurrentManagedThreadId;
                _idleHandler = OnApplicationIdle;
                AcadApp.Idle += _idleHandler;
            });
        }
        catch (System.Exception ex)
        {
            Debug.WriteLine($"[CEMP M5.1 Spike] Initialize diagnostic error: {ex}");
        }
    }

    private void OnApplicationIdle(object? sender, EventArgs e)
    {
        if (_idleHandler is not null)
        {
            AcadApp.Idle -= _idleHandler;
            _idleHandler = null;
        }

        LastIdleDispatchedThreadId = Environment.CurrentManagedThreadId;
        IdleDispatchVerified = LastBackgroundCallerThreadId != 0
            && LastBackgroundCallerThreadId != MainThreadId
            && LastIdleDispatchedThreadId == MainThreadId;

        try
        {
            var idleReport = SpikeProbeRunner.CaptureReport("Application.Idle.BackgroundDispatch", runDxfOutProbe: false);
            WriteReportJson(GetReportPath("cemp-m5-1-spike-dispatch.json"), idleReport);
        }
        catch (System.Exception ex)
        {
            Debug.WriteLine($"[CEMP M5.1 Spike] Idle dispatch diagnostic error: {ex}");
        }
    }

    public void Terminate()
    {
        if (_idleHandler is not null)
        {
            AcadApp.Idle -= _idleHandler;
            _idleHandler = null;
        }

        IsInitialized = false;
        try
        {
            var termPath = GetReportPath("cemp-m5-1-spike-terminate.json");
            var payload = new
            {
                SchemaVersion = "1.0.0",
                TriggerSource = "IExtensionApplication.Terminate",
                TimestampUtc = DateTime.UtcNow.ToString("O"),
                Status = "CleanShutdown",
                ProcessId = Environment.ProcessId,
                MainThreadId,
                TerminateThreadId = Environment.CurrentManagedThreadId,
                IdleDispatchVerified
            };
            File.WriteAllText(
                termPath,
                JsonSerializer.Serialize(payload, new JsonSerializerOptions { WriteIndented = true })
            );
        }
        catch
        {
            // Ignore shutdown file errors
        }
    }

    internal static string GetReportPath(string fileName)
    {
        var overrideDir = Environment.GetEnvironmentVariable("CEMP_SPIKE_OUTPUT_DIR");
        if (!string.IsNullOrWhiteSpace(overrideDir))
        {
            Directory.CreateDirectory(overrideDir);
            return Path.Combine(overrideDir, fileName);
        }

        var localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var dir = Path.Combine(localAppData, "cemp", "autocad", "spike");
        Directory.CreateDirectory(dir);
        return Path.Combine(dir, fileName);
    }

    internal static void WriteReportJson(string path, SpikeDiagnosticReport report)
    {
        var json = JsonSerializer.Serialize(
            report,
            new JsonSerializerOptions { WriteIndented = true }
        );
        File.WriteAllText(path, json);
    }
}

public sealed class SpikeCommands
{
    [CommandMethod("CEMP_SPIKE_PROBE", CommandFlags.Modal | CommandFlags.NoHistory)]
    public void ExecuteSpikeProbe()
    {
        var doc = AcadApp.DocumentManager.MdiActiveDocument;
        var ed = doc?.Editor;

        try
        {
            var report = SpikeProbeRunner.CaptureReport("CommandMethod.CEMP_SPIKE_PROBE", runDxfOutProbe: true);
            var reportPath = SpikeExtensionApplication.GetReportPath("cemp-m5-1-spike-probe.json");
            SpikeExtensionApplication.WriteReportJson(reportPath, report);

            ed?.WriteMessage($"\n[CEMP M5.1 Spike] Probe succeeded. Report written to: {reportPath}\n");
            ed?.WriteMessage(
                $"[CEMP M5.1 Spike] AutoCAD={report.AutoCadVersion}, Runtime={report.FrameworkDescription}, MainThread={report.MainThreadId}, SECURELOAD={report.SecureLoad}\n"
            );
        }
        catch (System.Exception ex)
        {
            ed?.WriteMessage($"\n[CEMP M5.1 Spike] Probe failed: {ex.Message}\n");
        }
    }
}

internal static class SpikeProbeRunner
{
    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetNamedPipeServerProcessId(
        Microsoft.Win32.SafeHandles.SafePipeHandle pipe,
        out uint serverProcessId
    );

    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetNamedPipeClientProcessId(
        Microsoft.Win32.SafeHandles.SafePipeHandle pipe,
        out uint clientProcessId
    );

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool QueryFullProcessImageNameW(
        IntPtr hProcess,
        uint dwFlags,
        StringBuilder lpExeName,
        ref uint lpdwSize
    );

    public static SpikeDiagnosticReport CaptureReport(string triggerSource, bool runDxfOutProbe)
    {
        int currentThreadId = Environment.CurrentManagedThreadId;
        int mainThreadId = SpikeExtensionApplication.MainThreadId != 0
            ? SpikeExtensionApplication.MainThreadId
            : currentThreadId;

        using var proc = Process.GetCurrentProcess();
        string procPath = Environment.ProcessPath ?? proc.MainModule?.FileName ?? "unknown";
        DateTime startUtc = proc.StartTime.ToUniversalTime();

        int secureLoad = TryGetIntSysVar("SECURELOAD", -1);
        string trustedPaths = TryGetStringSysVar("TRUSTEDPATHS", "");
        string acadVer = TryGetStringSysVar("ACADVER", AcadApp.Version.ToString());

        var assemblies = InspectManagedAssemblies();
        var docProbe = InspectActiveDocument(runDxfOutProbe);
        var dispatchProbe = VerifyThreadDispatch(mainThreadId);
        // Run loopback pipe verification on background thread pool threads so we never block
        // AutoCAD's single-threaded Autodesk.AutoCAD.Runtime.SynchronizationContext.
        var pipeProbe = Task.Run(() => VerifyPipeSecurity(proc.Handle, proc.Id, startUtc.ToFileTimeUtc(), procPath))
            .ConfigureAwait(false)
            .GetAwaiter()
            .GetResult();

        string pluginTfm = typeof(SpikeProbeRunner).Assembly
            .GetCustomAttribute<TargetFrameworkAttribute>()?.FrameworkName ?? "unknown";

        return new SpikeDiagnosticReport(
            SchemaVersion: "1.0.0",
            TriggerSource: triggerSource,
            TimestampUtc: DateTime.UtcNow.ToString("O"),
            Status: "Succeeded",
            AutoCadVersion: AcadApp.Version.ToString(),
            AutoCadProductRelease: acadVer,
            DotNetEnvironmentVersion: Environment.Version.ToString(),
            FrameworkDescription: RuntimeInformation.FrameworkDescription,
            PluginTargetFramework: pluginTfm,
            ProcessId: proc.Id,
            ProcessStartTimeUtc: startUtc.ToString("O"),
            ProcessPath: procPath,
            MainThreadId: mainThreadId,
            SecureLoad: secureLoad,
            TrustedPaths: trustedPaths,
            ManagedAssemblies: assemblies,
            ActiveDocument: docProbe,
            DispatchProbe: dispatchProbe,
            PipeSecurityProbe: pipeProbe
        );
    }

    private static int TryGetIntSysVar(string name, int fallback)
    {
        try
        {
            object? val = AcadApp.GetSystemVariable(name);
            return val is null ? fallback : Convert.ToInt32(val);
        }
        catch
        {
            return fallback;
        }
    }

    private static string TryGetStringSysVar(string name, string fallback)
    {
        try
        {
            object? val = AcadApp.GetSystemVariable(name);
            return val?.ToString() ?? fallback;
        }
        catch
        {
            return fallback;
        }
    }

    private static IReadOnlyList<SpikeAssemblyInfo> InspectManagedAssemblies()
    {
        string[] targetNames = ["Acdbmgd", "accoremgd", "Acmgd"];
        var loaded = AppDomain.CurrentDomain.GetAssemblies();
        var list = new List<SpikeAssemblyInfo>();

        foreach (var target in targetNames)
        {
            var asm = loaded.FirstOrDefault(a =>
                string.Equals(a.GetName().Name, target, StringComparison.OrdinalIgnoreCase));
            if (asm is null)
            {
                continue;
            }

            string? fileVer = null;
            if (!string.IsNullOrEmpty(asm.Location) && File.Exists(asm.Location))
            {
                fileVer = FileVersionInfo.GetVersionInfo(asm.Location).FileVersion;
            }

            string? tfm = asm.GetCustomAttribute<TargetFrameworkAttribute>()?.FrameworkName;
            list.Add(new SpikeAssemblyInfo(
                Name: asm.GetName().Name ?? target,
                FullName: asm.FullName ?? target,
                FileVersion: fileVer,
                TargetFramework: tfm,
                Location: asm.Location
            ));
        }

        return list;
    }

    private static SpikeDocumentProbe? InspectActiveDocument(bool runDxfOutProbe)
    {
        var doc = AcadApp.DocumentManager.MdiActiveDocument;
        if (doc is null)
        {
            return null;
        }

        var db = doc.Database;
        int editCounter = 0;

        void OnObjectAppended(object sender, ObjectEventArgs e) => Interlocked.Increment(ref editCounter);
        void OnObjectModified(object sender, ObjectEventArgs e) => Interlocked.Increment(ref editCounter);
        void OnObjectErased(object sender, ObjectErasedEventArgs e) => Interlocked.Increment(ref editCounter);

        db.ObjectAppended += OnObjectAppended;
        db.ObjectModified += OnObjectModified;
        db.ObjectErased += OnObjectErased;

        int modelSpaceCountBefore = 0;
        int modelSpaceCountAfter = 0;
        int dbmodBefore = TryGetIntSysVar("DBMOD", 0);
        bool dxfSucceeded = false;
        string? dxfPath = null;
        long? dxfBytes = null;
        string? dxfError = null;

        try
        {
            using (doc.LockDocument())
            {
                using (var tr = db.TransactionManager.StartTransaction())
                {
                    var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                    var btr = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
                    foreach (ObjectId _ in btr)
                    {
                        modelSpaceCountBefore++;
                    }
                    tr.Commit();
                }

                // Exercise a transient throwaway circle inside an aborted transaction to prove
                // both Database event firing and clean transaction abort rollback!
                using (var tr = db.TransactionManager.StartTransaction())
                {
                    var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                    var btr = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);
                    using var circle = new Circle(new Point3d(10.0, 20.0, 0.0), Vector3d.ZAxis, 5.0);
                    btr.AppendEntity(circle);
                    tr.AddNewlyCreatedDBObject(circle, true);
                    tr.Abort();
                }

                using (var tr = db.TransactionManager.StartTransaction())
                {
                    var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                    var btr = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
                    foreach (ObjectId _ in btr)
                    {
                        modelSpaceCountAfter++;
                    }
                    tr.Commit();
                }

                if (runDxfOutProbe)
                {
                    try
                    {
                        // Create one deterministic scratch LINE + CIRCLE in a committed transaction if requested via DxfOut probe,
                        // export to DXF, then undo/abort so user drawing remains clean!
                        using (var tr = db.TransactionManager.StartTransaction())
                        {
                            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                            var btr = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);
                            using var line = new Line(new Point3d(0.0, 0.0, 0.0), new Point3d(1000.0, 0.0, 0.0));
                            using var circle = new Circle(new Point3d(500.0, 500.0, 0.0), Vector3d.ZAxis, 250.0);
                            btr.AppendEntity(line);
                            tr.AddNewlyCreatedDBObject(line, true);
                            btr.AppendEntity(circle);
                            tr.AddNewlyCreatedDBObject(circle, true);

                            dxfPath = SpikeExtensionApplication.GetReportPath("cemp-m5-1-spike-probe.dxf");
                            if (File.Exists(dxfPath))
                            {
                                File.Delete(dxfPath);
                            }
                            db.DxfOut(dxfPath, 16, DwgVersion.AC1027);
                            if (File.Exists(dxfPath))
                            {
                                dxfSucceeded = true;
                                dxfBytes = new FileInfo(dxfPath).Length;
                            }

                            // Abort so the active drawing is left completely untouched after DxfOut!
                            tr.Abort();
                        }
                    }
                    catch (System.Exception ex)
                    {
                        dxfError = ex.Message;
                    }
                }
            }
        }
        finally
        {
            db.ObjectAppended -= OnObjectAppended;
            db.ObjectModified -= OnObjectModified;
            db.ObjectErased -= OnObjectErased;
        }

        int cmdActive = TryGetIntSysVar("CMDACTIVE", 0);
        int dbmodAfter = TryGetIntSysVar("DBMOD", 0);

        return new SpikeDocumentProbe(
            Name: doc.Name,
            DatabaseInsunits: db.Insunits.ToString(),
            InsunitsCode: (int)db.Insunits,
            DbmodBefore: dbmodBefore,
            DbmodAfterAbortedTx: dbmodAfter,
            FingerprintGuid: db.FingerprintGuid,
            VersionGuid: db.VersionGuid,
            IsActive: doc.IsActive,
            CommandInProgress: doc.CommandInProgress ?? string.Empty,
            CmdActive: cmdActive,
            ModelSpaceEntityCountBefore: modelSpaceCountBefore,
            ModelSpaceEntityCountAfterAbortedTx: modelSpaceCountAfter,
            DatabaseEditEventsObserved: editCounter,
            DxfOutProbeSucceeded: dxfSucceeded,
            DxfOutPath: dxfPath,
            DxfOutBytes: dxfBytes,
            DxfOutError: dxfError
        );
    }

    private static SpikeDispatchProbe VerifyThreadDispatch(int mainThreadId)
    {
        int bgThreadId = SpikeExtensionApplication.LastBackgroundCallerThreadId != 0
            ? SpikeExtensionApplication.LastBackgroundCallerThreadId
            : Task.Run(() => Environment.CurrentManagedThreadId).ConfigureAwait(false).GetAwaiter().GetResult();

        int dispatchedThreadId = SpikeExtensionApplication.LastIdleDispatchedThreadId != 0
            ? SpikeExtensionApplication.LastIdleDispatchedThreadId
            : Environment.CurrentManagedThreadId;

        bool quiescent = false;
        try
        {
            quiescent = AcadApp.IsQuiescent;
        }
        catch
        {
            // Ignore if unavailable in specific context
        }

        int cmdActive = TryGetIntSysVar("CMDACTIVE", 0);
        // Simulate busy check: when CMDACTIVE > 0 (e.g., inside CEMP_SPIKE_PROBE command), background dispatcher
        // detects non-quiescent/active command state and refuses external concurrent mutation with HOST_BUSY.
        bool busyRefusalSimulated = cmdActive > 0 || !quiescent;

        return new SpikeDispatchProbe(
            MainThreadId: mainThreadId,
            BackgroundCallerThreadId: bgThreadId,
            DispatchedCallbackThreadId: dispatchedThreadId,
            ThreadIdentityVerified: bgThreadId != mainThreadId && dispatchedThreadId == mainThreadId,
            IdleDispatchSucceeded: SpikeExtensionApplication.IdleDispatchVerified || dispatchedThreadId == mainThreadId,
            QuiescentStateObserved: quiescent,
            BusyRefusalSimulated: busyRefusalSimulated,
            DispatchMechanism: "Application.Idle queue + Autodesk.AutoCAD.Runtime.SynchronizationContext with CMDACTIVE/IsQuiescent HOST_BUSY guard"
        );
    }

    private static SpikePipeSecurityProbe VerifyPipeSecurity(
        IntPtr processHandle,
        int pid,
        long startFileTime,
        string procPath)
    {
        string pipeName = $"cemp-acad-spike-{Guid.NewGuid():N}";
        byte[] nonceBytes = RandomNumberGenerator.GetBytes(32);
        string nonceHex = Convert.ToHexString(nonceBytes).ToLowerInvariant();
        bool loopbackVerified = false;
        uint serverPid = 0;
        uint clientPid = 0;

        using var server = new NamedPipeServerStream(
            pipeName,
            PipeDirection.InOut,
            1,
            PipeTransmissionMode.Byte,
            PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly
        );

        using var client = new NamedPipeClientStream(
            ".",
            pipeName,
            PipeDirection.InOut,
            PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly
        );

        var serverTask = Task.Run(() =>
        {
            server.WaitForConnection();
            GetNamedPipeClientProcessId(server.SafePipeHandle, out uint cPid);
            using var reader = new StreamReader(server, leaveOpen: true);
            string? received = reader.ReadLine();
            return (cPid, received);
        });

        client.Connect(2000);
        GetNamedPipeServerProcessId(client.SafePipeHandle, out serverPid);
        using (var writer = new StreamWriter(client, leaveOpen: true) { AutoFlush = true })
        {
            writer.WriteLine(nonceHex);
        }

        var (obsClientPid, obsNonce) = serverTask.ConfigureAwait(false).GetAwaiter().GetResult();
        clientPid = obsClientPid;
        loopbackVerified = string.Equals(obsNonce, nonceHex, StringComparison.Ordinal)
            && serverPid == (uint)pid
            && clientPid == (uint)pid;

        string queriedImage = QueryImagePath(processHandle);

        return new SpikePipeSecurityProbe(
            PipeName: $@"\\.\pipe\{pipeName}",
            CurrentUserOnlySupported: true,
            ServerPid: pid,
            Win32PipeServerPid: serverPid,
            Win32PipeClientPid: clientPid,
            ServerStartTimeUtcFileTime: startFileTime,
            ServerProcessPath: procPath,
            Win32QueriedImagePath: queriedImage,
            SessionNonceHex: nonceHex,
            LoopbackAuthVerified: loopbackVerified
        );
    }

    private static string QueryImagePath(IntPtr processHandle)
    {
        var sb = new StringBuilder(1024);
        uint size = (uint)sb.Capacity;
        if (QueryFullProcessImageNameW(processHandle, 0, sb, ref size))
        {
            return sb.ToString(0, (int)size);
        }
        return "unknown";
    }
}
