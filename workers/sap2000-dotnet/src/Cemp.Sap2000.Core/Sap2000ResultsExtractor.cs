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
        fullModelPath = Sap2000LogParser.NormalizeModelPath(fullModelPath);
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
        object? pointObj = null;
        object? groupDefObj = null;
        object? sourceMassObj = null;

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
            pointObj = binding.SapModelInterface.GetProperty("PointObj")?.GetValue(sapModel);
            groupDefObj = binding.SapModelInterface.GetProperty("GroupDef")?.GetValue(sapModel);
            sourceMassObj = binding.SapModelInterface.GetProperty("SourceMass")?.GetValue(sapModel);

            var detailLevel = NormalizeDetailLevel(request.DetailLevel);
            var caseStatuses = Sap2000AnalysisRunner.ReadCaseStatuses(binding, analyzeObj);
            var finishedCases = caseStatuses.Where(s => s.StatusCode == 4).Select(s => s.CaseName).ToList();
            var availableCombos = GetComboNames(binding, comboObj);

            var selectedCases = (request.LoadCases is { Count: > 0 })
                ? request.LoadCases.Where(c => !string.IsNullOrWhiteSpace(c)).Select(c => c.Trim()).Distinct(StringComparer.Ordinal).ToList()
                : (request.LoadCombos is { Count: > 0 } ? [] : finishedCases);

            var selectedCombos = (request.LoadCombos is { Count: > 0 })
                ? request.LoadCombos.Where(c => !string.IsNullOrWhiteSpace(c)).Select(c => c.Trim()).Distinct(StringComparer.Ordinal).ToList()
                : [];

            var logSummary = Sap2000LogParser.ParseLogFile(fullModelPath);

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
                    DetailLevel = detailLevel,
                    LogSummary = logSummary,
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
            var additional = ReadAdditionalCases(binding, sapModel, resultsObj, presentUnits);
            var frameForceRows = request.IncludeElementForces
                ? ExtractFrameForce(binding, resultsObj, targetGroup, itemTypeGroupAll)
                : [];
            var areaForceRows = request.IncludeElementForces
                ? ExtractAreaForceShell(binding, resultsObj, targetGroup, itemTypeGroupAll)
                : [];
            var linkForceRows = request.IncludeElementForces
                ? ExtractLinkForce(binding, resultsObj, targetGroup, itemTypeGroupAll)
                : [];
            var modalPeriodRows = ExtractModalPeriodsAndMassRatios(binding, resultsObj, dbTablesObj);
            var modeShapeRows = (request.IncludeModeShapes && detailLevel == "full")
                ? ExtractModeShape(binding, resultsObj, targetGroup, itemTypeGroupAll)
                : [];

            var crossCheck = request.IncludeDatabaseTablesCrossCheck
                ? CrossCheckJointDisplacements(binding, dbTablesObj, jointDisplRows)
                : null;

            var (forceToN, lengthToM) = Sap2000SummaryBuilder.GetSiFactors(presentUnits);
            var (jointCoordsM, addedMassKg, massCom) = ReadJointCoordsAndAddedMass(binding, pointObj, forceToN, lengthToM);
            var jointTowers = ResolveJointTowers(binding, groupDefObj, pointObj, request.TowerDefinitions);
            var massSources = ReadMassSourcesSafe(binding, sourceMassObj);
            var assembledMassKg = TryReadAssembledMassFromDbTables(binding, dbTablesObj, presentUnits);
            Sap2000MassSummaryDto? massSummary = (assembledMassKg.HasValue || addedMassKg > 0.0)
                ? new Sap2000MassSummaryDto
                {
                    TotalStructureMassKg = Math.Max(0.0, (assembledMassKg ?? addedMassKg) - addedMassKg),
                    TotalAddedNodalMassKg = addedMassKg,
                    TotalMassKg = assembledMassKg ?? addedMassKg,
                    CenterOfMassM = massCom,
                    Source = assembledMassKg.HasValue ? "DatabaseTables:Assembled Joint Masses + PointObj.GetMass" : "PointObj.GetMass",
                }
                : null;

            var omittedSections = request.IncludeElementForces
                ? new List<string>()
                : new List<string> { "frame_forces", "area_forces", "link_forces", "critical_element_envelopes" };

            var rowCounts = new Dictionary<string, int>(StringComparer.Ordinal)
            {
                ["joint_displ_rows"] = jointDisplRows.Count,
                ["joint_acc_abs_rows"] = jointAccAbsRows.Count,
                ["joint_react_rows"] = jointReactRows.Count,
                ["base_react_rows"] = baseReactRows.Count,
                ["frame_force_rows"] = frameForceRows.Count,
                ["area_force_rows"] = areaForceRows.Count,
                ["link_force_rows"] = linkForceRows.Count,
                ["modal_period_rows"] = modalPeriodRows.Count,
                ["buckling_factors"] = additional.Factors.Count,
                ["generalized_displacements"] = additional.Displacements.Count,
                ["mode_shape_rows"] = modeShapeRows.Count,
            };

            // Stream full raw results to disk when requested OR when total rows exceed ~32 MiB IPC safety budget
            // (typical ~220 bytes/row * rowCount; R06 143 MB raw JSON is ~600k+ rows).
            const long AutoOffloadRowByteEstimate = 240;
            const long AutoOffloadThresholdBytes = 32L * 1024L * 1024L;
            long estimatedRawBytes = rowCounts.Values.Sum(c => (long)c) * AutoOffloadRowByteEstimate;
            bool shouldWriteRawFile = !string.IsNullOrWhiteSpace(request.RawOutputPath)
                || (detailLevel == "full" && estimatedRawBytes > AutoOffloadThresholdBytes);

            Sap2000RawOutputFileRefDto? rawOutputFile = null;
            if (shouldWriteRawFile)
            {
                var targetRawPath = !string.IsNullOrWhiteSpace(request.RawOutputPath)
                    ? Sap2000LogParser.NormalizeModelPath(request.RawOutputPath)
                    : Path.Combine(
                        Path.GetDirectoryName(fullModelPath) ?? Directory.GetCurrentDirectory(),
                        $"{Path.GetFileNameWithoutExtension(fullModelPath)}.results_raw.json");
                var rawPayload = new
                {
                    model_file = fullModelPath,
                    present_eunits_code = presentUnits,
                    program_version = programVersion,
                    oapi_version = oapiVersion,
                    include_element_forces = request.IncludeElementForces,
                    omitted_sections = omittedSections,
                    joint_displ_rows = jointDisplRows,
                    joint_react_rows = jointReactRows,
                    base_react_rows = baseReactRows,
                    frame_force_rows = frameForceRows,
                    area_force_rows = areaForceRows,
                    link_force_rows = linkForceRows,
                    modal_period_rows = modalPeriodRows,
                    additional_case_results = additional,
                    mode_shape_rows = modeShapeRows,
                    joint_acc_abs_rows = jointAccAbsRows,
                };
                rawOutputFile = Sap2000SummaryBuilder.WriteRawJsonAtomically(targetRawPath, rawPayload, rowCounts);
            }

            var analysisSummary = Sap2000SummaryBuilder.Build(
                fullModelPath,
                presentUnits,
                sdbShaCurrent,
                detailLevel,
                logSummary,
                caseStatuses,
                massSources,
                massSummary,
                jointCoordsM,
                jointTowers,
                jointDisplRows,
                jointAccAbsRows,
                jointReactRows,
                baseReactRows,
                frameForceRows,
                areaForceRows,
                linkForceRows,
                modalPeriodRows,
                request.TopCriticalCount,
                rawOutputFile,
                request.IncludeElementForces);

            bool omitHeavyRawArrays = detailLevel != "full" || rawOutputFile is not null;
            bool omitElementForceArrays = omitHeavyRawArrays || !request.IncludeElementForces;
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
                JointDisplRows = omitHeavyRawArrays ? null : jointDisplRows,
                JointReactRows = omitHeavyRawArrays ? null : jointReactRows,
                BaseReactRows = omitHeavyRawArrays ? null : baseReactRows,
                FrameForceRows = omitElementForceArrays ? null : frameForceRows,
                AreaForceRows = omitElementForceArrays ? null : areaForceRows,
                LinkForceRows = omitElementForceArrays ? null : linkForceRows,
                ModalPeriodRows = omitHeavyRawArrays ? null : modalPeriodRows,
                AdditionalCaseResults = omitHeavyRawArrays ? additional.Preview(64) : additional,
                ModeShapeRows = omitHeavyRawArrays ? null : modeShapeRows,
                JointAccAbsRows = omitHeavyRawArrays ? null : jointAccAbsRows,
                DatabaseTablesCrossCheck = crossCheck,
                DetailLevel = detailLevel,
                ElementForcesIncluded = request.IncludeElementForces,
                OmittedSections = omittedSections,
                LogSummary = logSummary,
                RawOutputFile = rawOutputFile,
                AnalysisSummary = analysisSummary,
            };
        }
        finally
        {
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(sourceMassObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(groupDefObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(pointObj);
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

    private static AdditionalCaseResults ReadAdditionalCases(
        Sap2000ApiBinding binding, object sapModel, object results, int units)
    {
        var data = new AdditionalCaseResults(units, [], [], []);
        // Results use the selection already established on this STA. Factors are dimensionless.
        try
        {
            object?[] args = [0, Array.Empty<string>(), Array.Empty<string>(), Array.Empty<double>(), Array.Empty<double>()];
            Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsInterface, results, "BucklingFactor", args);
            int n = (int)args[0]!;
            if (n < 0) throw new InvalidDataException();
            if (n > 0)
            {
                var cases = RequireArr<string>(args[1], n, "BucklingFactor.LoadCase");
                var steps = RequireArr<string>(args[2], n, "BucklingFactor.StepType");
                var numbers = RequireArr<double>(args[3], n, "BucklingFactor.StepNum");
                var factors = RequireArr<double>(args[4], n, "BucklingFactor.Factor");
                for (int i = 0; i < n; i++)
                {
                    if (!double.IsFinite(numbers[i]) || !double.IsFinite(factors[i]) || string.IsNullOrWhiteSpace(cases[i]))
                        throw new InvalidDataException();
                    data.Factors.Add(new(cases[i], steps[i], numbers[i], factors[i], null, null));
                }
            }
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            data.Factors.Clear();
            data.Unavailable.Add($"BucklingFactor: {ex.GetBaseException().GetType().Name}");
        }

        object? definitions = null;
        try
        {
            var property = binding.SapModelInterface.GetProperty("GDispl") ?? throw new MissingMemberException();
            definitions = property.GetValue(sapModel) ?? throw new MissingMemberException();
            object?[] list = [0, Array.Empty<string>()];
            Sap2000AssemblyLoader.InvokeIntReturn(property.PropertyType, definitions, "GetNameList", list);
            int count = (int)list[0]!;
            if (count < 0) throw new InvalidDataException();
            if (count == 0) return data;
            foreach (string name in RequireArr<string>(list[1], count, "GDispl.Name").Take(count).Distinct(StringComparer.Ordinal))
            {
                if (string.IsNullOrWhiteSpace(name)) throw new InvalidDataException();
                object?[] args = [name, 0, Array.Empty<string>(), Array.Empty<string>(), Array.Empty<string>(),
                    Array.Empty<double>(), Array.Empty<string>(), Array.Empty<double>()];
                Sap2000AssemblyLoader.InvokeIntReturn(binding.ResultsInterface, results, "GeneralizedDispl", args);
                int n = (int)args[1]!;
                if (n < 0) throw new InvalidDataException();
                if (n == 0) continue;
                var ids = RequireArr<string>(args[2], n, "GeneralizedDispl.GD");
                var cases = RequireArr<string>(args[3], n, "GeneralizedDispl.LoadCase");
                var steps = RequireArr<string>(args[4], n, "GeneralizedDispl.StepType");
                var numbers = RequireArr<double>(args[5], n, "GeneralizedDispl.StepNum");
                var types = RequireArr<string>(args[6], n, "GeneralizedDispl.DType");
                var values = RequireArr<double>(args[7], n, "GeneralizedDispl.Value");
                for (int i = 0; i < n; i++)
                {
                    if (!double.IsFinite(numbers[i]) || !double.IsFinite(values[i]) || ids[i] != name ||
                        string.IsNullOrWhiteSpace(cases[i]) || string.IsNullOrWhiteSpace(types[i]))
                        throw new InvalidDataException();
                    data.Displacements.Add(new(cases[i], steps[i], numbers[i], values[i], ids[i], types[i]));
                }
            }
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            data.Displacements.Clear();
            data.Unavailable.Add($"GeneralizedDispl: {ex.GetBaseException().GetType().Name}");
        }
        finally
        {
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(definitions);
        }
        return data;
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
                AreaName = obj[i] ?? ptElm[i] ?? string.Empty,
                PointElm = ptElm[i] ?? string.Empty,
                LoadCase = lc[i] ?? string.Empty,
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

    private static List<Sap2000RawLinkForceRowDto> ExtractLinkForce(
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
            Array.Empty<double>(), Array.Empty<double>(), Array.Empty<double>(),
        };
        var ret = Sap2000AssemblyLoader.InvokeMethod(binding.ResultsInterface, resultsObj, "LinkForce", args);
        if (ret is not int rc || rc != 0) return [];

        var n = args[2] is int cnt ? cnt : 0;
        if (n <= 0) return [];
        var obj = RequireArr<string>(args[3], n, "LinkForce.Obj");
        var pt = RequireArr<string>(args[5], n, "LinkForce.PointElm");
        var lc = RequireArr<string>(args[6], n, "LinkForce.LoadCase");
        var st = RequireArr<string>(args[7], n, "LinkForce.StepType");
        var sn = RequireArr<double>(args[8], n, "LinkForce.StepNum");
        var p = RequireArr<double>(args[9], n, "LinkForce.P");
        var v2 = RequireArr<double>(args[10], n, "LinkForce.V2");
        var v3 = RequireArr<double>(args[11], n, "LinkForce.V3");
        var t = RequireArr<double>(args[12], n, "LinkForce.T");
        var m2 = RequireArr<double>(args[13], n, "LinkForce.M2");
        var m3 = RequireArr<double>(args[14], n, "LinkForce.M3");

        var list = new List<Sap2000RawLinkForceRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            list.Add(new Sap2000RawLinkForceRowDto
            {
                LinkName = obj[i],
                PointElm = pt[i],
                LoadCase = lc[i],
                StepType = string.IsNullOrWhiteSpace(st[i]) ? null : st[i],
                StepNum = Finite(sn[i], "LinkForce.StepNum"),
                P = Finite(p[i], "LinkForce.P"),
                V2 = Finite(v2[i], "LinkForce.V2"),
                V3 = Finite(v3[i], "LinkForce.V3"),
                T = Finite(t[i], "LinkForce.T"),
                M2 = Finite(m2[i], "LinkForce.M2"),
                M3 = Finite(m3[i], "LinkForce.M3"),
            });
        }
        return list;
    }

    private static List<Sap2000RawModalPeriodRowDto> ExtractModalPeriodsAndMassRatios(
        Sap2000ApiBinding binding,
        object resultsObj,
        object? dbTablesObj)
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

        var mrMap = new Dictionary<(string Case, int Mode), double[]>();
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
        if (mrRet is int mrRc && mrRc == 0 && mrArgs[0] is int mrN && mrN > 0)
        {
            var mrLc = RequireArr<string>(mrArgs[1], mrN, "ModalMR.LoadCase");
            var mrSn = RequireArr<double>(mrArgs[3], mrN, "ModalMR.StepNum");
            var ux = RequireArr<double>(mrArgs[5], mrN, "ModalMR.UX");
            var uy = RequireArr<double>(mrArgs[6], mrN, "ModalMR.UY");
            var uz = RequireArr<double>(mrArgs[7], mrN, "ModalMR.UZ");
            var sux = RequireArr<double>(mrArgs[8], mrN, "ModalMR.SumUX");
            var suy = RequireArr<double>(mrArgs[9], mrN, "ModalMR.SumUY");
            var suz = RequireArr<double>(mrArgs[10], mrN, "ModalMR.SumUZ");
            var rx = RequireArr<double>(mrArgs[11], mrN, "ModalMR.RX");
            var ry = RequireArr<double>(mrArgs[12], mrN, "ModalMR.RY");
            var rz = RequireArr<double>(mrArgs[13], mrN, "ModalMR.RZ");
            var srx = RequireArr<double>(mrArgs[14], mrN, "ModalMR.SumRX");
            var sry = RequireArr<double>(mrArgs[15], mrN, "ModalMR.SumRY");
            var srz = RequireArr<double>(mrArgs[16], mrN, "ModalMR.SumRZ");
            for (var i = 0; i < mrN; i++)
            {
                var modeNum = (int)Math.Round(Finite(mrSn[i], "ModalMR.StepNum"));
                mrMap[(mrLc[i], modeNum)] =
                [
                    Finite(ux[i], "ModalMR.UX"), Finite(uy[i], "ModalMR.UY"), Finite(uz[i], "ModalMR.UZ"),
                    Finite(sux[i], "ModalMR.SumUX"), Finite(suy[i], "ModalMR.SumUY"), Finite(suz[i], "ModalMR.SumUZ"),
                    Finite(rx[i], "ModalMR.RX"), Finite(ry[i], "ModalMR.RY"), Finite(rz[i], "ModalMR.RZ"),
                    Finite(srx[i], "ModalMR.SumRX"), Finite(sry[i], "ModalMR.SumRY"), Finite(srz[i], "ModalMR.SumRZ"),
                ];
            }
        }

        // DatabaseTables fallback if OAPI ModalParticipatingMassRatios returned no populated ratios
        if ((mrMap.Count == 0 || mrMap.Values.All(v => Math.Abs(v[0]) < 1e-12 && Math.Abs(v[1]) < 1e-12 && Math.Abs(v[8]) < 1e-12))
            && dbTablesObj is not null)
        {
            TryPopulateModalMassRatiosFromDbTables(binding, dbTablesObj, mrMap);
        }

        var list = new List<Sap2000RawModalPeriodRowDto>(n);
        for (var i = 0; i < n; i++)
        {
            var modeNum = (int)Math.Round(Finite(sn[i], "ModalPeriod.StepNum"));
            var vec = mrMap.TryGetValue((lc[i], modeNum), out var found) ? found : new double[12];
            list.Add(new Sap2000RawModalPeriodRowDto
            {
                LoadCase = lc[i],
                ModeNum = modeNum,
                PeriodS = Finite(period[i], "ModalPeriod.Period"),
                FrequencyHz = Finite(freq[i], "ModalPeriod.Frequency"),
                CircFreqRadS = Finite(circ[i], "ModalPeriod.CircFreq"),
                EigenValue = Finite(eig[i], "ModalPeriod.EigenValue"),
                Ux = vec[0],
                Uy = vec[1],
                Uz = vec[2],
                SumUx = vec[3],
                SumUy = vec[4],
                SumUz = vec[5],
                Rx = vec[6],
                Ry = vec[7],
                Rz = vec[8],
                SumRx = vec[9],
                SumRy = vec[10],
                SumRz = vec[11],
            });
        }
        return list;
    }

    private static string NormalizeDetailLevel(string? raw)
    {
        return (raw ?? "full").Trim().ToLowerInvariant() switch
        {
            "summary" => "summary",
            "envelope" => "envelope",
            "full" or "" => "full",
            var other => throw new Sap2000BlockedException(
                "SAP2000_INVALID_DETAIL_LEVEL",
                $"Unsupported detail_level '{other}'; expected summary | envelope | full."),
        };
    }

    private static void TryPopulateModalMassRatiosFromDbTables(
        Sap2000ApiBinding binding,
        object dbTablesObj,
        Dictionary<(string Case, int Mode), double[]> mrMap)
    {
        try
        {
            var args = new object?[]
            {
                "Modal Participating Mass Ratios",
                Array.Empty<string>(), "All", 0,
                Array.Empty<string>(), 0, Array.Empty<string>(),
            };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.DatabaseTablesInterface, dbTablesObj, "GetTableForDisplayArray", args) is not int rc || rc != 0)
                return;
            var fields = args[4] as string[] ?? [];
            var numRec = args[5] is int nr ? nr : 0;
            var data = args[6] as string[] ?? [];
            if (fields.Length == 0 || numRec <= 0 || data.Length < numRec * fields.Length) return;

            int Idx(string col) => Array.FindIndex(fields, f => string.Equals(f, col, StringComparison.OrdinalIgnoreCase));
            var cIdx = Idx("OutputCase");
            var mIdx = Idx("StepNum");
            var cols = new[] { "UX", "UY", "UZ", "SumUX", "SumUY", "SumUZ", "RX", "RY", "RZ", "SumRX", "SumRY", "SumRZ" }.Select(Idx).ToArray();
            if (cIdx < 0 || mIdx < 0 || cols[0] < 0 || cols[1] < 0) return;

            for (var r = 0; r < numRec; r++)
            {
                var off = r * fields.Length;
                if (!double.TryParse(data[off + mIdx], NumberStyles.Float, CultureInfo.InvariantCulture, out var md)) continue;
                var vec = new double[12];
                for (var k = 0; k < 12; k++)
                {
                    if (cols[k] >= 0 && double.TryParse(data[off + cols[k]], NumberStyles.Float, CultureInfo.InvariantCulture, out var val))
                    {
                        vec[k] = val;
                    }
                }
                mrMap[(data[off + cIdx], (int)Math.Round(md))] = vec;
            }
        }
        catch
        {
            // Advisory fallback; primary values remain from ModalParticipatingMassRatios.
        }
    }

    private static (Dictionary<string, double[]> CoordsM, double AddedMassKg, double[]? ComM) ReadJointCoordsAndAddedMass(
        Sap2000ApiBinding binding,
        object? pointObj,
        double forceToN,
        double lengthToM)
    {
        var coords = new Dictionary<string, double[]>(StringComparer.Ordinal);
        double addedMass = 0.0;
        double mxSum = 0.0, mySum = 0.0, mzSum = 0.0;
        if (pointObj is null) return (coords, 0.0, null);

        // Translational mass from PointObj.GetMass is in present force × s² / length.
        var massToKg = forceToN / lengthToM;

        var nameArgs = new object?[] { 0, Array.Empty<string>() };
        if (Sap2000AssemblyLoader.InvokeMethod(binding.PointObjInterface, pointObj, "GetNameList", nameArgs) is not int rc || rc != 0)
            return (coords, 0.0, null);
        var count = nameArgs[0] is int cnt ? cnt : 0;
        var names = nameArgs[1] as string[] ?? [];
        for (var i = 0; i < count && i < names.Length; i++)
        {
            var jn = names[i];
            var ca = new object?[] { jn, 0.0, 0.0, 0.0, "GLOBAL" };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.PointObjInterface, pointObj, "GetCoordCartesian", ca) is int crc && crc == 0)
            {
                var x = Convert.ToDouble(ca[1], CultureInfo.InvariantCulture) * lengthToM;
                var y = Convert.ToDouble(ca[2], CultureInfo.InvariantCulture) * lengthToM;
                var z = Convert.ToDouble(ca[3], CultureInfo.InvariantCulture) * lengthToM;
                coords[jn] = [x, y, z];

                var ma = new object?[] { jn, new double[6] };
                if (Sap2000AssemblyLoader.InvokeMethod(binding.PointObjInterface, pointObj, "GetMass", ma) is int mrc && mrc == 0 && ma[1] is double[] mArr && mArr.Length >= 3)
                {
                    var mAvg = (mArr[0] + mArr[1]) * 0.5 * massToKg;
                    if (mAvg > 0.0)
                    {
                        addedMass += mAvg;
                        mxSum += mAvg * x;
                        mySum += mAvg * y;
                        mzSum += mAvg * z;
                    }
                }
            }
        }
        double[]? com = addedMass > 1.0e-12 ? [mxSum / addedMass, mySum / addedMass, mzSum / addedMass] : null;
        return (coords, addedMass, com);
    }

    private static Dictionary<string, string> ResolveJointTowers(
        Sap2000ApiBinding binding,
        object? groupDefObj,
        object? pointObj,
        List<Sap2000TowerEnvelopeSpecDto>? towerDefs)
    {
        var map = new Dictionary<string, string>(StringComparer.Ordinal);
        if (towerDefs is null || towerDefs.Count == 0) return map;

        foreach (var td in towerDefs)
        {
            foreach (var jn in td.JointNames)
            {
                map[jn] = td.Tower;
            }
            if (!string.IsNullOrWhiteSpace(td.GroupName) && groupDefObj is not null)
            {
                try
                {
                    var groupDefType = binding.SapModelInterface.Assembly.GetType("SAP2000v1.cGroup");
                    if (groupDefType is not null)
                    {
                        var args = new object?[] { td.GroupName, 0, Array.Empty<int>(), Array.Empty<string>() };
                        if (Sap2000AssemblyLoader.InvokeMethod(groupDefType, groupDefObj, "GetAssignments", args) is int rc && rc == 0)
                        {
                            var n = args[1] is int cnt ? cnt : 0;
                            var oTypes = args[2] as int[] ?? [];
                            var oNames = args[3] as string[] ?? [];
                            for (var i = 0; i < n && i < oTypes.Length && i < oNames.Length; i++)
                            {
                                if (oTypes[i] == 1) // 1 = Point Object
                                {
                                    map[oNames[i]] = td.Tower;
                                }
                            }
                        }
                    }
                }
                catch
                {
                    // Explicit JointNames fallback remains active.
                }
            }
        }
        return map;
    }

    private static List<Sap2000MassSourceDto> ReadMassSourcesSafe(Sap2000ApiBinding binding, object? sourceMassObj)
    {
        var list = new List<Sap2000MassSourceDto>();
        if (sourceMassObj is null) return list;
        try
        {
            var nlArgs = new object?[] { 0, Array.Empty<string>() };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.MassSourceInterface, sourceMassObj, "GetNameList", nlArgs) is not int rc || rc != 0)
                return list;
            var n = nlArgs[0] is int cnt ? cnt : 0;
            var names = nlArgs[1] as string[] ?? [];
            for (var i = 0; i < n && i < names.Length; i++)
            {
                var args = new object?[] { names[i], false, false, false, false, 0, Array.Empty<string>(), Array.Empty<double>() };
                if (Sap2000AssemblyLoader.InvokeMethod(binding.MassSourceInterface, sourceMassObj, "GetMassSource", args) is int gRc && gRc == 0)
                {
                    var nl = args[5] is int c ? c : 0;
                    var pats = args[6] as string[] ?? [];
                    var sfs = args[7] as double[] ?? [];
                    var loads = new List<Sap2000MassSourceLoadDto>();
                    for (var k = 0; k < nl && k < pats.Length && k < sfs.Length; k++)
                    {
                        loads.Add(new Sap2000MassSourceLoadDto { LoadPattern = pats[k], ScaleFactor = sfs[k] });
                    }
                    list.Add(new Sap2000MassSourceDto
                    {
                        Name = names[i],
                        MassFromElements = args[1] is bool b1 && b1,
                        MassFromMasses = args[2] is bool b2 && b2,
                        MassFromLoads = args[3] is bool b3 && b3,
                        IsDefault = args[4] is bool b4 && b4,
                        Loads = loads,
                    });
                }
            }
        }
        catch
        {
            // Non-fatal in results extraction.
        }
        return list;
    }

    private static double? TryReadAssembledMassFromDbTables(Sap2000ApiBinding binding, object? dbTablesObj, int presentEUnits)
    {
        if (dbTablesObj is null) return null;
        try
        {
            var args = new object?[]
            {
                "Assembled Joint Masses",
                Array.Empty<string>(), "All", 0,
                Array.Empty<string>(), 0, Array.Empty<string>(),
            };
            if (Sap2000AssemblyLoader.InvokeMethod(binding.DatabaseTablesInterface, dbTablesObj, "GetTableForDisplayArray", args) is not int rc || rc != 0)
                return null;
            var fields = args[4] as string[] ?? [];
            var numRec = args[5] is int nr ? nr : 0;
            var data = args[6] as string[] ?? [];
            var u1Idx = Array.FindIndex(fields, f => string.Equals(f, "U1", StringComparison.OrdinalIgnoreCase));
            if (fields.Length == 0 || numRec <= 0 || u1Idx < 0) return null;
            var (forceToN, lengthToM) = Sap2000SummaryBuilder.GetSiFactors(presentEUnits);
            var massToKg = forceToN / lengthToM;
            double totalKg = 0.0;
            for (var r = 0; r < numRec && (r + 1) * fields.Length <= data.Length; r++)
            {
                if (double.TryParse(data[r * fields.Length + u1Idx], NumberStyles.Float, CultureInfo.InvariantCulture, out var m))
                {
                    totalKg += m * massToKg;
                }
            }
            return totalKg > 0.0 ? totalKg : null;
        }
        catch
        {
            return null;
        }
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
