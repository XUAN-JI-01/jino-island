//! Launch a verified helper in its job atomically, inheriting only standard streams.
use std::{
    fs::File,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    time::Duration,
};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::{
            SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        System::{JobObjects::*, Pipes::CreatePipe, Threading::*},
    },
};

fn raw(value: &impl AsRawHandle) -> HANDLE {
    HANDLE(value.as_raw_handle())
}
unsafe fn owned(h: HANDLE) -> OwnedHandle {
    unsafe { OwnedHandle::from_raw_handle(h.0) }
}
pub(crate) fn alive(p: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(raw(p), 0) == WAIT_TIMEOUT }
}
pub(crate) fn wait_exit(p: &OwnedHandle, deadline: Duration) -> io::Result<Option<u32>> {
    let millis = deadline.as_millis().min(u128::from(u32::MAX - 1)) as u32;
    match unsafe { WaitForSingleObject(raw(p), millis) } {
        WAIT_OBJECT_0 => {
            let mut code = 0;
            unsafe { GetExitCodeProcess(raw(p), &mut code) }.map_err(io::Error::other)?;
            Ok(Some(code))
        }
        WAIT_TIMEOUT => Ok(None),
        _ => Err(io::Error::last_os_error()),
    }
}

struct Attributes {
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
    _memory: Vec<usize>,
}
impl Attributes {
    fn new(count: u32) -> windows::core::Result<Self> {
        let mut bytes = 0;
        unsafe {
            let _ = InitializeProcThreadAttributeList(Default::default(), count, 0, &mut bytes);
        }
        let mut storage = vec![0usize; bytes.div_ceil(std::mem::size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        unsafe {
            InitializeProcThreadAttributeList(list, count, 0, &mut bytes)?;
        }
        Ok(Self {
            list,
            _memory: storage,
        })
    }
    fn handles(&self, kind: u32, handles: &[HANDLE]) -> windows::core::Result<()> {
        unsafe {
            UpdateProcThreadAttribute(
                self.list,
                0,
                kind as usize,
                Some(handles.as_ptr().cast()),
                std::mem::size_of_val(handles),
                None,
                None,
            )
        }
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.list);
        }
    }
}

fn pipe() -> windows::core::Result<(OwnedHandle, OwnedHandle)> {
    let (mut r, mut w) = (HANDLE::default(), HANDLE::default());
    unsafe {
        CreatePipe(&mut r, &mut w, None, 0)?;
        Ok((owned(r), owned(w)))
    }
}

fn job(single_process: bool) -> windows::core::Result<OwnedHandle> {
    let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
            ActiveProcessLimit: if single_process { 1 } else { 0 },
            LimitFlags: if single_process {
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            } else {
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            },
            ..Default::default()
        },
        ..Default::default()
    };
    let group = unsafe { owned(CreateJobObjectW(None, PCWSTR::null())?) };
    unsafe {
        SetInformationJobObject(
            raw(&group),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )?;
    }
    Ok(group)
}

pub(crate) struct Process {
    pub(crate) job: OwnedHandle,
    pub(crate) process: OwnedHandle,
    pub(crate) input: File,
    pub(crate) output: File,
}
impl Process {
    pub(crate) fn start(exe: &Path) -> io::Result<Self> {
        let stderr = File::options().write(true).open("NUL")?;
        Self::launch(
            exe,
            "--stdio",
            exe.parent().unwrap_or(exe),
            None,
            raw(&stderr),
            false,
        )
        .map_err(io::Error::other)
    }
    pub(crate) fn capture(
        exe: &Path,
        arguments: &str,
        dir: &Path,
        environment: &[u16],
    ) -> io::Result<(Self, File)> {
        let (errors, writer) = pipe().map_err(io::Error::other)?;
        let child = Self::launch(exe, arguments, dir, Some(environment), raw(&writer), true)
            .map_err(io::Error::other)?;
        Ok((child, errors.into()))
    }
    fn launch(
        exe: &Path,
        arguments: &str,
        dir: &Path,
        environment: Option<&[u16]>,
        stderr: HANDLE,
        single_process: bool,
    ) -> windows::core::Result<Self> {
        let group = job(single_process)?;
        let (in_child, in_parent) = pipe()?;
        let (out_parent, out_child) = pipe()?;
        let stdio = [raw(&in_child), raw(&out_child), stderr];
        for h in stdio {
            unsafe {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
            }
        }
        let list = Attributes::new(2)?;
        list.handles(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &stdio)?;
        let jobs = [raw(&group)];
        list.handles(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
        let mut start = STARTUPINFOEXW::default();
        start.lpAttributeList = list.list;
        start.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        (
            start.StartupInfo.hStdInput,
            start.StartupInfo.hStdOutput,
            start.StartupInfo.hStdError,
        ) = (stdio[0], stdio[1], stdio[2]);
        let program = exe.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let parent = dir.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let mut args = Vec::with_capacity(program.len() + 12);
        args.push(34);
        args.extend_from_slice(&program[..program.len() - 1]);
        args.extend("\" ".encode_utf16());
        args.extend(arguments.encode_utf16());
        args.push(0);
        let mut output = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessW(
                PCWSTR(program.as_ptr()),
                PWSTR(args.as_mut_ptr()),
                None,
                None,
                true,
                (if single_process {
                    DETACHED_PROCESS
                } else {
                    CREATE_NO_WINDOW
                }) | EXTENDED_STARTUPINFO_PRESENT
                    | CREATE_UNICODE_ENVIRONMENT,
                environment.map(|value| value.as_ptr().cast()),
                PCWSTR(parent.as_ptr()),
                &start.StartupInfo,
                &mut output,
            )?;
            // The extended startup attributes borrow both arrays until launch completes.
            std::hint::black_box((&stdio, &jobs));
            drop(owned(output.hThread));
            Ok(Self {
                job: group,
                process: owned(output.hProcess),
                input: in_parent.into(),
                output: out_parent.into(),
            })
        }
    }
}
