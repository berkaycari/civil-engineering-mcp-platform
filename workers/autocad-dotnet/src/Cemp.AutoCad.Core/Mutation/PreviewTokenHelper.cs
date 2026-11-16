using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Mutation;

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class PreviewTokenPayload
{
    [JsonPropertyName("schema_version")]
    public string SchemaVersion { get; set; } = "1.0";

    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("drawing_state_digest")]
    public string DrawingStateDigest { get; set; } = string.Empty;

    [JsonPropertyName("project_id")]
    public string ProjectId { get; set; } = string.Empty;

    [JsonPropertyName("project_revision")]
    public string ProjectRevision { get; set; } = string.Empty;

    [JsonPropertyName("batch_sha256")]
    public string BatchSha256 { get; set; } = string.Empty;

    [JsonPropertyName("issued_utc_filetime")]
    public long IssuedUtcFileTime { get; set; }

    [JsonPropertyName("expires_utc_filetime")]
    public long ExpiresUtcFileTime { get; set; }

    [JsonPropertyName("nonce")]
    public string Nonce { get; set; } = string.Empty;

    [JsonPropertyName("bridge_protocol_version")]
    public string BridgeProtocolVersion { get; set; } = BridgeProtocolConstants.ProtocolId;

    [JsonPropertyName("plugin_version")]
    public string PluginVersion { get; set; } = BridgeProtocolConstants.PluginVersion;
}

public static class PreviewTokenHelper
{
    private static readonly JsonSerializerOptions CanonicalJsonOptions = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        WriteIndented = false,
        DefaultIgnoreCondition = JsonIgnoreCondition.Never
    };

    public static string ComputeBatchSha256(DrawingMutationBatchDto batch)
    {
        string canonicalJson = JsonSerializer.Serialize(batch, CanonicalJsonOptions);
        byte[] hash = SHA256.HashData(Encoding.UTF8.GetBytes(canonicalJson));
        return Convert.ToHexStringLower(hash);
    }

    public static string ComputeDrawingStateDigest(
        string documentId,
        int dbmod,
        long editCounter,
        int insunits,
        IEnumerable<string>? targetedHandles = null)
    {
        var sb = new StringBuilder();
        sb.Append(documentId).Append('|')
          .Append(dbmod).Append('|')
          .Append(editCounter).Append('|')
          .Append(insunits).Append('|');

        if (targetedHandles is not null)
        {
            var sortedHandles = targetedHandles.OrderBy(h => h, StringComparer.Ordinal).ToList();
            foreach (string h in sortedHandles)
            {
                sb.Append(h).Append(',');
            }
        }

        byte[] hash = SHA256.HashData(Encoding.UTF8.GetBytes(sb.ToString()));
        return Convert.ToHexStringLower(hash);
    }

    public static string IssueToken(
        byte[] signingKey,
        string instanceId,
        string documentId,
        string drawingStateDigest,
        string? projectId,
        string? projectRevision,
        DrawingMutationBatchDto batch,
        TimeSpan lifetime)
    {
        DateTimeOffset now = DateTimeOffset.UtcNow;
        DateTimeOffset expires = now.Add(lifetime);

        var payload = new PreviewTokenPayload
        {
            SchemaVersion = "1.0",
            InstanceId = instanceId,
            DocumentId = documentId,
            DrawingStateDigest = drawingStateDigest,
            ProjectId = projectId ?? string.Empty,
            ProjectRevision = projectRevision ?? string.Empty,
            BatchSha256 = ComputeBatchSha256(batch),
            IssuedUtcFileTime = now.ToFileTime(),
            ExpiresUtcFileTime = expires.ToFileTime(),
            Nonce = Guid.NewGuid().ToString("N"),
            BridgeProtocolVersion = BridgeProtocolConstants.ProtocolId,
            PluginVersion = BridgeProtocolConstants.PluginVersion
        };

        string payloadJson = JsonSerializer.Serialize(payload, CanonicalJsonOptions);
        string payloadB64 = Convert.ToBase64String(Encoding.UTF8.GetBytes(payloadJson))
            .TrimEnd('=').Replace('+', '-').Replace('/', '_');

        using var hmac = new HMACSHA256(signingKey);
        byte[] sigBytes = hmac.ComputeHash(Encoding.UTF8.GetBytes(payloadB64));
        string sigB64 = Convert.ToBase64String(sigBytes)
            .TrimEnd('=').Replace('+', '-').Replace('/', '_');

        return $"ptok.v1.{payloadB64}.{sigB64}";
    }

    public static PreviewTokenPayload VerifyToken(
        byte[] signingKey,
        string token,
        string expectedInstanceId,
        string expectedDocumentId,
        string? expectedProjectId,
        string? expectedProjectRevision,
        DrawingMutationBatchDto batch,
        string currentDrawingStateDigest)
    {
        if (string.IsNullOrWhiteSpace(token))
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Preview token cannot be empty.");
        }

        string[] parts = token.Split('.');
        if (parts.Length != 4 || parts[0] != "ptok" || parts[1] != "v1")
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Malformed preview token format.");
        }

        string payloadB64 = parts[2];
        string sigB64 = parts[3];

        using var hmac = new HMACSHA256(signingKey);
        byte[] expectedSig = hmac.ComputeHash(Encoding.UTF8.GetBytes(payloadB64));

        byte[] providedSig;
        try
        {
            string paddedSig = sigB64.Replace('-', '+').Replace('_', '/');
            paddedSig = paddedSig.PadRight(paddedSig.Length + (4 - paddedSig.Length % 4) % 4, '=');
            providedSig = Convert.FromBase64String(paddedSig);
        }
        catch
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Malformed preview token signature encoding.");
        }

        if (providedSig.Length != expectedSig.Length || !CryptographicOperations.FixedTimeEquals(expectedSig, providedSig))
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Preview token signature verification failed (tampered or forged token).");
        }

        PreviewTokenPayload payload;
        try
        {
            string paddedPayload = payloadB64.Replace('-', '+').Replace('_', '/');
            paddedPayload = paddedPayload.PadRight(paddedPayload.Length + (4 - paddedPayload.Length % 4) % 4, '=');
            string payloadJson = Encoding.UTF8.GetString(Convert.FromBase64String(paddedPayload));
            payload = JsonSerializer.Deserialize<PreviewTokenPayload>(payloadJson, CanonicalJsonOptions)
                ?? throw new JsonException("Deserialized null payload.");
        }
        catch (Exception ex)
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", $"Failed to parse preview token payload: {ex.Message}");
        }

        // Check nonce presence for single-use replay protection
        if (string.IsNullOrWhiteSpace(payload.Nonce) || payload.Nonce.Length < 16)
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Preview token is missing a valid single-use nonce.");
        }

        // Check expiration
        long nowFileTime = DateTimeOffset.UtcNow.ToFileTime();
        if (nowFileTime > payload.ExpiresUtcFileTime)
        {
            DateTimeOffset expTime = DateTimeOffset.FromFileTime(payload.ExpiresUtcFileTime);
            throw new HostExecutionException("PREVIEW_TOKEN_EXPIRED", $"Preview token expired at {expTime:O}.");
        }

        // Check instance ID
        if (!string.Equals(payload.InstanceId, expectedInstanceId, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", $"Token was issued for instance '{payload.InstanceId}', but active instance is '{expectedInstanceId}'.");
        }

        // Check document ID
        if (!string.Equals(payload.DocumentId, expectedDocumentId, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("ACTIVE_DOCUMENT_CHANGED", $"Token was issued for document '{payload.DocumentId}', but active document is '{expectedDocumentId}'.");
        }

        // Check project ID & revision if provided
        if (!string.IsNullOrEmpty(expectedProjectId) && !string.Equals(payload.ProjectId, expectedProjectId, StringComparison.Ordinal))
        {
            throw new HostExecutionException("APPROVAL_CONTEXT_MISMATCH", $"Token project_id '{payload.ProjectId}' does not match expected '{expectedProjectId}'.");
        }
        if (!string.IsNullOrEmpty(expectedProjectRevision) && !string.Equals(payload.ProjectRevision, expectedProjectRevision, StringComparison.Ordinal))
        {
            throw new HostExecutionException("STALE_PROJECT_REVISION", $"Token project_revision '{payload.ProjectRevision}' does not match expected '{expectedProjectRevision}'.");
        }

        // Check batch hash
        string incomingBatchSha256 = ComputeBatchSha256(batch);
        if (!string.Equals(payload.BatchSha256, incomingBatchSha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Requested mutation batch does not match the batch bound to the preview token.");
        }

        // Check drawing state digest
        if (!string.Equals(payload.DrawingStateDigest, currentDrawingStateDigest, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", $"Drawing state digest changed between preview and apply ({payload.DrawingStateDigest} -> {currentDrawingStateDigest}). Drawing was modified or context is stale.");
        }

        return payload;
    }

    public static string ComputeCanonicalSha256<T>(T value)
    {
        string canonicalJson = JsonSerializer.Serialize(value, CanonicalJsonOptions);
        byte[] hash = SHA256.HashData(Encoding.UTF8.GetBytes(canonicalJson));
        return Convert.ToHexStringLower(hash);
    }

    public static string IssueHashBoundToken(
        byte[] signingKey,
        string instanceId,
        string documentId,
        string drawingStateDigest,
        string? projectId,
        string? projectRevision,
        string planSha256,
        TimeSpan lifetime)
    {
        DateTimeOffset now = DateTimeOffset.UtcNow;
        DateTimeOffset expires = now.Add(lifetime);

        var payload = new PreviewTokenPayload
        {
            SchemaVersion = "1.0",
            InstanceId = instanceId,
            DocumentId = documentId,
            DrawingStateDigest = drawingStateDigest,
            ProjectId = projectId ?? string.Empty,
            ProjectRevision = projectRevision ?? string.Empty,
            BatchSha256 = planSha256,
            IssuedUtcFileTime = now.ToFileTime(),
            ExpiresUtcFileTime = expires.ToFileTime(),
            Nonce = Guid.NewGuid().ToString("N"),
            BridgeProtocolVersion = BridgeProtocolConstants.ProtocolId,
            PluginVersion = BridgeProtocolConstants.PluginVersion
        };

        string payloadJson = JsonSerializer.Serialize(payload, CanonicalJsonOptions);
        string payloadB64 = Convert.ToBase64String(Encoding.UTF8.GetBytes(payloadJson))
            .TrimEnd('=').Replace('+', '-').Replace('/', '_');

        using var hmac = new HMACSHA256(signingKey);
        byte[] sigBytes = hmac.ComputeHash(Encoding.UTF8.GetBytes(payloadB64));
        string sigB64 = Convert.ToBase64String(sigBytes)
            .TrimEnd('=').Replace('+', '-').Replace('/', '_');

        return $"ptok.v1.{payloadB64}.{sigB64}";
    }

    public static PreviewTokenPayload VerifyAndConsumeHashBoundToken(
        byte[] signingKey,
        HashSet<string> consumedNonces,
        string token,
        string expectedInstanceId,
        string expectedDocumentId,
        string? expectedProjectId,
        string? expectedProjectRevision,
        string expectedPlanSha256,
        string currentDrawingStateDigest)
    {
        if (string.IsNullOrWhiteSpace(token))
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Preview token cannot be empty.");
        }

        string[] parts = token.Split('.');
        if (parts.Length != 4 || parts[0] != "ptok" || parts[1] != "v1")
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Malformed preview token format.");
        }

        string payloadB64 = parts[2];
        string sigB64 = parts[3];

        using var hmac = new HMACSHA256(signingKey);
        byte[] expectedSig = hmac.ComputeHash(Encoding.UTF8.GetBytes(payloadB64));

        byte[] providedSig;
        try
        {
            string paddedSig = sigB64.Replace('-', '+').Replace('_', '/');
            paddedSig = paddedSig.PadRight(paddedSig.Length + (4 - paddedSig.Length % 4) % 4, '=');
            providedSig = Convert.FromBase64String(paddedSig);
        }
        catch
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Malformed preview token signature encoding.");
        }

        if (providedSig.Length != expectedSig.Length || !CryptographicOperations.FixedTimeEquals(expectedSig, providedSig))
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Preview token signature verification failed.");
        }

        PreviewTokenPayload payload;
        try
        {
            string paddedPayload = payloadB64.Replace('-', '+').Replace('_', '/');
            paddedPayload = paddedPayload.PadRight(paddedPayload.Length + (4 - paddedPayload.Length % 4) % 4, '=');
            string payloadJson = Encoding.UTF8.GetString(Convert.FromBase64String(paddedPayload));
            payload = JsonSerializer.Deserialize<PreviewTokenPayload>(payloadJson, CanonicalJsonOptions)
                ?? throw new JsonException("Deserialized null payload.");
        }
        catch (Exception ex)
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", $"Failed to parse preview token payload: {ex.Message}");
        }

        if (string.IsNullOrWhiteSpace(payload.Nonce) || payload.Nonce.Length < 16)
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Preview token is missing a valid single-use nonce.");
        }

        long nowFileTime = DateTimeOffset.UtcNow.ToFileTime();
        if (nowFileTime > payload.ExpiresUtcFileTime)
        {
            throw new HostExecutionException("PREVIEW_TOKEN_EXPIRED", "Preview token has expired.");
        }

        if (!string.Equals(payload.InstanceId, expectedInstanceId, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", $"Token bound to instance '{payload.InstanceId}', got '{expectedInstanceId}'.");
        }

        if (!string.Equals(payload.DocumentId, expectedDocumentId, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("ACTIVE_DOCUMENT_CHANGED", $"Token bound to document '{payload.DocumentId}', got '{expectedDocumentId}'.");
        }

        if (!string.IsNullOrEmpty(expectedProjectId) && !string.Equals(payload.ProjectId, expectedProjectId, StringComparison.Ordinal))
        {
            throw new HostExecutionException("APPROVAL_CONTEXT_MISMATCH", $"Token project_id '{payload.ProjectId}' mismatch.");
        }

        if (!string.IsNullOrEmpty(expectedProjectRevision) && !string.Equals(payload.ProjectRevision, expectedProjectRevision, StringComparison.Ordinal))
        {
            throw new HostExecutionException("STALE_PROJECT_REVISION", $"Token project_revision '{payload.ProjectRevision}' mismatch.");
        }

        if (!string.Equals(payload.BatchSha256, expectedPlanSha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("PREVIEW_TOKEN_INVALID", "Requested mutation/lifecycle payload hash does not match preview token.");
        }

        if (!string.Equals(payload.DrawingStateDigest, currentDrawingStateDigest, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", $"Drawing state changed since preview ({payload.DrawingStateDigest} -> {currentDrawingStateDigest}).");
        }

        lock (consumedNonces)
        {
            if (!consumedNonces.Add(payload.Nonce))
            {
                throw new HostExecutionException("REPLAY_DETECTED", $"Preview token nonce '{payload.Nonce}' was already consumed.");
            }
        }

        return payload;
    }
}

