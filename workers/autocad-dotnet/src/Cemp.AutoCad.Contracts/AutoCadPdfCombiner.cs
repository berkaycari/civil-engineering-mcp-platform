using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;

namespace Cemp.AutoCad.Contracts;

/// <summary>
/// Deterministic, zero-dependency merger for classic xref-table PDF files emitted by AutoCAD
/// (`DWG To PDF.pc3` / `pdfplot*.hdi`), preserving binary content streams and per-page `/MediaBox` dimensions.
/// </summary>
public static partial class AutoCadPdfCombiner
{
    [GeneratedRegex(@"(?:^|\s)(\d+)\s+(\d+)\s+obj\b", RegexOptions.Compiled)]
    private static partial Regex ObjHeaderRegex();

    [GeneratedRegex(@"startxref\s+(\d+)\s+%%EOF", RegexOptions.Compiled)]
    private static partial Regex StartXrefRegex();

    [GeneratedRegex(@"(\d+)\s+0\s+R\b", RegexOptions.Compiled)]
    private static partial Regex IndirectRefRegex();

    [GeneratedRegex(@"/Root\s+(\d+)\s+0\s+R\b", RegexOptions.Compiled)]
    private static partial Regex RootRefRegex();

    [GeneratedRegex(@"/Pages\s+(\d+)\s+0\s+R\b", RegexOptions.Compiled)]
    private static partial Regex PagesRefRegex();

    [GeneratedRegex(@"/Type\s*/Page(?![A-Za-z0-9_])", RegexOptions.Compiled)]
    private static partial Regex IsPageDictRegex();

    [GeneratedRegex(@"/Type\s*/Pages\b", RegexOptions.Compiled)]
    private static partial Regex IsPagesDictRegex();

    [GeneratedRegex(@"/Parent\s+\d+\s+0\s+R\b", RegexOptions.Compiled)]
    private static partial Regex ParentRefRegex();

    [GeneratedRegex(@"/MediaBox\s*\[\s*[^\]]+\]", RegexOptions.Compiled)]
    private static partial Regex MediaBoxPropRegex();

    public static void MergePdfFiles(IReadOnlyList<string> inputPdfPaths, string outputPdfPath)
    {
        if (inputPdfPaths is null || inputPdfPaths.Count == 0)
        {
            throw new ProtocolValidationException("ERR_NO_PDF_INPUTS", "MergePdfFiles requires at least one input PDF.");
        }
        foreach (string p in inputPdfPaths)
        {
            if (string.IsNullOrWhiteSpace(p) || !File.Exists(p))
            {
                throw new ProtocolValidationException("ERR_MISSING_PDF", $"Input PDF '{p}' does not exist.");
            }
        }

        if (inputPdfPaths.Count == 1)
        {
            byte[] single = File.ReadAllBytes(inputPdfPaths[0]);
            _ = CadX4ValidationHelper.ParsePdfMediaBoxMm(single);
            File.WriteAllBytes(outputPdfPath, single);
            return;
        }

        // Fixed IDs: 1 = Catalog, 2 = Pages, 3 = Info; per-doc objects allocated sequentially starting at 4.
        int nextAllocatedId = 4;
        var combinedPageIds = new List<int>();
        var emittedObjects = new List<(int Id, byte[] BodyBytes)>();

        foreach (string path in inputPdfPaths)
        {
            byte[] raw = File.ReadAllBytes(path);
            _ = CadX4ValidationHelper.ParsePdfMediaBoxMm(raw);
            string text = Encoding.Latin1.GetString(raw);

            var objs = ExtractXrefObjects(raw, text);
            int? rootId = FindRootObjectId(text);
            int? docPagesId = rootId is int rid && objs.TryGetValue(rid, out var rootObj)
                ? FindPagesObjectId(Encoding.Latin1.GetString(rootObj))
                : null;
            string? inheritedMediaBox = docPagesId is int pid && objs.TryGetValue(pid, out var pagesObj)
                ? ExtractMediaBoxSlice(Encoding.Latin1.GetString(pagesObj))
                : null;

            // Map every kept object ID in this source PDF to a unique ID in the merged document.
            var idMap = new Dictionary<int, int>();
            var orderedOldIds = objs.Keys.OrderBy(k => k).ToList();
            foreach (int oldId in orderedOldIds)
            {
                if (oldId == rootId || oldId == docPagesId) continue;
                idMap[oldId] = nextAllocatedId++;
            }

            foreach (int oldId in orderedOldIds)
            {
                if (!idMap.TryGetValue(oldId, out int newId)) continue;
                byte[] slice = objs[oldId];
                byte[] rewritten = RewriteObjectBytes(slice, newId, idMap, combinedPageIds, inheritedMediaBox);
                emittedObjects.Add((newId, rewritten));
            }
        }

        if (combinedPageIds.Count == 0)
        {
            throw new ProtocolValidationException("ERR_PDF_NO_PAGES_MERGED", "No /Type /Page objects could be extracted during PDF merge.");
        }

        using var outMs = new MemoryStream();
        void WriteAscii(string s)
        {
            byte[] b = Encoding.Latin1.GetBytes(s);
            outMs.Write(b, 0, b.Length);
        }

        // PDF 1.7 header + binary comment marker
        outMs.Write("%PDF-1.7\n%\xE2\xE3\xCF\xD3\n"u8);

        var offsets = new SortedDictionary<int, long>();

        offsets[1] = outMs.Position;
        WriteAscii("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

        offsets[2] = outMs.Position;
        string kidsStr = string.Join(" ", combinedPageIds.Select(pid => $"{pid} 0 R"));
        WriteAscii($"2 0 obj\n<< /Type /Pages /Count {combinedPageIds.Count} /Kids [ {kidsStr} ] >>\nendobj\n");

        offsets[3] = outMs.Position;
        WriteAscii("3 0 obj\n<< /Producer (CEMP AutoCAD 2027 Batch Plot Merger) >>\nendobj\n");

        foreach (var (objId, bodyBytes) in emittedObjects)
        {
            offsets[objId] = outMs.Position;
            outMs.Write(bodyBytes, 0, bodyBytes.Length);
            if (bodyBytes.Length == 0 || bodyBytes[^1] != (byte)'\n')
            {
                outMs.WriteByte((byte)'\n');
            }
        }

        int totalSize = (offsets.Count > 0 ? offsets.Keys.Max() : 3) + 1;
        long xrefPos = outMs.Position;
        WriteAscii($"xref\n0 {totalSize}\n");
        WriteAscii("0000000000 65535 f \n");
        for (int i = 1; i < totalSize; i++)
        {
            if (offsets.TryGetValue(i, out long off))
            {
                WriteAscii($"{off:D10} 00000 n \n");
            }
            else
            {
                WriteAscii("0000000000 65535 f \n");
            }
        }
        WriteAscii($"trailer\n<< /Size {totalSize} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xrefPos}\n%%EOF\n");

        byte[] mergedBytes = outMs.ToArray();
        var check = CadX4ValidationHelper.ParsePdfMediaBoxMm(mergedBytes);
        if (check.PageCount != combinedPageIds.Count)
        {
            throw new ProtocolValidationException("ERR_PDF_MERGE_VERIFY_FAILED",
                $"Merged PDF expected {combinedPageIds.Count} page(s), parsed {check.PageCount}.");
        }
        File.WriteAllBytes(outputPdfPath, mergedBytes);
    }

    private static Dictionary<int, byte[]> ExtractXrefObjects(byte[] raw, string text)
    {
        var sxMatches = StartXrefRegex().Matches(text);
        if (sxMatches.Count == 0 || !int.TryParse(sxMatches[^1].Groups[1].Value, CultureInfo.InvariantCulture, out int xrefStart))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_PDF_XREF", "Input PDF lacks classic startxref offset table.");
        }
        if (xrefStart <= 0 || xrefStart >= raw.Length)
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_PDF_XREF", "Invalid startxref offset in input PDF.");
        }

        string xrefSection = text[xrefStart..];
        if (!xrefSection.TrimStart().StartsWith("xref", StringComparison.Ordinal))
        {
            throw new ProtocolValidationException("ERR_UNSUPPORTED_PDF_XREF", "Compressed PDF XRef streams are not supported by simple combiner; expected classic xref table.");
        }

        var entries = new List<(int Offset, int Id)>();
        using (var sr = new StringReader(xrefSection))
        {
            _ = sr.ReadLine(); // "xref"
            while (sr.ReadLine() is string line)
            {
                string trimmed = line.Trim();
                if (trimmed.StartsWith("trailer", StringComparison.Ordinal)) break;
                if (string.IsNullOrWhiteSpace(trimmed)) continue;

                string[] parts = trimmed.Split(' ', StringSplitOptions.RemoveEmptyEntries);
                if (parts.Length == 2 && int.TryParse(parts[0], out int firstId) && int.TryParse(parts[1], out int count))
                {
                    for (int k = 0; k < count; k++)
                    {
                        string? row = sr.ReadLine();
                        if (row is null) break;
                        string[] rParts = row.Trim().Split(' ', StringSplitOptions.RemoveEmptyEntries);
                        if (rParts.Length >= 3 && rParts[2] == "n" && int.TryParse(rParts[0], out int off) && off > 0 && off < xrefStart)
                        {
                            entries.Add((off, firstId + k));
                        }
                    }
                }
            }
        }

        entries.Sort((a, b) => a.Offset.CompareTo(b.Offset));
        var result = new Dictionary<int, byte[]>();
        for (int i = 0; i < entries.Count; i++)
        {
            int start = entries[i].Offset;
            int end = (i + 1 < entries.Count) ? entries[i + 1].Offset : xrefStart;
            if (end <= start) continue;
            byte[] slice = new byte[end - start];
            Buffer.BlockCopy(raw, start, slice, 0, slice.Length);
            result[entries[i].Id] = slice;
        }
        return result;
    }

    private static int? FindRootObjectId(string text)
    {
        int trailerPos = text.LastIndexOf("trailer", StringComparison.Ordinal);
        if (trailerPos < 0) return null;
        var m = RootRefRegex().Match(text[trailerPos..]);
        return m.Success && int.TryParse(m.Groups[1].Value, out int id) ? id : null;
    }

    private static int? FindPagesObjectId(string rootText)
    {
        var m = PagesRefRegex().Match(rootText);
        return m.Success && int.TryParse(m.Groups[1].Value, out int id) ? id : null;
    }

    private static string? ExtractMediaBoxSlice(string pagesText)
    {
        var m = MediaBoxPropRegex().Match(pagesText);
        return m.Success ? m.Value : null;
    }

    private static byte[] RewriteObjectBytes(
        byte[] rawSlice,
        int newId,
        Dictionary<int, int> idMap,
        List<int> combinedPageIds,
        string? inheritedMediaBox)
    {
        string sliceText = Encoding.Latin1.GetString(rawSlice);

        // Preserve stream binary payload completely untouched if "stream" token appears in header.
        int streamIdx = FindStreamKeywordIndex(sliceText);
        string headerPart = streamIdx >= 0 ? sliceText[..streamIdx] : sliceText;
        byte[]? tailBytes = null;
        if (streamIdx >= 0)
        {
            tailBytes = new byte[rawSlice.Length - streamIdx];
            Buffer.BlockCopy(rawSlice, streamIdx, tailBytes, 0, tailBytes.Length);
        }

        // Replace leading "<oldId> <gen> obj" with "<newId> 0 obj"
        var hdrMatch = ObjHeaderRegex().Match(headerPart);
        if (hdrMatch.Success)
        {
            headerPart = string.Concat(headerPart.AsSpan(0, hdrMatch.Index), $"{newId} 0 obj", headerPart.AsSpan(hdrMatch.Index + hdrMatch.Length));
        }

        // Rewrite indirect references inside dictionary header only (never touch compressed stream bytes)
        bool isPage = streamIdx < 0 && IsPageDictRegex().IsMatch(headerPart) && !IsPagesDictRegex().IsMatch(headerPart);
        if (isPage)
        {
            combinedPageIds.Add(newId);
            if (!MediaBoxPropRegex().IsMatch(headerPart) && !string.IsNullOrEmpty(inheritedMediaBox))
            {
                int dictEnd = headerPart.LastIndexOf(">>", StringComparison.Ordinal);
                if (dictEnd > 0)
                {
                    headerPart = string.Concat(headerPart.AsSpan(0, dictEnd), $" {inheritedMediaBox} ", headerPart.AsSpan(dictEnd));
                }
            }
        }

        headerPart = IndirectRefRegex().Replace(headerPart, m =>
        {
            if (int.TryParse(m.Groups[1].Value, CultureInfo.InvariantCulture, out int oldTarget)
                && idMap.TryGetValue(oldTarget, out int mappedTarget))
            {
                return $"{mappedTarget} 0 R";
            }
            return m.Value;
        });

        if (isPage)
        {
            headerPart = ParentRefRegex().Replace(headerPart, "/Parent 2 0 R");
        }

        byte[] hdrBytes = Encoding.Latin1.GetBytes(headerPart);
        if (tailBytes is null)
        {
            return hdrBytes;
        }
        byte[] combined = new byte[hdrBytes.Length + tailBytes.Length];
        Buffer.BlockCopy(hdrBytes, 0, combined, 0, hdrBytes.Length);
        Buffer.BlockCopy(tailBytes, 0, combined, hdrBytes.Length, tailBytes.Length);
        return combined;
    }

    private static int FindStreamKeywordIndex(string text)
    {
        int idx = text.IndexOf("\nstream", StringComparison.Ordinal);
        if (idx >= 0) return idx + 1;
        idx = text.IndexOf("\rstream", StringComparison.Ordinal);
        if (idx >= 0) return idx + 1;
        idx = text.IndexOf(">>stream", StringComparison.Ordinal);
        return idx >= 0 ? idx + 2 : -1;
    }
}
