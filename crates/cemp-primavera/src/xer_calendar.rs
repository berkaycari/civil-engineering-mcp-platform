//! Primavera P6 `CALENDAR` `clndr_data` parser and canonical `Calendar` converter.
//!
//! P6 stores calendar working weeks and date exceptions inside the `clndr_data`
//! S-expression payload using patterns such as:
//! - `(0||CalendarData(...(DaysOfWeek()( (0||2()((0||0(s|08:00|f|12:00)()) (0||1(s|13:00|f|17:00)()))) ...)) (Exceptions()( (0||0(d|45292)()) ...)) ))`
//!
//! Design safety rules:
//! - Missing or unparseable `clndr_data` NEVER falls back to a guessed `8h/day` calendar.
//!   Instead, explicit `Error` audit issues are emitted and no working hours are fabricated.
//! - P6 `DaysOfWeek` uses `"1"` = Sunday .. `"7"` = Saturday.
//! - Multi-interval working days (e.g. morning + afternoon split) are preserved verbatim.
//! - Date exceptions preserve working exceptions (with custom intervals) and non-working
//!   exceptions (`d|<excel_serial>` or `YYYY-MM-DD`), while deduplicating overlapping entries.

use crate::xer_model::{XerAuditCategory, XerAuditIssue, XerAuditSeverity, XerRow};
use cemp_schedule::{
    Calendar, CalendarDate, CalendarException, CalendarExceptionKind, CalendarId, CalendarType,
    DaySchedule, ProjectId, TimeOfDay, TimeZoneId, Weekday, WorkingInterval, WorkingWeek,
};
use chrono::{Duration as ChronoDuration, NaiveDate};
use serde_json::json;
use std::collections::BTreeMap;

const MAX_CLNDR_NESTING_DEPTH: usize = 32;

/// Parsed calendar mapping output alongside any structured audit issues.
#[derive(Debug, Clone)]
pub struct ParsedXerCalendar {
    pub calendar: Calendar,
    pub p6_calendar_id: String,
    pub is_default: bool,
    pub p6_proj_id: Option<String>,
    pub day_hours: Option<String>,
    pub week_hours: Option<String>,
    pub month_hours: Option<String>,
    pub year_hours: Option<String>,
    pub diagnostics: Vec<XerAuditIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SexpNode {
    label: String,
    children: Vec<SexpNode>,
}

/// Converts a P6 `CALENDAR` XER row into a [`ParsedXerCalendar`].
pub fn parse_p6_calendar_row(
    row: &XerRow,
    target_project_id: &ProjectId,
) -> Option<ParsedXerCalendar> {
    let p6_clndr_id = row.get_non_empty("clndr_id")?.to_string();
    let mut diagnostics = Vec::new();

    let name = row
        .get_non_empty("clndr_name")
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            diagnostics.push(XerAuditIssue {
                severity: XerAuditSeverity::Warning,
                category: XerAuditCategory::Calendar,
                code: "XER_CALENDAR_NAME_MISSING".to_string(),
                table: Some("CALENDAR".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("clndr_name".to_string()),
                entity_id: Some(p6_clndr_id.clone()),
                message: format!(
                    "P6 calendar '{p6_clndr_id}' is missing 'clndr_name'; using ID-based label."
                ),
                remediation: None,
            });
            format!("P6 Calendar {p6_clndr_id}")
        });

    let p6_type = row.get_non_empty("clndr_type").unwrap_or("CA_Base");
    let calendar_type = match p6_type {
        "CA_Base" | "CA_Global" => CalendarType::Global,
        "CA_Project" => CalendarType::Project,
        "CA_Rsrc" => CalendarType::Resource,
        other => {
            diagnostics.push(XerAuditIssue {
                severity: XerAuditSeverity::Warning,
                category: XerAuditCategory::Calendar,
                code: "XER_UNKNOWN_CALENDAR_TYPE".to_string(),
                table: Some("CALENDAR".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("clndr_type".to_string()),
                entity_id: Some(p6_clndr_id.clone()),
                message: format!(
                    "Unrecognized P6 calendar type '{other}' on calendar '{p6_clndr_id}'; treating as Global."
                ),
                remediation: None,
            });
            CalendarType::Global
        }
    };

    let mut week_days = empty_non_working_week_map();
    let mut exceptions = Vec::new();
    let clndr_data = row.get_non_empty("clndr_data");

    match clndr_data {
        None => {
            diagnostics.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Calendar,
                code: "XER_CALENDAR_DATA_MISSING".to_string(),
                table: Some("CALENDAR".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("clndr_data".to_string()),
                entity_id: Some(p6_clndr_id.clone()),
                message: format!(
                    "P6 calendar '{p6_clndr_id}' ('{name}') has empty 'clndr_data'; refusing to guess default 8h/day working hours."
                ),
                remediation: Some(
                    "Supply valid P6 'clndr_data' definition or map explicit working intervals."
                        .to_string(),
                ),
            });
        }
        Some(raw) => match parse_clndr_sexp(raw) {
            Err(err) => {
                diagnostics.push(XerAuditIssue {
                        severity: XerAuditSeverity::Error,
                        category: XerAuditCategory::Calendar,
                        code: "XER_CALENDAR_DATA_UNPARSEABLE".to_string(),
                        table: Some("CALENDAR".to_string()),
                        row_index: Some(row.row_index),
                        source_line: Some(row.source_line),
                        field: Some("clndr_data".to_string()),
                        entity_id: Some(p6_clndr_id.clone()),
                        message: format!(
                            "Failed to parse 'clndr_data' for P6 calendar '{p6_clndr_id}' ('{name}'): {err}. Refusing to guess 8h/day."
                        ),
                        remediation: Some("Verify P6 CALENDAR clndr_data syntax.".to_string()),
                    });
            }
            Ok(nodes) => {
                let mut found_days_of_week = false;
                extract_calendar_sections(
                    &nodes,
                    &p6_clndr_id,
                    row,
                    &mut week_days,
                    &mut exceptions,
                    &mut found_days_of_week,
                    &mut diagnostics,
                );
                if !found_days_of_week {
                    diagnostics.push(XerAuditIssue {
                            severity: XerAuditSeverity::Error,
                            category: XerAuditCategory::Calendar,
                            code: "XER_CALENDAR_MISSING_DAYS_OF_WEEK".to_string(),
                            table: Some("CALENDAR".to_string()),
                            row_index: Some(row.row_index),
                            source_line: Some(row.source_line),
                            field: Some("clndr_data".to_string()),
                            entity_id: Some(p6_clndr_id.clone()),
                            message: format!(
                                "P6 calendar '{p6_clndr_id}' ('{name}') clndr_data lacks a recognizable DaysOfWeek block; refusing to guess 8h/day."
                            ),
                            remediation: Some(
                                "Inspect DaysOfWeek S-expression block in CALENDAR.clndr_data."
                                    .to_string(),
                            ),
                        });
                }
            }
        },
    }

    // Deduplicate exception date ranges preserving first explicit entry and flagging conflicts.
    let mut deduped_exceptions: Vec<CalendarException> = Vec::new();
    let mut seen_ranges: BTreeMap<(CalendarDate, CalendarDate), CalendarExceptionKind> =
        BTreeMap::new();
    for exc in exceptions {
        let key = (exc.start_date, exc.end_date);
        if let Some(prev_kind) = seen_ranges.get(&key) {
            if *prev_kind != exc.kind {
                diagnostics.push(XerAuditIssue {
                    severity: XerAuditSeverity::Warning,
                    category: XerAuditCategory::Calendar,
                    code: "XER_CALENDAR_CONFLICTING_EXCEPTION".to_string(),
                    table: Some("CALENDAR".to_string()),
                    row_index: Some(row.row_index),
                    source_line: Some(row.source_line),
                    field: Some("clndr_data".to_string()),
                    entity_id: Some(p6_clndr_id.clone()),
                    message: format!(
                        "Conflicting exception entries on date {} in P6 calendar '{p6_clndr_id}'; keeping first entry.",
                        exc.start_date
                    ),
                    remediation: None,
                });
            }
            continue;
        }
        seen_ranges.insert(key, exc.kind);
        deduped_exceptions.push(exc);
    }

    let cal_id = CalendarId::new(format!("P6-CAL-{p6_clndr_id}"))
        .unwrap_or_else(|_| CalendarId::new(format!("P6-CAL-ROW-{}", row.row_index)).unwrap());

    let is_default = row
        .get_non_empty("default_flag")
        .map(|v| v.eq_ignore_ascii_case("Y"))
        .unwrap_or(false);
    let p6_proj_id = row.get_non_empty("proj_id").map(ToString::to_string);
    let day_hours = row.get_non_empty("day_hr_cnt").map(ToString::to_string);
    let week_hours = row.get_non_empty("week_hr_cnt").map(ToString::to_string);
    let month_hours = row.get_non_empty("month_hr_cnt").map(ToString::to_string);
    let year_hours = row.get_non_empty("year_hr_cnt").map(ToString::to_string);

    let mut p6_ext = BTreeMap::new();
    p6_ext.insert("p6_clndr_id".to_string(), json!(p6_clndr_id));
    p6_ext.insert("p6_clndr_type".to_string(), json!(p6_type));
    p6_ext.insert("default_flag".to_string(), json!(is_default));
    if let Some(pid) = &p6_proj_id {
        p6_ext.insert("p6_proj_id".to_string(), json!(pid));
    }
    if let Some(base_cid) = row.get_non_empty("base_clndr_id") {
        p6_ext.insert("base_clndr_id".to_string(), json!(base_cid));
    }
    if let Some(d) = &day_hours {
        p6_ext.insert("day_hr_cnt".to_string(), json!(d));
    }
    if let Some(w) = &week_hours {
        p6_ext.insert("week_hr_cnt".to_string(), json!(w));
    }
    if let Some(m) = &month_hours {
        p6_ext.insert("month_hr_cnt".to_string(), json!(m));
    }
    if let Some(y) = &year_hours {
        p6_ext.insert("year_hr_cnt".to_string(), json!(y));
    }
    if let Some(last_chng) = row.get_non_empty("last_chng_date") {
        p6_ext.insert("last_chng_date".to_string(), json!(last_chng));
    }

    let mut adapter_extensions = BTreeMap::new();
    adapter_extensions.insert("primavera_p6".to_string(), p6_ext);

    let calendar = Calendar {
        calendar_id: cal_id,
        project_id: target_project_id.clone(),
        name,
        calendar_type,
        time_zone: TimeZoneId::utc(),
        default_working_week: WorkingWeek::from_days(week_days),
        holidays: Vec::new(),
        exceptions: deduped_exceptions,
        adapter_extensions,
    };

    Some(ParsedXerCalendar {
        calendar,
        p6_calendar_id: p6_clndr_id,
        is_default,
        p6_proj_id,
        day_hours,
        week_hours,
        month_hours,
        year_hours,
        diagnostics,
    })
}

fn empty_non_working_week_map() -> BTreeMap<Weekday, DaySchedule> {
    let mut map = BTreeMap::new();
    for day in [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ] {
        map.insert(
            day,
            DaySchedule {
                is_working: false,
                intervals: Vec::new(),
            },
        );
    }
    map
}

fn parse_clndr_sexp(input: &str) -> Result<Vec<SexpNode>, String> {
    let bytes = input.as_bytes();
    let mut pos = 0;
    let mut roots = Vec::new();
    skip_ws(bytes, &mut pos);
    while pos < bytes.len() {
        if bytes[pos] != b'(' {
            return Err(format!(
                "Expected '(' at byte offset {pos}, found '{}'",
                bytes[pos] as char
            ));
        }
        roots.push(parse_node(bytes, &mut pos, 0)?);
        skip_ws(bytes, &mut pos);
    }
    if roots.is_empty() {
        return Err("Empty S-expression".to_string());
    }
    Ok(roots)
}

fn skip_ws(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() && (bytes[*pos].is_ascii_whitespace() || bytes[*pos] == b'\x7f') {
        *pos += 1;
    }
}

fn trim_sexp_label(raw: &str) -> String {
    raw.trim_matches(|c: char| c.is_whitespace() || c == '\x7f')
        .to_string()
}

fn parse_node(bytes: &[u8], pos: &mut usize, depth: usize) -> Result<SexpNode, String> {
    if depth > MAX_CLNDR_NESTING_DEPTH {
        return Err(format!(
            "Nested clndr_data depth exceeds {MAX_CLNDR_NESTING_DEPTH}"
        ));
    }
    if bytes.get(*pos) != Some(&b'(') {
        return Err(format!("Expected '(' at offset {}", *pos));
    }
    *pos += 1; // skip '('

    let label_start = *pos;
    while *pos < bytes.len() && bytes[*pos] != b'(' && bytes[*pos] != b')' {
        *pos += 1;
    }
    let label = trim_sexp_label(&String::from_utf8_lossy(&bytes[label_start..*pos]));

    let mut children = Vec::new();
    loop {
        skip_ws(bytes, pos);
        if *pos >= bytes.len() {
            return Err("Unclosed '(' in clndr_data S-expression".to_string());
        }
        if bytes[*pos] == b')' {
            *pos += 1;
            break;
        }
        if bytes[*pos] == b'(' {
            children.push(parse_node(bytes, pos, depth + 1)?);
        } else {
            // Trailing text after children (rare formatting noise); consume until '(' or ')'
            let extra_start = *pos;
            while *pos < bytes.len() && bytes[*pos] != b'(' && bytes[*pos] != b')' {
                *pos += 1;
            }
            let extra = trim_sexp_label(&String::from_utf8_lossy(&bytes[extra_start..*pos]));
            if !extra.is_empty() {
                children.push(SexpNode {
                    label: extra,
                    children: Vec::new(),
                });
            }
        }
    }

    Ok(SexpNode { label, children })
}

fn extract_calendar_sections(
    nodes: &[SexpNode],
    p6_clndr_id: &str,
    row: &XerRow,
    week_days: &mut BTreeMap<Weekday, DaySchedule>,
    exceptions: &mut Vec<CalendarException>,
    found_days_of_week: &mut bool,
    diagnostics: &mut Vec<XerAuditIssue>,
) {
    for node in nodes {
        let header_token = node.label.split('|').next().unwrap_or("").trim();
        let norm_label = node.label.trim();
        if norm_label.ends_with("DaysOfWeek")
            || header_token == "DaysOfWeek"
            || norm_label.contains("|DaysOfWeek")
        {
            *found_days_of_week = true;
            parse_days_of_week(node, p6_clndr_id, row, week_days, diagnostics);
            continue;
        }
        if norm_label.ends_with("Exceptions")
            || header_token == "Exceptions"
            || norm_label.contains("|Exceptions")
        {
            parse_exceptions(node, p6_clndr_id, row, exceptions, diagnostics);
            continue;
        }
        if norm_label.ends_with("VIEW") || header_token == "VIEW" || norm_label.contains("|VIEW") {
            continue;
        }
        extract_calendar_sections(
            &node.children,
            p6_clndr_id,
            row,
            week_days,
            exceptions,
            found_days_of_week,
            diagnostics,
        );
    }
}

fn p6_day_number_to_weekday(label: &str) -> Option<Weekday> {
    // Labels look like "0||1", "0||2", ..., "0||7" or simply "1".."7".
    let token = label.rsplit('|').next()?.trim();
    match token {
        "1" => Some(Weekday::Sunday),
        "2" => Some(Weekday::Monday),
        "3" => Some(Weekday::Tuesday),
        "4" => Some(Weekday::Wednesday),
        "5" => Some(Weekday::Thursday),
        "6" => Some(Weekday::Friday),
        "7" => Some(Weekday::Saturday),
        _ => None,
    }
}

fn parse_days_of_week(
    days_node: &SexpNode,
    p6_clndr_id: &str,
    row: &XerRow,
    week_days: &mut BTreeMap<Weekday, DaySchedule>,
    diagnostics: &mut Vec<XerAuditIssue>,
) {
    // P6 often wraps entries inside an empty container node `()`; flatten one level if needed.
    let mut candidate_days: Vec<&SexpNode> = Vec::new();
    for child in &days_node.children {
        if p6_day_number_to_weekday(&child.label).is_some() {
            candidate_days.push(child);
        } else {
            for grand in &child.children {
                if p6_day_number_to_weekday(&grand.label).is_some() {
                    candidate_days.push(grand);
                }
            }
        }
    }

    for day_node in candidate_days {
        if let Some(weekday) = p6_day_number_to_weekday(&day_node.label) {
            let intervals = collect_intervals_recursive(day_node, p6_clndr_id, row, diagnostics);
            week_days.insert(
                weekday,
                DaySchedule {
                    is_working: !intervals.is_empty(),
                    intervals,
                },
            );
        }
    }
}

fn parse_exceptions(
    exc_root: &SexpNode,
    p6_clndr_id: &str,
    row: &XerRow,
    exceptions: &mut Vec<CalendarException>,
    diagnostics: &mut Vec<XerAuditIssue>,
) {
    // Flatten empty container nodes `()` around exception entries (same as parse_days_of_week).
    let mut candidate_nodes: Vec<&SexpNode> = Vec::new();
    for child in &exc_root.children {
        if child.label.trim().is_empty() && !child.children.is_empty() {
            candidate_nodes.extend(child.children.iter());
        } else {
            candidate_nodes.push(child);
        }
    }

    let mut items: Vec<(cemp_schedule::CalendarDate, &SexpNode)> = Vec::new();
    for node in candidate_nodes {
        if let Some(date) = extract_exception_date(&node.label) {
            items.push((date, node));
        } else {
            for sub in &node.children {
                if let Some(date) = extract_exception_date(&sub.label) {
                    // In native P6 `(0||0(d|46324)((0||0(s|08:00|f|12:00)())))`,
                    // working intervals are siblings of `(d|...)` under `node`.
                    items.push((date, node));
                    break;
                }
            }
        }
    }

    for (date, scope_node) in items {
        let intervals = collect_intervals_recursive(scope_node, p6_clndr_id, row, diagnostics);
        let kind = if intervals.is_empty() {
            CalendarExceptionKind::NonWorking
        } else {
            CalendarExceptionKind::Working
        };
        exceptions.push(CalendarException {
            start_date: date,
            end_date: date,
            kind,
            intervals,
            reason: Some("Imported from P6 CALENDAR exception".to_string()),
        });
    }
}

fn collect_intervals_recursive(
    node: &SexpNode,
    p6_clndr_id: &str,
    row: &XerRow,
    diagnostics: &mut Vec<XerAuditIssue>,
) -> Vec<WorkingInterval> {
    let mut intervals = Vec::new();
    collect_intervals_inner(node, p6_clndr_id, row, diagnostics, &mut intervals);
    intervals.sort_by_key(|i| (i.start, i.end));
    intervals
}

fn collect_intervals_inner(
    node: &SexpNode,
    p6_clndr_id: &str,
    row: &XerRow,
    diagnostics: &mut Vec<XerAuditIssue>,
    out: &mut Vec<WorkingInterval>,
) {
    if let Some(interval) = parse_interval_label(&node.label, p6_clndr_id, row, diagnostics) {
        out.push(interval);
    }
    for child in &node.children {
        collect_intervals_inner(child, p6_clndr_id, row, diagnostics, out);
    }
}

fn parse_interval_label(
    label: &str,
    p6_clndr_id: &str,
    row: &XerRow,
    diagnostics: &mut Vec<XerAuditIssue>,
) -> Option<WorkingInterval> {
    // Look for tokens containing both `s|<HH:MM>` and `f|<HH:MM>` (order independent).
    let tokens: Vec<&str> = label.split('|').map(str::trim).collect();
    let mut start_str: Option<&str> = None;
    let mut finish_str: Option<&str> = None;
    for pair in tokens.windows(2) {
        match pair[0] {
            "s" => start_str = Some(pair[1]),
            "f" => finish_str = Some(pair[1]),
            _ => {}
        }
    }
    let (Some(s_raw), Some(f_raw)) = (start_str, finish_str) else {
        return None;
    };

    let start = parse_hh_mm(s_raw);
    let finish = parse_hh_mm(f_raw);
    match (start, finish) {
        (Some(s), Some(f)) => {
            if let (Ok(ss), Ok(fs)) = (s.to_seconds_of_day(), f.to_seconds_of_day()) {
                if ss < fs {
                    return Some(WorkingInterval::new(s, f));
                }
            }
            diagnostics.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Calendar,
                code: "XER_INVALID_CALENDAR_INTERVAL".to_string(),
                table: Some("CALENDAR".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("clndr_data".to_string()),
                entity_id: Some(p6_clndr_id.to_string()),
                message: format!(
                    "Invalid working interval '{s_raw}..{f_raw}' in P6 calendar '{p6_clndr_id}': start must precede finish"
                ),
                remediation: None,
            });
            None
        }
        _ => {
            diagnostics.push(XerAuditIssue {
                severity: XerAuditSeverity::Error,
                category: XerAuditCategory::Calendar,
                code: "XER_UNPARSEABLE_CALENDAR_TIME".to_string(),
                table: Some("CALENDAR".to_string()),
                row_index: Some(row.row_index),
                source_line: Some(row.source_line),
                field: Some("clndr_data".to_string()),
                entity_id: Some(p6_clndr_id.to_string()),
                message: format!(
                    "Unparseable time tokens ('{s_raw}', '{f_raw}') in P6 calendar '{p6_clndr_id}'"
                ),
                remediation: None,
            });
            None
        }
    }
}

fn parse_hh_mm(raw: &str) -> Option<TimeOfDay> {
    let clean = raw.trim();
    let mut parts = clean.split(':');
    let hour: u8 = parts.next()?.parse().ok()?;
    let minute: u8 = parts.next()?.parse().ok()?;
    let second: u8 = match parts.next() {
        Some(s) => s.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    TimeOfDay::new(hour, minute, second).ok()
}

fn extract_exception_date(label: &str) -> Option<CalendarDate> {
    let tokens: Vec<&str> = label.split('|').map(str::trim).collect();
    for pair in tokens.windows(2) {
        if pair[0] == "d" {
            let val = pair[1];
            if let Ok(serial) = val.parse::<i64>() {
                // Excel/Primavera 1900 serial date (serial >= 60 aligns with 1899-12-30 epoch).
                if serial > 0 {
                    let base = NaiveDate::from_ymd_opt(1899, 12, 30)?;
                    let date = base.checked_add_signed(ChronoDuration::days(serial))?;
                    return Some(CalendarDate(date));
                }
            }
            if let Ok(date) = NaiveDate::parse_from_str(val, "%Y-%m-%d") {
                return Some(CalendarDate(date));
            }
            if let Ok(date) = NaiveDate::parse_from_str(val, "%Y%m%d") {
                return Some(CalendarDate(date));
            }
        }
    }
    None
}
