using System.Globalization;
using System.Text.Json;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Mutation;

/// <summary>
/// Pure, host-independent validator and value coercer for dynamic block property mutations (`PR-10`).
/// </summary>
public static class DynamicBlockPropertyHelper
{
    public static object ValidateAndCoerce(
        bool isDynamicBlock,
        string propertyName,
        object? currentValue,
        string actualUnitType,
        bool isReadOnly,
        IReadOnlyList<object?>? allowedValues,
        JsonElement requestedValue,
        string? expectedUnitType)
    {
        if (!isDynamicBlock)
        {
            throw new HostExecutionException(
                "ERR_NOT_DYNAMIC_BLOCK",
                $"Target block insert is not a dynamic block (property '{propertyName}').");
        }

        if (isReadOnly)
        {
            throw new HostExecutionException(
                "ERR_DYNAMIC_PROPERTY_READ_ONLY",
                $"Dynamic block property '{propertyName}' is read-only.");
        }

        if (!string.IsNullOrWhiteSpace(expectedUnitType)
            && !string.Equals(expectedUnitType.Trim(), actualUnitType, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException(
                "ERR_DYNAMIC_PROPERTY_UNIT_MISMATCH",
                $"Dynamic block property '{propertyName}' unit type is '{actualUnitType}', expected '{expectedUnitType}'.");
        }

        object coerced = CoerceValue(propertyName, currentValue, requestedValue);

        if (allowedValues is { Count: > 0 }
            && !allowedValues.Any(av => RuntimeValuesEqual(av, coerced)))
        {
            string allowedDisplay = string.Join(", ", allowedValues.Select(v => v?.ToString() ?? "<null>"));
            throw new HostExecutionException(
                "ERR_DYNAMIC_PROPERTY_VALUE_DISALLOWED",
                $"Value '{coerced}' for dynamic block property '{propertyName}' is not in allowed values [{allowedDisplay}].");
        }

        return coerced;
    }

    public static bool ValuesMatch(object? actualValue, JsonElement expected)
    {
        if (actualValue is null)
        {
            return expected.ValueKind == JsonValueKind.Null;
        }

        return expected.ValueKind switch
        {
            JsonValueKind.Number => expected.TryGetDouble(out double expD)
                && double.IsFinite(expD)
                && TryToDouble(actualValue, out double actD)
                && Math.Abs(expD - actD) <= Math.Max(1e-6, 1e-6 * Math.Abs(expD)),
            JsonValueKind.String => string.Equals(
                actualValue.ToString(),
                expected.GetString(),
                StringComparison.Ordinal),
            _ => false
        };
    }

    private static object CoerceValue(string propertyName, object? currentValue, JsonElement requested)
    {
        bool expectNumeric = currentValue is sbyte or byte or short or ushort or int or uint or long or ulong or float or double or decimal;
        bool expectString = currentValue is string;

        if (requested.ValueKind == JsonValueKind.Number)
        {
            if (!requested.TryGetDouble(out double d) || !double.IsFinite(d))
            {
                throw new HostExecutionException(
                    "ERR_DYNAMIC_PROPERTY_INVALID_VALUE",
                    $"Dynamic block property '{propertyName}' numeric value must be finite.");
            }
            if (expectString)
            {
                throw new HostExecutionException(
                    "ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH",
                    $"Dynamic block property '{propertyName}' expects a string value, got number {d}.");
            }
            if (currentValue is short)
            {
                double rounded = Math.Round(d);
                if (Math.Abs(d - rounded) > 1e-6 || rounded < short.MinValue || rounded > short.MaxValue)
                {
                    throw new HostExecutionException(
                        "ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH",
                        $"Dynamic block property '{propertyName}' expects an integer/short value, got {d}.");
                }
                return (short)rounded;
            }
            if (currentValue is int)
            {
                double rounded = Math.Round(d);
                if (Math.Abs(d - rounded) > 1e-6 || rounded < int.MinValue || rounded > int.MaxValue)
                {
                    throw new HostExecutionException(
                        "ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH",
                        $"Dynamic block property '{propertyName}' expects an integer value, got {d}.");
                }
                return (int)rounded;
            }
            return d;
        }

        if (requested.ValueKind == JsonValueKind.String)
        {
            string str = requested.GetString() ?? string.Empty;
            if (expectNumeric)
            {
                throw new HostExecutionException(
                    "ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH",
                    $"Dynamic block property '{propertyName}' expects a numeric value, got string '{str}'.");
            }
            return str;
        }

        throw new HostExecutionException(
            "ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH",
            $"Dynamic block property '{propertyName}' only accepts numeric or string values (got {requested.ValueKind}).");
    }

    private static bool TryToDouble(object? val, out double d)
    {
        switch (val)
        {
            case double dv when double.IsFinite(dv):
                d = dv;
                return true;
            case float fv when float.IsFinite(fv):
                d = fv;
                return true;
            case int iv:
                d = iv;
                return true;
            case short sv:
                d = sv;
                return true;
            case long lv:
                d = lv;
                return true;
            case decimal dec:
                d = (double)dec;
                return true;
            case string s when double.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out double parsed) && double.IsFinite(parsed):
                d = parsed;
                return true;
            default:
                d = 0.0;
                return false;
        }
    }

    private static bool RuntimeValuesEqual(object? allowed, object coerced)
    {
        if (allowed is null) return false;
        if (TryToDouble(allowed, out double a) && TryToDouble(coerced, out double b))
        {
            return Math.Abs(a - b) <= Math.Max(1e-6, 1e-6 * Math.Abs(a));
        }
        return string.Equals(allowed.ToString(), coerced.ToString(), StringComparison.Ordinal);
    }
}
