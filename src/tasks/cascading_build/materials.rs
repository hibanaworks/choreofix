//! The builder's file-data role receives material publications, even after wash exits.
//! Each open can read one publication from the corresponding FIFO, in chunks.
use super::four_builders::ResultBytes;
use crate::shell::{
    ShellError, ShellResult,
    global::{FileExit, file_metadata},
};
use core::{
    future::{Future, poll_fn},
    task::Poll,
};
use hibana::{
    Endpoint,
    g::{self, Message},
    runtime::program::Projectable,
};
use hibana_wasip1_runtime::{
    choreofs::{ChoreoFsObject, ChoreoFsObjectSet, ChoreoFsRequest},
    protocol as p,
};
use std::collections::VecDeque;

pub(super) fn file<const FILE: u8, const DATA: u8>() -> impl Projectable {
    let read = g::seq(
        g::send::<FILE, DATA, p::FdReadReqMsg>(),
        g::send::<DATA, FILE, p::FdReadRetMsg>(),
    );
    let io = g::route(file_metadata::<FILE, DATA>(), read);
    let close = g::send::<FILE, DATA, FileExit>();
    g::route(g::seq(io.roll(), close), close)
}

pub(super) async fn serve<const DATA: u8, const X: u8, const Y: u8>(
    mut owner: Endpoint<'_, DATA>,
    specs: [ChoreoFsObject<'static>; 3],
    mut interrupted: impl AsyncFnMut(),
) -> ShellResult<()> {
    let mut inboxes: [VecDeque<Vec<u8>>; 2] = core::array::from_fn(|_| VecDeque::new());
    let mut opened: [Option<(Vec<u8>, usize)>; 2] = [None, None];
    let mut fd_flags = [0u16; 2];
    loop {
        let next = owner.offer().await?;
        let files = ChoreoFsObjectSet::new(specs);
        match next.label() {
            label if label == X => {
                inboxes[0].push_back(next.recv::<ResultBytes<X>>().await?.to_vec())
            }
            label if label == Y => {
                inboxes[1].push_back(next.recv::<ResultBytes<Y>>().await?.to_vec())
            }
            p::LABEL_WASI_PATH_OPEN => {
                let request = next.recv::<p::PathOpenReqMsg>().await?;
                let flags = p::PathOpenReq::request(&request).0.fd_flags();
                let reply = files.choreofs().path_open(request).opened_ret();
                if reply.0.errno() == 0
                    && let Some(i) = specs[1..].iter().position(|s| s.fd().fd() == reply.0.fd())
                {
                    opened[i] = None;
                    fd_flags[i] = flags;
                }
                owner.send::<p::PathOpenRetMsg>(&reply).await?;
            }
            p::LABEL_WASI_FD_READ => {
                let received = next.recv::<p::FdReadReqMsg>().await?;
                let read = files.choreofs().fd_read(received);
                let request = read.request();
                let fd = request.fd();
                let Some(i) = specs[1..].iter().position(|s| s.fd().fd() == fd) else {
                    let reply = p::FdReadDoneRet(p::FdReadDone::new_with_errno(fd, &[], 8)?);
                    owner.send::<p::FdReadRetMsg>(&reply).await?;
                    continue;
                };
                if read.errno() != 0 || request.max_len() == 0 {
                    let (reply, _) = read.read_from(0)?;
                    owner.send::<p::FdReadRetMsg>(&reply).await?;
                    continue;
                }
                if opened[i].is_none() {
                    let bytes = match inboxes[i].pop_front() {
                        Some(bytes) => bytes,
                        None => {
                            let received = {
                                let mut incoming = core::pin::pin!(async {
                                    if i == 0 {
                                        owner.recv::<ResultBytes<X>>().await.map(<[u8]>::to_vec)
                                    } else {
                                        owner.recv::<ResultBytes<Y>>().await.map(<[u8]>::to_vec)
                                    }
                                });
                                let mut signal = core::pin::pin!(async { interrupted().await });
                                poll_fn(|cx| match incoming.as_mut().poll(cx) {
                                    Poll::Ready(Ok(bytes)) => Poll::Ready(Ok(Ok(bytes))),
                                    Poll::Ready(Err(e)) if e.is_unavailable() => {
                                        Poll::Ready(Ok(Err(2)))
                                    }
                                    Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
                                    Poll::Pending if fd_flags[i] & 4 != 0 => {
                                        Poll::Ready(Ok(Err(6)))
                                    }
                                    Poll::Pending => signal.as_mut().poll(cx).map(|()| Ok(Err(11))),
                                })
                                .await?
                            };
                            match received {
                                Ok(bytes) => bytes,
                                Err(errno) => {
                                    let reply = p::FdReadDoneRet(p::FdReadDone::new_with_errno(
                                        fd,
                                        &[],
                                        errno,
                                    )?);
                                    owner.send::<p::FdReadRetMsg>(&reply).await?;
                                    continue;
                                }
                            }
                        }
                    };
                    opened[i] = Some((bytes, 0));
                }
                let (bytes, offset) = opened[i]
                    .as_mut()
                    .expect("a successful read obtained one publication");
                let end = bytes.len().min(*offset + usize::from(request.max_len()));
                let reply = p::FdReadDoneRet(p::FdReadDone::new(fd, &bytes[*offset..end])?);
                owner.send::<p::FdReadRetMsg>(&reply).await?;
                *offset = end;
            }
            p::LABEL_WASI_FD_CLOSE => {
                let request = next.recv::<p::FdCloseReqMsg>().await?;
                let reply = files.choreofs().fd_close(request);
                owner.send::<p::FdCloseRetMsg>(&reply).await?;
            }
            p::LABEL_WASI_FD_FDSTAT_GET => {
                let request = next.recv::<p::FdFdstatGetReqMsg>().await?;
                let reply = files.choreofs().fd_fdstat_get(request);
                owner.send::<p::FdFdstatGetRetMsg>(&reply).await?;
            }
            p::LABEL_WASI_FD_FILESTAT_GET => {
                let request = next.recv::<p::FdFilestatGetReqMsg>().await?;
                let reply = files.choreofs().fd_filestat_get(request);
                owner.send::<p::FdFilestatGetRetMsg>(&reply).await?;
            }
            p::LABEL_WASI_PATH_FILESTAT_GET => {
                let request = next.recv::<p::PathFilestatGetReqMsg>().await?;
                let reply = files.choreofs().path_filestat_get(request);
                owner.send::<p::PathFilestatGetRetMsg>(&reply).await?;
            }
            p::LABEL_WASI_FD_PRESTAT_GET => {
                let request = next.recv::<p::FdPrestatGetReqMsg>().await?;
                let reply = p::FdPrestatRet(p::FdPrestat::new_with_errno(request.0.fd(), 0, 8));
                owner.send::<p::FdPrestatGetRetMsg>(&reply).await?;
            }
            p::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                let request = next.recv::<p::FdPrestatDirNameReqMsg>().await?;
                let reply =
                    p::FdPrestatDirNameRet(p::FdPrestatDirNameDone::new(request.0.fd(), b"", 8)?);
                owner.send::<p::FdPrestatDirNameRetMsg>(&reply).await?;
            }
            p::LABEL_WASI_FD_WRITE_OBJECT => {
                let request = next.recv::<p::FdWriteObjectReqMsg>().await?;
                let reply = files.choreofs().fd_write(request).written();
                owner.send::<p::FdWriteObjectRetMsg>(&reply).await?;
            }
            FileExit::LOGICAL_LABEL => {
                let status = next.recv::<FileExit>().await?;
                if status != 0 {
                    return Err(ShellError::message(format!("shell exited with {status}")));
                }
            }
            _ => return Err(ShellError::message("unexpected material file operation")),
        }
    }
}
