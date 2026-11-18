using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

public static partial class ArtifactTransport
{
    [GeneratedRegex("^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")]
    private static partial Regex IdentifierRegex();

    [GeneratedRegex("^[0-9a-f]{64}$")]
    private static partial Regex Sha256Regex();

    public static void ValidateIdentifier(string field, string? value)
    {
        if (string.IsNullOrWhiteSpace(value) || !IdentifierRegex().IsMatch(value))
        {
            throw new InvalidOperationException($"Invalid identifier for '{field}'.");
        }
    }

    public static string ValidateRelativePath(string? relativePath)
    {
        if (string.IsNullOrWhiteSpace(relativePath) || relativePath.Contains('\0'))
        {
            throw new InvalidOperationException("Artifact relative_path must be non-empty without NUL.");
        }
        if (relativePath.StartsWith('/') || relativePath.StartsWith('\\') || relativePath.Contains(':'))
        {
            throw new InvalidOperationException($"Artifact relative_path '{relativePath}' must be strictly relative.");
        }
        var segments = relativePath.Split(['/', '\\'], StringSplitOptions.None);
        foreach (var seg in segments)
        {
            if (string.IsNullOrEmpty(seg) || seg == "." || seg == "..")
            {
                throw new InvalidOperationException($"Artifact relative_path '{relativePath}' contains disallowed segment '{seg}'.");
            }
        }
        return relativePath;
    }

    public static string ResolveContainedPath(string artifactRoot, string relativePath, bool createParents)
    {
        if (string.IsNullOrWhiteSpace(artifactRoot))
        {
            throw new InvalidOperationException("artifact_root must be provided.");
        }
        ValidateRelativePath(relativePath);
        if (!Directory.Exists(artifactRoot))
        {
            throw new InvalidOperationException($"artifact_root '{artifactRoot}' does not exist.");
        }
        var rootInfo = new DirectoryInfo(artifactRoot);
        if (rootInfo.LinkTarget is not null || (rootInfo.Attributes & FileAttributes.ReparsePoint) != 0)
        {
            throw new InvalidOperationException("artifact_root cannot be a symlink or reparse point.");
        }

        var canonicalRoot = Path.GetFullPath(artifactRoot).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        var segments = relativePath.Split(['/', '\\'], StringSplitOptions.None);
        var current = canonicalRoot;
        for (var i = 0; i < segments.Length; i++)
        {
            var seg = segments[i];
            current = Path.Combine(current, seg);
            var isLast = i == segments.Length - 1;
            if (File.Exists(current) || Directory.Exists(current))
            {
                var attrs = File.GetAttributes(current);
                if ((attrs & FileAttributes.ReparsePoint) != 0)
                {
                    throw new InvalidOperationException($"Artifact path segment '{seg}' is a symlink or reparse point.");
                }
                if (!isLast && !Directory.Exists(current))
                {
                    throw new InvalidOperationException($"Artifact parent segment '{seg}' is not a directory.");
                }
            }
            else if (!isLast)
            {
                if (!createParents)
                {
                    throw new InvalidOperationException($"Artifact parent directory for '{relativePath}' does not exist.");
                }
                Directory.CreateDirectory(current);
            }
        }

        var resolvedFull = Path.GetFullPath(current);
        var rootPrefix = canonicalRoot + Path.DirectorySeparatorChar;
        if (!resolvedFull.StartsWith(rootPrefix, StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Artifact path '{relativePath}' escapes artifact_root.");
        }
        return resolvedFull;
    }

    public static JsonDocument LoadInputJson(
        string artifactRoot,
        ArtifactRefDto reference,
        string expectedOperationId,
        long maxBytes = Sap2000ProtocolConstants.DefaultMaxTransportArtifactBytes)
    {
        ValidateIdentifier("artifact_id", reference.ArtifactId);
        ValidateIdentifier("request_operation_id", reference.RequestOperationId);
        if (!string.Equals(reference.RequestOperationId, expectedOperationId, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Input artifact operation mismatch: expected '{expectedOperationId}', got '{reference.RequestOperationId}'.");
        }
        if (!string.Equals(reference.Direction, "host_input_to_worker", StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Unexpected input artifact direction '{reference.Direction}'.");
        }
        if (reference.ByteLength <= 0 || reference.ByteLength > maxBytes)
        {
            throw new InvalidOperationException($"Input artifact byte_length {reference.ByteLength} out of bounds.");
        }
        if (!Sha256Regex().IsMatch(reference.Sha256))
        {
            throw new InvalidOperationException("Invalid SHA-256 digest format on input artifact.");
        }

        var target = ResolveContainedPath(artifactRoot, reference.RelativePath, createParents: false);
        if (!File.Exists(target))
        {
            throw new InvalidOperationException("Input artifact target file does not exist.");
        }
        var raw = File.ReadAllBytes(target);
        if (raw.LongLength != reference.ByteLength)
        {
            throw new InvalidOperationException(
                $"Input artifact byte_length mismatch: expected {reference.ByteLength}, actual {raw.LongLength}.");
        }
        var actualSha = Convert.ToHexStringLower(SHA256.HashData(raw));
        if (!string.Equals(actualSha, reference.Sha256, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Input artifact sha256 mismatch: expected {reference.Sha256}, actual {actualSha}.");
        }
        return JsonDocument.Parse(raw);
    }

    public static ArtifactRefDto WriteOutputJson(
        string artifactRoot,
        OutputArtifactSlotDto slot,
        byte[] utf8JsonBytes,
        string operationId,
        long maxBytes = Sap2000ProtocolConstants.DefaultMaxTransportArtifactBytes)
    {
        ValidateIdentifier("artifact_id", slot.ArtifactId);
        var limit = Math.Min(slot.MaxByteLength, maxBytes);
        if (utf8JsonBytes.LongLength > limit)
        {
            throw new InvalidOperationException(
                $"Output artifact '{slot.ArtifactId}' size ({utf8JsonBytes.LongLength}) exceeds slot limit ({limit}).");
        }
        var target = ResolveContainedPath(artifactRoot, slot.RelativePath, createParents: true);
        var dir = Path.GetDirectoryName(target)!;
        var tmp = Path.Combine(dir, $".cemp-sap2000-{Guid.NewGuid():N}.tmp");
        try
        {
            using (var fs = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                fs.Write(utf8JsonBytes);
                fs.Flush(flushToDisk: true);
            }
            File.Move(tmp, target, overwrite: true);
        }
        catch
        {
            if (File.Exists(tmp))
            {
                try { File.Delete(tmp); } catch { /* ignore cleanup error */ }
            }
            throw;
        }

        return new ArtifactRefDto(
            ArtifactId: slot.ArtifactId,
            MediaType: slot.MediaType,
            RelativePath: slot.RelativePath,
            ByteLength: utf8JsonBytes.LongLength,
            Sha256: Convert.ToHexStringLower(SHA256.HashData(utf8JsonBytes)),
            Direction: "worker_output_to_host",
            RequestOperationId: operationId
        );
    }
}
