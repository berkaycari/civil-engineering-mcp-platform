using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Geometry;
using Cemp.AutoCad.Core.Mutation;

namespace Cemp.AutoCad.Tests;

internal static class Pr10DynamicBlockAnd3dSolidTests
{
    private static void Require(bool cond, string message)
    {
        if (!cond) throw new InvalidOperationException("Pr10 assertion failed: " + message);
    }

    private static void ExpectThrows<TEx>(Action action, string expectedCodeOrText) where TEx : Exception
    {
        try
        {
            action();
        }
        catch (TEx ex)
        {
            if (ex is HostExecutionException hex && string.Equals(hex.ErrorCode, expectedCodeOrText, StringComparison.Ordinal))
                return;
            if (ex is ProtocolValidationException pex && string.Equals(pex.ErrorCode, expectedCodeOrText, StringComparison.Ordinal))
                return;
            if (ex.Message.Contains(expectedCodeOrText, StringComparison.OrdinalIgnoreCase))
                return;
            throw new InvalidOperationException($"Expected '{expectedCodeOrText}', got {ex.GetType().Name}: {ex.Message}");
        }
        throw new InvalidOperationException($"Expected {typeof(TEx).Name} ('{expectedCodeOrText}'), but no exception was thrown.");
    }

    public static Task RunAsync()
    {
        // 1. Dynamic block property validation & coercion
        using var numDoc = JsonDocument.Parse("1200.0");
        object coercedDist = DynamicBlockPropertyHelper.ValidateAndCoerce(
            isDynamicBlock: true,
            propertyName: "DoorWidth",
            currentValue: 900.0,
            actualUnitType: "Distance",
            isReadOnly: false,
            allowedValues: [900.0, 1000.0, 1200.0],
            requestedValue: numDoc.RootElement,
            expectedUnitType: "Distance");
        Require(coercedDist is double dv && Math.Abs(dv - 1200.0) < 1e-6, "Expected coerced 1200.0 double");
        Require(DynamicBlockPropertyHelper.ValuesMatch(1200.0000001, numDoc.RootElement), "Expected tolerance readback match");
        Require(!DynamicBlockPropertyHelper.ValuesMatch(1000.0, numDoc.RootElement), "Mismatched readback must fail");

        using var badValDoc = JsonDocument.Parse("950.0");
        ExpectThrows<HostExecutionException>(() =>
            DynamicBlockPropertyHelper.ValidateAndCoerce(true, "DoorWidth", 900.0, "Distance", false, [900.0, 1200.0], badValDoc.RootElement, "Distance"),
            "ERR_DYNAMIC_PROPERTY_VALUE_DISALLOWED");

        ExpectThrows<HostExecutionException>(() =>
            DynamicBlockPropertyHelper.ValidateAndCoerce(true, "DoorWidth", 900.0, "Distance", false, null, numDoc.RootElement, "Angle"),
            "ERR_DYNAMIC_PROPERTY_UNIT_MISMATCH");

        ExpectThrows<HostExecutionException>(() =>
            DynamicBlockPropertyHelper.ValidateAndCoerce(true, "ComputedArea", 900.0, "Area", true, null, numDoc.RootElement, null),
            "ERR_DYNAMIC_PROPERTY_READ_ONLY");

        ExpectThrows<HostExecutionException>(() =>
            DynamicBlockPropertyHelper.ValidateAndCoerce(false, "DoorWidth", 900.0, "Distance", false, null, numDoc.RootElement, null),
            "ERR_NOT_DYNAMIC_BLOCK");

        using var strDoc = JsonDocument.Parse("\"wide\"");
        ExpectThrows<HostExecutionException>(() =>
            DynamicBlockPropertyHelper.ValidateAndCoerce(true, "DoorWidth", 900.0, "Distance", false, null, strDoc.RootElement, null),
            "ERR_DYNAMIC_PROPERTY_TYPE_MISMATCH");

        var blkOp = new AutoCadBlockXrefOpDto
        {
            Op = "set_dynamic_block_property",
            DynamicPropertyUpdates =
            [
                new DynamicBlockPropertyUpdateDto
                {
                    Handle = "2A4",
                    PropertyName = "DoorWidth",
                    Value = numDoc.RootElement.Clone(),
                    ExpectedUnitType = "Distance"
                }
            ]
        };
        blkOp.Validate();

        var emptyBlkOp = new AutoCadBlockXrefOpDto { Op = "set_dynamic_block_property", DynamicPropertyUpdates = [] };
        ExpectThrows<ProtocolValidationException>(() => emptyBlkOp.Validate(), "ERR_INVALID_BLOCK_OP");

        // 2. Bounded 3D extruded solid validator & contract
        var footingPlan = CadGeometry3dValidator.ValidateAndComputeExtrusion(
            rawPoints: [[0.0, 0.0], [2.0, 0.0], [2.0, 1.5], [0.0, 1.5], [0.0, 0.0]],
            baseElevationZ: -0.6,
            extrusionHeight: 0.6,
            taperAngleDeg: 0.0,
            coordinateSystem: "WCS");
        Require(footingPlan.CleanedProfileVertices.Count == 4, "Closing duplicate point must strip to 4 vertices");
        Require(Math.Abs(footingPlan.ProfileArea - 3.0) < 1e-6, $"Expected footing area 3.0, got {footingPlan.ProfileArea}");
        Require(footingPlan.ExpectedAnalyticVolume.HasValue && Math.Abs(footingPlan.ExpectedAnalyticVolume.Value - 1.8) < 1e-6, "Expected analytic volume 1.8");

        var ucsPlan = CadGeometry3dValidator.ValidateAndComputeExtrusion(
            [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], 0.0, 2.0, null, "ucs");
        Require(ucsPlan.CoordinateSystem == "UCS", "UCS coordinate system normalized");

        ExpectThrows<ProtocolValidationException>(() =>
            CadGeometry3dValidator.ValidateAndComputeExtrusion([[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]], 0.0, 1.0, 0.0, "WCS"),
            "ERR_DEGENERATE_SOLID_PROFILE");

        ExpectThrows<ProtocolValidationException>(() =>
            CadGeometry3dValidator.ValidateAndComputeExtrusion([[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]], 0.0, 1.0, 0.0, "WCS"),
            "ERR_SELF_INTERSECTING_PROFILE");

        ExpectThrows<ProtocolValidationException>(() =>
            CadGeometry3dValidator.ValidateAndComputeExtrusion([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], 0.0, -1.0, 0.0, "WCS"),
            "ERR_INVALID_EXTRUSION_HEIGHT");

        ExpectThrows<ProtocolValidationException>(() =>
            CadGeometry3dValidator.ValidateAndComputeExtrusion([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], 0.0, 1.0, 0.0, "LOCAL"),
            "ERR_INVALID_COORDINATE_SYSTEM");

        var solidOp = new AutoCadEditOpDto
        {
            Op = "create_extruded_solid_3d",
            Layer = "S-FOUNDATION-3D",
            CoordinateSystem = "WCS",
            BaseElevationZ = -0.5,
            ExtrusionHeight = 0.5,
            Points = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]
        };
        solidOp.Validate();

        // 3. Postcondition verifier volume matching for 3DSOLID
        var manifest = AutoCadPostconditionVerifier.BuildExpectedManifest(
            new Dictionary<string, EntityPostconditionSnapshot>(),
            new Dictionary<string, LayerPostconditionSnapshot>(),
            [solidOp],
            createdHandles: ["3D01"],
            modifiedHandles: [],
            erasedHandles: []);
        Require(manifest.CreatedEntities.Count == 1 && manifest.CreatedEntities[0].EntityType == "3DSOLID", "Expected 3DSOLID manifest entry");
        Require(Math.Abs((manifest.CreatedEntities[0].SolidVolume ?? 0.0) - 2.0) < 1e-6, "Expected 2.0 volume in manifest");

        return Task.CompletedTask;
    }
}
