using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Cemp.AutoCad.Contracts;

public static class JsonFraming
{
    public static readonly JsonSerializerOptions DefaultOptions = new()
    {
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        WriteIndented = false
    };

    public static string SerializeEnvelopeFrame(WorkerMessageEnvelopeDto envelope, int maxFrameBytes)
    {
        envelope.Validate();
        string json = JsonSerializer.Serialize(envelope, DefaultOptions);
        if (json.Contains('\n') || json.Contains('\r'))
        {
            throw new ProtocolValidationException("ERR_INVALID_FRAME_FORMAT", "Serialized frame contains embedded newline");
        }
        int byteCount = Encoding.UTF8.GetByteCount(json) + 1;
        if (byteCount > maxFrameBytes)
        {
            throw new ProtocolValidationException("ERR_FRAME_TOO_LARGE", $"Frame size {byteCount} exceeds max {maxFrameBytes} bytes");
        }
        return json + "\n";
    }

    public static WorkerMessageEnvelopeDto ParseEnvelopeFrame(string rawLine, int maxFrameBytes)
    {
        int byteCount = Encoding.UTF8.GetByteCount(rawLine);
        if (byteCount > maxFrameBytes)
        {
            throw new ProtocolValidationException("ERR_FRAME_TOO_LARGE", $"Frame size {byteCount} exceeds max {maxFrameBytes} bytes");
        }
        string trimmed = rawLine.TrimEnd('\r', '\n');
        if (string.IsNullOrEmpty(trimmed) || trimmed.Contains('\n') || trimmed.Contains('\r'))
        {
            throw new ProtocolValidationException("ERR_INVALID_FRAME_FORMAT", "Frame must be a single non-empty UTF-8 line");
        }

        WorkerMessageEnvelopeDto? env;
        try
        {
            env = JsonSerializer.Deserialize<WorkerMessageEnvelopeDto>(trimmed, DefaultOptions);
        }
        catch (JsonException ex)
        {
            throw new ProtocolValidationException("ERR_MALFORMED_JSON", ex.Message);
        }

        if (env is null)
        {
            throw new ProtocolValidationException("ERR_MALFORMED_JSON", "Deserialized envelope was null");
        }

        env.Validate();
        return env;
    }

    public static string SerializeLine<T>(T value, int maxFrameBytes)
    {
        string json = JsonSerializer.Serialize(value, DefaultOptions);
        if (json.Contains('\n') || json.Contains('\r'))
        {
            throw new ProtocolValidationException("ERR_INVALID_FRAME_FORMAT", "Serialized bridge frame contains embedded newline");
        }
        int byteCount = Encoding.UTF8.GetByteCount(json) + 1;
        if (byteCount > maxFrameBytes)
        {
            throw new ProtocolValidationException("ERR_FRAME_TOO_LARGE", $"Bridge frame size {byteCount} exceeds max {maxFrameBytes} bytes");
        }
        return json + "\n";
    }

    public static T ParseLine<T>(string rawLine, int maxFrameBytes)
    {
        int byteCount = Encoding.UTF8.GetByteCount(rawLine);
        if (byteCount > maxFrameBytes)
        {
            throw new ProtocolValidationException("ERR_FRAME_TOO_LARGE", $"Bridge frame size {byteCount} exceeds max {maxFrameBytes} bytes");
        }
        string trimmed = rawLine.TrimEnd('\r', '\n');
        if (string.IsNullOrEmpty(trimmed) || trimmed.Contains('\n') || trimmed.Contains('\r'))
        {
            throw new ProtocolValidationException("ERR_INVALID_FRAME_FORMAT", "Bridge frame must be a single non-empty UTF-8 line");
        }

        try
        {
            T? parsed = JsonSerializer.Deserialize<T>(trimmed, DefaultOptions);
            if (parsed is null)
            {
                throw new ProtocolValidationException("ERR_MALFORMED_JSON", "Deserialized bridge frame was null");
            }
            return parsed;
        }
        catch (JsonException ex)
        {
            throw new ProtocolValidationException("ERR_MALFORMED_JSON", ex.Message);
        }
    }

    public static async Task<string?> ReadBoundedLineAsync(
        Stream stream,
        int maxFrameBytes,
        CancellationToken cancellationToken)
    {
        var buffer = new List<byte>(256);
        var single = new byte[1];

        while (true)
        {
            int read = await stream.ReadAsync(single.AsMemory(0, 1), cancellationToken).ConfigureAwait(false);
            if (read == 0)
            {
                if (buffer.Count == 0)
                {
                    return null;
                }
                break;
            }

            buffer.Add(single[0]);
            if (buffer.Count > maxFrameBytes)
            {
                // Drain until newline or EOF so stream state is clear, then throw
                throw new ProtocolValidationException(
                    "ERR_FRAME_TOO_LARGE",
                    $"Incoming frame exceeded maximum size of {maxFrameBytes} bytes"
                );
            }

            if (single[0] == (byte)'\n')
            {
                break;
            }
        }

        return Encoding.UTF8.GetString(buffer.ToArray());
    }
}
