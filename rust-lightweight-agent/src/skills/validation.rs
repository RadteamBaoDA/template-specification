use super::executor;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
pub(super) fn validate(
    path: &str,
    data: &[u8],
    cancel: &CancellationToken,
) -> Result<Value, String> {
    if data.is_empty() {
        return Err("Empty output".into());
    }
    let fmt = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let validator = match fmt.as_str() {
        "docx" | "xlsx" | "pptx" | "pdf" => {
            let report = executor::worker(&fmt, data, 4096, cancel)?;
            let checked: Value =
                serde_json::from_slice(&report).map_err(|_| "Invalid validation report")?;
            if checked["valid"] != true || checked["format"] != fmt {
                return Err("Validation failed".into());
            }
            "skill_worker_validator"
        }
        "txt" | "csv" | "md" | "json" => {
            let text = std::str::from_utf8(data).map_err(|_| "Expected UTF-8")?;
            if text.trim().is_empty() || text.contains('\0') {
                return Err("Invalid text".into());
            }
            if fmt == "json" {
                crate::achl::reject_duplicate_json_keys(data).map_err(|_| "Invalid JSON")?;
                serde_json::from_slice::<Value>(data).map_err(|_| "Invalid JSON")?;
                "builtin_json_validator"
            } else {
                "builtin_text_validator"
            }
        }
        _ => return Err("Unsupported output format".into()),
    };
    Ok(json!({
        "valid": true,
        "format": fmt,
        "bytes": data.len() as u64,
        "sha256": crate::achl::sha256_hex(data),
        "validator": validator,
    }))
}
