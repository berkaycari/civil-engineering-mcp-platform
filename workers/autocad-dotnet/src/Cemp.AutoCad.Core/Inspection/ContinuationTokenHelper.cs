using System.Text.Json;
using System.Text.Json.Serialization;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Inspection;

[JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
public sealed class InspectionContinuationTokenPayload
{
    [JsonPropertyName("instance_id")]
    public string InstanceId { get; set; } = string.Empty;

    [JsonPropertyName("document_id")]
    public string DocumentId { get; set; } = string.Empty;

    [JsonPropertyName("dbmod")]
    public int Dbmod { get; set; }

    [JsonPropertyName("edit_counter")]
    public long EditCounter { get; set; }

    [JsonPropertyName("offset")]
    public int Offset { get; set; }
}

public static class ContinuationTokenHelper
{
    public static string Encode(string instanceId, string documentId, int dbmod, long editCounter, int offset)
    {
        var payload = new InspectionContinuationTokenPayload
        {
            InstanceId = instanceId,
            DocumentId = documentId,
            Dbmod = dbmod,
            EditCounter = editCounter,
            Offset = offset
        };

        byte[] utf8 = JsonSerializer.SerializeToUtf8Bytes(payload, JsonFraming.DefaultOptions);
        return Convert.ToBase64String(utf8);
    }

    public static InspectionContinuationTokenPayload Decode(
        string rawToken,
        string expectedInstanceId,
        string expectedDocumentId,
        int expectedDbmod,
        long expectedEditCounter)
    {
        if (string.IsNullOrWhiteSpace(rawToken))
        {
            throw new HostExecutionException("INVALID_CONTINUATION_TOKEN", "Continuation token cannot be null or empty.");
        }

        InspectionContinuationTokenPayload? payload;
        try
        {
            byte[] utf8 = Convert.FromBase64String(rawToken);
            payload = JsonSerializer.Deserialize<InspectionContinuationTokenPayload>(utf8, JsonFraming.DefaultOptions);
            if (payload is null)
            {
                throw new HostExecutionException("INVALID_CONTINUATION_TOKEN", "Deserialized continuation token payload was null.");
            }
        }
        catch (HostExecutionException)
        {
            throw;
        }
        catch (Exception ex)
        {
            throw new HostExecutionException("INVALID_CONTINUATION_TOKEN", $"Failed to decode continuation token: {ex.Message}");
        }

        if (payload.Offset < 0)
        {
            throw new HostExecutionException("INVALID_CONTINUATION_TOKEN", "Continuation token offset cannot be negative.");
        }

        if (!string.Equals(payload.InstanceId, expectedInstanceId, StringComparison.Ordinal))
        {
            throw new HostExecutionException(
                "STALE_CONTINUATION_TOKEN",
                $"Token was issued for instance '{payload.InstanceId}', but current instance is '{expectedInstanceId}'.",
                retryable: false);
        }

        if (!string.Equals(payload.DocumentId, expectedDocumentId, StringComparison.Ordinal))
        {
            throw new HostExecutionException(
                "STALE_CONTINUATION_TOKEN",
                $"Token was issued for document '{payload.DocumentId}', but current document is '{expectedDocumentId}'.",
                retryable: false);
        }

        if (payload.Dbmod != expectedDbmod)
        {
            throw new HostExecutionException(
                "STALE_CONTINUATION_TOKEN",
                $"Drawing DBMOD changed from {payload.Dbmod} to {expectedDbmod} since token was issued.",
                retryable: false);
        }

        if (payload.EditCounter != expectedEditCounter)
        {
            throw new HostExecutionException(
                "STALE_CONTINUATION_TOKEN",
                $"Drawing edit counter changed from {payload.EditCounter} to {expectedEditCounter} since token was issued.",
                retryable: false);
        }

        return payload;
    }
}

