namespace Cemp.AutoCad.Worker;

public static class Program
{
    public static async Task<int> Main(string[] args)
    {
        string? instanceDirOverride = null;
        bool allowTestHost = false;

        for (int i = 0; i < args.Length; i++)
        {
            if (args[i] == "--instance-dir" && i + 1 < args.Length)
            {
                instanceDirOverride = args[++i];
            }
            else if (args[i] == "--allow-test-host")
            {
                allowTestHost = true;
            }
        }

        using Stream stdin = Console.OpenStandardInput();
        using Stream stdout = Console.OpenStandardOutput();

        var host = new AutoCadWorkerHost(
            stdin,
            stdout,
            Console.Error,
            instanceDirOverride,
            allowTestHost);

        using var cts = new CancellationTokenSource();
        Console.CancelKeyPress += (_, e) =>
        {
            e.Cancel = true;
            cts.Cancel();
        };

        return await host.RunAsync(cts.Token).ConfigureAwait(false);
    }
}
