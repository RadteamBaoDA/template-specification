//! `web_fetch` (D-71): GET a public http(s) URL and return it as text.
//!
//! Every hop (first request and each redirect) resolves the host here and refuses unless all
//! addresses are public, then connects to the checked address, so DNS cannot change between
//! the check and the connection. Through a proxy the host is still checked locally but the
//! proxy resolves it again; a rebinding at the proxy is a residual risk (the proxy is
//! operator-configured and is the trust boundary there).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio_tungstenite::tungstenite::http::Uri;
use tokio_util::sync::CancellationToken;

use crate::agent::types::{AgentToolResult, Block, Fields};
use crate::net::{Connector, ProxyConfig, Stream, Target};
use crate::tools::truncate::{Keep, truncate_output};

const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const LINE_LIMIT: u64 = 16 * 1024;
const MAX_HEADERS: usize = 100;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebFetchInput {
    pub url: String,
    #[serde(default)]
    pub max_bytes: Option<usize>,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "url": { "type": "string", "description": "http:// or https:// URL of a public web page" },
            "max_bytes": { "type": "integer", "minimum": 1, "description": "Lower the download cap (default and maximum: 5242880)" }
        },
        "required": ["url"],
        "additionalProperties": false
    })
}

pub fn description() -> &'static str {
    "Fetch a public web page (GET) and return it as text. HTML is reduced to readable text. Only http/https URLs on the public internet are allowed (no localhost, private or link-local addresses); at most 5 redirects, 5 MB, 30 s. Non-2xx responses are errors."
}

pub fn snippet() -> &'static str {
    "Fetch a public web page as text"
}

pub fn guidelines() -> Vec<String> {
    vec![
        "Use web_fetch to read documentation or a page the user pointed to; it cannot reach local or private network addresses."
            .into(),
    ]
}

pub fn validate_input(args: &Fields) -> Result<WebFetchInput, String> {
    let input: WebFetchInput = serde_json::from_value(Value::Object(args.clone()))
        .map_err(|e| format!("Invalid web_fetch arguments: {e}"))?;
    if input.max_bytes == Some(0) {
        return Err("max_bytes must be at least 1".into());
    }
    parse_url(&input.url)?;
    Ok(input)
}

/// Public means routable on the internet: none of the reserved, private, loopback, link-local,
/// multicast, documentation or transition ranges, and for IPv6 forms that embed an IPv4
/// address (mapped, compatible, NAT64, 6to4) the embedded address must be public too.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => v4_public(a),
        IpAddr::V6(a) => {
            let s = a.segments();
            let v4 = |hi: u16, lo: u16| {
                v4_public(Ipv4Addr::new(
                    (hi >> 8) as u8,
                    hi as u8,
                    (lo >> 8) as u8,
                    lo as u8,
                ))
            };
            if s[..5] == [0; 5] && (s[5] == 0xffff || s[5] == 0) {
                // ::ffff:a.b.c.d (mapped) and ::a.b.c.d (compatible; also :: and ::1)
                return v4(s[6], s[7]);
            }
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                return v4(s[6], s[7]);
            }
            if s[0] == 0x2002 {
                return v4(s[1], s[2]);
            }
            !(s[0] & 0xfe00 == 0xfc00 // fc00::/7
                || s[0] & 0xffc0 == 0xfe80 // fe80::/10
                || s[0] & 0xffc0 == 0xfec0 // fec0::/10 (deprecated site-local)
                || s[0] >> 8 == 0xff // multicast
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1)) // 64:ff9b:1::/48
        }
    }
}

fn v4_public(a: Ipv4Addr) -> bool {
    let o = a.octets();
    !(o[0] == 0
        || o[0] == 10
        || (o[0] == 100 && o[1] & 0xc0 == 64)
        || o[0] == 127
        || (o[0] == 169 && o[1] == 254)
        || (o[0] == 172 && o[1] & 0xf0 == 16)
        || (o[..3] == [192, 0, 0])
        || (o[..3] == [192, 0, 2])
        || (o[0] == 192 && o[1] == 168)
        || (o[0] == 198 && o[1] & 0xfe == 18)
        || (o[..3] == [198, 51, 100])
        || (o[..3] == [203, 0, 113])
        || o[0] >= 224) // multicast, reserved, broadcast
}

/// Resolves `host` and returns the first address after checking that all of them are public
/// (`allow_private` is a Rust-API escape hatch for tests; the model and the CLI cannot set it).
pub async fn resolve_public(
    host: &str,
    port: u16,
    allow_private: bool,
) -> Result<SocketAddr, String> {
    let addrs: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((host, port))
            .await
            .map_err(|e| format!("Cannot resolve {host}: {e}"))?
            .collect(),
    };
    let first = *addrs
        .first()
        .ok_or_else(|| format!("Cannot resolve {host}: no addresses"))?;
    if !allow_private && let Some(bad) = addrs.iter().find(|a| !is_public_ip(a.ip())) {
        return Err(format!(
            "Refused: {host} resolves to a non-public address ({}); web_fetch only reaches the public internet",
            bad.ip()
        ));
    }
    Ok(first)
}

struct Url {
    uri: Uri,
    target: Target,
    host_header: String,
    path: String,
}

fn parse_url(raw: &str) -> Result<Url, String> {
    let raw = raw.trim();
    let uri: Uri = raw.parse().map_err(|_| "Invalid URL".to_owned())?;
    let tls = match uri.scheme_str() {
        Some("http") => false,
        Some("https") => true,
        _ => return Err("Only http:// and https:// URLs are supported".into()),
    };
    let authority = uri.authority().ok_or("URL has no host")?;
    if authority.as_str().contains('@') {
        return Err("URLs with user info are not allowed".into());
    }
    let host = authority.host();
    let bare = host.trim_matches(['[', ']']);
    let ok = if host.starts_with('[') {
        bare.parse::<std::net::Ipv6Addr>().is_ok()
    } else {
        !bare.is_empty()
            && bare
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'_')
    };
    if !ok {
        return Err("Invalid host in URL".into());
    }
    let port = authority.port_u16().unwrap_or(if tls { 443 } else { 80 });
    let path = uri
        .path_and_query()
        .map_or("/".to_owned(), |p| p.as_str().to_owned());
    Ok(Url {
        host_header: authority.as_str().to_owned(),
        target: Target {
            tls,
            host: bare.to_owned(),
            port,
        },
        path: if path.is_empty() { "/".into() } else { path },
        uri,
    })
}

/// Absolute URL for a `Location` value relative to `base`.
pub fn resolve_location(base: &str, loc: &str) -> Result<String, String> {
    let loc = loc.trim();
    let base = parse_url(base)?;
    let scheme = base.uri.scheme_str().unwrap_or("http");
    let auth = base.host_header.as_str();
    let url = if loc.contains("://") {
        loc.to_owned()
    } else if let Some(rest) = loc.strip_prefix("//") {
        format!("{scheme}://{rest}")
    } else if loc.starts_with('/') {
        format!("{scheme}://{auth}{loc}")
    } else if loc.starts_with('?') {
        format!("{scheme}://{auth}{}{loc}", base.uri.path())
    } else {
        let dir = &base.uri.path()[..base.uri.path().rfind('/').map_or(0, |i| i + 1)];
        format!("{scheme}://{auth}{dir}{loc}")
    };
    // Normalise dot segments in the path part.
    let parsed = parse_url(&url)?;
    let (path, query) = match parsed.path.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (parsed.path.as_str(), None),
    };
    let mut segs: Vec<&str> = Vec::new();
    for s in path.split('/').skip(1) {
        match s {
            "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    let mut out = format!(
        "{}://{}/{}",
        parsed.uri.scheme_str().unwrap_or("http"),
        parsed.host_header,
        segs.join("/")
    );
    if let Some(q) = query {
        out.push('?');
        out.push_str(q);
    }
    Ok(out)
}

struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    truncated: bool,
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

async fn read_line(r: &mut BufReader<Stream>) -> Result<String, String> {
    let mut s = String::new();
    let n = (&mut *r)
        .take(LINE_LIMIT)
        .read_line(&mut s)
        .await
        .map_err(|e| format!("read error: {e}"))?;
    if n == 0 {
        return Err("connection closed before the response was complete".into());
    }
    if !s.ends_with('\n') {
        return Err("response line too long".into());
    }
    Ok(s.trim_end().to_owned())
}

/// Appends up to `want` bytes (stopping early at EOF); sets `truncated` when `cap` is exceeded.
async fn read_body(
    r: &mut BufReader<Stream>,
    want: u64,
    buf: &mut Vec<u8>,
    cap: usize,
    truncated: &mut bool,
) -> Result<u64, String> {
    let room = (cap + 1).saturating_sub(buf.len()) as u64;
    let n = (&mut *r)
        .take(want.min(room))
        .read_to_end(buf)
        .await
        .map_err(|e| format!("read error: {e}"))? as u64;
    if buf.len() > cap {
        buf.truncate(cap);
        *truncated = true;
    }
    Ok(n)
}

async fn request(url: &Url, stream: Stream, cap: usize) -> Result<Response, String> {
    let mut r = BufReader::new(stream);
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: rust-lightweight-agent\r\nAccept: text/html,text/plain,application/json,*/*;q=0.5\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        url.path, url.host_header
    );
    r.write_all(req.as_bytes())
        .await
        .map_err(|e| format!("write error: {e}"))?;
    let status_line = read_line(&mut r).await?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| "Malformed HTTP status line".to_owned())?;
    let mut headers = Vec::new();
    loop {
        let line = read_line(&mut r).await?;
        if line.is_empty() {
            break;
        }
        if headers.len() >= MAX_HEADERS {
            return Err("too many response headers".into());
        }
        if let Some((n, v)) = line.split_once(':') {
            headers.push((n.trim().to_ascii_lowercase(), v.trim().to_owned()));
        }
    }
    let mut resp = Response {
        status,
        headers,
        body: Vec::new(),
        truncated: false,
    };
    if (300..400).contains(&status) || matches!(status, 204 | 304) || status < 200 {
        return Ok(resp);
    }
    let chunked = resp
        .header("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let length = resp.header("content-length").and_then(|v| v.parse().ok());
    let (mut body, mut truncated) = (Vec::new(), false);
    if chunked {
        loop {
            let line = read_line(&mut r).await?;
            let size = u64::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
                .map_err(|_| "Malformed chunk size".to_owned())?;
            if size == 0 {
                break;
            }
            let n = read_body(&mut r, size, &mut body, cap, &mut truncated).await?;
            if truncated {
                break;
            }
            if n < size {
                return Err("connection closed inside a chunk".into());
            }
            read_line(&mut r).await?;
        }
    } else {
        read_body(
            &mut r,
            length.unwrap_or(u64::MAX),
            &mut body,
            cap,
            &mut truncated,
        )
        .await?;
    }
    resp.body = body;
    resp.truncated = truncated;
    Ok(resp)
}

pub async fn execute(
    args: &Fields,
    spill_dir: &Path,
    cancel: &CancellationToken,
    allow_private: bool,
) -> Result<AgentToolResult, String> {
    let input = validate_input(args)?;
    let cap = input.max_bytes.unwrap_or(MAX_BYTES).min(MAX_BYTES);
    let work = fetch(&input.url, cap, allow_private);
    let (url, resp) = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err("Operation aborted".into()),
        r = tokio::time::timeout(TOTAL_TIMEOUT, work) => {
            r.map_err(|_| "web_fetch timed out after 30 s".to_owned())??
        }
    };
    let ctype = resp.header("content-type").unwrap_or("").to_owned();
    let body = render(&resp, &ctype);
    let mut head = format!(
        "URL: {url}\nStatus: {}\nContent-Type: {ctype}\n\n",
        resp.status
    );
    if resp.status >= 400 {
        let excerpt: String = body.chars().take(500).collect();
        head.push_str(&excerpt);
        return Err(head.trim_end().to_owned());
    }
    head.push_str(&body);
    if resp.truncated {
        head.push_str(&format!("\n\n[truncated at {cap} bytes]"));
    }
    let out = truncate_output(&head, Keep::Head, spill_dir);
    Ok(AgentToolResult {
        content: vec![Block::Text {
            text: out.text,
            metadata: Fields::new(),
        }],
        details: json!({"url": url, "status": resp.status, "truncated": resp.truncated || out.truncated}),
        terminate: None,
        metadata: Fields::new(),
    })
}

async fn fetch(raw: &str, cap: usize, allow_private: bool) -> Result<(String, Response), String> {
    let conn = Connector {
        proxy: ProxyConfig::from_env(),
        ca_file: None,
        timeout: Duration::from_secs(10),
    };
    let mut current = raw.trim().to_owned();
    for _ in 0..=MAX_REDIRECTS {
        let url = parse_url(&current)?;
        let addr = resolve_public(&url.target.host, url.target.port, allow_private).await?;
        let stream = conn
            .connect(&url.target, Some(addr))
            .await
            .map_err(|(_, e)| e)?;
        let resp = request(&url, stream, cap).await?;
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .header("location")
                .ok_or("Redirect without a Location header")?;
            current = resolve_location(&current, loc)?;
            continue;
        }
        return Ok((current, resp));
    }
    Err(format!("Too many redirects (more than {MAX_REDIRECTS})"))
}

fn render(resp: &Response, ctype: &str) -> String {
    let ct = ctype.to_ascii_lowercase();
    let mime = ct.split(';').next().unwrap_or("").trim();
    if let Some(enc) = resp.header("content-encoding")
        && !enc.eq_ignore_ascii_case("identity")
    {
        return format!(
            "[content-encoding {enc} is not supported, {} bytes]",
            resp.body.len()
        );
    }
    let textual = mime.is_empty()
        || mime.starts_with("text/")
        || mime.contains("json")
        || mime.contains("xml")
        || mime.contains("html")
        || mime.contains("javascript");
    if !textual {
        return format!("[binary content {mime}, {} bytes]", resp.body.len());
    }
    let text = String::from_utf8_lossy(&resp.body);
    let head = text
        .trim_start()
        .chars()
        .take(15)
        .collect::<String>()
        .to_ascii_lowercase();
    if mime.contains("html") || head.starts_with("<!doctype html") || head.starts_with("<html") {
        html_to_text(&text)
    } else {
        text.into_owned()
    }
}

pub fn html_to_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let (mut out, mut i) = (String::new(), 0);
    while i < html.len() {
        let Some(lt) = html[i..].find('<') else {
            out.push_str(&html[i..]);
            break;
        };
        out.push_str(&html[i..i + lt]);
        i += lt;
        if lower[i..].starts_with("<!--") {
            i = lower[i..].find("-->").map_or(html.len(), |e| i + e + 3);
            continue;
        }
        let Some(gt) = html[i..].find('>') else {
            out.push_str(&html[i..]);
            break;
        };
        let tag = &lower[i + 1..i + gt];
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        i += gt + 1;
        match (closing, name.as_str()) {
            (false, "script" | "style" | "noscript" | "head") => {
                i = lower[i..]
                    .find(&format!("</{name}"))
                    .and_then(|e| lower[i + e..].find('>').map(|g| i + e + g + 1))
                    .unwrap_or(html.len());
            }
            (false, "br")
            | (true, "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                out.push('\n')
            }
            _ => {}
        }
    }
    let decoded = decode_entities(&out);
    let mut lines: Vec<String> = Vec::new();
    for line in decoded.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() && lines.last().is_none_or(String::is_empty) {
            continue;
        }
        lines.push(line);
    }
    lines.join("\n").trim().to_owned()
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest[1..].find(';').filter(|&e| e <= 10).and_then(|e| {
            let name = &rest[1..1 + e];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => name.strip_prefix('#').and_then(|n| {
                    match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok(),
                        None => n.parse().ok(),
                    }
                    .and_then(char::from_u32)
                }),
            };
            ch.map(|c| (c, e + 2))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_classifier() {
        let no = [
            "0.1.2.3",
            "10.0.0.1",
            "100.64.0.1",
            "100.127.255.255",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.19.255.255",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fc00::1",
            "fdff::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
            "::7f00:1",
            "2002:a00:1::",
        ];
        for s in no {
            assert!(!is_public_ip(s.parse().unwrap()), "{s} must be refused");
        }
        let yes = [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.0.1",
            "172.32.0.1",
            "198.20.0.1",
            "2606:4700::1111",
            "::ffff:1.1.1.1",
            "64:ff9b::101:101",
            "2002:101:101::",
        ];
        for s in yes {
            assert!(is_public_ip(s.parse().unwrap()), "{s} must be allowed");
        }
    }

    #[test]
    fn urls() {
        assert!(parse_url("ftp://a.com/").is_err());
        assert!(parse_url("http://u:p@a.com/").is_err());
        assert!(parse_url("http://a.com/x y").is_err());
        assert!(parse_url("http://[::1]:8080/x").is_ok());
        assert_eq!(
            resolve_location("http://a.com/d/e/f?q=1", "../g?x=2").unwrap(),
            "http://a.com/d/g?x=2"
        );
        assert_eq!(
            resolve_location("http://a.com/d/e", "//b.com/z").unwrap(),
            "http://b.com/z"
        );
        assert!(resolve_location("http://a.com/", "ftp://b/").is_err());
    }

    #[test]
    fn html() {
        let h = "<html><head><title>t</title><style>x{}</style></head><body><script>var a='<p>';</script><h1>Hi &amp; bye</h1><p>one<br>two &#65;&#x42; &nbsp;<b>bold</b></p><!-- c --><p></p><p></p><p>end &bogus; &lt;</p></body></html>";
        assert_eq!(
            html_to_text(h),
            "Hi & bye\none\ntwo AB bold\n\nend &bogus; <"
        );
    }
}
