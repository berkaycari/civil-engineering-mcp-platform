using System.Collections;
using System.Collections.Concurrent;
using System.Globalization;
using System.Security.Cryptography;
using System.Text.Json;
using Cemp.AutoCad.Contracts;
using Cemp.AutoCad.Core;
using Cemp.AutoCad.Core.Mutation;
using Cemp.AutoCad.Plugin.Inspection;

#if AUTOCAD_SDK_AVAILABLE
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.Colors;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;
#endif

namespace Cemp.AutoCad.Plugin.DocumentLifecycle;

public static partial class AutoCadDocumentLifecycleManager
{
#if AUTOCAD_SDK_AVAILABLE
    private static bool TryPreviewCadX2(
        string instanceId,
        AutoCadDocumentLifecycleRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        out AutoCadDocumentPreviewResponse? response)
    {
        response = null;
        if (request.Action is not ("summary_info_inspect" or "summary_info_set"
            or "units_and_limits_configure" or "sysvars_inspect_and_set"
            or "extents_and_limits_inspect" or "create_from_template" or "recover_and_verify"))
        {
            return false;
        }

        string docId;
        string digest;
        AutoCadSummaryInfoDto? summaryInfo = null;
        AutoCadUnitsConfigDto? unitsConfig = null;
        Dictionary<string, AutoCadSysVarValueDto>? sysVars = null;
        AutoCadExtentsReportDto? extentsReport = null;
        var warnings = new List<string>();

        if (request.Action is "create_from_template" or "recover_and_verify" && string.IsNullOrWhiteSpace(request.DocumentId))
        {
            docId = request.Action == "create_from_template" ? "doc-template-pending" : "doc-recover-pending";
            digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 0);
            if (request.Action == "create_from_template")
            {
                string targetFull = Path.GetFullPath(request.FilePath!);
                if (File.Exists(targetFull) && request.Overwrite != true)
                {
                    throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"Target drawing '{targetFull}' already exists and overwrite != true.");
                }
                if (!string.IsNullOrWhiteSpace(request.TemplateFilePath) && !File.Exists(request.TemplateFilePath))
                {
                    throw new HostExecutionException("FILE_NOT_FOUND", $"Template file '{request.TemplateFilePath}' does not exist.");
                }
            }
            else
            {
                string srcFull = Path.GetFullPath(request.SourceFilePath!);
                if (!File.Exists(srcFull))
                {
                    throw new HostExecutionException("FILE_NOT_FOUND", $"Source drawing '{srcFull}' does not exist.");
                }
            }
        }
        else
        {
            Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(request.DocumentId, requireActive: false);
            Database db = targetDoc.Database;
            docId = AutoCadDrawingSession.ComputeDocumentId(targetDoc, db);
            bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
            int dbmod = AutoCadInspectorH3.ReadDbmod(isActive);
            long editCounter = editCounters.GetOrAdd(docId, 0L);
            digest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)db.Insunits);

            switch (request.Action)
            {
                case "summary_info_inspect":
                case "summary_info_set":
                    summaryInfo = ReadSummaryInfo(db);
                    break;
                case "units_and_limits_configure":
                    unitsConfig = ReadUnitsConfig(db);
                    if (unitsConfig.ExistingEntityCount > 0 && !string.IsNullOrWhiteSpace(request.Insunits))
                    {
                        warnings.Add($"Drawing already contains {unitsConfig.ExistingEntityCount} entities; changing INSUNITS updates metadata without silently rescaling existing geometry.");
                    }
                    break;
                case "sysvars_inspect_and_set":
                    sysVars = ReadRequestedSysVars(db, request);
                    break;
                case "extents_and_limits_inspect":
                    extentsReport = ComputeExtentsReport(db, request.IncludePerLayerExtents == true, request.OutlierIqrMultiplier ?? 3.0);
                    break;
            }
        }

        if (request.Action == "recover_and_verify")
            digest = DrawingRecovery.Digest(request.SourceFilePath!, request.FilePath!, digest);
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, request });
        string token = PreviewTokenHelper.IssueHashBoundToken(
            signingKey, instanceId, docId, digest,
            request.ProjectId, request.ProjectRevision, planSha,
            TimeSpan.FromMinutes(MutationConstants.DefaultTokenLifetimeMinutes));

        response = new AutoCadDocumentPreviewResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            Action = request.Action,
            DrawingStateDigest = digest,
            PlanSha256 = planSha,
            PreviewToken = token,
            TokenExpiresUtc = DateTimeOffset.UtcNow.AddMinutes(MutationConstants.DefaultTokenLifetimeMinutes).ToString("O"),
            SummaryInfo = summaryInfo,
            UnitsConfig = unitsConfig,
            SysVars = sysVars,
            ExtentsReport = extentsReport,
            Warnings = warnings.Count > 0 ? warnings : null,
            Summary = $"Planned document action '{request.Action}' on '{docId}'"
        };
        return true;
    }

    private static bool TryApplyStandaloneCadX2(
        string instanceId,
        AutoCadDocumentApplyRequest request,
        ConcurrentDictionary<string, long> editCounters,
        byte[] signingKey,
        HashSet<string> consumedNonces,
        out AutoCadDocumentApplyResponse? response)
    {
        response = null;
        AutoCadDocumentLifecycleRequest inner = request.Request;
        if (inner.Action is not ("create_from_template" or "recover_and_verify"))
        {
            return false;
        }

        string docId = request.DocumentId;
        string currentDigest;
        if (docId is "doc-template-pending" or "doc-recover-pending")
        {
            currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, 0, 0, 0);
        }
        else
        {
            Document targetDoc = AutoCadInspectorH3.ResolveTargetDocument(docId, requireActive: false);
            bool isActive = ReferenceEquals(targetDoc, Application.DocumentManager?.MdiActiveDocument);
            int dbmod = AutoCadInspectorH3.ReadDbmod(isActive);
            long editCounter = editCounters.GetOrAdd(docId, 0L);
            currentDigest = PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, editCounter, (int)targetDoc.Database.Insunits);
        }

        string documentState = currentDigest;
        if (inner.Action == "recover_and_verify")
            currentDigest = DrawingRecovery.Digest(inner.SourceFilePath!, inner.FilePath!, documentState);
        if (!string.Equals(request.ExpectedDrawingStateDigest, currentDigest, StringComparison.OrdinalIgnoreCase))
        {
            throw new HostExecutionException("STALE_DRAWING_CONTEXT", $"Drawing state digest mismatch for {inner.Action}.");
        }
        string planSha = PreviewTokenHelper.ComputeCanonicalSha256(new { doc_id = docId, request = inner });
        PreviewTokenHelper.VerifyAndConsumeHashBoundToken(
            signingKey, consumedNonces, request.PreviewToken, instanceId, docId,
            inner.ProjectId, inner.ProjectRevision, planSha, currentDigest);

        if (inner.Action == "create_from_template")
        {
            response = ExecuteCreateFromTemplate(instanceId, docId, inner);
        }
        else
        {
            response = ExecuteRecoverAndVerify(instanceId, docId, inner, documentState, currentDigest);
        }
        return true;
    }

    private static AutoCadDocumentApplyResponse ApplyActiveDocCadX2(
        string instanceId,
        Document targetDoc,
        Database db,
        string docId,
        AutoCadDocumentLifecycleRequest inner)
    {
        switch (inner.Action)
        {
            case "summary_info_inspect":
            {
                var info = ReadSummaryInfo(db);
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    Action = inner.Action,
                    Succeeded = true,
                    SummaryInfo = info,
                    ReadbackVerified = true,
                    Summary = $"Inspected drawing summary info ({info.CustomProperties.Count} custom properties)."
                };
            }

            case "summary_info_set":
            {
                using (DocumentLock _ = targetDoc.LockDocument())
                {
                    var builder = new DatabaseSummaryInfoBuilder(db.SummaryInfo);
                    if (inner.Title is not null) builder.Title = inner.Title;
                    if (inner.Subject is not null) builder.Subject = inner.Subject;
                    if (inner.Author is not null) builder.Author = inner.Author;
                    if (inner.Keywords is not null) builder.Keywords = inner.Keywords;
                    if (inner.Comments is not null) builder.Comments = inner.Comments;
                    if (inner.LastSavedBy is not null) builder.LastSavedBy = inner.LastSavedBy;
                    if (inner.RevisionNumber is not null) builder.RevisionNumber = inner.RevisionNumber;
                    if (inner.HyperlinkBase is not null) builder.HyperlinkBase = inner.HyperlinkBase;

                    IDictionary? custom = builder.CustomPropertyTable;
                    if (custom is not null)
                    {
                        if (inner.CustomPropertiesRemove is not null)
                        {
                            foreach (string rem in inner.CustomPropertiesRemove)
                            {
                                custom.Remove(rem);
                            }
                        }
                        if (inner.CustomPropertiesUpsert is not null)
                        {
                            foreach (var kv in inner.CustomPropertiesUpsert)
                            {
                                custom[kv.Key] = kv.Value;
                            }
                        }
                    }
                    db.SummaryInfo = builder.ToDatabaseSummaryInfo();
                }

                var readback = ReadSummaryInfo(db);
                bool verified = VerifySummaryInfoReadback(inner, readback);
                if (!verified)
                {
                    throw new HostExecutionException("READBACK_MISMATCH", "DatabaseSummaryInfo post-commit readback mismatch.");
                }
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    Action = inner.Action,
                    Succeeded = true,
                    SummaryInfo = readback,
                    ReadbackVerified = true,
                    UpdatedDrawingStateDigest = ComputeCurrentDigest(targetDoc, db, docId),
                    Summary = $"Updated DatabaseSummaryInfo ({readback.CustomProperties.Count} custom properties) and verified readback."
                };
            }

            case "units_and_limits_configure":
            {
                var warnings = new List<string>();
                int preEntities = CountModelspaceEntities(db);
                if (preEntities > 0 && !string.IsNullOrWhiteSpace(inner.Insunits))
                {
                    warnings.Add($"Drawing already contains {preEntities} entities; geometry coordinates were not silently rescaled.");
                }
                using (DocumentLock _ = targetDoc.LockDocument())
                {
                    if (!string.IsNullOrWhiteSpace(inner.Insunits))
                    {
                        db.Insunits = ParseUnitsValue(inner.Insunits!);
                    }
                    if (!string.IsNullOrWhiteSpace(inner.MeasurementSystem))
                    {
                        db.Measurement = string.Equals(inner.MeasurementSystem, "Metric", StringComparison.OrdinalIgnoreCase)
                            ? MeasurementValue.Metric
                            : MeasurementValue.English;
                    }
                    if (inner.LinearDisplayFormat.HasValue) db.Lunits = inner.LinearDisplayFormat.Value;
                    if (inner.LinearPrecision.HasValue) db.Luprec = inner.LinearPrecision.Value;
                    if (inner.AngularDisplayFormat.HasValue) db.Aunits = inner.AngularDisplayFormat.Value;
                    if (inner.AngularPrecision.HasValue) db.Auprec = inner.AngularPrecision.Value;
                    if (inner.LimitsMin is { Length: >= 2 }) db.Limmin = new Point2d(inner.LimitsMin[0], inner.LimitsMin[1]);
                    if (inner.LimitsMax is { Length: >= 2 }) db.Limmax = new Point2d(inner.LimitsMax[0], inner.LimitsMax[1]);
                    if (inner.Limcheck.HasValue) db.Limcheck = inner.Limcheck.Value;
                }
                var readback = ReadUnitsConfig(db);
                bool verified = VerifyUnitsReadback(inner, readback);
                if (!verified)
                {
                    throw new HostExecutionException("READBACK_MISMATCH", "Drawing units/limits post-commit readback mismatch.");
                }
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    Action = inner.Action,
                    Succeeded = true,
                    UnitsConfig = readback,
                    ReadbackVerified = true,
                    Warnings = warnings.Count > 0 ? warnings : null,
                    UpdatedDrawingStateDigest = ComputeCurrentDigest(targetDoc, db, docId),
                    Summary = $"Configured drawing units ({readback.InsunitsName}, {readback.MeasurementSystem}) and verified readback."
                };
            }

            case "sysvars_inspect_and_set":
            {
                if (inner.SysvarUpdates is { Count: > 0 })
                {
                    using (DocumentLock _ = targetDoc.LockDocument())
                    {
                        foreach (var kv in inner.SysvarUpdates)
                        {
                            string canonKey = ResolveCanonicalSysvarName(kv.Key);
                            ApplySysVar(db, canonKey, kv.Value);
                        }
                    }
                }
                var readback = ReadRequestedSysVars(db, inner);
                bool verified = true;
                if (inner.SysvarUpdates is { Count: > 0 })
                {
                    verified = VerifySysVarUpdates(inner.SysvarUpdates, readback);
                    if (!verified)
                    {
                        throw new HostExecutionException("READBACK_MISMATCH", "System variable readback did not match requested update.");
                    }
                }
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    Action = inner.Action,
                    Succeeded = true,
                    SysVars = readback,
                    ReadbackVerified = verified,
                    Summary = $"Processed {readback.Count} whitelisted drafting sysvar(s)."
                };
            }

            case "extents_and_limits_inspect":
            {
                var rep = ComputeExtentsReport(db, inner.IncludePerLayerExtents == true, inner.OutlierIqrMultiplier ?? 3.0);
                return new AutoCadDocumentApplyResponse
                {
                    InstanceId = instanceId,
                    DocumentId = docId,
                    Action = inner.Action,
                    Succeeded = true,
                    ExtentsReport = rep,
                    ReadbackVerified = true,
                    Summary = $"Computed extents over {rep.EvaluatedEntities} entity(s) with {rep.OutlierEntities.Count} outlier(s)."
                };
            }

            default:
                throw new HostExecutionException("ERR_UNSUPPORTED_DOC_ACTION", $"Unsupported action '{inner.Action}'.");
        }
    }

    private static string ComputeCurrentDigest(Document doc, Database db, string docId)
    {
        bool isActive = ReferenceEquals(doc, Application.DocumentManager?.MdiActiveDocument);
        int dbmod = AutoCadInspectorH3.ReadDbmod(isActive);
        return PreviewTokenHelper.ComputeDrawingStateDigest(docId, dbmod, 0, (int)db.Insunits);
    }

    private static AutoCadSummaryInfoDto ReadSummaryInfo(Database db)
    {
        DatabaseSummaryInfo si = db.SummaryInfo;
        var custom = new Dictionary<string, string>(StringComparer.Ordinal);
        IDictionaryEnumerator? en = si.CustomProperties;
        if (en is not null)
        {
            while (en.MoveNext())
            {
                string? k = en.Key?.ToString();
                if (!string.IsNullOrEmpty(k))
                {
                    custom[k] = en.Value?.ToString() ?? string.Empty;
                }
            }
        }
        return new AutoCadSummaryInfoDto
        {
            Title = EmptyToNull(si.Title),
            Subject = EmptyToNull(si.Subject),
            Author = EmptyToNull(si.Author),
            Keywords = EmptyToNull(si.Keywords),
            Comments = EmptyToNull(si.Comments),
            LastSavedBy = EmptyToNull(si.LastSavedBy),
            RevisionNumber = EmptyToNull(si.RevisionNumber),
            HyperlinkBase = EmptyToNull(si.HyperlinkBase),
            CustomProperties = custom,
            TdcreateUtc = SafeFormatUtc(db.Tdcreate),
            TdupdateUtc = SafeFormatUtc(db.Tdupdate),
            TotalEditingTimeMinutes = db.Tdindwg.TotalMinutes,
            DwgVersion = db.OriginalFileVersion.ToString()
        };
    }

    private static string? EmptyToNull(string? s) => string.IsNullOrEmpty(s) ? null : s;

    private static string? SafeFormatUtc(DateTime dt)
    {
        try
        {
            return dt.Year is >= 1980 and <= 2200 ? dt.ToUniversalTime().ToString("O") : null;
        }
        catch
        {
            return null;
        }
    }

    private static bool VerifySummaryInfoReadback(AutoCadDocumentLifecycleRequest req, AutoCadSummaryInfoDto actual)
    {
        if (req.Title is not null && actual.Title != EmptyToNull(req.Title)) return false;
        if (req.Subject is not null && actual.Subject != EmptyToNull(req.Subject)) return false;
        if (req.Author is not null && actual.Author != EmptyToNull(req.Author)) return false;
        if (req.Keywords is not null && actual.Keywords != EmptyToNull(req.Keywords)) return false;
        if (req.Comments is not null && actual.Comments != EmptyToNull(req.Comments)) return false;
        if (req.RevisionNumber is not null && actual.RevisionNumber != EmptyToNull(req.RevisionNumber)) return false;
        if (req.CustomPropertiesUpsert is not null)
        {
            foreach (var kv in req.CustomPropertiesUpsert)
            {
                if (!actual.CustomProperties.TryGetValue(kv.Key, out string? v) || v != kv.Value) return false;
            }
        }
        if (req.CustomPropertiesRemove is not null)
        {
            foreach (string k in req.CustomPropertiesRemove)
            {
                if (actual.CustomProperties.ContainsKey(k)) return false;
            }
        }
        return true;
    }

    private static UnitsValue ParseUnitsValue(string name) => name.Trim().ToLowerInvariant() switch
    {
        "unitless" => UnitsValue.Undefined,
        "inches" => UnitsValue.Inches,
        "feet" => UnitsValue.Feet,
        "miles" => UnitsValue.Miles,
        "millimeters" => UnitsValue.Millimeters,
        "centimeters" => UnitsValue.Centimeters,
        "meters" => UnitsValue.Meters,
        "kilometers" => UnitsValue.Kilometers,
        _ => throw new HostExecutionException("ERR_INVALID_UNITS", $"Unsupported insunits '{name}'.")
    };

    private static int CountModelspaceEntities(Database db)
    {
        int count = 0;
        using Transaction tr = db.TransactionManager.StartTransaction();
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
        foreach (ObjectId oid in ms)
        {
            if (!oid.IsNull && !oid.IsErased) count++;
        }
        tr.Commit();
        return count;
    }

    private static AutoCadUnitsConfigDto ReadUnitsConfig(Database db) => new()
    {
        InsunitsCode = (int)db.Insunits,
        InsunitsName = db.Insunits.ToString(),
        MeasurementSystem = db.Measurement == MeasurementValue.Metric ? "Metric" : "Imperial",
        LinearDisplayFormat = db.Lunits,
        LinearPrecision = db.Luprec,
        AngularDisplayFormat = db.Aunits,
        AngularPrecision = db.Auprec,
        LimitsMin = [db.Limmin.X, db.Limmin.Y],
        LimitsMax = [db.Limmax.X, db.Limmax.Y],
        Limcheck = db.Limcheck,
        ExistingEntityCount = CountModelspaceEntities(db)
    };

    private static bool VerifyUnitsReadback(AutoCadDocumentLifecycleRequest req, AutoCadUnitsConfigDto actual)
    {
        if (!string.IsNullOrWhiteSpace(req.Insunits) && (int)ParseUnitsValue(req.Insunits!) != actual.InsunitsCode) return false;
        if (!string.IsNullOrWhiteSpace(req.MeasurementSystem) && !string.Equals(req.MeasurementSystem, actual.MeasurementSystem, StringComparison.OrdinalIgnoreCase)) return false;
        if (req.LinearDisplayFormat.HasValue && req.LinearDisplayFormat.Value != actual.LinearDisplayFormat) return false;
        if (req.LinearPrecision.HasValue && req.LinearPrecision.Value != actual.LinearPrecision) return false;
        if (req.AngularDisplayFormat.HasValue && req.AngularDisplayFormat.Value != actual.AngularDisplayFormat) return false;
        if (req.AngularPrecision.HasValue && req.AngularPrecision.Value != actual.AngularPrecision) return false;
        if (req.LimitsMin is { Length: >= 2 } && (Math.Abs(req.LimitsMin[0] - actual.LimitsMin[0]) > 1e-6 || Math.Abs(req.LimitsMin[1] - actual.LimitsMin[1]) > 1e-6)) return false;
        if (req.LimitsMax is { Length: >= 2 } && (Math.Abs(req.LimitsMax[0] - actual.LimitsMax[0]) > 1e-6 || Math.Abs(req.LimitsMax[1] - actual.LimitsMax[1]) > 1e-6)) return false;
        if (req.Limcheck.HasValue && req.Limcheck.Value != actual.Limcheck) return false;
        return true;
    }

    private static string ResolveCanonicalSysvarName(string raw)
    {
        foreach (string k in CadX2ValidationHelper.AllowedDraftingSysVars.Keys)
        {
            if (string.Equals(k, raw, StringComparison.OrdinalIgnoreCase)) return k;
        }
        throw new HostExecutionException("ERR_FORBIDDEN_SYSVAR", $"System variable '{raw}' is not whitelisted.");
    }

    private static void ApplySysVar(Database db, string name, JsonElement val)
    {
        switch (name)
        {
            case "LTSCALE": db.Ltscale = val.GetDouble(); break;
            case "CELTSCALE": db.Celtscale = val.GetDouble(); break;
            case "PSLTSCALE": db.Psltscale = val.GetInt32() != 0; break;
            case "DIMSCALE": db.Dimscale = val.GetDouble(); break;
            case "TEXTSIZE": db.Textsize = val.GetDouble(); break;
            case "MIRRTEXT": db.Mirrtext = val.GetInt32() != 0; break;
            case "PDMODE": db.Pdmode = val.GetInt32(); break;
            case "PDSIZE": db.Pdsize = val.GetDouble(); break;
            case "FILLMODE": db.Fillmode = val.GetInt32() != 0; break;
            case "LWDISPLAY": db.LineWeightDisplay = val.GetInt32() != 0; break;
            case "PLINEWID": db.Plinewid = val.GetDouble(); break;
            case "ORTHOMODE": db.Orthomode = val.GetInt32() != 0; break;
            case "MSLTSCALE":
            case "CANNOSCALE":
            case "ANNOALLVISIBLE":
            case "OSMODE":
                if (val.ValueKind == JsonValueKind.String)
                    Application.SetSystemVariable(name, val.GetString());
                else
                    Application.SetSystemVariable(name, Convert.ToInt16(val.GetInt32()));
                break;
        }
    }

    private static object ReadSysVarObject(Database db, string name) => name switch
    {
        "LTSCALE" => db.Ltscale,
        "CELTSCALE" => db.Celtscale,
        "PSLTSCALE" => db.Psltscale ? 1 : 0,
        "DIMSCALE" => db.Dimscale,
        "TEXTSIZE" => db.Textsize,
        "MIRRTEXT" => db.Mirrtext ? 1 : 0,
        "PDMODE" => db.Pdmode,
        "PDSIZE" => db.Pdsize,
        "FILLMODE" => db.Fillmode ? 1 : 0,
        "LWDISPLAY" => db.LineWeightDisplay ? 1 : 0,
        "PLINEWID" => db.Plinewid,
        "ORTHOMODE" => db.Orthomode ? 1 : 0,
        _ => Application.GetSystemVariable(name) ?? 0
    };

    private static Dictionary<string, AutoCadSysVarValueDto> ReadRequestedSysVars(Database db, AutoCadDocumentLifecycleRequest req)
    {
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        if (req.VariableNames is not null) foreach (var n in req.VariableNames) names.Add(ResolveCanonicalSysvarName(n));
        if (req.SysvarUpdates is not null) foreach (var k in req.SysvarUpdates.Keys) names.Add(ResolveCanonicalSysvarName(k));

        var result = new Dictionary<string, AutoCadSysVarValueDto>(StringComparer.OrdinalIgnoreCase);
        foreach (string name in names)
        {
            var spec = CadX2ValidationHelper.AllowedDraftingSysVars[name];
            object rawVal = ReadSysVarObject(db, name);
            JsonElement je = spec.ExpectedType switch
            {
                "string" => JsonSerializer.SerializeToElement(rawVal?.ToString() ?? string.Empty),
                "int" => JsonSerializer.SerializeToElement(Convert.ToInt32(rawVal, CultureInfo.InvariantCulture)),
                _ => JsonSerializer.SerializeToElement(Convert.ToDouble(rawVal, CultureInfo.InvariantCulture))
            };
            result[name] = new AutoCadSysVarValueDto
            {
                Value = je,
                ExpectedType = spec.ExpectedType,
                MinValue = spec.Min,
                MaxValue = spec.Max,
                Description = spec.Description
            };
        }
        return result;
    }

    private static bool VerifySysVarUpdates(Dictionary<string, JsonElement> updates, Dictionary<string, AutoCadSysVarValueDto> actual)
    {
        foreach (var kv in updates)
        {
            string k = ResolveCanonicalSysvarName(kv.Key);
            if (!actual.TryGetValue(k, out var dto)) return false;
            if (dto.ExpectedType == "string")
            {
                if (!string.Equals(dto.Value.GetString(), kv.Value.GetString(), StringComparison.OrdinalIgnoreCase)) return false;
            }
            else if (dto.ExpectedType == "int")
            {
                if (dto.Value.GetInt32() != kv.Value.GetInt32()) return false;
            }
            else
            {
                if (Math.Abs(dto.Value.GetDouble() - kv.Value.GetDouble()) > 1e-6) return false;
            }
        }
        return true;
    }

    private static AutoCadExtentsReportDto ComputeExtentsReport(Database db, bool includePerLayer, double iqrMultiplier)
    {
        var items = new List<(string Handle, string Type, string Layer, double MinX, double MinY, double MaxX, double MaxY, double Cx, double Cy)>();
        var perLayer = includePerLayer ? new Dictionary<string, AutoCadBbox2Dto>(StringComparer.OrdinalIgnoreCase) : null;

        using (Transaction tr = db.TransactionManager.StartTransaction())
        {
            var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
            var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
            foreach (ObjectId oid in ms)
            {
                if (oid.IsNull || oid.IsErased || tr.GetObject(oid, OpenMode.ForRead) is not Entity ent) continue;
                try
                {
                    Extents3d ext = ent.GeometricExtents;
                    double minX = ext.MinPoint.X, minY = ext.MinPoint.Y, maxX = ext.MaxPoint.X, maxY = ext.MaxPoint.Y;
                    if (!double.IsFinite(minX) || !double.IsFinite(minY) || !double.IsFinite(maxX) || !double.IsFinite(maxY)) continue;
                    items.Add((ent.Handle.ToString(), ent.GetRXClass()?.DxfName ?? ent.GetType().Name, ent.Layer, minX, minY, maxX, maxY, 0.5 * (minX + maxX), 0.5 * (minY + maxY)));
                    if (perLayer is not null)
                    {
                        if (!perLayer.TryGetValue(ent.Layer, out var lb))
                        {
                            perLayer[ent.Layer] = new AutoCadBbox2Dto { MinX = minX, MinY = minY, MaxX = maxX, MaxY = maxY };
                        }
                        else
                        {
                            lb.MinX = Math.Min(lb.MinX, minX); lb.MinY = Math.Min(lb.MinY, minY);
                            lb.MaxX = Math.Max(lb.MaxX, maxX); lb.MaxY = Math.Max(lb.MaxY, maxY);
                        }
                    }
                }
                catch { }
            }
            tr.Commit();
        }

        AutoCadBbox2Dto? totalExt = null;
        AutoCadBbox2Dto? coreExt = null;
        var outliers = new List<AutoCadOutlierEntityDto>();

        if (items.Count > 0)
        {
            totalExt = new AutoCadBbox2Dto
            {
                MinX = items.Min(x => x.MinX),
                MinY = items.Min(x => x.MinY),
                MaxX = items.Max(x => x.MaxX),
                MaxY = items.Max(x => x.MaxY)
            };

            if (items.Count >= 4)
            {
                var xs = items.Select(i => i.Cx).OrderBy(v => v).ToList();
                var ys = items.Select(i => i.Cy).OrderBy(v => v).ToList();
                double q1x = Percentile(xs, 0.25), q3x = Percentile(xs, 0.75);
                double q1y = Percentile(ys, 0.25), q3y = Percentile(ys, 0.75);
                double iqrX = Math.Max(q3x - q1x, 1e-3);
                double iqrY = Math.Max(q3y - q1y, 1e-3);
                double loX = q1x - iqrMultiplier * iqrX, hiX = q3x + iqrMultiplier * iqrX;
                double loY = q1y - iqrMultiplier * iqrY, hiY = q3y + iqrMultiplier * iqrY;

                var coreItems = items.Where(i => i.Cx >= loX && i.Cx <= hiX && i.Cy >= loY && i.Cy <= hiY).ToList();
                if (coreItems.Count > 0)
                {
                    coreExt = new AutoCadBbox2Dto
                    {
                        MinX = coreItems.Min(x => x.MinX),
                        MinY = coreItems.Min(x => x.MinY),
                        MaxX = coreItems.Max(x => x.MaxX),
                        MaxY = coreItems.Max(x => x.MaxY)
                    };
                    foreach (var it in items)
                    {
                        if (it.Cx < loX || it.Cx > hiX || it.Cy < loY || it.Cy > hiY)
                        {
                            double dx = it.Cx < coreExt.MinX ? coreExt.MinX - it.Cx : (it.Cx > coreExt.MaxX ? it.Cx - coreExt.MaxX : 0.0);
                            double dy = it.Cy < coreExt.MinY ? coreExt.MinY - it.Cy : (it.Cy > coreExt.MaxY ? it.Cy - coreExt.MaxY : 0.0);
                            outliers.Add(new AutoCadOutlierEntityDto
                            {
                                Handle = it.Handle,
                                EntityType = it.Type,
                                Layer = it.Layer,
                                DistanceFromCore = Math.Sqrt(dx * dx + dy * dy),
                                Bbox = new AutoCadBbox2Dto { MinX = it.MinX, MinY = it.MinY, MaxX = it.MaxX, MaxY = it.MaxY }
                            });
                        }
                    }
                }
            }
            coreExt ??= totalExt;
        }

        return new AutoCadExtentsReportDto
        {
            EvaluatedEntities = items.Count,
            TotalExtents = totalExt,
            CoreClusterExtents = coreExt,
            ConfiguredLimits = new AutoCadBbox2Dto
            {
                MinX = db.Limmin.X,
                MinY = db.Limmin.Y,
                MaxX = db.Limmax.X,
                MaxY = db.Limmax.Y
            },
            OutlierEntities = outliers,
            PerLayerExtents = perLayer
        };
    }

    private static double Percentile(List<double> sorted, double p)
    {
        double idx = p * (sorted.Count - 1);
        int lo = (int)Math.Floor(idx);
        int hi = Math.Min(sorted.Count - 1, lo + 1);
        double frac = idx - lo;
        return sorted[lo] * (1.0 - frac) + sorted[hi] * frac;
    }

    private static AutoCadDocumentApplyResponse ExecuteCreateFromTemplate(
        string instanceId,
        string docId,
        AutoCadDocumentLifecycleRequest inner)
    {
        string destPath = Path.GetFullPath(inner.FilePath!);
        if (File.Exists(destPath) && inner.Overwrite != true)
        {
            throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"Target drawing '{destPath}' already exists.");
        }
        string? dir = Path.GetDirectoryName(destPath);
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);

        using var sideDb = string.IsNullOrWhiteSpace(inner.TemplateFilePath)
            ? new Database(true, true)
            : new Database(false, true);

        if (!string.IsNullOrWhiteSpace(inner.TemplateFilePath))
        {
            string tpl = Path.GetFullPath(inner.TemplateFilePath);
            if (!File.Exists(tpl))
                throw new HostExecutionException("FILE_NOT_FOUND", $"Template '{tpl}' not found.");
            sideDb.ReadDwgFile(tpl, FileOpenMode.OpenForReadAndAllShare, true, null);
        }

        if (inner.Preset == "SI_MM_STRUCTURAL")
        {
            sideDb.Insunits = UnitsValue.Millimeters;
            sideDb.Measurement = MeasurementValue.Metric;
            EnsurePresetLayers(sideDb, [("S-GRID", 8), ("S-COLS", 1), ("S-WALL", 3), ("S-BEAM", 2), ("S-SLAB", 4), ("S-FNDN", 5), ("S-ANNO", 7)]);
        }
        else if (inner.Preset == "SI_M_CIVIL")
        {
            sideDb.Insunits = UnitsValue.Meters;
            sideDb.Measurement = MeasurementValue.Metric;
            EnsurePresetLayers(sideDb, [("C-SURV", 8), ("C-ROAD", 1), ("C-SITE", 3), ("C-ANNO", 7)]);
        }

        if (destPath.EndsWith(".dxf", StringComparison.OrdinalIgnoreCase))
            sideDb.DxfOut(destPath, 16, DwgVersion.Current);
        else
            sideDb.SaveAs(destPath, true, DwgVersion.Current, sideDb.SecurityParameters);

        var (bytesLen, shaHex) = VerifyOutputFileNonEmptyAndHash(destPath, "DWG/DXF");

        int readbackUnits = 0;
        using (var verifyDb = new Database(false, true))
        {
            if (destPath.EndsWith(".dxf", StringComparison.OrdinalIgnoreCase))
                verifyDb.DxfIn(destPath, null);
            else
                verifyDb.ReadDwgFile(destPath, FileOpenMode.OpenForReadAndAllShare, true, null);
            readbackUnits = (int)verifyDb.Insunits;
        }

        return new AutoCadDocumentApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            Action = "create_from_template",
            Succeeded = true,
            OutputPath = destPath,
            OutputSizeBytes = bytesLen,
            OutputSha256 = shaHex,
            UnitsConfig = new AutoCadUnitsConfigDto { InsunitsCode = readbackUnits, InsunitsName = ((UnitsValue)readbackUnits).ToString() },
            ReadbackVerified = true,
            Summary = $"Created drawing '{destPath}' from template/preset ({bytesLen} bytes, INSUNITS={readbackUnits})."
        };
    }

    private static void EnsurePresetLayers(Database db, (string Name, short ColorIdx)[] specs)
    {
        using Transaction tr = db.TransactionManager.StartTransaction();
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForWrite);
        foreach (var (name, colorIdx) in specs)
        {
            if (!lt.Has(name))
            {
                var ltr = new LayerTableRecord
                {
                    Name = name,
                    Color = Color.FromColorIndex(ColorMethod.ByAci, colorIdx)
                };
                lt.Add(ltr);
                tr.AddNewlyCreatedDBObject(ltr, true);
            }
        }
        tr.Commit();
    }

    private static AutoCadDocumentApplyResponse ExecuteRecoverAndVerify(
        string instanceId,
        string docId,
        AutoCadDocumentLifecycleRequest inner,
        string documentState,
        string expectedDigest)
    {
        string srcPath = Path.GetFullPath(inner.SourceFilePath!);
        string outPath = Path.GetFullPath(inner.FilePath!);
        if (!File.Exists(srcPath))
            throw new HostExecutionException("FILE_NOT_FOUND", $"Source drawing '{srcPath}' not found.");
        if (File.Exists(outPath) && inner.Overwrite != true)
            throw new HostExecutionException("OUTPUT_ALREADY_EXISTS", $"Recovered output '{outPath}' already exists.");
        string? outDir = Path.GetDirectoryName(outPath);
        if (!string.IsNullOrEmpty(outDir)) Directory.CreateDirectory(outDir);

        string preSrcSha = DrawingRecovery.Hash(srcPath);
        bool fix = inner.FixErrors ?? true;
        int purged = 0;
        int entityCount = 0;

        DrawingRecovery.Publish(srcPath, outPath, inner.Overwrite == true, documentState, expectedDigest, staged =>
        {
            using var sideDb = new Database(false, true);
            if (srcPath.EndsWith(".dxf", StringComparison.OrdinalIgnoreCase))
                sideDb.DxfIn(srcPath, null);
            else
                sideDb.ReadDwgFile(srcPath, FileOpenMode.OpenForReadAndAllShare, allowCPConversion: true, password: null);

            sideDb.Audit(fix, false);
            if (inner.PurgeUnreferenced == true)
            {
                ObjectIdCollection ids = CollectPurgeableIds(sideDb);
                using Transaction tr = sideDb.TransactionManager.StartTransaction();
                foreach (ObjectId oid in ids)
                {
                    DBObject obj = tr.GetObject(oid, OpenMode.ForWrite);
                    obj.Erase();
                    purged++;
                }
                tr.Commit();
            }
            entityCount = CountModelspaceEntities(sideDb);
            if (outPath.EndsWith(".dxf", StringComparison.OrdinalIgnoreCase))
                sideDb.DxfOut(staged, 16, DwgVersion.Current);
            else
                sideDb.SaveAs(staged, true, DwgVersion.Current, sideDb.SecurityParameters);
            return (entityCount, (int)sideDb.Insunits);
        }, staged =>
        {
            using var verifyDb = new Database(false, true);
            if (staged.EndsWith(".dxf", StringComparison.OrdinalIgnoreCase))
                verifyDb.DxfIn(staged, null);
            else
                verifyDb.ReadDwgFile(staged, FileOpenMode.OpenForReadAndAllShare, true, null);
            return (CountModelspaceEntities(verifyDb), (int)verifyDb.Insunits);
        });

        string postSrcSha = DrawingRecovery.Hash(srcPath);
        bool untouched = string.Equals(preSrcSha, postSrcSha, StringComparison.OrdinalIgnoreCase);
        if (!untouched)
        {
            throw new HostExecutionException("SOURCE_FILE_MUTATED", "Source drawing checksum changed unexpectedly during recover_and_verify.");
        }

        var (bytesLen, outSha) = VerifyOutputFileNonEmptyAndHash(outPath, "DWG/DXF");
        return new AutoCadDocumentApplyResponse
        {
            InstanceId = instanceId,
            DocumentId = docId,
            Action = "recover_and_verify",
            Succeeded = true,
            OutputPath = outPath,
            OutputSizeBytes = bytesLen,
            OutputSha256 = outSha,
            SourceSha256 = postSrcSha,
            SourceFileUntouched = untouched,
            EntitiesRecovered = entityCount,
            PurgedCount = purged,
            ReadbackVerified = true,
            Summary = $"Recovered copy written to '{outPath}' ({entityCount} modelspace entities, source SHA-256 unchanged)."
        };
    }
#endif
}
