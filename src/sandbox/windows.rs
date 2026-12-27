//! Win32 has no stable std::process hook for SECURITY_CAPABILITIES.
//! Whitelist handles, launch suspended and assign the job before executing code.
use std::ffi::OsStr;
use std::io;
use std::os::windows::{
    ffi::OsStrExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Isolation::*, *},
    System::{JobObjects::*, Threading::*},
};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn owned(h: HANDLE) -> io::Result<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: callers transfer the result of a successful Win32 handle creation.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}
pub struct Process {
    process: OwnedHandle,
    _job: OwnedHandle,
    _profile: Profile,
}
impl AsRawHandle for Process {
    fn as_raw_handle(&self) -> RawHandle {
        self.process.as_raw_handle()
    }
}
impl Process {
    /// A handle of the game's process, as one of this process's.
    pub fn adopt(&self, handle: u64) -> io::Result<u64> {
        use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType};
        // Not a pseudo-handle, which names the game's own process or thread.
        if handle == 0 || handle as isize >= -6 && (handle as isize) < 0 {
            return Err(io::Error::other("the game shared what is no picture's memory"));
        }
        let mut out = std::ptr::null_mut();
        // SAFETY: the process handle is owned; a wrong value only fails.
        let out = unsafe {
            if DuplicateHandle(self.process.as_raw_handle(), handle as HANDLE, GetCurrentProcess(), &mut out, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
                return Err(io::Error::last_os_error());
            }
            OwnedHandle::from_raw_handle(out)
        };
        // A GPU driver's memory is no file, pipe or console: the driver is
        // given no handle of those to open.
        // SAFETY: a live handle, only asked about.
        if unsafe { GetFileType(out.as_raw_handle()) } != FILE_TYPE_UNKNOWN {
            return Err(io::Error::other("the game shared what is no picture's memory"));
        }
        Ok(std::os::windows::io::IntoRawHandle::into_raw_handle(out) as u64)
    }
    pub fn kill(&mut self) -> io::Result<()> {
        // SAFETY: the job remains owned until the final wait.
        unsafe { check(TerminateJobObject(self._job.as_raw_handle(), 1)) }
    }
    fn status(&self, timeout: u32) -> io::Result<Option<i32>> {
        // SAFETY: valid handle, writable exit code.
        unsafe {
            match WaitForSingleObject(self.as_raw_handle(), timeout) {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    check(GetExitCodeProcess(self.as_raw_handle(), &mut code))?;
                    Ok(Some(code as i32))
                }
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
    pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
        self.status(0)
    }
    pub fn wait(&mut self) -> io::Result<i32> {
        self.status(INFINITE)?
            .ok_or_else(|| io::Error::other("worker did not exit"))
    }
}

struct Profile(Vec<u16>);
impl Drop for Profile {
    fn drop(&mut self) {
        unsafe {
            DeleteAppContainerProfile(self.0.as_ptr());
        }
    }
}
/// Remove the profiles of consoles that ended without removing theirs (a
/// crash, or the power): each launch registers one, named with its
/// console's process, and Windows keeps them until they are deleted.
pub fn sweep() {
    use windows_sys::Win32::System::Registry::*;
    const MAPPINGS: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppContainer\\Mappings";
    let mut stale = Vec::new();
    // SAFETY: buffers of the lengths given, and a key closed once.
    unsafe {
        let mut key = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(MAPPINGS).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return;
        }
        for i in 0.. {
            let (mut name, mut len) = ([0u16; 256], 256);
            if RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) != 0 {
                break;
            }
            let (mut moniker, mut bytes) = ([0u16; 256], 510);
            if RegGetValueW(key, name.as_ptr(), wide("Moniker").as_ptr(), RRF_RT_REG_SZ, null_mut(), moniker.as_mut_ptr().cast(), &mut bytes) != 0 {
                continue;
            }
            let moniker = String::from_utf16_lossy(&moniker);
            let moniker = moniker.trim_end_matches('\0').to_ascii_lowercase();
            let Some(pid) = moniker.strip_prefix("zeus.game.").and_then(|rest| rest.split('.').next()?.parse::<u32>().ok()) else {
                continue;
            };
            // One whose console is still running is that console's.
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            let mut code = 0;
            let running = !process.is_null() && GetExitCodeProcess(process, &mut code) != 0 && code == 259;
            if !process.is_null() {
                CloseHandle(process);
            }
            if !running && pid != std::process::id() {
                stale.push(moniker);
            }
        }
        RegCloseKey(key);
        for moniker in stale {
            DeleteAppContainerProfile(wide(moniker).as_ptr());
        }
    }
}
// LPAC has no registry access by default. The system loader and Vulkan
// ICD discovery need read access to Windows' registered components.
// lpacMedia permits the NVIDIA Vulkan driver to enumerate the device.
struct Capabilities(Vec<SID_AND_ATTRIBUTES>);
impl Drop for Capabilities {
    fn drop(&mut self) {
        for entry in &self.0 {
            unsafe {
                LocalFree(entry.Sid);
            }
        }
    }
}
impl Capabilities {
    fn new(names: &[&str]) -> io::Result<Self> {
        let mut out = Self(vec![]);
        for name in names {
            let (mut groups, mut ids, mut n, mut m) = (null_mut(), null_mut(), 0, 0);
            // SAFETY: both arrays and their SIDs belong to this call.
            unsafe {
                check(DeriveCapabilitySidsFromName(
                    wide(name).as_ptr(),
                    &mut groups,
                    &mut n,
                    &mut ids,
                    &mut m,
                ))?;
                for i in 0..n {
                    LocalFree(*groups.add(i as usize));
                }
                for i in 0..m {
                    out.0.push(SID_AND_ATTRIBUTES {
                        Sid: *ids.add(i as usize),
                        Attributes: 4,
                    });
                }
                LocalFree(groups.cast());
                LocalFree(ids.cast());
            }
        }
        Ok(out)
    }
}
struct Sid(PSID);
impl Drop for Sid {
    fn drop(&mut self) {
        unsafe {
            FreeSid(self.0);
        }
    }
}
struct Attributes(LPPROC_THREAD_ATTRIBUTE_LIST);
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.0) }
    }
}

pub fn spawn(exe: &Path, handles: &[usize]) -> io::Result<Process> {
    // SAFETY: all attribute values and backing allocations outlive CreateProcessW.
    // Only separately duplicated handles are marked inheritable.
    unsafe {
        let mut raw = null_mut();
        let name = wide(format!(
            "Zeus.Game.{}.{}",
            std::process::id(),
            super::nonce()?
        ));
        let hr = CreateAppContainerProfile(
            name.as_ptr(),
            name.as_ptr(),
            name.as_ptr(),
            null(),
            0,
            &mut raw,
        );
        if hr < 0 {
            return Err(io::Error::other(format!("AppContainer SID {hr:#x}")));
        }
        let sid = Sid(raw);
        let profile = Profile(name);
        let mut capabilities = Capabilities::new(&["registryRead", "lpacMedia"])?;
        let mut caps = SECURITY_CAPABILITIES {
            AppContainerSid: sid.0,
            Capabilities: capabilities.0.as_mut_ptr(),
            CapabilityCount: capabilities.0.len() as u32,
            ..Default::default()
        };
        let job = owned(CreateJobObjectW(null(), null()))?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_JOB_MEMORY
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.JobMemoryLimit = *super::MEMORY_LIMIT as usize;
        check(SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const std::ffi::c_void,
            size_of_val(&limits) as u32,
        ))?;
        // The game has no window, and nothing of the desktop's is its to
        // use: not the clipboard, the display's settings, another
        // program's windows or the session's end.
        let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        check(SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectBasicUIRestrictions,
            &ui as *const _ as *const std::ffi::c_void,
            size_of_val(&ui) as u32,
        ))?;
        let proc = GetCurrentProcess();
        let copies = handles
            .iter()
            .map(|&h| {
                let mut dup = null_mut();
                check(DuplicateHandle(
                    proc,
                    h as HANDLE,
                    proc,
                    &mut dup,
                    0,
                    1,
                    DUPLICATE_SAME_ACCESS,
                ))?;
                owned(dup)
            })
            .collect::<io::Result<Vec<_>>>()?;
        let mut list: Vec<_> = copies.iter().map(AsRawHandle::as_raw_handle).collect();
        let mut size = 0usize;
        InitializeProcThreadAttributeList(null_mut(), 4, 0, &mut size);
        let mut mem = vec![0usize; size.div_ceil(size_of::<usize>())];
        let ptr = mem.as_mut_ptr().cast();
        check(InitializeProcThreadAttributeList(ptr, 4, 0, &mut size))?;
        let attrs = Attributes(ptr);
        let set = |key: u32, value: *const std::ffi::c_void, n| {
            check(UpdateProcThreadAttribute(
                attrs.0,
                0,
                key as usize,
                value,
                n,
                null_mut(),
                null(),
            ))
        };
        let mut lpac = 1u32; // PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT
        let mut no_child = 1u32;
        set(
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            (&mut lpac as *mut u32).cast(),
            4,
        )?;
        set(
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
            (&mut no_child as *mut u32).cast(),
            4,
        )?;
        set(
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            (&mut caps as *mut SECURITY_CAPABILITIES).cast(),
            size_of_val(&caps),
        )?;
        set(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            list.as_mut_ptr().cast(),
            size_of_val(&list[..]),
        )?;
        let mut start = STARTUPINFOEXW::default();
        start.StartupInfo.cb = size_of_val(&start) as u32;
        start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        start.StartupInfo.hStdInput = list[0];
        start.StartupInfo.hStdOutput = list[1];
        start.StartupInfo.hStdError = list[2];
        start.lpAttributeList = attrs.0;
        let mut info = PROCESS_INFORMATION::default();
        let args = list[3..]
            .iter()
            .map(|h| format!(" {}", *h as usize))
            .collect::<String>();
        let mut cmd = wide(format!("Zeus --zeus-worker{args}"));
        let mut env: Vec<u16> = Vec::new();
        for key in [
            "APPDATA",
            "LOCALAPPDATA",
            "NUMBER_OF_PROCESSORS",
            "PROCESSOR_ARCHITECTURE",
            "PROGRAMDATA",
            "SystemDrive",
            "SystemRoot",
            "TEMP",
            "TMP",
            "USERPROFILE",
            "WINDIR",
        ] {
            if let Some(val) = std::env::var_os(key) {
                env.extend(wide(format!("{key}={}", val.to_string_lossy())));
            }
        }
        env.extend(wide("SDL_VIDEODRIVER=dummy"));
        env.extend(wide("SDL_AUDIODRIVER=dummy"));
        env.push(0);
        let root = std::env::var_os("SystemRoot")
            .ok_or_else(|| io::Error::other("SystemRoot is missing"))?;
        check(CreateProcessW(
            wide(exe).as_ptr(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_SUSPENDED
                | EXTENDED_STARTUPINFO_PRESENT
                | CREATE_UNICODE_ENVIRONMENT
                | DETACHED_PROCESS,
            env.as_ptr().cast(),
            wide(root).as_ptr(),
            &start.StartupInfo,
            &mut info,
        ))
        .map_err(|e| io::Error::other(format!("launch LPAC {}: {e}", exe.display())))?;
        let process = owned(info.hProcess)?;
        let thread = owned(info.hThread)?;
        if let Err(e) = check(AssignProcessToJobObject(
            job.as_raw_handle(),
            process.as_raw_handle(),
        )) {
            TerminateProcess(process.as_raw_handle(), 1);
            return Err(e);
        }
        if ResumeThread(thread.as_raw_handle()) == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(Process {
            _job: job,
            process,
            _profile: profile,
        })
    }
}

pub fn enter() -> io::Result<()> {
    // SAFETY: token information classes below each return a DWORD.
    unsafe {
        let mut raw = null_mut();
        check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw))?;
        let token = owned(raw)?;
        // LPAC opt-out is mandatory in the creator's attribute list. Some
        // Windows builds reject the TokenIsLessPrivilegedAppContainer query.
        {
            let class = TokenIsAppContainer;
            let (mut on, mut n) = (0u32, 0u32);
            check(GetTokenInformation(
                token.as_raw_handle(),
                class,
                (&mut on as *mut u32).cast(),
                4,
                &mut n,
            ))?;
            if on == 0 {
                return Err(io::Error::other(
                    "Zeus worker requires a low-privilege AppContainer",
                ));
            }
        }
        let mut in_job = 0;
        check(IsProcessInJob(GetCurrentProcess(), null_mut(), &mut in_job))?;
        if in_job == 0 {
            return Err(io::Error::other("Zeus worker requires a job"));
        }
    }
    Ok(())
}
