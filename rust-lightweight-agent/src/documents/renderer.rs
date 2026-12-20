use crate::agent::types::{AgentToolResult, Block};
use base64::Engine;
use tokio_util::sync::CancellationToken;
pub(super) fn worker(
    data: &[u8],
    fmt: &str,
    action: &str,
    page: u64,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, String> {
    let image = std::env::var("RLA_DOCUMENT_IMAGE")
        .map_err(|_| "Set RLA_DOCUMENT_IMAGE to a trusted local Docker image ID")?;
    crate::execution::sandbox::run(
        &image,
        include_str!("worker.py"),
        &[fmt, action, &page.to_string()],
        data,
        if action == "render" {
            4 * 1024 * 1024
        } else {
            8 * 1024 * 1024
        },
        cancel,
    )
}
pub(crate) fn render(
    data: &[u8],
    fmt: &str,
    page: u64,
    cancel: &CancellationToken,
) -> Result<AgentToolResult, String> {
    let rendered;
    let (bytes, count, mime) = match fmt {
        "jpeg" | "png" if page == 1 && data.len() <= 4 * 1024 * 1024 => (
            data,
            1,
            if fmt == "png" {
                "image/png"
            } else {
                "image/jpeg"
            },
        ),
        "pdf" | "pptx" | "xlsx" | "docx" => {
            rendered = worker(data, fmt, "render", page, cancel)?;
            if rendered.len() < 12 || !rendered[4..].starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err("Invalid rendered page".into());
            }
            (
                &rendered[4..],
                u32::from_be_bytes(rendered[..4].try_into().unwrap()),
                "image/png",
            )
        }
        _ => return Err("Unsupported image, page or size".into()),
    };
    Ok(AgentToolResult {
        content: vec![Block::Image {
            mime_type: mime.into(),
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        }],
        details: serde_json::json!({"page":page,"pages":count,"format":fmt}),
        terminate: None,
        metadata: Default::default(),
    })
}
