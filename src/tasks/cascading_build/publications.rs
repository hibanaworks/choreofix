//! The file-data Endpoint owns published bytes independently of each shell's reads.
//! Each open can read one publication from the corresponding FIFO, in chunks.
use super::four_builders::{
    API, BuilderAssessment, CONFIG, CORE, EFFECT_A, EFFECT_B, EFFECT_C, EFFECT_D, MODELS,
    ResultBytes, TEST_DATA_A, TEST_DATA_B, TEST_DATA_C, TEST_DATA_D,
};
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

pub(super) async fn serve<const DATA: u8, const N: usize>(
    mut owner: Endpoint<'_, DATA>,
    streams: [(ChoreoFsObject<'static>, Option<u8>); N],
    mut interrupted: impl AsyncFnMut(),
) -> ShellResult<()> {
    let specs = streams.map(|(file, _)| file);
    let files = ChoreoFsObjectSet::new(specs);
    let mut inboxes: [VecDeque<Vec<u8>>; N] = core::array::from_fn(|_| VecDeque::new());
    let mut opened: [Option<(Vec<u8>, usize)>; N] = core::array::from_fn(|_| None);
    let mut fd_flags = [0u16; N];
    loop {
        let next = owner.offer().await?;
        let (i, read) = match next.label() {
            label
                if let Some(i) = streams
                    .iter()
                    .position(|(_, source)| *source == Some(label)) =>
            {
                drop(next);
                (i, None)
            }
            p::LABEL_WASI_PATH_OPEN => {
                let request = next.recv::<p::PathOpenReqMsg>().await?;
                let flags = p::PathOpenReq::request(&request).0.fd_flags();
                let reply = files.choreofs().path_open(request).opened_ret();
                if reply.0.errno() == 0
                    && let Some(i) = specs.iter().position(|s| s.fd().fd() == reply.0.fd())
                {
                    opened[i] = None;
                    fd_flags[i] = flags;
                }
                owner.send::<p::PathOpenRetMsg>(&reply).await?;
                continue;
            }
            p::LABEL_WASI_FD_READ => {
                let received = next.recv::<p::FdReadReqMsg>().await?;
                let read = files.choreofs().fd_read(received);
                let request = read.request();
                let fd = request.fd();
                let Some(i) = streams
                    .iter()
                    .position(|(s, source)| s.fd().fd() == fd && source.is_some())
                else {
                    let reply = p::FdReadDoneRet(p::FdReadDone::new_with_errno(fd, &[], 8)?);
                    owner.send::<p::FdReadRetMsg>(&reply).await?;
                    continue;
                };
                if read.errno() != 0 || request.max_len() == 0 {
                    let (reply, _) = read.read_from(0)?;
                    owner.send::<p::FdReadRetMsg>(&reply).await?;
                    continue;
                }
                (i, Some((fd, request.max_len())))
            }
            p::LABEL_WASI_FD_CLOSE => {
                let request = next.recv::<p::FdCloseReqMsg>().await?;
                let reply = files.choreofs().fd_close(request);
                owner.send::<p::FdCloseRetMsg>(&reply).await?;
                continue;
            }
            p::LABEL_WASI_FD_FDSTAT_GET => {
                let request = next.recv::<p::FdFdstatGetReqMsg>().await?;
                let reply = files.choreofs().fd_fdstat_get(request);
                owner.send::<p::FdFdstatGetRetMsg>(&reply).await?;
                continue;
            }
            p::LABEL_WASI_FD_FILESTAT_GET => {
                let request = next.recv::<p::FdFilestatGetReqMsg>().await?;
                let reply = files.choreofs().fd_filestat_get(request);
                owner.send::<p::FdFilestatGetRetMsg>(&reply).await?;
                continue;
            }
            p::LABEL_WASI_PATH_FILESTAT_GET => {
                let request = next.recv::<p::PathFilestatGetReqMsg>().await?;
                let reply = files.choreofs().path_filestat_get(request);
                owner.send::<p::PathFilestatGetRetMsg>(&reply).await?;
                continue;
            }
            p::LABEL_WASI_FD_PRESTAT_GET => {
                let request = next.recv::<p::FdPrestatGetReqMsg>().await?;
                let reply = p::FdPrestatRet(p::FdPrestat::new_with_errno(request.0.fd(), 0, 8));
                owner.send::<p::FdPrestatGetRetMsg>(&reply).await?;
                continue;
            }
            p::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                let request = next.recv::<p::FdPrestatDirNameReqMsg>().await?;
                let reply =
                    p::FdPrestatDirNameRet(p::FdPrestatDirNameDone::new(request.0.fd(), b"", 8)?);
                owner.send::<p::FdPrestatDirNameRetMsg>(&reply).await?;
                continue;
            }
            p::LABEL_WASI_FD_WRITE_OBJECT => {
                let request = next.recv::<p::FdWriteObjectReqMsg>().await?;
                let reply = files.choreofs().fd_write(request).written();
                owner.send::<p::FdWriteObjectRetMsg>(&reply).await?;
                continue;
            }
            FileExit::LOGICAL_LABEL => {
                let status = next.recv::<FileExit>().await?;
                if status != 0 {
                    return Err(ShellError::message(format!("shell exited with {status}")));
                }
                continue;
            }
            _ => return Err(ShellError::message("unexpected publication file operation")),
        };
        let incoming = async {
            let bytes = match streams[i].1 {
                Some(CORE) => owner.recv::<ResultBytes<CORE>>().await?,
                Some(CONFIG) => owner.recv::<ResultBytes<CONFIG>>().await?,
                Some(MODELS) => owner.recv::<ResultBytes<MODELS>>().await?,
                Some(API) => owner.recv::<ResultBytes<API>>().await?,
                Some(EFFECT_A) => owner.recv::<ResultBytes<EFFECT_A>>().await?,
                Some(EFFECT_B) => owner.recv::<ResultBytes<EFFECT_B>>().await?,
                Some(EFFECT_C) => owner.recv::<ResultBytes<EFFECT_C>>().await?,
                Some(EFFECT_D) => owner.recv::<ResultBytes<EFFECT_D>>().await?,
                Some(TEST_DATA_A) => owner.recv::<ResultBytes<TEST_DATA_A>>().await?,
                Some(TEST_DATA_B) => owner.recv::<ResultBytes<TEST_DATA_B>>().await?,
                Some(TEST_DATA_C) => owner.recv::<ResultBytes<TEST_DATA_C>>().await?,
                Some(TEST_DATA_D) => owner.recv::<ResultBytes<TEST_DATA_D>>().await?,
                Some(BuilderAssessment::LOGICAL_LABEL) => owner.recv::<BuilderAssessment>().await?,
                _ => unreachable!("each stream binds a published message type"),
            };
            Ok::<_, hibana::EndpointError>(bytes.to_vec())
        };
        let Some((fd, max_len)) = read else {
            inboxes[i].push_back(incoming.await?);
            continue;
        };
        if opened[i].is_none() {
            let bytes = match inboxes[i].pop_front() {
                Some(bytes) => {
                    drop(incoming);
                    bytes
                }
                None => {
                    let received = {
                        let mut incoming = core::pin::pin!(incoming);
                        let mut signal = core::pin::pin!(async { interrupted().await });
                        poll_fn(|cx| match incoming.as_mut().poll(cx) {
                            Poll::Ready(Ok(bytes)) => Poll::Ready(Ok(Ok(bytes))),
                            Poll::Ready(Err(e)) if e.is_unavailable() => Poll::Ready(Ok(Err(2))),
                            Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
                            Poll::Pending if fd_flags[i] & 4 != 0 => Poll::Ready(Ok(Err(6))),
                            Poll::Pending => signal.as_mut().poll(cx).map(|()| Ok(Err(11))),
                        })
                        .await?
                    };
                    match received {
                        Ok(bytes) => bytes,
                        Err(errno) => {
                            let reply =
                                p::FdReadDoneRet(p::FdReadDone::new_with_errno(fd, &[], errno)?);
                            owner.send::<p::FdReadRetMsg>(&reply).await?;
                            continue;
                        }
                    }
                }
            };
            opened[i] = Some((bytes, 0));
        } else {
            drop(incoming);
        }
        let (bytes, offset) = opened[i]
            .as_mut()
            .expect("a successful read obtained one publication");
        let end = bytes.len().min(*offset + usize::from(max_len));
        let reply = p::FdReadDoneRet(p::FdReadDone::new(fd, &bytes[*offset..end])?);
        owner.send::<p::FdReadRetMsg>(&reply).await?;
        *offset = end;
    }
}
