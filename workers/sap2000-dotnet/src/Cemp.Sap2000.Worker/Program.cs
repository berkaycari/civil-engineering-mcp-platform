using System.Runtime.InteropServices;
using System.Text;
using Cemp.Sap2000.Core;
using Microsoft.Win32.SafeHandles;

namespace Cemp.Sap2000.Worker;

public static class Program
{
    private const int StdOutputHandle = -11;
    private const int StdErrorHandle = -12;
    private const uint DuplicateSameAccess = 2;
    private static readonly UTF8Encoding IpcEncoding = new(encoderShouldEmitUTF8Identifier: false);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr GetStdHandle(int nStdHandle);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetStdHandle(int nStdHandle, IntPtr hHandle);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr GetCurrentProcess();

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool DuplicateHandle(
        IntPtr hSourceProcessHandle,
        IntPtr hSourceHandle,
        IntPtr hTargetProcessHandle,
        out IntPtr lpTargetHandle,
        uint dwDesiredAccess,
        bool bInheritHandle,
        uint dwOptions);

    private static TextWriter IsolateIpcStdout()
    {
        if (OperatingSystem.IsWindows())
        {
            var invalid = new IntPtr(-1);
            var hStdOut = GetStdHandle(StdOutputHandle);
            var hStdErr = GetStdHandle(StdErrorHandle);
            if (hStdOut != IntPtr.Zero && hStdOut != invalid &&
                hStdErr != IntPtr.Zero && hStdErr != invalid)
            {
                var curProc = GetCurrentProcess();
                if (DuplicateHandle(
                        curProc,
                        hStdOut,
                        curProc,
                        out var dupOut,
                        0,
                        bInheritHandle: false,
                        DuplicateSameAccess))
                {
                    SetStdHandle(StdOutputHandle, hStdErr);
                    Console.SetOut(Console.Error);
                    var safeHandle = new SafeFileHandle(dupOut, ownsHandle: true);
                    var stream = new FileStream(safeHandle, FileAccess.Write);
                    var writer = new StreamWriter(
                        stream,
                        IpcEncoding)
                    {
                        AutoFlush = true,
                    };
                    return writer;
                }
            }
        }

        var fallback = new StreamWriter(Console.OpenStandardOutput(), IpcEncoding, leaveOpen: true)
        {
            AutoFlush = true,
        };
        Console.SetOut(Console.Error);
        return fallback;
    }

    public static int Main(string[] args)
    {
        using var ipcOut = IsolateIpcStdout();
        var allowMockHost = args.Any(a => string.Equals(a, "--allow-mock-host", StringComparison.Ordinal));
        ISap2000Session session = allowMockHost
            ? new MockSap2000Session()
            : new StaComSap2000Session();

        try
        {
            // The Rust worker transport sends UTF-8 regardless of the Windows console code page.
            using var ipcIn = new StreamReader(Console.OpenStandardInput(), IpcEncoding, leaveOpen: true);
            var engine = new Sap2000WorkerEngine(session);
            return engine.RunLoop(ipcIn, ipcOut);
        }
        finally
        {
            if (session is IDisposable disposable)
            {
                disposable.Dispose();
            }
        }
    }
}
