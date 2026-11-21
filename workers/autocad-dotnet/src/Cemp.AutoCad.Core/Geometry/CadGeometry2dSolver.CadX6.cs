using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Cemp.AutoCad.Contracts;

namespace Cemp.AutoCad.Core.Geometry;

public static partial class CadGeometry2dSolver
{
    public sealed record CadX6BlockInfo(
        string Name,
        string Layer,
        bool IsXref,
        string? XrefPath,
        bool IsXrefResolved,
        List<string> NestedBlockNames);

    public sealed record CadX6ViewportInfo(
        string Handle,
        string LayoutName,
        string Layer,
        bool IsLocked,
        double[] ModelBboxM);

    public sealed record CadX6InsertInfo(
        string Handle,
        string BlockName,
        string Layer,
        List<(string Tag, string Value)> Attributes);

    public sealed record CadX6DimensionInfo(
        string Handle,
        string Layer,
        string DimensionStyle,
        string Subtype,
        string MeasurementUnit,
        double ActualMeasurement,
        double? ComputedMeasurement,
        double EffectiveDimlfac,
        string? OverrideText);

    public sealed record CadX6SnapshotEntity(
        string Handle,
        string EntityType,
        string Layer,
        string ColorSig,
        string Linetype,
        int LineweightEnum,
        bool IsColorByLayer,
        bool IsLinetypeByLayer,
        bool IsLineweightByLayer,
        string? TextValue,
        string? TextStyle,
        double? TextHeightM,
        string? DimStyle,
        (string Unit, double Measurement)? DimMeasurement,
        bool IsPaperSpace,
        bool IsInsert,
        double[] GeomTokens,
        double[]? BboxM);

    private static bool CadX6WildcardMatch(string pattern, string text)
    {
        string rx = "^" + Regex.Escape(pattern.Trim()).Replace("\\*", ".*").Replace("\\?", ".") + "$";
        return Regex.IsMatch(text ?? string.Empty, rx, RegexOptions.IgnoreCase);
    }

    private static bool LayerMatchesAnyCadX6(string layer, IReadOnlyList<string>? filters)
    {
        if (filters is null || filters.Count == 0) return true;
        return filters.Any(f => !string.IsNullOrWhiteSpace(f) && CadX6WildcardMatch(f, layer));
    }

    private static double CadX6SortedMedian(List<double> values)
    {
        if (values.Count == 0) return 0.0;
        var sorted = values.OrderBy(v => v).ToList();
        int mid = sorted.Count / 2;
        return sorted.Count % 2 == 0 ? 0.5 * (sorted[mid - 1] + sorted[mid]) : sorted[mid];
    }

    /// #79 Evaluator over normalized drawing data.
    public static AutoCadPreflightReportDto EvaluatePreflightAndCompleteness(
        int insunitsCode,
        string insunitsRaw,
        double unitScaleM,
        bool unitOverrideProvided,
        IReadOnlyList<CadX6BlockInfo> blocks,
        IReadOnlyList<(string EntityType, string? Handle, string Layer, bool IsProxyOrBlocking)> unsupportedEntities,
        IReadOnlyList<CadX6ViewportInfo> viewports,
        IReadOnlyList<CadX6InsertInfo> inserts,
        IReadOnlyList<CadX6SnapshotEntity> entities,
        IReadOnlyList<string>? requiredTitleblockTags,
        string? titleblockBlockPattern,
        int limit = 200)
    {
        var issues = new List<AutoCadQaPreflightIssueDto>();
        var warnings = new List<string>();
        var coverage = new List<AutoCadQaCoverageLaneDto>();

        // 1. Drawing units
        string unitsStatus = "checked_passed";
        string? unitsReason = null;
        int unitsIssues = 0;
        if (insunitsCode == 0 && !unitOverrideProvided)
        {
            unitsStatus = "checked_failed";
            unitsReason = "Drawing $INSUNITS is Unitless (0) and no unit_override was provided.";
            unitsIssues = 1;
            issues.Add(new AutoCadQaPreflightIssueDto
            {
                Lane = "drawing_units",
                Severity = "error",
                Code = "UNITLESS_INSUNITS_UNSET",
                Message = unitsReason,
            });
        }
        else if (insunitsCode == 0)
        {
            string msg = "$INSUNITS is Unitless (0); caller provided explicit unit_override.";
            warnings.Add(msg);
            issues.Add(new AutoCadQaPreflightIssueDto
            {
                Lane = "drawing_units",
                Severity = "warning",
                Code = "UNITLESS_INSUNITS_OVERRIDDEN",
                Message = msg,
            });
        }
        coverage.Add(new AutoCadQaCoverageLaneDto
        {
            Lane = "drawing_units",
            Status = unitsStatus,
            InspectedCount = 1,
            IssueCount = unitsIssues,
            Reason = unitsReason,
        });

        // 2. External References (XREFs)
        int xrefInspected = 0;
        int unresolvedXrefCount = 0;
        foreach (var b in blocks)
        {
            if (!b.IsXref) continue;
            xrefInspected++;
            if (!b.IsXrefResolved)
            {
                unresolvedXrefCount++;
                issues.Add(new AutoCadQaPreflightIssueDto
                {
                    Lane = "external_references_xrefs",
                    Severity = "error",
                    Code = "UNRESOLVED_XREF",
                    Layer = b.Layer,
                    Message = $"XREF block '{b.Name}' has unresolved or missing external path '{b.XrefPath ?? "<empty>"}'."
                });
            }
        }
        coverage.Add(new AutoCadQaCoverageLaneDto
        {
            Lane = "external_references_xrefs",
            Status = unresolvedXrefCount > 0 ? "checked_failed" : "checked_passed",
            InspectedCount = xrefInspected,
            IssueCount = unresolvedXrefCount,
        });

        // 3. Block definition cycles
        var blockMap = blocks.ToDictionary(b => b.Name, StringComparer.OrdinalIgnoreCase);
        var recordedCycles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        int cyclicBlockCount = 0;
        void DetectCycleDfs(string cur, List<string> stack, HashSet<string> inStack, HashSet<string> done)
        {
            if (done.Contains(cur) || !blockMap.TryGetValue(cur, out var blk)) return;
            inStack.Add(cur);
            stack.Add(cur);
            foreach (string child in blk.NestedBlockNames)
            {
                if (inStack.Contains(child))
                {
                    string sig = string.Join("->", stack.Append(child));
                    if (recordedCycles.Add(sig))
                    {
                        cyclicBlockCount++;
                        issues.Add(new AutoCadQaPreflightIssueDto
                        {
                            Lane = "block_definition_cycles",
                            Severity = "error",
                            Code = "CYCLIC_BLOCK_REFERENCE",
                            Layer = blk.Layer,
                            Message = $"Cyclic block definition chain detected: [{sig}]."
                        });
                    }
                }
                else
                {
                    DetectCycleDfs(child, stack, inStack, done);
                }
            }
            stack.RemoveAt(stack.Count - 1);
            inStack.Remove(cur);
            done.Add(cur);
        }
        var visitedDone = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var b in blocks)
        {
            DetectCycleDfs(b.Name, [], new HashSet<string>(StringComparer.OrdinalIgnoreCase), visitedDone);
        }
        coverage.Add(new AutoCadQaCoverageLaneDto
        {
            Lane = "block_definition_cycles",
            Status = cyclicBlockCount > 0 ? "checked_failed" : "checked_passed",
            InspectedCount = blocks.Count,
            IssueCount = cyclicBlockCount,
        });

        // 4. Unsupported or proxy entities
        int unsupportedBlocking = 0;
        int proxyOrRaw = 0;
        foreach (var u in unsupportedEntities)
        {
            proxyOrRaw++;
            if (u.IsProxyOrBlocking) unsupportedBlocking++;
            issues.Add(new AutoCadQaPreflightIssueDto
            {
                Lane = "unsupported_or_proxy_entities",
                Severity = u.IsProxyOrBlocking ? "error" : "warning",
                Code = u.EntityType.Contains("PROXY", StringComparison.OrdinalIgnoreCase)
                    ? "PROXY_ENTITY_DETECTED"
                    : "UNSUPPORTED_RAW_ENTITY",
                Handle = u.Handle,
                Layer = u.Layer,
                Message = $"Encountered '{u.EntityType}' entity (handle={u.Handle ?? "<none>"}, layer='{u.Layer}') outside supported schema."
            });
        }
        coverage.Add(new AutoCadQaCoverageLaneDto
        {
            Lane = "unsupported_or_proxy_entities",
            Status = proxyOrRaw > 0 ? "checked_failed" : "checked_passed",
            InspectedCount = entities.Count + unsupportedEntities.Count,
            IssueCount = proxyOrRaw,
        });

        // 5. PaperSpace viewports & 6. Spatial extents / outliers
        int modelCount = entities.Count(e => !e.IsPaperSpace);
        int paperCount = entities.Count(e => e.IsPaperSpace);
        var modelBboxes = entities.Where(e => !e.IsPaperSpace && e.BboxM is { Length: >= 4 }).ToList();

        int unlockedVp = 0;
        int emptyVp = 0;
        foreach (var vp in viewports)
        {
            if (!vp.IsLocked)
            {
                unlockedVp++;
                issues.Add(new AutoCadQaPreflightIssueDto
                {
                    Lane = "paperspace_viewports",
                    Severity = "warning",
                    Code = "UNLOCKED_VIEWPORT",
                    Handle = vp.Handle,
                    Layer = vp.Layer,
                    Message = $"PaperSpace viewport '{vp.Handle}' on layout '{vp.LayoutName}' is not display-locked."
                });
            }
            bool hasGeom = modelBboxes.Any(r =>
            {
                var bb = r.BboxM!;
                return bb[2] >= vp.ModelBboxM[0] - 1e-6 && bb[0] <= vp.ModelBboxM[2] + 1e-6
                    && bb[3] >= vp.ModelBboxM[1] - 1e-6 && bb[1] <= vp.ModelBboxM[3] + 1e-6;
            });
            if (!hasGeom)
            {
                emptyVp++;
                issues.Add(new AutoCadQaPreflightIssueDto
                {
                    Lane = "paperspace_viewports",
                    Severity = "warning",
                    Code = "EMPTY_VIEWPORT",
                    Handle = vp.Handle,
                    Layer = vp.Layer,
                    Message = $"PaperSpace viewport '{vp.Handle}' on layout '{vp.LayoutName}' covers no ModelSpace geometry."
                });
            }
        }
        coverage.Add(new AutoCadQaCoverageLaneDto
        {
            Lane = "paperspace_viewports",
            Status = unlockedVp + emptyVp > 0 ? "checked_failed" : "checked_passed",
            InspectedCount = viewports.Count,
            IssueCount = unlockedVp + emptyVp,
        });

        int extremeOutliers = 0;
        var centroids = new List<(CadX6SnapshotEntity Ent, double Cx, double Cy)>();
        foreach (var r in modelBboxes)
        {
            var bb = r.BboxM!;
            if (bb.Take(4).Any(c => !double.IsFinite(c) || Math.Abs(c) > 1e7))
            {
                extremeOutliers++;
                issues.Add(new AutoCadQaPreflightIssueDto
                {
                    Lane = "spatial_extents_outliers",
                    Severity = "error",
                    Code = "EXTREME_COORDINATE_OUTLIER",
                    Handle = r.Handle,
                    Layer = r.Layer,
                    Message = $"Entity '{r.Handle}' has non-finite or extreme coordinate (> 1e7 m)."
                });
            }
            centroids.Add((r, 0.5 * (bb[0] + bb[2]), 0.5 * (bb[1] + bb[3])));
        }

        int iqrOutliers = 0;
        if (centroids.Count >= 5)
        {
            double mx = CadX6SortedMedian(centroids.Select(c => c.Cx).ToList());
            double my = CadX6SortedMedian(centroids.Select(c => c.Cy).ToList());
            var dists = centroids.Select(c => (c.Ent, D: Math.Sqrt((c.Cx - mx) * (c.Cx - mx) + (c.Cy - my) * (c.Cy - my))))
                .OrderBy(x => x.D)
                .ToList();
            double q1 = dists[dists.Count / 4].D;
            double q3 = dists[(dists.Count * 3) / 4].D;
            double iqr = q3 - q1;
            if (iqr > 1e-6)
            {
                double threshold = q3 + 3.0 * iqr;
                foreach (var item in dists.Where(x => x.D > threshold))
                {
                    iqrOutliers++;
                    issues.Add(new AutoCadQaPreflightIssueDto
                    {
                        Lane = "spatial_extents_outliers",
                        Severity = "warning",
                        Code = "SPATIAL_STATISTICAL_OUTLIER",
                        Handle = item.Ent.Handle,
                        Layer = item.Ent.Layer,
                        Message = $"{item.Ent.EntityType} '{item.Ent.Handle}' centroid is {item.D:F3} m from core cluster (threshold {threshold:F3} m)."
                    });
                }
            }
        }
        int spatialOutlierCount = extremeOutliers + iqrOutliers;
        coverage.Add(new AutoCadQaCoverageLaneDto
        {
            Lane = "spatial_extents_outliers",
            Status = modelBboxes.Count == 0 ? "not_checked" : spatialOutlierCount > 0 ? "checked_failed" : "checked_passed",
            InspectedCount = modelBboxes.Count,
            IssueCount = spatialOutlierCount,
            Reason = modelBboxes.Count == 0
                ? "No bounded ModelSpace entities present for extents check"
                : modelBboxes.Count < 5
                    ? "<5 entities: checked extreme coordinates; skipped statistical IQR outlier test"
                    : null,
        });

        // 7. Titleblock attributes lane
        var missingTags = new List<string>();
        bool hasTbConfig = (requiredTitleblockTags is { Count: > 0 }) || !string.IsNullOrWhiteSpace(titleblockBlockPattern);
        if (!hasTbConfig)
        {
            coverage.Add(new AutoCadQaCoverageLaneDto
            {
                Lane = "titleblock_attributes",
                Status = "not_checked",
                InspectedCount = 0,
                IssueCount = 0,
                Reason = "No required_titleblock_tags or titleblock_block_pattern configured by caller",
            });
        }
        else
        {
            int tbInspected = 0;
            var presentTags = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var ins in inserts)
            {
                if (!string.IsNullOrWhiteSpace(titleblockBlockPattern)
                    && !CadX6WildcardMatch(titleblockBlockPattern!, ins.BlockName))
                {
                    continue;
                }
                tbInspected++;
                foreach (var (tag, val) in ins.Attributes)
                {
                    if (!string.IsNullOrWhiteSpace(val))
                    {
                        presentTags.Add(tag.Trim());
                    }
                }
            }
            if (requiredTitleblockTags is not null)
            {
                foreach (string reqTag in requiredTitleblockTags)
                {
                    if (!presentTags.Contains(reqTag.Trim()))
                    {
                        missingTags.Add(reqTag);
                        issues.Add(new AutoCadQaPreflightIssueDto
                        {
                            Lane = "titleblock_attributes",
                            Severity = "error",
                            Code = "MISSING_TITLEBLOCK_TAG",
                            Message = $"Required titleblock attribute '{reqTag}' is missing or empty.",
                        });
                    }
                }
            }
            bool missingBlock = tbInspected == 0 && !string.IsNullOrWhiteSpace(titleblockBlockPattern);
            if (missingBlock)
            {
                issues.Add(new AutoCadQaPreflightIssueDto
                {
                    Lane = "titleblock_attributes",
                    Severity = "error",
                    Code = "TITLEBLOCK_INSERT_NOT_FOUND",
                    Message = $"No INSERT matched titleblock_block_pattern '{titleblockBlockPattern}'.",
                });
            }
            int tbIssues = missingTags.Count + (missingBlock ? 1 : 0);
            coverage.Add(new AutoCadQaCoverageLaneDto
            {
                Lane = "titleblock_attributes",
                Status = tbIssues > 0 ? "checked_failed" : "checked_passed",
                InspectedCount = tbInspected,
                IssueCount = tbIssues,
            });
        }

        int cap = Math.Max(1, limit);
        bool isReady = !issues.Any(i => i.Severity == "error");
        if (issues.Count > cap) issues = issues.Take(cap).ToList();

        return new AutoCadPreflightReportDto
        {
            InsunitsRaw = insunitsRaw,
            TotalModelspaceEntities = modelCount,
            TotalPaperspaceEntities = paperCount,
            BlockDefinitionCount = blocks.Count,
            UnresolvedXrefCount = unresolvedXrefCount,
            CyclicBlockCount = cyclicBlockCount,
            UnsupportedBlockingCount = unsupportedBlocking,
            ProxyOrRawPreservedCount = proxyOrRaw,
            UnlockedViewportCount = unlockedVp,
            EmptyViewportCount = emptyVp,
            SpatialOutlierCount = spatialOutlierCount,
            MissingTitleblockTags = missingTags,
            QaCoverage = coverage,
            Issues = issues,
            IsReady = isReady,
            Warnings = warnings,
        };
    }

    /// #80 Evaluator over layers & normalized entities.
    public static AutoCadStandardsAuditReportDto EvaluateStandardsAndByLayer(
        IReadOnlyList<string> layerNames,
        IReadOnlyList<CadX6SnapshotEntity> entities,
        IReadOnlyList<string>? layerFilters,
        string? allowedLayerRegex,
        bool requireBylayerColor,
        bool requireBylayerLinetype,
        bool requireBylayerLineweight,
        IReadOnlyList<string>? allowedTextStyles,
        IReadOnlyList<string>? allowedDimStyles,
        IReadOnlyList<double>? allowedTextHeightsM,
        bool flagLayerZeroGeometry,
        bool flagDefpointsGeometry,
        int limit = 200)
    {
        Regex? layerRx = null;
        if (!string.IsNullOrWhiteSpace(allowedLayerRegex))
        {
            try
            {
                layerRx = new Regex(allowedLayerRegex, RegexOptions.Compiled);
            }
            catch (ArgumentException ex)
            {
                throw new ProtocolValidationException("ERR_INVALID_REGEX", $"Invalid allowed_layer_regex '{allowedLayerRegex}': {ex.Message}");
            }
        }

        var noncompliantLayers = new List<string>();
        var violations = new List<AutoCadByLayerViolationDto>();
        int checkedLayers = 0;

        foreach (string ln in layerNames)
        {
            if (!LayerMatchesAnyCadX6(ln, layerFilters)) continue;
            checkedLayers++;
            bool exempt = ln == "0" || string.Equals(ln, "DEFPOINTS", StringComparison.OrdinalIgnoreCase);
            if (layerRx is not null && !exempt)
            {
                var m = layerRx.Match(ln);
                if (!m.Success || m.Index != 0 || m.Length != ln.Length)
                {
                    noncompliantLayers.Add(ln);
                    violations.Add(new AutoCadByLayerViolationDto
                    {
                        Handle = string.Empty,
                        EntityType = "LAYER",
                        Layer = ln,
                        Rule = "LAYER_NAMING_REGEX",
                        ActualValue = ln,
                        ExpectedValue = allowedLayerRegex!,
                        Message = $"Layer '{ln}' violates naming regex '{allowedLayerRegex}'.",
                    });
                }
            }
        }

        int checkedEntities = 0;
        var layerZeroHandles = new List<string>();
        var defpointsHandles = new List<string>();
        int colorViolations = 0;
        int ltViolations = 0;
        int lwViolations = 0;
        int textViolations = 0;
        int dimViolations = 0;

        foreach (var e in entities)
        {
            if (!LayerMatchesAnyCadX6(e.Layer, layerFilters)) continue;
            checkedEntities++;

            if (flagLayerZeroGeometry && e.Layer == "0" && !e.IsInsert)
            {
                layerZeroHandles.Add(e.Handle);
                violations.Add(new AutoCadByLayerViolationDto
                {
                    Handle = e.Handle,
                    EntityType = e.EntityType,
                    Layer = e.Layer,
                    Rule = "LAYER_ZERO_NON_BLOCK_GEOMETRY",
                    ActualValue = "0",
                    ExpectedValue = "named discipline layer",
                    Message = $"{e.EntityType} '{e.Handle}' placed directly on Layer '0'."
                });
            }

            if (flagDefpointsGeometry && string.Equals(e.Layer, "DEFPOINTS", StringComparison.OrdinalIgnoreCase))
            {
                defpointsHandles.Add(e.Handle);
                violations.Add(new AutoCadByLayerViolationDto
                {
                    Handle = e.Handle,
                    EntityType = e.EntityType,
                    Layer = e.Layer,
                    Rule = "DEFPOINTS_DISCIPLINE_VIOLATION",
                    ActualValue = e.Layer,
                    ExpectedValue = "non-DEFPOINTS layer",
                    Message = $"{e.EntityType} '{e.Handle}' placed on non-plotting 'DEFPOINTS' layer."
                });
            }

            if (requireBylayerColor && !e.IsColorByLayer)
            {
                colorViolations++;
                violations.Add(new AutoCadByLayerViolationDto
                {
                    Handle = e.Handle,
                    EntityType = e.EntityType,
                    Layer = e.Layer,
                    Rule = "BYLAYER_COLOR",
                    ActualValue = e.ColorSig,
                    ExpectedValue = "ByLayer (256)",
                    Message = $"{e.EntityType} '{e.Handle}' has explicit color {e.ColorSig} instead of ByLayer."
                });
            }

            if (requireBylayerLinetype && !e.IsLinetypeByLayer)
            {
                ltViolations++;
                violations.Add(new AutoCadByLayerViolationDto
                {
                    Handle = e.Handle,
                    EntityType = e.EntityType,
                    Layer = e.Layer,
                    Rule = "BYLAYER_LINETYPE",
                    ActualValue = e.Linetype,
                    ExpectedValue = "ByLayer",
                    Message = $"{e.EntityType} '{e.Handle}' uses explicit linetype '{e.Linetype}'."
                });
            }

            if (requireBylayerLineweight && !e.IsLineweightByLayer)
            {
                lwViolations++;
                string lwDesc = e.LineweightEnum switch
                {
                    -2 => "ByBlock (-2)",
                    -3 => "ByLineWeightDefault (-3)",
                    _ => $"{e.LineweightEnum / 100.0:F2} mm (enum={e.LineweightEnum})"
                };
                violations.Add(new AutoCadByLayerViolationDto
                {
                    Handle = e.Handle,
                    EntityType = e.EntityType,
                    Layer = e.Layer,
                    Rule = "BYLAYER_LINEWEIGHT",
                    ActualValue = lwDesc,
                    ExpectedValue = "ByLayer (-1)",
                    Message = $"{e.EntityType} '{e.Handle}' uses explicit lineweight {lwDesc} instead of ByLayer."
                });
            }

            if (e.TextStyle is not null || e.TextHeightM.HasValue)
            {
                if (allowedTextStyles is { Count: > 0 } && e.TextStyle is not null
                    && !allowedTextStyles.Any(s => string.Equals(s, e.TextStyle, StringComparison.OrdinalIgnoreCase)))
                {
                    textViolations++;
                    violations.Add(new AutoCadByLayerViolationDto
                    {
                        Handle = e.Handle,
                        EntityType = e.EntityType,
                        Layer = e.Layer,
                        Rule = "TEXT_STYLE_WHITELIST",
                        ActualValue = e.TextStyle,
                        ExpectedValue = string.Join(", ", allowedTextStyles),
                        Message = $"{e.EntityType} '{e.Handle}' uses non-standard text style '{e.TextStyle}'."
                    });
                }

                if (e.TextHeightM.HasValue)
                {
                    double h = e.TextHeightM.Value;
                    if (!double.IsFinite(h) || h <= 0.0)
                    {
                        textViolations++;
                        violations.Add(new AutoCadByLayerViolationDto
                        {
                            Handle = e.Handle,
                            EntityType = e.EntityType,
                            Layer = e.Layer,
                            Rule = "TEXT_HEIGHT_NON_POSITIVE",
                            ActualValue = $"{h:F6}",
                            ExpectedValue = "> 0",
                            Message = $"{e.EntityType} '{e.Handle}' has invalid height {h} m."
                        });
                    }
                    else if (allowedTextHeightsM is { Count: > 0 }
                        && !allowedTextHeightsM.Any(a => Math.Abs(a - h) <= 1e-4))
                    {
                        textViolations++;
                        violations.Add(new AutoCadByLayerViolationDto
                        {
                            Handle = e.Handle,
                            EntityType = e.EntityType,
                            Layer = e.Layer,
                            Rule = "TEXT_HEIGHT_WHITELIST",
                            ActualValue = $"{h:F4} m",
                            ExpectedValue = string.Join(", ", allowedTextHeightsM.Select(a => $"{a:F4}")),
                            Message = $"{e.EntityType} '{e.Handle}' height {h:F4} m not in allowed whitelist."
                        });
                    }
                }
            }

            if (e.DimStyle is not null && allowedDimStyles is { Count: > 0 }
                && !allowedDimStyles.Any(s => string.Equals(s, e.DimStyle, StringComparison.OrdinalIgnoreCase)))
            {
                dimViolations++;
                violations.Add(new AutoCadByLayerViolationDto
                {
                    Handle = e.Handle,
                    EntityType = e.EntityType,
                    Layer = e.Layer,
                    Rule = "DIM_STYLE_WHITELIST",
                    ActualValue = e.DimStyle,
                    ExpectedValue = string.Join(", ", allowedDimStyles),
                    Message = $"DIMENSION '{e.Handle}' uses non-standard dimstyle '{e.DimStyle}'."
                });
            }
        }

        var coverage = new List<AutoCadQaCoverageLaneDto>
        {
            new() {
                Lane = "layer_naming",
                Status = string.IsNullOrWhiteSpace(allowedLayerRegex) ? "not_checked" : noncompliantLayers.Count == 0 ? "checked_passed" : "checked_failed",
                InspectedCount = checkedLayers,
                IssueCount = noncompliantLayers.Count,
                Reason = string.IsNullOrWhiteSpace(allowedLayerRegex) ? "allowed_layer_regex not configured" : null,
            },
            new() {
                Lane = "layer_zero_and_defpoints",
                Status = !flagLayerZeroGeometry && !flagDefpointsGeometry ? "not_checked" : layerZeroHandles.Count + defpointsHandles.Count == 0 ? "checked_passed" : "checked_failed",
                InspectedCount = checkedEntities,
                IssueCount = layerZeroHandles.Count + defpointsHandles.Count,
            },
            new() {
                Lane = "bylayer_color",
                Status = !requireBylayerColor ? "not_checked" : colorViolations == 0 ? "checked_passed" : "checked_failed",
                InspectedCount = checkedEntities,
                IssueCount = colorViolations,
            },
            new() {
                Lane = "bylayer_linetype",
                Status = !requireBylayerLinetype ? "not_checked" : ltViolations == 0 ? "checked_passed" : "checked_failed",
                InspectedCount = checkedEntities,
                IssueCount = ltViolations,
            },
            new() {
                Lane = "bylayer_lineweight",
                Status = !requireBylayerLineweight ? "not_checked" : lwViolations == 0 ? "checked_passed" : "checked_failed",
                InspectedCount = checkedEntities,
                IssueCount = lwViolations,
            },
            new() {
                Lane = "text_styles_and_heights",
                Status = textViolations == 0 ? "checked_passed" : "checked_failed",
                InspectedCount = checkedEntities,
                IssueCount = textViolations,
            },
            new() {
                Lane = "dim_styles",
                Status = allowedDimStyles is not { Count: > 0 } ? "not_checked" : dimViolations == 0 ? "checked_passed" : "checked_failed",
                InspectedCount = checkedEntities,
                IssueCount = dimViolations,
                Reason = allowedDimStyles is not { Count: > 0 } ? "allowed_dim_styles whitelist not configured" : null,
            }
        };

        bool isClean = violations.Count == 0;
        int cap = Math.Max(1, limit);
        if (violations.Count > cap) violations = violations.Take(cap).ToList();

        return new AutoCadStandardsAuditReportDto
        {
            CheckedLayerCount = checkedLayers,
            CheckedEntityCount = checkedEntities,
            NoncompliantLayerNames = noncompliantLayers,
            LayerZeroGeometryHandles = layerZeroHandles,
            DefpointsViolationHandles = defpointsHandles,
            BylayerColorViolationCount = colorViolations,
            BylayerLinetypeViolationCount = ltViolations,
            BylayerLineweightViolationCount = lwViolations,
            TextStyleOrHeightViolationCount = textViolations,
            DimStyleViolationCount = dimViolations,
            Violations = violations,
            QaCoverage = coverage,
            IsClean = isClean,
        };
    }

    private static double? TryParseDimensionOverrideNumber(string raw)
    {
        string stripped = Cemp.AutoCad.Core.Mutation.AutoCadPostconditionVerifier.StripMTextInlineFormatting(raw ?? string.Empty);
        string clean = Regex.Replace(stripped, @"(?<=\d),(?=\d)", ".");
        var m = Regex.Match(clean, @"(?<![A-Za-z0-9])(\d+(?:\.\d+)?)");
        if (m.Success && double.TryParse(m.Groups[1].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out double v) && double.IsFinite(v))
        {
            return v;
        }
        return null;
    }

    /// #81 Evaluator over normalized dimensions.
    public static AutoCadDimensionTruthAuditReportDto EvaluateDimensionMeasurementTruth(
        IReadOnlyList<CadX6DimensionInfo> dims,
        double unitScaleM,
        double expectedDimlfac = 1.0,
        double measurementToleranceM = 1e-3,
        bool flagAnyTextOverride = true,
        int limit = 200)
    {
        if (!double.IsFinite(expectedDimlfac) || expectedDimlfac <= 0.0)
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "expected_dimlfac must be finite and > 0.");
        if (!double.IsFinite(measurementToleranceM) || measurementToleranceM <= 0.0)
            throw new ProtocolValidationException("ERR_INVALID_GEOMETRY", "measurement_tolerance_m must be finite and > 0.");

        int staleCount = 0;
        int dimlfacCount = 0;
        int overrideCount = 0;
        int disagreeCount = 0;
        var findings = new List<AutoCadDimensionTruthFindingDto>();

        foreach (var d in dims)
        {
            var issues = new List<string>();
            var details = new List<string>();
            bool isAngular = string.Equals(d.Subtype, "angular_3point", StringComparison.OrdinalIgnoreCase);

            if (!isAngular && Math.Abs(d.EffectiveDimlfac - expectedDimlfac) > 1e-6)
            {
                dimlfacCount++;
                issues.Add("dimlfac_tampered");
                details.Add($"effective DIMLFAC={d.EffectiveDimlfac:F4} != expected {expectedDimlfac:F4}");
            }

            double cmpTol = isAngular ? 1e-4 : measurementToleranceM;
            if (d.ComputedMeasurement.HasValue && Math.Abs(d.ComputedMeasurement.Value - d.ActualMeasurement) > cmpTol)
            {
                staleCount++;
                issues.Add("stale_dimension_block");
                details.Add($"computed={d.ComputedMeasurement.Value:F4} {d.MeasurementUnit} != actual={d.ActualMeasurement:F4} {d.MeasurementUnit}");
            }

            double? parsedNum = null;
            string rawOv = d.OverrideText ?? string.Empty;
            string trimmedOv = rawOv.Trim();
            bool hasOverride = (!string.IsNullOrEmpty(trimmedOv) && trimmedOv != "<>")
                || (!string.IsNullOrEmpty(rawOv) && string.IsNullOrEmpty(trimmedOv));
            if (hasOverride)
            {
                overrideCount++;
                if (flagAnyTextOverride)
                {
                    issues.Add("manual_text_override");
                    details.Add($"manual text override='{rawOv}'");
                }
                if (!trimmedOv.Contains("<>", StringComparison.Ordinal))
                {
                    parsedNum = TryParseDimensionOverrideNumber(rawOv);
                    if (parsedNum.HasValue)
                    {
                        double num = parsedNum.Value;
                        double refVal = d.ComputedMeasurement ?? d.ActualMeasurement;
                        bool disagrees;
                        if (isAngular)
                        {
                            double refDeg = refVal * 180.0 / Math.PI;
                            disagrees = Math.Abs(num - refDeg) > 0.05 && Math.Abs(num - refVal) > cmpTol;
                        }
                        else
                        {
                            double refDrawingUnits = unitScaleM > 0.0 ? refVal / unitScaleM : refVal;
                            double unitTol = Math.Max(measurementToleranceM / Math.Max(unitScaleM, 1e-9), 1e-4);
                            disagrees = Math.Abs(num - refVal) > measurementToleranceM && Math.Abs(num - refDrawingUnits) > unitTol;
                        }
                        if (disagrees)
                        {
                            disagreeCount++;
                            issues.Add("numeric_disagreement");
                            details.Add($"override numeric {num} disagrees with true geometry {refVal:F4} {d.MeasurementUnit}");
                        }
                    }
                }
            }

            if (issues.Count > 0)
            {
                findings.Add(new AutoCadDimensionTruthFindingDto
                {
                    Handle = d.Handle,
                    Layer = d.Layer,
                    DimensionStyle = d.DimensionStyle,
                    Subtype = d.Subtype,
                    MeasurementUnit = d.MeasurementUnit,
                    ActualMeasurement = d.ActualMeasurement,
                    ComputedMeasurement = d.ComputedMeasurement,
                    EffectiveDimlfac = d.EffectiveDimlfac,
                    OverrideText = d.OverrideText,
                    ParsedOverrideNumber = parsedNum,
                    Issues = issues,
                    Message = $"DIMENSION '{d.Handle}': {string.Join("; ", details)}",
                });
            }
        }

        bool isClean = staleCount == 0 && dimlfacCount == 0 && disagreeCount == 0
            && (!flagAnyTextOverride || overrideCount == 0);
        int cap = Math.Max(1, limit);
        if (findings.Count > cap) findings = findings.Take(cap).ToList();

        return new AutoCadDimensionTruthAuditReportDto
        {
            ExpectedDimlfac = expectedDimlfac,
            TotalDimensionsChecked = dims.Count,
            StaleBlockCount = staleCount,
            DimlfacTamperedCount = dimlfacCount,
            OverriddenTextCount = overrideCount,
            NumericDisagreementCount = disagreeCount,
            Findings = findings,
            IsClean = isClean,
        };
    }

    private static bool SameGeomWithinTol(double[] a, double[] b, double tol)
    {
        if (a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++)
        {
            if (Math.Abs(a[i] - b[i]) > tol) return false;
        }
        return true;
    }

    /// #83 Evaluator over two entity snapshots.
    public static AutoCadRevisionDiffReportDto DiffDrawingSnapshots(
        string baselineSha256,
        string targetSha256,
        IReadOnlyList<CadX6SnapshotEntity> baseline,
        IReadOnlyList<CadX6SnapshotEntity> target,
        double linearToleranceM = 1e-4,
        bool includeUnchanged = false,
        int limit = 200)
    {
        if (!double.IsFinite(linearToleranceM) || linearToleranceM <= 0.0)
            throw new ProtocolValidationException("ERR_INVALID_TOLERANCE", "linear_tolerance_m must be finite and > 0.");

        if (!string.IsNullOrWhiteSpace(baselineSha256)
            && string.Equals(baselineSha256, targetSha256, StringComparison.OrdinalIgnoreCase))
        {
            return new AutoCadRevisionDiffReportDto
            {
                BaselineSha256 = baselineSha256,
                TargetSha256 = targetSha256,
                Identical = true,
                BaselineEntityCount = baseline.Count,
                TargetEntityCount = target.Count,
                UnchangedCount = baseline.Count,
            };
        }

        var targetByHandle = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        for (int i = 0; i < target.Count; i++) targetByHandle[target[i].Handle] = i;

        bool[] baseMatched = new bool[baseline.Count];
        bool[] targMatched = new bool[target.Count];
        var matchedPairs = new List<(int B, int T)>();

        for (int bi = 0; bi < baseline.Count; bi++)
        {
            if (targetByHandle.TryGetValue(baseline[bi].Handle, out int ti)
                && string.Equals(baseline[bi].EntityType, target[ti].EntityType, StringComparison.OrdinalIgnoreCase))
            {
                baseMatched[bi] = true;
                targMatched[ti] = true;
                matchedPairs.Add((bi, ti));
            }
        }

        for (int bi = 0; bi < baseline.Count; bi++)
        {
            if (baseMatched[bi]) continue;
            var b = baseline[bi];
            for (int ti = 0; ti < target.Count; ti++)
            {
                if (targMatched[ti]) continue;
                var t = target[ti];
                if (string.Equals(b.EntityType, t.EntityType, StringComparison.OrdinalIgnoreCase)
                    && SameGeomWithinTol(b.GeomTokens, t.GeomTokens, linearToleranceM))
                {
                    baseMatched[bi] = true;
                    targMatched[ti] = true;
                    matchedPairs.Add((bi, ti));
                    break;
                }
            }
        }

        int geomMod = 0, propMod = 0, unchanged = 0, removed = 0, added = 0;
        var textChanges = new List<AutoCadTextDiffEntryDto>();
        var dimDeltas = new List<AutoCadDimensionDeltaDto>();
        var changedBboxes = new List<double[]>();
        var diffs = new List<AutoCadEntityRevisionDiffDto>();

        foreach (var (bi, ti) in matchedPairs)
        {
            var b = baseline[bi];
            var t = target[ti];
            bool geomChanged = !SameGeomWithinTol(b.GeomTokens, t.GeomTokens, linearToleranceM);
            var changedFields = new List<string>();
            if (!string.Equals(b.Layer, t.Layer, StringComparison.Ordinal)) changedFields.Add("layer");
            if (!string.Equals(b.ColorSig, t.ColorSig, StringComparison.Ordinal)) changedFields.Add("color");
            if (!string.Equals(b.Linetype, t.Linetype, StringComparison.OrdinalIgnoreCase)) changedFields.Add("linetype");
            if (b.LineweightEnum != t.LineweightEnum) changedFields.Add("lineweight");
            if (!string.Equals(b.TextValue ?? string.Empty, t.TextValue ?? string.Empty, StringComparison.Ordinal))
            {
                changedFields.Add("text");
                textChanges.Add(new AutoCadTextDiffEntryDto
                {
                    Handle = t.Handle,
                    EntityType = t.EntityType,
                    BeforeText = b.TextValue ?? string.Empty,
                    AfterText = t.TextValue ?? string.Empty,
                });
            }
            if (b.DimMeasurement is { } bm && t.DimMeasurement is { } tm
                && Math.Abs(tm.Measurement - bm.Measurement) > linearToleranceM)
            {
                changedFields.Add("dimension_measurement");
                dimDeltas.Add(new AutoCadDimensionDeltaDto
                {
                    Handle = t.Handle,
                    MeasurementUnit = tm.Unit,
                    BeforeMeasurement = bm.Measurement,
                    AfterMeasurement = tm.Measurement,
                    Delta = tm.Measurement - bm.Measurement,
                });
            }

            string status;
            if (geomChanged)
            {
                geomMod++;
                status = "geometry_modified";
                changedFields.Insert(0, "geometry");
                if (b.BboxM is not null) changedBboxes.Add(b.BboxM);
                if (t.BboxM is not null) changedBboxes.Add(t.BboxM);
            }
            else if (changedFields.Count > 0)
            {
                propMod++;
                status = "property_modified";
                if (t.BboxM is not null) changedBboxes.Add(t.BboxM);
            }
            else
            {
                unchanged++;
                status = "unchanged";
            }

            if (status != "unchanged" || includeUnchanged)
            {
                diffs.Add(new AutoCadEntityRevisionDiffDto
                {
                    Status = status,
                    Handle = b.Handle,
                    MatchedTargetHandle = string.Equals(b.Handle, t.Handle, StringComparison.OrdinalIgnoreCase) ? null : t.Handle,
                    EntityType = t.EntityType,
                    BeforeLayer = b.Layer,
                    AfterLayer = t.Layer,
                    ChangedFields = changedFields,
                    BeforeBboxM = b.BboxM,
                    AfterBboxM = t.BboxM,
                });
            }
        }

        for (int bi = 0; bi < baseline.Count; bi++)
        {
            if (baseMatched[bi]) continue;
            removed++;
            var b = baseline[bi];
            if (b.BboxM is not null) changedBboxes.Add(b.BboxM);
            diffs.Add(new AutoCadEntityRevisionDiffDto
            {
                Status = "removed",
                Handle = b.Handle,
                EntityType = b.EntityType,
                BeforeLayer = b.Layer,
                ChangedFields = ["entity"],
                BeforeBboxM = b.BboxM,
            });
        }

        for (int ti = 0; ti < target.Count; ti++)
        {
            if (targMatched[ti]) continue;
            added++;
            var t = target[ti];
            if (t.BboxM is not null) changedBboxes.Add(t.BboxM);
            diffs.Add(new AutoCadEntityRevisionDiffDto
            {
                Status = "added",
                Handle = t.Handle,
                MatchedTargetHandle = t.Handle,
                EntityType = t.EntityType,
                AfterLayer = t.Layer,
                ChangedFields = ["entity"],
                AfterBboxM = t.BboxM,
            });
        }

        bool identical = added == 0 && removed == 0 && geomMod == 0 && propMod == 0;
        int cap = Math.Max(1, limit);
        if (diffs.Count > cap) diffs = diffs.Take(cap).ToList();

        return new AutoCadRevisionDiffReportDto
        {
            BaselineSha256 = baselineSha256,
            TargetSha256 = targetSha256,
            Identical = identical,
            BaselineEntityCount = baseline.Count,
            TargetEntityCount = target.Count,
            AddedCount = added,
            RemovedCount = removed,
            GeometryModifiedCount = geomMod,
            PropertyModifiedCount = propMod,
            UnchangedCount = unchanged,
            TextChanges = textChanges,
            DimensionMeasurementDeltas = dimDeltas,
            ChangedBoundingBoxesM = changedBboxes,
            EntityDiffs = diffs,
        };
    }

    // #84 Checkpoint Storage Helpers (SHA-256 verified, traversal-safe)
    private static readonly JsonSerializerOptions CheckpointJsonOpts = new() { WriteIndented = true };

    public static string ComputeBytesSha256Hex(byte[] data) =>
        Convert.ToHexString(SHA256.HashData(data)).ToLowerInvariant();

    public static string ResolveCheckpointRootDir(string baseWorkspaceDir, string docId)
    {
        string cleanDocId = CadX6ValidationHelper.SanitizeCheckpointSlug(docId, "doc_id");
        string fullRoot = Path.GetFullPath(baseWorkspaceDir);
        string combined = Path.GetFullPath(Path.Combine(fullRoot, ".cemp", "cad_checkpoints", cleanDocId));
        if (!combined.StartsWith(fullRoot, StringComparison.OrdinalIgnoreCase))
        {
            throw new ProtocolValidationException("ERR_WORKSPACE_PATH", "Checkpoint directory escapes workspace root.");
        }
        return combined;
    }

    public static List<AutoCadCheckpointEntryDto> VerifyAndListCheckpoints(string docDir, out List<string> warnings)
    {
        warnings = [];
        var list = new List<AutoCadCheckpointEntryDto>();
        if (!Directory.Exists(docDir)) return list;

        foreach (string sub in Directory.GetDirectories(docDir))
        {
            string metaPath = Path.Combine(sub, "meta.json");
            if (!File.Exists(metaPath)) continue;
            var meta = JsonSerializer.Deserialize<AutoCadCheckpointEntryDto>(File.ReadAllText(metaPath, Encoding.UTF8));
            if (meta is null) continue;
            bool ok = false;
            if (File.Exists(meta.SnapshotFilePath))
            {
                string actual = ComputeBytesSha256Hex(File.ReadAllBytes(meta.SnapshotFilePath));
                ok = string.Equals(actual, meta.SnapshotSha256, StringComparison.OrdinalIgnoreCase);
                if (!ok)
                {
                    warnings.Add($"Checkpoint '{meta.CheckpointId}' failed SHA-256 verification (expected {meta.SnapshotSha256}, got {actual}).");
                }
            }
            else
            {
                warnings.Add($"Checkpoint '{meta.CheckpointId}' snapshot file '{meta.SnapshotFilePath}' is missing.");
            }
            meta.IntegrityVerified = ok;
            list.Add(meta);
        }
        return [.. list.OrderByDescending(c => c.CreatedUnixMs).ThenBy(c => c.CheckpointId, StringComparer.Ordinal)];
    }

    public static (AutoCadCheckpointEntryDto Meta, byte[] Bytes) LoadVerifiedCheckpoint(string docDir, string checkpointId)
    {
        string cleanId = CadX6ValidationHelper.SanitizeCheckpointSlug(checkpointId, "checkpoint_id");
        string cpDir = Path.Combine(docDir, cleanId);
        string metaPath = Path.Combine(cpDir, "meta.json");
        if (!File.Exists(metaPath))
        {
            throw new ProtocolValidationException("CHECKPOINT_NOT_FOUND", $"Checkpoint '{cleanId}' does not exist.");
        }
        var meta = JsonSerializer.Deserialize<AutoCadCheckpointEntryDto>(File.ReadAllText(metaPath, Encoding.UTF8))
            ?? throw new ProtocolValidationException("CHECKPOINT_INVALID", $"Invalid metadata at '{metaPath}'.");
        if (!File.Exists(meta.SnapshotFilePath))
        {
            throw new ProtocolValidationException("CHECKPOINT_INTEGRITY_FAILED", $"Snapshot file '{meta.SnapshotFilePath}' is missing.");
        }
        byte[] bytes = File.ReadAllBytes(meta.SnapshotFilePath);
        string actual = ComputeBytesSha256Hex(bytes);
        if (!string.Equals(actual, meta.SnapshotSha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new ProtocolValidationException("CHECKPOINT_INTEGRITY_FAILED",
                $"SHA-256 mismatch for checkpoint '{cleanId}' (expected {meta.SnapshotSha256}, got {actual}).");
        }
        meta.IntegrityVerified = true;
        return (meta, bytes);
    }

    public static AutoCadCheckpointEntryDto RegisterWrittenCheckpoint(
        string docDir,
        string cpId,
        string docId,
        string label,
        string? note,
        string sourceFilePath,
        string snapshotFilePath,
        bool isPreRestoreBackup)
    {
        string cleanId = CadX6ValidationHelper.SanitizeCheckpointSlug(cpId, "checkpoint_id");
        string cpDir = Path.Combine(docDir, cleanId);
        Directory.CreateDirectory(cpDir);
        byte[] bytes = File.ReadAllBytes(snapshotFilePath);
        string sha = ComputeBytesSha256Hex(bytes);
        var meta = new AutoCadCheckpointEntryDto
        {
            CheckpointId = cleanId,
            DocId = docId,
            Label = label,
            Note = note,
            CreatedUnixMs = (ulong)DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(),
            SourceFilePath = sourceFilePath,
            SnapshotFilePath = snapshotFilePath,
            SnapshotSha256 = sha,
            ByteSize = bytes.LongLength,
            IsPreRestoreBackup = isPreRestoreBackup,
            IntegrityVerified = true,
        };
        string metaPath = Path.Combine(cpDir, "meta.json");
        string tmpMeta = metaPath + ".tmp";
        File.WriteAllText(tmpMeta, JsonSerializer.Serialize(meta, CheckpointJsonOpts), Encoding.UTF8);
        File.Move(tmpMeta, metaPath, overwrite: true);
        return meta;
    }
}
