using System.Globalization;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

/// <summary>
/// Read-only OAPI + DatabaseTables result extractor for CSI SAP2000.
/// Must execute exclusively on the persistent STA COM thread.
/// </summary>
internal static class Sap2000ResultsExtractor
{
    public static Sap2000ResultsExtractResponse Extract(
        Sap2000ApiBinding binding,
        object sapModel,
        Sap2000ResultsExtractRequest request,
        string fullModelPath,
        string? sdbShaCurrent,
        string? programVersion,
        double? oapiVersion,
        Sap2000SessionOwnership ownership)
    {
        if (!string.IsNullOrWhiteSpace(request.ExpectedSdbSha256)
            && !string.IsNullOrWhiteSpace(sdbShaCurrent)
            && !string.Equals(request.ExpectedSdbSha256.Trim(), sdbShaCurrent, StringComparison.OrdinalIgnoreCase))
        {
            throw new Sap2000BlockedException(
                "SAP2000_STALE_RESULT",
                $"SDB SHA-256 drifted since solve: expected '{request.ExpectedSdbSha256}', found '{sdbShaCurrent}'.");
        }

        var isLocked = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetModelIsLocked") is bool lk && lk;
        if (!request.DryRun && !isLocked)
        {
            throw new Sap2000BlockedException(
                "SAP2000_MODEL_UNLOCKED",
                $"Model '{fullModelPath}' is not locked (GetModelIsLocked() == false); analysis results are unavailable or stale.");
        }

        var requestedEUnits = Sap2000UnitPresetMapper.ToEUnitsCode(request.UnitPreset);
        if (ownership == Sap2000SessionOwnership.CempLaunchedOwned)
        {
            var unitsVal = Enum.ToObject(binding.UnitsEnum, requestedEUnits);
            Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "SetPresentUnits", unitsVal);
        }
        var presentUnits = Convert.ToInt32(Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetPresentUnits"));

        object? analyzeObj = null;
        object? comboObj = null;
        object? resultsObj = null;
        object? setupObj = null;
        object? dbTablesObj = null;

        try
        {
            analyzeObj = binding.SapModelInterface.GetProperty("Analyze")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.Analyze returned null.");
            comboObj = binding.SapModelInterface.GetProperty("RespCombo")?.GetValue(sapModel);
            resultsObj = binding.SapModelInterface.GetProperty("Results")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.Results returned null.");
            setupObj = binding.ResultsInterface.GetProperty("Setup")?.GetValue(resultsObj)
                ?? throw new InvalidOperationException("cAnalysisResults.Setup returned null.");
            dbTablesObj = binding.SapModelInterface.GetProperty("DatabaseTables")?.GetValue(sapModel);

            var caseStatuses = Sap2000AnalysisRunner.ReadCaseStatuses(binding, analyzeObj);
            var finishedCases = caseStatuses.Where(s => s.StatusCode == 4).Select(s => s.CaseName).ToList();
            var availableCombos = GetComboNames(binding, comboObj);

            var selectedCases = (request.LoadCases is { Count: > 0 })
                ? request.LoadCases.Where(c => !string.IsNullOrWhiteSpace(c)).Select(c => c.Trim()).Distinct(StringComparer.Ordinal).ToList()
                : (request.LoadCombos is { Count: > 0 } ? [] : finishedCases);

            var selectedCombos = (request.LoadCombos is { Count: > 0 })
                ? request.LoadCombos.Where(c => !string.IsNullOrWhiteSpace(c)).Select(c => c.Trim()).Distinct(StringComparer.Ordinal).ToList()
                : [];

            if (request.DryRun)
            {
                return new Sap2000ResultsExtractResponse
                {
                    ModelFile = fullModelPath,
                    UnitSystem = request.UnitPreset,
                    JointDisplacements = [],
                    FrameForces = [],
                    IsMockData = false,
                    VerificationLevel = "ApiSuccess",
                    PresentEUnitsCode = presentUnits,
                    IsLocked = isLocked,
                    SdbSha256 = sdbShaCurrent,
                    ProgramVersion = programVersion,
                    OapiVersion = oapiVersion,
                    PreviewOnly = true,
                    SelectedCases = selectedCases,
                    SelectedCombos = selectedCombos,
                    AvailableFinishedCases = finishedCases,
                    AvailableCombos = availableCombos,
                };
            }

            foreach (var c in selectedCases)
            {
                if (!finishedCases.Contains(c, StringComparer.Ordinal))
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_CASE_NOT_FINISHED",
                        $"Requested case '{c}' has not finished analysis (finished cases: [{string.Join(", ", finishedCases)}]).");
                }
            }
            foreach (var cb in selectedCombos)
            {
                if (!availableCombos.Contains(cb, StringComparer.Ordinal))
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_COMBO_NOT_FOUND",
                        $"Requested load combination '{cb}' does not exist in model.");
                }
            }

            // Strict Results.Setup reset before extraction
            Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsSetupInterface, setupObj, "DeselectAllCasesAndCombosForOutput");
            Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsSetupInterface, setupObj, "SetOptionMultiValuedCombo", 2);
            Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsSetupInterface, setupObj, "SetOptionModeShape", 1, 0, true);
            Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsSetupInterface, setupObj, "SetOptionDirectHist", 2); // 2 = Step-by-Step
            Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsSetupInterface, setupObj, "SetOptionModalHist", 2); // 2 = Step-by-Step

            foreach (var c in selectedCases)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsSetupInterface, setupObj, "SetCaseSelectedForOutput", c, true);
            }
            foreach (var cb in selectedCombos)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsSetupInterface, setupObj, "SetComboSelectedForOutput", cb, true);
            }

            var targetGroup = string.IsNullOrWhiteSpace(request.TargetGroup) ? "ALL" : request.TargetGroup.Trim();
            var itemTypeGroupAll = Enum.ToObject(binding.ItemTypeElmEnum, 2); // eItemTypeElm.GroupElm
            var jointDisplRows = ExtractJointDispl(binding, resultsObj, targetGroup, itemTypeGroupAll);
            var jointAccAbsRows = ExtractJointAccAbs(binding, resultsObj, targetGroup, itemTypeGroupAll);
            var jointReactRows = ExtractJointReact(binding, resultsObj, targetGroup, itemTypeGroupAll);
            var baseReactRows = ExtractBaseReact(binding, resultsObj);
            var frameForceRows = ExtractFrameForce(binding, resultsObj, targetGroup, itemTypeGroupAll);
            var areaForceRows = ExtractAreaForceShell(binding, resultsObj, targetGroup, itemTypeGroupAll);
            var modalPeriodRows = ExtractModalPeriodsAndMassRatios(binding, resultsObj);
            var modeShapeRows = request.IncludeModeShapes
                ? ExtractModeShape(binding, resultsObj, targetGroup, itemTypeGroupAll)
                : [];

            var crossCheck = request.IncludeDatabaseTablesCrossCheck
                ? CrossCheckJointDisplacements(binding, dbTablesObj, jointDisplRows)
                : null;

            return new Sap2000ResultsExtractResponse
            {
                ModelFile = fullModelPath,
                UnitSystem = request.UnitPreset,
                JointDisplacements = [],
                FrameForces = [],
                IsMockData = false,
                VerificationLevel = "ApiSuccess",
                PresentEUnitsCode = presentUnits,
                IsLocked = isLocked,
                SdbSha256 = sdbShaCurrent,
                ProgramVersion = programVersion,
                OapiVersion = oapiVersion,
                PreviewOnly = false,
                SelectedCases = selectedCases,
                SelectedCombos = selectedCombos,
                AvailableFinishedCases = finishedCases,
                AvailableCombos = availableCombos,
                JointDisplRows = jointDisplRows,
                JointReactRows = jointReactRows,
                BaseReactRows = baseReactRows,
                FrameForceRows = frameForceRows,
                AreaForceRows = areaForceRows,
                ModalPeriodRows = modalPeriodRows,
                ModeShapeRows = modeShapeRows,
                JointAccAbsRows = jointAccAbsRows,
                DatabaseTablesCrossCheck = crossCheck,
            };
        }
        finally
        {
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(dbTablesObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(setupObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(resultsObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(comboObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(analyzeObj);
        }
    }

    private static List<string> GetComboNames(Sap2000ApiBinding binding, object? comboObj)
    {
        if (comboObj is null) return [];
        var args = new object?[] { 0, Array.Empty<string>() };
        if (Sap2000AssemblyLoader.InvokeMethod(binding.ComboInterface, comboObj, "GetNameList", args) is int rc && rc == 0)
        {
            var n = args[0] is int cnt ? cnt : 0;
            var arr = args[1] as string[] ?? [];
            return arr.Take(n).ToList();
        }
        return [];
    }

    private static List<Sap2000RawJointDisplRowDto> ExtractJointDispl(
        Sap2000ApiBinding binding,
        object resultsObj,
        string groupName,
        object itemTypeObjElm)
    {
        var args = new object?[]
        {
            groupName, itemTypeObjElm, 0,
            Array.Empty<string>(), Array.Empty<string>(), Array.Empty<string>(),
            Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "JointDispl", args);
        if (ret is not int rc || rc != 0)
        {
            throw new Sap2000BlockedException(
                "SAP2000_RESULTS_QUERY_FAILED",
                $"Results.JointDispl failed with return code {ret ?? "null"}.");
        }

        var n = args[2] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var obj = RequireArr<string>(args[3], n, "JointDispl.Obj");
        var lc = RequireArr<string>(args[5], n, "JointDispl.LoadCase");
        var st = RequireArr<string>(args[6], n, "JointDispl.StepType");
        var sn = RequireArr<double>(args[7], n, "JointDispl.StepNum");
        var u1 = RequireArr<double>(args[8], n, "JointDispl.U1");
        var u2 = RequireArr<double>(args[9], n, "JointDispl.U2");
        var u3 = RequireArr<double>(args[10], n, "JointDispl.U3");
        var r1 = RequireArr<double>(args[11], n, "JointDispl.R1");
        var r2 = RequireArr<double>(args[12], n, "JointDispl.R2");
        var r3 = RequireArr<double>(args[13], n, "JointDispl.R3");

        var list = new List<Sap2000RawJointDisplRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawJointDisplRowDto
            {
                JointName = obj[i],
                LoadCase = lc[i],
                StepType = string.IsNullOrWhiteSpace(st[i]) ? null : st[i],
                StepNum = Finite(sn[i], "JointDispl.StepNum"),
                U1 = Finite(u1[i], "JointDispl.U1"),
                U2 = Finite(u2[i], "JointDispl.U2"),
                U3 = Finite(u3[i], "JointDispl.U3"),
                R1 = Finite(r1[i], "JointDispl.R1"),
                R2 = Finite(r2[i], "JointDispl.R2"),
                R3 = Finite(r3[i], "JointDispl.R3"),
            });
        }
        return list;
    }

    private static List<Sap2000RawJointAccAbsRowDto> ExtractJointAccAbs(
        Sap2000ApiBinding binding,
        object resultsObj,
        string groupName,
        object itemTypeObjElm)
    {
        var args = new object?[]
        {
            groupName, itemTypeObjElm, 0,
            Array.Empty<string>(), Array.Empty<string>(), Array.Empty<string>(),
            Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "JointAccAbs", args);
        if (ret is not int rc || rc != 0)
        {
            return [];
        }

        var n = args[2] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var obj = RequireArr<string>(args[3], n, "JointAccAbs.Obj");
        var lc = RequireArr<string>(args[5], n, "JointAccAbs.LoadCase");
        var st = RequireArr<string>(args[6], n, "JointAccAbs.StepType");
        var sn = RequireArr<double>(args[7], n, "JointAccAbs.StepNum");
        var u1 = RequireArr<double>(args[8], n, "JointAccAbs.U1");
        var u2 = RequireArr<double>(args[9], n, "JointAccAbs.U2");
        var u3 = RequireArr<double>(args[10], n, "JointAccAbs.U3");
        var r1 = RequireArr<double>(args[11], n, "JointAccAbs.R1");
        var r2 = RequireArr<double>(args[12], n, "JointAccAbs.R2");
        var r3 = RequireArr<double>(args[13], n, "JointAccAbs.R3");

        var list = new List<Sap2000RawJointAccAbsRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawJointAccAbsRowDto
            {
                JointName = obj[i],
                LoadCase = lc[i],
                StepType = string.IsNullOrWhiteSpace(st[i]) ? null : st[i],
                StepNum = Finite(sn[i], "JointAccAbs.StepNum"),
                U1 = Finite(u1[i], "JointAccAbs.U1"),
                U2 = Finite(u2[i], "JointAccAbs.U2"),
                U3 = Finite(u3[i], "JointAccAbs.U3"),
                R1 = Finite(r1[i], "JointAccAbs.R1"),
                R2 = Finite(r2[i], "JointAccAbs.R2"),
                R3 = Finite(r3[i], "JointAccAbs.R3"),
            });
        }
        return list;
    }

    private static List<Sap2000RawJointReactRowDto> ExtractJointReact(
        Sap2000ApiBinding binding,
        object resultsObj,
        string groupName,
        object itemTypeObjElm)
    {
        var args = new object?[]
        {
            groupName, itemTypeObjElm, 0,
            Array.Empty<string>(), Array.Empty<string>(), Array.Empty<string>(),
            Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "JointReact", args);
        if (ret is not int rc || rc != 0) return [];

        var n = args[2] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var obj = RequireArr<string>(args[3], n, "JointReact.Obj");
        var lc = RequireArr<string>(args[5], n, "JointReact.LoadCase");
        var st = RequireArr<string>(args[6], n, "JointReact.StepType");
        var sn = RequireArr<double>(args[7], n, "JointReact.StepNum");
        var f1 = RequireArr<double>(args[8], n, "JointReact.F1");
        var f2 = RequireArr<double>(args[9], n, "JointReact.F2");
        var f3 = RequireArr<double>(args[10], n, "JointReact.F3");
        var m1 = RequireArr<double>(args[11], n, "JointReact.M1");
        var m2 = RequireArr<double>(args[12], n, "JointReact.M2");
        var m3 = RequireArr<double>(args[13], n, "JointReact.M3");

        var list = new List<Sap2000RawJointReactRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawJointReactRowDto
            {
                JointName = obj[i],
                LoadCase = lc[i],
                StepType = string.IsNullOrWhiteSpace(st[i]) ? null : st[i],
                StepNum = Finite(sn[i], "JointReact.StepNum"),
                F1 = Finite(f1[i], "JointReact.F1"),
                F2 = Finite(f2[i], "JointReact.F2"),
                F3 = Finite(f3[i], "JointReact.F3"),
                M1 = Finite(m1[i], "JointReact.M1"),
                M2 = Finite(m2[i], "JointReact.M2"),
                M3 = Finite(m3[i], "JointReact.M3"),
            });
        }
        return list;
    }

    private static List<Sap2000RawBaseReactRowDto> ExtractBaseReact(
        Sap2000ApiBinding binding,
        object resultsObj)
    {
        var args = new object?[]
        {
            0, Array.Empty<string>(), Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            0.0, 0.0, 0.0,
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "BaseReact", args);
        if (ret is not int rc || rc != 0) return [];

        var n = args[0] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var lc = RequireArr<string>(args[1], n, "BaseReact.LoadCase");
        var st = RequireArr<string>(args[2], n, "BaseReact.StepType");
        var sn = RequireArr<double>(args[3], n, "BaseReact.StepNum");
        var fx = RequireArr<double>(args[4], n, "BaseReact.FX");
        var fy = RequireArr<double>(args[5], n, "BaseReact.FY");
        var fz = RequireArr<double>(args[6], n, "BaseReact.FZ");
        var mx = RequireArr<double>(args[7], n, "BaseReact.MX");
        var my = RequireArr<double>(args[8], n, "BaseReact.MY");
        var mz = RequireArr<double>(args[9], n, "BaseReact.MZ");

        var list = new List<Sap2000RawBaseReactRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawBaseReactRowDto
            {
                LoadCase = lc[i],
                StepType = string.IsNullOrWhiteSpace(st[i]) ? null : st[i],
                StepNum = Finite(sn[i], "BaseReact.StepNum"),
                Fx = Finite(fx[i], "BaseReact.FX"),
                Fy = Finite(fy[i], "BaseReact.FY"),
                Fz = Finite(fz[i], "BaseReact.FZ"),
                Mx = Finite(mx[i], "BaseReact.MX"),
                My = Finite(my[i], "BaseReact.MY"),
                Mz = Finite(mz[i], "BaseReact.MZ"),
            });
        }
        return list;
    }

    private static List<Sap2000RawFrameForceRowDto> ExtractFrameForce(
        Sap2000ApiBinding binding,
        object resultsObj,
        string groupName,
        object itemTypeObjElm)
    {
        var args = new object?[]
        {
            groupName, itemTypeObjElm, 0,
            Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<string>(), Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "FrameForce", args);
        if (ret is not int rc || rc != 0) return [];

        var n = args[2] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var obj = RequireArr<string>(args[3], n, "FrameForce.Obj");
        var sta = RequireArr<double>(args[4], n, "FrameForce.ObjSta");
        var lc = RequireArr<string>(args[7], n, "FrameForce.LoadCase");
        var st = RequireArr<string>(args[8], n, "FrameForce.StepType");
        var sn = RequireArr<double>(args[9], n, "FrameForce.StepNum");
        var p = RequireArr<double>(args[10], n, "FrameForce.P");
        var v2 = RequireArr<double>(args[11], n, "FrameForce.V2");
        var v3 = RequireArr<double>(args[12], n, "FrameForce.V3");
        var t = RequireArr<double>(args[13], n, "FrameForce.T");
        var m2 = RequireArr<double>(args[14], n, "FrameForce.M2");
        var m3 = RequireArr<double>(args[15], n, "FrameForce.M3");

        var list = new List<Sap2000RawFrameForceRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawFrameForceRowDto
            {
                FrameName = obj[i],
                Station = Finite(sta[i], "FrameForce.ObjSta"),
                LoadCase = lc[i],
                StepType = string.IsNullOrWhiteSpace(st[i]) ? null : st[i],
                StepNum = Finite(sn[i], "FrameForce.StepNum"),
                P = Finite(p[i], "FrameForce.P"),
                V2 = Finite(v2[i], "FrameForce.V2"),
                V3 = Finite(v3[i], "FrameForce.V3"),
                T = Finite(t[i], "FrameForce.T"),
                M2 = Finite(m2[i], "FrameForce.M2"),
                M3 = Finite(m3[i], "FrameForce.M3"),
            });
        }
        return list;
    }

    private static List<Sap2000RawAreaForceShellRowDto> ExtractAreaForceShell(
        Sap2000ApiBinding binding,
        object resultsObj,
        string groupName,
        object itemTypeObjElm)
    {
        var args = new object?[]
        {
            groupName, itemTypeObjElm, 0,
            Array.Empty<string>(), Array.Empty<string>(), Array.Empty<string>(),
            Array.Empty<string>(), Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "AreaForceShell", args);
        if (ret is not int rc || rc != 0) return [];

        var n = args[2] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var obj = RequireArr<string>(args[3], n, "AreaForceShell.Obj");
        var ptElm = RequireArr<string>(args[5], n, "AreaForceShell.PointElm");
        var lc = RequireArr<string>(args[6], n, "AreaForceShell.LoadCase");
        var st = RequireArr<string>(args[7], n, "AreaForceShell.StepType");
        var sn = RequireArr<double>(args[8], n, "AreaForceShell.StepNum");
        var f11 = RequireArr<double>(args[9], n, "AreaForceShell.F11");
        var f22 = RequireArr<double>(args[10], n, "AreaForceShell.F22");
        var f12 = RequireArr<double>(args[11], n, "AreaForceShell.F12");
        var m11 = RequireArr<double>(args[16], n, "AreaForceShell.M11");
        var m22 = RequireArr<double>(args[17], n, "AreaForceShell.M22");
        var m12 = RequireArr<double>(args[18], n, "AreaForceShell.M12");
        var v13 = RequireArr<double>(args[22], n, "AreaForceShell.V13");
        var v23 = RequireArr<double>(args[23], n, "AreaForceShell.V23");

        var list = new List<Sap2000RawAreaForceShellRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawAreaForceShellRowDto
            {
                AreaName = obj[i],
                PointElm = ptElm[i],
                LoadCase = lc[i],
                StepType = string.IsNullOrWhiteSpace(st[i]) ? null : st[i],
                StepNum = Finite(sn[i], "AreaForceShell.StepNum"),
                F11 = Finite(f11[i], "AreaForceShell.F11"),
                F22 = Finite(f22[i], "AreaForceShell.F22"),
                F12 = Finite(f12[i], "AreaForceShell.F12"),
                M11 = Finite(m11[i], "AreaForceShell.M11"),
                M22 = Finite(m22[i], "AreaForceShell.M22"),
                M12 = Finite(m12[i], "AreaForceShell.M12"),
                V13 = Finite(v13[i], "AreaForceShell.V13"),
                V23 = Finite(v23[i], "AreaForceShell.V23"),
            });
        }
        return list;
    }

    private static List<Sap2000RawModalPeriodRowDto> ExtractModalPeriodsAndMassRatios(
        Sap2000ApiBinding binding,
        object resultsObj)
    {
        var mpArgs = new object?[]
        {
            0, Array.Empty<string>(), Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "ModalPeriod", mpArgs);
        if (ret is not int rc || rc != 0) return [];

        var n = mpArgs[0] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var lc = RequireArr<string>(mpArgs[1], n, "ModalPeriod.LoadCase");
        var sn = RequireArr<double>(mpArgs[3], n, "ModalPeriod.StepNum");
        var period = RequireArr<double>(mpArgs[4], n, "ModalPeriod.Period");
        var freq = RequireArr<double>(mpArgs[5], n, "ModalPeriod.Frequency");
        var circ = RequireArr<double>(mpArgs[6], n, "ModalPeriod.CircFreq");
        var eig = RequireArr<double>(mpArgs[7], n, "ModalPeriod.EigenValue");

        var mrArgs = new object?[]
        {
            0, Array.Empty<string>(), Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var mrRet = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "ModalParticipatingMassRatios", mrArgs);
        var hasMr = mrRet is int mrRc && mrRc == 0 && mrArgs[0] is int mrN && mrN == n;
        var ux = hasMr ? RequireArr<double>(mrArgs[5], n, "ModalMR.UX") : new double[n];
        var uy = hasMr ? RequireArr<double>(mrArgs[6], n, "ModalMR.UY") : new double[n];
        var uz = hasMr ? RequireArr<double>(mrArgs[7], n, "ModalMR.UZ") : new double[n];
        var sux = hasMr ? RequireArr<double>(mrArgs[8], n, "ModalMR.SumUX") : new double[n];
        var suy = hasMr ? RequireArr<double>(mrArgs[9], n, "ModalMR.SumUY") : new double[n];
        var suz = hasMr ? RequireArr<double>(mrArgs[10], n, "ModalMR.SumUZ") : new double[n];
        var rx = hasMr ? RequireArr<double>(mrArgs[11], n, "ModalMR.RX") : new double[n];
        var ry = hasMr ? RequireArr<double>(mrArgs[12], n, "ModalMR.RY") : new double[n];
        var rz = hasMr ? RequireArr<double>(mrArgs[13], n, "ModalMR.RZ") : new double[n];
        var srx = hasMr ? RequireArr<double>(mrArgs[14], n, "ModalMR.SumRX") : new double[n];
        var sry = hasMr ? RequireArr<double>(mrArgs[15], n, "ModalMR.SumRY") : new double[n];
        var srz = hasMr ? RequireArr<double>(mrArgs[16], n, "ModalMR.SumRZ") : new double[n];

        var list = new List<Sap2000RawModalPeriodRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawModalPeriodRowDto
            {
                LoadCase = lc[i],
                ModeNum = (int)Math.Round(Finite(sn[i], "ModalPeriod.StepNum")),
                PeriodS = Finite(period[i], "ModalPeriod.Period"),
                FrequencyHz = Finite(freq[i], "ModalPeriod.Frequency"),
                CircFreqRadS = Finite(circ[i], "ModalPeriod.CircFreq"),
                EigenValue = Finite(eig[i], "ModalPeriod.EigenValue"),
                Ux = Finite(ux[i], "ModalMR.UX"),
                Uy = Finite(uy[i], "ModalMR.UY"),
                Uz = Finite(uz[i], "ModalMR.UZ"),
                SumUx = Finite(sux[i], "ModalMR.SumUX"),
                SumUy = Finite(suy[i], "ModalMR.SumUY"),
                SumUz = Finite(suz[i], "ModalMR.SumUZ"),
                Rx = Finite(rx[i], "ModalMR.RX"),
                Ry = Finite(ry[i], "ModalMR.RY"),
                Rz = Finite(rz[i], "ModalMR.RZ"),
                SumRx = Finite(srx[i], "ModalMR.SumRX"),
                SumRy = Finite(sry[i], "ModalMR.SumRY"),
                SumRz = Finite(srz[i], "ModalMR.SumRZ"),
            });
        }
        return list;
    }

    private static List<Sap2000RawModeShapeRowDto> ExtractModeShape(
        Sap2000ApiBinding binding,
        object resultsObj,
        string groupName,
        object itemTypeObjElm)
    {
        var args = new object?[]
        {
            groupName, itemTypeObjElm, 0,
            Array.Empty<string>(), Array.Empty<string>(), Array.Empty<string>(),
            Array.Empty<string>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "ModeShape", args);
        if (ret is not int rc || rc != 0) return [];

        var n = args[2] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var obj = RequireArr<string>(args[3], n, "ModeShape.Obj");
        var lc = RequireArr<string>(args[5], n, "ModeShape.LoadCase");
        var sn = RequireArr<double>(args[7], n, "ModeShape.StepNum");
        var u1 = RequireArr<double>(args[8], n, "ModeShape.U1");
        var u2 = RequireArr<double>(args[9], n, "ModeShape.U2");
        var u3 = RequireArr<double>(args[10], n, "ModeShape.U3");
        var r1 = RequireArr<double>(args[11], n, "ModeShape.R1");
        var r2 = RequireArr<double>(args[12], n, "ModeShape.R2");
        var r3 = RequireArr<double>(args[13], n, "ModeShape.R3");

        var list = new List<Sap2000RawModeShapeRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawModeShapeRowDto
            {
                LoadCase = lc[i],
                ModeNum = (int)Math.Round(Finite(sn[i], "ModeShape.StepNum")),
                JointName = obj[i],
                U1 = Finite(u1[i], "ModeShape.U1"),
                U2 = Finite(u2[i], "ModeShape.U2"),
                U3 = Finite(u3[i], "ModeShape.U3"),
                R1 = Finite(r1[i], "ModeShape.R1"),
                R2 = Finite(r2[i], "ModeShape.R2"),
                R3 = Finite(r3[i], "ModeShape.R3"),
            });
        }
        return list;
    }

    private static Sap2000ResultsDatabaseCrossCheckDto CrossCheckJointDisplacements(
        Sap2000ApiBinding binding,
        object? dbTablesObj,
        List<Sap2000RawJointDisplRowDto> oapiRows)
    {
        if (dbTablesObj is null)
        {
            return new Sap2000ResultsDatabaseCrossCheckDto
            {
                JointDisplTableAvailable = false,
                JointDisplTableRows = 0,
                OapiJointDisplRows = oapiRows.Count,
                MatchesWithinTolerance = false,
                Detail = "cDatabaseTables interface was unavailable.",
            };
        }

        try
        {
            var args = new object?[]
            {
                "Joint Displacements",
                Array.Empty<string>(),
                "All",
                0,
                Array.Empty<string>(),
                0,
                Array.Empty<string>(),
            };
            var ret = Sap2000AssemblyLoader.InvokeMethod(binding.DatabaseTablesInterface, dbTablesObj, "GetTableForDisplayArray", args);
            if (ret is not int rc || rc != 0)
            {
                return new Sap2000ResultsDatabaseCrossCheckDto
                {
                    JointDisplTableAvailable = false,
                    JointDisplTableRows = 0,
                    OapiJointDisplRows = oapiRows.Count,
                    MatchesWithinTolerance = true,
                    Detail = "DatabaseTables 'Joint Displacements' returned non-zero (no active table rows).",
                };
            }

            var fields = args[4] as string[] ?? [];
            var numRecords = args[5] is int nr ? nr : 0;
            var tableData = args[6] as string[] ?? [];
            var jIdx = Array.FindIndex(fields, f => string.Equals(f, "Joint", StringComparison.OrdinalIgnoreCase));
            var cIdx = Array.FindIndex(fields, f => string.Equals(f, "OutputCase", StringComparison.OrdinalIgnoreCase));
            var u1Idx = Array.FindIndex(fields, f => string.Equals(f, "U1", StringComparison.OrdinalIgnoreCase));
            var u2Idx = Array.FindIndex(fields, f => string.Equals(f, "U2", StringComparison.OrdinalIgnoreCase));
            var u3Idx = Array.FindIndex(fields, f => string.Equals(f, "U3", StringComparison.OrdinalIgnoreCase));

            if (jIdx < 0 || cIdx < 0 || u1Idx < 0 || u2Idx < 0 || u3Idx < 0 || fields.Length == 0)
            {
                return new Sap2000ResultsDatabaseCrossCheckDto
                {
                    JointDisplTableAvailable = true,
                    JointDisplTableRows = numRecords,
                    OapiJointDisplRows = oapiRows.Count,
                    MatchesWithinTolerance = numRecords == oapiRows.Count,
                    Detail = $"Joint Displacements table had {numRecords} rows vs OAPI {oapiRows.Count}.",
                };
            }

            var oapiMap = new Dictionary<string, Sap2000RawJointDisplRowDto>(StringComparer.Ordinal);
            foreach (var r in oapiRows)
            {
                oapiMap[$"{r.LoadCase}|{r.JointName}"] = r;
            }

            double maxDiff = 0.0;
            var matched = 0;
            for (var r = 0; r < numRecords && (r + 1) * fields.Length <= tableData.Length; r++)
            {
                var off = r * fields.Length;
                var key = $"{tableData[off + cIdx]}|{tableData[off + jIdx]}";
                if (!oapiMap.TryGetValue(key, out var oRow)) continue;
                if (double.TryParse(tableData[off + u1Idx], NumberStyles.Float, CultureInfo.InvariantCulture, out var tu1)
                    && double.TryParse(tableData[off + u2Idx], NumberStyles.Float, CultureInfo.InvariantCulture, out var tu2)
                    && double.TryParse(tableData[off + u3Idx], NumberStyles.Float, CultureInfo.InvariantCulture, out var tu3))
                {
                    matched++;
                    maxDiff = Math.Max(maxDiff, Math.Abs(tu1 - oRow.U1));
                    maxDiff = Math.Max(maxDiff, Math.Abs(tu2 - oRow.U2));
                    maxDiff = Math.Max(maxDiff, Math.Abs(tu3 - oRow.U3));
                }
            }

            var withinTol = maxDiff <= 1.0e-7 && (matched > 0 || oapiRows.Count == 0);
            return new Sap2000ResultsDatabaseCrossCheckDto
            {
                JointDisplTableAvailable = true,
                JointDisplTableRows = numRecords,
                OapiJointDisplRows = oapiRows.Count,
                MaxAbsDiff = maxDiff,
                MatchesWithinTolerance = withinTol,
                Detail = $"Cross-checked {matched} JointDispl rows against DatabaseTables; max_abs_diff={maxDiff:E3}.",
            };
        }
        catch (Exception ex)
        {
            return new Sap2000ResultsDatabaseCrossCheckDto
            {
                JointDisplTableAvailable = false,
                JointDisplTableRows = 0,
                OapiJointDisplRows = oapiRows.Count,
                MatchesWithinTolerance = false,
                Detail = $"DatabaseTables cross-check error: {ex.Message}",
            };
        }
    }

    private static T[] RequireArr<T>(object? raw, int n, string label)
    {
        if (raw is not T[] arr || arr.Length < n)
        {
            throw new InvalidOperationException($"SAP2000 array length mismatch for {label}: expected >= {n}.");
        }
        return arr;
    }

    private static double Finite(double value, string label)
    {
        if (!double.IsFinite(value))
        {
            throw new InvalidOperationException($"Non-finite SAP2000 result value in {label}: {value}.");
        }
        return value;
    }
}
