//! Each participant's read-only ChoreoFS files retain the results published to it.
use super::global::*;
use crate::shell::{
    ShellError, ShellResult,
    global::{FileExit, Loan},
};
use hibana::{Endpoint, g::Message};
use hibana_wasip1_runtime::{
    choreofs::{ChoreoFsObject, ChoreoFsObjectSet, ChoreoFsRequest},
    protocol,
};

macro_rules! notice_owner {
    ($name:ident, $owner:ident, $file:ident, $finished:ident, $files:ident, [$($index:literal => $($message:ident)|+),+], $record:ident => $keep:expr $(, sealed $slot:literal: $($end:ident => $line:literal),+ )?) => {
        pub(super) async fn $name(mut owner: Endpoint<'_, $owner>, file: Endpoint<'_, $file>) -> ShellResult<()> {
            let specs = [$($files[$index]),+];
            let first_index = [$($index),+][0];
            let mut contents = specs.map(|_| Vec::<u8>::new());
            let mut offsets = specs.map(|_| 0usize);
            owner.send::<Loan<$file>>(file).await?;
            loop {
                let branch = owner.offer().await?;
                let objects = ChoreoFsObjectSet::new(core::array::from_fn::<_, { [$($index),+].len() }, _>(|i| {
                    ChoreoFsObject::readable(specs[i].path(), specs[i].object(), specs[i].fd(), &contents[i], protocol::FdBinding::read(protocol::FdReadRow::Base))
                }));
                match branch.label() {
                    $( $( $message::LOGICAL_LABEL => {
                        let bytes = branch.recv::<$message>().await?;
                        if !bytes.is_empty() {
                            let $record: serde_json::Value = crate::imp::json::decode(bytes)?;
                            if $keep {
                                let index = $index - first_index;
                                contents[index].extend_from_slice(bytes);
                                contents[index].push(b'\n');
                            }
                        }
                    } )+ )+
                    $( $( $end => {
                        branch.recv::<Closed<$end>>().await?;
                        contents[$slot - first_index].extend_from_slice($line);
                    } )+ )?
                    protocol::LABEL_WASI_PATH_OPEN => {
                        let request = branch.recv::<protocol::PathOpenReqMsg>().await?;
                        let opened = objects.choreofs().path_open(request).opened_ret();
                        if opened.0.errno() == 0 {
                            let index = specs.iter().position(|s| s.fd().fd() == opened.0.fd()).ok_or_else(|| ShellError::message("8H result file descriptor"))?;
                            offsets[index] = 0;
                        }
                        owner.send::<protocol::PathOpenRetMsg>(&opened).await?;
                    }
                    protocol::LABEL_WASI_FD_READ => {
                        let request = branch.recv::<protocol::FdReadReqMsg>().await?;
                        let fd = protocol::FdReadReq::request(&request).0.fd();
                        let index = specs.iter().position(|s| s.fd().fd() == fd);
                        let (reply, next) = objects.choreofs().fd_read(request).read_from(index.map_or(0, |i| offsets[i]))?;
                        if let Some(i) = index { offsets[i] = next; }
                        owner.send::<protocol::FdReadRetMsg>(&reply).await?;
                    }
                    protocol::LABEL_WASI_FD_PRESTAT_GET => {
                        let r = branch.recv::<protocol::FdPrestatGetReqMsg>().await?;
                        let reply = protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(r.0.fd(), 0, 8));
                        owner.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
                    }
                    protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                        let r = branch.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
                        let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(r.0.fd(), b"", 8)?);
                        owner.send::<protocol::FdPrestatDirNameRetMsg>(&reply).await?;
                    }
                    protocol::LABEL_WASI_FD_WRITE_OBJECT => {
                        let r = branch.recv::<protocol::FdWriteObjectReqMsg>().await?;
                        let reply = objects.choreofs().fd_write(r).written();
                        owner.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
                    }
                    protocol::LABEL_WASI_FD_FDSTAT_GET => {
                        let r = branch.recv::<protocol::FdFdstatGetReqMsg>().await?;
                        let reply = objects.choreofs().fd_fdstat_get(r);
                        owner.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
                    }
                    protocol::LABEL_WASI_FD_FILESTAT_GET => {
                        let r = branch.recv::<protocol::FdFilestatGetReqMsg>().await?;
                        let reply = objects.choreofs().fd_filestat_get(r);
                        owner.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
                    }
                    protocol::LABEL_WASI_PATH_FILESTAT_GET => {
                        let r = branch.recv::<protocol::PathFilestatGetReqMsg>().await?;
                        let reply = objects.choreofs().path_filestat_get(r);
                        owner.send::<protocol::PathFilestatGetRetMsg>(&reply).await?;
                    }
                    protocol::LABEL_WASI_FD_CLOSE => {
                        let r = branch.recv::<protocol::FdCloseReqMsg>().await?;
                        let reply = objects.choreofs().fd_close(r);
                        owner.send::<protocol::FdCloseRetMsg>(&reply).await?;
                    }
                    FileExit::LOGICAL_LABEL => {
                        let status = branch.recv::<FileExit>().await?;
                        if status != 0 { return Err(ShellError::message(format!("8H result reader exited with {status}"))); }
                    }
                    $finished::LOGICAL_LABEL => {
                        branch.recv::<$finished>().await?;
                        return Ok(());
                    }
                    label => return Err(ShellError::message(format!("unexpected 8H result file operation {label}"))),
                }
            }
        }
    };
}
notice_owner!(a, A_NOTICE_DATA, A_NOTICES, ANoticesClosed, A_FILES, [3 => TestAForA, 4 => TestBForA, 5 => TestUiForA, 6 => RollbackAForA], record => record["data"]["receipt"].is_u64());
notice_owner!(b, B_NOTICE_DATA, B_NOTICES, BNoticesClosed, B_FILES, [2 => SchemaForB, 3 => TestAForB, 4 => TestBForB, 5 => TestUiForB, 6 => RollbackAForB, 7 => RollbackBForB], record => record["data"]["receipt"].is_u64());
notice_owner!(ui, UI_NOTICE_DATA, UI_NOTICES, UiNoticesClosed, UI_FILES, [2 => SchemaForUi, 3 => TestAForUi, 4 => TestBForUi, 5 => TestUiForUi, 6 => RollbackAForUi, 7 => RollbackBForUi, 8 => RollbackUiForUi], record => record["data"]["receipt"].is_u64());
notice_owner!(ops, OPS_NOTICE_DATA, OPS_NOTICES, OpsNoticesClosed, STAGE_FILES, [9 => TestAForOps, 10 => TestBForOps, 11 => TestUiForOps], record => record["data"]["receipt"].is_u64());
notice_owner!(tester, INBOX_DATA, TEST_INBOX, TestInputsClosed, TEST_FILES, [1 => ReviewRecord | ReviewedB | ReviewedUi], _record => true,
    sealed 1: REVIEW_SERVICE => b"{\"service\":\"service_a\",\"status\":\"reviews_closed\"}\n",
    DEPENDENT_REVIEW => b"{\"service\":\"service_b\",\"status\":\"reviews_closed\"}\n",
    UI_REVIEW_CLOSED => b"{\"service\":\"frontend_dev\",\"status\":\"reviews_closed\"}\n");
