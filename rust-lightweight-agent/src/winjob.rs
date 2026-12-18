//! Windows Job Object FFI (D-69), declared by hand against kernel32.
//! A process that spawns children before `assign` runs leaves them outside the job (small race;
//! CREATE_SUSPENDED needs the thread handle, which std does not expose).
use std::ffi::c_void;
use std::os::windows::io::RawHandle;

#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct BasicLimit {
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
#[allow(dead_code)]
struct ExtendedLimit {
    basic: BasicLimit,
    io_counters: [u64; 6],
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(a: *mut c_void, n: *const u16) -> *mut c_void;
    fn SetInformationJobObject(j: *mut c_void, class: i32, info: *const c_void, len: u32) -> i32;
    fn AssignProcessToJobObject(j: *mut c_void, p: *mut c_void) -> i32;
    fn TerminateJobObject(j: *mut c_void, code: u32) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
}

pub struct Job(*mut c_void);

// SAFETY: a job handle is an opaque kernel handle, usable from any thread.
unsafe impl Send for Job {}
// SAFETY: as above; the handle is only closed in `Drop`.
unsafe impl Sync for Job {}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateJobObjectW and is closed exactly once here.
        unsafe { CloseHandle(self.0) };
    }
}

impl Job {
    /// New job holding `process`. With `kill_on_close`, dropping the job kills what is left in it.
    pub fn with_process(process: RawHandle, kill_on_close: bool) -> Option<Self> {
        // SAFETY: plain Win32 calls; `process` is a live child handle owned by the caller and
        // `info` outlives the call with the size passed.
        unsafe {
            let h = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
            if h.is_null() {
                return None;
            }
            let job = Self(h); // closes on every early return below
            if kill_on_close {
                let mut info = ExtendedLimit::default();
                info.basic.limit_flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                if SetInformationJobObject(
                    h,
                    9, // JobObjectExtendedLimitInformation
                    (&raw const info).cast(),
                    size_of::<ExtendedLimit>() as u32,
                ) == 0
                {
                    return None;
                }
            }
            if AssignProcessToJobObject(h, process.cast()) == 0 {
                return None;
            }
            Some(job)
        }
    }

    /// Kill every process in the job.
    pub fn terminate(&self) -> bool {
        // SAFETY: `self.0` is a live job handle.
        unsafe { TerminateJobObject(self.0, 1) != 0 }
    }
}
