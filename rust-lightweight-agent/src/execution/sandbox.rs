//! Disposable local Docker worker. Transport is stdin/stdout only, no mounts or network.
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
fn docker() -> Command {
    #[cfg(windows)]
    let path = r"C:\Program Files\Docker\Docker\resources\bin\docker.exe";
    #[cfg(not(windows))]
    let path = "/usr/bin/docker";
    Command::new(path)
}
pub(crate) fn run(
    image: &str,
    script: &str,
    args: &[&str],
    data: &[u8],
    cap: usize,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, String> {
    let id = image.strip_prefix("sha256:").unwrap_or(image);
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) || cancel.is_cancelled() {
        return Err("Invalid worker image ID or cancelled".into());
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let name = format!(
        "rla-{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let mut child = docker()
        .args([
            "run",
            "--name",
            &name,
            "--rm",
            "--pull=never",
            "--network=none",
            "--read-only",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--pids-limit=96",
            "--cpus=1",
            "--memory=768m",
            "--user=65534:65534",
            "--tmpfs=/tmp:rw,noexec,nosuid,nodev,size=160m",
            "--workdir=/tmp",
            "--env=HOME=/tmp",
            "--log-driver=none",
            "-i",
            "--entrypoint=/usr/bin/timeout",
            &format!("sha256:{id}"),
            "-k",
            "1",
            "25",
            "/usr/bin/python3",
            "-I",
            "-c",
            script,
        ])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Docker unavailable: {e}"))?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let start = Instant::now();
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || input.write_all(data));
        let reader = scope.spawn(move || {
            let mut buf = vec![];
            output
                .take(cap as u64 + 1)
                .read_to_end(&mut buf)
                .map(|_| buf)
        });
        let ok = loop {
            if cancel.is_cancelled() || start.elapsed() > Duration::from_secs(35) {
                break false;
            }
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Err(_) => break false,
                _ => std::thread::sleep(Duration::from_millis(30)),
            }
        };
        if !ok {
            let _ = child.kill();
            let _ = child.wait();
            let _ = docker()
                .args(["rm", "-f", &name])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            return Err("Isolated worker failed, timed out or cancelled".into());
        }
        writer.join().unwrap().map_err(|_| "worker input failed")?;
        let buf = reader.join().unwrap().map_err(|_| "worker output failed")?;
        if buf.len() > cap {
            return Err("Worker output exceeds limit".into());
        }
        Ok(buf)
    })
}
