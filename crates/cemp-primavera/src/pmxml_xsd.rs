//! Local, network-disabled, DTD/XXE-rejecting XML Schema (XSD) validator for PMXML (`P6-H2`).
//!
//! Validates exact PMXML byte streams against a local XSD schema document:
//! - Rejects any `<!DOCTYPE` or `<!ENTITY` declarations in XML or XSD.
//! - Rejects external network/file `<xs:import>` or `<xs:include>` schemaLocation URLs.
//! - Checks `targetNamespace`, declared element names, nested structure, required child
//!   elements (`minOccurs >= 1`), `simpleType` enumerations, and scalar XSD types
//!   (`xsd:dateTime`, `xsd:integer`, `xsd:decimal`/`xsd:double`, `xsd:boolean`).

use crate::encoding::compute_xer_bytes_sha256;
use crate::pmxml_export::PmxmlXsdValidationEvidence;
use chrono::{DateTime, NaiveDateTime};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::{BTreeMap, BTreeSet};

const VALIDATOR_VERSION: &str = "cemp-pmxml-local-xsd-v1";

#[derive(Debug, Clone, Default)]
struct ChildRule {
    type_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct ComplexDef {
    children: BTreeMap<String, ChildRule>,
    required_children: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct SimpleDef {
    base_type: Option<String>,
    enumerations: BTreeSet<String>,
}

#[derive(Debug, Clone, Default)]
struct ParsedXsd {
    target_namespace: Option<String>,
    global_elements: BTreeMap<String, String>, // element_name -> type_name
    inline_complex_elements: BTreeMap<String, ComplexDef>,
    complex_types: BTreeMap<String, ComplexDef>,
    simple_types: BTreeMap<String, SimpleDef>,
}

fn local_name(raw: &str) -> String {
    raw.rsplit(':').next().unwrap_or(raw).to_string()
}

fn strip_prefix(s: &str) -> String {
    s.rsplit(':').next().unwrap_or(s).to_string()
}

fn attr_str(e: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    for a in e.attributes().flatten() {
        let key = local_name(a.key.as_ref());
        if key == name {
            return quick_xml::escape::unescape(a.value.as_ref())
                .ok()
                .map(|v| v.to_string());
        }
    }
    None
}

fn parse_local_xsd(xsd_bytes: &[u8]) -> Result<ParsedXsd, String> {
    let xsd_str = std::str::from_utf8(xsd_bytes)
        .map_err(|e| format!("XSD payload is not valid UTF-8: {e}"))?;
    let mut reader = Reader::from_str(xsd_str);
    reader.config_mut().trim_text(true);

    let mut parsed = ParsedXsd::default();
    let mut buf = Vec::new();

    #[derive(Debug, Clone)]
    enum StackCtx {
        Schema,
        Element {
            name: String,
        },
        ComplexType {
            name: String,
            inline_for_elem: Option<String>,
        },
        SimpleType {
            name: String,
        },
        Restriction,
        Other,
    }

    let mut stack: Vec<StackCtx> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_)) => {
                return Err("Disallowed <!DOCTYPE declaration in XSD schema.".to_string());
            }
            Ok(Event::Start(ref e)) => {
                let lname = local_name(e.name().as_ref());
                match lname.as_str() {
                    "schema" => {
                        parsed.target_namespace = attr_str(e, "targetNamespace");
                        stack.push(StackCtx::Schema);
                    }
                    "import" | "include" => {
                        if let Some(loc) = attr_str(e, "schemaLocation") {
                            let lower = loc.trim().to_ascii_lowercase();
                            if lower.starts_with("http://")
                                || lower.starts_with("https://")
                                || lower.starts_with("file://")
                            {
                                return Err(format!(
                                    "External schemaLocation '{loc}' rejected (network/external XSD resolution is disabled)."
                                ));
                            }
                        }
                        stack.push(StackCtx::Other);
                    }
                    "element" => {
                        let name = attr_str(e, "name").unwrap_or_default();
                        let type_attr = attr_str(e, "type");
                        let min_occurs = attr_str(e, "minOccurs")
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(1);
                        let is_top_level = matches!(stack.last(), Some(StackCtx::Schema));
                        if is_top_level {
                            if let Some(t) = type_attr {
                                parsed
                                    .global_elements
                                    .insert(name.clone(), strip_prefix(&t));
                            }
                        } else if let Some(parent_ct) = stack.iter().rev().find_map(|c| match c {
                            StackCtx::ComplexType {
                                name: ct_name,
                                inline_for_elem,
                            } => Some((ct_name.clone(), inline_for_elem.clone())),
                            _ => None,
                        }) {
                            let target_def = if let Some(elem_name) = parent_ct.1 {
                                parsed.inline_complex_elements.entry(elem_name).or_default()
                            } else {
                                parsed.complex_types.entry(parent_ct.0).or_default()
                            };
                            if !name.is_empty() {
                                if min_occurs >= 1 {
                                    target_def.required_children.push(name.clone());
                                }
                                target_def.children.insert(
                                    name.clone(),
                                    ChildRule {
                                        type_name: type_attr.map(|t| strip_prefix(&t)),
                                    },
                                );
                            }
                        }
                        stack.push(StackCtx::Element { name });
                    }
                    "complexType" => {
                        let inline_for_elem = match stack.last() {
                            Some(StackCtx::Element { name, .. }) => Some(name.clone()),
                            _ => None,
                        };
                        let name = attr_str(e, "name")
                            .or_else(|| inline_for_elem.clone())
                            .unwrap_or_default();
                        if let Some(ref elem_name) = inline_for_elem {
                            parsed
                                .inline_complex_elements
                                .entry(elem_name.clone())
                                .or_default();
                            parsed
                                .global_elements
                                .entry(elem_name.clone())
                                .or_insert_with(|| elem_name.clone());
                        } else if !name.is_empty() {
                            parsed.complex_types.entry(name.clone()).or_default();
                        }
                        stack.push(StackCtx::ComplexType {
                            name,
                            inline_for_elem,
                        });
                    }
                    "simpleType" => {
                        let name = attr_str(e, "name").unwrap_or_default();
                        if !name.is_empty() {
                            parsed.simple_types.entry(name.clone()).or_default();
                        }
                        stack.push(StackCtx::SimpleType { name });
                    }
                    "restriction" => {
                        if let Some(StackCtx::SimpleType { name }) = stack.last() {
                            if let Some(base) = attr_str(e, "base") {
                                parsed
                                    .simple_types
                                    .entry(name.clone())
                                    .or_default()
                                    .base_type = Some(strip_prefix(&base));
                            }
                        }
                        stack.push(StackCtx::Restriction);
                    }
                    "enumeration" => {
                        if let Some(val) = attr_str(e, "value") {
                            if let Some(st_name) = stack.iter().rev().find_map(|c| match c {
                                StackCtx::SimpleType { name } => Some(name.clone()),
                                _ => None,
                            }) {
                                parsed
                                    .simple_types
                                    .entry(st_name)
                                    .or_default()
                                    .enumerations
                                    .insert(val);
                            }
                        }
                        stack.push(StackCtx::Other);
                    }
                    _ => stack.push(StackCtx::Other),
                }
            }
            Ok(Event::Empty(ref e)) => {
                let lname = local_name(e.name().as_ref());
                match lname.as_str() {
                    "import" | "include" => {
                        if let Some(loc) = attr_str(e, "schemaLocation") {
                            let lower = loc.trim().to_ascii_lowercase();
                            if lower.starts_with("http://")
                                || lower.starts_with("https://")
                                || lower.starts_with("file://")
                            {
                                return Err(format!(
                                    "External schemaLocation '{loc}' rejected (network/external XSD resolution is disabled)."
                                ));
                            }
                        }
                    }
                    "element" => {
                        let name = attr_str(e, "name").unwrap_or_default();
                        let type_attr = attr_str(e, "type");
                        let min_occurs = attr_str(e, "minOccurs")
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(1);
                        let is_top_level = matches!(stack.last(), Some(StackCtx::Schema));
                        if is_top_level {
                            if let Some(t) = type_attr {
                                parsed.global_elements.insert(name, strip_prefix(&t));
                            }
                        } else if let Some(parent_ct) = stack.iter().rev().find_map(|c| match c {
                            StackCtx::ComplexType {
                                name: ct_name,
                                inline_for_elem,
                            } => Some((ct_name.clone(), inline_for_elem.clone())),
                            _ => None,
                        }) {
                            let target_def = if let Some(elem_name) = parent_ct.1 {
                                parsed.inline_complex_elements.entry(elem_name).or_default()
                            } else {
                                parsed.complex_types.entry(parent_ct.0).or_default()
                            };
                            if !name.is_empty() {
                                if min_occurs >= 1 {
                                    target_def.required_children.push(name.clone());
                                }
                                target_def.children.insert(
                                    name.clone(),
                                    ChildRule {
                                        type_name: type_attr.map(|t| strip_prefix(&t)),
                                    },
                                );
                            }
                        }
                    }
                    "enumeration" => {
                        if let Some(val) = attr_str(e, "value") {
                            if let Some(st_name) = stack.iter().rev().find_map(|c| match c {
                                StackCtx::SimpleType { name } => Some(name.clone()),
                                _ => None,
                            }) {
                                parsed
                                    .simple_types
                                    .entry(st_name)
                                    .or_default()
                                    .enumerations
                                    .insert(val);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("Malformed XSD schema XML: {e}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(parsed)
}

fn validate_scalar_value(
    parsed: &ParsedXsd,
    type_name: &str,
    text: &str,
    elem_name: &str,
    errors: &mut Vec<String>,
) {
    if let Some(st) = parsed.simple_types.get(type_name) {
        if !st.enumerations.is_empty() && !st.enumerations.contains(text) {
            errors.push(format!(
                "Element <{elem_name}> value '{text}' is not in XSD enumeration {:?}.",
                st.enumerations
            ));
        }
        if let Some(ref base) = st.base_type {
            validate_scalar_value(parsed, base, text, elem_name, errors);
        }
        return;
    }

    match type_name {
        "integer" | "int" | "long" => {
            if text.trim().parse::<i64>().is_err() {
                errors.push(format!(
                    "Element <{elem_name}> value '{text}' is not a valid xsd:{type_name}."
                ));
            }
        }
        "double" | "decimal" | "float" => {
            let ok = text.trim().parse::<f64>().is_ok_and(|v| v.is_finite());
            if !ok {
                errors.push(format!(
                    "Element <{elem_name}> value '{text}' is not a valid finite xsd:{type_name}."
                ));
            }
        }
        "boolean" => {
            if !matches!(text.trim(), "true" | "false" | "1" | "0") {
                errors.push(format!(
                    "Element <{elem_name}> value '{text}' is not a valid xsd:boolean."
                ));
            }
        }
        "dateTime" => {
            let trimmed = text.trim();
            let ok = DateTime::parse_from_rfc3339(trimmed).is_ok()
                || NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S").is_ok();
            if !ok {
                errors.push(format!(
                    "Element <{elem_name}> value '{text}' is not a valid ISO 8601 xsd:dateTime."
                ));
            }
        }
        _ => {}
    }
}

/// Validates exact `xml_bytes` against a local `xsd_bytes` document with network
/// resolution and DTD/XXE disabled, returning bound SHA-256 evidence.
pub fn validate_pmxml_against_local_xsd(
    xml_bytes: &[u8],
    xsd_bytes: &[u8],
    _schema_description: &str,
) -> PmxmlXsdValidationEvidence {
    let xml_sha256 = compute_xer_bytes_sha256(xml_bytes);
    let xsd_bundle_sha256 = compute_xer_bytes_sha256(xsd_bytes);
    let mut errors = Vec::new();

    let xsd = match parse_local_xsd(xsd_bytes) {
        Ok(x) => x,
        Err(err) => {
            errors.push(err);
            return PmxmlXsdValidationEvidence {
                xml_sha256,
                xsd_bundle_sha256,
                validator_version: VALIDATOR_VERSION.to_string(),
                validated_ok: false,
                errors,
            };
        }
    };

    let Ok(xml_str) = std::str::from_utf8(xml_bytes) else {
        errors.push("PMXML payload is not valid UTF-8.".to_string());
        return PmxmlXsdValidationEvidence {
            xml_sha256,
            xsd_bundle_sha256,
            validator_version: VALIDATOR_VERSION.to_string(),
            validated_ok: false,
            errors,
        };
    };

    if xml_str.contains("<!ENTITY") {
        errors.push("Disallowed <!ENTITY declaration in PMXML payload.".to_string());
    }

    let mut reader = Reader::from_str(xml_str);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();

    struct OpenElem {
        name: String,
        type_name: Option<String>,
        seen_children: BTreeSet<String>,
        text_buf: String,
    }

    let mut stack: Vec<OpenElem> = Vec::new();
    let mut saw_root = false;

    let resolve_complex = |name: &str, type_name: Option<&str>| -> Option<&ComplexDef> {
        if let Some(tn) = type_name {
            if let Some(def) = xsd.complex_types.get(tn) {
                return Some(def);
            }
        }
        xsd.inline_complex_elements.get(name)
    };

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_)) => {
                errors.push("Disallowed <!DOCTYPE declaration in PMXML payload.".to_string());
                break;
            }
            Ok(Event::Start(ref e)) => {
                let ename = local_name(e.name().as_ref());
                let mut declared_type: Option<String> = None;
                if stack.is_empty() {
                    saw_root = true;
                    if let Some(ref target_ns) = xsd.target_namespace {
                        let actual_ns = attr_str(e, "xmlns");
                        if actual_ns.as_deref() != Some(target_ns.as_str()) {
                            errors.push(format!(
                                "Root <{ename}> xmlns '{:?}' does not match XSD targetNamespace '{target_ns}'.",
                                actual_ns
                            ));
                        }
                    }
                    if !xsd.global_elements.is_empty() && !xsd.global_elements.contains_key(&ename)
                    {
                        errors.push(format!(
                            "Root element <{ename}> is not declared in XSD schema."
                        ));
                    } else {
                        declared_type = xsd.global_elements.get(&ename).cloned();
                    }
                } else if let Some(parent) = stack.last_mut() {
                    parent.seen_children.insert(ename.clone());
                    if let Some(pdef) = resolve_complex(&parent.name, parent.type_name.as_deref()) {
                        match pdef.children.get(&ename) {
                            None => {
                                errors.push(format!(
                                    "Element <{ename}> is not permitted inside <{}> by XSD.",
                                    parent.name
                                ));
                            }
                            Some(rule) => {
                                declared_type = rule.type_name.clone();
                            }
                        }
                    }
                }

                stack.push(OpenElem {
                    name: ename,
                    type_name: declared_type,
                    seen_children: BTreeSet::new(),
                    text_buf: String::new(),
                });
            }
            Ok(Event::Empty(ref e)) => {
                let ename = local_name(e.name().as_ref());
                if let Some(parent) = stack.last_mut() {
                    parent.seen_children.insert(ename.clone());
                    if let Some(pdef) = resolve_complex(&parent.name, parent.type_name.as_deref()) {
                        if !pdef.children.contains_key(&ename) {
                            errors.push(format!(
                                "Element <{ename}> is not permitted inside <{}> by XSD.",
                                parent.name
                            ));
                        }
                    }
                }
            }
            Ok(Event::Text(ref t)) => {
                if let Some(top) = stack.last_mut() {
                    top.text_buf.push_str(t.as_ref());
                }
            }
            Ok(Event::End(ref e)) => {
                let ename = local_name(e.name().as_ref());
                if let Some(closed) = stack.pop() {
                    if closed.name != ename {
                        errors.push(format!(
                            "Mismatched closing tag </{ename}>; expected </{}>.",
                            closed.name
                        ));
                    }
                    if let Some(cdef) = resolve_complex(&closed.name, closed.type_name.as_deref()) {
                        for req in &cdef.required_children {
                            if !closed.seen_children.contains(req) {
                                errors.push(format!(
                                    "Element <{}> is missing required child <{req}> per XSD.",
                                    closed.name
                                ));
                            }
                        }
                    } else if let Some(ref tn) = closed.type_name {
                        validate_scalar_value(
                            &xsd,
                            tn,
                            closed.text_buf.trim(),
                            &closed.name,
                            &mut errors,
                        );
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                errors.push(format!("Malformed PMXML syntax: {e}"));
                break;
            }
            _ => {}
        }
        buf.clear();
    }

    if !saw_root {
        errors.push("Empty PMXML document without root element.".to_string());
    }

    PmxmlXsdValidationEvidence {
        xml_sha256,
        xsd_bundle_sha256,
        validator_version: VALIDATOR_VERSION.to_string(),
        validated_ok: errors.is_empty(),
        errors,
    }
}
