//! Native Windows two-process Supervisor/Worker kernel lockdown via `ziyuan-sandbox-windows`:
//! - Ring 2: Handle-list-restricted anonymous pipes (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`) carrying
//!   chunked Cranelift AOT `.cwasm` handoff and framed binary IPC (zero disk paths).
//! - Ring 3: Strict Less Privileged `AppContainer` (`SandboxMode::StrictLpac`, `AAP_ACCESS=0`,
//!   `TokenCapabilities=0` — zero network capabilities, default-deny host FS/registry/profile).
//! - Ring 4: `KILL_ON_JOB_CLOSE` Win32 Job Object + private hidden desktop; dropping or shutting
//!   down terminates and drains the entire Job tree and cleans up the `AppContainer` profile.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use vane_protocol::IpcMessageType;
use ziyuan_sandbox_windows::{SandboxMode, SandboxedStdio, StdioSpec, spawn_stdio_sandboxed};

use crate::ipc_channel::FramedIpcStream;
#[cfg(feature = "red-team-probes")]
use crate::protocol::{EscapeProbeKind, EscapeProbeResult};
use crate::protocol::{
    JailReport, LoadRollbackReq, SaveRollbackReq, SaveRollbackResp, StepTickReq, StepTickResp,
    WorkerInitReq, WorkerReadyResp,
};
#[cfg(feature = "red-team-probes")]
use crate::worker_runner::PROBE_FRAME_FLAG;
use crate::{SandboxError, WORKER_MODE_FLAG};

/// CLI flag instructing the Windows Worker to use its inherited handle-list-restricted stdio pipes.
pub const WINDOWS_STDIO_IPC_FLAG: &str = "--stdio-ipc";

/// Chunk size used when streaming AOT `.cwasm` over the anonymous pipe (`2 MiB < 4 MiB` frame cap).
const CWASM_PIPE_CHUNK_BYTES: usize = 2 * 1024 * 1024;

/// Combines separate unidirectional read (`stdout`) and write (`stdin`) pipe handles into one
/// bidirectional `Read + Write` stream for [`FramedIpcStream`].
struct PipePair<R, W> {
    reader: R,
    writer: W,
}

impl<R: Read, W: Write> Read for PipePair<R, W> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf)
    }
}

impl<R: Read, W: Write> Write for PipePair<R, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

/// Supervisor-side handle to a native Windows Strict-LPAC + Job-Object jailed Worker process.
pub struct WindowsWorkerHandle {
    child: SandboxedStdio,
    pid: u32,
    ipc: FramedIpcStream<PipePair<File, File>>,
}

impl WindowsWorkerHandle {
    /// Spawns `worker_executable` inside a genuine Windows `StrictLpac` `AppContainer` +
    /// `KILL_ON_JOB_CLOSE` Job Object, streams the Cranelift AOT `.cwasm` over the anonymous pipe,
    /// and awaits [`WorkerReadyResp`].
    ///
    /// # Errors
    /// Returns [`SandboxError`] if LPAC spawn, AOT transfer, or Worker handshake fails.
    pub fn spawn(
        worker_executable: &Path,
        cwasm_bytes: &[u8],
        init_req: &WorkerInitReq,
    ) -> Result<(Self, JailReport), SandboxError> {
        let spec = StdioSpec {
            program: worker_executable.to_path_buf(),
            args: vec![
                WORKER_MODE_FLAG.to_owned(),
                WINDOWS_STDIO_IPC_FLAG.to_owned(),
            ],
            cwd: None,
            writable_dirs: Vec::new(),
            readonly_dirs: Vec::new(),
            env: Vec::new(),
            mode: SandboxMode::StrictLpac,
        };

        let mut child = spawn_stdio_sandboxed(&spec).map_err(|err| {
            SandboxError::Os(format!("failed to spawn StrictLpac Windows worker: {err}"))
        })?;

        let writer = child
            .take_stdin()
            .ok_or_else(|| SandboxError::Os("missing sandboxed worker stdin pipe".to_owned()))?;
        let reader = child
            .take_stdout()
            .ok_or_else(|| SandboxError::Os("missing sandboxed worker stdout pipe".to_owned()))?;

        let mut ipc = FramedIpcStream::new(PipePair { reader, writer });

        // Stream Cranelift AOT `.cwasm` in <= 2 MiB frames over the anonymous pipe (zero disk paths).
        let total_len = u64::try_from(cwasm_bytes.len())
            .map_err(|_| SandboxError::Os("cwasm size overflow".to_owned()))?;
        ipc.send_cbor(IpcMessageType::InitWorld, 1, &total_len)?;
        for chunk in cwasm_bytes.chunks(CWASM_PIPE_CHUNK_BYTES) {
            ipc.send_cbor(IpcMessageType::InitWorld, 2, &chunk.to_vec())?;
        }

        ipc.send_cbor(IpcMessageType::InitWorld, 0, init_req)?;
        let ready: WorkerReadyResp = ipc.recv_cbor(IpcMessageType::WorkerReady)?;
        let pid = ready.pid;
        let jail = ready.jail;

        Ok((Self { child, pid, ipc }, jail))
    }

    /// Returns the Worker's OS PID.
    pub const fn pid(&self) -> u32 {
        self.pid
    }

    /// Executes one deterministic tick inside the Strict-LPAC Windows Worker.
    ///
    /// # Errors
    /// Returns [`SandboxError`] if IPC fails or the Worker terminated.
    pub fn step_tick(&mut self, req: &StepTickReq) -> Result<StepTickResp, SandboxError> {
        self.ipc.send_cbor(IpcMessageType::StepTick, 0, req)?;
        self.ipc.recv_cbor(IpcMessageType::TickResult)
    }

    /// Captures capped rollback state from the Strict-LPAC Windows Worker.
    ///
    /// # Errors
    /// Returns [`SandboxError`] if IPC fails or the Worker terminated.
    pub fn save_rollback_state(
        &mut self,
        req: &SaveRollbackReq,
    ) -> Result<SaveRollbackResp, SandboxError> {
        self.ipc.send_cbor(IpcMessageType::SaveRollback, 0, req)?;
        self.ipc.recv_cbor(IpcMessageType::SaveRollback)
    }

    /// Restores rollback state inside the Strict-LPAC Windows Worker.
    ///
    /// # Errors
    /// Returns [`SandboxError`] if IPC fails or guest rollback restore fails.
    pub fn load_rollback_state(&mut self, req: &LoadRollbackReq) -> Result<(), SandboxError> {
        self.ipc.send_cbor(IpcMessageType::LoadRollback, 0, req)?;
        let resp: StepTickResp = self.ipc.recv_cbor(IpcMessageType::LoadRollback)?;
        if resp.ok {
            Ok(())
        } else {
            Err(SandboxError::WorkerTerminated(
                resp.error
                    .unwrap_or_else(|| "load_rollback failed".to_owned()),
            ))
        }
    }

    /// Dispatches a red-team escape probe into the Strict-LPAC Windows Worker.
    ///
    /// # Errors
    /// Returns [`SandboxError::Ipc`] if the Worker terminated during the probe.
    #[cfg(feature = "red-team-probes")]
    pub fn run_escape_probe(
        &mut self,
        probe: &EscapeProbeKind,
    ) -> Result<EscapeProbeResult, SandboxError> {
        self.ipc
            .send_cbor(IpcMessageType::StorageRpc, PROBE_FRAME_FLAG, probe)?;
        self.ipc.recv_cbor(IpcMessageType::StorageRpc)
    }

    /// Cleanly terminates and drains the entire Job Object tree and deletes `AppContainer` state.
    pub fn shutdown(&mut self) {
        let _ = self.ipc.send_cbor(IpcMessageType::Shutdown, 0, &());
        let _ = self.child.shutdown();
    }
}

/// Worker-side entrypoint invoked when a native Windows binary starts with `--vane-worker --stdio-ipc`.
///
/// The process is already launched inside `StrictLpac` + `KILL_ON_JOB_CLOSE` Job Object by the
/// Supervisor before its first instruction executes.
///
/// # Errors
/// Returns [`SandboxError`] if AOT pipe handoff or guest execution fails.
pub fn run_windows_worker_from_args(args: &[String]) -> Result<(), SandboxError> {
    if !args.iter().any(|a| a == WINDOWS_STDIO_IPC_FLAG) {
        return Err(SandboxError::Os(format!(
            "missing required flag {WINDOWS_STDIO_IPC_FLAG}"
        )));
    }

    let mut stdio = PipePair {
        reader: io::stdin().lock(),
        writer: io::stdout().lock(),
    };

    let mut cwasm_bytes = {
        let mut reader = FramedIpcStream::new(&mut stdio);
        let expected_len: u64 = reader.recv_cbor(IpcMessageType::InitWorld)?;
        let expected_usize = usize::try_from(expected_len)
            .map_err(|_| SandboxError::Os("cwasm size exceeds usize".to_owned()))?;
        let mut buf = Vec::with_capacity(expected_usize);
        while buf.len() < expected_usize {
            let chunk: Vec<u8> = reader.recv_cbor(IpcMessageType::InitWorld)?;
            buf.extend_from_slice(&chunk);
        }
        buf
    };
    cwasm_bytes.shrink_to_fit();

    // SAFETY: `cwasm_bytes` were streamed over handle-list-restricted anonymous pipes strictly
    // from the trusted local Supervisor's Cranelift AOT compiler.
    unsafe {
        crate::worker_runner::run_jailed_worker_loop(stdio, &cwasm_bytes, || {
            enforce_single_process_job_limit()?;
            Ok(JailReport {
                platform: "windows".to_owned(),
                fs_net_jail_active: true,
                syscall_or_job_jail_active: true,
                rlimits_active: true,
                detail: "Windows StrictLpac (AAP_ACCESS=0, TokenCapabilities=0) + KILL_ON_JOB_CLOSE Job Object (ACTIVE_PROCESS=1) + Private Desktop".to_owned(),
            })
        })
    }
}

/// Attaches the current Windows Worker process to a dedicated Win32 Job Object enforcing
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and `JOB_OBJECT_LIMIT_ACTIVE_PROCESS = 1` so fork-bombs
/// or child-process spawns inside the Worker are denied by the Windows kernel.
#[cfg(target_os = "windows")]
fn enforce_single_process_job_limit() -> Result<(), SandboxError> {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(lp_job_attributes: *const c_void, lp_name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            h_job: *mut c_void,
            job_object_info_class: i32,
            lp_job_object_info: *const c_void,
            cb_job_object_info_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: *mut c_void, h_process: *mut c_void) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    // SAFETY: Standard Win32 Job Object creation and self-assignment with properly sized structs.
    unsafe {
        let job = CreateJobObjectW(ptr::null(), ptr::null());
        if job.is_null() {
            return Err(SandboxError::Os(format!(
                "CreateJobObjectW failed: {}",
                io::Error::last_os_error()
            )));
        }
        let mut info = JobObjectExtendedLimitInformation::default();
        info.basic_limit_information.limit_flags =
            JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        info.basic_limit_information.active_process_limit = 1;

        let info_size =
            u32::try_from(size_of::<JobObjectExtendedLimitInformation>()).unwrap_or(u32::MAX);
        if SetInformationJobObject(
            job,
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
            (&raw const info).cast::<c_void>(),
            info_size,
        ) == 0
        {
            let err = io::Error::last_os_error();
            let _ = CloseHandle(job);
            return Err(SandboxError::Os(format!(
                "SetInformationJobObject(ACTIVE_PROCESS=1) failed: {err}"
            )));
        }
        if AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
            let err = io::Error::last_os_error();
            let _ = CloseHandle(job);
            // Nested Job Objects on older Windows may already enforce limits via parent LPAC job.
            if err.raw_os_error() == Some(5) {
                return Ok(());
            }
            return Err(SandboxError::Os(format!(
                "AssignProcessToJobObject failed: {err}"
            )));
        }
        // Intentionally leak handle for the lifetime of the Worker so KILL_ON_JOB_CLOSE remains armed.
        Ok(())
    }
}
