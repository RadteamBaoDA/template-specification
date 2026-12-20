//! Recalculate a disposable copy. Compare results at the original coordinates.
use crate::tools::documents::xlsx_read;
use serde_json::Value;
use tokio_util::sync::CancellationToken;
pub(crate) fn calculate(
    data: &[u8],
    sheet: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Value, String> {
    let mut original = xlsx_read(data, sheet, cancel)?;
    let bytes = super::renderer::worker(data, "xlsx", "calculate", 1, cancel)?;
    let updated = xlsx_read(&bytes, original["sheet"].as_str(), cancel)?;
    if updated["sheets"] != original["sheets"] {
        return Err("Worksheet set changed".into());
    }
    let index = |v: &Value| (v["row"].as_u64(), v["column"].as_u64());
    let cells = |v: &Value| {
        v["cells"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (index(c), c["value"].clone()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let cached = cells(&original);
    let current = cells(&updated);
    let mut consistent = true;
    for entry in original["formulas"].as_array_mut().unwrap() {
        let key = index(entry);
        if !updated["formulas"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| index(f) == key)
        {
            return Err("Formula lost during recalculation".into());
        }
        let value = current
            .get(&key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
            .ok_or("Unresolved formula")?;
        let prior = cached.get(&key).and_then(Value::as_str);
        consistent &= prior == Some(value);
        entry["cached"] = serde_json::json!(prior);
        entry["computed"] = value.into();
    }
    original["consistent"] = consistent.into();
    original["engine"] = "LibreOffice".into();
    original["cells"] = updated["cells"].clone();
    Ok(original)
}
