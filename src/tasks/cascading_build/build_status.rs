//! Read-only snapshots of the builds, assessments and link reply received by the linker.
use super::four_builders::{LINK_SERVICE, ResultBytes};
use crate::shell::{ShellError, ShellResult, global::FileExit};
use hibana::{
    Endpoint,
    g::{self, Message},
    runtime::program::Projectable,
};
use hibana_wasip1_runtime::{
    choreofs::{ChoreoFsObject, ChoreoFsObjectSet},
    protocol as p,
};
use serde_json::{Value, json};

pub(super) fn snapshot(
    objects: &[Value; 4],
    assessments: &[Value; 4],
    last_link: &Value,
) -> ShellResult<Vec<u8>> {
    let modules: serde_json::Map<_, _> = super::four_builders::MODULES
        .iter()
        .zip(objects.iter().zip(assessments))
        .map(|(&name, (object, assessment))| {
            let checked = assessment.as_object().map(|_| {
                json!({
                    "object": assessment["data"]["input_object"]["id"],
                    "tool": assessment["tool_name"],
                    "success": assessment["success"],
                })
            });
            (
                name.to_owned(),
                json!({"build":object["id"], "assessment":checked}),
            )
        })
        .collect();
    super::imp::encode(&json!({"modules":modules, "last_link":last_link}))
}

pub(super) type ReadBuildStatus<const READER: u8> = g::Msg<READER, ()>;

pub(super) fn file<const FILE: u8, const DATA: u8>() -> impl Projectable {
    let open = g::seq(
        g::send::<FILE, DATA, p::PathOpenReqMsg>(),
        g::seq(
            g::send::<DATA, LINK_SERVICE, ReadBuildStatus<DATA>>(),
            g::seq(
                g::send::<LINK_SERVICE, DATA, ResultBytes<DATA>>(),
                g::send::<DATA, FILE, p::PathOpenRetMsg>(),
            ),
        ),
    );
    let read = g::seq(
        g::send::<FILE, DATA, p::FdReadReqMsg>(),
        g::send::<DATA, FILE, p::FdReadRetMsg>(),
    );
    let close = g::seq(
        g::send::<FILE, DATA, p::FdCloseReqMsg>(),
        g::send::<DATA, FILE, p::FdCloseRetMsg>(),
    );
    let fdstat = g::seq(
        g::send::<FILE, DATA, p::FdFdstatGetReqMsg>(),
        g::send::<DATA, FILE, p::FdFdstatGetRetMsg>(),
    );
    let stat = g::seq(
        g::send::<FILE, DATA, p::FdFilestatGetReqMsg>(),
        g::send::<DATA, FILE, p::FdFilestatGetRetMsg>(),
    );
    let pathstat = g::seq(
        g::send::<FILE, DATA, p::PathFilestatGetReqMsg>(),
        g::send::<DATA, FILE, p::PathFilestatGetRetMsg>(),
    );
    let access = g::route(
        open,
        g::route(
            read,
            g::route(close, g::route(fdstat, g::route(stat, pathstat))),
        ),
    );
    let exit = g::send::<FILE, DATA, FileExit>();
    g::route(g::seq(access.roll(), exit), exit)
}

pub(super) async fn serve<const DATA: u8>(
    mut owner: Endpoint<'_, DATA>,
    spec: ChoreoFsObject<'static>,
) -> ShellResult<()> {
    let mut bytes = Vec::new();
    let mut offset = 0;
    loop {
        let next = owner.offer().await?;
        let files = ChoreoFsObjectSet::new([ChoreoFsObject::readable(
            spec.path(),
            spec.object(),
            spec.fd(),
            &bytes,
            p::FdBinding::read(p::FdReadRow::Base),
        )]);
        match next.label() {
            p::LABEL_WASI_PATH_OPEN => {
                let request = next.recv::<p::PathOpenReqMsg>().await?;
                let reply = files.choreofs().path_open(request).opened_ret();
                owner.send::<ReadBuildStatus<DATA>>(&()).await?;
                let received = owner.recv::<ResultBytes<DATA>>().await?;
                if reply.0.errno() == 0 {
                    bytes.clear();
                    bytes.extend_from_slice(received);
                    offset = 0;
                }
                owner.send::<p::PathOpenRetMsg>(&reply).await?;
            }
            p::LABEL_WASI_FD_READ => {
                let request = next.recv::<p::FdReadReqMsg>().await?;
                let (reply, end) = files.choreofs().fd_read(request).read_from(offset)?;
                offset = end;
                owner.send::<p::FdReadRetMsg>(&reply).await?;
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
            FileExit::LOGICAL_LABEL => {
                let status = next.recv::<FileExit>().await?;
                return if status == 0 {
                    Ok(())
                } else {
                    Err(ShellError::message(format!("shell exited with {status}")))
                };
            }
            _ => return Err(ShellError::message("unexpected link result file operation")),
        }
    }
}
