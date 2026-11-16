using System.Diagnostics;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.Runtime;

[assembly: ExtensionApplication(typeof(Cemp.AutoCad.Plugin.AutoCadPluginApplication))]
[assembly: CommandClass(typeof(Cemp.AutoCad.Plugin.AutoCadPluginApplication))]
#endif

namespace Cemp.AutoCad.Plugin;

public sealed class AutoCadPluginApplication
#if AUTOCAD_SDK_AVAILABLE
    : IExtensionApplication
#endif
{
    private static AutoCadPluginApplication? _current;

    private MainThreadDispatcher? _dispatcher;
    private AutoCadDrawingSession? _session;
    private NamedPipeBridgeServer? _bridgeServer;
    private AutoCadInstanceRecord? _instanceRecord;
    private string? _instanceRecordPath;

    public static AutoCadPluginApplication? Current => _current;

    public void Initialize()
    {
        _current = this;
        using Process proc = Process.GetCurrentProcess();

        int mainThreadId = Environment.CurrentManagedThreadId;
        System.Threading.SynchronizationContext? mainSyncContext = System.Threading.SynchronizationContext.Current;

        string instanceId = $"acad-{proc.Id}-{Guid.NewGuid().ToString("N")[..12]}";
        string pipeName = $"cemp-acad-{Guid.NewGuid():N}";
        string nonceHex = InstanceDiscovery.GenerateNonceHex();

        string productVersion = "26.0.0.0";
#if AUTOCAD_SDK_AVAILABLE
        try
        {
            productVersion = Application.Version.ToString();
        }
        catch
        {
            // Keep default if unavailable
        }
#endif

        _dispatcher = new MainThreadDispatcher(mainThreadId, mainSyncContext);
        _session = new AutoCadDrawingSession(instanceId);
        _bridgeServer = new NamedPipeBridgeServer(
            _session,
            _dispatcher,
            pipeName,
            nonceHex,
            maxFrameBytes: BridgeProtocolConstants.MaxAllowedBridgeFrameBytes);

        _instanceRecord = new AutoCadInstanceRecord
        {
            SchemaVersion = "1.0",
            InstanceId = instanceId,
            Pid = proc.Id,
            ProcessStartTimeUtcFileTime = proc.StartTime.ToFileTimeUtc(),
            ProcessStartTimeUtc = proc.StartTime.ToUniversalTime().ToString("O"),
            ExecutablePath = Environment.ProcessPath ?? proc.MainModule?.FileName ?? "acad.exe",
            ProductName = "AutoCAD 2027",
            ProductSeries = "R26.0",
            ProductVersion = productVersion,
            HostedRuntime = System.Runtime.InteropServices.RuntimeInformation.FrameworkDescription,
            PluginVersion = BridgeProtocolConstants.PluginVersion,
            BridgeProtocolVersion = BridgeProtocolConstants.ProtocolId,
            PipeName = pipeName,
            HandshakeNonceHex = nonceHex
        };

        _instanceRecordPath = InstanceDiscovery.WriteInstanceRecord(_instanceRecord);
    }

    public void Terminate()
    {
        InstanceDiscovery.DeleteInstanceRecord(_instanceRecordPath);
        _instanceRecordPath = null;

        try
        {
            _bridgeServer?.Dispose();
        }
        catch
        {
            // Best-effort bridge shutdown
        }
        _bridgeServer = null;

        try
        {
            _session?.Dispose();
        }
        catch
        {
            // Best-effort session cleanup
        }
        _session = null;

        try
        {
            _dispatcher?.Dispose();
        }
        catch
        {
            // Best-effort dispatcher cleanup
        }
        _dispatcher = null;
    }

#if AUTOCAD_SDK_AVAILABLE
    [CommandMethod("CEMP_AUTOCAD_BRIDGE_STATUS", CommandFlags.Modal)]
    public static void CommandBridgeStatus()
    {
        AutoCadPluginApplication? app = _current;
        if (app?._bridgeServer is null || app._instanceRecord is null)
        {
            return;
        }

        BridgeDiagnosticsSnapshot diag = app._bridgeServer.GetDiagnostics();
        string json = JsonSerializer.Serialize(new
        {
            diag.InstanceId,
            diag.PipeName,
            diag.ProtocolVersion,
            diag.PluginVersion,
            diag.IsListening,
            diag.IsClientConnected,
            diag.TotalConnectionsAccepted,
            diag.TotalUnauthorizedRejections,
            diag.TotalCommandsExecuted,
            diag.LastCorrelationId,
            diag.LastCommand,
            diag.LastStatus,
            diag.LastErrorCode,
            InstanceRecordPath = app._instanceRecordPath
        }, new JsonSerializerOptions { WriteIndented = true });

        Document? doc = Application.DocumentManager?.MdiActiveDocument;
        doc?.Editor?.WriteMessage($"\n[CEMP_AUTOCAD_BRIDGE_STATUS] {json}\n");

        string? outDir = Environment.GetEnvironmentVariable("CEMP_AUTOCAD_DIAG_DIR");
        if (!string.IsNullOrWhiteSpace(outDir))
        {
            Directory.CreateDirectory(outDir);
            File.WriteAllText(Path.Combine(outDir, "cemp-autocad-bridge-status.json"), json, Encoding.UTF8);
        }
    }

    [CommandMethod("CEMP_AUTOCAD_WAIT_REQUESTS", CommandFlags.Session)]
    public static void CommandWaitRequests()
    {
        AutoCadPluginApplication? app = _current;
        if (app?._dispatcher is null || app._bridgeServer is null)
        {
            return;
        }

        string? signalFile = Environment.GetEnvironmentVariable("CEMP_AUTOCAD_WAIT_DONE_FILE");
        int maxWaitMs = 6000;
        if (int.TryParse(Environment.GetEnvironmentVariable("CEMP_AUTOCAD_WAIT_MS"), out int parsed) && parsed > 100)
        {
            maxWaitMs = Math.Min(parsed, 30000);
        }

        Stopwatch sw = Stopwatch.StartNew();
        while (sw.ElapsedMilliseconds < maxWaitMs)
        {
            app._dispatcher.DrainQueueOnMainThread();
            if (!string.IsNullOrWhiteSpace(signalFile) && File.Exists(signalFile))
            {
                app._dispatcher.DrainQueueOnMainThread();
                break;
            }
            int remaining = (int)Math.Max(1, Math.Min(50, maxWaitMs - sw.ElapsedMilliseconds));
            app._dispatcher.WorkAvailableHandle.WaitOne(remaining);
        }
    }
#endif
}
