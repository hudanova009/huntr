//! Child-process lifecycle for the shipped exe: hide console windows so launched
//! helpers (node, git, powershell, bash) never flash a terminal, and reap the
//! browser-agent and the browsers it starts when HUNTR exits — even a forced
//! kill — via a Windows Job Object with kill-on-close (spec §6). The kill-on-exit
//! applies to the dev build too; the window hiding only to the packaged build.

use tokio::process::Command as TokioCommand;

/// The Windows creation flag that hides a child's console window, or 0 when this
/// build/platform must not hide it, so the dev console build is unchanged.
pub const fn window_flags() -> u32 {
    #[cfg(all(feature = "packaged", windows))]
    {
        0x0800_0000 // CREATE_NO_WINDOW
    }
    #[cfg(not(all(feature = "packaged", windows)))]
    {
        0
    }
}

/// A `Command` (std or tokio) whose Windows creation flags can be set, so one
/// `hidden` helper covers every spawn site regardless of which `Command` it uses.
pub trait CreationFlags {
    fn set_flags(&mut self, flags: u32);
}

#[cfg(windows)]
impl CreationFlags for std::process::Command {
    fn set_flags(&mut self, flags: u32) {
        use std::os::windows::process::CommandExt;
        self.creation_flags(flags);
    }
}
#[cfg(windows)]
impl CreationFlags for TokioCommand {
    fn set_flags(&mut self, flags: u32) {
        self.creation_flags(flags);
    }
}
#[cfg(not(windows))]
impl CreationFlags for std::process::Command {
    fn set_flags(&mut self, _flags: u32) {}
}
#[cfg(not(windows))]
impl CreationFlags for TokioCommand {
    fn set_flags(&mut self, _flags: u32) {}
}

/// Hide the child's console window in the packaged Windows build; no-op otherwise.
/// Call before every `.spawn()`/`.output()` that launches an external program.
pub fn hidden<C: CreationFlags>(cmd: &mut C) {
    let flags = window_flags();
    if flags != 0 {
        cmd.set_flags(flags);
    }
}

/// Start the kill-on-close process group so children die with HUNTR, including a
/// forced kill (spec §6). Idempotent; the Job handle is held for the process's
/// lifetime and closed by the OS at exit, which triggers the kill. No-op off
/// Windows.
pub fn kill_group() {
    #[cfg(windows)]
    job::ensure();
}

#[cfg(windows)]
mod job {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject,
        JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // HANDLE is a raw pointer; store it as usize so the OnceLock is Send + Sync.
    static JOB: OnceLock<usize> = OnceLock::new();

    pub fn ensure() {
        JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return 0;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            // Put HUNTR itself in the job; children inherit it, so when HUNTR's
            // handle to the job closes at exit, Windows terminates the group.
            AssignProcessToJobObject(job, GetCurrentProcess());
            job as usize
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "packaged"))]
    #[test]
    fn hidden_is_noop_in_default_build() {
        assert_eq!(window_flags(), 0, "the dev build must not set creation flags");
    }

    #[cfg(all(feature = "packaged", windows))]
    #[test]
    fn packaged_windows_hides_console() {
        assert_eq!(window_flags(), 0x0800_0000, "packaged Windows must set CREATE_NO_WINDOW");
    }
}
