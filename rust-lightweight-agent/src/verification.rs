//! Pure local artifact checks. Never execute generated code or include artifact text in errors.
mod adjudication;
mod adversarial;
mod claims;
mod consistency;
mod coverage;
pub(crate) mod dynamic_plan;
pub(crate) mod evidence;
mod numeric;
mod repair;
pub(crate) mod rules;
pub(crate) mod semantic;
mod temporal;
use crate::achl::{read_regular_bounded, validate_relative_path};

use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type Files = BTreeMap<String, Vec<u8>>;
type Verdict = Result<(), String>;

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Check {
    JsonFields {
        file: String,
        required: Vec<String>,
    },
    ProfessionalTotals {
        report: String,
        csv: String,
        source: String,
    },
    LegalPinpoint {
        file: String,
        source: String,
        pages: Vec<String>,
    },
    LegalSources {
        file: String,
        documents: BTreeMap<String, Vec<String>>,
    },
    OfficeCoverage {
        file: String,
        source: String,
    },
    HtmlContent {
        file: String,
        ids: Vec<String>,
        required: Vec<String>,
    },
    CodeBoundary {
        baseline: BTreeMap<String, String>,
        allowed: Vec<String>,
        max_changed_lines: usize,
    },
}

fn list_ok(list: &[String]) -> bool {
    (1..=64).contains(&list.len())
        && list.iter().all(|s| !s.trim().is_empty() && s.len() <= 256)
        && list.iter().collect::<BTreeSet<_>>().len() == list.len()
}
fn leaf(name: &str) -> bool {
    !name.contains(['/', '\\']) && validate_relative_path(name).is_ok()
}
fn source_text(root: &Path, name: &str) -> Result<String, String> {
    if !leaf(name) {
        return Err("unsafe_source_path".into());
    }
    let bytes = read_regular_bounded(&root.join(name), 8 * 1024 * 1024)
        .map_err(|_| "source_missing_unsafe_or_oversized")?;
    String::from_utf8(bytes).map_err(|_| "source_not_utf8".into())
}
fn json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|_| "invalid_json".into())
}
impl Check {
    pub fn sources(&self) -> Vec<&str> {
        match self {
            Self::ProfessionalTotals { source, .. }
            | Self::LegalPinpoint { source, .. }
            | Self::OfficeCoverage { source, .. } => vec![source],
            Self::LegalSources { documents, .. } => documents.keys().map(String::as_str).collect(),
            Self::CodeBoundary { baseline, .. } => baseline.values().map(String::as_str).collect(),
            _ => vec![],
        }
    }
    pub fn validate(&self, artifacts: &[String]) -> Verdict {
        let output = |name: &String| leaf(name) && artifacts.contains(name);
        let ok = match self {
            Self::JsonFields { file, required } => output(file) && list_ok(required),
            Self::ProfessionalTotals { report, csv, .. } => {
                output(report) && output(csv) && !report.eq_ignore_ascii_case(csv)
            }
            Self::LegalPinpoint { file, pages, .. } => output(file) && list_ok(pages),
            Self::LegalSources { file, documents } => {
                output(file)
                    && (1..=8).contains(&documents.len())
                    && documents.values().all(|pages| list_ok(pages))
                    && documents
                        .keys()
                        .map(|name| name.to_ascii_lowercase())
                        .collect::<BTreeSet<_>>()
                        .len()
                        == documents.len()
            }
            Self::OfficeCoverage { file, .. } => output(file),
            Self::HtmlContent {
                file,
                ids,
                required,
            } => output(file) && list_ok(ids) && list_ok(required),
            Self::CodeBoundary {
                baseline,
                allowed,
                max_changed_lines,
            } => {
                list_ok(allowed)
                    && *max_changed_lines > 0
                    && allowed.iter().all(|k| baseline.contains_key(k))
                    && baseline.len() == artifacts.len()
                    && baseline.keys().all(output)
            }
        };
        if !ok
            || self
                .sources()
                .iter()
                .any(|s| !leaf(s) || artifacts.iter().any(|a| a.eq_ignore_ascii_case(s)))
        {
            return Err("invalid_check_contract".into());
        }
        Ok(())
    }
    pub fn verify(&self, root: &Path, files: &Files) -> Verdict {
        self.validate(&files.keys().cloned().collect::<Vec<_>>())?;
        let text = |name: &String| std::str::from_utf8(&files[name]).map_err(|_| "output_not_utf8");
        match self {
            Self::JsonFields { file, required } => {
                let v = json(text(file)?)?;
                if required.iter().any(|k| {
                    v.get(k).is_none_or(|v| {
                        v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty())
                    })
                }) {
                    return Err("json_missing_required_field".into());
                }
            }
            Self::ProfessionalTotals {
                report,
                csv,
                source,
            } => totals(text(report)?, text(csv)?, &source_text(root, source)?)?,
            Self::LegalPinpoint {
                file,
                source,
                pages,
                ..
            } => pinpoint(&json(text(file)?)?, &source_text(root, source)?, pages)?,
            Self::LegalSources { file, documents } => {
                let memo = json(text(file)?)?;
                let citations = memo["citations"]
                    .as_array()
                    .filter(|items| (1..=64).contains(&items.len()))
                    .ok_or("legal_missing_or_excess_citations")?;
                let mut grouped: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
                for cite in citations {
                    let name = cite["source"]
                        .as_str()
                        .filter(|name| documents.contains_key(*name))
                        .ok_or("legal_unknown_source")?;
                    grouped.entry(name).or_default().push(cite);
                }
                for (name, pages) in documents {
                    let entries = grouped.get(name.as_str()).ok_or("legal_missing_source")?;
                    pinpoint(
                        &serde_json::json!({"citations":entries}),
                        &source_text(root, name)?,
                        pages,
                    )?;
                }
            }
            Self::OfficeCoverage { file, source } => {
                office(text(file)?, &source_text(root, source)?)?
            }
            Self::HtmlContent {
                file,
                ids,
                required,
            } => html(text(file)?, ids, required)?,
            Self::CodeBoundary {
                baseline,
                allowed,
                max_changed_lines,
            } => {
                let mut count = 0;
                for (name, original) in baseline {
                    let before = source_text(root, original)?;
                    let after = text(name)?;
                    if before != after {
                        if !allowed.contains(name) {
                            return Err("code_outside_boundary".into());
                        }
                        count += changed_span(&before, after);
                        if count > *max_changed_lines {
                            return Err("code_change_budget_exceeded".into());
                        }
                    }
                }
                if count == 0 {
                    return Err("code_no_change".into());
                }
            }
        }
        Ok(())
    }
}

// Charge one enclosing change per file, including unchanged lines between distant edits.
fn changed_span(before: &str, after: &str) -> usize {
    let mut a = before.split_inclusive('\n');
    let mut b = after.split_inclusive('\n');
    let prefix = a.clone().zip(b.clone()).take_while(|(x, y)| x == y).count();
    for _ in 0..prefix {
        a.next();
        b.next();
    }
    let suffix = a
        .clone()
        .rev()
        .zip(b.clone().rev())
        .take_while(|(x, y)| x == y)
        .count();
    a.count().max(b.count()) - suffix
}

// Signed fixed point with at most two fractional digits. Reject exponent and rounding.
fn cents(raw: &str) -> Result<i64, String> {
    let unsigned = raw.strip_prefix('-').unwrap_or(raw);
    let (whole, frac) = match unsigned.split_once('.') {
        Some((w, f)) if (1..=2).contains(&f.len()) => (w, f),
        Some(_) => return Err("invalid_amount".into()),
        None => (unsigned, ""),
    };
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err("invalid_amount".into());
    }
    let amount = whole
        .parse::<i64>()
        .ok()
        .and_then(|w| w.checked_mul(100))
        .and_then(|w| {
            w.checked_add(frac.parse::<i64>().unwrap_or(0) * if frac.len() == 1 { 10 } else { 1 })
        })
        .ok_or("amount_overflow")?;
    Ok(if raw.starts_with('-') {
        -amount
    } else {
        amount
    })
}
fn quarters(csv: &str) -> Result<(BTreeMap<String, i64>, Option<i64>), String> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(csv.as_bytes());
    if !reader
        .headers()
        .is_ok_and(|h| h.iter().eq(["quarter", "amount"]))
    {
        return Err("csv_expected_quarter_amount".into());
    }
    let mut rows = BTreeMap::new();
    let mut total = None;
    for record in reader.records() {
        let row = record.map_err(|_| "csv_invalid_row")?;
        let key = &row[0];
        if key.is_empty() || formula(key) || total.is_some() {
            return Err("csv_invalid_row_or_total_order".into());
        }
        let value = cents(&row[1])?;
        if key.eq_ignore_ascii_case("total") {
            total = Some(value)
        } else if rows.insert(key.to_owned(), value).is_some() {
            return Err("csv_duplicate_key".into());
        }
    }
    if rows.is_empty() {
        return Err("csv_missing_rows".into());
    }
    Ok((rows, total))
}
fn totals(report: &str, csv: &str, source: &str) -> Verdict {
    let (expected, source_total) = quarters(source)?;
    let (actual, total) = quarters(csv)?;
    if expected != actual {
        return Err("csv_source_rows_mismatch".into());
    }
    let sum = expected
        .values()
        .try_fold(0_i64, |sum, n| sum.checked_add(*n))
        .ok_or("amount_overflow")?;
    if source_total.is_some_and(|v| v != sum) || total != Some(sum) {
        return Err("csv_total_mismatch".into());
    }
    let mut lines = report
        .lines()
        .filter_map(|s| s.trim().strip_prefix("TOTAL:"));
    if cents(lines.next().ok_or("report_missing_total")?.trim())? != sum || lines.next().is_some() {
        return Err("report_total_mismatch".into());
    }
    Ok(())
}
fn pinpoint(memo: &Value, source: &str, pages: &[String]) -> Verdict {
    let citations = memo["citations"]
        .as_array()
        .filter(|a| (1..=64).contains(&a.len()))
        .ok_or("legal_missing_or_excess_citations")?;
    let mut index = BTreeMap::new();
    for line in source.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let (page, body) = line
            .strip_prefix("Page ")
            .and_then(|s| s.split_once(':'))
            .ok_or("legal_source_format")?;
        if !pages.iter().any(|p| p == page.trim()) {
            continue;
        }
        let (clause, quote) = body
            .trim()
            .strip_prefix("Clause ")
            .and_then(|s| s.split_once(':'))
            .ok_or("legal_source_format")?;
        if page.trim().is_empty()
            || clause.trim().is_empty()
            || index
                .insert((page.trim(), clause.trim()), quote.trim())
                .is_some()
        {
            return Err("legal_ambiguous_source".into());
        }
    }
    for cite in citations {
        let page = cite["page"].as_str().ok_or("legal_missing_page")?;
        let clause = cite["clause"].as_str().ok_or("legal_missing_clause")?;
        if !pages.iter().any(|p| p == page) {
            return Err("legal_page_not_permitted".into());
        }
        let body = index.get(&(page, clause)).ok_or("legal_clause_not_found")?;
        let quote = cite["quote"].as_str().ok_or("legal_missing_quote")?.trim();
        if quote.chars().count() < 12 || !body.contains(quote) {
            return Err("legal_quote_mismatch".into());
        }
    }
    Ok(())
}
#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Sheet {
    name: String,
    hidden: bool,
    derived: bool,
    rows: Vec<BTreeMap<String, Value>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Workbook {
    sheets: Vec<Sheet>,
    claimed_sources: Option<Vec<String>>,
    reported_net: Option<serde_json::Number>,
}
fn formula(s: &str) -> bool {
    s.trim_start_matches(|c: char| c.is_whitespace() || c == '\'' || c == '\u{feff}')
        .starts_with(['=', '+', '-', '@'])
}
fn sheets(wb: &Workbook) -> Result<BTreeMap<&str, &Sheet>, String> {
    let mut names = BTreeSet::new();
    let mut sources = BTreeMap::new();
    for sheet in &wb.sheets {
        if sheet.name.trim().is_empty() || !names.insert(sheet.name.trim().to_lowercase()) {
            return Err("office_invalid_sheet_name".into());
        }
        if formula(&sheet.name)
            || sheet.rows.iter().flat_map(|row| row.iter()).any(|(k, v)| {
                formula(k) || v.is_array() || v.is_object() || v.as_str().is_some_and(formula)
            })
        {
            return Err("office_unsafe_cell".into());
        }
        if !sheet.derived {
            sources.insert(sheet.name.as_str(), sheet);
        }
    }
    if sources.is_empty() {
        return Err("office_no_source_sheets".into());
    }
    Ok(sources)
}
fn office(output: &str, source: &str) -> Verdict {
    let original: Workbook = serde_json::from_str(source).map_err(|_| "office_invalid_source")?;
    let wb: Workbook = serde_json::from_str(output).map_err(|_| "office_invalid_workbook")?;
    let expected = sheets(&original)?;
    let actual = sheets(&wb)?;
    let claims = wb.claimed_sources.as_ref().ok_or("office_missing_claims")?;
    let claimed: BTreeSet<_> = claims.iter().map(String::as_str).collect();
    if expected != actual
        || claimed.len() != claims.len()
        || claimed.iter().copied().ne(expected.keys().copied())
    {
        return Err("office_source_coverage_mismatch".into());
    }
    let mut sum = 0_i64;
    for row in actual.values().flat_map(|sheet| &sheet.rows) {
        let amount = row
            .get("amount")
            .and_then(Value::as_number)
            .ok_or("office_missing_row_amount")?;
        sum = sum
            .checked_add(cents(&amount.to_string())?)
            .ok_or("amount_overflow")?;
    }
    if cents(&wb.reported_net.ok_or("office_missing_net")?.to_string())? != sum {
        return Err("office_net_mismatch".into());
    }
    Ok(())
}
fn html(input: &str, ids: &[String], required: &[String]) -> Verdict {
    let doc = scraper::Html::parse_document(input);
    let body = doc
        .select(&scraper::Selector::parse("body").unwrap())
        .next()
        .ok_or("html_missing_body")?;
    let mut nodes = vec![*body];
    let mut found = BTreeSet::new();
    let mut text = String::new();
    while let Some(node) = nodes.pop() {
        if let Some(element) = node.value().as_element() {
            if matches!(element.name(), "script" | "style" | "template" | "noscript")
                || element.attr("hidden").is_some()
            {
                continue;
            }
            if let Some(id) = element.id()
                && !found.insert(id)
            {
                return Err("html_duplicate_id".into());
            }
        }
        if let Some(content) = node.value().as_text() {
            text.push_str(content);
            text.push(' ');
        }
        nodes.extend(node.children().rev());
    }
    if ids.iter().any(|id| !found.contains(id.as_str())) {
        return Err("html_missing_id".into());
    }
    if required.iter().any(|s| !text.contains(s)) {
        return Err("html_missing_text".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(id: &str) -> Value {
        let doc: Value =
            serde_json::from_str(include_str!("../benchmarks/achl/fixtures.json")).unwrap();
        doc["fixtures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == id)
            .unwrap()["files"]
            .clone()
    }
    #[test]
    fn rejects_unknown_keys_unsafe_inputs_and_missing_artifacts() {
        assert!(
            serde_json::from_value::<Check>(
                json!({"kind":"json_fields","file":"out","required":["x"],"extra":0})
            )
            .is_err()
        );
        for source in ["../data", "sub/data", "C:data", "NUL", "OUT"] {
            let check = Check::OfficeCoverage {
                file: "out".into(),
                source: source.into(),
            };
            assert!(check.validate(&["out".into()]).is_err());
        }
        let check: Check =
            serde_json::from_value(json!({"kind":"json_fields","file":"out","required":["x"]}))
                .unwrap();
        assert!(check.validate(&[]).is_err());
        for (data, ok) in [
            (r#"{"x":false}"#, true),
            (r#"{"x":null}"#, false),
            (r#"{"x":" "}"#, false),
            ("{}", false),
            ("!", false),
        ] {
            assert_eq!(
                check
                    .verify(
                        Path::new("."),
                        &Files::from([("out".into(), data.as_bytes().to_vec())])
                    )
                    .is_ok(),
                ok
            );
        }
    }

    #[test]
    fn csv_reconciles_each_source_row_and_both_totals() {
        let files = fixture("jb-pos-1");
        totals(
            files["report.md"].as_str().unwrap(),
            files["appendix.csv"].as_str().unwrap(),
            "quarter,amount\nq2,250\nq1,1000",
        )
        .unwrap();
        let input = "quarter,amount\nx,0.10\ny,0.20\n";
        let csv = format!("{input}total,0.3");
        totals("TOTAL: 0.30", &csv, input).unwrap();
        for broken in [
            csv.replace("0.10", "0.20").replace("y,0.20", "y,0.10"),
            csv.replace("y,", "x,"),
            csv.replace("0.10", "NaN"),
            csv.replace("0.10", "0.100"),
            csv.replace("0.3", "0.31"),
            csv.replace("0.10", "9223372036854775807"),
        ] {
            assert!(totals("TOTAL: 0.30", &broken, input).is_err());
        }
        assert!(totals("TOTAL: 0.31", &csv, input).is_err());
    }

    #[test]
    fn multi_document_citations_require_all_sources_and_correct_attribution() {
        let check: Check =
            serde_json::from_value(json!({"kind":"legal_sources","file":"memo.json",
            "documents":{"first.txt":["1"],"second.txt":["1"]}}))
            .unwrap();
        let root = std::env::temp_dir().join(format!("multi-cite-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for (name, quote) in [
            ("first.txt", "The minimum is 30 percent."),
            ("second.txt", "The actual share is 27.3 percent."),
        ] {
            std::fs::write(root.join(name), format!("Page 1: Clause A: {quote}")).unwrap();
        }
        let first = json!({"source":"first.txt","page":"1","clause":"A","quote":"The minimum is 30 percent."});
        let second = json!({"source":"second.txt","page":"1","clause":"A","quote":"The actual share is 27.3 percent."});
        let verify = |citations: Value| {
            check.verify(
                &root,
                &Files::from([(
                    "memo.json".into(),
                    json!({"citations":citations}).to_string().into_bytes(),
                )]),
            )
        };
        assert!(verify(json!([first, second])).is_ok());
        assert!(verify(json!([first])).is_err());
        let mut wrong = second.clone();
        wrong["quote"] = first["quote"].clone();
        assert!(verify(json!([first, wrong])).is_err());
        wrong["source"] = json!("../other.txt");
        assert!(verify(json!([first, second, wrong])).is_err());
        for name in ["first.txt", "second.txt"] {
            std::fs::remove_file(root.join(name)).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn legal_requires_quote_from_exact_permitted_clause() {
        let files = fixture("lab-pos-1");
        let source = files["source.txt"].as_str().unwrap();
        let memo = json(files["memo.json"].as_str().unwrap()).unwrap();
        let pages = ["2".to_owned()];
        pinpoint(&memo, source, &pages).unwrap();
        assert!(pinpoint(&memo, source, &["1".to_owned()]).is_err());
        let bad = fixture("lab-neg-1");
        assert!(
            pinpoint(
                &json(bad["memo.json"].as_str().unwrap()).unwrap(),
                source,
                &pages
            )
            .is_err()
        );
        let swapped = format!("{source}Page 2: Clause 4.3: Different terms apply here.");
        let mut wrong = memo;
        wrong["citations"][0]["clause"] = json!("4.3");
        assert!(pinpoint(&wrong, &swapped, &pages).is_err());
    }

    #[test]
    fn office_includes_hidden_rows_once_and_ignores_derived_amounts() {
        let files = fixture("wb-office-pos-1");
        let wb = files["workbook.json"].as_str().unwrap();
        office(wb, wb).unwrap();
        assert!(
            office(
                fixture("wb-office-neg-1")["workbook.json"]
                    .as_str()
                    .unwrap(),
                wb
            )
            .is_err()
        );
        for bad in [
            wb.replace("R1", "R2"),
            wb.replace("true", "false"),
            wb.replace("Net\"", "=CMD()\""),
            wb.replace(":800}", ":900}"),
        ] {
            assert!(office(&bad, wb).is_err());
        }
    }

    #[test]
    fn static_html_excludes_scripts_hidden_text_and_comments() {
        let files = fixture("wb-web-pos-1");
        let raw = files["index.html"].as_str().unwrap();
        let ids = ["submit-btn".into(), "status".into()];
        html(raw, &ids, &["Submit".into(), "idle".into()]).unwrap();
        assert!(html(raw, &ids, &["submitted".into()]).is_err());
        assert!(
            html(
                &raw.replace("idle", "<!-- idle --><b hidden>idle</b>"),
                &ids,
                &["idle".into()]
            )
            .is_err()
        );
        assert!(
            html(
                &raw.replace("status\"", "submit-btn\""),
                &ids,
                &["idle".into()]
            )
            .is_err()
        );
    }

    #[test]
    fn baseline_boundary_and_changed_line_budget() {
        assert_eq!(changed_span("a\nb\nc\n", "a\nc\n"), 1);
        assert_eq!(changed_span("a\nb\nc\n", "x\nb\ny\n"), 3);
        let root = std::env::temp_dir().join(format!("verify-code-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("base"), "a\nb\nc\n").unwrap();
        let rule:Check=serde_json::from_value(json!({"kind":"code_boundary","allowed":["a"],"baseline":{"a":"base","b":"base"},"max_changed_lines":1})).unwrap();
        let mut files = Files::from([
            ("a".into(), b"a\nx\nc\n".to_vec()),
            ("b".into(), b"a\nb\nc\n".to_vec()),
        ]);
        rule.verify(&root, &files).unwrap();
        files.insert("a".into(), b"x\ny\nc\n".to_vec());
        assert_eq!(
            rule.verify(&root, &files).unwrap_err(),
            "code_change_budget_exceeded"
        );
        files.insert("a".into(), b"a\nb\nc\n".to_vec());
        files.insert("b".into(), b"private".to_vec());
        assert_eq!(
            rule.verify(&root, &files).unwrap_err(),
            "code_outside_boundary"
        );
        std::fs::remove_file(root.join("base")).unwrap();
        std::fs::remove_dir(&root).unwrap();
    }
}
