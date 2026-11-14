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
    /// Strictly requires valid UTF-8 (with or without UTF-8 BOM).
    Utf8,
    /// Strictly requires UTF-8 starting with a UTF-8 BOM (`EF BB BF`).
    Utf8BomRequired,
    /// Explicitly decodes as strict Windows-1252 (`CP1252`), rejecting undefined bytes or conflicting BOMs.
    Windows1252,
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
    #[error("Unexpected UTF-16 BOM detected ({bom_kind}); XER must be decoded with explicit UTF-8 or Windows-1252 transcoding")]
    UnsupportedBom { bom_kind: &'static str },
    #[error("UTF-8 BOM detected when explicit Windows1252 encoding was requested; encoding is ambiguous")]
    BomEncodingConflict,
    #[error("Invalid UTF-8 sequence at byte offset {valid_up_to} under {mode:?} mode; specify XerEncoding::Windows1252 explicitly if this is a legacy CP1252 export")]
    InvalidOrAmbiguousUtf8 {
        valid_up_to: usize,
        mode: XerEncoding,
    },
    #[error("Undefined Windows-1252 byte 0x{byte:02X} at offset {offset}; lossy substitution is disallowed")]
    InvalidWindows1252Byte { offset: usize, byte: u8 },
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
            if has_utf8_bom {
                let text = std::str::from_utf8(&bytes[3..]).map_err(|e| {
                    XerEncodingError::InvalidOrAmbiguousUtf8 {
                        valid_up_to: 3 + e.valid_up_to(),
                        mode: requested,
                    }
                })?;
                Ok((text.to_string(), DetectedEncoding::Utf8Bom))
            } else {
                let text = std::str::from_utf8(bytes).map_err(|e| {
                    XerEncodingError::InvalidOrAmbiguousUtf8 {
                        valid_up_to: e.valid_up_to(),
                        mode: requested,
                    }
                })?;
                let detected = if bytes.is_ascii() {
                    DetectedEncoding::Utf8Ascii
                } else {
                    DetectedEncoding::Utf8WithoutBom
                };
                Ok((text.to_string(), detected))
            }
        }
        XerEncoding::Utf8 => {
            let slice = if has_utf8_bom { &bytes[3..] } else { bytes };
            let offset_base = if has_utf8_bom { 3 } else { 0 };
            let text = std::str::from_utf8(slice).map_err(|e| {
                XerEncodingError::InvalidOrAmbiguousUtf8 {
                    valid_up_to: offset_base + e.valid_up_to(),
                    mode: requested,
                }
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
            Ok((text.to_string(), DetectedEncoding::Utf8Bom))
        }
        XerEncoding::Windows1252 => {
            if has_utf8_bom {
                return Err(XerEncodingError::BomEncodingConflict);
            }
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
            Ok((out, DetectedEncoding::Windows1252Explicit))
        }
    }
}
