//! # Ìká Domain (0100)
//!
//! The Controller - String Operations
//!
//! Efficient string manipulation using ropey and regex.

use crate::impl_odu_domain;
use ifa_types::IfaValue;
use ifa_vm::error::{IfaError, IfaResult};
use regex::Regex;
use ropey::Rope;
use std::collections::HashMap;

#[cfg(feature = "html")]
use tl;

/// Ìká - The Controller (Strings & Serialization)
pub struct Ika;

/// Reusable byte buffer handle for zero-churn streaming across Odù domains.
pub struct BufferResource {
    pub data: std::sync::Mutex<Vec<u8>>,
    pub capacity: usize,
}

impl_odu_domain!(
    Ika,
    "Ìká",
    "0100",
    "The Controller - Strings & Serialization"
);

const MAX_JSON_DEPTH: usize = 128;

impl Ika {
    fn ifa_to_json_value(val: &IfaValue) -> IfaResult<serde_json::Value> {
        Self::ifa_to_json_value_depth(val, 0)
    }

    fn ifa_to_json_value_depth(val: &IfaValue, depth: usize) -> IfaResult<serde_json::Value> {
        if depth > MAX_JSON_DEPTH {
            return Err(IfaError::Custom(format!(
                "JSON error: nesting depth exceeded {}",
                MAX_JSON_DEPTH
            )));
        }
        match val {
            IfaValue::Null => Ok(serde_json::Value::Null),
            IfaValue::Bool(b) => Ok(serde_json::Value::Bool(*b)),
            IfaValue::Int(i) => Ok(serde_json::Value::Number((*i).into())),
            IfaValue::Float(f) => serde_json::Number::from_f64(*f)
                .map(serde_json::Value::Number)
                .ok_or_else(|| IfaError::Custom("JSON error: non-finite float".into())),
            IfaValue::Str(s) => Ok(serde_json::Value::String(s.to_string())),
            IfaValue::List(items) => {
                let items_ref = items.borrow();
                let mut out = Vec::with_capacity(items_ref.len());
                for item in items_ref.iter() {
                    out.push(Self::ifa_to_json_value_depth(item, depth + 1)?);
                }
                Ok(serde_json::Value::Array(out))
            }
            IfaValue::Map(map) => {
                let map_ref = map.borrow();
                let mut out = serde_json::Map::with_capacity(map_ref.len());
                for (key, value) in map_ref.iter() {
                    out.insert(
                        key.to_string(),
                        Self::ifa_to_json_value_depth(value, depth + 1)?,
                    );
                }
                Ok(serde_json::Value::Object(out))
            }
            other => Err(IfaError::Custom(format!(
                "JSON error: {} is not serializable",
                other.type_name()
            ))),
        }
    }

    fn json_value_to_ifa(value: serde_json::Value) -> IfaResult<IfaValue> {
        Self::json_value_to_ifa_depth(value, 0)
    }

    fn json_value_to_ifa_depth(value: serde_json::Value, depth: usize) -> IfaResult<IfaValue> {
        if depth > MAX_JSON_DEPTH {
            return Err(IfaError::Custom(format!(
                "JSON error: nesting depth exceeded {}",
                MAX_JSON_DEPTH
            )));
        }
        match value {
            serde_json::Value::Null => Ok(IfaValue::Null),
            serde_json::Value::Bool(b) => Ok(IfaValue::Bool(b)),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(IfaValue::Int(i))
                } else {
                    Ok(IfaValue::Float(n.as_f64().unwrap_or(0.0)))
                }
            }
            serde_json::Value::String(s) => Ok(IfaValue::Str(s.into())),
            serde_json::Value::Array(arr) => {
                let mut out = Vec::with_capacity(arr.len());
                for item in arr {
                    out.push(Self::json_value_to_ifa_depth(item, depth + 1)?);
                }
                Ok(IfaValue::List(out.into()))
            }
            serde_json::Value::Object(obj) => {
                let mut map = HashMap::with_capacity(obj.len());
                for (key, value) in obj {
                    map.insert(key, Self::json_value_to_ifa_depth(value, depth + 1)?);
                }
                Ok(IfaValue::map(map))
            }
        }
    }

    /// Concatenate strings (sọ̀pọ̀)
    pub fn so(&self, parts: &[&str]) -> String {
        parts.join("")
    }

    /// Get string length in characters (gígùn)
    pub fn gigun(&self, s: &str) -> usize {
        s.chars().count()
    }

    /// To uppercase (nlá)
    pub fn nla(&self, s: &str) -> String {
        s.to_uppercase()
    }

    /// To lowercase (kékeré)
    pub fn kekere(&self, s: &str) -> String {
        s.to_lowercase()
    }

    /// Find substring position (wá)
    pub fn wa(&self, haystack: &str, needle: &str) -> Option<usize> {
        haystack.find(needle)
    }

    /// Check if contains (ní)
    pub fn ni(&self, haystack: &str, needle: &str) -> bool {
        haystack.contains(needle)
    }

    /// Split string (pín)
    pub fn pin(&self, s: &str, delimiter: &str) -> Vec<String> {
        s.split(delimiter).map(String::from).collect()
    }

    /// Join strings (dàpọ̀)
    pub fn dapo(&self, parts: &[&str], separator: &str) -> String {
        parts.join(separator)
    }

    /// Replace occurrences (yí padà)
    pub fn yi_pada(&self, s: &str, from: &str, to: &str) -> String {
        s.replace(from, to)
    }

    /// Trim whitespace (gé)
    pub fn ge(&self, s: &str) -> String {
        s.trim().to_string()
    }

    /// Reverse string (padà)
    pub fn pada(&self, s: &str) -> String {
        s.chars().rev().collect()
    }

    /// Substring slice (gé_lára)
    pub fn ge_lara(&self, s: &str, start: usize, end: usize) -> String {
        s.chars().skip(start).take(end - start).collect()
    }

    /// Repeat string (tún)
    pub fn tun(&self, s: &str, n: usize) -> String {
        s.repeat(n)
    }

    /// Check if starts with (bẹ̀rẹ̀)
    pub fn bere(&self, s: &str, prefix: &str) -> bool {
        s.starts_with(prefix)
    }

    /// Check if ends with (parí)
    pub fn pari(&self, s: &str, suffix: &str) -> bool {
        s.ends_with(suffix)
    }

    /// Normalize Yoruba & Latin combining diacritics to canonical NFC form (`ṣe_deede`).
    pub fn normalize_nfc(&self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut base: Option<char> = None;
        let mut marks: Vec<char> = Vec::new();

        let flush = |out: &mut String, base: &mut Option<char>, marks: &mut Vec<char>| {
            if let Some(mut b) = base.take() {
                // Canonical combining class ordering: dot-below (220) before tone marks (230)
                marks.sort_by_key(|&m| match m {
                    '\u{0323}' => 220u16,
                    '\u{0300}' | '\u{0301}' | '\u{0302}' | '\u{0304}' => 230,
                    _ => 240,
                });
                let mut rest = Vec::new();
                for &m in marks.iter() {
                    if let Some(composed) = compose_yoruba_latin(b, m) {
                        b = composed;
                    } else {
                        rest.push(m);
                    }
                }
                out.push(b);
                for m in rest {
                    out.push(m);
                }
                marks.clear();
            }
        };

        for ch in s.chars() {
            if is_combining_mark(ch) {
                if base.is_some() {
                    marks.push(ch);
                } else {
                    out.push(ch);
                }
            } else {
                flush(&mut out, &mut base, &mut marks);
                base = Some(ch);
            }
        }
        flush(&mut out, &mut base, &mut marks);
        out
    }

    /// Count user-perceived grapheme clusters (combining marks attach to base chars).
    pub fn grapheme_len(&self, s: &str) -> usize {
        s.chars().filter(|&c| !is_combining_mark(c)).count()
    }

    /// Compare two strings after Yoruba/Latin NFC normalization.
    pub fn unicode_eq(&self, a: &str, b: &str) -> bool {
        self.normalize_nfc(a) == self.normalize_nfc(b)
    }

    // =========================================================================
    // SERIALIZATION (Native Speed)
    // =========================================================================

    /// Serialize to JSON (yi_si_json)
    pub fn yi_si_json(&self, val: &IfaValue) -> IfaResult<String> {
        let json = Self::ifa_to_json_value(val)?;
        serde_json::to_string(&json).map_err(|e| IfaError::Custom(format!("JSON error: {}", e)))
    }

    /// Deserialize from JSON (yi_padà_json)
    pub fn yi_pada_json(&self, json: &str) -> IfaResult<IfaValue> {
        let value: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| IfaError::Custom(format!("JSON error: {}", e)))?;
        Self::json_value_to_ifa(value)
    }

    /// URL Encode (bo_asiri_url)
    pub fn bo_asiri_url(&self, text: &str) -> String {
        urlencoding::encode(text).to_string()
    }

    /// URL Decode (titu_asiri_url)
    pub fn titu_asiri_url(&self, text: &str) -> IfaResult<String> {
        urlencoding::decode(text)
            .map(|s| s.to_string())
            .map_err(|e| IfaError::Custom(format!("URL decode error: {}", e)))
    }

    /// Serialize Matrix to CSV (yi_si_csv)
    /// Expects `List<List<String>>` or `List<List<Int/Float>>`
    pub fn yi_si_csv(&self, rows: &IfaValue) -> IfaResult<String> {
        let mut wtr = csv::Writer::from_writer(vec![]);

        if let IfaValue::List(list) = rows {
            for row in list.borrow().iter() {
                if let IfaValue::List(cells) = row {
                    let record: Vec<String> =
                        cells.borrow().iter().map(|c| c.to_string()).collect();
                    wtr.write_record(&record)
                        .map_err(|e| IfaError::Custom(format!("CSV error: {}", e)))?;
                }
            }
        }

        let data = wtr
            .into_inner()
            .map_err(|e| IfaError::Custom(format!("CSV flush error: {}", e)))?;
        String::from_utf8(data).map_err(|e| IfaError::Custom(format!("UTF-8 error: {}", e)))
    }

    /// Deserialize CSV to Matrix (yi_pada_csv)
    pub fn yi_pada_csv(&self, data: &str, has_headers: bool) -> IfaResult<IfaValue> {
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(has_headers)
            .from_reader(data.as_bytes());

        let mut rows = Vec::new();

        for result in rdr.records() {
            let record = result.map_err(|e| IfaError::Custom(format!("CSV parse error: {}", e)))?;
            let row: Vec<IfaValue> = record
                .iter()
                .map(|s| IfaValue::Str(s.to_string().into()))
                .collect();
            rows.push(IfaValue::List(ifa_types::gc::IfaGc::new(row)));
        }

        Ok(IfaValue::List(ifa_types::gc::IfaGc::new(rows)))
    }

    // =========================================================================
    // REGEX OPERATIONS
    // =========================================================================

    /// Regex match (bá mu)
    pub fn ba_mu(&self, pattern: &str, text: &str) -> IfaResult<bool> {
        match Regex::new(pattern) {
            Ok(re) => Ok(re.is_match(text)),
            Err(e) => Err(IfaError::Custom(format!("Invalid regex: {}", e))),
        }
    }

    /// Regex find first match (wá_àkọ́kọ́)
    pub fn wa_akoko(&self, pattern: &str, text: &str) -> IfaResult<Option<String>> {
        match Regex::new(pattern) {
            Ok(re) => Ok(re.find(text).map(|m| m.as_str().to_string())),
            Err(e) => Err(IfaError::Custom(format!("Invalid regex: {}", e))),
        }
    }

    /// Regex find all matches (wá_gbogbo)
    pub fn wa_gbogbo(&self, pattern: &str, text: &str) -> IfaResult<Vec<String>> {
        match Regex::new(pattern) {
            Ok(re) => Ok(re.find_iter(text).map(|m| m.as_str().to_string()).collect()),
            Err(e) => Err(IfaError::Custom(format!("Invalid regex: {}", e))),
        }
    }

    /// Regex replace (rọ́pò)
    pub fn ropo(&self, pattern: &str, text: &str, replacement: &str) -> IfaResult<String> {
        match Regex::new(pattern) {
            Ok(re) => Ok(re.replace_all(text, replacement).to_string()),
            Err(e) => Err(IfaError::Custom(format!("Invalid regex: {}", e))),
        }
    }

    // =========================================================================
    // ROPE OPERATIONS (for large text editing)
    // =========================================================================

    /// Create rope from string
    pub fn rope_new(&self, s: &str) -> Rope {
        Rope::from_str(s)
    }

    /// Insert into rope at character index
    pub fn rope_insert(&self, rope: &mut Rope, idx: usize, text: &str) {
        rope.insert(idx, text);
    }

    /// Delete from rope (character range)
    pub fn rope_delete(&self, rope: &mut Rope, start: usize, end: usize) {
        rope.remove(start..end);
    }

    /// Get rope slice
    pub fn rope_slice(&self, rope: &Rope, start: usize, end: usize) -> String {
        rope.slice(start..end).to_string()
    }

    /// Get rope length in characters
    pub fn rope_len(&self, rope: &Rope) -> usize {
        rope.len_chars()
    }

    // --- English Aliases ---

    pub fn len(&self, s: &str) -> usize {
        self.gigun(s)
    }
    pub fn find(&self, haystack: &str, needle: &str) -> Option<usize> {
        self.wa(haystack, needle)
    }
    pub fn has(&self, haystack: &str, needle: &str) -> bool {
        self.ni(haystack, needle)
    }
    pub fn split(&self, s: &str, delimiter: &str) -> Vec<String> {
        self.pin(s, delimiter)
    }
    pub fn join(&self, parts: &[&str], separator: &str) -> String {
        self.dapo(parts, separator)
    }
    pub fn replace(&self, s: &str, from: &str, to: &str) -> String {
        self.yi_pada(s, from, to)
    }
    pub fn matches(&self, pattern: &str, text: &str) -> IfaResult<bool> {
        self.ba_mu(pattern, text)
    }
    pub fn encode(&self, val: &IfaValue) -> IfaResult<String> {
        self.yi_si_json(val)
    }
    pub fn decode(&self, json: &str) -> IfaResult<IfaValue> {
        self.yi_pada_json(json)
    }

    // =========================================================================
    // HTML OPERATIONS (`html` feature)
    // =========================================================================

    #[cfg(feature = "html")]
    /// Strip all HTML tags and return the plain text content (mọ́ — to clean).
    pub fn mo(&self, html: &str) -> IfaResult<String> {
        self.tumo_html(html)
    }

    #[cfg(feature = "html")]
    /// Parse and sanitize HTML — extract visible text nodes, skipping script/style/noscript/template (túmọ̀_html).
    pub fn tumo_html(&self, html: &str) -> IfaResult<String> {
        let dom = tl::parse(html, tl::ParserOptions::default())
            .map_err(|e| IfaError::Custom(format!("HTML parse error: {e}")))?;
        let parser = dom.parser();
        let mut text = String::new();
        collect_html_text(dom.children(), parser, &mut text);
        Ok(text)
    }

    #[cfg(feature = "html")]
    /// Extract attribute values from elements matching a CSS selector (wá_html_attr)
    pub fn wa_html_attr(&self, html: &str, selector: &str, attr: &str) -> IfaResult<Vec<String>> {
        let dom = tl::parse(html, tl::ParserOptions::default())
            .map_err(|e| IfaError::Custom(format!("HTML parse error: {e}")))?;
        let parser = dom.parser();
        let handle = dom
            .query_selector(selector)
            .ok_or_else(|| IfaError::Custom(format!("Invalid CSS selector '{selector}'")))?;
        let mut results = Vec::new();
        for node in handle {
            if let Some(tl::Node::Tag(tag)) = node.get(parser)
                && let Some(val_opt) = tag.attributes().get(attr)
            {
                let val = val_opt
                    .map(|v| v.as_utf8_str().into_owned())
                    .unwrap_or_default();
                results.push(val);
            }
        }
        Ok(results)
    }

    #[cfg(feature = "html")]
    /// Query selector — returns text content of all matching nodes (wáà — to look for).
    ///
    /// `ika.wa(html, "p")` → `["Para 1", "Para 2"]`
    pub fn wa_html(&self, html: &str, selector: &str) -> IfaResult<Vec<String>> {
        let dom = tl::parse(html, tl::ParserOptions::default())
            .map_err(|e| IfaError::Custom(format!("HTML parse error: {e}")))?;
        let parser = dom.parser();
        let mut results = Vec::new();
        if let Some(handle) = dom.query_selector(selector) {
            for node in handle {
                if let Some(n) = node.get(parser) {
                    results.push(n.inner_text(parser).to_string());
                }
            }
        }
        Ok(results)
    }

    #[cfg(feature = "html")]
    /// Get title of an HTML document (orúkọ).
    pub fn oruko_html(&self, html: &str) -> IfaResult<String> {
        Ok(self
            .wa_html(html, "title")?
            .into_iter()
            .next()
            .unwrap_or_default())
    }

    #[cfg(not(feature = "html"))]
    pub fn mo(&self, _html: &str) -> IfaResult<String> {
        Err(IfaError::NotImplemented("HTML feature disabled".into()))
    }

    #[cfg(not(feature = "html"))]
    pub fn tumo_html(&self, _html: &str) -> IfaResult<String> {
        Err(IfaError::NotImplemented("HTML feature disabled".into()))
    }

    #[cfg(not(feature = "html"))]
    pub fn wa_html(&self, _html: &str, _selector: &str) -> IfaResult<Vec<String>> {
        Err(IfaError::NotImplemented("HTML feature disabled".into()))
    }

    #[cfg(not(feature = "html"))]
    pub fn oruko_html(&self, _html: &str) -> IfaResult<String> {
        Err(IfaError::NotImplemented("HTML feature disabled".into()))
    }
    #[cfg(not(feature = "html"))]
    pub fn wa_html_attr(
        &self,
        _html: &str,
        _selector: &str,
        _attr: &str,
    ) -> IfaResult<Vec<String>> {
        Err(IfaError::NotImplemented("HTML feature disabled".into()))
    }
}

#[cfg(feature = "html")]
fn collect_html_text(handles: &[tl::NodeHandle], parser: &tl::Parser, out: &mut String) {
    for handle in handles {
        let Some(node) = handle.get(parser) else {
            continue;
        };
        match node {
            tl::Node::Tag(tag) => {
                let name = tag.name().as_utf8_str();
                if name.eq_ignore_ascii_case("script")
                    || name.eq_ignore_ascii_case("style")
                    || name.eq_ignore_ascii_case("noscript")
                    || name.eq_ignore_ascii_case("template")
                {
                    continue;
                }
                collect_html_text(tag.children().top().as_slice(), parser, out);
            }
            tl::Node::Raw(bytes) => {
                let raw = bytes.as_utf8_str();
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
                        out.push(' ');
                    }
                    out.push_str(trimmed);
                }
            }
            tl::Node::Comment(_) => {}
        }
    }
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0xFE20..=0xFE2F
    )
}

fn compose_yoruba_latin(base: char, mark: char) -> Option<char> {
    match (base, mark) {
        // Dot-below (U+0323)
        ('e', '\u{0323}') => Some('ẹ'),
        ('E', '\u{0323}') => Some('Ẹ'),
        ('o', '\u{0323}') => Some('ọ'),
        ('O', '\u{0323}') => Some('Ọ'),
        ('s', '\u{0323}') => Some('ṣ'),
        ('S', '\u{0323}') => Some('Ṣ'),
        // Grave (U+0300)
        ('a', '\u{0300}') => Some('à'),
        ('A', '\u{0300}') => Some('À'),
        ('e', '\u{0300}') => Some('è'),
        ('E', '\u{0300}') => Some('È'),
        ('i', '\u{0300}') => Some('ì'),
        ('I', '\u{0300}') => Some('Ì'),
        ('o', '\u{0300}') => Some('ò'),
        ('O', '\u{0300}') => Some('Ò'),
        ('u', '\u{0300}') => Some('ù'),
        ('U', '\u{0300}') => Some('Ù'),
        // Acute (U+0301)
        ('a', '\u{0301}') => Some('á'),
        ('A', '\u{0301}') => Some('Á'),
        ('e', '\u{0301}') => Some('é'),
        ('E', '\u{0301}') => Some('É'),
        ('i', '\u{0301}') => Some('í'),
        ('I', '\u{0301}') => Some('Í'),
        ('o', '\u{0301}') => Some('ó'),
        ('O', '\u{0301}') => Some('Ó'),
        ('u', '\u{0301}') => Some('ú'),
        ('U', '\u{0301}') => Some('Ú'),
        ('n', '\u{0301}') => Some('ń'),
        ('N', '\u{0301}') => Some('Ń'),
        ('n', '\u{0300}') => Some('ǹ'),
        ('N', '\u{0300}') => Some('Ǹ'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn test_string_ops() {
        let ika = Ika;
        assert_eq!(ika.so(&["Hello", " ", "World"]), "Hello World");
        assert_eq!(ika.gigun("Ifá"), 3);
        assert_eq!(ika.nla("hello"), "HELLO");
        assert_eq!(ika.pada("abc"), "cba");
    }

    #[test]
    fn test_regex() {
        let ika = Ika;
        assert!(ika.ba_mu(r"\d+", "abc123").unwrap());
        assert_eq!(
            ika.wa_akoko(r"\d+", "abc123xyz").unwrap(),
            Some("123".to_string())
        );
    }

    #[test]
    fn test_json_serialization() {
        let ika = Ika;
        let mut map = HashMap::new();
        map.insert("key".into(), IfaValue::str("value"));
        map.insert("number".into(), IfaValue::Int(42));
        let val = IfaValue::map(map);

        let json = ika.yi_si_json(&val).unwrap();
        // Skip brittle string containment checks (order/spacing varies)
        // Rely on round-trip deserialization below

        let deserialized = ika.yi_pada_json(&json).unwrap();
        if let IfaValue::Map(m) = deserialized {
            let m_ref = m.borrow();
            assert_eq!(m_ref.get("key"), Some(&IfaValue::str("value")));
            assert_eq!(m_ref.get("number"), Some(&IfaValue::Int(42)));
        } else {
            panic!("Expected Map");
        }
    }

    #[test]
    fn test_csv_serialization() {
        let ika = Ika;
        let rows = IfaValue::List(
            vec![
                IfaValue::List(vec![IfaValue::str("Name"), IfaValue::str("Age")].into()),
                IfaValue::List(vec![IfaValue::str("Alice"), IfaValue::Int(30)].into()),
                IfaValue::List(vec![IfaValue::str("Bob"), IfaValue::Int(25)].into()),
            ]
            .into(),
        );

        let csv = ika.yi_si_csv(&rows).unwrap();
        assert!(csv.contains("Name,Age"));
        assert!(csv.contains("Alice,30"));
        assert!(csv.contains("Bob,25"));

        // Test round trip
        let parsed = ika.yi_pada_csv(&csv, false).unwrap(); // false = treat headers as data
        if let IfaValue::List(l) = parsed {
            let l_ref = l.borrow();
            assert_eq!(l_ref.len(), 3);
            if let IfaValue::List(r0) = &l_ref[0] {
                assert_eq!(r0.borrow()[0], IfaValue::str("Name"));
            }
        }
    }

    #[test]
    fn test_url_encoding() {
        let ika = Ika;
        let text = "Hello World & Ifá";
        let encoded = ika.bo_asiri_url(text);
        assert_eq!(encoded, "Hello%20World%20%26%20If%C3%A1");

        let decoded = ika.titu_asiri_url(&encoded).unwrap();
        assert_eq!(decoded, text);
    }

    #[test]
    fn test_yoruba_unicode_nfc_and_graphemes() {
        let ika = Ika;
        let composed = "ẹ̀";
        let decomposed_dot_first = "e\u{0323}\u{0300}";
        let decomposed_tone_first = "e\u{0300}\u{0323}";
        assert_eq!(ika.normalize_nfc(decomposed_dot_first), composed);
        assert_eq!(ika.normalize_nfc(decomposed_tone_first), composed);
        assert!(ika.unicode_eq(composed, decomposed_dot_first));
        assert!(ika.unicode_eq(composed, decomposed_tone_first));
        assert_eq!(ika.grapheme_len(composed), 1);
        assert_eq!(ika.grapheme_len(decomposed_dot_first), 1);
        assert_eq!(ika.grapheme_len("Ifá-Ọ̀rọ̀"), 7);
    }

    #[cfg(feature = "html")]
    #[test]
    fn test_html_text_and_attrs() {
        let ika = Ika;
        let html = r#"
            <html>
              <head><style>body { color: red; }</style><script>alert("x")</script></head>
              <body>
                <p>Hello</p><p>World</p>
                <a href="https://example.com/a">A</a>
                <a href="/relative">B</a>
                <a>NoHref</a>
              </body>
            </html>
        "#;
        let text = ika.tumo_html(html).unwrap();
        assert!(text.contains("Hello World"), "got: {text}");
        assert!(!text.contains("alert"));
        assert!(!text.contains("color: red"));

        let hrefs = ika.wa_html_attr(html, "a", "href").unwrap();
        assert_eq!(hrefs, vec!["https://example.com/a", "/relative"]);
        assert!(ika.wa_html_attr(html, "span", "href").unwrap().is_empty());
        assert!(ika.wa_html_attr(html, "div[broken", "href").is_err());
    }
}
