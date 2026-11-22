using System.Globalization;
using System.Security.Cryptography;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

/// <summary>
/// Read-only OAPI + DatabaseTables model extractor for CSI SAP2000.
/// Must execute exclusively on the persistent STA COM thread.
/// </summary>
internal static class Sap2000ModelInspector
{
    public static string? TryComputeFileSha256(string? path)
    {
        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path))
        {
            return null;
        }
        using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
        var hash = SHA256.HashData(stream);
        return Convert.ToHexString(hash).ToLowerInvariant();
    }

    public static Sap2000ExtractedSnapshot Extract(
        Sap2000ApiBinding binding,
        object sapModel,
        int dbUnits,
        int presentUnits,
        string coordSys)
    {
        object? pointObj = null;
        object? frameObj = null;
        object? areaObj = null;
        object? propMat = null;
        object? propFrame = null;
        object? propArea = null;
        object? loadPatterns = null;
        object? loadCases = null;
        object? respCombo = null;
        object? sourceMass = null;
        object? dbTables = null;

        var notices = new List<Sap2000RawUnsupportedNoticeDto>();

        try
        {
            pointObj = binding.SapModelInterface.GetProperty("PointObj")?.GetValue(sapModel);
            frameObj = binding.SapModelInterface.GetProperty("FrameObj")?.GetValue(sapModel);
            areaObj = binding.SapModelInterface.GetProperty("AreaObj")?.GetValue(sapModel);
            propMat = binding.SapModelInterface.GetProperty("PropMaterial")?.GetValue(sapModel);
            propFrame = binding.SapModelInterface.GetProperty("PropFrame")?.GetValue(sapModel);
            propArea = binding.SapModelInterface.GetProperty("PropArea")?.GetValue(sapModel);
            loadPatterns = binding.SapModelInterface.GetProperty("LoadPatterns")?.GetValue(sapModel);
            loadCases = binding.SapModelInterface.GetProperty("LoadCases")?.GetValue(sapModel);
            respCombo = binding.SapModelInterface.GetProperty("RespCombo")?.GetValue(sapModel);
            sourceMass = binding.SapModelInterface.GetProperty("SourceMass")?.GetValue(sapModel);
            dbTables = binding.SapModelInterface.GetProperty("DatabaseTables")?.GetValue(sapModel);

            var joints = ExtractJoints(binding, pointObj);
            var frames = ExtractFrames(binding, frameObj);
            var areas = ExtractAreas(binding, areaObj);
            var materials = ExtractMaterials(binding, propMat, notices);
            var frameSectionMaterialMap = TryReadFrameSectionMaterialTable(binding, dbTables);
            var frameSections = ExtractFrameSections(binding, propFrame, frameSectionMaterialMap);
            var areaSections = ExtractAreaSections(binding, propArea);
            var patterns = ExtractLoadPatterns(binding, loadPatterns);
            var cases = ExtractLoadCases(binding, loadCases);
            var combos = ExtractLoadCombos(binding, respCombo);
            var massSources = ExtractMassSources(binding, sourceMass);
            var crossCheck = CrossCheckJointCoordinatesTable(binding, dbTables, joints.Count);

            return new Sap2000ExtractedSnapshot
            {
                DatabaseEUnitsCode = dbUnits,
                PresentEUnitsCode = presentUnits,
                CoordSystem = coordSys,
                Joints = joints,
                Frames = frames,
                Areas = areas,
                Materials = materials,
                FrameSections = frameSections,
                AreaSections = areaSections,
                LoadPatterns = patterns,
                LoadCases = cases,
                LoadCombos = combos,
                MassSources = massSources,
                DatabaseTablesCrossCheck = crossCheck,
                UnsupportedNotices = notices,
            };
        }
        finally
        {
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(dbTables);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(sourceMass);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(respCombo);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(loadCases);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(loadPatterns);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(propArea);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(propFrame);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(propMat);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(areaObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(frameObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(pointObj);
        }
    }

    private static string[] GetNames(Type iface, object? target, params object?[] extraArgs)
    {
        if (target is null)
        {
            return [];
        }

        var args = new object?[2 + extraArgs.Length];
        args[0] = 0;
        args[1] = Array.Empty<string>();
        for (var i = 0; i < extraArgs.Length; i++)
        {
            args[2 + i] = extraArgs[i];
        }

        var ret = Sap2000AssemblyLoader.InvokeMethod(iface, target, "GetNameList", args);
        if (ret is not int rc || rc != 0)
        {
            return [];
        }
        var count = args[0] is int n ? n : 0;
        if (count <= 0 || args[1] is not string[] names)
        {
            return [];
        }
        return names.Take(count).ToArray();
    }

    private static List<Sap2000JointDto> ExtractJoints(Sap2000ApiBinding binding, object? pointObj)
    {
        var list = new List<Sap2000JointDto>();
        foreach (var name in GetNames(binding.PointObjInterface, pointObj))
        {
            var coordArgs = new object?[] { name, 0.0, 0.0, 0.0, "GLOBAL" };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.PointObjInterface, pointObj!, "GetCoordCartesian", coordArgs);
            var x = Finite(Convert.ToDouble(coordArgs[1], CultureInfo.InvariantCulture), $"PointObj[{name}].X");
            var y = Finite(Convert.ToDouble(coordArgs[2], CultureInfo.InvariantCulture), $"PointObj[{name}].Y");
            var z = Finite(Convert.ToDouble(coordArgs[3], CultureInfo.InvariantCulture), $"PointObj[{name}].Z");

            var restraint = new bool[6];
            var restArgs = new object?[] { name, restraint };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.PointObjInterface, pointObj!, "GetRestraint", restArgs) is int restRc && restRc == 0 && restArgs[1] is bool[] rArr && rArr.Length == 6)
            {
                restraint = rArr;
            }

            var spring = new double[6];
            var sprArgs = new object?[] { name, spring };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.PointObjInterface, pointObj!, "GetSpring", sprArgs) is int sprRc && sprRc == 0 && sprArgs[1] is double[] sArr && sArr.Length == 6)
            {
                spring = sArr.Select((v, idx) => Finite(v, $"PointObj[{name}].Spring[{idx}]")).ToArray();
            }

            var mass = new double[6];
            var massArgs = new object?[] { name, mass };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.PointObjInterface, pointObj!, "GetMass", massArgs) is int massRc && massRc == 0 && massArgs[1] is double[] mArr && mArr.Length == 6)
            {
                mass = mArr.Select((v, idx) => Finite(v, $"PointObj[{name}].Mass[{idx}]")).ToArray();
            }

            var localAxes = new double[3];
            var advanced = false;
            var laArgs = new object?[] { name, 0.0, 0.0, 0.0, false };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.PointObjInterface, pointObj!, "GetLocalAxes", laArgs) is int laRc && laRc == 0)
            {
                localAxes[0] = Finite(Convert.ToDouble(laArgs[1], CultureInfo.InvariantCulture), $"PointObj[{name}].A");
                localAxes[1] = Finite(Convert.ToDouble(laArgs[2], CultureInfo.InvariantCulture), $"PointObj[{name}].B");
                localAxes[2] = Finite(Convert.ToDouble(laArgs[3], CultureInfo.InvariantCulture), $"PointObj[{name}].C");
                advanced = laArgs[4] is bool adv && adv;
            }

            list.Add(new Sap2000JointDto
            {
                Name = name,
                X = x,
                Y = y,
                Z = z,
                Restraint = restraint,
                Spring = spring,
                Mass = mass,
                LocalAxesDeg = localAxes,
                LocalAxesAdvanced = advanced,
            });
        }
        return list;
    }

    private static List<Sap2000FrameDto> ExtractFrames(Sap2000ApiBinding binding, object? frameObj)
    {
        var list = new List<Sap2000FrameDto>();
        foreach (var name in GetNames(binding.FrameObjInterface, frameObj))
        {
            var ptsArgs = new object?[] { name, "", "" };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.FrameObjInterface, frameObj!, "GetPoints", ptsArgs);
            var p1 = ptsArgs[1] as string ?? "";
            var p2 = ptsArgs[2] as string ?? "";

            var secArgs = new object?[] { name, "", "" };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.FrameObjInterface, frameObj!, "GetSection", secArgs);
            var secName = secArgs[1] as string ?? "";
            var sAuto = secArgs[2] as string;

            string? frameType = null;
            var typeArgs = new object?[] { name, "" };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.FrameObjInterface, frameObj!, "GetTypeOAPI", typeArgs) is int typeRc && typeRc == 0)
            {
                frameType = typeArgs[1] as string;
            }

            var relI = new bool[6];
            var relJ = new bool[6];
            var startK = new double[6];
            var endK = new double[6];
            var relArgs = new object?[] { name, relI, relJ, startK, endK };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.FrameObjInterface, frameObj!, "GetReleases", relArgs) is int relRc && relRc == 0)
            {
                if (relArgs[1] is bool[] ri && ri.Length == 6) relI = ri;
                if (relArgs[2] is bool[] rj && rj.Length == 6) relJ = rj;
                if (relArgs[3] is double[] sk && sk.Length == 6) startK = sk.Select((v, idx) => Finite(v, $"FrameObj[{name}].StartValue[{idx}]")).ToArray();
                if (relArgs[4] is double[] ek && ek.Length == 6) endK = ek.Select((v, idx) => Finite(v, $"FrameObj[{name}].EndValue[{idx}]")).ToArray();
            }

            var ang = 0.0;
            var advanced = false;
            var laArgs = new object?[] { name, 0.0, false };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.FrameObjInterface, frameObj!, "GetLocalAxes", laArgs) is int laRc && laRc == 0)
            {
                ang = Finite(Convert.ToDouble(laArgs[1], CultureInfo.InvariantCulture), $"FrameObj[{name}].Ang");
                advanced = laArgs[2] is bool adv && adv;
            }

            list.Add(new Sap2000FrameDto
            {
                Name = name,
                Point1 = p1,
                Point2 = p2,
                SectionName = secName,
                AutoSelectList = string.IsNullOrWhiteSpace(sAuto) ? null : sAuto,
                FrameType = frameType,
                ReleaseI = relI,
                ReleaseJ = relJ,
                ReleaseStartStiffness = startK,
                ReleaseEndStiffness = endK,
                LocalAxisAngleDeg = ang,
                LocalAxesAdvanced = advanced,
            });
        }
        return list;
    }

    private static List<Sap2000AreaDto> ExtractAreas(Sap2000ApiBinding binding, object? areaObj)
    {
        var list = new List<Sap2000AreaDto>();
        foreach (var name in GetNames(binding.AreaObjInterface, areaObj))
        {
            var ptsArgs = new object?[] { name, 0, Array.Empty<string>() };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.AreaObjInterface, areaObj!, "GetPoints", ptsArgs);
            var nPts = ptsArgs[1] is int n ? n : 0;
            var ptArr = ptsArgs[2] as string[] ?? [];
            var pointNames = ptArr.Take(nPts).ToList();

            var propArgs = new object?[] { name, "" };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.AreaObjInterface, areaObj!, "GetProperty", propArgs);
            var propName = propArgs[1] as string ?? "";

            var ang = 0.0;
            var advanced = false;
            var laArgs = new object?[] { name, 0.0, false };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.AreaObjInterface, areaObj!, "GetLocalAxes", laArgs) is int laRc && laRc == 0)
            {
                ang = Finite(Convert.ToDouble(laArgs[1], CultureInfo.InvariantCulture), $"AreaObj[{name}].Ang");
                advanced = laArgs[2] is bool adv && adv;
            }

            list.Add(new Sap2000AreaDto
            {
                Name = name,
                PointNames = pointNames,
                PropertyName = propName,
                LocalAxisAngleDeg = ang,
                LocalAxesAdvanced = advanced,
            });
        }
        return list;
    }

    private static List<Sap2000MaterialDto> ExtractMaterials(
        Sap2000ApiBinding binding,
        object? propMat,
        List<Sap2000RawUnsupportedNoticeDto> notices)
    {
        var list = new List<Sap2000MaterialDto>();
        var allMatType = Enum.ToObject(binding.MatTypeEnum, 0);
        foreach (var name in GetNames(binding.PropMaterialInterface, propMat, allMatType))
        {
            var typeArgs = new object?[] { name, Enum.ToObject(binding.MatTypeEnum, 1), 0 };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.PropMaterialInterface, propMat!, "GetTypeOAPI", typeArgs);
            var matTypeName = typeArgs[1]?.ToString() ?? "Steel";
            var symType = Convert.ToInt32(typeArgs[2], CultureInfo.InvariantCulture);

            var wmArgs = new object?[] { name, 0.0, 0.0, 0.0 };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.PropMaterialInterface, propMat!, "GetWeightAndMass", wmArgs);
            var w = Finite(Convert.ToDouble(wmArgs[1], CultureInfo.InvariantCulture), $"PropMaterial[{name}].W");
            var m = Finite(Convert.ToDouble(wmArgs[2], CultureInfo.InvariantCulture), $"PropMaterial[{name}].M");

            double? e = null, nu = null, alpha = null, g = null;
            double[]? eOrtho = null, nuOrtho = null, alphaOrtho = null, gOrtho = null;

            if (symType == 0)
            {
                var isoArgs = new object?[] { name, 0.0, 0.0, 0.0, 0.0, 0.0 };
                Sap2000AssemblyLoader.InvokeIntReturn(binding.PropMaterialInterface, propMat!, "GetMPIsotropic", isoArgs);
                e = Finite(Convert.ToDouble(isoArgs[1], CultureInfo.InvariantCulture), $"PropMaterial[{name}].E");
                nu = Finite(Convert.ToDouble(isoArgs[2], CultureInfo.InvariantCulture), $"PropMaterial[{name}].U");
                alpha = Finite(Convert.ToDouble(isoArgs[3], CultureInfo.InvariantCulture), $"PropMaterial[{name}].A");
                g = Finite(Convert.ToDouble(isoArgs[4], CultureInfo.InvariantCulture), $"PropMaterial[{name}].G");
            }
            else if (symType == 1)
            {
                var orthoArgs = new object?[] { name, new double[3], new double[3], new double[3], new double[3], 0.0 };
                Sap2000AssemblyLoader.InvokeIntReturn(binding.PropMaterialInterface, propMat!, "GetMPOrthotropic", orthoArgs);
                eOrtho = ((double[])orthoArgs[1]!).Select((v, idx) => Finite(v, $"PropMaterial[{name}].E[{idx}]")).ToArray();
                nuOrtho = ((double[])orthoArgs[2]!).Select((v, idx) => Finite(v, $"PropMaterial[{name}].U[{idx}]")).ToArray();
                alphaOrtho = ((double[])orthoArgs[3]!).Select((v, idx) => Finite(v, $"PropMaterial[{name}].A[{idx}]")).ToArray();
                gOrtho = ((double[])orthoArgs[4]!).Select((v, idx) => Finite(v, $"PropMaterial[{name}].G[{idx}]")).ToArray();
            }
            else
            {
                notices.Add(new Sap2000RawUnsupportedNoticeDto
                {
                    Kind = "other",
                    EntityId = name,
                    Name = name,
                    Reason = $"Material '{name}' uses SAP2000 symmetry type '{symType}' (only Isotropic=0 and Orthotropic=1 are mapped).",
                });
            }

            list.Add(new Sap2000MaterialDto
            {
                Name = name,
                MatType = matTypeName,
                SymType = symType,
                UnitWeight = w,
                MassDensity = m,
                E = e,
                Nu = nu,
                Alpha = alpha,
                G = g,
                EOrtho = eOrtho,
                NuOrtho = nuOrtho,
                AlphaOrtho = alphaOrtho,
                GOrtho = gOrtho,
            });
        }
        return list;
    }

    private static Dictionary<string, string> TryReadFrameSectionMaterialTable(
        Sap2000ApiBinding binding,
        object? dbTables)
    {
        var map = new Dictionary<string, string>(StringComparer.Ordinal);
        if (dbTables is null)
        {
            return map;
        }

        try
        {
            var args = new object?[]
            {
                "Frame Section Properties 01 - General",
                Array.Empty<string>(),
                "All",
                0,
                Array.Empty<string>(),
                0,
                Array.Empty<string>(),
            };
            var ret = Sap2000AssemblyLoader.InvokeMethod(binding.DatabaseTablesInterface, dbTables, "GetTableForDisplayArray", args);
            if (ret is not int rc || rc != 0)
            {
                return map;
            }

            var fields = args[4] as string[] ?? [];
            var numRecords = args[5] is int nr ? nr : 0;
            var tableData = args[6] as string[] ?? [];
            if (fields.Length == 0 || numRecords <= 0 || tableData.Length < numRecords * fields.Length)
            {
                return map;
            }

            var nameIdx = Array.FindIndex(fields, f => string.Equals(f, "SectionName", StringComparison.OrdinalIgnoreCase));
            var matIdx = Array.FindIndex(fields, f => string.Equals(f, "Material", StringComparison.OrdinalIgnoreCase));
            if (nameIdx < 0 || matIdx < 0)
            {
                return map;
            }

            for (var r = 0; r < numRecords; r++)
            {
                var rowOffset = r * fields.Length;
                var secName = tableData[rowOffset + nameIdx];
                var matName = tableData[rowOffset + matIdx];
                if (!string.IsNullOrWhiteSpace(secName) && !string.IsNullOrWhiteSpace(matName))
                {
                    map[secName] = matName;
                }
            }
        }
        catch
        {
            // Best-effort table lookup; callers emit UnsupportedEntityNotice if material is unresolved.
        }
        return map;
    }

    private static List<Sap2000FrameSectionDto> ExtractFrameSections(
        Sap2000ApiBinding binding,
        object? propFrame,
        Dictionary<string, string> sectionMaterialMap)
    {
        var list = new List<Sap2000FrameSectionDto>();
        var allPropType = Enum.ToObject(binding.FramePropTypeEnum, 0);
        foreach (var name in GetNames(binding.PropFrameInterface, propFrame, allPropType))
        {
            var typeArgs = new object?[] { name, Enum.ToObject(binding.FramePropTypeEnum, 1) };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.PropFrameInterface, propFrame!, "GetTypeOAPI", typeArgs);
            var propTypeName = typeArgs[1]?.ToString() ?? "General";

            var spArgs = new object?[] { name, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0 };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.PropFrameInterface, propFrame!, "GetSectProps", spArgs);

            sectionMaterialMap.TryGetValue(name, out var matName);
            list.Add(new Sap2000FrameSectionDto
            {
                Name = name,
                PropType = propTypeName,
                MaterialName = matName,
                Area = Finite(Convert.ToDouble(spArgs[1], CultureInfo.InvariantCulture), $"PropFrame[{name}].Area"),
                As2 = Finite(Convert.ToDouble(spArgs[2], CultureInfo.InvariantCulture), $"PropFrame[{name}].As2"),
                As3 = Finite(Convert.ToDouble(spArgs[3], CultureInfo.InvariantCulture), $"PropFrame[{name}].As3"),
                Torsion = Finite(Convert.ToDouble(spArgs[4], CultureInfo.InvariantCulture), $"PropFrame[{name}].Torsion"),
                I22 = Finite(Convert.ToDouble(spArgs[5], CultureInfo.InvariantCulture), $"PropFrame[{name}].I22"),
                I33 = Finite(Convert.ToDouble(spArgs[6], CultureInfo.InvariantCulture), $"PropFrame[{name}].I33"),
            });
        }
        return list;
    }

    private static List<Sap2000AreaSectionDto> ExtractAreaSections(Sap2000ApiBinding binding, object? propArea)
    {
        var list = new List<Sap2000AreaSectionDto>();
        foreach (var name in GetNames(binding.PropAreaInterface, propArea, 0))
        {
            var typeArgs = new object?[] { name, 0 };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.PropAreaInterface, propArea!, "GetTypeOAPI", typeArgs);
            var propTypeCode = Convert.ToInt32(typeArgs[1], CultureInfo.InvariantCulture);

            var shellArgs = new object?[] { name, 0, false, "", 0.0, 0.0, 0.0, 0, "", "" };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.PropAreaInterface, propArea!, "GetShell_1", shellArgs) is int rc && rc == 0)
            {
                list.Add(new Sap2000AreaSectionDto
                {
                    Name = name,
                    PropTypeCode = propTypeCode,
                    ShellTypeCode = Convert.ToInt32(shellArgs[1], CultureInfo.InvariantCulture),
                    IncludeDrillingDof = shellArgs[2] is bool dr && dr,
                    MaterialName = shellArgs[3] as string ?? "",
                    MatAngleDeg = Finite(Convert.ToDouble(shellArgs[4], CultureInfo.InvariantCulture), $"PropArea[{name}].MatAng"),
                    Thickness = Finite(Convert.ToDouble(shellArgs[5], CultureInfo.InvariantCulture), $"PropArea[{name}].Thickness"),
                    BendingThickness = Finite(Convert.ToDouble(shellArgs[6], CultureInfo.InvariantCulture), $"PropArea[{name}].Bending"),
                });
            }
        }
        return list;
    }

    private static List<Sap2000LoadPatternDto> ExtractLoadPatterns(Sap2000ApiBinding binding, object? loadPatterns)
    {
        var list = new List<Sap2000LoadPatternDto>();
        foreach (var name in GetNames(binding.LoadPatternsInterface, loadPatterns))
        {
            var ltArgs = new object?[] { name, Enum.ToObject(binding.LoadPatternTypeEnum, 1) };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.LoadPatternsInterface, loadPatterns!, "GetLoadType", ltArgs);
            var patternType = ltArgs[1]?.ToString() ?? "Other";

            var swArgs = new object?[] { name, 0.0 };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.LoadPatternsInterface, loadPatterns!, "GetSelfWTMultiplier", swArgs);
            var swMult = Finite(Convert.ToDouble(swArgs[1], CultureInfo.InvariantCulture), $"LoadPatterns[{name}].SelfWTMultiplier");

            list.Add(new Sap2000LoadPatternDto
            {
                Name = name,
                PatternType = patternType,
                SelfWeightMultiplier = swMult,
            });
        }
        return list;
    }

    private static List<Sap2000LoadCaseDto> ExtractLoadCases(Sap2000ApiBinding binding, object? loadCases)
    {
        var list = new List<Sap2000LoadCaseDto>();
        var allCaseType = Enum.ToObject(binding.LoadCaseTypeEnum, 0);
        foreach (var name in GetNames(binding.LoadCasesInterface, loadCases, allCaseType))
        {
            var typeArgs = new object?[] { name, Enum.ToObject(binding.LoadCaseTypeEnum, 1), 0 };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.LoadCasesInterface, loadCases!, "GetTypeOAPI", typeArgs);
            list.Add(new Sap2000LoadCaseDto
            {
                Name = name,
                CaseType = typeArgs[1]?.ToString() ?? "LinearStatic",
                SubType = Convert.ToInt32(typeArgs[2], CultureInfo.InvariantCulture),
            });
        }
        return list;
    }

    private static List<Sap2000LoadComboDto> ExtractLoadCombos(Sap2000ApiBinding binding, object? respCombo)
    {
        var list = new List<Sap2000LoadComboDto>();
        foreach (var name in GetNames(binding.ComboInterface, respCombo))
        {
            var typeArgs = new object?[] { name, 0 };
            Sap2000AssemblyLoader.InvokeIntReturn(binding.ComboInterface, respCombo!, "GetTypeOAPI", typeArgs);
            var comboType = Convert.ToInt32(typeArgs[1], CultureInfo.InvariantCulture);

            var clArgs = new object?[]
            {
                name,
                0,
                Array.CreateInstance(binding.CNameTypeEnum, 0),
                Array.Empty<string>(),
                Array.Empty<int>(),
                Array.Empty<double>(),
            };
            var items = new List<Sap2000LoadComboItemDto>();
            if (Sap2000AssemblyLoader.InvokeMethod(binding.ComboInterface, respCombo!, "GetCaseList_1", clArgs) is int rc && rc == 0)
            {
                var n = clArgs[1] is int count ? count : 0;
                var cTypes = clArgs[2] as Array;
                var cNames = clArgs[3] as string[] ?? [];
                var sfs = clArgs[5] as double[] ?? [];
                for (var i = 0; i < n && i < cNames.Length && i < sfs.Length; i++)
                {
                    var ctName = cTypes?.GetValue(i)?.ToString() ?? "LoadCase";
                    items.Add(new Sap2000LoadComboItemDto
                    {
                        CNameType = ctName,
                        CName = cNames[i],
                        ScaleFactor = Finite(sfs[i], $"RespCombo[{name}].SF[{i}]"),
                    });
                }
            }

            list.Add(new Sap2000LoadComboDto
            {
                Name = name,
                ComboTypeCode = comboType,
                Items = items,
            });
        }
        return list;
    }

    private static List<Sap2000MassSourceDto> ExtractMassSources(Sap2000ApiBinding binding, object? sourceMass)
    {
        var list = new List<Sap2000MassSourceDto>();
        foreach (var name in GetNames(binding.MassSourceInterface, sourceMass))
        {
            var args = new object?[]
            {
                name,
                false,
                false,
                false,
                false,
                0,
                Array.Empty<string>(),
                Array.Empty<double>(),
            };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.MassSourceInterface, sourceMass!, "GetMassSource", args) is int rc && rc == 0)
            {
                var nLoads = args[5] is int n ? n : 0;
                var pats = args[6] as string[] ?? [];
                var sfs = args[7] as double[] ?? [];
                var loads = new List<Sap2000MassSourceLoadDto>();
                for (var i = 0; i < nLoads && i < pats.Length && i < sfs.Length; i++)
                {
                    loads.Add(new Sap2000MassSourceLoadDto
                    {
                        LoadPattern = pats[i],
                        ScaleFactor = Finite(sfs[i], $"MassSource[{name}].SF[{i}]"),
                    });
                }

                list.Add(new Sap2000MassSourceDto
                {
                    Name = name,
                    MassFromElements = args[1] is bool b1 && b1,
                    MassFromMasses = args[2] is bool b2 && b2,
                    MassFromLoads = args[3] is bool b3 && b3,
                    IsDefault = args[4] is bool b4 && b4,
                    Loads = loads,
                });
            }
        }
        return list;
    }

    private static Sap2000DatabaseTablesCrossCheckDto CrossCheckJointCoordinatesTable(
        Sap2000ApiBinding binding,
        object? dbTables,
        int oapiJointCount)
    {
        if (dbTables is null)
        {
            return new Sap2000DatabaseTablesCrossCheckDto
            {
                JointCoordinatesTableAvailable = false,
                JointCoordinatesRowCount = 0,
                MatchesOapiJointCount = false,
                Detail = "cDatabaseTables interface was unavailable.",
            };
        }

        try
        {
            var args = new object?[]
            {
                "Joint Coordinates",
                Array.Empty<string>(),
                "All",
                0,
                Array.Empty<string>(),
                0,
                Array.Empty<string>(),
            };
            var ret = Sap2000AssemblyLoader.InvokeMethod(binding.DatabaseTablesInterface, dbTables, "GetTableForDisplayArray", args);
            if (ret is not int rc || rc != 0)
            {
                return new Sap2000DatabaseTablesCrossCheckDto
                {
                    JointCoordinatesTableAvailable = false,
                    JointCoordinatesRowCount = 0,
                    MatchesOapiJointCount = false,
                    Detail = "DatabaseTables 'Joint Coordinates' query returned non-zero status.",
                };
            }

            var numRecords = args[5] is int nr ? nr : 0;
            var matches = numRecords == oapiJointCount;
            return new Sap2000DatabaseTablesCrossCheckDto
            {
                JointCoordinatesTableAvailable = true,
                JointCoordinatesRowCount = numRecords,
                MatchesOapiJointCount = matches,
                Detail = matches
                    ? $"DatabaseTables 'Joint Coordinates' row count ({numRecords}) matches PointObj count ({oapiJointCount})."
                    : $"Mismatch: DatabaseTables 'Joint Coordinates' has {numRecords} rows vs PointObj {oapiJointCount}.",
            };
        }
        catch (Exception ex)
        {
            return new Sap2000DatabaseTablesCrossCheckDto
            {
                JointCoordinatesTableAvailable = false,
                JointCoordinatesRowCount = 0,
                MatchesOapiJointCount = false,
                Detail = $"DatabaseTables cross-check failed: {ex.Message}",
            };
        }
    }

    private static double Finite(double value, string label)
    {
        if (!double.IsFinite(value))
        {
            throw new InvalidOperationException($"Non-finite SAP2000 numeric value in {label}: {value}.");
        }
        return value;
    }
}
