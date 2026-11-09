using System.Security.Cryptography;
using System.Text;

namespace Cemp.AutoCad.Core.Inspection;

public static class DrawingStateDigest
{
    public static string ComputeDigest(string documentId, int dbmod, long editCounter, IEnumerable<string> entitySignatures)
    {
        using var sha256 = SHA256.Create();
        using var ms = new MemoryStream();
        using var writer = new StreamWriter(ms, new UTF8Encoding(false));

        writer.WriteLine(documentId);
        writer.WriteLine(dbmod);
        writer.WriteLine(editCounter);
        foreach (string sig in entitySignatures)
        {
            writer.WriteLine(sig);
        }
        writer.Flush();

        byte[] hash = SHA256.HashData(ms.ToArray());
        return Convert.ToHexString(hash).ToLowerInvariant();
    }
}

