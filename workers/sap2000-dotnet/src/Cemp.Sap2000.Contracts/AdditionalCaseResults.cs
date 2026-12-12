using System.Text.Json.Serialization;

namespace Cemp.Sap2000.Contracts;

public sealed record CaseResultRow(
    [property: JsonPropertyName("load_case")] string LoadCase,
    [property: JsonPropertyName("step_type")] string StepType,
    [property: JsonPropertyName("step_number")] double StepNumber,
    [property: JsonPropertyName("value")] double Value,
    [property: JsonPropertyName("name")] string? Name,
    [property: JsonPropertyName("displacement_type")] string? DisplacementType);

public sealed record AdditionalCaseResults(
    [property: JsonPropertyName("present_eunits_code")] int Units,
    [property: JsonPropertyName("buckling_factors")] List<CaseResultRow> Factors,
    [property: JsonPropertyName("generalized_displacements")] List<CaseResultRow> Displacements,
    [property: JsonPropertyName("unavailable")] List<string> Unavailable,
    [property: JsonPropertyName("truncated")] bool Truncated = false)
{
    public AdditionalCaseResults Preview(int limit) => this with
    {
        Factors = Factors.Take(limit).ToList(),
        Displacements = Displacements.Take(limit).ToList(),
        Truncated = Truncated || Factors.Count > limit || Displacements.Count > limit
    };
}
