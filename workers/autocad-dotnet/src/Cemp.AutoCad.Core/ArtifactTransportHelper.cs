using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core;

public static class ArtifactTransportHelper
{
    public const int DefaultInlineOffloadThresholdBytes = 512 * 1024;

    public static string ResolveSafeContainedPath(string artifactRoot, string relativePath)
    {
        if (string.IsNullOrWhiteSpace(artifactRoot))
        {
            throw new ProtocolValidationException("ERR_MISSING_ARTIFACT_ROOT", "artifact_root must be specified for artifact transport.");
        }
        if (string.IsNullOrWhiteSpace(relativePath) || relativePath.IndexOf('\0') >= 0)
        {
            throw new ProtocolValidationException("ERR_INVALID_ARTIFACT_PATH", "Artifact relative_path cannot be empty or contain NUL.");
        }
        if (Path.IsPathRooted(relativePath) || relativePath.StartsWith('/') || relativePath.StartsWith('\\') || relativePath.Contains(':'))
        {
            throw new ProtocolValidationException("ERR_ARTIFACT_CONTAINMENT", $"Artifact path '{relativePath}' must be strictly relative.");
        }

        foreach (string seg in relativePath.Split(['/', '\\']))
        {
            if (string.IsNullOrEmpty(seg) || seg == "." || seg == "..")
            {
                throw new ProtocolValidationException("ERR_ARTIFACT_CONTAINMENT", $"Artifact path '{relativePath}' contains disallowed segment '{seg}'.");
            }
        }

        string rootFull = Path.GetFullPath(artifactRoot);
        string candidate = Path.GetFullPath(Path.Combine(rootFull, relativePath));
        string rootWithSep = rootFull.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar) + Path.DirectorySeparatorChar;
        if (!candidate.StartsWith(rootWithSep, StringComparison.OrdinalIgnoreCase))
        {
            throw new ProtocolValidationException("ERR_ARTIFACT_CONTAINMENT", $"Resolved path escapes artifact_root '{rootFull}'.");
        }

        EnsureNoSymlinkChain(rootFull, relativePath);
        return candidate;
    }

    private static void EnsureNoSymlinkChain(string rootFull, string relativePath)
    {
        string cur = rootFull;
        if (Directory.Exists(cur))
        {
            var rootInfo = new DirectoryInfo(cur);
            if (rootInfo.Attributes.HasFlag(FileAttributes.ReparsePoint))
            {
                throw new ProtocolValidationException("ERR_ARTIFACT_SYMLINK", "artifact_root cannot be a symlink or junction.");
            }
        }

        foreach (string seg in relativePath.Split(['/', '\\']))
        {
            cur = Path.Combine(cur, seg);
            if (File.Exists(cur) || Directory.Exists(cur))
            {
                FileAttributes attrs = File.GetAttributes(cur);
                if (attrs.HasFlag(FileAttributes.ReparsePoint))
                {
                    throw new ProtocolValidationException("ERR_ARTIFACT_SYMLINK", $"Symlink/junction rejected along artifact path '{cur}'.");
                }
            }
        }
    }

    public static T ReadVerifiedJsonInputArtifact<T>(
        string artifactRoot,
        ArtifactFileRefDto artifactRef,
        string expectedOperationId,
        ulong maxArtifactBytes = WorkerProtocolConstants.DefaultMaxTransportArtifactBytes)
    {
        if (!string.Equals(artifactRef.Direction, "host_input_to_worker", StringComparison.Ordinal))
        {
            throw new ProtocolValidationException("ERR_INVALID_ARTIFACT_DIRECTION", $"Expected host_input_to_worker, got '{artifactRef.Direction}'.");
        }
        if (!string.Equals(artifactRef.RequestOperationId, expectedOperationId, StringComparison.Ordinal))
        {
            throw new ProtocolValidationException("ERR_ARTIFACT_OPERATION_MISMATCH", $"Artifact '{artifactRef.ArtifactId}' bound to '{artifactRef.RequestOperationId}', expected '{expectedOperationId}'.");
        }
        if (artifactRef.ByteLength > maxArtifactBytes)
        {
            throw new ProtocolValidationException("ERR_ARTIFACT_TOO_LARGE", $"Artifact byte_length {artifactRef.ByteLength} exceeds limit {maxArtifactBytes}.");
        }

        string fullPath = ResolveSafeContainedPath(artifactRoot, artifactRef.RelativePath);
        byte[] bytes = File.ReadAllBytes(fullPath);
        if ((ulong)bytes.LongLength != artifactRef.ByteLength)
        {
            throw new ProtocolValidationException("ERR_ARTIFACT_LENGTH_MISMATCH", $"Input artifact '{artifactRef.ArtifactId}' byte length {bytes.LongLength} != {artifactRef.ByteLength}.");
        }

        string actualSha = Convert.ToHexStringLower(SHA256.HashData(bytes));
        if (!string.Equals(actualSha, artifactRef.Sha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new ProtocolValidationException("ERR_ARTIFACT_SHA256_MISMATCH", $"Input artifact '{artifactRef.ArtifactId}' SHA-256 mismatch.");
        }

        T? parsed = JsonSerializer.Deserialize<T>(bytes, JsonFraming.DefaultOptions);
        return parsed ?? throw new ProtocolValidationException("ERR_ARTIFACT_EMPTY_JSON", $"Input artifact '{artifactRef.ArtifactId}' deserialized to null.");
    }

    public static ArtifactFileRefDto WriteVerifiedJsonOutputArtifact<T>(
        string artifactRoot,
        AuthorizedOutputSlotDto slot,
        string operationId,
        T payload)
    {
        byte[] bytes = JsonSerializer.SerializeToUtf8Bytes(payload, JsonFraming.DefaultOptions);
        return WriteVerifiedBytesOutputArtifact(artifactRoot, slot, operationId, bytes);
    }

    public static ArtifactFileRefDto WriteVerifiedBytesOutputArtifact(
        string artifactRoot,
        AuthorizedOutputSlotDto slot,
        string operationId,
        byte[] bytes)
    {
        if ((ulong)bytes.LongLength > slot.MaxByteLength)
        {
            throw new ProtocolValidationException("ERR_OUTPUT_SLOT_EXCEEDED", $"Output artifact '{slot.ArtifactId}' ({bytes.LongLength} bytes) exceeds authorized slot max_byte_length {slot.MaxByteLength}.");
        }

        string fullPath = ResolveSafeContainedPath(artifactRoot, slot.RelativePath);
        string? parent = Path.GetDirectoryName(fullPath);
        if (!string.IsNullOrEmpty(parent))
        {
            Directory.CreateDirectory(parent);
        }

        string tmpPath = fullPath + $".tmp-{Guid.NewGuid():N}";
        File.WriteAllBytes(tmpPath, bytes);
        File.Move(tmpPath, fullPath, overwrite: true);

        byte[] readback = File.ReadAllBytes(fullPath);
        string shaHex = Convert.ToHexStringLower(SHA256.HashData(readback));

        return new ArtifactFileRefDto
        {
            ArtifactId = slot.ArtifactId,
            MediaType = slot.MediaType,
            RelativePath = slot.RelativePath,
            ByteLength = (ulong)readback.LongLength,
            Sha256 = shaHex,
            Direction = "worker_output_to_host",
            RequestOperationId = operationId
        };
    }

    public static string ComputeBytesSha256Hex(byte[] bytes) => Convert.ToHexStringLower(SHA256.HashData(bytes));
}
