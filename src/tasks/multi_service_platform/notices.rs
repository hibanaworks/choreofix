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

macro_rules! file_operation {
    ($owner:ident, $branch:ident, $objects:ident, $specs:ident, $offsets:ident) => {
        match $branch.label() {
            protocol::LABEL_WASI_PATH_OPEN => {
                let request = $branch.recv::<protocol::PathOpenReqMsg>().await?;
                let opened = $objects.choreofs().path_open(request).opened_ret();
                if opened.0.errno() == 0 {
                    let index = $specs
                        .iter()
                        .position(|s| s.fd().fd() == opened.0.fd())
                        .ok_or_else(|| ShellError::message("8H result file descriptor"))?;
                    $offsets[index] = 0;
                }
                $owner.send::<protocol::PathOpenRetMsg>(&opened).await?;
            }
            protocol::LABEL_WASI_FD_READ => {
                let request = $branch.recv::<protocol::FdReadReqMsg>().await?;
                let fd = protocol::FdReadReq::request(&request).0.fd();
                let index = $specs.iter().position(|s| s.fd().fd() == fd);
                let (reply, next) = $objects
                    .choreofs()
                    .fd_read(request)
                    .read_from(index.map_or(0, |i| $offsets[i]))?;
                if let Some(i) = index {
                    $offsets[i] = next;
                }
                $owner.send::<protocol::FdReadRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_PRESTAT_GET => {
                let r = $branch.recv::<protocol::FdPrestatGetReqMsg>().await?;
                let reply =
                    protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(r.0.fd(), 0, 8));
                $owner.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                let r = $branch.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
                let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                    r.0.fd(),
                    b"",
                    8,
                )?);
                $owner
                    .send::<protocol::FdPrestatDirNameRetMsg>(&reply)
                    .await?;
            }
            protocol::LABEL_WASI_FD_WRITE_OBJECT => {
                let r = $branch.recv::<protocol::FdWriteObjectReqMsg>().await?;
                let reply = $objects.choreofs().fd_write(r).written();
                $owner.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_FDSTAT_GET => {
                let r = $branch.recv::<protocol::FdFdstatGetReqMsg>().await?;
                let reply = $objects.choreofs().fd_fdstat_get(r);
                $owner.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_FD_FILESTAT_GET => {
                let r = $branch.recv::<protocol::FdFilestatGetReqMsg>().await?;
                let reply = $objects.choreofs().fd_filestat_get(r);
                $owner.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
            }
            protocol::LABEL_WASI_PATH_FILESTAT_GET => {
                let r = $branch.recv::<protocol::PathFilestatGetReqMsg>().await?;
                let reply = $objects.choreofs().path_filestat_get(r);
                $owner
                    .send::<protocol::PathFilestatGetRetMsg>(&reply)
                    .await?;
            }
            protocol::LABEL_WASI_FD_CLOSE => {
                let r = $branch.recv::<protocol::FdCloseReqMsg>().await?;
                let reply = $objects.choreofs().fd_close(r);
                $owner.send::<protocol::FdCloseRetMsg>(&reply).await?;
            }
            label => {
                return Err(ShellError::message(format!(
                    "unexpected 8H result file operation {label}"
                )))
            }
        }
    };
}

macro_rules! notice_owner {
    ($name:ident, $owner:ident, $file:ident, $finished:ident, $files:ident, [$($index:literal => $($message:ident)|+),+], $record:ident => $keep:expr $(, sealed $($end:ident => $slot:literal: $line:literal),+ )?) => {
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
                    FileExit::LOGICAL_LABEL => {
                        let status = branch.recv::<FileExit>().await?;
                        if status != 0 { return Err(ShellError::message(format!("8H result reader exited with {status}"))); }
                    }
                    $finished::LOGICAL_LABEL => {
                        branch.recv::<$finished>().await?;
                        return Ok(());
                    }
                    _ => file_operation!(owner, branch, objects, specs, offsets),
                }
            }
        }
    };
}
notice_owner!(a, A_NOTICE_DATA, A_NOTICES, ANoticesClosed, A_FILES, [3 => TestAForA, 4 => TestBForA, 5 => TestUiForA, 6 => RollbackAForA, 7 => ReviewRecord], record => record["data"]["receipt"].is_u64(),
    sealed A_NOTICE_DATA => 7: b"{\"service\":\"service_a\",\"status\":\"reviews_closed\"}\n");
notice_owner!(b, B_NOTICE_DATA, B_NOTICES, BNoticesClosed, B_FILES, [2 => SchemaForB, 3 => TestAForB, 4 => TestBForB, 5 => TestUiForB, 6 => RollbackAForB, 7 => RollbackBForB, 8 => ReviewBRecord], record => record["data"]["receipt"].is_u64(),
    sealed B_NOTICE_DATA => 8: b"{\"service\":\"service_b\",\"status\":\"reviews_closed\"}\n");
notice_owner!(ui, UI_NOTICE_DATA, UI_NOTICES, UiNoticesClosed, UI_FILES, [2 => SchemaForUi, 3 => TestAForUi, 4 => TestBForUi, 5 => TestUiForUi, 6 => RollbackAForUi, 7 => RollbackBForUi, 8 => RollbackUiForUi, 9 => ReviewUiRecord], record => record["data"]["receipt"].is_u64(),
    sealed UI_NOTICE_DATA => 9: b"{\"service\":\"frontend_dev\",\"status\":\"reviews_closed\"}\n");
notice_owner!(ops, OPS_NOTICE_DATA, OPS_NOTICES, OpsNoticesClosed, STAGE_FILES, [9 => TestAForOps, 10 => TestBForOps, 11 => TestUiForOps], record => record["data"]["receipt"].is_u64());
notice_owner!(tester, INBOX_DATA, TEST_INBOX, TestInputsClosed, TEST_FILES, [1 => ReviewRecord | ReviewedB | ReviewedUi], _record => true,
    sealed REVIEW_SERVICE => 1: b"{\"service\":\"service_a\",\"status\":\"reviews_closed\"}\n",
    DEPENDENT_REVIEW => 1: b"{\"service\":\"service_b\",\"status\":\"reviews_closed\"}\n",
    UI_REVIEW_CLOSED => 1: b"{\"service\":\"frontend_dev\",\"status\":\"reviews_closed\"}\n");

/// Keep each published result available independently of the reviewer's shell.
/// A build or edit acknowledgement returns the bytes accepted by this file owner.
pub(super) async fn reviewer(
    mut owner: Endpoint<'_, REVIEW_DATA>,
    file: Endpoint<'_, REVIEW_FILE>,
) -> ShellResult<()> {
    let specs = [REVIEW_FILES[0], REVIEW_FILES[1]];
    let mut contents = [Vec::new(), Vec::new()];
    let mut offsets = [0; 2];
    owner.send::<Loan<REVIEW_FILE>>(file).await?;
    loop {
        let branch = owner.offer().await?;
        match branch.label() {
            Candidate::LOGICAL_LABEL => {
                let receipt = branch.recv::<Candidate>().await?.to_vec();
                append_success(&mut contents[0], &receipt)?;
                owner.send::<Implemented>(&receipt.as_slice()).await?;
            }
            CandidateB::LOGICAL_LABEL => {
                let receipt = branch.recv::<CandidateB>().await?.to_vec();
                append_success(&mut contents[0], &receipt)?;
                owner.send::<BuiltB>(&receipt.as_slice()).await?;
            }
            CandidateUi::LOGICAL_LABEL => {
                let receipt = branch.recv::<CandidateUi>().await?.to_vec();
                append_success(&mut contents[0], &receipt)?;
                owner.send::<BuiltUi>(&receipt.as_slice()).await?;
            }
            ApiRevision::LOGICAL_LABEL => {
                let receipt = branch.recv::<ApiRevision>().await?.to_vec();
                append_success(&mut contents[1], &receipt)?;
                owner.send::<Stored>(&receipt.as_slice()).await?;
            }
            <Closed<BUILD_CLOSED>>::LOGICAL_LABEL => {
                branch.recv::<Closed<BUILD_CLOSED>>().await?;
                contents[0].extend_from_slice(
                    b"{\"service\":\"service_a\",\"status\":\"builds_closed\"}\n",
                );
            }
            <Closed<BUILDER_B>>::LOGICAL_LABEL => {
                branch.recv::<Closed<BUILDER_B>>().await?;
                contents[0].extend_from_slice(
                    b"{\"service\":\"service_b\",\"status\":\"builds_closed\"}\n",
                );
            }
            <Closed<UI_BUILD_CLOSED>>::LOGICAL_LABEL => {
                branch.recv::<Closed<UI_BUILD_CLOSED>>().await?;
                contents[0].extend_from_slice(
                    b"{\"service\":\"frontend_dev\",\"status\":\"builds_closed\"}\n",
                );
            }
            <Closed<API_STORE>>::LOGICAL_LABEL => {
                branch.recv::<Closed<API_STORE>>().await?;
                contents[1].extend_from_slice(b"{\"status\":\"edits_closed\"}\n");
            }
            FileExit::LOGICAL_LABEL => {
                let status = branch.recv::<FileExit>().await?;
                if status != 0 {
                    return Err(ShellError::message(format!(
                        "8H result reader exited with {status}"
                    )));
                }
            }
            ReviewInputsClosed::LOGICAL_LABEL => {
                branch.recv::<ReviewInputsClosed>().await?;
                return Ok(());
            }
            _ => {
                let objects = ChoreoFsObjectSet::new(core::array::from_fn::<_, 2, _>(|i| {
                    ChoreoFsObject::readable(
                        specs[i].path(),
                        specs[i].object(),
                        specs[i].fd(),
                        &contents[i],
                        protocol::FdBinding::read(protocol::FdReadRow::Base),
                    )
                }));
                file_operation!(owner, branch, objects, specs, offsets);
            }
        }
    }
}

fn append_success(contents: &mut Vec<u8>, receipt: &[u8]) -> ShellResult<()> {
    let result: serde_json::Value = crate::imp::json::decode(receipt)?;
    if result["success"] == true {
        contents.extend_from_slice(receipt);
        contents.push(b'\n');
    }
    Ok(())
}
