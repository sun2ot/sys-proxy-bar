use anyhow::{ensure, Result};
use std::{
    mem::{size_of, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::Child,
    ptr::null,
};
use windows_sys::Win32::System::JobObjects::*;

pub struct Job(OwnedHandle);
impl Job {
    pub fn new() -> Result<Self> {
        unsafe {
            let handle = CreateJobObjectW(null(), null());
            ensure!(!handle.is_null(), "{}", std::io::Error::last_os_error());
            let owned = OwnedHandle::from_raw_handle(handle);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            ensure!(
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32
                ) != 0,
                "{}",
                std::io::Error::last_os_error()
            );
            Ok(Self(owned))
        }
    }
    pub fn attach(&self, child: &Child) -> Result<()> {
        ensure!(
            unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) } != 0,
            "{}",
            std::io::Error::last_os_error()
        );
        Ok(())
    }
}
