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

    private static (TextWriter Writer, bool OwnsWriter) IsolateIpcStdout()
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
                        new UTF8Encoding(encoderShouldEmitUTF8Identifier: false))
                    {
                        AutoFlush = true,
                    };
                    return (writer, true);
                }
            }
        }

        var fallback = Console.Out;
        Console.SetOut(Console.Error);
        return (fallback, false);
    }

    public static int Main(string[] args)
    {
        var (ipcOut, ownsWriter) = IsolateIpcStdout();
        var allowMockHost = args.Any(a => string.Equals(a, "--allow-mock-host", StringComparison.Ordinal));
        ISap2000Session session = allowMockHost
            ? new MockSap2000Session()
            : new StaComSap2000Session();

        try
        {
            var engine = new Sap2000WorkerEngine(session);
            return engine.RunLoop(Console.In, ipcOut);
        }
        finally
        {
            if (session is IDisposable disposable)
            {
                disposable.Dispose();
            }
            if (ownsWriter)
            {
                ipcOut.Dispose();
            }
        }
    }
}
