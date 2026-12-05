using System.Globalization;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core.Geometry;

namespace Cemp.AutoCad.Core.Mutation;

public sealed class CadVerificationTolerance
{
    public double BaseLengthTol { get; }
    public double RelativeTol { get; }
    public double AngleRadTol { get; }
    public double VectorTol { get; }

    public CadVerificationTolerance(int insunitsCode)
    {
        // Meters (6), Kilometers (7), Feet (2), Yards (10): 1e-5; smaller units (mm=4, cm=5, in=1, unitless=0): 1e-3.
        BaseLengthTol = insunitsCode is 2 or 6 or 7 or 10 or 14 ? 1e-5 : 1e-3;
        RelativeTol = 1e-6;
        AngleRadTol = 1e-6;
        VectorTol = 1e-6;
    }

    public double EffectiveLengthTol(double expected) =>
        Math.Max(BaseLengthTol, RelativeTol * Math.Abs(expected));

    public bool LengthEquals(double expected, double actual) =>
        double.IsFinite(actual) && Math.Abs(expected - actual) <= EffectiveLengthTol(expected);

    public bool Point3Equals(double[]? expected, double[]? actual)
    {
        if (expected is null || actual is null || expected.Length < 2 || actual.Length < 2)
        {
            return false;
        }
        double ez = expected.Length > 2 ? expected[2] : 0.0;
        double az = actual.Length > 2 ? actual[2] : 0.0;
        return LengthEquals(expected[0], actual[0])
            && LengthEquals(expected[1], actual[1])
            && LengthEquals(ez, az);
    }

    public bool Vector3Equals(double[]? expected, double[]? actual)
    {
        if (expected is null || actual is null || expected.Length < 3 || actual.Length < 3)
        {
            return false;
        }
        return Math.Abs(expected[0] - actual[0]) <= VectorTol
            && Math.Abs(expected[1] - actual[1]) <= VectorTol
            && Math.Abs(expected[2] - actual[2]) <= VectorTol;
    }

    public bool AngleRadEquals(double expected, double actual)
    {
        if (!double.IsFinite(expected) || !double.IsFinite(actual))
        {
            return false;
        }
        double diff = (expected - actual) % (2.0 * Math.PI);
        if (diff > Math.PI) diff -= 2.0 * Math.PI;
        if (diff < -Math.PI) diff += 2.0 * Math.PI;
        return Math.Abs(diff) <= AngleRadTol;
    }

    public bool AngleDegEquals(double expectedDeg, double actualDeg) =>
        AngleRadEquals(expectedDeg * (Math.PI / 180.0), actualDeg * (Math.PI / 180.0));
}

public sealed class PolylineVertexSnapshot
{
    public double X { get; set; }
    public double Y { get; set; }
    public double Bulge { get; set; }

    public PolylineVertexSnapshot Clone() => new() { X = X, Y = Y, Bulge = Bulge };
}

public sealed class EntityPostconditionSnapshot
{
    public string Handle { get; set; } = string.Empty;
    public string EntityType { get; set; } = string.Empty;
    public string Layer { get; set; } = "0";
    public short? ColorIndex { get; set; }
    public string? Linetype { get; set; }
    public int? LineweightHundredthsMm { get; set; }
    public bool? Visible { get; set; }
    public double[]? Normal { get; set; }

    // Type-specific WCS / OCS geometry
    public double[]? Start { get; set; }
    public double[]? End { get; set; }
    public double[]? Center { get; set; }
    public double? Radius { get; set; }
    public double? StartAngleRad { get; set; }
    public double? EndAngleRad { get; set; }
    public List<PolylineVertexSnapshot>? Vertices { get; set; }
    public bool? IsClosed { get; set; }
    public double? Elevation { get; set; }

    // Block insert & attributes
    public string? BlockName { get; set; }
    public double[]? InsertionPoint { get; set; }
    public double[]? Scale { get; set; }
    public double? RotationDeg { get; set; }
    public Dictionary<string, string>? Attributes { get; set; }
    public List<EntityPostconditionSnapshot>? AttributeEntities { get; set; }

    // Text / MText / Dimension
    public double[]? TextPosition { get; set; }
    public string? TextValue { get; set; }
    public double? TextHeight { get; set; }
    public string? DimensionSubtype { get; set; }
    public List<double[]>? DefinitionPoints { get; set; }
    public double? DimensionMeasurement { get; set; }
    public double[]? DimensionLinePoint { get; set; }
    public double? DimensionRotationDeg { get; set; }
    public string? DimensionStyleName { get; set; }

    // Polyline constant width (e.g. DONUT / PEDIT Width)
    public double? ConstantWidth { get; set; }

    // CAD-X3 Extended Text / MText / Hatch / Leader / Table
    public string? TextStyleName { get; set; }
    public double? TextWidth { get; set; }
    public bool? BackgroundFillEnabled { get; set; }
    public string? HatchPatternName { get; set; }
    public bool? HatchSolidFill { get; set; }
    public bool? HatchAssociative { get; set; }
    public int? HatchLoopCount { get; set; }
    public double? HatchScale { get; set; }
    public double? HatchAngleDeg { get; set; }
    public double? HatchArea { get; set; }
    public List<EntityPostconditionSnapshot>? HatchLoops { get; set; }
    public int? LeaderLineCount { get; set; }
    public int? TableRows { get; set; }
    public int? TableColumns { get; set; }
    public List<List<string>>? TableCells { get; set; }

    // Ellipse / Spline / Ray / XLine / Solid2d / Region2d (CAD-X1)
    public double[]? MajorAxis { get; set; }
    public double? RadiusRatio { get; set; }
    public List<double[]>? FitPoints { get; set; }
    public List<double[]>? ControlPoints { get; set; }
    public double[]? DirectionVector { get; set; }
    public List<double[]>? Corners { get; set; }
    public double? RegionArea { get; set; }
    public double? RegionPerimeter { get; set; }
    public double? SolidVolume { get; set; }

    // Generic fallback for remaining entity types (bounds check)
    public double[]? BboxMin { get; set; }
    public double[]? BboxMax { get; set; }

    public EntityPostconditionSnapshot Clone()
    {
        return new EntityPostconditionSnapshot
        {
            Handle = Handle,
            EntityType = EntityType,
            Layer = Layer,
            ColorIndex = ColorIndex,
            Linetype = Linetype,
            LineweightHundredthsMm = LineweightHundredthsMm,
            Visible = Visible,
            Normal = Normal?.ToArray(),
            Start = Start?.ToArray(),
            End = End?.ToArray(),
            Center = Center?.ToArray(),
            Radius = Radius,
            StartAngleRad = StartAngleRad,
            EndAngleRad = EndAngleRad,
            Vertices = Vertices?.Select(v => v.Clone()).ToList(),
            IsClosed = IsClosed,
            Elevation = Elevation,
            ConstantWidth = ConstantWidth,
            MajorAxis = MajorAxis?.ToArray(),
            RadiusRatio = RadiusRatio,
            FitPoints = FitPoints?.Select(p => p.ToArray()).ToList(),
            ControlPoints = ControlPoints?.Select(p => p.ToArray()).ToList(),
            DirectionVector = DirectionVector?.ToArray(),
            Corners = Corners?.Select(p => p.ToArray()).ToList(),
            RegionArea = RegionArea,
            RegionPerimeter = RegionPerimeter,
            SolidVolume = SolidVolume,
            BlockName = BlockName,
            InsertionPoint = InsertionPoint?.ToArray(),
            Scale = Scale?.ToArray(),
            RotationDeg = RotationDeg,
            Attributes = Attributes is null ? null : new Dictionary<string, string>(Attributes, StringComparer.OrdinalIgnoreCase),
            AttributeEntities = AttributeEntities?.Select(a => a.Clone()).ToList(),
            TextPosition = TextPosition?.ToArray(),
            TextValue = TextValue,
            TextHeight = TextHeight,
            DimensionSubtype = DimensionSubtype,
            DefinitionPoints = DefinitionPoints?.Select(p => p.ToArray()).ToList(),
            DimensionMeasurement = DimensionMeasurement,
            DimensionLinePoint = DimensionLinePoint?.ToArray(),
            DimensionRotationDeg = DimensionRotationDeg,
            DimensionStyleName = DimensionStyleName,
            TextStyleName = TextStyleName,
            TextWidth = TextWidth,
            BackgroundFillEnabled = BackgroundFillEnabled,
            HatchPatternName = HatchPatternName,
            HatchSolidFill = HatchSolidFill,
            HatchAssociative = HatchAssociative,
            HatchLoopCount = HatchLoopCount,
            HatchScale = HatchScale,
            HatchAngleDeg = HatchAngleDeg,
            HatchArea = HatchArea,
            HatchLoops = HatchLoops?.Select(l => l.Clone()).ToList(),
            LeaderLineCount = LeaderLineCount,
            TableRows = TableRows,
            TableColumns = TableColumns,
            TableCells = TableCells?.Select(r => new List<string>(r)).ToList(),
            BboxMin = BboxMin?.ToArray(),
            BboxMax = BboxMax?.ToArray(),
        };
    }
}

public sealed class LayerPostconditionSnapshot
{
    public string Name { get; set; } = string.Empty;
    public short ColorIndex { get; set; } = 7;
    public string Linetype { get; set; } = "Continuous";
    public int LineweightHundredthsMm { get; set; } = -3; // LineWeight.ByLineWeightDefault
    public bool IsFrozen { get; set; }
    public bool IsLocked { get; set; }
    public bool IsOff { get; set; }

    public LayerPostconditionSnapshot Clone() => new()
    {
        Name = Name,
        ColorIndex = ColorIndex,
        Linetype = Linetype,
        LineweightHundredthsMm = LineweightHundredthsMm,
        IsFrozen = IsFrozen,
        IsLocked = IsLocked,
        IsOff = IsOff,
    };
}

public sealed class ExpectedPostconditionManifest
{
    public List<EntityPostconditionSnapshot> CreatedEntities { get; } = [];
    public Dictionary<string, EntityPostconditionSnapshot> ModifiedEntities { get; } = new(StringComparer.OrdinalIgnoreCase);
    public HashSet<string> ErasedHandles { get; } = new(StringComparer.OrdinalIgnoreCase);
    public HashSet<string> VerifiedCleanHandles { get; } = new(StringComparer.OrdinalIgnoreCase);
    public Dictionary<string, LayerPostconditionSnapshot> ModifiedLayers { get; } = new(StringComparer.OrdinalIgnoreCase);
    public List<string> MissingPostconditions { get; } = [];
    public int ExtraVerifiedChecks { get; set; }
}

public interface IAutoCadReadbackSource
{
    EntityPostconditionSnapshot? TryGetEntity(string handle);
    LayerPostconditionSnapshot? TryGetLayer(string layerName);
    bool IsEntityLive(string handle);
}

public sealed class PostconditionVerificationResult
{
    public bool Verified { get; init; }
    public int CheckedPostconditions { get; init; }
    public int RequiredPostconditions { get; init; }
    public int MissingFieldCount { get; init; }
    public List<string> VerifiedEntityTypes { get; init; } = [];
    public bool CompletenessVerified { get; init; }
    public List<ReadbackMismatchDto> Mismatches { get; init; } = [];
}

public static partial class AutoCadPostconditionVerifier
{
    public static ExpectedPostconditionManifest BuildExpectedManifest(
        IReadOnlyDictionary<string, EntityPostconditionSnapshot> preEntities,
        IReadOnlyDictionary<string, LayerPostconditionSnapshot> preLayers,
        IReadOnlyList<AutoCadEditOpDto> ops,
        IReadOnlyList<string> createdHandles,
        IReadOnlyList<string> modifiedHandles,
        IReadOnlyList<string> erasedHandles,
        IReadOnlyDictionary<string, List<EntityPostconditionSnapshot>>? preBlocks = null)
    {
        var manifest = new ExpectedPostconditionManifest();
        var workingEntities = new Dictionary<string, EntityPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
        foreach (var kv in preEntities)
        {
            workingEntities[kv.Key] = kv.Value.Clone();
        }
        var workingLayers = new Dictionary<string, LayerPostconditionSnapshot>(StringComparer.OrdinalIgnoreCase);
        foreach (var kv in preLayers)
        {
            workingLayers[kv.Key] = kv.Value.Clone();
        }

        int createIdx = 0;
        foreach (var op in ops)
        {
            string opLayer = string.IsNullOrWhiteSpace(op.Layer) ? "0" : op.Layer!;
            switch (op.Op)
            {
                case "create_layer":
                case "set_layer_properties":
                {
                    string lname = op.Name ?? string.Empty;
                    if (!workingLayers.TryGetValue(lname, out var layerSnap))
                    {
                        layerSnap = new LayerPostconditionSnapshot { Name = lname };
                    }
                    else
                    {
                        layerSnap = layerSnap.Clone();
                    }
                    if (op.ColorIndex.HasValue) layerSnap.ColorIndex = op.ColorIndex.Value;
                    if (!string.IsNullOrWhiteSpace(op.Linetype)) layerSnap.Linetype = op.Linetype!;
                    if (op.Lineweight.HasValue) layerSnap.LineweightHundredthsMm = op.Lineweight.Value;
                    if (op.IsFrozen.HasValue) layerSnap.IsFrozen = op.IsFrozen.Value;
                    if (op.IsLocked.HasValue) layerSnap.IsLocked = op.IsLocked.Value;
                    if (op.IsOff.HasValue) layerSnap.IsOff = op.IsOff.Value;

                    workingLayers[lname] = layerSnap;
                    manifest.ModifiedLayers[lname] = layerSnap;
                    break;
                }
                case "create_line":
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_line", out var h)) break;
                    manifest.CreatedEntities.Add(new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "LINE",
                        Layer = opLayer,
                        ColorIndex = op.ColorIndex,
                        Visible = true,
                        Normal = [0.0, 0.0, 1.0],
                        Start = Pad3(op.Start),
                        End = Pad3(op.End),
                    });
                    break;
                }
                case "create_circle":
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_circle", out var h)) break;
                    manifest.CreatedEntities.Add(new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "CIRCLE",
                        Layer = opLayer,
                        ColorIndex = op.ColorIndex,
                        Visible = true,
                        Center = Pad3(op.Center),
                        Radius = op.Radius,
                        Normal = [0.0, 0.0, 1.0],
                    });
                    break;
                }
                case "create_arc":
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_arc", out var h)) break;
                    manifest.CreatedEntities.Add(new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "ARC",
                        Layer = opLayer,
                        ColorIndex = op.ColorIndex,
                        Visible = true,
                        Center = Pad3(op.Center),
                        Radius = op.Radius,
                        StartAngleRad = op.StartAngleRad,
                        EndAngleRad = op.EndAngleRad,
                        Normal = [0.0, 0.0, 1.0],
                    });
                    break;
                }
                case "create_lwpolyline":
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_lwpolyline", out var h)) break;
                    manifest.CreatedEntities.Add(new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "LWPOLYLINE",
                        Layer = opLayer,
                        ColorIndex = op.ColorIndex,
                        Visible = true,
                        Normal = [0.0, 0.0, 1.0],
                        Elevation = 0.0,
                        IsClosed = op.IsClosed ?? false,
                        Vertices = op.Vertices?.Select(v => new PolylineVertexSnapshot
                        {
                            X = v.X,
                            Y = v.Y,
                            Bulge = v.Bulge ?? 0.0
                        }).ToList() ?? [],
                    });
                    break;
                }
                case "insert_block":
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "insert_block", out var h)) break;
                    manifest.CreatedEntities.Add(new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "INSERT",
                        Layer = opLayer,
                        Visible = true,
                        BlockName = op.BlockName,
                        InsertionPoint = Pad3(op.InsertionPoint),
                        RotationDeg = op.RotationDeg ?? 0.0,
                        Scale = op.Scale is not null
                            ? [op.Scale[0], op.Scale[1], op.Scale.Length > 2 ? op.Scale[2] : 1.0]
                            : [1.0, 1.0, 1.0],
                        Normal = [0.0, 0.0, 1.0],
                        Attributes = op.Attributes is null
                            ? null
                            : new Dictionary<string, string>(op.Attributes, StringComparer.OrdinalIgnoreCase),
                    });
                    break;
                }
                case "create_text":
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_text", out var h)) break;
                    manifest.CreatedEntities.Add(new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "TEXT",
                        Layer = opLayer,
                        Visible = true,
                        Normal = [0.0, 0.0, 1.0],
                        TextPosition = Pad3(op.Center ?? op.Start ?? op.InsertionPoint),
                        TextValue = op.TextValue ?? string.Empty,
                        TextHeight = op.TextHeight ?? 2.5,
                        RotationDeg = op.RotationDeg ?? 0.0,
                    });
                    break;
                }
                case "create_mtext":
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_mtext", out var h)) break;
                    manifest.CreatedEntities.Add(new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "MTEXT",
                        Layer = opLayer,
                        Visible = true,
                        Normal = [0.0, 0.0, 1.0],
                        TextPosition = Pad3(op.Center ?? op.Start ?? op.InsertionPoint),
                        TextValue = op.TextValue ?? string.Empty,
                        TextHeight = op.TextHeight ?? 2.5,
                        RotationDeg = op.RotationDeg ?? 0.0,
                    });
                    break;
                }
                case "create_dimension":
                {
                    if (!TryNextHandle(createdHandles, ref createIdx, manifest, "create_dimension", out var h)) break;
                    string subtype = NormalizeDimensionSubtype(op.DimensionSubtype);
                    if (subtype == "unsupported" || op.Start is null || op.End is null)
                    {
                        manifest.MissingPostconditions.Add($"{h}:unsupported_or_incomplete_dimension");
                        break;
                    }
                    double[] p1 = Pad3(op.Start);
                    double[] p2 = Pad3(op.End);
                    double[] mid = op.Center is not null
                        ? Pad3(op.Center)
                        : [(p1[0] + p2[0]) * 0.5, (p1[1] + p2[1]) * 0.5 + 1.0, p1[2]];
                    double rotDeg = op.RotationDeg ?? 0.0;
                    double expectedMeasurement;
                    if (subtype == "rotated")
                    {
                        double rotRad = rotDeg * (Math.PI / 180.0);
                        expectedMeasurement = Math.Abs((p2[0] - p1[0]) * Math.Cos(rotRad) + (p2[1] - p1[1]) * Math.Sin(rotRad));
                    }
                    else
                    {
                        double dx = p2[0] - p1[0], dy = p2[1] - p1[1], dz = p2[2] - p1[2];
                        expectedMeasurement = Math.Sqrt(dx * dx + dy * dy + dz * dz);
                    }
                    string? overrideTxt = string.IsNullOrWhiteSpace(op.TextValue) || op.TextValue.Trim() == "<>"
                        ? null
                        : op.TextValue;

                    manifest.CreatedEntities.Add(new EntityPostconditionSnapshot
                    {
                        Handle = h,
                        EntityType = "DIMENSION",
                        Layer = opLayer,
                        ColorIndex = op.ColorIndex,
                        Visible = true,
                        Normal = [0.0, 0.0, 1.0],
                        DimensionSubtype = subtype,
                        DefinitionPoints = [p1, p2],
                        DimensionLinePoint = subtype is "linear_or_aligned" or "rotated"
                            ? ComputeExpectedDimLinePoint(subtype, p1, p2, mid, rotDeg)
                            : null,
                        DimensionRotationDeg = subtype == "rotated" ? rotDeg : null,
                        DimensionMeasurement = expectedMeasurement,
                        TextValue = overrideTxt,
                    });
                    break;
                }
                case "move":
                {
                    double[] delta = Pad3(op.Delta);
                    foreach (string rawH in op.Handles ?? [])
                    {
                        if (!workingEntities.TryGetValue(rawH, out var ent) || IsUnsupportedDimensionTransform(ent))
                        {
                            manifest.MissingPostconditions.Add(rawH);
                            continue;
                        }
                        var updated = ApplyMove(ent, delta);
                        workingEntities[rawH] = updated;
                        manifest.ModifiedEntities[rawH] = updated;
                    }
                    break;
                }
                case "copy":
                {
                    double[] delta = Pad3(op.Delta);
                    foreach (string rawH in op.Handles ?? [])
                    {
                        if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"copy({rawH})", out var h)) break;
                        if (!workingEntities.TryGetValue(rawH, out var src) || IsUnsupportedDimensionTransform(src))
                        {
                            manifest.MissingPostconditions.Add(rawH);
                            continue;
                        }
                        var cloned = ApplyMove(src, delta);
                        cloned.Handle = h;
                        if (!string.IsNullOrWhiteSpace(op.TargetLayer)) cloned.Layer = op.TargetLayer!;
                        workingEntities[h] = cloned;
                        manifest.CreatedEntities.Add(cloned);
                    }
                    break;
                }
                case "rotate":
                {
                    double[] bp = Pad3(op.BasePoint);
                    double angleDeg = op.AngleDeg ?? 0.0;
                    foreach (string rawH in op.Handles ?? [])
                    {
                        if (!workingEntities.TryGetValue(rawH, out var ent) || IsUnsupportedDimensionTransform(ent))
                        {
                            manifest.MissingPostconditions.Add(rawH);
                            continue;
                        }
                        var updated = ApplyRotate(ent, bp, angleDeg);
                        workingEntities[rawH] = updated;
                        manifest.ModifiedEntities[rawH] = updated;
                    }
                    break;
                }
                case "scale":
                {
                    double[] bp = Pad3(op.BasePoint);
                    double factor = op.Factor ?? 1.0;
                    foreach (string rawH in op.Handles ?? [])
                    {
                        if (!workingEntities.TryGetValue(rawH, out var ent) || IsUnsupportedDimensionTransform(ent))
                        {
                            manifest.MissingPostconditions.Add(rawH);
                            continue;
                        }
                        var updated = ApplyScale(ent, bp, factor);
                        workingEntities[rawH] = updated;
                        manifest.ModifiedEntities[rawH] = updated;
                    }
                    break;
                }
                case "mirror":
                {
                    double[] p1 = Pad3(op.AxisP1);
                    double[] p2 = Pad3(op.AxisP2);
                    foreach (string rawH in op.Handles ?? [])
                    {
                        if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"mirror({rawH})", out var h)) break;
                        if (!workingEntities.TryGetValue(rawH, out var src) || IsUnsupportedDimensionTransform(src))
                        {
                            manifest.MissingPostconditions.Add(rawH);
                            continue;
                        }
                        var mirrored = ApplyMirror(src, p1, p2);
                        mirrored.Handle = h;
                        workingEntities[h] = mirrored;
                        manifest.CreatedEntities.Add(mirrored);
                        if (op.EraseSource == true)
                        {
                            manifest.ErasedHandles.Add(rawH);
                        }
                    }
                    break;
                }
                case "offset":
                {
                    double offsetDist = op.OffsetDistance ?? 0.0;
                    foreach (string rawH in op.Handles ?? [])
                    {
                        if (!TryNextHandle(createdHandles, ref createIdx, manifest, $"offset({rawH})", out var h)) break;
                        if (!workingEntities.TryGetValue(rawH, out var src)
                            || !double.IsFinite(offsetDist)
                            || Math.Abs(offsetDist) <= 1e-12
                            || !TryComputeExpectedOffset(src, offsetDist, h, op.TargetLayer, op.ColorIndex, out var expectedOffset))
                        {
                            manifest.MissingPostconditions.Add($"{h}:offset_unsupported_or_invalid({src?.EntityType ?? rawH})");
                            continue;
                        }
                        workingEntities[h] = expectedOffset!;
                        manifest.CreatedEntities.Add(expectedOffset!);
                    }
                    break;
                }
                case "erase":
                {
                    foreach (string rawH in op.Handles ?? [])
                    {
                        manifest.ErasedHandles.Add(rawH);
                    }
                    break;
                }
                case "set_properties":
                {
                    foreach (string rawH in op.Handles ?? [])
                    {
                        if (!workingEntities.TryGetValue(rawH, out var ent))
                        {
                            manifest.MissingPostconditions.Add(rawH);
                            continue;
                        }
                        var updated = ent.Clone();
                        if (!string.IsNullOrWhiteSpace(op.TargetLayer)) updated.Layer = op.TargetLayer!;
                        if (op.ColorIndex.HasValue) updated.ColorIndex = op.ColorIndex.Value;
                        if (!string.IsNullOrWhiteSpace(op.Linetype)) updated.Linetype = op.Linetype!;
                        if (op.Lineweight.HasValue) updated.LineweightHundredthsMm = op.Lineweight.Value;
                        if (op.IsOff.HasValue) updated.Visible = !op.IsOff.Value;
                        workingEntities[rawH] = updated;
                        manifest.ModifiedEntities[rawH] = updated;
                    }
                    break;
                }
                default:
                    HandleCadX1ExpectedOp(op, opLayer, workingEntities, preBlocks, manifest, createdHandles, ref createIdx, modifiedHandles);
                    break;
            }
        }

        // Ensure every handle reported by the executor has a postcondition entry.
        foreach (string ch in createdHandles)
        {
            if (!manifest.CreatedEntities.Any(e => string.Equals(e.Handle, ch, StringComparison.OrdinalIgnoreCase)))
            {
                manifest.MissingPostconditions.Add(ch);
            }
        }
        foreach (string mh in modifiedHandles)
        {
            if (mh.StartsWith("LAYER:", StringComparison.OrdinalIgnoreCase))
            {
                string lname = mh[6..];
                if (!manifest.ModifiedLayers.ContainsKey(lname))
                {
                    manifest.MissingPostconditions.Add(mh);
                }
            }
            else if (!manifest.ModifiedEntities.ContainsKey(mh))
            {
                manifest.MissingPostconditions.Add(mh);
            }
        }
        foreach (string eh in erasedHandles)
        {
            manifest.ErasedHandles.Add(eh);
        }

        return manifest;
    }

    public static PostconditionVerificationResult Verify(
        ExpectedPostconditionManifest manifest,
        IAutoCadReadbackSource source,
        int insunitsCode)
    {
        var tol = new CadVerificationTolerance(insunitsCode);
        var mismatches = new List<ReadbackMismatchDto>();
        int checkedCount = 0;
        int requiredPostconditions = 0;
        int missingFieldCount = 0;
        var verifiedEntityTypes = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        foreach (string missing in manifest.MissingPostconditions)
        {
            checkedCount++;
            requiredPostconditions++;
            missingFieldCount++;
            mismatches.Add(new ReadbackMismatchDto
            {
                Kind = "missing_postcondition",
                Target = missing,
                Field = "expected_postcondition",
                Expected = "present",
                Actual = "missing",
                Message = $"Expected postcondition missing for target '{missing}'."
            });
        }

        foreach (var exp in manifest.CreatedEntities)
        {
            checkedCount++;
            if (!string.IsNullOrWhiteSpace(exp.EntityType)) verifiedEntityTypes.Add(exp.EntityType);
            var actual = source.TryGetEntity(exp.Handle);
            if (actual is null)
            {
                requiredPostconditions++;
                missingFieldCount++;
                mismatches.Add(new ReadbackMismatchDto
                {
                    Kind = "created_entity",
                    Target = exp.Handle,
                    Field = "existence",
                    Expected = "live",
                    Actual = "missing_or_erased",
                    Message = $"Created entity '{exp.Handle}' does not exist after commit."
                });
                continue;
            }
            string kind = exp.EntityType == "INSERT" ? "block_insert" : "created_entity";
            VerifyMandatoryFieldsForEntityType(exp, actual, mismatches, ref requiredPostconditions, ref missingFieldCount);
            CompareEntity(kind, exp, actual, tol, mismatches);
        }

        foreach (var kv in manifest.ModifiedEntities)
        {
            checkedCount++;
            var exp = kv.Value;
            if (!string.IsNullOrWhiteSpace(exp.EntityType)) verifiedEntityTypes.Add(exp.EntityType);
            var actual = source.TryGetEntity(kv.Key);
            if (actual is null)
            {
                requiredPostconditions++;
                missingFieldCount++;
                mismatches.Add(new ReadbackMismatchDto
                {
                    Kind = "modified_entity",
                    Target = kv.Key,
                    Field = "existence",
                    Expected = "live",
                    Actual = "missing_or_erased",
                    Message = $"Modified entity '{kv.Key}' is missing after commit."
                });
                continue;
            }
            VerifyMandatoryFieldsForEntityType(exp, actual, mismatches, ref requiredPostconditions, ref missingFieldCount);
            CompareEntity("modified_entity", exp, actual, tol, mismatches);
        }

        foreach (string eh in manifest.ErasedHandles)
        {
            checkedCount++;
            requiredPostconditions++;
            verifiedEntityTypes.Add("ERASED");
            if (source.IsEntityLive(eh))
            {
                mismatches.Add(new ReadbackMismatchDto
                {
                    Kind = "erased_entity",
                    Target = eh,
                    Field = "existence",
                    Expected = "erased",
                    Actual = "live",
                    Message = $"Erased entity '{eh}' remained live after commit."
                });
            }
        }

        foreach (var kv in manifest.ModifiedLayers)
        {
            checkedCount++;
            verifiedEntityTypes.Add("LAYER");
            var exp = kv.Value;
            var actual = source.TryGetLayer(kv.Key);
            if (actual is null)
            {
                requiredPostconditions++;
                missingFieldCount++;
                mismatches.Add(new ReadbackMismatchDto
                {
                    Kind = "layer",
                    Target = $"LAYER:{kv.Key}",
                    Field = "existence",
                    Expected = "present",
                    Actual = "missing",
                    Message = $"Layer '{kv.Key}' does not exist after commit."
                });
                continue;
            }
            VerifyMandatoryLayerFields(exp, actual, mismatches, ref requiredPostconditions, ref missingFieldCount);
            CompareLayer(exp, actual, mismatches);
        }

        foreach (string ch in manifest.VerifiedCleanHandles)
        {
            checkedCount++;
            requiredPostconditions++;
            verifiedEntityTypes.Add("CLEAN_VERIFIED");
            var actual = source.TryGetEntity(ch);
            if (actual is null)
            {
                missingFieldCount++;
                AddMismatch("clean_entity", ch, "existence", "live", "missing_or_erased", mismatches);
            }
        }

        if (manifest.ExtraVerifiedChecks > 0)
        {
            checkedCount += manifest.ExtraVerifiedChecks;
            requiredPostconditions += manifest.ExtraVerifiedChecks;
            verifiedEntityTypes.Add("DATABASE_SYSVAR");
        }

        if (checkedCount == 0)
        {
            missingFieldCount++;
            mismatches.Add(new ReadbackMismatchDto
            {
                Kind = "missing_postcondition",
                Target = "batch",
                Field = "postconditions",
                Expected = ">= 1",
                Actual = "0",
                Message = "No mandatory postconditions were verified."
            });
        }

        bool completenessVerified = missingFieldCount == 0 && checkedCount > 0;
        return new PostconditionVerificationResult
        {
            Verified = mismatches.Count == 0 && completenessVerified,
            CheckedPostconditions = checkedCount,
            RequiredPostconditions = requiredPostconditions,
            MissingFieldCount = missingFieldCount,
            VerifiedEntityTypes = verifiedEntityTypes.OrderBy(t => t, StringComparer.OrdinalIgnoreCase).ToList(),
            CompletenessVerified = completenessVerified,
            Mismatches = mismatches,
        };
    }

    private static bool TryNextHandle(
        IReadOnlyList<string> handles,
        ref int index,
        ExpectedPostconditionManifest manifest,
        string label,
        out string handle)
    {
        if (index >= handles.Count)
        {
            manifest.MissingPostconditions.Add($"{label}#{index}");
            handle = string.Empty;
            return false;
        }
        handle = handles[index++];
        return true;
    }

    private static void CompareLayer(
        LayerPostconditionSnapshot exp,
        LayerPostconditionSnapshot act,
        List<ReadbackMismatchDto> mismatches)
    {
        string target = $"LAYER:{exp.Name}";
        if (!string.Equals(exp.Name, act.Name, StringComparison.OrdinalIgnoreCase))
            AddMismatch("layer", target, "name", exp.Name, act.Name, mismatches);
        if (exp.ColorIndex != act.ColorIndex)
            AddMismatch("layer", target, "color_index", exp.ColorIndex.ToString(CultureInfo.InvariantCulture), act.ColorIndex.ToString(CultureInfo.InvariantCulture), mismatches);
        if (!string.Equals(exp.Linetype, act.Linetype, StringComparison.OrdinalIgnoreCase))
            AddMismatch("layer", target, "linetype", exp.Linetype, act.Linetype, mismatches);
        if (exp.LineweightHundredthsMm != act.LineweightHundredthsMm)
            AddMismatch("layer", target, "lineweight", exp.LineweightHundredthsMm.ToString(CultureInfo.InvariantCulture), act.LineweightHundredthsMm.ToString(CultureInfo.InvariantCulture), mismatches);
        if (exp.IsFrozen != act.IsFrozen)
            AddMismatch("layer", target, "is_frozen", exp.IsFrozen.ToString(), act.IsFrozen.ToString(), mismatches);
        if (exp.IsLocked != act.IsLocked)
            AddMismatch("layer", target, "is_locked", exp.IsLocked.ToString(), act.IsLocked.ToString(), mismatches);
        if (exp.IsOff != act.IsOff)
            AddMismatch("layer", target, "is_off", exp.IsOff.ToString(), act.IsOff.ToString(), mismatches);
    }

    private static void VerifyMandatoryLayerFields(
        LayerPostconditionSnapshot exp,
        LayerPostconditionSnapshot act,
        List<ReadbackMismatchDto> mismatches,
        ref int requiredCount,
        ref int missingCount)
    {
        string target = $"LAYER:{exp.Name}";
        requiredCount += 7; // name, color_index, linetype, lineweight, is_frozen, is_locked, is_off
        if (string.IsNullOrWhiteSpace(exp.Name) || string.IsNullOrWhiteSpace(act.Name))
        {
            missingCount++;
            AddMismatch("incomplete_readback", target, "name",
                string.IsNullOrWhiteSpace(exp.Name) ? "mandatory" : "present",
                string.IsNullOrWhiteSpace(act.Name) ? "missing" : "present",
                mismatches);
        }
        if (string.IsNullOrWhiteSpace(exp.Linetype) || string.IsNullOrWhiteSpace(act.Linetype))
        {
            missingCount++;
            AddMismatch("incomplete_readback", target, "linetype",
                string.IsNullOrWhiteSpace(exp.Linetype) ? "mandatory" : "present",
                string.IsNullOrWhiteSpace(act.Linetype) ? "missing" : "present",
                mismatches);
        }
    }

    private static bool IsFiniteVec(double[]? vec, int minLen) =>
        vec is not null && vec.Length >= minLen && vec.All(double.IsFinite);

    private static void VerifyMandatoryFieldsForEntityType(
        EntityPostconditionSnapshot exp,
        EntityPostconditionSnapshot act,
        List<ReadbackMismatchDto> mismatches,
        ref int requiredCount,
        ref int missingCount)
    {
        int req = 0;
        int miss = 0;
        void Require(string field, bool expOk, bool actOk)
        {
            req++;
            if (!expOk || !actOk)
            {
                miss++;
                AddMismatch(
                    "incomplete_readback",
                    exp.Handle,
                    field,
                    expOk ? "present" : "mandatory",
                    actOk ? "present" : "missing",
                    mismatches);
            }
        }

        Require("entity_type", !string.IsNullOrWhiteSpace(exp.EntityType), !string.IsNullOrWhiteSpace(act.EntityType));
        Require("layer", !string.IsNullOrWhiteSpace(exp.Layer), !string.IsNullOrWhiteSpace(act.Layer));
        Require("visible", exp.Visible.HasValue, act.Visible.HasValue);
        Require("normal", IsFiniteVec(exp.Normal, 3), IsFiniteVec(act.Normal, 3));

        string etype = exp.EntityType.ToUpperInvariant();
        switch (etype)
        {
            case "LINE":
                Require("start", IsFiniteVec(exp.Start, 2), IsFiniteVec(act.Start, 2));
                Require("end", IsFiniteVec(exp.End, 2), IsFiniteVec(act.End, 2));
                break;
            case "CIRCLE":
                Require("center", IsFiniteVec(exp.Center, 2), IsFiniteVec(act.Center, 2));
                Require("radius", exp.Radius.HasValue && double.IsFinite(exp.Radius.Value), act.Radius.HasValue && double.IsFinite(act.Radius.Value));
                break;
            case "ARC":
                Require("center", IsFiniteVec(exp.Center, 2), IsFiniteVec(act.Center, 2));
                Require("radius", exp.Radius.HasValue && double.IsFinite(exp.Radius.Value), act.Radius.HasValue && double.IsFinite(act.Radius.Value));
                Require("start_angle_rad", exp.StartAngleRad.HasValue && double.IsFinite(exp.StartAngleRad.Value), act.StartAngleRad.HasValue && double.IsFinite(act.StartAngleRad.Value));
                Require("end_angle_rad", exp.EndAngleRad.HasValue && double.IsFinite(exp.EndAngleRad.Value), act.EndAngleRad.HasValue && double.IsFinite(act.EndAngleRad.Value));
                break;
            case "LWPOLYLINE":
                Require("vertices", exp.Vertices is { Count: >= 2 }, act.Vertices is { Count: >= 2 });
                Require("is_closed", exp.IsClosed.HasValue, act.IsClosed.HasValue);
                Require("elevation", exp.Elevation.HasValue && double.IsFinite(exp.Elevation.Value), act.Elevation.HasValue && double.IsFinite(act.Elevation.Value));
                break;
            case "INSERT":
                Require("block_name", !string.IsNullOrWhiteSpace(exp.BlockName), !string.IsNullOrWhiteSpace(act.BlockName));
                Require("insertion_point", IsFiniteVec(exp.InsertionPoint, 2), IsFiniteVec(act.InsertionPoint, 2));
                Require("scale", IsFiniteVec(exp.Scale, 3), IsFiniteVec(act.Scale, 3));
                Require("rotation_deg", exp.RotationDeg.HasValue && double.IsFinite(exp.RotationDeg.Value), act.RotationDeg.HasValue && double.IsFinite(act.RotationDeg.Value));
                if (exp.Attributes is { Count: > 0 })
                {
                    Require("attributes", true, act.Attributes is not null);
                }
                break;
            case "TEXT":
            case "MTEXT":
                Require("text_position", IsFiniteVec(exp.TextPosition, 2), IsFiniteVec(act.TextPosition, 2));
                Require("text_value", exp.TextValue is not null, act.TextValue is not null);
                Require("text_height", exp.TextHeight.HasValue && double.IsFinite(exp.TextHeight.Value), act.TextHeight.HasValue && double.IsFinite(act.TextHeight.Value));
                Require("rotation_deg", exp.RotationDeg.HasValue && double.IsFinite(exp.RotationDeg.Value), act.RotationDeg.HasValue && double.IsFinite(act.RotationDeg.Value));
                break;
            case "DIMENSION":
            {
                string normSub = NormalizeDimensionSubtype(exp.DimensionSubtype);
                Require(
                    "dimension_subtype",
                    !string.IsNullOrWhiteSpace(exp.DimensionSubtype) && normSub != "unsupported",
                    !string.IsNullOrWhiteSpace(act.DimensionSubtype) && !string.Equals(act.DimensionSubtype, "unsupported", StringComparison.OrdinalIgnoreCase));
                Require("definition_points", exp.DefinitionPoints is { Count: >= 2 }, act.DefinitionPoints is { Count: >= 2 });
                Require("dimension_measurement", exp.DimensionMeasurement.HasValue && double.IsFinite(exp.DimensionMeasurement.Value), act.DimensionMeasurement.HasValue && double.IsFinite(act.DimensionMeasurement.Value));
                if (normSub is "linear_or_aligned" or "rotated")
                {
                    Require("dimension_line_point", IsFiniteVec(exp.DimensionLinePoint, 2), IsFiniteVec(act.DimensionLinePoint, 2));
                }
                if (normSub == "rotated")
                {
                    Require("dimension_rotation_deg", exp.DimensionRotationDeg.HasValue && double.IsFinite(exp.DimensionRotationDeg.Value), act.DimensionRotationDeg.HasValue && double.IsFinite(act.DimensionRotationDeg.Value));
                }
                break;
            }
            case "POINT":
                Require("start", IsFiniteVec(exp.Start, 2), IsFiniteVec(act.Start, 2));
                break;
            case "RAY":
            case "XLINE":
                Require("start", IsFiniteVec(exp.Start, 2), IsFiniteVec(act.Start, 2));
                Require("direction_vector", IsFiniteVec(exp.DirectionVector, 2), IsFiniteVec(act.DirectionVector, 2));
                break;
            case "ELLIPSE":
                Require("center", IsFiniteVec(exp.Center, 2), IsFiniteVec(act.Center, 2));
                Require("major_axis", IsFiniteVec(exp.MajorAxis, 2), IsFiniteVec(act.MajorAxis, 2));
                Require("radius_ratio", exp.RadiusRatio.HasValue && double.IsFinite(exp.RadiusRatio.Value), act.RadiusRatio.HasValue && double.IsFinite(act.RadiusRatio.Value));
                Require("start_angle_rad", exp.StartAngleRad.HasValue && double.IsFinite(exp.StartAngleRad.Value), act.StartAngleRad.HasValue && double.IsFinite(act.StartAngleRad.Value));
                Require("end_angle_rad", exp.EndAngleRad.HasValue && double.IsFinite(exp.EndAngleRad.Value), act.EndAngleRad.HasValue && double.IsFinite(act.EndAngleRad.Value));
                break;
            case "SPLINE":
                Require("spline_points", (exp.FitPoints is { Count: >= 2 }) || (exp.ControlPoints is { Count: >= 2 }), (act.FitPoints is { Count: >= 2 }) || (act.ControlPoints is { Count: >= 2 }));
                Require("is_closed", exp.IsClosed.HasValue, act.IsClosed.HasValue);
                break;
            case "SOLID":
                Require("corners", exp.Corners is { Count: >= 3 }, act.Corners is { Count: >= 3 });
                break;
            case "REGION":
                Require("region_area", act.RegionArea.HasValue && double.IsFinite(act.RegionArea.Value) && act.RegionArea.Value > 0.0, act.RegionArea.HasValue && double.IsFinite(act.RegionArea.Value) && act.RegionArea.Value > 0.0);
                Require("region_perimeter", act.RegionPerimeter.HasValue && double.IsFinite(act.RegionPerimeter.Value) && act.RegionPerimeter.Value > 0.0, act.RegionPerimeter.HasValue && double.IsFinite(act.RegionPerimeter.Value) && act.RegionPerimeter.Value > 0.0);
                Require("bbox_min", true, IsFiniteVec(act.BboxMin, 2));
                Require("bbox_max", true, IsFiniteVec(act.BboxMax, 2));
                break;
            case "3DSOLID":
                Require("solid_volume", act.SolidVolume.HasValue && double.IsFinite(act.SolidVolume.Value) && act.SolidVolume.Value > 0.0,
                    act.SolidVolume.HasValue && double.IsFinite(act.SolidVolume.Value) && act.SolidVolume.Value > 0.0
                    && (!exp.SolidVolume.HasValue || Math.Abs(exp.SolidVolume.Value - act.SolidVolume.Value) <= Math.Max(1e-3, 1e-3 * exp.SolidVolume.Value)));
                Require("bbox_min", true, IsFiniteVec(act.BboxMin, 3));
                Require("bbox_max", true, IsFiniteVec(act.BboxMax, 3));
                break;
            case "HATCH":
                Require("hatch_pattern_name", !string.IsNullOrWhiteSpace(exp.HatchPatternName), !string.IsNullOrWhiteSpace(act.HatchPatternName));
                Require("hatch_loop_count", exp.HatchLoopCount is > 0, act.HatchLoopCount is > 0);
                break;
            case "MLEADER":
            case "LEADER":
                Require("leader_line_count", exp.LeaderLineCount is > 0, act.LeaderLineCount is > 0);
                break;
            case "ACAD_TABLE":
                Require("table_rows", exp.TableRows is > 0, act.TableRows is > 0);
                Require("table_columns", exp.TableColumns is > 0, act.TableColumns is > 0);
                break;
            case "WIPEOUT":
                Require("bbox_min", IsFiniteVec(exp.BboxMin, 2), IsFiniteVec(act.BboxMin, 2));
                Require("bbox_max", IsFiniteVec(exp.BboxMax, 2), IsFiniteVec(act.BboxMax, 2));
                break;
            default:
                Require("bbox_min", IsFiniteVec(exp.BboxMin, 2), IsFiniteVec(act.BboxMin, 2));
                Require("bbox_max", IsFiniteVec(exp.BboxMax, 2), IsFiniteVec(act.BboxMax, 2));
                break;
        }
        requiredCount += req;
        missingCount += miss;
    }

    private static void CompareEntity(
        string kind,
        EntityPostconditionSnapshot exp,
        EntityPostconditionSnapshot act,
        CadVerificationTolerance tol,
        List<ReadbackMismatchDto> mismatches)
    {
        if (!string.Equals(exp.EntityType, act.EntityType, StringComparison.OrdinalIgnoreCase))
            AddMismatch(kind, exp.Handle, "entity_type", exp.EntityType, act.EntityType, mismatches);
        if (!string.Equals(exp.Layer, act.Layer, StringComparison.OrdinalIgnoreCase))
            AddMismatch(kind, exp.Handle, "layer", exp.Layer, act.Layer, mismatches);
        if (exp.ColorIndex.HasValue && exp.ColorIndex != act.ColorIndex)
            AddMismatch(kind, exp.Handle, "color_index", exp.ColorIndex.Value.ToString(CultureInfo.InvariantCulture), act.ColorIndex?.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (!string.IsNullOrWhiteSpace(exp.Linetype) && !string.Equals(exp.Linetype, act.Linetype, StringComparison.OrdinalIgnoreCase))
            AddMismatch(kind, exp.Handle, "linetype", exp.Linetype, act.Linetype ?? "null", mismatches);
        if (exp.LineweightHundredthsMm.HasValue && exp.LineweightHundredthsMm != act.LineweightHundredthsMm)
            AddMismatch(kind, exp.Handle, "lineweight", exp.LineweightHundredthsMm.Value.ToString(CultureInfo.InvariantCulture), act.LineweightHundredthsMm?.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.Visible.HasValue && (!act.Visible.HasValue || exp.Visible != act.Visible))
            AddMismatch(kind, exp.Handle, "visible", exp.Visible.Value.ToString(), act.Visible?.ToString() ?? "null", mismatches);
        if (exp.Normal is not null && (act.Normal is null || !tol.Vector3Equals(exp.Normal, act.Normal)))
            AddMismatch(kind, exp.Handle, "normal", FormatVec(exp.Normal), FormatVec(act.Normal), mismatches);
        if (exp.Elevation.HasValue && (!act.Elevation.HasValue || !tol.LengthEquals(exp.Elevation.Value, act.Elevation.Value)))
            AddMismatch(kind, exp.Handle, "elevation", exp.Elevation.Value.ToString("R", CultureInfo.InvariantCulture), act.Elevation?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.ConstantWidth.HasValue && (!act.ConstantWidth.HasValue || !tol.LengthEquals(exp.ConstantWidth.Value, act.ConstantWidth.Value)))
            AddMismatch(kind, exp.Handle, "constant_width", exp.ConstantWidth.Value.ToString("R", CultureInfo.InvariantCulture), act.ConstantWidth?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);

        if (exp.Start is not null && !tol.Point3Equals(exp.Start, act.Start))
            AddMismatch(kind, exp.Handle, "start", FormatVec(exp.Start), FormatVec(act.Start), mismatches);
        if (exp.End is not null && !tol.Point3Equals(exp.End, act.End))
            AddMismatch(kind, exp.Handle, "end", FormatVec(exp.End), FormatVec(act.End), mismatches);
        if (exp.Center is not null && !tol.Point3Equals(exp.Center, act.Center))
            AddMismatch(kind, exp.Handle, "center", FormatVec(exp.Center), FormatVec(act.Center), mismatches);
        if (exp.Radius.HasValue && (!act.Radius.HasValue || !tol.LengthEquals(exp.Radius.Value, act.Radius.Value)))
            AddMismatch(kind, exp.Handle, "radius", exp.Radius.Value.ToString("R", CultureInfo.InvariantCulture), act.Radius?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.StartAngleRad.HasValue && (!act.StartAngleRad.HasValue || !tol.AngleRadEquals(exp.StartAngleRad.Value, act.StartAngleRad.Value)))
            AddMismatch(kind, exp.Handle, "start_angle_rad", exp.StartAngleRad.Value.ToString("R", CultureInfo.InvariantCulture), act.StartAngleRad?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.EndAngleRad.HasValue && (!act.EndAngleRad.HasValue || !tol.AngleRadEquals(exp.EndAngleRad.Value, act.EndAngleRad.Value)))
            AddMismatch(kind, exp.Handle, "end_angle_rad", exp.EndAngleRad.Value.ToString("R", CultureInfo.InvariantCulture), act.EndAngleRad?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);

        if (exp.MajorAxis is not null && !tol.Point3Equals(exp.MajorAxis, act.MajorAxis))
            AddMismatch(kind, exp.Handle, "major_axis", FormatVec(exp.MajorAxis), FormatVec(act.MajorAxis), mismatches);
        if (exp.RadiusRatio.HasValue && (!act.RadiusRatio.HasValue || Math.Abs(exp.RadiusRatio.Value - act.RadiusRatio.Value) > 1e-5))
            AddMismatch(kind, exp.Handle, "radius_ratio", exp.RadiusRatio.Value.ToString("R", CultureInfo.InvariantCulture), act.RadiusRatio?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.DirectionVector is not null && !tol.Vector3Equals(exp.DirectionVector, act.DirectionVector))
            AddMismatch(kind, exp.Handle, "direction_vector", FormatVec(exp.DirectionVector), FormatVec(act.DirectionVector), mismatches);
        if (exp.RegionArea.HasValue && (!act.RegionArea.HasValue || Math.Abs(exp.RegionArea.Value - act.RegionArea.Value) > Math.Max(tol.BaseLengthTol * 10.0, tol.RelativeTol * exp.RegionArea.Value)))
            AddMismatch(kind, exp.Handle, "region_area", exp.RegionArea.Value.ToString("R", CultureInfo.InvariantCulture), act.RegionArea?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.RegionPerimeter.HasValue && (!act.RegionPerimeter.HasValue || !tol.LengthEquals(exp.RegionPerimeter.Value, act.RegionPerimeter.Value)))
            AddMismatch(kind, exp.Handle, "region_perimeter", exp.RegionPerimeter.Value.ToString("R", CultureInfo.InvariantCulture), act.RegionPerimeter?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);

        if (exp.Corners is not null)
        {
            if (act.Corners is null || exp.Corners.Count != act.Corners.Count)
                AddMismatch(kind, exp.Handle, "corners.count", exp.Corners.Count.ToString(CultureInfo.InvariantCulture), act.Corners?.Count.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
            else
            {
                for (int i = 0; i < exp.Corners.Count; i++)
                {
                    if (!tol.Point3Equals(exp.Corners[i], act.Corners[i]))
                        AddMismatch(kind, exp.Handle, $"corners[{i}]", FormatVec(exp.Corners[i]), FormatVec(act.Corners[i]), mismatches);
                }
            }
        }
        if (exp.FitPoints is { Count: > 0 })
        {
            if (act.FitPoints is null || exp.FitPoints.Count != act.FitPoints.Count)
                AddMismatch(kind, exp.Handle, "fit_points.count", exp.FitPoints.Count.ToString(CultureInfo.InvariantCulture), act.FitPoints?.Count.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
            else
            {
                for (int i = 0; i < exp.FitPoints.Count; i++)
                {
                    if (!tol.Point3Equals(exp.FitPoints[i], act.FitPoints[i]))
                        AddMismatch(kind, exp.Handle, $"fit_points[{i}]", FormatVec(exp.FitPoints[i]), FormatVec(act.FitPoints[i]), mismatches);
                }
            }
        }
        else if (exp.ControlPoints is { Count: > 0 })
        {
            if (act.ControlPoints is null || exp.ControlPoints.Count != act.ControlPoints.Count)
                AddMismatch(kind, exp.Handle, "control_points.count", exp.ControlPoints.Count.ToString(CultureInfo.InvariantCulture), act.ControlPoints?.Count.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
            else
            {
                for (int i = 0; i < exp.ControlPoints.Count; i++)
                {
                    if (!tol.Point3Equals(exp.ControlPoints[i], act.ControlPoints[i]))
                        AddMismatch(kind, exp.Handle, $"control_points[{i}]", FormatVec(exp.ControlPoints[i]), FormatVec(act.ControlPoints[i]), mismatches);
                }
            }
        }

        if (exp.Vertices is not null)
        {
            if (act.Vertices is null || exp.Vertices.Count != act.Vertices.Count)
            {
                AddMismatch(kind, exp.Handle, "vertices.count", exp.Vertices.Count.ToString(CultureInfo.InvariantCulture), act.Vertices?.Count.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
            }
            else
            {
                for (int i = 0; i < exp.Vertices.Count; i++)
                {
                    var ev = exp.Vertices[i];
                    var av = act.Vertices[i];
                    if (!tol.LengthEquals(ev.X, av.X) || !tol.LengthEquals(ev.Y, av.Y) || Math.Abs(ev.Bulge - av.Bulge) > 1e-6)
                    {
                        AddMismatch(kind, exp.Handle, $"vertices[{i}]", $"({ev.X:R},{ev.Y:R},b={ev.Bulge:R})", $"({av.X:R},{av.Y:R},b={av.Bulge:R})", mismatches);
                        break;
                    }
                }
            }
        }
        if (exp.IsClosed.HasValue && (!act.IsClosed.HasValue || exp.IsClosed != act.IsClosed))
            AddMismatch(kind, exp.Handle, "is_closed", exp.IsClosed.Value.ToString(), act.IsClosed?.ToString() ?? "null", mismatches);

        if (!string.IsNullOrWhiteSpace(exp.BlockName) && !string.Equals(exp.BlockName, act.BlockName, StringComparison.OrdinalIgnoreCase))
            AddMismatch(kind, exp.Handle, "block_name", exp.BlockName, act.BlockName ?? "null", mismatches);
        if (exp.InsertionPoint is not null && !tol.Point3Equals(exp.InsertionPoint, act.InsertionPoint))
            AddMismatch(kind, exp.Handle, "insertion_point", FormatVec(exp.InsertionPoint), FormatVec(act.InsertionPoint), mismatches);
        if (exp.Scale is not null && !tol.Point3Equals(exp.Scale, act.Scale))
            AddMismatch(kind, exp.Handle, "scale", FormatVec(exp.Scale), FormatVec(act.Scale), mismatches);
        if (exp.RotationDeg.HasValue && (!act.RotationDeg.HasValue || !tol.AngleDegEquals(exp.RotationDeg.Value, act.RotationDeg.Value)))
            AddMismatch(kind, exp.Handle, "rotation_deg", exp.RotationDeg.Value.ToString("R", CultureInfo.InvariantCulture), act.RotationDeg?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.Attributes is { Count: > 0 })
        {
            foreach (var kv in exp.Attributes)
            {
                if (act.Attributes is null || !act.Attributes.TryGetValue(kv.Key, out string? actualVal) || !string.Equals(kv.Value, actualVal, StringComparison.Ordinal))
                {
                    AddMismatch("attribute", exp.Handle, $"attributes[{kv.Key}]", kv.Value, act.Attributes?.GetValueOrDefault(kv.Key) ?? "missing", mismatches);
                }
            }
        }

        if (exp.TextPosition is not null && !tol.Point3Equals(exp.TextPosition, act.TextPosition))
            AddMismatch(kind, exp.Handle, "text_position", FormatVec(exp.TextPosition), FormatVec(act.TextPosition), mismatches);
        if (exp.TextValue is not null && !string.Equals(exp.TextValue, act.TextValue, StringComparison.Ordinal))
            AddMismatch(kind, exp.Handle, "text_value", exp.TextValue, act.TextValue ?? "null", mismatches);
        if (exp.TextHeight.HasValue && (!act.TextHeight.HasValue || !tol.LengthEquals(exp.TextHeight.Value, act.TextHeight.Value)))
            AddMismatch(kind, exp.Handle, "text_height", exp.TextHeight.Value.ToString("R", CultureInfo.InvariantCulture), act.TextHeight?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (!string.IsNullOrWhiteSpace(exp.DimensionSubtype) && !string.Equals(exp.DimensionSubtype, act.DimensionSubtype, StringComparison.OrdinalIgnoreCase))
            AddMismatch(kind, exp.Handle, "dimension_subtype", exp.DimensionSubtype, act.DimensionSubtype ?? "null", mismatches);
        if (exp.DefinitionPoints is not null)
        {
            if (act.DefinitionPoints is null || act.DefinitionPoints.Count != exp.DefinitionPoints.Count)
            {
                AddMismatch(kind, exp.Handle, "definition_points.count", exp.DefinitionPoints.Count.ToString(CultureInfo.InvariantCulture), act.DefinitionPoints?.Count.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
            }
            else
            {
                for (int i = 0; i < exp.DefinitionPoints.Count; i++)
                {
                    if (!tol.Point3Equals(exp.DefinitionPoints[i], act.DefinitionPoints[i]))
                    {
                        AddMismatch(kind, exp.Handle, $"definition_points[{i}]", FormatVec(exp.DefinitionPoints[i]), FormatVec(act.DefinitionPoints[i]), mismatches);
                    }
                }
            }
        }
        if (exp.DimensionLinePoint is not null && !tol.Point3Equals(exp.DimensionLinePoint, act.DimensionLinePoint))
            AddMismatch(kind, exp.Handle, "dimension_line_point", FormatVec(exp.DimensionLinePoint), FormatVec(act.DimensionLinePoint), mismatches);
        if (exp.DimensionRotationDeg.HasValue && (!act.DimensionRotationDeg.HasValue || !tol.AngleDegEquals(exp.DimensionRotationDeg.Value, act.DimensionRotationDeg.Value)))
            AddMismatch(kind, exp.Handle, "dimension_rotation_deg", exp.DimensionRotationDeg.Value.ToString("R", CultureInfo.InvariantCulture), act.DimensionRotationDeg?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.DimensionMeasurement.HasValue)
        {
            string normSub = NormalizeDimensionSubtype(exp.DimensionSubtype);
            bool measOk = normSub is "angular_3point" or "angular_2line"
                ? (act.DimensionMeasurement.HasValue && tol.AngleRadEquals(exp.DimensionMeasurement.Value, act.DimensionMeasurement.Value))
                : (act.DimensionMeasurement.HasValue && tol.LengthEquals(exp.DimensionMeasurement.Value, act.DimensionMeasurement.Value));
            if (!measOk)
                AddMismatch(kind, exp.Handle, "dimension_measurement", exp.DimensionMeasurement.Value.ToString("R", CultureInfo.InvariantCulture), act.DimensionMeasurement?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        }

        if (!string.IsNullOrWhiteSpace(exp.TextStyleName) && !string.Equals(exp.TextStyleName, act.TextStyleName, StringComparison.OrdinalIgnoreCase))
            AddMismatch(kind, exp.Handle, "text_style_name", exp.TextStyleName, act.TextStyleName ?? "null", mismatches);
        if (exp.TextWidth.HasValue && (!act.TextWidth.HasValue || !tol.LengthEquals(exp.TextWidth.Value, act.TextWidth.Value)))
            AddMismatch(kind, exp.Handle, "text_width", exp.TextWidth.Value.ToString("R", CultureInfo.InvariantCulture), act.TextWidth?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.BackgroundFillEnabled.HasValue && (!act.BackgroundFillEnabled.HasValue || exp.BackgroundFillEnabled != act.BackgroundFillEnabled))
            AddMismatch(kind, exp.Handle, "background_fill_enabled", exp.BackgroundFillEnabled.Value.ToString(), act.BackgroundFillEnabled?.ToString() ?? "null", mismatches);

        if (!string.IsNullOrWhiteSpace(exp.HatchPatternName) && !string.Equals(exp.HatchPatternName, act.HatchPatternName, StringComparison.OrdinalIgnoreCase))
            AddMismatch(kind, exp.Handle, "hatch_pattern_name", exp.HatchPatternName, act.HatchPatternName ?? "null", mismatches);
        if (exp.HatchSolidFill.HasValue && (!act.HatchSolidFill.HasValue || exp.HatchSolidFill != act.HatchSolidFill))
            AddMismatch(kind, exp.Handle, "hatch_solid_fill", exp.HatchSolidFill.Value.ToString(), act.HatchSolidFill?.ToString() ?? "null", mismatches);
        if (exp.HatchAssociative.HasValue && (!act.HatchAssociative.HasValue || exp.HatchAssociative != act.HatchAssociative))
            AddMismatch(kind, exp.Handle, "hatch_associative", exp.HatchAssociative.Value.ToString(), act.HatchAssociative?.ToString() ?? "null", mismatches);
        if (exp.HatchLoopCount.HasValue && exp.HatchLoopCount != act.HatchLoopCount)
            AddMismatch(kind, exp.Handle, "hatch_loop_count", exp.HatchLoopCount.Value.ToString(CultureInfo.InvariantCulture), act.HatchLoopCount?.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.HatchScale.HasValue && (!act.HatchScale.HasValue || Math.Abs(exp.HatchScale.Value - act.HatchScale.Value) > 1e-5))
            AddMismatch(kind, exp.Handle, "hatch_scale", exp.HatchScale.Value.ToString("R", CultureInfo.InvariantCulture), act.HatchScale?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.HatchAngleDeg.HasValue && (!act.HatchAngleDeg.HasValue || !tol.AngleDegEquals(exp.HatchAngleDeg.Value, act.HatchAngleDeg.Value)))
            AddMismatch(kind, exp.Handle, "hatch_angle_deg", exp.HatchAngleDeg.Value.ToString("R", CultureInfo.InvariantCulture), act.HatchAngleDeg?.ToString("R", CultureInfo.InvariantCulture) ?? "null", mismatches);

        if (exp.LeaderLineCount.HasValue && exp.LeaderLineCount != act.LeaderLineCount)
            AddMismatch(kind, exp.Handle, "leader_line_count", exp.LeaderLineCount.Value.ToString(CultureInfo.InvariantCulture), act.LeaderLineCount?.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.TableRows.HasValue && exp.TableRows != act.TableRows)
            AddMismatch(kind, exp.Handle, "table_rows", exp.TableRows.Value.ToString(CultureInfo.InvariantCulture), act.TableRows?.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.TableColumns.HasValue && exp.TableColumns != act.TableColumns)
            AddMismatch(kind, exp.Handle, "table_columns", exp.TableColumns.Value.ToString(CultureInfo.InvariantCulture), act.TableColumns?.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
        if (exp.TableCells is not null)
        {
            if (act.TableCells is null || act.TableCells.Count != exp.TableCells.Count)
                AddMismatch(kind, exp.Handle, "table_cells.rows", exp.TableCells.Count.ToString(CultureInfo.InvariantCulture), act.TableCells?.Count.ToString(CultureInfo.InvariantCulture) ?? "null", mismatches);
            else
            {
                for (int r = 0; r < exp.TableCells.Count; r++)
                {
                    if (act.TableCells[r].Count != exp.TableCells[r].Count)
                    {
                        AddMismatch(kind, exp.Handle, $"table_cells[{r}].cols", exp.TableCells[r].Count.ToString(CultureInfo.InvariantCulture), act.TableCells[r].Count.ToString(CultureInfo.InvariantCulture), mismatches);
                        break;
                    }
                    for (int c = 0; c < exp.TableCells[r].Count; c++)
                    {
                        if (!string.Equals(exp.TableCells[r][c], act.TableCells[r][c], StringComparison.Ordinal))
                        {
                            AddMismatch(kind, exp.Handle, $"table_cells[{r},{c}]", exp.TableCells[r][c], act.TableCells[r][c], mismatches);
                            break;
                        }
                    }
                }
            }
        }

        // Generic bounds comparison if no explicit point geometry was modeled for that entity type
        if (exp.Start is null && exp.Center is null && exp.InsertionPoint is null && exp.TextPosition is null && exp.Vertices is null
            && exp.FitPoints is null && exp.ControlPoints is null && exp.Corners is null && !exp.RegionArea.HasValue
            && string.IsNullOrWhiteSpace(exp.DimensionSubtype) && exp.BboxMin is not null && exp.BboxMax is not null)
        {
            if (!tol.Point3Equals(exp.BboxMin, act.BboxMin))
                AddMismatch(kind, exp.Handle, "bbox_min", FormatVec(exp.BboxMin), FormatVec(act.BboxMin), mismatches);
            if (!tol.Point3Equals(exp.BboxMax, act.BboxMax))
                AddMismatch(kind, exp.Handle, "bbox_max", FormatVec(exp.BboxMax), FormatVec(act.BboxMax), mismatches);
        }
    }

    private static void AddMismatch(
        string kind,
        string target,
        string field,
        string expected,
        string actual,
        List<ReadbackMismatchDto> mismatches)
    {
        mismatches.Add(new ReadbackMismatchDto
        {
            Kind = kind,
            Target = target,
            Field = field,
            Expected = expected,
            Actual = actual,
            Message = $"Postcondition mismatch on {target}.{field}: expected '{expected}', got '{actual}'."
        });
    }

    private static string FormatVec(double[]? v) =>
        v is null ? "null" : "[" + string.Join(", ", v.Select(x => x.ToString("R", CultureInfo.InvariantCulture))) + "]";

    private static double[] Pad3(double[]? arr) =>
        arr is null ? [0.0, 0.0, 0.0] : [arr[0], arr[1], arr.Length > 2 ? arr[2] : 0.0];

    private static string NormalizeDimensionSubtype(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)
            || string.Equals(raw, "linear_or_aligned", StringComparison.OrdinalIgnoreCase)
            || string.Equals(raw, "aligned", StringComparison.OrdinalIgnoreCase))
        {
            return "linear_or_aligned";
        }
        if (string.Equals(raw, "rotated", StringComparison.OrdinalIgnoreCase)) return "rotated";
        if (string.Equals(raw, "radial", StringComparison.OrdinalIgnoreCase)) return "radial";
        if (string.Equals(raw, "diameter", StringComparison.OrdinalIgnoreCase)) return "diameter";
        if (string.Equals(raw, "angular_3point", StringComparison.OrdinalIgnoreCase)) return "angular_3point";
        if (string.Equals(raw, "angular_2line", StringComparison.OrdinalIgnoreCase)) return "angular_2line";
        if (string.Equals(raw, "ordinate_x", StringComparison.OrdinalIgnoreCase)) return "ordinate_x";
        if (string.Equals(raw, "ordinate_y", StringComparison.OrdinalIgnoreCase)) return "ordinate_y";
        if (string.Equals(raw, "arc_length", StringComparison.OrdinalIgnoreCase)) return "arc_length";
        return "unsupported";
    }

    private static bool IsUnsupportedDimensionTransform(EntityPostconditionSnapshot ent) =>
        string.Equals(ent.EntityType, "DIMENSION", StringComparison.OrdinalIgnoreCase)
        && string.Equals(ent.DimensionSubtype, "unsupported", StringComparison.OrdinalIgnoreCase);

    private static double[] ComputeExpectedDimLinePoint(
        string subtype,
        double[] p1,
        double[] p2,
        double[] mid,
        double rotDeg)
    {
        double ux, uy;
        if (subtype == "rotated")
        {
            double rotRad = rotDeg * (Math.PI / 180.0);
            ux = Math.Cos(rotRad);
            uy = Math.Sin(rotRad);
        }
        else
        {
            double dx = p2[0] - p1[0];
            double dy = p2[1] - p1[1];
            double len = Math.Sqrt(dx * dx + dy * dy);
            if (!double.IsFinite(len) || len <= 1e-12) return mid;
            ux = dx / len;
            uy = dy / len;
        }
        // AutoCAD normalizes DimLinePoint (DXF group 10) onto the extension line through XLine2Point.
        double nx = -uy;
        double ny = ux;
        double offset = (mid[0] - p2[0]) * nx + (mid[1] - p2[1]) * ny;
        return [p2[0] + offset * nx, p2[1] + offset * ny, p2.Length > 2 ? p2[2] : mid[2]];
    }

    private static EntityPostconditionSnapshot ApplyMove(EntityPostconditionSnapshot src, double[] delta)
    {
        var dst = src.Clone();
        dst.Start = Shift(dst.Start, delta);
        dst.End = Shift(dst.End, delta);
        dst.Center = Shift(dst.Center, delta);
        dst.InsertionPoint = Shift(dst.InsertionPoint, delta);
        dst.TextPosition = Shift(dst.TextPosition, delta);
        dst.DimensionLinePoint = Shift(dst.DimensionLinePoint, delta);
        if (dst.DefinitionPoints is not null)
        {
            dst.DefinitionPoints = dst.DefinitionPoints.Select(p => Shift(p, delta)!).ToList();
        }
        if (dst.FitPoints is not null) dst.FitPoints = dst.FitPoints.Select(p => Shift(p, delta)!).ToList();
        if (dst.ControlPoints is not null) dst.ControlPoints = dst.ControlPoints.Select(p => Shift(p, delta)!).ToList();
        if (dst.Corners is not null) dst.Corners = dst.Corners.Select(p => Shift(p, delta)!).ToList();
        dst.BboxMin = Shift(dst.BboxMin, delta);
        dst.BboxMax = Shift(dst.BboxMax, delta);
        if (dst.Vertices is not null)
        {
            foreach (var v in dst.Vertices)
            {
                v.X += delta[0];
                v.Y += delta[1];
            }
        }
        return dst;
    }

    private static EntityPostconditionSnapshot ApplyRotate(EntityPostconditionSnapshot src, double[] bp, double angleDeg)
    {
        var dst = src.Clone();
        double rad = angleDeg * (Math.PI / 180.0);
        dst.Start = Rot(dst.Start, bp, rad);
        dst.End = Rot(dst.End, bp, rad);
        dst.Center = Rot(dst.Center, bp, rad);
        dst.InsertionPoint = Rot(dst.InsertionPoint, bp, rad);
        dst.TextPosition = Rot(dst.TextPosition, bp, rad);
        dst.DimensionLinePoint = Rot(dst.DimensionLinePoint, bp, rad);
        if (dst.MajorAxis is not null) dst.MajorAxis = Rot(dst.MajorAxis, [0.0, 0.0, 0.0], rad);
        if (dst.DirectionVector is not null) dst.DirectionVector = Rot(dst.DirectionVector, [0.0, 0.0, 0.0], rad);
        if (dst.FitPoints is not null) dst.FitPoints = dst.FitPoints.Select(p => Rot(p, bp, rad)!).ToList();
        if (dst.ControlPoints is not null) dst.ControlPoints = dst.ControlPoints.Select(p => Rot(p, bp, rad)!).ToList();
        if (dst.Corners is not null) dst.Corners = dst.Corners.Select(p => Rot(p, bp, rad)!).ToList();
        if (dst.DefinitionPoints is not null)
        {
            dst.DefinitionPoints = dst.DefinitionPoints.Select(p => Rot(p, bp, rad)!).ToList();
        }
        if (dst.DimensionRotationDeg.HasValue) dst.DimensionRotationDeg += angleDeg;
        if (dst.RotationDeg.HasValue) dst.RotationDeg += angleDeg;
        if (dst.StartAngleRad.HasValue && !string.Equals(dst.EntityType, "ELLIPSE", StringComparison.OrdinalIgnoreCase)) dst.StartAngleRad += rad;
        if (dst.EndAngleRad.HasValue && !string.Equals(dst.EntityType, "ELLIPSE", StringComparison.OrdinalIgnoreCase)) dst.EndAngleRad += rad;
        if (dst.Vertices is not null)
        {
            double c = Math.Cos(rad), s = Math.Sin(rad);
            foreach (var v in dst.Vertices)
            {
                double dx = v.X - bp[0], dy = v.Y - bp[1];
                v.X = bp[0] + dx * c - dy * s;
                v.Y = bp[1] + dx * s + dy * c;
            }
        }
        dst.BboxMin = null;
        dst.BboxMax = null;
        return dst;
    }

    private static EntityPostconditionSnapshot ApplyScale(EntityPostconditionSnapshot src, double[] bp, double factor)
    {
        var dst = src.Clone();
        dst.Start = ScalePt(dst.Start, bp, factor);
        dst.End = ScalePt(dst.End, bp, factor);
        dst.Center = ScalePt(dst.Center, bp, factor);
        dst.InsertionPoint = ScalePt(dst.InsertionPoint, bp, factor);
        dst.TextPosition = ScalePt(dst.TextPosition, bp, factor);
        dst.DimensionLinePoint = ScalePt(dst.DimensionLinePoint, bp, factor);
        if (dst.MajorAxis is not null) dst.MajorAxis = ScalePt(dst.MajorAxis, [0.0, 0.0, 0.0], factor);
        if (dst.FitPoints is not null) dst.FitPoints = dst.FitPoints.Select(p => ScalePt(p, bp, factor)!).ToList();
        if (dst.ControlPoints is not null) dst.ControlPoints = dst.ControlPoints.Select(p => ScalePt(p, bp, factor)!).ToList();
        if (dst.Corners is not null) dst.Corners = dst.Corners.Select(p => ScalePt(p, bp, factor)!).ToList();
        if (dst.ConstantWidth.HasValue) dst.ConstantWidth *= factor;
        if (dst.RegionArea.HasValue) dst.RegionArea *= factor * factor;
        if (dst.RegionPerimeter.HasValue) dst.RegionPerimeter *= factor;
        if (dst.DefinitionPoints is not null)
        {
            dst.DefinitionPoints = dst.DefinitionPoints.Select(p => ScalePt(p, bp, factor)!).ToList();
        }
        if (dst.DimensionMeasurement.HasValue) dst.DimensionMeasurement *= factor;
        if (dst.Radius.HasValue) dst.Radius *= factor;
        if (dst.TextHeight.HasValue) dst.TextHeight *= factor;
        if (dst.Scale is not null)
        {
            dst.Scale = [dst.Scale[0] * factor, dst.Scale[1] * factor, dst.Scale[2] * factor];
        }
        if (dst.Vertices is not null)
        {
            foreach (var v in dst.Vertices)
            {
                v.X = bp[0] + factor * (v.X - bp[0]);
                v.Y = bp[1] + factor * (v.Y - bp[1]);
            }
        }
        dst.BboxMin = null;
        dst.BboxMax = null;
        return dst;
    }

    private static EntityPostconditionSnapshot ApplyMirror(EntityPostconditionSnapshot src, double[] p1, double[] p2)
    {
        var dst = src.Clone();
        double dx = p2[0] - p1[0], dy = p2[1] - p1[1];
        double lenSq = dx * dx + dy * dy;
        if (lenSq <= 1e-18) return dst;
        double ux = dx / Math.Sqrt(lenSq), uy = dy / Math.Sqrt(lenSq);
        dst.Start = MirrorPt(dst.Start, p1, ux, uy);
        dst.End = MirrorPt(dst.End, p1, ux, uy);
        dst.Center = MirrorPt(dst.Center, p1, ux, uy);
        dst.InsertionPoint = MirrorPt(dst.InsertionPoint, p1, ux, uy);
        dst.TextPosition = MirrorPt(dst.TextPosition, p1, ux, uy);
        dst.DimensionLinePoint = MirrorPt(dst.DimensionLinePoint, p1, ux, uy);
        if (dst.MajorAxis is not null) dst.MajorAxis = MirrorPt(dst.MajorAxis, [0.0, 0.0, 0.0], ux, uy);
        if (dst.DirectionVector is not null) dst.DirectionVector = MirrorPt(dst.DirectionVector, [0.0, 0.0, 0.0], ux, uy);
        if (dst.FitPoints is not null) dst.FitPoints = dst.FitPoints.Select(p => MirrorPt(p, p1, ux, uy)!).ToList();
        if (dst.ControlPoints is not null) dst.ControlPoints = dst.ControlPoints.Select(p => MirrorPt(p, p1, ux, uy)!).ToList();
        if (dst.Corners is not null) dst.Corners = dst.Corners.Select(p => MirrorPt(p, p1, ux, uy)!).ToList();
        if (dst.DefinitionPoints is not null)
        {
            dst.DefinitionPoints = dst.DefinitionPoints.Select(p => MirrorPt(p, p1, ux, uy)!).ToList();
        }
        if (dst.DimensionRotationDeg.HasValue)
        {
            double axisDeg = Math.Atan2(uy, ux) * (180.0 / Math.PI);
            dst.DimensionRotationDeg = 180.0 - 2.0 * axisDeg + dst.DimensionRotationDeg.Value;
        }
        if (dst.Normal is { Length: >= 3 })
        {
            // AutoCAD Matrix3d.Mirroring(Line3d) rotates 180 deg around the XY axis (ux, uy, 0):
            // n' = 2 * (n . u) * u - n (negating Z normal [0,0,1] -> [0,0,-1]).
            double dotN = dst.Normal[0] * ux + dst.Normal[1] * uy;
            dst.Normal = [2.0 * dotN * ux - dst.Normal[0], 2.0 * dotN * uy - dst.Normal[1], -dst.Normal[2]];
        }
        if (dst.StartAngleRad.HasValue && dst.EndAngleRad.HasValue)
        {
            double axisAngle = Math.Atan2(uy, ux);
            double newStart = 2.0 * axisAngle - dst.EndAngleRad.Value;
            double newEnd = 2.0 * axisAngle - dst.StartAngleRad.Value;
            dst.StartAngleRad = newStart;
            dst.EndAngleRad = newEnd;
        }
        if (dst.Vertices is not null)
        {
            foreach (var v in dst.Vertices)
            {
                double[]? mp = MirrorPt([v.X, v.Y, 0.0], p1, ux, uy);
                if (mp is not null)
                {
                    v.X = mp[0];
                    v.Y = mp[1];
                }
                v.Bulge = -v.Bulge;
            }
        }
        dst.BboxMin = null;
        dst.BboxMax = null;
        return dst;
    }

    private static double[]? Shift(double[]? pt, double[] d) =>
        pt is null ? null : [pt[0] + d[0], pt[1] + d[1], (pt.Length > 2 ? pt[2] : 0.0) + d[2]];

    private static double[]? Rot(double[]? pt, double[] bp, double rad)
    {
        if (pt is null) return null;
        double c = Math.Cos(rad), s = Math.Sin(rad);
        double dx = pt[0] - bp[0], dy = pt[1] - bp[1];
        return [bp[0] + dx * c - dy * s, bp[1] + dx * s + dy * c, pt.Length > 2 ? pt[2] : 0.0];
    }

    private static double[]? ScalePt(double[]? pt, double[] bp, double f)
    {
        if (pt is null) return null;
        double z = pt.Length > 2 ? pt[2] : 0.0;
        return [bp[0] + f * (pt[0] - bp[0]), bp[1] + f * (pt[1] - bp[1]), bp[2] + f * (z - bp[2])];
    }

    private static double[]? MirrorPt(double[]? pt, double[] p1, double ux, double uy)
    {
        if (pt is null) return null;
        double vx = pt[0] - p1[0], vy = pt[1] - p1[1];
        double dot = vx * ux + vy * uy;
        double px = p1[0] + dot * ux, py = p1[1] + dot * uy;
        return [2.0 * px - pt[0], 2.0 * py - pt[1], pt.Length > 2 ? pt[2] : 0.0];
    }

    private static bool TryComputeExpectedOffset(
        EntityPostconditionSnapshot src,
        double offsetDistance,
        string createdHandle,
        string? targetLayer,
        int? colorIndex,
        out EntityPostconditionSnapshot? expected)
    {
        expected = null;
        string etype = src.EntityType.ToUpperInvariant();
        string resolvedLayer = !string.IsNullOrWhiteSpace(targetLayer) ? targetLayer! : src.Layer;
        short? resolvedColor = colorIndex.HasValue ? (short)colorIndex.Value : src.ColorIndex;

        switch (etype)
        {
            case "LINE":
            {
                if (src.Start is not { Length: >= 2 } || src.End is not { Length: >= 2 }) return false;
                double dx = src.End[0] - src.Start[0];
                double dy = src.End[1] - src.Start[1];
                double len = Math.Sqrt(dx * dx + dy * dy);
                if (!double.IsFinite(len) || len <= 1e-9) return false;
                // Empirically verified on AutoCAD 2027 Line.GetOffsetCurves(d): +d shifts along N_z x T = (-dy, dx) / len.
                double nx = -dy / len;
                double ny = dx / len;
                double[] delta = [nx * offsetDistance, ny * offsetDistance, 0.0];
                expected = new EntityPostconditionSnapshot
                {
                    Handle = createdHandle,
                    EntityType = "LINE",
                    Layer = resolvedLayer,
                    ColorIndex = resolvedColor,
                    Linetype = src.Linetype,
                    LineweightHundredthsMm = src.LineweightHundredthsMm,
                    Visible = src.Visible ?? true,
                    Normal = src.Normal?.ToArray() ?? [0.0, 0.0, 1.0],
                    Start = Shift(Pad3(src.Start), delta),
                    End = Shift(Pad3(src.End), delta),
                };
                return true;
            }
            case "CIRCLE":
            {
                if (src.Center is not { Length: >= 2 } || !src.Radius.HasValue) return false;
                double newR = src.Radius.Value + offsetDistance;
                if (!double.IsFinite(newR) || newR <= 1e-9) return false;
                expected = new EntityPostconditionSnapshot
                {
                    Handle = createdHandle,
                    EntityType = "CIRCLE",
                    Layer = resolvedLayer,
                    ColorIndex = resolvedColor,
                    Linetype = src.Linetype,
                    LineweightHundredthsMm = src.LineweightHundredthsMm,
                    Visible = src.Visible ?? true,
                    Normal = src.Normal?.ToArray() ?? [0.0, 0.0, 1.0],
                    Center = Pad3(src.Center),
                    Radius = newR,
                };
                return true;
            }
            case "ARC":
            {
                if (src.Center is not { Length: >= 2 }
                    || !src.Radius.HasValue
                    || !src.StartAngleRad.HasValue
                    || !src.EndAngleRad.HasValue)
                {
                    return false;
                }
                double newR = src.Radius.Value + offsetDistance;
                if (!double.IsFinite(newR) || newR <= 1e-9) return false;
                expected = new EntityPostconditionSnapshot
                {
                    Handle = createdHandle,
                    EntityType = "ARC",
                    Layer = resolvedLayer,
                    ColorIndex = resolvedColor,
                    Linetype = src.Linetype,
                    LineweightHundredthsMm = src.LineweightHundredthsMm,
                    Visible = src.Visible ?? true,
                    Normal = src.Normal?.ToArray() ?? [0.0, 0.0, 1.0],
                    Center = Pad3(src.Center),
                    Radius = newR,
                    StartAngleRad = src.StartAngleRad,
                    EndAngleRad = src.EndAngleRad,
                };
                return true;
            }
            case "LWPOLYLINE":
            {
                if (src.Vertices is null || src.Vertices.Count < 2) return false;
                if (src.Vertices.Any(v => Math.Abs(v.Bulge) > 1e-9)) return false;
                bool isClosed = src.IsClosed ?? false;
                int nVerts = src.Vertices.Count;
                if (isClosed && nVerts < 3) return false;

                int segCount = isClosed ? nVerts : nVerts - 1;
                var segments = new List<(double Ax, double Ay, double Bx, double By, double Tx, double Ty)>(segCount);
                for (int i = 0; i < segCount; i++)
                {
                    var p0 = src.Vertices[i];
                    var p1 = src.Vertices[(i + 1) % nVerts];
                    double dx = p1.X - p0.X;
                    double dy = p1.Y - p0.Y;
                    double len = Math.Sqrt(dx * dx + dy * dy);
                    if (!double.IsFinite(len) || len <= 1e-9) return false;
                    double tx = dx / len;
                    double ty = dy / len;
                    // Empirically verified on AutoCAD 2027 Polyline.GetOffsetCurves(d): +d shifts along T x N_z = (ty, -tx).
                    double nx = ty;
                    double ny = -tx;
                    segments.Add((
                        p0.X + nx * offsetDistance,
                        p0.Y + ny * offsetDistance,
                        p1.X + nx * offsetDistance,
                        p1.Y + ny * offsetDistance,
                        tx,
                        ty));
                }

                var outVerts = new List<PolylineVertexSnapshot>(nVerts);
                for (int i = 0; i < nVerts; i++)
                {
                    if (!isClosed && i == 0)
                    {
                        outVerts.Add(new PolylineVertexSnapshot { X = segments[0].Ax, Y = segments[0].Ay, Bulge = 0.0 });
                        continue;
                    }
                    if (!isClosed && i == nVerts - 1)
                    {
                        var last = segments[^1];
                        outVerts.Add(new PolylineVertexSnapshot { X = last.Bx, Y = last.By, Bulge = 0.0 });
                        continue;
                    }
                    var prev = segments[(i - 1 + segCount) % segCount];
                    var curr = segments[i % segCount];
                    double det = prev.Tx * curr.Ty - prev.Ty * curr.Tx;
                    if (Math.Abs(det) <= 1e-9)
                    {
                        double dotSame = prev.Tx * curr.Tx + prev.Ty * curr.Ty;
                        if (dotSame <= 0.0) return false;
                        outVerts.Add(new PolylineVertexSnapshot { X = curr.Ax, Y = curr.Ay, Bulge = 0.0 });
                    }
                    else
                    {
                        double rx = curr.Ax - prev.Bx;
                        double ry = curr.Ay - prev.By;
                        double t = (rx * curr.Ty - ry * curr.Tx) / det;
                        double ix = prev.Bx + t * prev.Tx;
                        double iy = prev.By + t * prev.Ty;
                        if (!double.IsFinite(ix) || !double.IsFinite(iy)) return false;
                        outVerts.Add(new PolylineVertexSnapshot { X = ix, Y = iy, Bulge = 0.0 });
                    }
                }

                for (int i = 0; i < segCount; i++)
                {
                    var nv0 = outVerts[i];
                    var nv1 = outVerts[(i + 1) % nVerts];
                    double ndx = nv1.X - nv0.X;
                    double ndy = nv1.Y - nv0.Y;
                    double nlen = Math.Sqrt(ndx * ndx + ndy * ndy);
                    if (!double.IsFinite(nlen) || nlen <= 1e-9) return false;
                    double dotDir = (ndx / nlen) * segments[i].Tx + (ndy / nlen) * segments[i].Ty;
                    if (dotDir <= 0.9) return false;
                }

                expected = new EntityPostconditionSnapshot
                {
                    Handle = createdHandle,
                    EntityType = "LWPOLYLINE",
                    Layer = resolvedLayer,
                    ColorIndex = resolvedColor,
                    Linetype = src.Linetype,
                    LineweightHundredthsMm = src.LineweightHundredthsMm,
                    Visible = src.Visible ?? true,
                    Normal = src.Normal?.ToArray() ?? [0.0, 0.0, 1.0],
                    Elevation = src.Elevation ?? 0.0,
                    IsClosed = isClosed,
                    Vertices = outVerts,
                };
                return true;
            }
            default:
                return false;
        }
    }
}
