//! Strict, non-lossy text encoding validation, BOM inspection, SHA-256 hashing,
//! and bounded file security limits for Primavera P6 XER byte streams.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Exact Windows-1252 lookup table for bytes `0x80..=0x9F`.
/// Undefined code points (`0x81`, `0x8D`, `0x8F`, `0x90`, `0x9D`) are `None`
/// and are strictly rejected rather than lossily substituted.
const WIN1252_UPPER_80_9F: [Option<char>; 32] = [
    Some('\u{20AC}'), // 0x80 EUR
    None,             // 0x81 undefined
    Some('\u{201A}'), // 0x82
    Some('\u{0192}'), // 0x83
    Some('\u{201E}'), // 0x84
    Some('\u{2026}'), // 0x85
    Some('\u{2020}'), // 0x86
    Some('\u{2021}'), // 0x87
    Some('\u{02C6}'), // 0x88
    Some('\u{2030}'), // 0x89
    Some('\u{0160}'), // 0x8A
    Some('\u{2039}'), // 0x8B
    Some('\u{0152}'), // 0x8C
    None,             // 0x8D undefined
    Some('\u{017D}'), // 0x8E
    None,             // 0x8F undefined
    None,             // 0x90 undefined
    Some('\u{2018}'), // 0x91
    Some('\u{2019}'), // 0x92
    Some('\u{201C}'), // 0x93
    Some('\u{201D}'), // 0x94
    Some('\u{2022}'), // 0x95
    Some('\u{2013}'), // 0x96
    Some('\u{2014}'), // 0x97
    Some('\u{02DC}'), // 0x98
    Some('\u{2122}'), // 0x99
    Some('\u{0161}'), // 0x9A
    Some('\u{203A}'), // 0x9B
    Some('\u{0153}'), // 0x9C
    None,             // 0x9D undefined
    Some('\u{017E}'), // 0x9E
    Some('\u{0178}'), // 0x9F
];

/// Exact Windows-1254 (Turkish) lookup table for bytes `0x80..=0x9F`.
/// Undefined code points (`0x81`, `0x8D`, `0x8E`, `0x8F`, `0x90`, `0x9D`, `0x9E`)
/// are `None` and strictly rejected rather than lossily substituted.
const WIN1254_UPPER_80_9F: [Option<char>; 32] = [
    Some('\u{20AC}'), // 0x80 EUR
    None,             // 0x81 undefined
    Some('\u{201A}'), // 0x82
    Some('\u{0192}'), // 0x83
    Some('\u{201E}'), // 0x84
    Some('\u{2026}'), // 0x85
    Some('\u{2020}'), // 0x86
    Some('\u{2021}'), // 0x87
    Some('\u{02C6}'), // 0x88
    Some('\u{2030}'), // 0x89
    Some('\u{0160}'), // 0x8A
    Some('\u{2039}'), // 0x8B
    Some('\u{0152}'), // 0x8C
    None,             // 0x8D undefined
    None,             // 0x8E undefined in CP1254
    None,             // 0x8F undefined
    None,             // 0x90 undefined
    Some('\u{2018}'), // 0x91
    Some('\u{2019}'), // 0x92
    Some('\u{201C}'), // 0x93
    Some('\u{201D}'), // 0x94
    Some('\u{2022}'), // 0x95
    Some('\u{2013}'), // 0x96
    Some('\u{2014}'), // 0x97
    Some('\u{02DC}'), // 0x98
    Some('\u{2122}'), // 0x99
    Some('\u{0161}'), // 0x9A
    Some('\u{203A}'), // 0x9B
    Some('\u{0153}'), // 0x9C
    None,             // 0x9D undefined
    None,             // 0x9E undefined in CP1254
    Some('\u{0178}'), // 0x9F
];

/// Requested character encoding mode for reading XER files.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum XerEncoding {
    /// Detects UTF-8 BOM or strictly validates BOM-less UTF-8; never guesses legacy encodings silently.
    #[default]
    Auto,
    /// Detects UTF-8 first, then applies deterministic CP1254 vs CP1252 fallback detection while
    /// emitting explicit provenance/audit warnings whenever non-UTF-8 legacy decoding is used.
    #[serde(alias = "heuristic", alias = "auto_legacy")]
    AutoWithLegacyFallback,
    /// Strictly requires valid UTF-8 (with or without UTF-8 BOM).
    Utf8,
    /// Strictly requires UTF-8 starting with a UTF-8 BOM (`EF BB BF`).
    Utf8BomRequired,
    /// Explicitly decodes as strict Windows-1252 (`CP1252`), rejecting undefined bytes or conflicting BOMs.
    #[serde(alias = "cp1252", alias = "windows-1252")]
    Windows1252,
    /// Explicitly decodes as strict Turkish Windows-1254 (`CP1254`), mapping Turkish code points
    /// (`Ğ/İ/Ş/ğ/ı/ş`) cleanly and rejecting undefined CP1254 bytes or conflicting BOMs.
    #[serde(
        alias = "cp1254",
        alias = "windows-1254",
        alias = "iso-8859-9",
        alias = "latin5"
    )]
    Windows1254,
}

/// Exact encoding classification recorded in import provenance and audit metadata.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DetectedEncoding {
    /// Decoded via explicit UTF-8 BOM (`EF BB BF`) and validated UTF-8 body.
    Utf8Bom,
    /// Validated BOM-less UTF-8 consisting solely of 7-bit ASCII bytes.
    Utf8Ascii,
    /// Validated BOM-less UTF-8 containing multi-byte UTF-8 sequences.
    Utf8WithoutBom,
    /// Explicitly decoded using `XerEncoding::Windows1252`.
    Windows1252Explicit,
    /// Explicitly decoded using `XerEncoding::Windows1254` (Turkish).
    Windows1254Explicit,
    /// Heuristically decoded as Windows-1252 under `AutoWithLegacyFallback` with explicit warning.
    Windows1252Heuristic,
    /// Heuristically decoded as Turkish Windows-1254 under `AutoWithLegacyFallback` with explicit warning.
    Windows1254Heuristic,
}

/// Configurable security and memory bounds enforced while parsing untrusted XER payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XerSecurityLimits {
    pub max_file_bytes: usize,
    pub max_tables: usize,
    pub max_total_rows: usize,
    pub max_rows_per_table: usize,
    pub max_fields_per_row: usize,
    pub max_field_bytes: usize,
    pub max_line_bytes: usize,
    pub max_parsed_bytes: usize,
}

impl Default for XerSecurityLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 64 * 1024 * 1024,
            max_tables: 512,
            max_total_rows: 1_000_000,
            max_rows_per_table: 500_000,
            max_fields_per_row: 512,
            max_field_bytes: 1_048_576,
            max_line_bytes: 4 * 1024 * 1024,
            max_parsed_bytes: 128 * 1024 * 1024,
        }
    }
}

/// Errors arising from file security limits or strict non-lossy encoding checks.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum XerEncodingError {
    #[error("XER payload is empty (0 bytes)")]
    EmptyInput,
    #[error("XER payload size {actual} bytes exceeds max_file_bytes limit {limit}")]
    FileSizeLimitExceeded { actual: usize, limit: usize },
    #[error("Expected UTF-8 BOM (`EF BB BF`) under Utf8BomRequired mode")]
    MissingUtf8Bom,
    #[error("Unexpected UTF-16 BOM detected ({bom_kind}); XER must be decoded with explicit UTF-8, Windows-1252, or Windows-1254 transcoding")]
    UnsupportedBom { bom_kind: &'static str },
    #[error("UTF-8 BOM detected when explicit single-byte Windows encoding was requested; encoding is ambiguous")]
    BomEncodingConflict,
    #[error("Invalid UTF-8 sequence at byte offset {valid_up_to} under {mode:?} mode; specify XerEncoding::Windows1254 (Turkish), XerEncoding::Windows1252, or XerEncoding::AutoWithLegacyFallback if this is a legacy CP1252/CP1254 export")]
    InvalidOrAmbiguousUtf8 {
        valid_up_to: usize,
        mode: XerEncoding,
    },
    #[error("Undefined Windows-1252 byte 0x{byte:02X} at offset {offset}; lossy substitution is disallowed")]
    InvalidWindows1252Byte { offset: usize, byte: u8 },
    #[error("Undefined Windows-1254 byte 0x{byte:02X} at offset {offset}; lossy substitution is disallowed")]
    InvalidWindows1254Byte { offset: usize, byte: u8 },
    #[error("Byte 0x{byte:02X} at offset {offset} is invalid UTF-8 and undefined in both Windows-1254 and Windows-1252")]
    UnrecognizedLegacyEncoding { offset: usize, byte: u8 },
    #[error("Character '{ch}' (U+{code:04X}) at char offset {offset} cannot be encoded as {encoding:?} without lossy substitution")]
    UnencodableCharacter {
        offset: usize,
        ch: char,
        code: u32,
        encoding: XerEncoding,
    },
}

/// Computes lowercase hex SHA-256 over the original supplied XER file bytes.
pub fn compute_xer_bytes_sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Decodes raw XER bytes strictly without lossy replacement, returning the decoded text and
/// verified encoding classification.
pub fn decode_xer_bytes(
    bytes: &[u8],
    requested: XerEncoding,
    limits: &XerSecurityLimits,
) -> Result<(String, DetectedEncoding), XerEncodingError> {
    let (decoded, detected, _warnings) = decode_xer_bytes_with_warnings(bytes, requested, limits)?;
    Ok((decoded, detected))
}

/// Decodes raw XER bytes and also returns any non-fatal heuristic encoding fallback or ambiguity warnings.
pub fn decode_xer_bytes_with_warnings(
    bytes: &[u8],
    requested: XerEncoding,
    limits: &XerSecurityLimits,
) -> Result<(String, DetectedEncoding, Vec<String>), XerEncodingError> {
    if bytes.len() > limits.max_file_bytes {
        return Err(XerEncodingError::FileSizeLimitExceeded {
            actual: bytes.len(),
            limit: limits.max_file_bytes,
        });
    }
    if bytes.is_empty() {
        return Err(XerEncodingError::EmptyInput);
    }

    if bytes.starts_with(&[0xFF, 0xFE]) {
        return Err(XerEncodingError::UnsupportedBom {
            bom_kind: "UTF-16 LE",
        });
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return Err(XerEncodingError::UnsupportedBom {
            bom_kind: "UTF-16 BE",
        });
    }

    let has_utf8_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);

    match requested {
        XerEncoding::Auto => {
            let (text, detected) = decode_strict_utf8(bytes, has_utf8_bom, requested)?;
            Ok((text, detected, Vec::new()))
        }
        XerEncoding::AutoWithLegacyFallback => {
            if has_utf8_bom {
                let (text, detected) = decode_strict_utf8(bytes, true, requested)?;
                return Ok((text, detected, Vec::new()));
            }
            if let Ok((text, detected)) = decode_strict_utf8(bytes, false, requested) {
                return Ok((text, detected, Vec::new()));
            }
            decode_legacy_with_heuristic(bytes)
        }
        XerEncoding::Utf8 => {
            let (text, detected) = decode_strict_utf8(bytes, has_utf8_bom, requested)?;
            Ok((text, detected, Vec::new()))
        }
        XerEncoding::Utf8BomRequired => {
            if !has_utf8_bom {
                return Err(XerEncodingError::MissingUtf8Bom);
            }
            let text = std::str::from_utf8(&bytes[3..]).map_err(|e| {
                XerEncodingError::InvalidOrAmbiguousUtf8 {
                    valid_up_to: 3 + e.valid_up_to(),
                    mode: requested,
                }
            })?;
            Ok((text.to_string(), DetectedEncoding::Utf8Bom, Vec::new()))
        }
        XerEncoding::Windows1252 => {
            if has_utf8_bom {
                return Err(XerEncodingError::BomEncodingConflict);
            }
            let out = decode_windows_1252(bytes)?;
            Ok((out, DetectedEncoding::Windows1252Explicit, Vec::new()))
        }
        XerEncoding::Windows1254 => {
            if has_utf8_bom {
                return Err(XerEncodingError::BomEncodingConflict);
            }
            let out = decode_windows_1254(bytes)?;
            Ok((out, DetectedEncoding::Windows1254Explicit, Vec::new()))
        }
    }
}

/// Encodes XER text strictly into the requested character encoding without lossy substitution.
pub fn encode_xer_text(
    text: &str,
    encoding: XerEncoding,
) -> Result<(Vec<u8>, DetectedEncoding), XerEncodingError> {
    match encoding {
        XerEncoding::Auto | XerEncoding::AutoWithLegacyFallback | XerEncoding::Utf8 => {
            let detected = if text.is_ascii() {
                DetectedEncoding::Utf8Ascii
            } else {
                DetectedEncoding::Utf8WithoutBom
            };
            Ok((text.as_bytes().to_vec(), detected))
        }
        XerEncoding::Utf8BomRequired => {
            let mut out = Vec::with_capacity(3 + text.len());
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(text.as_bytes());
            Ok((out, DetectedEncoding::Utf8Bom))
        }
        XerEncoding::Windows1252 => {
            let out = encode_windows_1252(text)?;
            Ok((out, DetectedEncoding::Windows1252Explicit))
        }
        XerEncoding::Windows1254 => {
            let out = encode_windows_1254(text)?;
            Ok((out, DetectedEncoding::Windows1254Explicit))
        }
    }
}

fn encode_upper_80_9f(ch: char, table: &[Option<char>; 32]) -> Option<u8> {
    table
        .iter()
        .position(|entry| *entry == Some(ch))
        .map(|idx| 0x80 + idx as u8)
}

fn encode_windows_1252(text: &str) -> Result<Vec<u8>, XerEncodingError> {
    let mut out = Vec::with_capacity(text.len());
    for (offset, ch) in text.chars().enumerate() {
        let code = ch as u32;
        let byte = if code < 0x80 || (0xA0..=0xFF).contains(&code) {
            code as u8
        } else if let Some(b) = encode_upper_80_9f(ch, &WIN1252_UPPER_80_9F) {
            b
        } else {
            return Err(XerEncodingError::UnencodableCharacter {
                offset,
                ch,
                code,
                encoding: XerEncoding::Windows1252,
            });
        };
        out.push(byte);
    }
    Ok(out)
}

fn encode_windows_1254(text: &str) -> Result<Vec<u8>, XerEncodingError> {
    let mut out = Vec::with_capacity(text.len());
    for (offset, ch) in text.chars().enumerate() {
        let code = ch as u32;
        let byte = match ch {
            '\u{011E}' => 0xD0, // Ğ
            '\u{0130}' => 0xDD, // İ
            '\u{015E}' => 0xDE, // Ş
            '\u{011F}' => 0xF0, // ğ
            '\u{0131}' => 0xFD, // ı
            '\u{015F}' => 0xFE, // ş
            _ if code < 0x80 => code as u8,
            _ if (0xA0..=0xFF).contains(&code)
                && !matches!(code as u8, 0xD0 | 0xDD | 0xDE | 0xF0 | 0xFD | 0xFE) =>
            {
                code as u8
            }
            _ => encode_upper_80_9f(ch, &WIN1254_UPPER_80_9F).ok_or(
                XerEncodingError::UnencodableCharacter {
                    offset,
                    ch,
                    code,
                    encoding: XerEncoding::Windows1254,
                },
            )?,
        };
        out.push(byte);
    }
    Ok(out)
}

fn decode_strict_utf8(
    bytes: &[u8],
    has_utf8_bom: bool,
    mode: XerEncoding,
) -> Result<(String, DetectedEncoding), XerEncodingError> {
    let slice = if has_utf8_bom { &bytes[3..] } else { bytes };
    let offset_base = if has_utf8_bom { 3 } else { 0 };
    let text =
        std::str::from_utf8(slice).map_err(|e| XerEncodingError::InvalidOrAmbiguousUtf8 {
            valid_up_to: offset_base + e.valid_up_to(),
            mode,
        })?;
    let detected = if has_utf8_bom {
        DetectedEncoding::Utf8Bom
    } else if slice.is_ascii() {
        DetectedEncoding::Utf8Ascii
    } else {
        DetectedEncoding::Utf8WithoutBom
    };
    Ok((text.to_string(), detected))
}

fn decode_windows_1252(bytes: &[u8]) -> Result<String, XerEncodingError> {
    let mut out = String::with_capacity(bytes.len());
    for (offset, &b) in bytes.iter().enumerate() {
        let ch = if b < 0x80 {
            b as char
        } else if b >= 0xA0 {
            char::from(b)
        } else {
            WIN1252_UPPER_80_9F[usize::from(b - 0x80)]
                .ok_or(XerEncodingError::InvalidWindows1252Byte { offset, byte: b })?
        };
        out.push(ch);
    }
    Ok(out)
}

fn decode_windows_1254(bytes: &[u8]) -> Result<String, XerEncodingError> {
    let mut out = String::with_capacity(bytes.len());
    for (offset, &b) in bytes.iter().enumerate() {
        let ch = match b {
            0x00..=0x7F => b as char,
            0x80..=0x9F => WIN1254_UPPER_80_9F[usize::from(b - 0x80)]
                .ok_or(XerEncodingError::InvalidWindows1254Byte { offset, byte: b })?,
            0xD0 => '\u{011E}', // Ğ
            0xDD => '\u{0130}', // İ
            0xDE => '\u{015E}', // Ş
            0xF0 => '\u{011F}', // ğ
            0xFD => '\u{0131}', // ı
            0xFE => '\u{015F}', // ş
            _ => char::from(b),
        };
        out.push(ch);
    }
    Ok(out)
}

fn decode_legacy_with_heuristic(
    bytes: &[u8],
) -> Result<(String, DetectedEncoding, Vec<String>), XerEncodingError> {
    let cp1254_res = decode_windows_1254(bytes);
    let cp1252_res = decode_windows_1252(bytes);
    let turkish_signature_count = bytes
        .iter()
        .filter(|&&b| matches!(b, 0xD0 | 0xDD | 0xDE | 0xF0 | 0xFD | 0xFE))
        .count();

    match (cp1254_res, cp1252_res) {
        (Ok(text54), Ok(text52)) => {
            if turkish_signature_count > 0 {
                Ok((
                    text54,
                    DetectedEncoding::Windows1254Heuristic,
                    vec![format!(
                        "Non-UTF-8 XER bytes include {turkish_signature_count} byte(s) differing between Windows-1254 (Ğ/İ/Ş/ğ/ı/ş) and Windows-1252 (Ð/Ý/Þ/ð/ý/þ); decoded heuristically as Windows-1254. Re-run with explicit encoding='windows1254' or 'windows1252' to eliminate ambiguity."
                    )],
                ))
            } else {
                Ok((
                    text52,
                    DetectedEncoding::Windows1252Heuristic,
                    vec![
                        "Non-UTF-8 XER bytes are valid in both Windows-1252 and Windows-1254 without distinguishing Turkish characters (e.g. Ç/ç/Ö/ö/Ü/ü); decoded heuristically as Windows-1252. Pass explicit encoding='windows1252' or 'windows1254' to record authoritative code page.".to_string(),
                    ],
                ))
            }
        }
        (Err(e54), Ok(text52)) => {
            let reason = format!(
                "Non-UTF-8 XER bytes decoded heuristically as Windows-1252 ({e54}); pass explicit encoding='windows1252' to confirm."
            );
            Ok((text52, DetectedEncoding::Windows1252Heuristic, vec![reason]))
        }
        (Ok(text54), Err(e52)) => {
            let reason = format!(
                "Non-UTF-8 XER bytes decoded heuristically as Windows-1254 ({e52}); pass explicit encoding='windows1254' to confirm."
            );
            Ok((text54, DetectedEncoding::Windows1254Heuristic, vec![reason]))
        }
        (Err(_), Err(XerEncodingError::InvalidWindows1252Byte { offset, byte })) => {
            Err(XerEncodingError::UnrecognizedLegacyEncoding { offset, byte })
        }
        (Err(e), Err(_)) => Err(e),
    }
}
