use std::process::ExitCode;

use rust_lightweight_agent::cli::{execute, parse_args};
use tokio_util::sync::CancellationToken;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "documents")]
    if args.first().map(String::as_str) == Some("__pdf-extract-child") {
        return rust_lightweight_agent::tools::pdf_child_main();
    }
    let cmd = match parse_args(&args) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };

    // Windows defaults the main thread stack to 1 MiB, which debug-mode nested async
    // turn/delegation frames can overflow; match Linux's 8 MiB stack size.
    let handle = std::thread::Builder::new()
        .name("rla-main".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    eprintln!("failed to start runtime: {err}");
                    return ExitCode::from(1);
                }
            };
            rt.block_on(async move {
                let cancel = CancellationToken::new();
                let signal_cancel = cancel.clone();
                tokio::spawn(async move {
                    #[cfg(unix)]
                    {
                        use tokio::signal::unix::{SignalKind, signal};
                        if let Ok(mut sigterm) = signal(SignalKind::terminate()) {
                            tokio::select! {
                                _ = tokio::signal::ctrl_c() => {}
                                _ = sigterm.recv() => {}
                            }
                        } else {
                            let _ = tokio::signal::ctrl_c().await;
                        }
                    }
                    #[cfg(not(unix))]
                    {
                        let _ = tokio::signal::ctrl_c().await;
                    }
                    signal_cancel.cancel();
                });

                execute(cmd, cancel).await
            })
        });
    match handle {
        Ok(h) => match h.join() {
            Ok(code) => code,
            Err(_) => {
                eprintln!("runtime thread panicked");
                ExitCode::from(1)
            }
        },
        Err(err) => {
            eprintln!("failed to spawn runtime thread: {err}");
            ExitCode::from(1)
        }
    }
}
