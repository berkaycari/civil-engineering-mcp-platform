using System.Globalization;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

/// <summary>
/// Controlled, non-idempotent SAP2000 solver runner, previewer, and reconciler.
/// Must execute exclusively on the persistent STA COM thread.
/// </summary>
internal static class Sap2000AnalysisRunner
{
    public static string MapCaseStatusLabel(int code) => code switch
    {
        1 => "NotRun",
        2 => "CouldNotStart",
        3 => "NotFinished",
        4 => "Finished",
        _ => $"Unknown({code})",
    };

    public static List<Sap2000CaseStatusDto> ReadCaseStatuses(Sap2000ApiBinding binding, object analyzeObj)
    {
        var runFlags = new Dictionary<string, bool>(StringComparer.Ordinal);
        var rfArgs = new object?[] { 0, Array.Empty<string>(), Array.Empty<bool>() };
        if (Sap2000AssemblyLoader.InvokeMethod(binding.AnalyzeInterface, analyzeObj, "GetRunCaseFlag", rfArgs) is int rfRc && rfRc == 0)
        {
            var n = rfArgs[0] is int cnt ? cnt : 0;
            var names = rfArgs[1] as string[] ?? [];
            var flags = rfArgs[2] as bool[] ?? [];
            for (var i = 0; i < n && i < names.Length && i < flags.Length; i++)
            {
                runFlags[names[i]] = flags[i];
            }
        }

        var list = new List<Sap2000CaseStatusDto>();
        var csArgs = new object?[] { 0, Array.Empty<string>(), Array.Empty<int>() };
        if (Sap2000AssemblyLoader.InvokeMethod(binding.AnalyzeInterface, analyzeObj, "GetCaseStatus", csArgs) is int csRc && csRc == 0)
        {
            var n = csArgs[0] is int cnt ? cnt : 0;
            var names = csArgs[1] as string[] ?? [];
            var codes = csArgs[2] as int[] ?? [];
            for (var i = 0; i < n && i < names.Length && i < codes.Length; i++)
            {
                runFlags.TryGetValue(names[i], out var runFlag);
                list.Add(new Sap2000CaseStatusDto
                {
                    CaseName = names[i],
                    StatusCode = codes[i],
                    StatusLabel = MapCaseStatusLabel(codes[i]),
                    RunFlag = runFlag,
                });
            }
        }
        return list;
    }

    public static Sap2000SolverOptionDto? ReadSolverOption(Sap2000ApiBinding binding, object analyzeObj)
    {
        var args = new object?[] { 0, 0, 0, 0, 0, "" };
        if (Sap2000AssemblyLoader.InvokeMethod(binding.AnalyzeInterface, analyzeObj, "GetSolverOption_3", args) is int rc && rc == 0)
        {
            return new Sap2000SolverOptionDto
            {
                SolverType = Convert.ToInt32(args[0], CultureInfo.InvariantCulture),
                SolverProcessType = Convert.ToInt32(args[1], CultureInfo.InvariantCulture),
                NumberParallelRuns = Convert.ToInt32(args[2], CultureInfo.InvariantCulture),
                NumberAnalysisThreads = Convert.ToInt32(args[4], CultureInfo.InvariantCulture),
                StiffCase = string.IsNullOrWhiteSpace(args[5] as string) ? null : (args[5] as string)?.Trim(),
            };
        }
        return null;
    }

    public static Sap2000AnalysisResponse Execute(
        Sap2000ApiBinding binding,
        object sapModel,
        object? fileObj,
        Sap2000AnalysisRequest request,
        string fullModelPath,
        string? sdbShaBefore,
        string? programVersion,
        double? oapiVersion,
        Sap2000SessionOwnership ownership)
    {
        fullModelPath = Sap2000LogParser.NormalizeModelPath(fullModelPath);
        object? analyzeObj = null;
        object? loadCasesObj = null;
        try
        {
            analyzeObj = binding.SapModelInterface.GetProperty("Analyze")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.Analyze returned null.");
            loadCasesObj = binding.SapModelInterface.GetProperty("LoadCases")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.LoadCases returned null.");

            var availableCases = GetAllLoadCaseNames(binding, loadCasesObj);
            var targetCases = (request.LoadCases is { Count: > 0 })
                ? request.LoadCases.Where(c => !string.IsNullOrWhiteSpace(c)).Select(c => c.Trim()).Distinct(StringComparer.Ordinal).ToList()
                : [];

            foreach (var tc in targetCases)
            {
                if (!availableCases.Contains(tc, StringComparer.Ordinal))
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_LOAD_CASE_NOT_FOUND",
                        $"Target load case '{tc}' does not exist in model '{fullModelPath}'. Available: [{string.Join(", ", availableCases)}].");
                }
            }

            var isLocked = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetModelIsLocked") is bool lk && lk;
            var solverOption = ReadSolverOption(binding, analyzeObj);

            if (request.DryRun)
            {
                var previewStatuses = ReadCaseStatuses(binding, analyzeObj);
                var plannedCases = targetCases.Count > 0
                    ? targetCases
                    : previewStatuses.Where(c => c.RunFlag).Select(c => c.CaseName).ToList();
                var sdbShaAfterPreview = Sap2000ModelInspector.TryComputeFileSha256(
                    ownership == Sap2000SessionOwnership.CempLaunchedOwned ? fullModelPath : null);

                var logPreview = Sap2000LogParser.ParseLogFile(fullModelPath);
                return new Sap2000AnalysisResponse
                {
                    ModelFile = fullModelPath,
                    AnalysisStatus = "preview_ready",
                    CasesExecuted = plannedCases,
                    IsMockData = false,
                    VerificationLevel = "ApiSuccess",
                    CaseStatuses = previewStatuses,
                    IsLocked = isLocked,
                    SdbSha256Before = sdbShaBefore,
                    SdbSha256After = sdbShaAfterPreview,
                    SolverOption = solverOption,
                    ProgramVersion = programVersion,
                    OapiVersion = oapiVersion,
                    SessionOwnership = ownership.ToString(),
                    LogFile = logPreview?.LogFile,
                    LogSha256 = logPreview?.LogSha256,
                    LogSummary = logPreview,
                };
            }

            if (ownership != Sap2000SessionOwnership.CempLaunchedOwned)
            {
                throw new Sap2000BlockedException(
                    "SAP2000_OWNERSHIP_POLICY_BLOCKED",
                    "Live RunAnalysis is permitted only on CempLaunchedOwned isolated scratch .sdb sessions.");
            }

            if (isLocked)
            {
                if (!request.AllowUnlockBeforeRun)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_MODEL_LOCKED",
                        $"Model '{fullModelPath}' is already locked with existing analysis results; set allow_unlock_before_run=true to unlock and re-solve.");
                }
                Sap2000AssemblyLoader.InvokeIntReturn(binding.SapModelInterface, sapModel, "SetModelIsLocked", false);
            }

            if (targetCases.Count > 0)
            {
                Sap2000AssemblyLoader.InvokeIntReturn(binding.AnalyzeInterface, analyzeObj, "SetRunCaseFlag", "", false, true);
                foreach (var tc in targetCases)
                {
                    Sap2000AssemblyLoader.InvokeIntReturn(binding.AnalyzeInterface, analyzeObj, "SetRunCaseFlag", tc, true, false);
                }
            }
            else
            {
                var currentFlags = ReadCaseStatuses(binding, analyzeObj);
                targetCases = currentFlags.Where(c => c.RunFlag).Select(c => c.CaseName).ToList();
                if (targetCases.Count == 0)
                {
                    throw new Sap2000BlockedException(
                        "SAP2000_NO_CASES_SELECTED",
                        "No load cases are marked to run in the model and no load_cases list was supplied.");
                }
            }

            // SAP2000 requires the model to be saved before RunAnalysis() so solver result files persist alongside the .sdb.
            if (fileObj is null)
            {
                throw new InvalidOperationException("cSapModel.File is required before RunAnalysis.");
            }
            Sap2000AssemblyLoader.InvokeIntReturn(binding.FileInterface, fileObj, "Save", fullModelPath);

            Sap2000AssemblyLoader.InvokeIntReturn(binding.AnalyzeInterface, analyzeObj, "RunAnalysis");

            var postStatuses = ReadCaseStatuses(binding, analyzeObj);
            foreach (var tc in targetCases)
            {
                var st = postStatuses.FirstOrDefault(s => string.Equals(s.CaseName, tc, StringComparison.Ordinal));
                if (st is null || st.StatusCode != 4)
                {
                    var allSummary = string.Join(", ", postStatuses.Select(s => $"{s.CaseName}(run={s.RunFlag},status={s.StatusCode}:{s.StatusLabel})"));
                    var logPath = Path.ChangeExtension(fullModelPath, ".LOG");
                    var logSnippet = File.Exists(logPath)
                        ? string.Join(" | ", File.ReadLines(logPath).TakeLast(30))
                        : "no .LOG file";
                    throw new Sap2000BlockedException(
                        "SAP2000_SOLVER_CASE_INCOMPLETE",
                        $"Target case '{tc}' did not reach Finished (4); observed status={st?.StatusLabel ?? "Missing"} ({st?.StatusCode.ToString() ?? "null"}). All cases: [{allSummary}]. LOG: [{logSnippet}]");
                }
            }

            var postLocked = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetModelIsLocked") is bool lk2 && lk2;
            if (!postLocked)
            {
                throw new Sap2000BlockedException(
                    "SAP2000_MODEL_NOT_LOCKED_AFTER_SOLVE",
                    "SAP2000 RunAnalysis returned 0, but GetModelIsLocked() is false.");
            }

            // Persist the locked solved .sdb in place (empty filename = Save in-place without Save-As unlock).
            Sap2000AssemblyLoader.InvokeIntReturn(binding.FileInterface, fileObj, "Save", "");
            var postSaveLocked = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetModelIsLocked") is bool lk3 && lk3;
            if (!postSaveLocked)
            {
                throw new Sap2000BlockedException(
                    "SAP2000_MODEL_UNLOCKED_BY_SAVE",
                    $"SAP2000 File.Save('{fullModelPath}') unlocked the model!");
            }
            var sdbShaAfter = Sap2000ModelInspector.TryComputeFileSha256(fullModelPath);
            if (string.IsNullOrWhiteSpace(sdbShaAfter) || !File.Exists(fullModelPath))
            {
                throw new Sap2000BlockedException(
                    "SAP2000_SOLVED_FILE_UNVERIFIED",
                    $"Solved model file '{fullModelPath}' could not be verified on disk after File.Save().");
            }
            var logSummary = Sap2000LogParser.ParseLogFile(fullModelPath);

            return new Sap2000AnalysisResponse
            {
                ModelFile = fullModelPath,
                AnalysisStatus = "completed",
                CasesExecuted = targetCases,
                IsMockData = false,
                VerificationLevel = "ApiSuccess",
                CaseStatuses = postStatuses,
                IsLocked = postLocked,
                SdbSha256Before = sdbShaBefore,
                SdbSha256After = sdbShaAfter,
                SolverOption = solverOption,
                ProgramVersion = programVersion,
                OapiVersion = oapiVersion,
                SessionOwnership = ownership.ToString(),
                LogFile = logSummary?.LogFile,
                LogSha256 = logSummary?.LogSha256,
                LogSummary = logSummary,
            };
        }
        finally
        {
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(loadCasesObj);
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(analyzeObj);
        }
    }

    public static Sap2000AnalysisReconcileResponse Reconcile(
        Sap2000ApiBinding binding,
        object sapModel,
        Sap2000AnalysisReconcileRequest request,
        string fullModelPath,
        string? sdbShaCurrent)
    {
        fullModelPath = Sap2000LogParser.NormalizeModelPath(fullModelPath);
        object? analyzeObj = null;
        try
        {
            analyzeObj = binding.SapModelInterface.GetProperty("Analyze")?.GetValue(sapModel)
                ?? throw new InvalidOperationException("cSapModel.Analyze returned null.");

            var isLocked = Sap2000AssemblyLoader.InvokeMethod(binding.SapModelInterface, sapModel, "GetModelIsLocked") is bool lk && lk;
            var statuses = ReadCaseStatuses(binding, analyzeObj);

            var targets = (request.TargetCases is { Count: > 0 })
                ? request.TargetCases.Where(c => !string.IsNullOrWhiteSpace(c)).Select(c => c.Trim()).ToList()
                : statuses.Where(s => s.RunFlag).Select(s => s.CaseName).ToList();

            var allFinished = isLocked && targets.Count > 0 && targets.All(tc =>
                statuses.Any(s => string.Equals(s.CaseName, tc, StringComparison.Ordinal) && s.StatusCode == 4));

            var outcome = allFinished
                ? "COMPLETED_VERIFIED"
                : statuses.Any(s => s.StatusCode == 4)
                    ? "PARTIAL_OR_UNLOCKED"
                    : "NOT_RUN_OR_FAILED";

            return new Sap2000AnalysisReconcileResponse
            {
                ModelFile = Sap2000LogParser.NormalizeModelPath(fullModelPath),
                ReconciledOutcome = outcome,
                IsLocked = isLocked,
                AllTargetCasesFinished = allFinished,
                CaseStatuses = statuses,
                SdbSha256Current = sdbShaCurrent,
                Detail = $"Reconciled '{fullModelPath}': is_locked={isLocked}, outcome={outcome}, cases={statuses.Count}.",
                IsMockData = false,
                VerificationLevel = "ApiSuccess",
            };
        }
        finally
        {
            Sap2000AssemblyLoader.SafeFinalReleaseComObject(analyzeObj);
        }
    }

    private static string[] GetAllLoadCaseNames(Sap2000ApiBinding binding, object loadCasesObj)
    {
        var allCaseType = Enum.ToObject(binding.LoadCaseTypeEnum, 0);
        var args = new object?[] { 0, Array.Empty<string>(), allCaseType };
        if (Sap2000AssemblyLoader.InvokeMethod(binding.LoadCasesInterface, loadCasesObj, "GetNameList", args) is int rc && rc == 0)
        {
            var n = args[0] is int cnt ? cnt : 0;
            var arr = args[1] as string[] ?? [];
            return arr.Take(n).ToArray();
        }
        return [];
    }
}
