//! Um programa aberto por este fecha junto com ele, mesmo se este cair.
#![allow(unsafe_code)] // Chama o Windows direto.

use std::os::windows::io::AsRawHandle;
use std::process::Child;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// Descartar fecha o programa.
pub struct Tie(isize);

impl Tie {
    pub fn new(child: &Child) -> Option<Self> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = u32::try_from(size_of_val(&limits)).ok()?;
        // SAFETY: `limits` vive até o fim da chamada, e `child` está aberto.
        unsafe {
            let job = CreateJobObjectW(None, None).ok()?;
            let tie = Self(job.0 as isize);
            let what = JobObjectExtendedLimitInformation;
            SetInformationJobObject(job, what, (&raw const limits).cast(), size).ok()?;
            AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())).ok()?;
            Some(tie)
        }
    }
}

impl Drop for Tie {
    fn drop(&mut self) {
        // SAFETY: só este valor conhece o número, e fecha uma vez.
        let _ = unsafe { CloseHandle(HANDLE(self.0 as *mut _)) };
    }
}
