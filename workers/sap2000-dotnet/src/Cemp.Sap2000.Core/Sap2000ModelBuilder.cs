using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

/// <summary>
/// Deterministic OAPI model builder creating/populating an isolated SAP2000 .sdb model
/// strictly in SI N_m_C (eUnits = 10) from a typed <see cref="Sap2000ModelBuildSpecDto"/>.
/// Must execute exclusively on the persistent STA COM thread.
/// </summary>
public static class Sap2000ModelBuilder
{
    /// <summary>
    /// Fail-closed validation of materials, tolerances, and dynamic time-history definitions
    /// prior to touching any SAP2000 COM interface. Prevents silent steel or orthotropic fallbacks.
    /// </summary>
    public static void ValidateBuildSpec(Sap2000ModelBuildSpecDto spec)
    {
        if (spec.MergeTolM <= 0.0 || !double.IsFinite(spec.MergeTolM))
        {
            throw new Sap2000BlockedException(
                "SAP2000_INVALID_MERGE_TOL",
                $"MergeTolM must be finite positive, got {spec.MergeTolM}.");
        }

        var joints = spec.Joints.Select(joint => joint.Name).ToHashSet(StringComparer.Ordinal);
        var constrainedJoints = new HashSet<string>(StringComparer.Ordinal);
        foreach (var group in spec.RigidBodyJointGroups)
        {
            if (group.Count < 2 || group.Any(name => !joints.Contains(name) || !constrainedJoints.Add(name)))
                throw new Sap2000BlockedException("SAP2000_INVALID_BODY_GROUP", "Rigid body groups require at least two existing, disjoint joints.");
        }

        foreach (var mat in spec.Materials)
        {
            if (string.IsNullOrWhiteSpace(mat.Name))
            {
                throw new Sap2000BlockedException(
                    "SAP2000_INVALID_MATERIAL",
                    "Material name must be non-empty.");
            }
            if (mat.SymType == 1)
            {
                var validE = mat.EOrtho is { Length: 3 } eo && eo.All(v => double.IsFinite(v) && v > 0.0);
                var validG = mat.GOrtho is { Length: 3 } go && go.All(v => double.IsFinite(v) && v > 0.0);
                var validNu = mat.NuOrtho is { Length: 3 } nuo && nuo.All(double.IsFinite);
                if (!validE || !validG || !validNu)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_INCOMPLETE_ORTHOTROPIC_MATERIAL",
                        $"Orthotropic material '{mat.Name}' requires complete positive EOrtho[3], GOrtho[3], and finite NuOrtho[3]; silent fallback is prohibited.");
                }
            }
            else if (mat.SymType == 0)
            {
                if (mat.E is not double e || !double.IsFinite(e) || e <= 0.0
                    || mat.Nu is not double nu || !double.IsFinite(nu) || nu <= -1.0 || nu >= 0.5)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_INCOMPLETE_ISOTROPIC_MATERIAL",
                        $"Isotropic material '{mat.Name}' requires explicit valid E and Nu in (-1, 0.5); silent steel fallback is prohibited.");
                }
            }
            else
            {
                throw new Sap2000BlockedException(
                    "SAP2000_UNSUPPORTED_MATERIAL_SYMMETRY",
                    $"Material '{mat.Name}' has unsupported SymType={mat.SymType}.");
            }
        }

        foreach (var thf in spec.ThFunctions)
        {
            if (string.IsNullOrWhiteSpace(thf.Name) || thf.TimesS.Count < 2 || thf.TimesS.Count != thf.ValuesMps2.Count)
            {
                throw new Sap2000BlockedException(
                    "SAP2000_INVALID_TH_FUNCTION",
                    $"TH function '{thf.Name}' requires >= 2 matching finite time/value samples.");
            }
            for (var i = 0; i < thf.TimesS.Count; i++)
            {
                var t = thf.TimesS[i];
                var a = thf.ValuesMps2[i];
                if (!double.IsFinite(t) || !double.IsFinite(a))
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_INVALID_TH_FUNCTION",
                        $"TH function '{thf.Name}' contains non-finite sample at index {i}.");
                }
                if (i > 0 && t <= thf.TimesS[i - 1])
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_INVALID_TH_FUNCTION",
                        $"TH function '{thf.Name}' timestamps must be strictly increasing at index {i} ({t} <= {thf.TimesS[i - 1]}).");
                }
            }
        }

        foreach (var thc in spec.ThCases)
        {
            if (thc.NumSteps < 1
                || !double.IsFinite(thc.StepSizeS) || thc.StepSizeS <= 0.0
                || !double.IsFinite(thc.ScaleFactor) || thc.ScaleFactor <= 0.0
                || (thc.DirectionDof != "U1" && thc.DirectionDof != "U2" && thc.DirectionDof != "U3"))
            {
                throw new Sap2000BlockedException(
                    "SAP2000_INVALID_TH_CASE",
                    $"TH case '{thc.Name}' has invalid NumSteps ({thc.NumSteps}), StepSizeS ({thc.StepSizeS}), ScaleFactor ({thc.ScaleFactor}), or DirectionDof ('{thc.DirectionDof}').");
            }
        }
        foreach (var ms in spec.MassSources)
        {
            if (!ms.MassFromElements && ms.MassFromMasses)
            {
                throw new Sap2000BlockedException(
                    "SAP2000_UNSUPPORTED_DECOUPLED_MASS_SOURCE",
                    $"MassSource '{ms.Name}' sets MassFromElements=false with MassFromMasses=true; CSI SAP2000 couples both switches so setting MassFromElements=false disables added nodal masses.");
            }
        }
    }

    internal static Sap2000ModelApplyResponse BuildAndSave(
        Sap2000ApiBinding binding,
        object sapModel,
        object fileObj,
        Sap2000ModelApplyRequest request,
        string fullModelPath,
        string? programVersion,
        double? oapiVersion)
    {
        var spec = request.Spec;
        ValidateBuildSpec(spec);

        // Start a clean model in N_m_C (eUnits = 10)
        var unitsNmC = Enum.ToObject(binding.UnitsEnum, 10);
        Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "InitializeNewModel", unitsNmC);
        Sap2000AssemblyLoader.InvokeIntReturn(binding.FileInterface, fileObj, "NewBlank");

        // Enforce tight merge tolerance (default 0.1 mm = 1e-4 m) before adding joints
        Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "SetMergeTol", spec.MergeTolM);

        var asm = binding.SapModelInterface.Assembly;
        Type RequireInterface(string fullName) =>
            asm.GetType(fullName) ?? throw new InvalidOperationException($"Missing OAPI interface '{fullName}'.");
        static object ToEnumIfNeeded(Type? paramType, int value)
        {
            var t = paramType is not null && paramType.IsByRef ? paramType.GetElementType() : paramType;
            return t is not null && t.IsEnum ? Enum.ToObject(t, value) : value;
        }

        var propMat = binding.SapModelInterface.GetProperty("PropMaterial")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.PropMaterial returned null.");
        var propMatType = binding.PropMaterialInterface;

        foreach (var mat in spec.Materials)
        {
            var matTypeInt = mat.MatType.ToLowerInvariant() switch
            {
                "steel" => 1,
                "concrete" => 2,
                "aluminum" => 4,
                "coldformed" => 5,
                "rebar" => 6,
                "tendon" => 7,
                _ => 3, // NoDesign / Other
            };
            var matTypeEnum = propMatType.GetMethod("SetMaterial")?.GetParameters()[1].ParameterType;
            var matTypeArg = ToEnumIfNeeded(matTypeEnum, matTypeInt);
            Sap2000AssemblyLoader.InvokeIntReturn(propMatType, propMat, "SetMaterial", mat.Name, matTypeArg, -1, "", "");

            if (mat.SymType == 1)
            {
                var eo = mat.EOrtho!;
                var nuo = mat.NuOrtho!;
                var go = mat.GOrtho!;
                var ao = mat.AlphaOrtho is { Length: 3 } a ? a : [0.0, 0.0, 0.0];
                Sap2000AssemblyLoader.InvokeIntReturn(
                    propMatType,
                    propMat,
                    "SetMPOrthotropic",
                    mat.Name,
                    eo,
                    nuo,
                    ao,
                    go,
                    0.0);
            }
            else
            {
                var e = mat.E!.Value;
                var nu = mat.Nu!.Value;
                var alpha = mat.Alpha ?? 0.0;
                Sap2000AssemblyLoader.InvokeIntReturn(propMatType, propMat, "SetMPIsotropic", mat.Name, e, nu, alpha, 0.0);
            }

            Sap2000AssemblyLoader.InvokeIntReturn(
                propMatType,
                propMat,
                "SetWeightAndMass",
                mat.Name,
                1, // Weight per unit volume
                mat.UnitWeight,
                0.0);
        }

        var propFrame = binding.SapModelInterface.GetProperty("PropFrame")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.PropFrame returned null.");
        var propFrameType = binding.PropFrameInterface;
        foreach (var fs in spec.FrameSections)
        {
            var matName = string.IsNullOrWhiteSpace(fs.MaterialName)
                ? (spec.Materials.FirstOrDefault()?.Name ?? "S235")
                : fs.MaterialName;
            var t = Math.Max(0.01, Math.Sqrt(Math.Max(fs.Area, 1e-6)));
            Sap2000AssemblyLoader.InvokeIntReturn(
                propFrameType,
                propFrame,
                "SetGeneral",
                fs.Name,
                matName,
                t,
                t,
                fs.Area,
                fs.As2,
                fs.As3,
                fs.Torsion,
                fs.I22,
                fs.I33,
                1.0,
                1.0,
                1.0,
                1.0,
                Math.Sqrt(Math.Max(fs.I22, 1e-12) / Math.Max(fs.Area, 1e-8)),
                Math.Sqrt(Math.Max(fs.I33, 1e-12) / Math.Max(fs.Area, 1e-8)),
                -1,
                "",
                "");
        }

        var propArea = binding.SapModelInterface.GetProperty("PropArea")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.PropArea returned null.");
        var propAreaType = binding.PropAreaInterface;
        foreach (var asec in spec.AreaSections)
        {
            Sap2000AssemblyLoader.InvokeIntReturn(
                propAreaType,
                propArea,
                "SetShell_1",
                asec.Name,
                asec.ShellTypeCode,
                asec.IncludeDrillingDof,
                asec.MaterialName,
                asec.MatAngleDeg,
                asec.Thickness,
                asec.BendingThickness,
                -1,
                "",
                "");
        }

        var pointObj = binding.SapModelInterface.GetProperty("PointObj")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.PointObj returned null.");
        var pointType = binding.PointObjInterface;
        var eItemType = RequireInterface("SAP2000v1.eItemType");
        var itemTypeObject = Enum.ToObject(eItemType, 0); // eItemType.Objects = 0

        void RemoveElementInertia(Type objectType, object element, string name, int modifierCount)
        {
            // CSI stores mass and weight in the penultimate and last modifier slots.
            var getArgs = new object?[] { name, new double[modifierCount] };
            Sap2000AssemblyLoader.InvokeIntReturn(objectType, element, "GetModifiers", getArgs);
            if (getArgs[1] is not double[] values || values.Length != modifierCount)
                throw new InvalidOperationException($"Unexpected modifier layout for '{name}'.");

            values[^2] = 0.0;
            Sap2000AssemblyLoader.InvokeIntReturn(objectType, element, "SetModifiers", name, values, itemTypeObject);
            getArgs[1] = new double[modifierCount];
            Sap2000AssemblyLoader.InvokeIntReturn(objectType, element, "GetModifiers", getArgs);
            if (getArgs[1] is not double[] readback || !values.SequenceEqual(readback))
                throw new InvalidOperationException($"Element mass modifier did not persist for '{name}'.");
        }

        var jointNameMap = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var j in spec.Joints)
        {
            var args = new object?[] { j.X, j.Y, j.Z, j.Name, j.Name, "Global", true, 0 };
            Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "AddCartesian", args);
            var actualName = args[3] as string ?? j.Name;
            jointNameMap[j.Name] = actualName;

            if (j.Restraint.Any(r => r))
            {
                var rest = (bool[])j.Restraint.Clone();
                Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "SetRestraint", actualName, rest, itemTypeObject);
            }
            if (j.Spring.Any(s => s != 0.0))
            {
                var spr = (double[])j.Spring.Clone();
                Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "SetSpring", actualName, spr, itemTypeObject, false, true);
            }
            if (j.Mass.Any(m => m != 0.0))
            {
                var mass = (double[])j.Mass.Clone();
                var massArgs = new object?[] { actualName, mass, itemTypeObject, false, true };
                Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "SetMass", massArgs);
                var readMass = new double[6];
                var getMassArgs = new object?[] { actualName, readMass };
                Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "GetMass", getMassArgs);
                var rm = getMassArgs[1] as double[] ?? readMass;
                if (rm.All(v => v == 0.0))
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_SET_MASS_FAILED",
                        $"PointObj.SetMass on '{actualName}' did not persist; GetMass returned [{string.Join(",", rm)}].");
                }
            }
        }

        var frameObj = binding.SapModelInterface.GetProperty("FrameObj")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.FrameObj returned null.");
        var frameType = binding.FrameObjInterface;
        foreach (var fr in spec.Frames)
        {
            var p1 = jointNameMap.TryGetValue(fr.Point1, out var mp1) ? mp1 : fr.Point1;
            var p2 = jointNameMap.TryGetValue(fr.Point2, out var mp2) ? mp2 : fr.Point2;
            var args = new object?[] { p1, p2, fr.Name, fr.SectionName, fr.Name };
            try
            {
                Sap2000AssemblyLoader.InvokeIntReturn(frameType, frameObj, "AddByPoint", args);
            }
            catch (Exception ex)
            {
                throw new Sap2000BlockedException(
                    "SAP2000_FRAME_ADD_FAILED",
                    $"FrameObj.AddByPoint failed for frame '{fr.Name}' (p1='{p1}', p2='{p2}', sec='{fr.SectionName}'): {ex.Message}");
            }
            var actualName = args[2] as string ?? fr.Name;
            if (spec.SuppressAutomaticElementMass)
                RemoveElementInertia(frameType, frameObj, actualName, 8);
            if (fr.ReleaseI.Any(r => r) || fr.ReleaseJ.Any(r => r))
            {
                var ri = (bool[])fr.ReleaseI.Clone();
                var rj = (bool[])fr.ReleaseJ.Clone();
                var si = (double[])fr.ReleaseStartStiffness.Clone();
                var sj = (double[])fr.ReleaseEndStiffness.Clone();
                Sap2000AssemblyLoader.InvokeIntReturn(frameType, frameObj, "SetReleases", actualName, ri, rj, si, sj, itemTypeObject);
            }
            if (fr.LocalAxisAngleDeg != 0.0)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(frameType, frameObj, "SetLocalAxes", actualName, fr.LocalAxisAngleDeg, itemTypeObject);
            }
        }

        var areaObj = binding.SapModelInterface.GetProperty("AreaObj")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.AreaObj returned null.");
        var areaType = binding.AreaObjInterface;
        foreach (var ar in spec.Areas)
        {
            var pts = ar.PointNames.Select(pn => jointNameMap.TryGetValue(pn, out var mpn) ? mpn : pn).ToArray();
            var args = new object?[] { pts.Length, pts, ar.Name, ar.PropertyName, ar.Name };
            Sap2000AssemblyLoader.InvokeIntReturn(areaType, areaObj, "AddByPoint", args);
            var actualName = args[2] as string ?? ar.Name;
            if (spec.SuppressAutomaticElementMass)
                RemoveElementInertia(areaType, areaObj, actualName, 10);
            if (ar.LocalAxisAngleDeg != 0.0)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(areaType, areaObj, "SetLocalAxes", actualName, ar.LocalAxisAngleDeg, itemTypeObject);
            }
        }

        if (spec.RigidBodyJointGroups.Count > 0)
        {
            var definition = binding.SapModelInterface.GetProperty("ConstraintDef")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.ConstraintDef returned null.");
            var definitionType = RequireInterface("SAP2000v1.cConstraint");
            for (var i = 0; i < spec.RigidBodyJointGroups.Count; i++)
            {
                var name = $"CEMP_BODY_{i + 1}";
                var degrees = Enumerable.Repeat(true, 6).ToArray();
                Sap2000AssemblyLoader.InvokeIntReturn(definitionType, definition, "SetBody", name, degrees, "Global");
                var definitionArgs = new object?[] { name, new bool[6], "" };
                Sap2000AssemblyLoader.InvokeIntReturn(definitionType, definition, "GetBody", definitionArgs);
                if (definitionArgs[1] is not bool[] readDegrees || !degrees.SequenceEqual(readDegrees)
                    || !string.Equals(definitionArgs[2] as string, "Global", StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException($"Rigid body definition '{name}' failed readback.");

                foreach (var joint in spec.RigidBodyJointGroups[i])
                {
                    var pointName = jointNameMap[joint];
                    Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "SetConstraint", pointName, name, itemTypeObject, true);
                    var assignmentArgs = new object?[] { pointName, 0, Array.Empty<string>(), Array.Empty<string>(), itemTypeObject };
                    Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "GetConstraint", assignmentArgs);
                    if (assignmentArgs[2] is not string[] readPoints || assignmentArgs[3] is not string[] readNames
                        || !readPoints.Zip(readNames).Any(pair => pair.First == pointName && pair.Second == name))
                        throw new InvalidOperationException($"Rigid body assignment '{name}' on joint '{pointName}' failed readback.");
                }
            }
        }

        // Groups (e.g. DASK_ROOF_MONITOR, DASK_BASE_SUPPORT)
        if (spec.Groups.Count > 0)
        {
            var groupDef = binding.SapModelInterface.GetProperty("GroupDef")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.GroupDef returned null.");
            var groupDefType = RequireInterface("SAP2000v1.cGroup");
            foreach (var grp in spec.Groups)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(groupDefType, groupDef, "SetGroup", grp.GroupName, -1, true, true, true, true, true, true, true, true, true, true, true);
                foreach (var jn in grp.JointNames)
                {
                    var mappedJn = jointNameMap.TryGetValue(jn, out var mjn) ? mjn : jn;
                    Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "SetGroupAssign", mappedJn, grp.GroupName, false, itemTypeObject);
                }
            }
        }

        // Load patterns & nodal forces
        var loadPatterns = binding.SapModelInterface.GetProperty("LoadPatterns")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.LoadPatterns returned null.");
        var lpType = binding.LoadPatternsInterface;
        var lpAddEnum = lpType.GetMethod("Add")?.GetParameters()[1].ParameterType;
        foreach (var lp in spec.LoadPatterns)
        {
            var ptCode = lp.PatternType.ToLowerInvariant() switch
            {
                "dead" => 1,
                "superdead" => 2,
                "live" => 3,
                "wind" => 6,
                "quake" => 5,
                _ => 8,
            };
            var ptArg = ToEnumIfNeeded(lpAddEnum, ptCode);
            var addRet = Sap2000AssemblyLoader.InvokeMethod(lpType, loadPatterns, "Add", lp.Name, ptArg, lp.SelfWeightMultiplier, true);
            if (addRet is not int addRc || addRc != 0)
            {
                // NewBlank() pre-creates "DEAD"; update its self-weight multiplier if already present.
                Sap2000AssemblyLoader.InvokeIntReturn(lpType, loadPatterns, "SetSelfWTMultiplier", lp.Name, lp.SelfWeightMultiplier);
            }
        }

        foreach (var nf in spec.NodalForces)
        {
            var mappedJn = jointNameMap.TryGetValue(nf.JointName, out var mjn) ? mjn : nf.JointName;
            var fvec = new double[] { nf.FxN, nf.FyN, nf.FzN, 0.0, 0.0, 0.0 };
            Sap2000AssemblyLoader.InvokeIntReturn(pointType, pointObj, "SetLoadForce", mappedJn, nf.LoadPattern, fvec, false, "Global", itemTypeObject);
        }

        // Mass Source
        if (spec.MassSources.Count > 0)
        {
            var sourceMass = binding.SapModelInterface.GetProperty("SourceMass")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.SourceMass returned null.");
            var smType = binding.MassSourceInterface;
            foreach (var ms in spec.MassSources)
            {
                var pats = ms.Loads.Select(l => l.LoadPattern).ToArray();
                var muls = ms.Loads.Select(l => l.ScaleFactor).ToArray();
                var numLoads = ms.MassFromLoads ? pats.Length : 0;
                if (pats.Length == 0)
                {
                    // Avoid empty COM SAFEARRAY marshaling while passing numLoads = 0 when MassFromLoads is false.
                    pats = [spec.LoadPatterns.FirstOrDefault()?.Name ?? "DEAD"];
                    muls = [0.0];
                }
                Sap2000AssemblyLoader.InvokeIntReturn(
                    smType,
                    sourceMass,
                    "SetMassSource",
                    ms.Name,
                    ms.MassFromElements,
                    ms.MassFromMasses,
                    ms.MassFromLoads,
                    ms.IsDefault,
                    numLoads,
                    pats,
                    muls);
                if (ms.IsDefault)
                {
                    Sap2000AssemblyLoader.InvokeIntReturn(smType, sourceMass, "SetDefault", ms.Name);
                }

                // Readback check: fail-closed if SAP2000 silently cleared requested mass-source flags
                var verifyArgs = new object?[] { ms.Name, false, false, false, false, 0, Array.Empty<string>(), Array.Empty<double>() };
                Sap2000AssemblyLoader.InvokeIntReturn(smType, sourceMass, "GetMassSource", verifyArgs);
                var rbElem = verifyArgs[1] is bool b1 && b1;
                var rbMass = verifyArgs[2] is bool b2 && b2;
                var rbLoad = verifyArgs[3] is bool b3 && b3;
                if (rbElem != ms.MassFromElements || rbMass != ms.MassFromMasses || rbLoad != ms.MassFromLoads)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_MASS_SOURCE_READBACK_MISMATCH",
                        $"MassSource '{ms.Name}' did not persist requested flags: requested=({ms.MassFromElements},{ms.MassFromMasses},{ms.MassFromLoads}), readback=({rbElem},{rbMass},{rbLoad}).");
                }
            }
        }

        // Load cases: Modal & Time-History
        var loadCases = binding.SapModelInterface.GetProperty("LoadCases")?.GetValue(sapModel)
            ?? throw new InvalidOperationException("cSapModel.LoadCases returned null.");
        var lcType = binding.LoadCasesInterface;

        if (spec.ModalCases.Count > 0)
        {
            var modalEigen = lcType.GetProperty("ModalEigen")?.GetValue(loadCases)
                ?? throw new InvalidOperationException("cSapModel.LoadCases.ModalEigen returned null.");
            var meType = RequireInterface("SAP2000v1.cCaseModalEigen");
            foreach (var mc in spec.ModalCases)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(meType, modalEigen, "SetCase", mc.Name);
                Sap2000AssemblyLoader.InvokeIntReturn(meType, modalEigen, "SetNumberModes", mc.Name, mc.MaxModes, 1);
            }
        }

        if (spec.ThFunctions.Count > 0)
        {
            var funcProp = binding.SapModelInterface.GetProperty("Func")
                ?? throw new InvalidOperationException("cSapModel.Func property not found.");
            var funcObj = funcProp.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.Func returned null.");
            var funcType = funcProp.PropertyType;
            var funcTh = funcType.GetProperty("FuncTH")?.GetValue(funcObj)
                ?? throw new InvalidOperationException("cSapModel.Func.FuncTH returned null.");
            var fthType = RequireInterface("SAP2000v1.cFunctionTH");
            foreach (var thf in spec.ThFunctions)
            {
                var times = thf.TimesS.ToArray();
                var vals = thf.ValuesMps2.ToArray();
                Sap2000AssemblyLoader.InvokeIntReturn(fthType, funcTh, "SetUser", thf.Name, times.Length, times, vals);
            }
        }

        foreach (var thc in spec.ThCases)
        {
            if (thc.IsDirectHistory)
            {
                var dh = lcType.GetProperty("DirHistLinear")?.GetValue(loadCases)
                    ?? throw new InvalidOperationException("cSapModel.LoadCases.DirHistLinear returned null.");
                var dhType = RequireInterface("SAP2000v1.cCaseDirectHistoryLinear");
                Sap2000AssemblyLoader.InvokeIntReturn(dhType, dh, "SetCase", thc.Name);
                Sap2000AssemblyLoader.InvokeIntReturn(
                    dhType,
                    dh,
                    "SetLoads",
                    thc.Name,
                    1,
                    new[] { "Accel" },
                    new[] { thc.DirectionDof },
                    new[] { thc.ThFuncName },
                    new[] { thc.ScaleFactor },
                    new[] { 1.0 },
                    new[] { 0.0 },
                    new[] { "Global" },
                    new[] { 0.0 });
                Sap2000AssemblyLoader.InvokeIntReturn(dhType, dh, "SetTimeStep", thc.Name, thc.NumSteps, thc.StepSizeS);
                Sap2000AssemblyLoader.InvokeIntReturn(dhType, dh, "SetTimeIntegration", thc.Name, 1, 0.0, 0.25, 0.5, 0.0, 0.0);
                if (thc.RayleighAlpha is double ra && thc.RayleighBeta is double rb)
                {
                    Sap2000AssemblyLoader.InvokeIntReturn(dhType, dh, "SetDampProportional", thc.Name, 1, ra, rb, 0.0, 0.0, 0.0, 0.0);
                }
            }
            else
            {
                var mh = lcType.GetProperty("ModHistLinear")?.GetValue(loadCases)
                    ?? throw new InvalidOperationException("cSapModel.LoadCases.ModHistLinear returned null.");
                var mhType = RequireInterface("SAP2000v1.cCaseModalHistoryLinear");
                Sap2000AssemblyLoader.InvokeIntReturn(mhType, mh, "SetCase", thc.Name);
                if (!string.IsNullOrWhiteSpace(thc.ModalCaseName))
                {
                    Sap2000AssemblyLoader.InvokeIntReturn(mhType, mh, "SetModalCase", thc.Name, thc.ModalCaseName);
                }
                Sap2000AssemblyLoader.InvokeIntReturn(
                    mhType,
                    mh,
                    "SetLoads",
                    thc.Name,
                    1,
                    new[] { "Accel" },
                    new[] { thc.DirectionDof },
                    new[] { thc.ThFuncName },
                    new[] { thc.ScaleFactor },
                    new[] { 1.0 },
                    new[] { 0.0 },
                    new[] { "Global" },
                    new[] { 0.0 });
                Sap2000AssemblyLoader.InvokeIntReturn(mhType, mh, "SetTimeStep", thc.Name, thc.NumSteps, thc.StepSizeS);
                Sap2000AssemblyLoader.InvokeIntReturn(mhType, mh, "SetDampConstant", thc.Name, thc.DampingRatio);
            }
        }

        // Response Spectrum functions & cases
        if (spec.RsFunctions.Count > 0)
        {
            var funcProp = binding.SapModelInterface.GetProperty("Func")
                ?? throw new InvalidOperationException("cSapModel.Func property not found.");
            var funcObj = funcProp.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.Func returned null.");
            var funcType = funcProp.PropertyType;
            var funcRs = funcType.GetProperty("FuncRS")?.GetValue(funcObj)
                ?? throw new InvalidOperationException("cSapModel.Func.FuncRS returned null.");
            var frsType = RequireInterface("SAP2000v1.cFunctionRS");
            foreach (var rsf in spec.RsFunctions)
            {
                if (rsf.PeriodsS.Count < 2 || rsf.PeriodsS.Count != rsf.ValuesG.Count)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_INVALID_RS_FUNCTION",
                        $"RS function '{rsf.Name}' requires >= 2 matching period/value points.");
                }
                for (var i = 0; i < rsf.PeriodsS.Count; i++)
                {
                    var p = rsf.PeriodsS[i];
                    var v = rsf.ValuesG[i];
                    if (!double.IsFinite(p) || p < 0.0 || !double.IsFinite(v) || v < 0.0)
                    {
                        throw new Sap2000BlockedException(
                            "SAP2000_INVALID_RS_FUNCTION",
                            $"RS function '{rsf.Name}' contains invalid non-finite or negative sample at index {i}.");
                    }
                    if (i > 0 && p < rsf.PeriodsS[i - 1])
                    {
                        throw new Sap2000BlockedException(
                            "SAP2000_INVALID_RS_FUNCTION",
                            $"RS function '{rsf.Name}' periods must be non-decreasing.");
                    }
                }
                if (!double.IsFinite(rsf.FuncDamp) || rsf.FuncDamp < 0.0 || rsf.FuncDamp >= 1.0)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_INVALID_RS_FUNCTION",
                        $"RS function '{rsf.Name}' func_damp must be in [0, 1).");
                }
                var periods = rsf.PeriodsS.ToArray();
                var values = rsf.ValuesG.ToArray();
                Sap2000AssemblyLoader.InvokeIntReturn(frsType, funcRs, "SetUser", rsf.Name, periods.Length, periods, values, rsf.FuncDamp);
            }
        }

        if (spec.RsCases.Count > 0)
        {
            var rsCase = lcType.GetProperty("ResponseSpectrum")?.GetValue(loadCases)
                ?? throw new InvalidOperationException("cSapModel.LoadCases.ResponseSpectrum returned null.");
            var crsType = RequireInterface("SAP2000v1.cCaseResponseSpectrum");
            foreach (var rsc in spec.RsCases)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(crsType, rsCase, "SetCase", rsc.Name);
                if (!string.IsNullOrWhiteSpace(rsc.ModalCaseName))
                {
                    Sap2000AssemblyLoader.InvokeIntReturn(crsType, rsCase, "SetModalCase", rsc.Name, rsc.ModalCaseName);
                }
                Sap2000AssemblyLoader.InvokeIntReturn(
                    crsType,
                    rsCase,
                    "SetLoads",
                    rsc.Name,
                    1,
                    new[] { rsc.DirectionDof },
                    new[] { rsc.RsFuncName },
                    new[] { rsc.ScaleFactor },
                    new[] { "Global" },
                    new[] { 0.0 });
                Sap2000AssemblyLoader.InvokeIntReturn(crsType, rsCase, "SetModalComb", rsc.Name, rsc.ModalCombType, 1.0, 0.0, 60.0);
                Sap2000AssemblyLoader.InvokeIntReturn(crsType, rsCase, "SetDampConstant", rsc.Name, rsc.DampingRatio);
                Sap2000AssemblyLoader.InvokeIntReturn(crsType, rsCase, "SetDirComb", rsc.Name, rsc.DirCombType, 0.0);
            }
        }

        // Load combos
        if (spec.LoadCombos.Count > 0)
        {
            var respCombo = binding.SapModelInterface.GetProperty("RespCombo")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.RespCombo returned null.");
            var rcType = binding.ComboInterface;
            var cNameTypeEnum = rcType.GetMethod("SetCaseList")?.GetParameters()[1].ParameterType;
            foreach (var cb in spec.LoadCombos)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(rcType, respCombo, "Add", cb.Name, cb.ComboTypeCode);
                foreach (var it in cb.Items)
                {
                    var ctVal = it.CNameType.Equals("LoadCombo", StringComparison.OrdinalIgnoreCase) ? 1 : 0;
                    var ctArg = ToEnumIfNeeded(cNameTypeEnum, ctVal);
                    Sap2000AssemblyLoader.InvokeIntReturn(rcType, respCombo, "SetCaseList", cb.Name, ctArg, it.CName, it.ScaleFactor);
                }
            }
        }

        var parentDir = Path.GetDirectoryName(fullModelPath);
        if (!string.IsNullOrWhiteSpace(parentDir))
        {
            Directory.CreateDirectory(parentDir);
        }
        Sap2000AssemblyLoader.InvokeIntReturn(binding.FileInterface, fileObj, "Save", fullModelPath);
        var shaAfter = Sap2000ModelInspector.TryComputeFileSha256(fullModelPath);

        return new Sap2000ModelApplyResponse
        {
            ModelFile = fullModelPath,
            IsMockData = false,
            VerificationLevel = "ApiSuccess",
            ProgramVersion = programVersion,
            OapiVersion = oapiVersion,
            SdbSha256After = shaAfter,
            JointCount = spec.Joints.Count,
            FrameCount = spec.Frames.Count,
            AreaCount = spec.Areas.Count,
            ModalCaseCount = spec.ModalCases.Count,
            ThCaseCount = spec.ThCases.Count,
            RsCaseCount = spec.RsCases.Count,
            MergeTolM = spec.MergeTolM,
        };
    }
}
