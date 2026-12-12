using System.Security.Cryptography;
using Cemp.AutoCad.Core.Mutation;

namespace Cemp.AutoCad.Core;

public static class DrawingRecovery
{
    public static string Digest(string source, string destination, string documentState)
    {
        if (string.Equals(Path.GetFullPath(source), Path.GetFullPath(destination), StringComparison.OrdinalIgnoreCase))
            throw new HostExecutionException("INVALID_TARGET", "Recovery requires a separate drawing.");
        return PreviewTokenHelper.ComputeCanonicalSha256(new
        {
            documentState,
            sourceSha = Hash(source),
            destinationSha = File.Exists(destination) ? Hash(destination) : null,
        });
    }

    public static string Hash(string path)
    {
        using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
        return Convert.ToHexStringLower(SHA256.HashData(file));
    }

    // The host must close both databases before publishing. No attempt to modify the input.
    public static void Publish(string source, string destination, bool overwrite, string state,
        string expected, Func<string, (int Entities, int Units)> write,
        Func<string, (int Entities, int Units)> reopen)
    {
        void CheckInputs()
        {
            if (!string.Equals(expected, Digest(source, destination, state), StringComparison.OrdinalIgnoreCase))
                throw new HostExecutionException("STALE_DRAWING_CONTEXT", "Recovery source or destination changed.");
        }
        CheckInputs();
        var dir = Path.GetDirectoryName(Path.GetFullPath(destination))!;
        string staged = Path.Combine(dir, $"cemp-recovery-{Guid.NewGuid():N}{Path.GetExtension(destination)}");
        try
        {
            var before = write(staged);
            if (!File.Exists(staged) || new FileInfo(staged).Length == 0 || reopen(staged) != before)
                throw new HostExecutionException("READBACK_MISMATCH", "Reopened drawing differs in entity count or insertion units.");
            CheckInputs();
            File.Move(staged, destination, overwrite);
        }
        finally
        {
            if (File.Exists(staged)) File.Delete(staged);
        }
    }
}
