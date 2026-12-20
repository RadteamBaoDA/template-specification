pub(crate) fn format(path: &str, data: &[u8]) -> Result<&'static str, String> {
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if data.starts_with(b"%PDF-") {
        return Ok("pdf");
    }
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok("png");
    }
    if data.starts_with(&[255, 216, 255]) {
        return Ok("jpeg");
    }
    if data.starts_with(b"PK\x03\x04") {
        let archive =
            zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| "invalid archive")?;
        if archive.len() > 1024 {
            return Err("archive limit".into());
        }
        for (entry, fmt) in [
            ("xl/workbook.xml", "xlsx"),
            ("word/document.xml", "docx"),
            ("ppt/presentation.xml", "pptx"),
        ] {
            if archive.index_for_name(entry).is_some() {
                return Ok(fmt);
            }
        }
    }
    if std::str::from_utf8(data).is_ok() && !data.contains(&0) {
        return Ok(match ext.as_str() {
            "csv" => "csv",
            "json" => "json",
            "tsv" => "tsv",
            _ => "text",
        });
    }
    Err("Unknown document signature".into())
}
