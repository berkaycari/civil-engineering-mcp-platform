using System.Globalization;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;
using Cemp.Sap2000.Contracts;

namespace Cemp.Sap2000.Core;

/// <summary>
/// Builds deterministic, UI-ready <see cref="Sap2000CompactAnalysisSummaryDto"/>
/// (<c>cemp.sap2000.analysis_summary.v1</c>) and streams large raw SAP2000 result
/// payloads atomically to disk so IPC never overflows the 64 MiB transport cap.
/// </summary>
internal static class Sap2000SummaryBuilder
{
    public const double StandardGravityMs2 = 9.80665;

    private static readonly JsonSerializerOptions RawJsonOptions = new()
    {
        WriteIndented = false,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    public static (double ForceToN, double LengthToM) GetSiFactors(int eunitsCode) => eunitsCode switch
    {
        1 => (4.4482216152605, 0.0254),        // lb_in_F
        2 => (4.4482216152605, 0.3048),        // lb_ft_F
        3 => (4448.2216152605, 0.0254),        // kip_in_F
        4 => (4448.2216152605, 0.3048),        // kip_ft_F
        5 => (1000.0, 0.001),                  // kN_mm_C
        6 => (1000.0, 1.0),                    // kN_m_C
        7 => (9806.65, 0.001),                 // kgf_mm_C
        8 => (9806.65, 1.0),                   // kgf_m_C
        9 => (1.0, 0.001),                     // N_mm_C
        10 => (1.0, 1.0),                      // N_m_C
        11 => (9806.65, 0.001),                 // Ton_mm_C
        12 => (9806.65, 1.0),                  // Ton_m_C
        13 => (1000.0, 0.01),                  // kN_cm_C
        14 => (9806.65, 0.01),                 // kgf_cm_C
        15 => (1.0, 0.01),                     // N_cm_C
        16 => (9806.65, 0.01),                 // Ton_cm_C
        _ => throw new InvalidOperationException($"Unsupported SAP2000 eUnits code '{eunitsCode}'."),
    };

    public static Sap2000RawOutputFileRefDto WriteRawJsonAtomically(
        string targetPath,
        object rawPayload,
        Dictionary<string, int> rowCounts)
    {
        var normalized = Sap2000LogParser.NormalizeModelPath(targetPath);
        var fullPath = Path.GetFullPath(normalized);
        var dir = Path.GetDirectoryName(fullPath);
        if (!string.IsNullOrWhiteSpace(dir))
        {
            Directory.CreateDirectory(dir);
        }

        var tmpPath = Path.Combine(
            dir ?? Directory.GetCurrentDirectory(),
            $".{Path.GetFileName(fullPath)}.tmp.{Guid.NewGuid():N}");

        try
        {
            long byteLength;
            string sha256Hex;
            using (var fs = new FileStream(tmpPath, FileMode.CreateNew, FileAccess.Write, FileShare.None, 65536))
            using (var hasher = IncrementalHash.CreateHash(HashAlgorithmName.SHA256))
            using (var hashingStream = new HashingWriteStream(fs, hasher))
            {
                JsonSerializer.Serialize(hashingStream, rawPayload, RawJsonOptions);
                hashingStream.Flush();
                byteLength = hashingStream.BytesWritten;
                sha256Hex = Convert.ToHexString(hasher.GetHashAndReset()).ToLowerInvariant();
            }

            File.Move(tmpPath, fullPath, overwrite: true);
            return new Sap2000RawOutputFileRefDto
            {
                Path = Sap2000LogParser.NormalizeModelPath(fullPath),
                Sha256 = sha256Hex,
                ByteLength = checked((ulong)byteLength),
                RowCounts = rowCounts,
            };
        }
        finally
        {
            if (File.Exists(tmpPath))
            {
                try { File.Delete(tmpPath); } catch { /* best-effort cleanup */ }
            }
        }
    }

    public static Sap2000CompactAnalysisSummaryDto Build(
        string modelFile,
        int presentEUnitsCode,
        string? sdbSha256,
        string detailLevel,
        Sap2000LogSummaryDto? logSummary,
        List<Sap2000CaseStatusDto> caseStatuses,
        List<Sap2000MassSourceDto> massSources,
        Sap2000MassSummaryDto? massSummary,
        Dictionary<string, double[]> jointCoordsM,
        Dictionary<string, string> jointTowers,
        List<Sap2000RawJointDisplRowDto> jointDisplRows,
        List<Sap2000RawJointAccAbsRowDto> jointAccAbsRows,
        List<Sap2000RawJointReactRowDto> jointReactRows,
        List<Sap2000RawBaseReactRowDto> baseReactRows,
        List<Sap2000RawFrameForceRowDto> frameForceRows,
        List<Sap2000RawAreaForceShellRowDto> areaForceRows,
        List<Sap2000RawLinkForceRowDto> linkForceRows,
        List<Sap2000RawModalPeriodRowDto> modalPeriodRows,
        int topCriticalCount,
        Sap2000RawOutputFileRefDto? rawOutputFile,
        bool includeElementForces = true)
    {
        var (forceToN, lengthToM) = GetSiFactors(presentEUnitsCode);
        var momentToNm = forceToN * lengthToM;
        var forcePerLenToNm = forceToN / lengthToM;
        var momentPerLenToNmm = forceToN;
        var topN = topCriticalCount <= 0 ? 10 : topCriticalCount;

        var normalizedModel = Sap2000LogParser.NormalizeModelPath(modelFile);
        logSummary ??= Sap2000LogParser.ParseLogFile(normalizedModel);

        var solverSummary = new Sap2000SolverEquilibriumSummaryDto
        {
            ModelFile = normalizedModel,
            SdbSha256 = sdbSha256,
            LogFile = logSummary?.LogFile,
            LogSha256 = logSummary?.LogSha256,
            EquilibriumEquations = logSummary?.EquilibriumEquations,
            NegativeStiffnessEigenvalues = logSummary?.NegativeEigenvalues,
            Warnings = logSummary?.Warnings ?? [],
            Errors = logSummary?.Errors ?? [],
            Mechanisms = logSummary?.Mechanisms ?? [],
            Cases = caseStatuses.Select(c => new Sap2000SummaryCaseStatusDto
            {
                CaseName = c.CaseName,
                StatusCode = c.StatusCode,
                StatusLabel = c.StatusLabel,
                RunFlag = c.RunFlag,
            }).ToList(),
            MassSources = massSources,
            MassSummary = massSummary,
        };

        var thCases = new HashSet<string>(StringComparer.Ordinal);
        foreach (var br in baseReactRows)
        {
            if (IsTimeHistoryStep(br.StepType)) thCases.Add(br.LoadCase);
        }
        foreach (var jd in jointDisplRows)
        {
            if (IsTimeHistoryStep(jd.StepType)) thCases.Add(jd.LoadCase);
        }

        // 2. Self-weight / static equilibrium
        var jrSumFz = new Dictionary<string, double>(StringComparer.Ordinal);
        foreach (var jr in jointReactRows)
        {
            if (string.IsNullOrEmpty(jr.StepType) || jr.StepNum == 0.0)
            {
                jrSumFz[jr.LoadCase] = jrSumFz.GetValueOrDefault(jr.LoadCase) + jr.F3 * forceToN;
            }
        }

        double? computedWeightN = massSummary is not null ? massSummary.TotalMassKg * StandardGravityMs2 : null;
        var selfWeightEquilibrium = new List<Sap2000StaticEquilibriumEntryDto>();
        foreach (var br in baseReactRows)
        {
            if (thCases.Contains(br.LoadCase)) continue;
            var fzN = br.Fz * forceToN;
            double? jrFz = jrSumFz.TryGetValue(br.LoadCase, out var jv) ? jv : null;
            double? relErr = null;
            if (computedWeightN is double cw && cw > 1.0e-9 && br.LoadCase.Contains("DEAD", StringComparison.OrdinalIgnoreCase))
            {
                relErr = Math.Abs(Math.Abs(fzN) - cw) / cw;
            }
            else if (jrFz is double jfz && Math.Abs(fzN) > 1.0e-9)
            {
                relErr = Math.Abs(fzN - jfz) / Math.Abs(fzN);
            }

            selfWeightEquilibrium.Add(new Sap2000StaticEquilibriumEntryDto
            {
                LoadCase = br.LoadCase,
                ComputedWeightN = br.LoadCase.Contains("DEAD", StringComparison.OrdinalIgnoreCase) ? computedWeightN : null,
                BaseReactionFxN = br.Fx * forceToN,
                BaseReactionFyN = br.Fy * forceToN,
                BaseReactionFzN = fzN,
                BaseReactionMxNm = br.Mx * momentToNm,
                BaseReactionMyNm = br.My * momentToNm,
                BaseReactionMzNm = br.Mz * momentToNm,
                SumJointReactionFzN = jrFz,
                RelativeEquilibriumError = relErr,
            });
        }

        // 3. Modal table
        var modalTable = modalPeriodRows
            .OrderBy(r => r.LoadCase, StringComparer.Ordinal)
            .ThenBy(r => r.ModeNum)
            .Select(r => new Sap2000ModalSummaryRowDto
            {
                LoadCase = r.LoadCase,
                Mode = r.ModeNum,
                PeriodS = r.PeriodS,
                FrequencyHz = r.FrequencyHz,
                EigenvalueRad2S2 = r.EigenValue,
                Ux = r.Ux,
                Uy = r.Uy,
                Uz = r.Uz,
                Rx = r.Rx,
                Ry = r.Ry,
                Rz = r.Rz,
                SumUx = r.SumUx,
                SumUy = r.SumUy,
                SumUz = r.SumUz,
                SumRx = r.SumRx,
                SumRy = r.SumRy,
                SumRz = r.SumRz,
            })
            .ToList();

        // 4. Story / tower envelopes
        var accByStep = new Dictionary<(string Joint, string Case, long StepMilli), (double Ax, double Ay, double Az)>();
        foreach (var ja in jointAccAbsRows)
        {
            var sm = (long)Math.Round(ja.StepNum * 1_000_000.0);
            accByStep[(ja.JointName, ja.LoadCase, sm)] = (ja.U1 * lengthToM, ja.U2 * lengthToM, ja.U3 * lengthToM);
        }

        string ResolveTower(string jname)
        {
            if (jointTowers.TryGetValue(jname, out var tw)) return tw;
            if (jointCoordsM.TryGetValue(jname, out var xyz))
            {
                var absX = Math.Abs(xyz[0]);
                return absX >= 0.05 ? (xyz[0] < 0.0 ? "TowerA" : "TowerB") : "Podium";
            }
            return "All";
        }

        long QuantizeZMm(string jname)
        {
            if (jointCoordsM.TryGetValue(jname, out var xyz))
            {
                return (long)Math.Round(xyz[2] * 1000.0);
            }
            return 0;
        }

        var stepSnapshots = new Dictionary<(string Case, long StepMilli, string Tower, long ZMm), Dictionary<string, (double Ux, double Uy, double Uz)>>();
        foreach (var jd in jointDisplRows)
        {
            var sm = (long)Math.Round(jd.StepNum * 1_000_000.0);
            var key = (jd.LoadCase, sm, ResolveTower(jd.JointName), QuantizeZMm(jd.JointName));
            if (!stepSnapshots.TryGetValue(key, out var map))
            {
                map = new Dictionary<string, (double Ux, double Uy, double Uz)>(StringComparer.Ordinal);
                stepSnapshots[key] = map;
            }
            map[jd.JointName] = (jd.U1 * lengthToM, jd.U2 * lengthToM, jd.U3 * lengthToM);
        }

        var storyMaxZMmByTower = new Dictionary<(string Case, string Tower), long>();
        foreach (var k in stepSnapshots.Keys)
        {
            var ct = (k.Case, k.Tower);
            if (!storyMaxZMmByTower.TryGetValue(ct, out var cur) || k.ZMm > cur)
            {
                storyMaxZMmByTower[ct] = k.ZMm;
            }
        }

        var storyEnvelopesMap = new SortedDictionary<(string Case, string Tower, long ZMm), StoryAgg>();
        var thStepMaxDrift = new Dictionary<string, (double DriftX, double DriftY, double DriftMax, double ZMm, string Tower)>(StringComparer.Ordinal);

        var byCaseTowerStep = stepSnapshots
            .GroupBy(kv => (kv.Key.Case, kv.Key.Tower, kv.Key.StepMilli));

        foreach (var grp in byCaseTowerStep)
        {
            var levels = grp.OrderBy(kv => kv.Key.ZMm).ToList();
            for (var idx = 0; idx < levels.Count; idx++)
            {
                var zMm = levels[idx].Key.ZMm;
                var zM = zMm / 1000.0;
                var jointsAtLevel = levels[idx].Value;
                if (jointsAtLevel.Count == 0) continue;

                double maxUx = 0, maxUy = 0, maxUz = 0;
                double sumAbsUx = 0, sumAbsUy = 0;
                string? ctrlUx = null, ctrlUy = null;
                foreach (var (jn, u) in jointsAtLevel)
                {
                    var ax = Math.Abs(u.Ux);
                    var ay = Math.Abs(u.Uy);
                    var az = Math.Abs(u.Uz);
                    sumAbsUx += ax;
                    sumAbsUy += ay;
                    if (ax >= maxUx) { maxUx = ax; ctrlUx = jn; }
                    if (ay >= maxUy) { maxUy = ay; ctrlUy = jn; }
                    if (az > maxUz) { maxUz = az; }
                }

                double? etaX = sumAbsUx > 1.0e-12 ? maxUx / (sumAbsUx / jointsAtLevel.Count) : null;
                double? etaY = sumAbsUy > 1.0e-12 ? maxUy / (sumAbsUy / jointsAtLevel.Count) : null;

                double? storyHeight = null, driftX = null, driftY = null, drX = null, drY = null, drMax = null;
                if (idx > 0)
                {
                    var prevZMm = levels[idx - 1].Key.ZMm;
                    var dz = (zMm - prevZMm) / 1000.0;
                    if (dz > 1.0e-6)
                    {
                        storyHeight = dz;
                        var prevJoints = levels[idx - 1].Value;
                        double prevMaxUx = prevJoints.Values.Max(v => Math.Abs(v.Ux));
                        double prevMaxUy = prevJoints.Values.Max(v => Math.Abs(v.Uy));
                        double dx = 0, dy = 0;
                        bool anyPaired = false;
                        foreach (var (jn, u) in jointsAtLevel)
                        {
                            if (!jointCoordsM.TryGetValue(jn, out var xyCur)) continue;
                            double bestDist2 = double.PositiveInfinity;
                            (double Ux, double Uy, double Uz) bestPrev = default;
                            foreach (var (pjn, pu) in prevJoints)
                            {
                                if (!jointCoordsM.TryGetValue(pjn, out var xyPrev)) continue;
                                var ddx = xyCur[0] - xyPrev[0];
                                var ddy = xyCur[1] - xyPrev[1];
                                var d2 = ddx * ddx + ddy * ddy;
                                if (d2 < bestDist2)
                                {
                                    bestDist2 = d2;
                                    bestPrev = pu;
                                }
                            }
                            if (bestDist2 <= 1.0e-2) // within 0.1 m plan column line
                            {
                                anyPaired = true;
                                dx = Math.Max(dx, Math.Abs(u.Ux - bestPrev.Ux));
                                dy = Math.Max(dy, Math.Abs(u.Uy - bestPrev.Uy));
                            }
                        }
                        if (!anyPaired)
                        {
                            dx = Math.Abs(maxUx - prevMaxUx);
                            dy = Math.Abs(maxUy - prevMaxUy);
                        }
                        driftX = dx;
                        driftY = dy;
                        drX = dx / dz;
                        drY = dy / dz;
                        drMax = Math.Max(drX.Value, drY.Value);

                        if (thCases.Contains(grp.Key.Case))
                        {
                            if (!thStepMaxDrift.TryGetValue(grp.Key.Case, out var curDr) || drMax.Value > curDr.DriftMax)
                            {
                                thStepMaxDrift[grp.Key.Case] = (drX.Value, drY.Value, drMax.Value, zM, grp.Key.Tower);
                            }
                        }
                    }
                }

                double? maxAccXG = null, maxAccYG = null, maxAccZG = null;
                foreach (var jn in jointsAtLevel.Keys)
                {
                    if (accByStep.TryGetValue((jn, grp.Key.Case, grp.Key.StepMilli), out var a))
                    {
                        var axG = Math.Abs(a.Ax) / StandardGravityMs2;
                        var ayG = Math.Abs(a.Ay) / StandardGravityMs2;
                        var azG = Math.Abs(a.Az) / StandardGravityMs2;
                        maxAccXG = maxAccXG.HasValue ? Math.Max(maxAccXG.Value, axG) : axG;
                        maxAccYG = maxAccYG.HasValue ? Math.Max(maxAccYG.Value, ayG) : ayG;
                        maxAccZG = maxAccZG.HasValue ? Math.Max(maxAccZG.Value, azG) : azG;
                    }
                }

                var envKey = (grp.Key.Case, grp.Key.Tower, zMm);
                if (!storyEnvelopesMap.TryGetValue(envKey, out var agg))
                {
                    agg = new StoryAgg
                    {
                        LoadCase = grp.Key.Case,
                        Tower = grp.Key.Tower,
                        ZM = zM,
                        ZMm = zMm,
                        StoryHeightM = storyHeight,
                        JointCount = jointsAtLevel.Count,
                        IsRoof = storyMaxZMmByTower.GetValueOrDefault((grp.Key.Case, grp.Key.Tower)) == zMm,
                    };
                    storyEnvelopesMap[envKey] = agg;
                }
                if (maxUx >= agg.MaxAbsUxM) { agg.MaxAbsUxM = maxUx; agg.CtrlUx = ctrlUx; }
                if (maxUy >= agg.MaxAbsUyM) { agg.MaxAbsUyM = maxUy; agg.CtrlUy = ctrlUy; }
                if (maxUz > agg.MaxAbsUzM) { agg.MaxAbsUzM = maxUz; }
                if (driftX.HasValue) agg.DriftXM = Math.Max(agg.DriftXM ?? 0.0, driftX.Value);
                if (driftY.HasValue) agg.DriftYM = Math.Max(agg.DriftYM ?? 0.0, driftY.Value);
                if (drX.HasValue) agg.DriftRatioX = Math.Max(agg.DriftRatioX ?? 0.0, drX.Value);
                if (drY.HasValue) agg.DriftRatioY = Math.Max(agg.DriftRatioY ?? 0.0, drY.Value);
                if (drMax.HasValue) agg.DriftRatio = Math.Max(agg.DriftRatio ?? 0.0, drMax.Value);
                if (etaX.HasValue) agg.EtaX = Math.Max(agg.EtaX ?? 0.0, etaX.Value);
                if (etaY.HasValue) agg.EtaY = Math.Max(agg.EtaY ?? 0.0, etaY.Value);
                if (maxAccXG.HasValue) agg.MaxAccXG = Math.Max(agg.MaxAccXG ?? 0.0, maxAccXG.Value);
                if (maxAccYG.HasValue) agg.MaxAccYG = Math.Max(agg.MaxAccYG ?? 0.0, maxAccYG.Value);
                if (maxAccZG.HasValue) agg.MaxAccZG = Math.Max(agg.MaxAccZG ?? 0.0, maxAccZG.Value);
            }
        }

        var storyTowerEnvelopes = storyEnvelopesMap.Values.Select(a => new Sap2000StoryTowerEnvelopeRowDto
        {
            LoadCase = a.LoadCase,
            Tower = a.Tower,
            ZM = a.ZM,
            ZMm = a.ZMm,
            StoryHeightM = a.StoryHeightM,
            JointCount = a.JointCount,
            MaxAbsUxM = a.MaxAbsUxM,
            MaxAbsUyM = a.MaxAbsUyM,
            MaxAbsUzM = a.MaxAbsUzM,
            MaxAbsUxMm = a.MaxAbsUxM * 1000.0,
            MaxAbsUyMm = a.MaxAbsUyM * 1000.0,
            MaxAbsUzMm = a.MaxAbsUzM * 1000.0,
            ControllingJointUx = a.CtrlUx,
            ControllingJointUy = a.CtrlUy,
            DriftXM = a.DriftXM,
            DriftYM = a.DriftYM,
            DriftRatioX = a.DriftRatioX,
            DriftRatioY = a.DriftRatioY,
            DriftRatio = a.DriftRatio,
            TorsionalIrregularityEtaX = a.EtaX,
            TorsionalIrregularityEtaY = a.EtaY,
            MaxAbsAccXG = a.MaxAccXG,
            MaxAbsAccYG = a.MaxAccYG,
            MaxAbsAccZG = a.MaxAccZG,
            MaxAbsAccXMmS2 = a.MaxAccXG.HasValue ? a.MaxAccXG.Value * StandardGravityMs2 * 1000.0 : null,
            MaxAbsAccYMmS2 = a.MaxAccYG.HasValue ? a.MaxAccYG.Value * StandardGravityMs2 * 1000.0 : null,
            MaxAbsAccZMmS2 = a.MaxAccZG.HasValue ? a.MaxAccZG.Value * StandardGravityMs2 * 1000.0 : null,
            IsRoof = a.IsRoof,
        }).ToList();

        // Time-history summary envelopes
        var thEnvelopes = new List<Sap2000TimeHistoryCaseEnvelopeDto>();
        foreach (var lc in thCases.OrderBy(x => x, StringComparer.Ordinal))
        {
            double maxVx = 0, maxVy = 0, maxVz = 0;
            double? tVx = null, tVy = null;
            foreach (var br in baseReactRows.Where(r => string.Equals(r.LoadCase, lc, StringComparison.Ordinal)))
            {
                var vx = Math.Abs(br.Fx * forceToN);
                var vy = Math.Abs(br.Fy * forceToN);
                var vz = Math.Abs(br.Fz * forceToN);
                if (vx >= maxVx) { maxVx = vx; tVx = br.StepNum; }
                if (vy >= maxVy) { maxVy = vy; tVy = br.StepNum; }
                if (vz > maxVz) { maxVz = vz; }
            }

            double? roofAccX = null, roofAccY = null, roofUxMm = null, roofUyMm = null;
            foreach (var sr in storyTowerEnvelopes.Where(r => string.Equals(r.LoadCase, lc, StringComparison.Ordinal) && r.IsRoof))
            {
                if (sr.MaxAbsAccXG.HasValue) roofAccX = Math.Max(roofAccX ?? 0.0, sr.MaxAbsAccXG.Value);
                if (sr.MaxAbsAccYG.HasValue) roofAccY = Math.Max(roofAccY ?? 0.0, sr.MaxAbsAccYG.Value);
                roofUxMm = Math.Max(roofUxMm ?? 0.0, sr.MaxAbsUxMm);
                roofUyMm = Math.Max(roofUyMm ?? 0.0, sr.MaxAbsUyMm);
            }
            if (!roofAccX.HasValue || !roofAccY.HasValue)
            {
                foreach (var ja in jointAccAbsRows.Where(r => string.Equals(r.LoadCase, lc, StringComparison.Ordinal)))
                {
                    var axG = Math.Abs(ja.U1 * lengthToM) / StandardGravityMs2;
                    var ayG = Math.Abs(ja.U2 * lengthToM) / StandardGravityMs2;
                    roofAccX = Math.Max(roofAccX ?? 0.0, axG);
                    roofAccY = Math.Max(roofAccY ?? 0.0, ayG);
                }
            }

            var hasDr = thStepMaxDrift.TryGetValue(lc, out var dr);
            thEnvelopes.Add(new Sap2000TimeHistoryCaseEnvelopeDto
            {
                LoadCase = lc,
                MaxBaseShearXN = maxVx,
                MaxBaseShearYN = maxVy,
                MaxBaseAxialZN = maxVz,
                PeakTimeBaseShearXS = tVx,
                PeakTimeBaseShearYS = tVy,
                MaxStoryDriftRatioX = hasDr ? dr.DriftX : null,
                MaxStoryDriftRatioY = hasDr ? dr.DriftY : null,
                MaxStoryDriftRatio = hasDr ? dr.DriftMax : null,
                ControllingDriftStoryZM = hasDr ? dr.ZMm : null,
                ControllingDriftTower = hasDr ? dr.Tower : null,
                MaxRoofAbsAccXG = roofAccX,
                MaxRoofAbsAccYG = roofAccY,
                MaxRoofAbsAccXMmS2 = roofAccX.HasValue ? roofAccX.Value * StandardGravityMs2 * 1000.0 : null,
                MaxRoofAbsAccYMmS2 = roofAccY.HasValue ? roofAccY.Value * StandardGravityMs2 * 1000.0 : null,
                MaxRoofDispXMm = roofUxMm,
                MaxRoofDispYMm = roofUyMm,
            });
        }

        // 5. Critical frame / link / area internal force envelopes
        var framePeaks = new Dictionary<(string Comp, string Id), Sap2000CriticalForcePeakDto>();
        foreach (var ff in frameForceRows)
        {
            var staM = ff.Station * lengthToM;
            foreach (var (comp, val, unit) in new[]
            {
                ("P", ff.P * forceToN, "N"),
                ("V2", ff.V2 * forceToN, "N"),
                ("V3", ff.V3 * forceToN, "N"),
                ("T", ff.T * momentToNm, "N*m"),
                ("M2", ff.M2 * momentToNm, "N*m"),
                ("M3", ff.M3 * momentToNm, "N*m"),
            })
            {
                PushTopPeak(framePeaks, new Sap2000CriticalForcePeakDto
                {
                    ElementId = ff.FrameName,
                    ElementKind = "frame",
                    Component = comp,
                    LoadCase = ff.LoadCase,
                    StationM = staM,
                    StepNum = ff.StepNum,
                    Value = val,
                    AbsValue = Math.Abs(val),
                    Unit = unit,
                });
            }
        }

        var linkPeaks = new Dictionary<(string Comp, string Id), Sap2000CriticalForcePeakDto>();
        foreach (var lf in linkForceRows)
        {
            foreach (var (comp, val, unit) in new[]
            {
                ("P", lf.P * forceToN, "N"),
                ("V2", lf.V2 * forceToN, "N"),
                ("V3", lf.V3 * forceToN, "N"),
                ("T", lf.T * momentToNm, "N*m"),
                ("M2", lf.M2 * momentToNm, "N*m"),
                ("M3", lf.M3 * momentToNm, "N*m"),
            })
            {
                PushTopPeak(linkPeaks, new Sap2000CriticalForcePeakDto
                {
                    ElementId = lf.LinkName,
                    ElementKind = "link",
                    Component = comp,
                    LoadCase = lf.LoadCase,
                    StationM = null,
                    StepNum = lf.StepNum,
                    Value = val,
                    AbsValue = Math.Abs(val),
                    Unit = unit,
                });
            }
        }

        var areaPeaks = new Dictionary<(string Comp, string Id), Sap2000CriticalForcePeakDto>();
        foreach (var af in areaForceRows)
        {
            foreach (var (comp, val, unit) in new[]
            {
                ("F11", af.F11 * forcePerLenToNm, "N/m"),
                ("F22", af.F22 * forcePerLenToNm, "N/m"),
                ("M11", af.M11 * momentPerLenToNmm, "N*m/m"),
                ("M22", af.M22 * momentPerLenToNmm, "N*m/m"),
                ("V13", af.V13 * forcePerLenToNm, "N/m"),
                ("V23", af.V23 * forcePerLenToNm, "N/m"),
            })
            {
                PushTopPeak(areaPeaks, new Sap2000CriticalForcePeakDto
                {
                    ElementId = af.AreaName,
                    ElementKind = "area",
                    Component = comp,
                    LoadCase = af.LoadCase,
                    StationM = null,
                    StepNum = af.StepNum,
                    Value = val,
                    AbsValue = Math.Abs(val),
                    Unit = unit,
                });
            }
        }

        var omittedSections = includeElementForces
            ? null
            : new List<string> { "frame_forces", "area_forces", "link_forces", "critical_element_envelopes" };
        var criticalEnvelopes = includeElementForces
            ? new Sap2000CriticalElementEnvelopesDto
            {
                Included = true,
                OmittedReason = null,
                Frames = CollectTopNPeaks(framePeaks, topN),
                Links = CollectTopNPeaks(linkPeaks, topN),
                Areas = CollectTopNPeaks(areaPeaks, topN),
            }
            : new Sap2000CriticalElementEnvelopesDto
            {
                Included = false,
                OmittedReason = "Omitted because include_element_forces=false.",
                Frames = [],
                Links = [],
                Areas = [],
            };

        return new Sap2000CompactAnalysisSummaryDto
        {
            SchemaVersion = "cemp.sap2000.analysis_summary.v1",
            DetailLevel = detailLevel,
            ElementForcesIncluded = includeElementForces,
            OmittedSections = omittedSections,
            SolverAndEquilibrium = solverSummary,
            SelfWeightEquilibrium = selfWeightEquilibrium,
            ModalTable = modalTable,
            StoryTowerEnvelopes = storyTowerEnvelopes,
            TimeHistoryEnvelopes = thEnvelopes,
            CriticalElementEnvelopes = criticalEnvelopes,
            RawOutputFile = rawOutputFile,
        };
    }

    private static bool IsTimeHistoryStep(string? stepType) =>
        !string.IsNullOrWhiteSpace(stepType)
        && (stepType.Equals("Time", StringComparison.OrdinalIgnoreCase)
            || stepType.Equals("StepByStep", StringComparison.OrdinalIgnoreCase));

    private static void PushTopPeak(
        Dictionary<(string Comp, string Id), Sap2000CriticalForcePeakDto> peaks,
        Sap2000CriticalForcePeakDto candidate)
    {
        if (string.IsNullOrWhiteSpace(candidate.Component) || string.IsNullOrWhiteSpace(candidate.ElementId))
        {
            return;
        }
        var key = (candidate.Component, candidate.ElementId);
        if (!peaks.TryGetValue(key, out var existing) || candidate.AbsValue > existing.AbsValue)
        {
            peaks[key] = candidate;
        }
    }

    private static List<Sap2000CriticalForcePeakDto> CollectTopNPeaks(
        Dictionary<(string Comp, string Id), Sap2000CriticalForcePeakDto> peaks,
        int topN)
    {
        var outList = new List<Sap2000CriticalForcePeakDto>();
        foreach (var grp in peaks.Values.GroupBy(p => p.Component, StringComparer.Ordinal).OrderBy(g => g.Key, StringComparer.Ordinal))
        {
            outList.AddRange(grp
                .OrderByDescending(p => p.AbsValue)
                .ThenBy(p => p.ElementId, StringComparer.Ordinal)
                .Take(topN));
        }
        return outList;
    }

    private sealed class StoryAgg
    {
        public required string LoadCase { get; init; }
        public required string Tower { get; init; }
        public double ZM { get; init; }
        public long ZMm { get; init; }
        public double? StoryHeightM { get; init; }
        public int JointCount { get; init; }
        public bool IsRoof { get; init; }
        public double MaxAbsUxM;
        public double MaxAbsUyM;
        public double MaxAbsUzM;
        public string? CtrlUx;
        public string? CtrlUy;
        public double? DriftXM;
        public double? DriftYM;
        public double? DriftRatioX;
        public double? DriftRatioY;
        public double? DriftRatio;
        public double? EtaX;
        public double? EtaY;
        public double? MaxAccXG;
        public double? MaxAccYG;
        public double? MaxAccZG;
    }

    private sealed class HashingWriteStream(Stream inner, IncrementalHash hasher) : Stream
    {
        public long BytesWritten { get; private set; }
        public override bool CanRead => false;
        public override bool CanSeek => false;
        public override bool CanWrite => true;
        public override long Length => BytesWritten;
        public override long Position { get => BytesWritten; set => throw new NotSupportedException(); }
        public override void Flush() => inner.Flush();
        public override int Read(byte[] buffer, int offset, int count) => throw new NotSupportedException();
        public override long Seek(long offset, SeekOrigin origin) => throw new NotSupportedException();
        public override void SetLength(long value) => throw new NotSupportedException();
        public override void Write(byte[] buffer, int offset, int count)
        {
            inner.Write(buffer, offset, count);
            hasher.AppendData(buffer, offset, count);
            BytesWritten += count;
        }
        public override void Write(ReadOnlySpan<byte> buffer)
        {
            inner.Write(buffer);
            hasher.AppendData(buffer);
            BytesWritten += buffer.Length;
        }
    }
}
