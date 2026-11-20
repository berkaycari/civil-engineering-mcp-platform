use cemp_primavera::{
    parse_xer_bytes, DetectedEncoding, XerEncoding, XerEncodingError, XerParseError, XerParseMode,
    XerReadOptions, XerSecurityLimits,
};

fn strict_opts() -> XerReadOptions {
    XerReadOptions::default()
}

fn diag_opts() -> XerReadOptions {
    XerReadOptions {
        parse_mode: XerParseMode::Diagnostic,
        ..Default::default()
    }
}

#[test]
fn parses_valid_minimal_xer_and_preserves_order_and_empty_tab_slots() {
    let xer = concat!(
        "ERMHDR\t20.12\t2026-06-01\tProjectManagement\tadmin\tPMDB\tUSD\n",
        "%T\tCURRTYPE\n",
        "%F\tcurr_id\tcurr_short_name\tcurr_symbol\n",
        "%R\t1\tUSD\t$\n",
        "%T\tPROJECT\n",
        "%F\tproj_id\tproj_short_name\tproj_url\tcurr_id\n",
        "%R\t100\tTOWER-A\t\t1\n",
        "%T\tUDFTYPE\n",
        "%F\tudf_type_id\tudf_type_name\n",
        "%R\t77\tCustom_Structural_Zone\n",
        "%E\n"
    );

    let doc = parse_xer_bytes(xer.as_bytes(), &strict_opts()).expect("valid minimal XER parses");
    assert_eq!(doc.detected_encoding, DetectedEncoding::Utf8Ascii);
    assert_eq!(doc.header.version, "20.12");
    assert_eq!(doc.header.currency_code.as_deref(), Some("USD"));
    assert_eq!(doc.table_order, vec!["CURRTYPE", "PROJECT", "UDFTYPE"]);
    assert_eq!(doc.total_rows, 3);
    assert!(doc.end_marker_line.is_some());

    // Consecutive `\t\t` preserved empty `proj_url` without shifting `curr_id = 1`.
    let proj_row = &doc.table("PROJECT").unwrap().rows[0];
    assert_eq!(proj_row.get("proj_id"), Some("100"));
    assert_eq!(proj_row.get("proj_short_name"), Some("TOWER-A"));
    assert_eq!(proj_row.get("proj_url"), Some(""));
    assert_eq!(proj_row.get("curr_id"), Some("1"));
    assert_eq!(proj_row.values.len(), 4);

    // Unknown custom P6 table preserved cleanly.
    let udf_row = &doc.table("UDFTYPE").unwrap().rows[0];
    assert_eq!(udf_row.get("udf_type_name"), Some("Custom_Structural_Zone"));
}

#[test]
fn encoding_utf8_bom_utf8_without_bom_and_windows1252_turkish_handling() {
    let base = concat!(
        "ERMHDR\t21.12\t2026-06-01\tP6\tuser\tDB\tTRY\n",
        "%T\tPROJECT\n",
        "%F\tproj_id\tproj_short_name\n",
        "%R\t1\tŞantiye İnşaat\n",
        "%E\n"
    );

    // 1. UTF-8 with BOM
    let mut with_bom = vec![0xEF, 0xBB, 0xBF];
    with_bom.extend_from_slice(base.as_bytes());
    let doc_bom = parse_xer_bytes(&with_bom, &strict_opts()).expect("UTF-8 BOM accepted");
    assert_eq!(doc_bom.detected_encoding, DetectedEncoding::Utf8Bom);
    assert_eq!(
        doc_bom.table("PROJECT").unwrap().rows[0].get("proj_short_name"),
        Some("Şantiye İnşaat")
    );

    // 2. UTF-8 without BOM
    let doc_utf8 = parse_xer_bytes(base.as_bytes(), &strict_opts()).expect("UTF-8 accepted");
    assert_eq!(doc_utf8.detected_encoding, DetectedEncoding::Utf8WithoutBom);

    // 3. Strict Utf8BomRequired rejects missing BOM
    let bom_req_opts = XerReadOptions {
        encoding: XerEncoding::Utf8BomRequired,
        ..Default::default()
    };
    assert!(matches!(
        parse_xer_bytes(base.as_bytes(), &bom_req_opts),
        Err(XerParseError::Encoding(XerEncodingError::MissingUtf8Bom))
    ));

    // 4. Windows-1252 accented bytes: rejected in Auto (no silent corruption), decoded cleanly in Windows1252.
    // Note: € (0x80) and ü (0xFC) and Ç (0xC7) exist cleanly in Windows-1252.
    let mut cp1252_bytes =
        b"ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t1\t".to_vec();
    cp1252_bytes.extend_from_slice(&[0xC7, b'a', b't', 0xFC, b' ', 0x80]); // Çatü €
    cp1252_bytes.extend_from_slice(b"\n%E\n");

    assert!(matches!(
        parse_xer_bytes(&cp1252_bytes, &strict_opts()),
        Err(XerParseError::Encoding(
            XerEncodingError::InvalidOrAmbiguousUtf8 { .. }
        ))
    ));

    let cp1252_opts = XerReadOptions {
        encoding: XerEncoding::Windows1252,
        ..Default::default()
    };
    let doc_cp1252 =
        parse_xer_bytes(&cp1252_bytes, &cp1252_opts).expect("explicit Win1252 succeeds");
    assert_eq!(
        doc_cp1252.detected_encoding,
        DetectedEncoding::Windows1252Explicit
    );
    assert_eq!(
        doc_cp1252.table("PROJECT").unwrap().rows[0].get("proj_short_name"),
        Some("Çatü €")
    );

    // 5. Undefined CP1252 byte 0x81 is rejected explicitly.
    let mut invalid_cp1252 = b"ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\n%R\t".to_vec();
    invalid_cp1252.push(0x81);
    invalid_cp1252.extend_from_slice(b"\n%E\n");
    assert!(matches!(
        parse_xer_bytes(&invalid_cp1252, &cp1252_opts),
        Err(XerParseError::Encoding(
            XerEncodingError::InvalidWindows1252Byte { byte: 0x81, .. }
        ))
    ));

    // 6. BOM + Windows1252 conflict and UTF-16 BOM are rejected.
    let utf16_bom = vec![0xFF, 0xFE, b'E', 0x00];
    assert!(matches!(
        parse_xer_bytes(&utf16_bom, &strict_opts()),
        Err(XerParseError::Encoding(
            XerEncodingError::UnsupportedBom { .. }
        ))
    ));
    assert!(matches!(
        parse_xer_bytes(&with_bom, &cp1252_opts),
        Err(XerParseError::Encoding(
            XerEncodingError::BomEncodingConflict
        ))
    ));
}

#[test]
fn strict_vs_diagnostic_syntax_error_scenarios() {
    // 1. Missing ERMHDR
    let no_hdr = "%T\tPROJECT\n%F\tproj_id\n%R\t1\n%E\n";
    assert!(matches!(
        parse_xer_bytes(no_hdr.as_bytes(), &strict_opts()),
        Err(XerParseError::InvalidErmhdr { .. })
    ));

    // 2. %R before %T
    let row_before_table = "ERMHDR\t20.12\n%R\t1\n%T\tPROJECT\n%F\tproj_id\n%R\t1\n%E\n";
    assert!(matches!(
        parse_xer_bytes(row_before_table.as_bytes(), &strict_opts()),
        Err(XerParseError::SyntaxError {
            code: "XER_RECORD_BEFORE_TABLE",
            ..
        })
    ));
    let diag_doc = parse_xer_bytes(row_before_table.as_bytes(), &diag_opts())
        .expect("diagnostic mode collects pre-table row issue");
    assert!(diag_doc
        .parse_diagnostics
        .iter()
        .any(|d| d.code == "XER_RECORD_BEFORE_TABLE"));

    // 3. Missing %F after %T
    let missing_fields = "ERMHDR\t20.12\n%T\tPROJECT\n%R\t1\n%E\n";
    assert!(matches!(
        parse_xer_bytes(missing_fields.as_bytes(), &strict_opts()),
        Err(XerParseError::MissingTableColumns { .. })
    ));

    // 4. Duplicate %F in same table
    let dup_fields_line = "ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\n%F\tproj_id\n%R\t1\n%E\n";
    assert!(matches!(
        parse_xer_bytes(dup_fields_line.as_bytes(), &strict_opts()),
        Err(XerParseError::SyntaxError {
            code: "XER_DUPLICATE_FIELDS_HEADER",
            ..
        })
    ));
    let diag_dup_f = parse_xer_bytes(dup_fields_line.as_bytes(), &diag_opts()).unwrap();
    assert!(diag_dup_f
        .parse_diagnostics
        .iter()
        .any(|d| d.code == "XER_DUPLICATE_FIELDS_HEADER"));

    // 5. Duplicate column header inside %F
    let dup_col = "ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\tproj_id\n%R\t1\t2\n%E\n";
    assert!(matches!(
        parse_xer_bytes(dup_col.as_bytes(), &strict_opts()),
        Err(XerParseError::SyntaxError {
            code: "XER_DUPLICATE_COLUMN_NAME",
            ..
        })
    ));

    // 6. Field count mismatch: Strict rejects; Diagnostic records mismatch without shifting fields
    let mismatch =
        "ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\tcurr_id\n%R\t1\tONLY_TWO\n%E\n";
    assert!(matches!(
        parse_xer_bytes(mismatch.as_bytes(), &strict_opts()),
        Err(XerParseError::FieldCountMismatch {
            expected: 3,
            actual: 2,
            ..
        })
    ));
    let diag_mismatch = parse_xer_bytes(mismatch.as_bytes(), &diag_opts()).unwrap();
    let bad_row = &diag_mismatch.table("PROJECT").unwrap().rows[0];
    assert!(bad_row.field_count_mismatch);
    assert_eq!(bad_row.get("proj_id"), Some("1"));
    assert_eq!(bad_row.get("proj_short_name"), Some("ONLY_TWO"));
    assert_eq!(bad_row.get("curr_id"), None);

    // 7. Duplicate %T table
    let dup_table =
        "ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\n%R\t1\n%T\tPROJECT\n%F\tproj_id\n%R\t2\n%E\n";
    assert!(matches!(
        parse_xer_bytes(dup_table.as_bytes(), &strict_opts()),
        Err(XerParseError::SyntaxError {
            code: "XER_DUPLICATE_TABLE",
            ..
        })
    ));
    let diag_dup_t = parse_xer_bytes(dup_table.as_bytes(), &diag_opts()).unwrap();
    assert!(diag_dup_t
        .parse_diagnostics
        .iter()
        .any(|d| d.code == "XER_DUPLICATE_TABLE"));

    // 8. Missing %E
    let no_eof = "ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\n%R\t1\n";
    assert!(matches!(
        parse_xer_bytes(no_eof.as_bytes(), &strict_opts()),
        Err(XerParseError::MissingEndMarker)
    ));
    let diag_no_eof = parse_xer_bytes(no_eof.as_bytes(), &diag_opts()).unwrap();
    assert!(diag_no_eof
        .parse_diagnostics
        .iter()
        .any(|d| d.code == "XER_MISSING_END_MARKER"));

    // 9. Trailing data after %E
    let trailing = "ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\n%R\t1\n%E\nCORRUPT_TAIL\n";
    assert!(matches!(
        parse_xer_bytes(trailing.as_bytes(), &strict_opts()),
        Err(XerParseError::SyntaxError {
            code: "XER_TRAILING_DATA_AFTER_EOF",
            ..
        })
    ));
    let diag_trailing = parse_xer_bytes(trailing.as_bytes(), &diag_opts()).unwrap();
    assert!(diag_trailing
        .parse_diagnostics
        .iter()
        .any(|d| d.code == "XER_TRAILING_DATA_AFTER_EOF"));
}

#[test]
fn security_bounds_enforce_limits_without_panicking() {
    let sample =
        "ERMHDR\t20.12\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t1\tP1\n%R\t2\tP2\n%E\n";

    let file_limit = XerReadOptions {
        limits: XerSecurityLimits {
            max_file_bytes: 16,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(matches!(
        parse_xer_bytes(sample.as_bytes(), &file_limit),
        Err(XerParseError::Encoding(
            XerEncodingError::FileSizeLimitExceeded { .. }
        ))
    ));

    let line_limit = XerReadOptions {
        limits: XerSecurityLimits {
            max_line_bytes: 12,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(matches!(
        parse_xer_bytes(sample.as_bytes(), &line_limit),
        Err(XerParseError::LineTooLong { .. })
    ));

    let row_limit = XerReadOptions {
        limits: XerSecurityLimits {
            max_rows_per_table: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(matches!(
        parse_xer_bytes(sample.as_bytes(), &row_limit),
        Err(XerParseError::SecurityLimitExceeded {
            code: "XER_MAX_ROWS_PER_TABLE",
            ..
        })
    ));

    let field_limit = XerReadOptions {
        limits: XerSecurityLimits {
            max_fields_per_row: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(matches!(
        parse_xer_bytes(sample.as_bytes(), &field_limit),
        Err(XerParseError::SecurityLimitExceeded {
            code: "XER_MAX_FIELDS_PER_ROW",
            ..
        })
    ));
}

#[test]
fn encoding_windows1254_turkish_and_heuristic_fallback_with_warnings() {
    // Windows-1254 bytes: Ş (0xDE), ğ (0xF0), İ (0xDD), ı (0xFD), ş (0xFE), Ğ (0xD0), Ç (0xC7), ü (0xFC)
    let mut cp1254_bytes =
        b"ERMHDR\t25.12\t2026-06-01\tP6\tuser\tDB\tTRY\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\tproj_name\n%R\t1\t"
            .to_vec();
    cp1254_bytes.extend_from_slice(&[0xDE, b'A', b'N', b'T', 0xDD, b'Y', b'E']); // ŞANTİYE
    cp1254_bytes.push(b'\t');
    cp1254_bytes.extend_from_slice(&[
        0xD0, 0xFC, b'n', b'e', 0xFE, b'l', b'i', b' ', 0xC7, b'a', 0xF0, b'r', 0xFD,
    ]); // Güneşli Çağrı -> Ğüneşli Çağrı
    cp1254_bytes.extend_from_slice(b"\n%E\n");

    // 1. Default Auto remains strict and rejects non-UTF-8 bytes.
    assert!(matches!(
        parse_xer_bytes(&cp1254_bytes, &strict_opts()),
        Err(XerParseError::Encoding(
            XerEncodingError::InvalidOrAmbiguousUtf8 { .. }
        ))
    ));

    // 2. Explicit Windows1254 decodes Turkish characters cleanly with zero heuristic warnings.
    let cp1254_opts = XerReadOptions {
        encoding: XerEncoding::Windows1254,
        ..Default::default()
    };
    let doc_exp =
        parse_xer_bytes(&cp1254_bytes, &cp1254_opts).expect("explicit Windows1254 parses cleanly");
    assert_eq!(
        doc_exp.detected_encoding,
        DetectedEncoding::Windows1254Explicit
    );
    assert!(doc_exp.encoding_warnings.is_empty());
    let proj_row = &doc_exp.table("PROJECT").unwrap().rows[0];
    assert_eq!(proj_row.get("proj_short_name"), Some("ŞANTİYE"));
    assert_eq!(proj_row.get("proj_name"), Some("Ğüneşli Çağrı"));

    // 3. CP1254 rejects CP1252-only 0x8E (Ž) and 0x9E (ž).
    let mut bad_cp1254 = b"ERMHDR\t25.12\n%T\tPROJECT\n%F\tproj_id\n%R\t".to_vec();
    bad_cp1254.push(0x8E);
    bad_cp1254.extend_from_slice(b"\n%E\n");
    assert!(matches!(
        parse_xer_bytes(&bad_cp1254, &cp1254_opts),
        Err(XerParseError::Encoding(
            XerEncodingError::InvalidWindows1254Byte { byte: 0x8E, .. }
        ))
    ));

    // 4. Heuristic AutoWithLegacyFallback decodes Turkish CP1254 and records explicit warning + audit issue.
    let heur_opts = XerReadOptions {
        encoding: XerEncoding::AutoWithLegacyFallback,
        ..Default::default()
    };
    let doc_heur = parse_xer_bytes(&cp1254_bytes, &heur_opts).expect("heuristic fallback succeeds");
    assert_eq!(
        doc_heur.detected_encoding,
        DetectedEncoding::Windows1254Heuristic
    );
    assert!(!doc_heur.encoding_warnings.is_empty());
    assert!(doc_heur
        .parse_diagnostics
        .iter()
        .any(|d| d.code == "XER_HEURISTIC_ENCODING_FALLBACK"));

    // 5. Shared-subset ambiguous bytes (ç/ü/ö) emit ambiguity warning in heuristic mode, UTF-8 unaffected.
    let mut shared_legacy = b"ERMHDR\t25.12\n%T\tPROJECT\n%F\tproj_id\tproj_name\n%R\t1\t".to_vec();
    shared_legacy.extend_from_slice(&[0xC7, 0xFC, b'z']); // Çüz (identical in CP1252 and CP1254)
    shared_legacy.extend_from_slice(b"\n%E\n");
    let doc_amb = parse_xer_bytes(&shared_legacy, &heur_opts).expect("shared heuristic parses");
    assert_eq!(
        doc_amb.detected_encoding,
        DetectedEncoding::Windows1252Heuristic
    );
    assert!(doc_amb.encoding_warnings[0].contains("Windows-1252 and Windows-1254"));

    // 6. Existing UTF-8 behavior preserved under AutoWithLegacyFallback (no warnings emitted).
    let utf8_turkish =
        "ERMHDR\t25.12\n%T\tPROJECT\n%F\tproj_id\tproj_name\n%R\t1\tŞantiye İnşaat\n%E\n";
    let doc_utf8 = parse_xer_bytes(utf8_turkish.as_bytes(), &heur_opts).unwrap();
    assert_eq!(doc_utf8.detected_encoding, DetectedEncoding::Utf8WithoutBom);
    assert!(doc_utf8.encoding_warnings.is_empty());
}

#[test]
fn encode_xer_text_supports_windows1254_cp1252_and_rejects_unencodable_chars() {
    let text = "ERMHDR\t25.12\n%T\tPROJECT\n%F\tproj_id\tproj_name\n%R\t1\tÇelik Depo - Carı ĞİŞğıış €\n%E\n";
    let (cp1254_bytes, detected) = cemp_primavera::encode_xer_text(text, XerEncoding::Windows1254)
        .expect("CP1254 encoding succeeds");
    assert_eq!(detected, DetectedEncoding::Windows1254Explicit);
    assert!(!cp1254_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

    let doc = parse_xer_bytes(
        &cp1254_bytes,
        &XerReadOptions {
            encoding: XerEncoding::Windows1254,
            ..Default::default()
        },
    )
    .expect("CP1254 round-trips cleanly");
    assert_eq!(
        doc.table("PROJECT").unwrap().rows[0].get("proj_name"),
        Some("Çelik Depo - Carı ĞİŞğıış €")
    );

    let (bom_bytes, bom_det) =
        cemp_primavera::encode_xer_text("ERMHDR\t25.12\n%E\n", XerEncoding::Utf8BomRequired)
            .unwrap();
    assert_eq!(bom_det, DetectedEncoding::Utf8Bom);
    assert!(bom_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

    // U+20BA (₺) is not representable in Windows-1254 and must fail closed without lossy replacement.
    let err = cemp_primavera::encode_xer_text("₺", XerEncoding::Windows1254)
        .expect_err("unencodable TRY sign must fail");
    assert!(matches!(
        err,
        XerEncodingError::UnencodableCharacter { ch: '₺', .. }
    ));

    // U+017D (Ž) is CP1252-only (0x8E undefined in CP1254) and must fail closed under CP1254.
    let err_cp1252_only = cemp_primavera::encode_xer_text("Ž", XerEncoding::Windows1254)
        .expect_err("CP1252-only Ž must fail under CP1254");
    assert!(matches!(
        err_cp1252_only,
        XerEncodingError::UnencodableCharacter { ch: 'Ž', .. }
    ));
}
