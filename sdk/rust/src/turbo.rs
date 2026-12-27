//! Turbo messages own their buffers until completion or cancellation.
use crate::sys::*;
use std::ptr::null_mut;
pub fn id() -> u32 {
    unsafe { turboRank() }
}
pub fn count() -> u32 {
    unsafe { turboCount() }
}
pub fn set_presenter(rank: u32) -> Result<(), i32> {
    result(unsafe { turboSetFrameRank(rank) })
}
fn result(code: i32) -> Result<(), i32> {
    if code == 0 { Ok(()) } else { Err(code) }
}
pub fn try_send(peer: u32, port: u32, data: &[u8]) -> Result<(), i32> {
    result(unsafe {
        zeus_turbo(
            1,
            peer,
            port,
            data.as_ptr().cast_mut().cast(),
            data.len() as u32,
            null_mut(),
        )
    })
}
pub fn try_recv(peer: u32, port: u32, data: &mut [u8]) -> Result<usize, i32> {
    let mut info = turboStatus::default();
    result(unsafe {
        zeus_turbo(
            2,
            peer,
            port,
            data.as_mut_ptr().cast(),
            data.len() as u32,
            (&raw mut info).cast(),
        )
    })?;
    Ok(info.size as usize)
}
pub fn probe(peer: u32, port: u32) -> Result<turboStatus, i32> {
    let mut info = turboStatus::default();
    result(unsafe { zeus_turbo(3, peer, port, null_mut(), 0, (&raw mut info).cast()) })?;
    Ok(info)
}
pub fn barrier() -> Result<(), i32> {
    result(unsafe { zeus_turbo(9, 0, 0, null_mut(), 0, null_mut()) })
}
#[must_use]
pub struct Request {
    handle: u32,
    bytes: Vec<u8>,
    rank: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Request {
    pub fn send(peer: u32, port: u32, bytes: Vec<u8>) -> Result<Self, i32> {
        Self::start(4, peer, port, bytes)
    }
    pub fn receive(peer: u32, port: u32, size: usize) -> Result<Self, i32> {
        Self::start(5, peer, port, vec![0; size])
    }
    fn start(op: u32, peer: u32, port: u32, mut bytes: Vec<u8>) -> Result<Self, i32> {
        let handle = unsafe {
            zeus_turbo(
                op,
                peer,
                port,
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                null_mut(),
            )
        };
        if handle <= 0 {
            return Err(handle);
        }
        Ok(Self {
            handle: handle as u32,
            bytes,
            rank: std::marker::PhantomData,
        })
    }
    pub fn try_take(&mut self) -> Result<Option<(turboStatus, Vec<u8>)>, i32> {
        if self.handle == 0 {
            return Err(TURBO_INVALID);
        }
        let mut info = turboStatus::default();
        let code = unsafe { zeus_turbo(6, self.handle, 0, null_mut(), 0, (&raw mut info).cast()) };
        if code == TURBO_AGAIN {
            return Ok(None);
        }
        self.handle = 0;
        result(code)?;
        Ok(Some((info, std::mem::take(&mut self.bytes))))
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        if self.handle == 0 {
            return;
        }
        // A matched peer may still be copying. Reap it before freeing the allocation.
        unsafe {
            if zeus_turbo(11, self.handle, 0, null_mut(), 0, null_mut()) == TURBO_AGAIN {
                zeus_turbo(7, self.handle, 0, null_mut(), 0, null_mut());
            }
        }
    }
}
