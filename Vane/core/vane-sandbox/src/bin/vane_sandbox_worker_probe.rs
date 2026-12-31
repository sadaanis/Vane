//! Minimal Worker executable binary used by `vane-sandbox` automated integration and red-team
//! escape tests (`CARGO_BIN_EXE_vane_sandbox_worker_probe`).

fn main() {
    let args: Vec<String> = std::env::args().collect();

    let is_decode = args
        .iter()
        .any(|arg| arg == vane_sandbox::DECODE_WORKER_MODE_FLAG);

    #[cfg(target_os = "linux")]
    let res = if is_decode {
        vane_sandbox::decode_worker::run_linux_decode_worker_from_args(&args)
    } else {
        vane_sandbox::linux::run_linux_worker_from_args(&args)
    };

    #[cfg(target_os = "windows")]
    let res = if is_decode {
        vane_sandbox::decode_worker::run_windows_decode_worker_from_args()
    } else {
        vane_sandbox::windows::run_windows_worker_from_args(&args)
    };

    if let Err(err) = res {
        eprintln!("vane_sandbox_worker_probe error: {err}");
        std::process::exit(1);
    }
}
