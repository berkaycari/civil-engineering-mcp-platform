//! Deterministic state-machine parser for Primavera P6 `.xer` files.
//!
//! Grammar rules enforced explicitly:
//! - First non-empty line MUST be `ERMHDR\t...` with at least the XER version field.
//! - Every table block follows `%T\t<TABLE_NAME>`, then `%F\t<COL1>\t<COL2>...`,
//!   followed by zero or more `%R\t<VAL1>\t<VAL2>...` lines.
//! - Consecutive `\t` delimiters ALWAYS preserve empty string values; fields are
//!   never collapsed or shifted.
//! - File ends with `%E`. Trailing non-empty data after `%E` is flagged or rejected.
//! - Duplicate tables, duplicate columns, unknown record tags, and field-count
//!   mismatches are handled explicitly according to [`XerParseMode`].

use crate::encoding::{compute_xer_bytes_sha256, decode_xer_bytes_with_warnings, XerEncodingError};
use crate::xer_model::{
    XerAuditCategory, XerAuditIssue, XerAuditSeverity, XerDocument, XerHeader, XerParseMode,
    XerReadOptions, XerRow, XerTable, XER_DOCUMENT_SCHEMA_VERSION,
};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Errors raised by the XER parser in [`XerParseMode::Strict`] or unrecoverable
/// security/header failures.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum XerParseError {
    #[error(transparent)]
    Encoding(#[from] XerEncodingError),
    #[error("XER input is empty or contains no records")]
    EmptyInput,
    #[error("Line {line} exceeds max_line_bytes limit ({len} > {max})")]
    LineTooLong { line: usize, len: usize, max: usize },
    #[error("Decoded XER stream exceeds max_parsed_bytes limit ({len} > {max})")]
    ParsedSizeLimitExceeded { len: usize, max: usize },
    #[error("Missing or invalid ERMHDR header on first record (line {line})")]
    InvalidErmhdr { line: usize, detail: String },
    #[error("Malformed XER syntax at line {line} [{code}]: {message}")]
    SyntaxError {
        line: usize,
        code: &'static str,
        message: String,
    },
    #[error("Security bound exceeded [{code}]: {message}")]
    SecurityLimitExceeded { code: &'static str, message: String },
    #[error("XER file is missing required '%E' end-of-file marker")]
    MissingEndMarker,
    #[error("Missing table columns ('%F') for table '{table}' declared at line {line}")]
    MissingTableColumns { table: String, line: usize },
    #[error(
        "Field count mismatch in table '{table}' row {row_index} (line {line}): expected {expected}, found {actual}"
    )]
    FieldCountMismatch {
        table: String,
        row_index: usize,
        line: usize,
        expected: usize,
        actual: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParserState {
    ExpectHeader,
    BeforeTable,
    ExpectFields(PendingTable),
    InRows(ActiveTable),
    AfterEndMarker { end_line: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingTable {
    name: String,
    table_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveTable {
    name: String,
    table_line: usize,
    fields_line: usize,
    columns: Vec<String>,
    duplicate_columns: Vec<String>,
    rows: Vec<XerRow>,
}

/// Parses raw `.xer` bytes into a lossless typed [`XerDocument`].
pub fn parse_xer_bytes(
    bytes: &[u8],
    options: &XerReadOptions,
) -> Result<XerDocument, XerParseError> {
    let source_sha256 = compute_xer_bytes_sha256(bytes);
    let (decoded, detected_encoding, encoding_warnings) =
        decode_xer_bytes_with_warnings(bytes, options.encoding, &options.limits)?;

    if decoded.len() > options.limits.max_parsed_bytes {
        return Err(XerParseError::ParsedSizeLimitExceeded {
            len: decoded.len(),
            max: options.limits.max_parsed_bytes,
        });
    }

    let mut state = ParserState::ExpectHeader;
    let mut header: Option<XerHeader> = None;
    let mut tables: BTreeMap<String, XerTable> = BTreeMap::new();
    let mut table_order: Vec<String> = Vec::new();
    let mut total_rows: usize = 0;
    let mut end_marker_line: Option<usize> = None;
    let mut diagnostics: Vec<XerAuditIssue> = encoding_warnings
        .iter()
        .map(|msg| XerAuditIssue {
            severity: XerAuditSeverity::Warning,
            category: XerAuditCategory::Encoding,
            code: "XER_HEURISTIC_ENCODING_FALLBACK".to_string(),
            table: None,
            row_index: None,
            source_line: None,
            field: None,
            entity_id: None,
            message: msg.clone(),
            remediation: Some(
                "Specify an explicit XerEncoding (for example 'windows1254' for Turkish P6 exports or 'windows1252') to avoid heuristic ambiguity."
                    .to_string(),
            ),
        })
        .collect();

    for (idx, raw_line_with_cr) in decoded.split('\n').enumerate() {
        let line_no = idx + 1;
        let line = raw_line_with_cr
            .strip_suffix('\r')
            .unwrap_or(raw_line_with_cr);

        if line.len() > options.limits.max_line_bytes {
            return Err(XerParseError::LineTooLong {
                line: line_no,
                len: line.len(),
                max: options.limits.max_line_bytes,
            });
        }

        // Ignore completely empty blank lines outside/between records, but never ignore
        // lines starting with record tags or inside ERMHDR before header.
        if line.is_empty() {
            continue;
        }

        match state {
            ParserState::ExpectHeader => {
                let parsed_header = parse_ermhdr(line, line_no, options)?;
                header = Some(parsed_header);
                state = ParserState::BeforeTable;
            }
            ParserState::AfterEndMarker { end_line } => {
                let issue = XerAuditIssue {
                    severity: XerAuditSeverity::Error,
                    category: XerAuditCategory::Syntax,
                    code: "XER_TRAILING_DATA_AFTER_EOF".to_string(),
                    table: None,
                    row_index: None,
                    source_line: Some(line_no),
                    field: None,
                    entity_id: None,
                    message: format!(
                        "Unexpected content on line {line_no} after '%E' end marker on line {end_line}"
                    ),
                    remediation: Some("Re-export the XER file or remove trailing corrupted lines after '%E'.".to_string()),
                };
                if options.parse_mode == XerParseMode::Strict {
                    return Err(XerParseError::SyntaxError {
                        line: line_no,
                        code: "XER_TRAILING_DATA_AFTER_EOF",
                        message: issue.message,
                    });
                }
                diagnostics.push(issue);
                state = ParserState::AfterEndMarker { end_line };
            }
            ParserState::BeforeTable => {
                let parts: Vec<&str> = line.split('\t').collect();
                match parts.first().copied().unwrap_or("") {
                    "%T" => {
                        let table_name = extract_table_name(&parts, line_no)?;
                        check_table_limit(tables.len() + 1, options)?;
                        state = ParserState::ExpectFields(PendingTable {
                            name: table_name,
                            table_line: line_no,
                        });
                    }
                    "%E" => {
                        end_marker_line = Some(line_no);
                        state = ParserState::AfterEndMarker { end_line: line_no };
                    }
                    "%F" | "%R" => {
                        let tag = parts[0];
                        let msg = format!(
                            "Unexpected '{tag}' record on line {line_no} before any '%T' table declaration"
                        );
                        if options.parse_mode == XerParseMode::Strict {
                            return Err(XerParseError::SyntaxError {
                                line: line_no,
                                code: "XER_RECORD_BEFORE_TABLE",
                                message: msg,
                            });
                        }
                        diagnostics.push(XerAuditIssue {
                            severity: XerAuditSeverity::Error,
                            category: XerAuditCategory::Syntax,
                            code: "XER_RECORD_BEFORE_TABLE".to_string(),
                            table: None,
                            row_index: None,
                            source_line: Some(line_no),
                            field: None,
                            entity_id: None,
                            message: msg,
                            remediation: Some(
                                "Ensure every '%F' and '%R' section is preceded by a valid '%T' header."
                                    .to_string(),
                            ),
                        });
                        state = ParserState::BeforeTable;
                    }
                    other => {
                        let msg =
                            format!("Unrecognized XER record tag '{other}' on line {line_no}");
                        if options.parse_mode == XerParseMode::Strict {
                            return Err(XerParseError::SyntaxError {
                                line: line_no,
                                code: "XER_UNKNOWN_RECORD_TAG",
                                message: msg,
                            });
                        }
                        diagnostics.push(XerAuditIssue {
                            severity: XerAuditSeverity::Error,
                            category: XerAuditCategory::Syntax,
                            code: "XER_UNKNOWN_RECORD_TAG".to_string(),
                            table: None,
                            row_index: None,
                            source_line: Some(line_no),
                            field: None,
                            entity_id: None,
                            message: msg,
                            remediation: None,
                        });
                        state = ParserState::BeforeTable;
                    }
                }
            }
            ParserState::ExpectFields(pending) => {
                let parts: Vec<&str> = line.split('\t').collect();
                match parts.first().copied().unwrap_or("") {
                    "%F" => {
                        let parsed =
                            parse_fields_line(&pending.name, line_no, &parts[1..], options)?;
                        diagnostics.extend(parsed.diagnostics);
                        state = ParserState::InRows(ActiveTable {
                            name: pending.name,
                            table_line: pending.table_line,
                            fields_line: line_no,
                            columns: parsed.columns,
                            duplicate_columns: parsed.duplicate_columns,
                            rows: Vec::new(),
                        });
                    }
                    other => {
                        return Err(XerParseError::MissingTableColumns {
                            table: pending.name,
                            line: line_no,
                        }
                        .into_with_tag_hint(other));
                    }
                }
            }
            ParserState::InRows(mut active) => {
                let parts: Vec<&str> = line.split('\t').collect();
                match parts.first().copied().unwrap_or("") {
                    "%R" => {
                        total_rows += 1;
                        if total_rows > options.limits.max_total_rows {
                            return Err(XerParseError::SecurityLimitExceeded {
                                code: "XER_MAX_TOTAL_ROWS",
                                message: format!(
                                    "Total row count exceeds max_total_rows ({})",
                                    options.limits.max_total_rows
                                ),
                            });
                        }
                        if active.rows.len() + 1 > options.limits.max_rows_per_table {
                            return Err(XerParseError::SecurityLimitExceeded {
                                code: "XER_MAX_ROWS_PER_TABLE",
                                message: format!(
                                    "Table '{}' exceeds max_rows_per_table ({})",
                                    active.name, options.limits.max_rows_per_table
                                ),
                            });
                        }
                        let row_index = active.rows.len() + 1;
                        let (row, row_diags) = build_xer_row(
                            &active.name,
                            &active.columns,
                            row_index,
                            line_no,
                            &parts[1..],
                            options,
                        )?;
                        diagnostics.extend(row_diags);
                        active.rows.push(row);
                        state = ParserState::InRows(active);
                    }
                    "%T" => {
                        finalize_table(
                            active,
                            &mut tables,
                            &mut table_order,
                            &mut diagnostics,
                            options,
                        )?;
                        let table_name = extract_table_name(&parts, line_no)?;
                        check_table_limit(tables.len() + 1, options)?;
                        state = ParserState::ExpectFields(PendingTable {
                            name: table_name,
                            table_line: line_no,
                        });
                    }
                    "%E" => {
                        finalize_table(
                            active,
                            &mut tables,
                            &mut table_order,
                            &mut diagnostics,
                            options,
                        )?;
                        end_marker_line = Some(line_no);
                        state = ParserState::AfterEndMarker { end_line: line_no };
                    }
                    "%F" => {
                        let msg = format!(
                            "Duplicate '%F' header record inside active table '{}' on line {line_no}",
                            active.name
                        );
                        if options.parse_mode == XerParseMode::Strict {
                            return Err(XerParseError::SyntaxError {
                                line: line_no,
                                code: "XER_DUPLICATE_FIELDS_HEADER",
                                message: msg,
                            });
                        }
                        diagnostics.push(XerAuditIssue {
                            severity: XerAuditSeverity::Error,
                            category: XerAuditCategory::Syntax,
                            code: "XER_DUPLICATE_FIELDS_HEADER".to_string(),
                            table: Some(active.name.clone()),
                            row_index: None,
                            source_line: Some(line_no),
                            field: None,
                            entity_id: None,
                            message: msg,
                            remediation: Some(
                                "Each '%T' table block must contain exactly one '%F' header line."
                                    .to_string(),
                            ),
                        });
                        state = ParserState::InRows(active);
                    }
                    other => {
                        let msg = format!(
                            "Unrecognized XER record tag '{other}' inside table '{}' on line {line_no}",
                            active.name
                        );
                        if options.parse_mode == XerParseMode::Strict {
                            return Err(XerParseError::SyntaxError {
                                line: line_no,
                                code: "XER_UNKNOWN_RECORD_TAG",
                                message: msg,
                            });
                        }
                        diagnostics.push(XerAuditIssue {
                            severity: XerAuditSeverity::Error,
                            category: XerAuditCategory::Syntax,
                            code: "XER_UNKNOWN_RECORD_TAG".to_string(),
                            table: Some(active.name.clone()),
                            row_index: None,
                            source_line: Some(line_no),
                            field: None,
                            entity_id: None,
                            message: msg,
                            remediation: None,
                        });
                        state = ParserState::InRows(active);
                    }
                }
            }
        }
    }

    match state {
        ParserState::ExpectHeader => return Err(XerParseError::EmptyInput),
        ParserState::ExpectFields(pending) => {
            return Err(XerParseError::MissingTableColumns {
                table: pending.name,
                line: pending.table_line,
            });
        }
        ParserState::InRows(active) => {
            finalize_table(
                active,
                &mut tables,
                &mut table_order,
                &mut diagnostics,
                options,
            )?;
        }
        ParserState::BeforeTable | ParserState::AfterEndMarker { .. } => {}
    }

    if end_marker_line.is_none() {
        if options.parse_mode == XerParseMode::Strict {
            return Err(XerParseError::MissingEndMarker);
        }
        diagnostics.push(XerAuditIssue {
            severity: XerAuditSeverity::Error,
            category: XerAuditCategory::Syntax,
            code: "XER_MISSING_END_MARKER".to_string(),
            table: None,
            row_index: None,
            source_line: None,
            field: None,
            entity_id: None,
            message:
                "XER file ended without required '%E' end-of-file marker; export may be truncated."
                    .to_string(),
            remediation: Some(
                "Verify complete export in Primavera P6 and check file integrity.".to_string(),
            ),
        });
    }

    let header = header.ok_or(XerParseError::EmptyInput)?;

    Ok(XerDocument {
        schema_version: XER_DOCUMENT_SCHEMA_VERSION.to_string(),
        source_sha256,
        byte_len: bytes.len(),
        detected_encoding,
        encoding_warnings,
        header,
        tables,
        table_order,
        total_rows,
        end_marker_line,
        parse_diagnostics: diagnostics,
    })
}

trait IntoTagHint {
    fn into_with_tag_hint(self, found_tag: &str) -> Self;
}

impl IntoTagHint for XerParseError {
    fn into_with_tag_hint(self, _found_tag: &str) -> Self {
        self
    }
}

fn check_table_limit(count: usize, options: &XerReadOptions) -> Result<(), XerParseError> {
    if count > options.limits.max_tables {
        return Err(XerParseError::SecurityLimitExceeded {
            code: "XER_MAX_TABLES",
            message: format!(
                "Table count {count} exceeds max_tables ({})",
                options.limits.max_tables
            ),
        });
    }
    Ok(())
}

fn parse_ermhdr(
    line: &str,
    line_no: usize,
    options: &XerReadOptions,
) -> Result<XerHeader, XerParseError> {
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.first().copied() != Some("ERMHDR") {
        return Err(XerParseError::InvalidErmhdr {
            line: line_no,
            detail: format!(
                "Expected first record 'ERMHDR', found '{}'",
                parts.first().copied().unwrap_or("")
            ),
        });
    }
    if parts.len() > options.limits.max_fields_per_row {
        return Err(XerParseError::SecurityLimitExceeded {
            code: "XER_MAX_FIELDS_PER_ROW",
            message: format!(
                "ERMHDR field count {} exceeds max_fields_per_row ({})",
                parts.len(),
                options.limits.max_fields_per_row
            ),
        });
    }

    let version = parts
        .get(1)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| XerParseError::InvalidErmhdr {
            line: line_no,
            detail: "ERMHDR is missing required XER version field".to_string(),
        })?
        .to_string();

    let raw_fields: Vec<String> = parts[1..].iter().map(|s| (*s).to_string()).collect();
    let opt = |idx: usize| -> Option<String> {
        raw_fields
            .get(idx)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    // Genuine Primavera P6 XER exports use 9 tab-separated tokens on line 1 (8 fields after
    // ERMHDR): version, export_date, export_type ("Project"), user_name, user_display,
    // database_name, application ("Project Management"), currency_code.
    // Compact synthetic 7-token headers omit export_type and user_display (6 fields).
    let (export_date, application, user_name, database_name, currency_code, extra_fields) =
        if raw_fields.len() >= 8 {
            let mut extra = Vec::new();
            if let Some(export_type) = raw_fields.get(2).filter(|s| !s.trim().is_empty()) {
                extra.push(export_type.clone());
            }
            if let Some(user_display) = raw_fields.get(4).filter(|s| !s.trim().is_empty()) {
                extra.push(user_display.clone());
            }
            if raw_fields.len() > 8 {
                extra.extend(raw_fields[8..].iter().cloned());
            }
            (
                opt(1),
                opt(6).or_else(|| opt(2)),
                opt(3),
                opt(5),
                opt(7),
                extra,
            )
        } else {
            let extra = if raw_fields.len() > 6 {
                raw_fields[6..].to_vec()
            } else {
                Vec::new()
            };
            (opt(1), opt(2), opt(3), opt(4), opt(5), extra)
        };

    Ok(XerHeader {
        raw_line: line.to_string(),
        source_line: line_no,
        raw_fields,
        version,
        export_date,
        application,
        user_name,
        database_name,
        currency_code,
        extra_fields,
    })
}

fn extract_table_name(parts: &[&str], line_no: usize) -> Result<String, XerParseError> {
    if parts.len() != 2 {
        return Err(XerParseError::SyntaxError {
            line: line_no,
            code: "XER_MALFORMED_TABLE_HEADER",
            message: format!(
                "Expected '%T\\t<TABLE_NAME>' with 2 fields, found {} field(s)",
                parts.len()
            ),
        });
    }
    let name = parts[1].trim();
    if name.is_empty() {
        return Err(XerParseError::SyntaxError {
            line: line_no,
            code: "XER_EMPTY_TABLE_NAME",
            message: "Empty table name in '%T' header".to_string(),
        });
    }
    Ok(name.to_string())
}

struct ParsedFieldsHeader {
    columns: Vec<String>,
    duplicate_columns: Vec<String>,
    diagnostics: Vec<XerAuditIssue>,
}

fn parse_fields_line(
    table_name: &str,
    line_no: usize,
    raw_cols: &[&str],
    options: &XerReadOptions,
) -> Result<ParsedFieldsHeader, XerParseError> {
    if raw_cols.is_empty() {
        return Err(XerParseError::SyntaxError {
            line: line_no,
            code: "XER_EMPTY_FIELDS_HEADER",
            message: format!("Table '{table_name}' has an empty '%F' column list"),
        });
    }
    if raw_cols.len() > options.limits.max_fields_per_row {
        return Err(XerParseError::SecurityLimitExceeded {
            code: "XER_MAX_FIELDS_PER_ROW",
            message: format!(
                "Table '{table_name}' column count {} exceeds max_fields_per_row ({})",
                raw_cols.len(),
                options.limits.max_fields_per_row
            ),
        });
    }

    let mut seen = BTreeSet::new();
    let mut columns = Vec::with_capacity(raw_cols.len());
    let mut duplicate_columns = Vec::new();
    let mut diags = Vec::new();

    for (idx, raw_col) in raw_cols.iter().enumerate() {
        let col = raw_col.trim();
        if col.is_empty() {
            return Err(XerParseError::SyntaxError {
                line: line_no,
                code: "XER_EMPTY_COLUMN_NAME",
                message: format!(
                    "Table '{table_name}' has an empty column name at column position {}",
                    idx + 1
                ),
            });
        }
        if !seen.insert(col.to_string()) {
            let msg = format!(
                "Duplicate column '{col}' in '%F' header of table '{table_name}' on line {line_no}"
            );
            if options.parse_mode == XerParseMode::Strict {
                return Err(XerParseError::SyntaxError {
                    line: line_no,
                    code: "XER_DUPLICATE_COLUMN_NAME",
                    message: msg,
                });
            }
            duplicate_columns.push(col.to_string());
            diags.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Syntax,
                code: "XER_DUPLICATE_COLUMN_NAME".to_string(),
                table: Some(table_name.to_string()),
                row_index: None,
                source_line: Some(line_no),
                field: Some(col.to_string()),
                entity_id: None,
                message: msg,
                remediation: None,
            });
        }
        columns.push(col.to_string());
    }

    Ok(ParsedFieldsHeader {
        columns,
        duplicate_columns,
        diagnostics: diags,
    })
}

fn build_xer_row(
    table_name: &str,
    columns: &[String],
    row_index: usize,
    line_no: usize,
    raw_values: &[&str],
    options: &XerReadOptions,
) -> Result<(XerRow, Vec<XerAuditIssue>), XerParseError> {
    if raw_values.len() > options.limits.max_fields_per_row {
        return Err(XerParseError::SecurityLimitExceeded {
            code: "XER_MAX_FIELDS_PER_ROW",
            message: format!(
                "Table '{table_name}' row {row_index} has {} fields exceeding limit {}",
                raw_values.len(),
                options.limits.max_fields_per_row
            ),
        });
    }

    let mut diags = Vec::new();
    let mismatch = raw_values.len() != columns.len();
    if mismatch {
        if options.parse_mode == XerParseMode::Strict {
            return Err(XerParseError::FieldCountMismatch {
                table: table_name.to_string(),
                row_index,
                line: line_no,
                expected: columns.len(),
                actual: raw_values.len(),
            });
        }
        diags.push(XerAuditIssue {
            severity: XerAuditSeverity::Error,
            category: XerAuditCategory::Syntax,
            code: "XER_FIELD_COUNT_MISMATCH".to_string(),
            table: Some(table_name.to_string()),
            row_index: Some(row_index),
            source_line: Some(line_no),
            field: None,
            entity_id: None,
            message: format!(
                "Table '{table_name}' row {row_index} (line {line_no}) has {} field(s), expected {}; missing positions preserved without shifting",
                raw_values.len(),
                columns.len()
            ),
            remediation: Some(
                "Inspect unescaped tabs or newlines in the XER export before trusting this row."
                    .to_string(),
            ),
        });
    }

    let mut values = Vec::with_capacity(raw_values.len());
    for (col_idx, raw) in raw_values.iter().enumerate() {
        if raw.len() > options.limits.max_field_bytes {
            return Err(XerParseError::SecurityLimitExceeded {
                code: "XER_MAX_FIELD_BYTES",
                message: format!(
                    "Table '{table_name}' row {row_index} field {} exceeds max_field_bytes ({})",
                    col_idx + 1,
                    options.limits.max_field_bytes
                ),
            });
        }
        values.push((*raw).to_string());
    }

    // Map strictly by position up to min(columns, values) without shifting on mismatch.
    let mut fields_by_name = BTreeMap::new();
    for (col_name, val) in columns.iter().zip(values.iter()) {
        fields_by_name
            .entry(col_name.clone())
            .or_insert_with(|| val.clone());
    }

    Ok((
        XerRow {
            source_line: line_no,
            row_index,
            values,
            fields_by_name,
            raw_column_count: raw_values.len(),
            field_count_mismatch: mismatch,
        },
        diags,
    ))
}

fn finalize_table(
    active: ActiveTable,
    tables: &mut BTreeMap<String, XerTable>,
    table_order: &mut Vec<String>,
    diagnostics: &mut Vec<XerAuditIssue>,
    options: &XerReadOptions,
) -> Result<(), XerParseError> {
    if tables.contains_key(&active.name) {
        let msg = format!(
            "Duplicate '%T' table definition '{}' starting at line {}",
            active.name, active.table_line
        );
        if options.parse_mode == XerParseMode::Strict {
            return Err(XerParseError::SyntaxError {
                line: active.table_line,
                code: "XER_DUPLICATE_TABLE",
                message: msg,
            });
        }
        diagnostics.push(XerAuditIssue {
            severity: XerAuditSeverity::Error,
            category: XerAuditCategory::Syntax,
            code: "XER_DUPLICATE_TABLE".to_string(),
            table: Some(active.name.clone()),
            row_index: None,
            source_line: Some(active.table_line),
            field: None,
            entity_id: None,
            message: msg,
            remediation: Some(
                "Duplicate table blocks violate deterministic XER table uniqueness.".to_string(),
            ),
        });
        return Ok(());
    }

    table_order.push(active.name.clone());
    tables.insert(
        active.name.clone(),
        XerTable {
            name: active.name,
            table_line: active.table_line,
            fields_line: active.fields_line,
            columns: active.columns,
            duplicate_columns: active.duplicate_columns,
            rows: active.rows,
        },
    );
    Ok(())
}
