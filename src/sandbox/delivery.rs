//! Only the console sends handles. A grant never names anything to open in
//! the console. The worker cannot obtain a handle to the console process.
use std::io;
use zeus_gpu::share::{Owned, SLOTS};
use zeus_runtime::ipc::Grant;

#[cfg(windows)]
pub fn send(process: &super::Process, handles: &[Owned; SLOTS], grant: &mut Grant) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{Foundation::*, System::Threading::GetCurrentProcess};
    for (src, dest) in handles.iter().zip(&mut grant.handles) {
        let mut child = std::ptr::null_mut();
        // SAFETY: src is our own image allocation. The target is the live
        // job member. On a partial failure the session is terminated.
        if unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                src.as_raw_handle(),
                process.as_raw_handle(),
                &mut child,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        *dest = child as u64;
    }
    Ok(())
}

/// # Safety
/// The grant must come from the launching console. Its handles must
/// already belong to this process and have no other owner.
#[cfg(windows)]
pub unsafe fn receive(grant: &Grant) -> io::Result<[Owned; SLOTS]> {
    use std::os::windows::io::FromRawHandle;
    // SAFETY: only the trusted parent writes this pipe, using fresh,
    // non-inheritable handles duplicated into this process.
    Ok(grant.handles.map(|h| unsafe { Owned::from_raw_handle(h as _) }))
}

#[cfg(target_os = "linux")]
mod unix {
    use super::*;
    use libc::*;
    use std::net::Shutdown;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::net::UnixDatagram;

    pub fn pair() -> io::Result<(UnixDatagram, UnixDatagram)> {
        let (parent, child) = UnixDatagram::pair()?;
        parent.shutdown(Shutdown::Read)?;
        child.shutdown(Shutdown::Write)?;
        parent.set_nonblocking(true)?;
        Ok((parent, child))
    }

    const BYTES: u32 = size_of::<[i32; SLOTS]>() as u32;
    const SPACE: usize = unsafe { CMSG_SPACE(BYTES) } as usize;
    #[repr(align(8))]
    struct Control([u8; SPACE]);

    fn message(buf: &mut Control, data: &mut iovec) -> msghdr {
        // SAFETY: all unused fields are empty. Both buffers live through the syscall.
        let mut msg: msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = data;
        msg.msg_iovlen = 1;
        msg.msg_control = buf.0.as_mut_ptr().cast();
        msg.msg_controllen = SPACE;
        msg
    }

    pub fn send(socket: &UnixDatagram, handles: &[Owned; SLOTS], grant: &mut Grant) -> io::Result<()> {
        let mut tag = grant.generation.to_le_bytes();
        let mut control = Control([0; SPACE]);
        let mut data = iovec {
            iov_base: tag.as_mut_ptr().cast(),
            iov_len: tag.len(),
        };
        let msg = message(&mut control, &mut data);
        // SAFETY: CMSG_SPACE and alignment cover one complete array.
        unsafe {
            let hdr = CMSG_FIRSTHDR(&msg);
            (*hdr).cmsg_level = SOL_SOCKET;
            (*hdr).cmsg_type = SCM_RIGHTS;
            (*hdr).cmsg_len = CMSG_LEN(BYTES) as usize;
            CMSG_DATA(hdr)
                .cast::<[i32; SLOTS]>()
                .write(handles.each_ref().map(AsRawFd::as_raw_fd));
            if sendmsg(socket.as_raw_fd(), &msg, MSG_NOSIGNAL) != tag.len() as isize {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    pub fn receive(socket: &std::fs::File, grant: &Grant) -> io::Result<[Owned; SLOTS]> {
        let mut tag = [0u8; 8];
        let mut control = Control([0; SPACE]);
        let mut data = iovec {
            iov_base: tag.as_mut_ptr().cast(),
            iov_len: tag.len(),
        };
        let mut msg = message(&mut control, &mut data);
        // SAFETY: kernel-produced control data from a private, parent-only
        // sender. Adopt every installed fd even if the message was truncated.
        unsafe {
            let n = recvmsg(socket.as_raw_fd(), &mut msg, MSG_CMSG_CLOEXEC | MSG_DONTWAIT);
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            let hdr = CMSG_FIRSTHDR(&msg);
            if hdr.is_null() || (*hdr).cmsg_level != SOL_SOCKET || (*hdr).cmsg_type != SCM_RIGHTS {
                return Err(io::Error::other("missing picture descriptors"));
            }
            let count = (*hdr).cmsg_len.saturating_sub(CMSG_LEN(0) as usize) / size_of::<i32>();
            let fds = (0..count.min(SLOTS))
                .map(|i| Owned::from_raw_fd(CMSG_DATA(hdr).cast::<i32>().add(i).read()))
                .collect::<Vec<_>>();
            if n != 8
                || u64::from_le_bytes(tag) != grant.generation
                || msg.msg_flags & (MSG_CTRUNC | MSG_TRUNC) != 0
            {
                return Err(io::Error::other("invalid picture delivery"));
            }
            fds.try_into()
                .map_err(|_| io::Error::other("incomplete picture delivery"))
        }
    }
}
#[cfg(target_os = "linux")]
pub use unix::*;
