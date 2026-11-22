using Cemp.Sap2000.Core;

namespace Cemp.Sap2000.Worker;

public static class Program
{
    public static int Main(string[] args)
    {
        var allowMockHost = args.Any(a => string.Equals(a, "--allow-mock-host", StringComparison.Ordinal));
        ISap2000Session session = allowMockHost
            ? new MockSap2000Session()
            : new StaComSap2000Session();

        try
        {
            var engine = new Sap2000WorkerEngine(session);
            return engine.RunLoop(Console.In, Console.Out);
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
