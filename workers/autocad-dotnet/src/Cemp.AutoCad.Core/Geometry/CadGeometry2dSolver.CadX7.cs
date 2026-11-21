using System.Globalization;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Geometry;

public static partial class CadGeometry2dSolver
{
    public sealed record Civil2dAxisSpec(string Label, double OffsetM);

    public sealed record Civil2dGridSummary(
        Dictionary<string, Pt2> IntersectionsM,
        double XTotalSpanM,
        double YTotalSpanM,
        List<double> XBaysM,
        List<double> YBaysM);

    public sealed record Civil2dRebarItemInput(
        string BarMark,
        int DiameterMm,
        int Count,
        double SingleLengthM);

    public sealed record Civil2dRebarScheduleSummary(
        Dictionary<int, double> TotalLengthByDiameterM,
        Dictionary<int, double> TotalMassByDiameterKg,
        double GrandTotalSteelMassKg);

    private static readonly HashSet<int> AllowedRebarDiametersMm =
    [
        8, 10, 12, 14, 16, 18, 20, 22, 25, 28, 32, 40
    ];

    public static Civil2dGridSummary ComputeStructuralGrid(
        Pt2 originM,
        double rotationDeg,
        IReadOnlyList<Civil2dAxisSpec> xAxes,
        IReadOnlyList<Civil2dAxisSpec> yAxes)
    {
        if (xAxes.Count == 0 || yAxes.Count == 0)
            throw new ProtocolValidationException("ERR_INVALID_GRID", "Both x_axes and y_axes must be non-empty.");

        var sortedX = xAxes.OrderBy(a => a.OffsetM).ToList();
        var sortedY = yAxes.OrderBy(a => a.OffsetM).ToList();

        var xBays = new List<double>();
        for (int i = 1; i < sortedX.Count; i++)
        {
            double bay = sortedX[i].OffsetM - sortedX[i - 1].OffsetM;
            if (bay < 0.10 - 1e-9)
                throw new ProtocolValidationException("ERR_INVALID_GRID", "Consecutive X axes must be separated by >= 0.10 m.");
            xBays.Add(bay);
        }

        var yBays = new List<double>();
        for (int j = 1; j < sortedY.Count; j++)
        {
            double bay = sortedY[j].OffsetM - sortedY[j - 1].OffsetM;
            if (bay < 0.10 - 1e-9)
                throw new ProtocolValidationException("ERR_INVALID_GRID", "Consecutive Y axes must be separated by >= 0.10 m.");
            yBays.Add(bay);
        }

        double rad = rotationDeg * (Math.PI / 180.0);
        double cosA = Math.Cos(rad);
        double sinA = Math.Sin(rad);
        var intersections = new Dictionary<string, Pt2>(StringComparer.Ordinal);
        foreach (var xa in sortedX)
        {
            foreach (var ya in sortedY)
            {
                double wx = originM.X + xa.OffsetM * cosA - ya.OffsetM * sinA;
                double wy = originM.Y + xa.OffsetM * sinA + ya.OffsetM * cosA;
                intersections[$"{xa.Label}-{ya.Label}"] = new Pt2(wx, wy);
            }
        }

        double xSpan = sortedX[^1].OffsetM - sortedX[0].OffsetM;
        double ySpan = sortedY[^1].OffsetM - sortedY[0].OffsetM;
        return new Civil2dGridSummary(intersections, xSpan, ySpan, xBays, yBays);
    }

    public static (Pt2 TrimmedStart, Pt2 TrimmedEnd) TrimBeamAtCircularSupports(
        Pt2 startM,
        Pt2 endM,
        IEnumerable<(Pt2 Center, double Radius)> circularColumns)
    {
        double dx = endM.X - startM.X;
        double dy = endM.Y - startM.Y;
        double len = Math.Sqrt(dx * dx + dy * dy);
        if (len <= 1e-9)
            throw new ProtocolValidationException("ERR_INVALID_BEAM", "Beam must have non-zero length.");
        double ux = dx / len;
        double uy = dy / len;

        double tStart = 0.0;
        double tEnd = len;
        foreach (var (center, radius) in circularColumns)
        {
            double ox = startM.X - center.X;
            double oy = startM.Y - center.Y;
            double b = ox * ux + oy * uy;
            double c = ox * ox + oy * oy - radius * radius;
            double disc = b * b - c;
            if (disc < 0.0) continue;
            double root = Math.Sqrt(disc);
            double t0 = -b - root;
            double t1 = -b + root;
            if (t0 <= 1e-3 && t1 > tStart && t1 < len - 1e-4) tStart = t1;
            if (t1 >= len - 1e-3 && t0 < tEnd && t0 > 1e-4) tEnd = t0;
        }
        return (
            new Pt2(startM.X + tStart * ux, startM.Y + tStart * uy),
            new Pt2(startM.X + tEnd * ux, startM.Y + tEnd * uy)
        );
    }

    public static (double FootingAreaM2, double BlindingAreaM2) ComputeIsolatedFootingAreas(
        double footingLxM,
        double footingLyM,
        double pedestalBxM,
        double pedestalHyM,
        double blindingOffsetM)
    {
        if (footingLxM <= 0 || footingLyM <= 0 || pedestalBxM <= 0 || pedestalHyM <= 0 || blindingOffsetM < 0)
            throw new ProtocolValidationException("ERR_INVALID_FOOTING", "Footing/pedestal dimensions must be positive and blinding >= 0.");
        if (pedestalBxM > footingLxM + 1e-9 || pedestalHyM > footingLyM + 1e-9)
            throw new ProtocolValidationException("ERR_INVALID_FOOTING", "Pedestal dimensions cannot exceed footing dimensions.");

        double footingArea = footingLxM * footingLyM;
        double blindingArea = blindingOffsetM > 0.0
            ? (footingLxM + 2.0 * blindingOffsetM) * (footingLyM + 2.0 * blindingOffsetM)
            : 0.0;
        return (footingArea, blindingArea);
    }

    public static string FormatElevationString(double elevationValueM)
    {
        if (!double.IsFinite(elevationValueM))
            throw new ProtocolValidationException("ERR_INVALID_ELEVATION", "Elevation must be finite.");
        if (Math.Abs(elevationValueM) < 0.005) return "±0.00";
        return elevationValueM > 0.0
            ? $"+{elevationValueM.ToString("F2", CultureInfo.InvariantCulture)}"
            : elevationValueM.ToString("F2", CultureInfo.InvariantCulture);
    }

    public static Civil2dRebarScheduleSummary ComputeRebarSchedule(
        IEnumerable<Civil2dRebarItemInput> items,
        double steelDensityKgM3 = 7850.0)
    {
        var lenByDia = new Dictionary<int, double>();
        var massByDia = new Dictionary<int, double>();
        double totalMass = 0.0;

        foreach (var item in items)
        {
            if (!AllowedRebarDiametersMm.Contains(item.DiameterMm))
                throw new ProtocolValidationException("ERR_UNSUPPORTED_REBAR_DIAMETER", $"Unsupported rebar diameter Ø{item.DiameterMm}.");
            if (item.Count <= 0 || !double.IsFinite(item.SingleLengthM) || item.SingleLengthM <= 0.0)
                throw new ProtocolValidationException("ERR_INVALID_REBAR_ITEM", $"Invalid count or cutting length for bar '{item.BarMark}'.");

            double dM = item.DiameterMm / 1000.0;
            double unitMass = Math.PI * dM * dM * 0.25 * steelDensityKgM3;
            double len = item.Count * item.SingleLengthM;
            double mass = len * unitMass;

            lenByDia[item.DiameterMm] = lenByDia.GetValueOrDefault(item.DiameterMm) + len;
            massByDia[item.DiameterMm] = massByDia.GetValueOrDefault(item.DiameterMm) + mass;
            totalMass += mass;
        }
        return new Civil2dRebarScheduleSummary(lenByDia, massByDia, totalMass);
    }

    public static (double WidthM, double HeightM, double[] UsableBboxM, double[] TitleblockBboxM)
        ComputeIsoSheetLayout(
            double originX,
            double originY,
            string sheetSize,
            double drawingScale)
    {
        if (drawingScale <= 0.0)
            throw new ProtocolValidationException("ERR_INVALID_SHEET_SCALE", "drawing_scale must be > 0.");
        var (wMm, hMm) = sheetSize.Trim().ToUpperInvariant() switch
        {
            "ISO_A0" => (1189.0, 841.0),
            "ISO_A1" => (841.0, 594.0),
            "ISO_A2" => (594.0, 420.0),
            "ISO_A3" => (420.0, 297.0),
            "ISO_A4" => (297.0, 210.0),
            _ => throw new ProtocolValidationException("ERR_UNSUPPORTED_SHEET_SIZE", $"Unsupported sheet size '{sheetSize}'.")
        };

        double factor = 0.001 * drawingScale;
        double wM = wMm * factor;
        double hM = hMm * factor;
        double ix0 = originX + 20.0 * factor;
        double iy0 = originY + 10.0 * factor;
        double ix1 = originX + wM - 10.0 * factor;
        double iy1 = originY + hM - 10.0 * factor;
        double tbW = Math.Min(185.0 * factor, 0.45 * (ix1 - ix0));
        double tbH = Math.Min(55.0 * factor, 0.25 * (iy1 - iy0));
        double tbX0 = ix1 - tbW;
        double notesGap = 5.0 * factor;

        return (
            wM,
            hM,
            [ix0, iy0, tbX0 - notesGap, iy1],
            [tbX0, iy0, ix1, iy0 + tbH]
        );
    }
}
