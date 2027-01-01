//! Ring 4 disposable OS-jailed Asset Decode Worker (`--vane-decode-worker`).
//!
//! Parses untrusted `.glb`, `.ktx2`, `.ogg`/`.opus`, `.onnx` headers and performs bounded
//! `zstd` / `lz4_flex` decompression inside a short-lived jailed subprocess (`setsid` + `Landlock`
//! and `RLIMIT_AS=512 MiB` + `RLIMIT_NPROC=0` + `seccompiler` BPF `KILL_PROCESS` on Linux;
//! `StrictLpac` on Windows) so decompression bombs or malformed headers never touch the host heap.

use std::io::Read;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::process::Command;

use serde::{Deserialize, Serialize};
use vane_protocol::IpcMessageType;

use crate::SandboxError;
use crate::ipc_channel::FramedIpcStream;

/// CLI flag passed when a Supervisor spawns a disposable Ring 4 Asset Decode Worker.
pub const DECODE_WORKER_MODE_FLAG: &str = "--vane-decode-worker";

/// CLI flag carrying the inherited IPC file descriptor on Linux.
#[cfg(target_os = "linux")]
const DECODE_IPC_FD_FLAG: &str = "--decode-ipc-fd";

/// Default maximum decoded output size (`64 MiB`) inside a disposable Decode Worker.
pub const DEFAULT_DECODE_MAX_OUTPUT_BYTES: usize = 64 * 1024 * 1024;

/// Default maximum expansion ratio (`100x`) enforced inside a disposable Decode Worker.
pub const DEFAULT_DECODE_MAX_RATIO: usize = 100;

/// Strict maximum `.ktx2` texture dimension (`16,384 px`).
const MAX_KTX2_DIM: u32 = 16_384;

/// Asset format or codec handled inside the jailed Decode Worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssetDecodeKind {
    /// Bounded Zstd decompression stream.
    ZstdBlob,
    /// Bounded `lz4_flex` size-prepended decompression blob.
    Lz4Blob,
    /// `.glb` (glTF 2.0 binary) container header validation.
    GlbHeader,
    /// `.ktx2` texture container header & dimension ceiling validation.
    Ktx2Header,
    /// `.ogg` / `.opus` `OggS` container header validation.
    OggOpusHeader,
    /// `.onnx` neural policy header & size bound validation.
    OnnxHeader,
}

/// Request sent over anonymous IPC to a disposable [`JailedDecodeWorker`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodeAssetReq {
    /// Target format or codec parser.
    pub kind: AssetDecodeKind,
    /// Raw untrusted bytes (never parsed directly in the host process).
    pub payload: Vec<u8>,
    /// Hard output byte ceiling.
    pub max_output_bytes: usize,
    /// Hard expansion ratio ceiling (`output / input`).
    pub max_expansion_ratio: usize,
}

/// Response returned from the disposable Decode Worker before it exits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodeAssetResp {
    /// `true` if validation/decompression passed all bounds checks.
    pub ok: bool,
    /// Decoded bytes (or empty if header-only validation).
    pub decoded_bytes: Vec<u8>,
    /// Rejection reason when `ok == false`.
    pub error: Option<String>,
}

/// Runs a single untrusted decode/validation job inside a fresh, disposable OS-jailed subprocess.
pub struct JailedDecodeWorker;

impl JailedDecodeWorker {
    /// Spawns a disposable OS-jailed Decode Worker executing `req`, waits for its result, and
    /// immediately reaps the child process.
    ///
    /// # Errors
    /// Returns [`SandboxError`] if the worker refuses the asset (e.g. decompression bomb or bad
    /// header), crashes, or is killed by kernel isolation.
    pub fn decode_isolated(
        worker_executable: &Path,
        req: &DecodeAssetReq,
    ) -> Result<Vec<u8>, SandboxError> {
        #[cfg(target_os = "linux")]
        {
            Self::decode_linux(worker_executable, req)
        }
        #[cfg(target_os = "windows")]
        {
            Self::decode_windows(worker_executable, req)
        }
    }

    #[cfg(target_os = "linux")]
    fn decode_linux(
        worker_executable: &Path,
        req: &DecodeAssetReq,
    ) -> Result<Vec<u8>, SandboxError> {
        use std::os::fd::AsRawFd;
        use std::os::unix::net::UnixStream;
        use std::os::unix::process::CommandExt;

        let (parent_sock, child_sock) = UnixStream::pair()
            .map_err(|e| SandboxError::Os(format!("decode socketpair failed: {e}")))?;
        let child_fd = child_sock.as_raw_fd();

        let mut cmd = Command::new(worker_executable);
        cmd.arg(DECODE_WORKER_MODE_FLAG)
            .arg(DECODE_IPC_FD_FLAG)
            .arg(child_fd.to_string())
            .env_clear();

        // SAFETY: Only async-signal-safe syscalls inside `pre_exec`.
        unsafe {
            cmd.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let flags = libc::fcntl(child_fd, libc::F_GETFD);
                if flags < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::fcntl(child_fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                for fd in 3..1024 {
                    if fd != child_fd {
                        let _ = libc::close(fd);
                    }
                }
                Ok(())
            });
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| SandboxError::Os(format!("spawn decode worker failed: {e}")))?;
        drop(child_sock);

        let mut ipc = FramedIpcStream::new(parent_sock);
        let send_res = ipc.send_cbor(IpcMessageType::StorageRpc, 0xD0DE, req);
        let resp_res: Result<DecodeAssetResp, SandboxError> =
            send_res.and_then(|()| ipc.recv_cbor(IpcMessageType::StorageRpc));

        drop(ipc);
        let status = child
            .try_wait()
            .ok()
            .flatten()
            .or_else(|| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                child.try_wait().ok().flatten()
            })
            .or_else(|| {
                let _ = child.kill();
                child.wait().ok()
            });

        let resp = resp_res.map_err(|err| {
            SandboxError::WorkerTerminated(format!("decode worker exited ({status:?}): {err}"))
        })?;
        if resp.ok {
            Ok(resp.decoded_bytes)
        } else {
            Err(SandboxError::DecodeRejected(
                resp.error.unwrap_or_else(|| "decode rejected".to_owned()),
            ))
        }
    }

    #[cfg(target_os = "windows")]
    fn decode_windows(
        worker_executable: &Path,
        req: &DecodeAssetReq,
    ) -> Result<Vec<u8>, SandboxError> {
        use std::io::{self, Write};
        use ziyuan_sandbox_windows::{SandboxMode, StdioSpec, spawn_stdio_sandboxed};

        let spec = StdioSpec {
            program: worker_executable.to_path_buf(),
            args: vec![DECODE_WORKER_MODE_FLAG.to_owned()],
            cwd: None,
            writable_dirs: Vec::new(),
            readonly_dirs: Vec::new(),
            env: Vec::new(),
            mode: SandboxMode::StrictLpac,
        };
        let mut child = spawn_stdio_sandboxed(&spec)
            .map_err(|e| SandboxError::Os(format!("spawn windows decode worker failed: {e}")))?;

        let writer = child
            .take_stdin()
            .ok_or_else(|| SandboxError::Os("missing decode worker stdin".to_owned()))?;
        let reader = child
            .take_stdout()
            .ok_or_else(|| SandboxError::Os("missing decode worker stdout".to_owned()))?;

        struct PipePair<R, W> {
            r: R,
            w: W,
        }
        impl<R: Read, W: Write> Read for PipePair<R, W> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.r.read(buf)
            }
        }
        impl<R: Read, W: Write> Write for PipePair<R, W> {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.w.write(buf)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.w.flush()
            }
        }

        let mut ipc = FramedIpcStream::new(PipePair {
            r: reader,
            w: writer,
        });
        let send_res = ipc.send_cbor(IpcMessageType::StorageRpc, 0xD0DE, req);
        let resp_res: Result<DecodeAssetResp, SandboxError> =
            send_res.and_then(|()| ipc.recv_cbor(IpcMessageType::StorageRpc));
        let _ = child.shutdown();

        let resp = resp_res?;
        if resp.ok {
            Ok(resp.decoded_bytes)
        } else {
            Err(SandboxError::DecodeRejected(
                resp.error.unwrap_or_else(|| "decode rejected".to_owned()),
            ))
        }
    }
}

/// Worker-side entrypoint for `--vane-decode-worker` on Linux.
///
/// Seals itself inside Landlock + `RLIMIT_AS=512 MiB` + `RLIMIT_NPROC=0` + `RLIMIT_NOFILE=8` +
/// `seccompiler` BPF `KILL_PROCESS` before touching a single byte of untrusted asset data.
///
/// # Errors
/// Returns [`SandboxError`] if flag parsing, lockdown, or IPC fails.
#[cfg(target_os = "linux")]
pub fn run_linux_decode_worker_from_args(args: &[String]) -> Result<(), SandboxError> {
    use std::fs::File;
    use std::os::fd::FromRawFd;

    let fd = args
        .windows(2)
        .find(|w| w[0] == DECODE_IPC_FD_FLAG)
        .and_then(|w| w.get(1))
        .ok_or_else(|| SandboxError::Os(format!("missing {DECODE_IPC_FD_FLAG}")))?
        .parse::<std::os::fd::RawFd>()
        .map_err(|e| SandboxError::Os(format!("invalid decode ipc fd: {e}")))?;

    // SAFETY: Inherited strictly from trusted Supervisor socketpair.
    let stream = unsafe { File::from_raw_fd(fd) };
    apply_decode_worker_linux_jail()?;
    run_decode_worker_loop(stream)
}

/// Worker-side entrypoint for `--vane-decode-worker` on Windows (`StrictLpac`).
///
/// # Errors
/// Returns [`SandboxError`] on IPC failure.
#[cfg(target_os = "windows")]
pub fn run_windows_decode_worker_from_args() -> Result<(), SandboxError> {
    use std::io::{self, Write};
    struct StdioPair<'a> {
        r: io::StdinLock<'a>,
        w: io::StdoutLock<'a>,
    }
    impl Read for StdioPair<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.r.read(buf)
        }
    }
    impl Write for StdioPair<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.w.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.w.flush()
        }
    }
    run_decode_worker_loop(StdioPair {
        r: io::stdin().lock(),
        w: io::stdout().lock(),
    })
}

#[cfg(target_os = "linux")]
fn apply_decode_worker_linux_jail() -> Result<(), SandboxError> {
    use std::collections::BTreeMap;

    use landlock::{
        ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, RestrictSelfAttr, Ruleset,
        RulesetAttr, Scope,
    };
    use seccompiler::{BpfProgram, SeccompAction, SeccompFilter, TargetArch};

    const DECODE_RLIMIT_AS_BYTES: libc::rlim_t = 512 * 1024 * 1024;
    let abi = ABI::V10;
    let _ = Ruleset::default()
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(AccessFs::from_all(abi))
        .map_err(|e| SandboxError::Os(format!("decode landlock fs: {e}")))?
        .handle_access(AccessNet::from_all(abi))
        .map_err(|e| SandboxError::Os(format!("decode landlock net: {e}")))?
        .scope(Scope::from_all(abi))
        .map_err(|e| SandboxError::Os(format!("decode landlock scope: {e}")))?
        .create()
        .map_err(|e| SandboxError::Os(format!("decode landlock create: {e}")))?
        .all_threads(true)
        .map_err(|e| SandboxError::Os(format!("decode landlock all_threads: {e}")))?
        .restrict_self()
        .map_err(|e| SandboxError::Os(format!("decode landlock restrict: {e}")))?;

    for (res, limit) in [
        (libc::RLIMIT_CORE, 0),
        (libc::RLIMIT_NPROC, 0),
        (libc::RLIMIT_NOFILE, 8),
        (libc::RLIMIT_AS, DECODE_RLIMIT_AS_BYTES),
    ] {
        let rlim = libc::rlimit {
            rlim_cur: limit,
            rlim_max: limit,
        };
        // SAFETY: Standard POSIX `setrlimit` call.
        if unsafe { libc::setrlimit(res, &raw const rlim) } != 0 {
            return Err(SandboxError::Os(format!(
                "decode setrlimit({res}) failed: {}",
                std::io::Error::last_os_error()
            )));
        }
    }

    #[cfg(target_arch = "x86_64")]
    let arch = TargetArch::x86_64;
    #[cfg(target_arch = "aarch64")]
    let arch = TargetArch::aarch64;

    let mut rules: BTreeMap<i64, Vec<seccompiler::SeccompRule>> = BTreeMap::new();
    for &sc in &[
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_close,
        libc::SYS_mmap,
        libc::SYS_mremap,
        libc::SYS_munmap,
        libc::SYS_mprotect,
        libc::SYS_brk,
        libc::SYS_futex,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_getrandom,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_madvise,
    ] {
        rules.insert(sc, Vec::new());
    }
    let filter = SeccompFilter::new(
        rules,
        SeccompAction::KillProcess,
        SeccompAction::Allow,
        arch,
    )
    .map_err(|e| SandboxError::Os(format!("decode seccomp build: {e}")))?;
    let bpf: BpfProgram = filter
        .try_into()
        .map_err(|e| SandboxError::Os(format!("decode seccomp compile: {e}")))?;
    seccompiler::apply_filter_all_threads(&bpf)
        .map_err(|e| SandboxError::Os(format!("decode seccomp apply: {e}")))?;
    Ok(())
}

fn run_decode_worker_loop<S: Read + std::io::Write>(stream: S) -> Result<(), SandboxError> {
    let mut ipc = FramedIpcStream::new(stream);
    let req: DecodeAssetReq = ipc.recv_cbor(IpcMessageType::StorageRpc)?;
    let resp = match execute_decode(&req) {
        Ok(decoded_bytes) => DecodeAssetResp {
            ok: true,
            decoded_bytes,
            error: None,
        },
        Err(msg) => DecodeAssetResp {
            ok: false,
            decoded_bytes: Vec::new(),
            error: Some(msg),
        },
    };
    ipc.send_cbor(IpcMessageType::StorageRpc, 0xD0DE, &resp)?;
    Ok(())
}

/// Validates headers and performs bounded decompression strictly in-memory.
#[allow(clippy::too_many_lines)]
fn execute_decode(req: &DecodeAssetReq) -> Result<Vec<u8>, String> {
    let max_bytes = req
        .max_output_bytes
        .clamp(1, DEFAULT_DECODE_MAX_OUTPUT_BYTES);
    let max_ratio = req.max_expansion_ratio.clamp(1, DEFAULT_DECODE_MAX_RATIO);
    let ratio_cap = req.payload.len().saturating_mul(max_ratio).max(64 * 1024);
    let effective_cap = max_bytes.min(ratio_cap);

    match req.kind {
        AssetDecodeKind::ZstdBlob => {
            let mut dec = zstd::stream::Decoder::new(req.payload.as_slice())
                .map_err(|e| format!("zstd init failed: {e}"))?;
            let mut out = Vec::new();
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                let n = dec
                    .read(&mut chunk)
                    .map_err(|e| format!("zstd read failed: {e}"))?;
                if n == 0 {
                    break;
                }
                if out.len().saturating_add(n) > effective_cap {
                    return Err(format!(
                        "DecompressionBomb: zstd output exceeded {effective_cap} B ceiling (compressed={} B)",
                        req.payload.len()
                    ));
                }
                out.extend_from_slice(&chunk[..n]);
            }
            Ok(out)
        }
        AssetDecodeKind::Lz4Blob => {
            if req.payload.len() < 4 {
                return Err("truncated lz4 size header".to_owned());
            }
            let declared = u32::from_le_bytes([
                req.payload[0],
                req.payload[1],
                req.payload[2],
                req.payload[3],
            ]) as usize;
            if declared > effective_cap {
                return Err(format!(
                    "DecompressionBomb: declared lz4 size {declared} B exceeds {effective_cap} B ceiling"
                ));
            }
            lz4_flex::decompress_size_prepended(&req.payload)
                .map_err(|e| format!("lz4 decompress failed: {e}"))
        }
        AssetDecodeKind::GlbHeader => {
            if req.payload.len() < 20 {
                return Err("truncated glb header".to_owned());
            }
            if &req.payload[..4] != b"glTF" {
                return Err("invalid glb magic".to_owned());
            }
            let version = u32::from_le_bytes([
                req.payload[4],
                req.payload[5],
                req.payload[6],
                req.payload[7],
            ]);
            if version != 2 {
                return Err(format!("unsupported glb version: {version}"));
            }
            let total_len = u32::from_le_bytes([
                req.payload[8],
                req.payload[9],
                req.payload[10],
                req.payload[11],
            ]) as usize;
            if total_len > max_bytes || total_len != req.payload.len() {
                return Err(format!(
                    "glb length mismatch or overflow: header={total_len}, actual={}",
                    req.payload.len()
                ));
            }
            Ok(Vec::new())
        }
        AssetDecodeKind::Ktx2Header => {
            const KTX2_MAGIC: [u8; 12] = [
                0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
            ];
            if req.payload.len() < 80 {
                return Err("truncated ktx2 header".to_owned());
            }
            if req.payload[..12] != KTX2_MAGIC {
                return Err("invalid ktx2 magic".to_owned());
            }
            let width = u32::from_le_bytes([
                req.payload[20],
                req.payload[21],
                req.payload[22],
                req.payload[23],
            ]);
            let height = u32::from_le_bytes([
                req.payload[24],
                req.payload[25],
                req.payload[26],
                req.payload[27],
            ]);
            if width == 0 || height == 0 || width > MAX_KTX2_DIM || height > MAX_KTX2_DIM {
                return Err(format!(
                    "ktx2 dimensions out of safe bounds: {width}x{height} (max {MAX_KTX2_DIM})"
                ));
            }
            Ok(Vec::new())
        }
        AssetDecodeKind::OggOpusHeader => {
            if req.payload.len() < 28 || &req.payload[..4] != b"OggS" {
                return Err("invalid OggS header".to_owned());
            }
            Ok(Vec::new())
        }
        AssetDecodeKind::OnnxHeader => {
            if req.payload.is_empty() || req.payload.len() > max_bytes {
                return Err("onnx payload empty or exceeds size ceiling".to_owned());
            }
            // Validate minimal protobuf wire tag byte (first byte must have valid wire type 0..=5).
            let wire_type = req.payload[0] & 0x07;
            if wire_type > 5 {
                return Err(format!("invalid onnx protobuf wire type: {wire_type}"));
            }
            Ok(Vec::new())
        }
    }
}
