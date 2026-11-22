//! Reconstruct one file's contents from recorded WASI requests and replies.
use super::Frame;
use crate::evidence::Result;
use hibana::{g::Message, runtime::wire::WirePayload};
use hibana_wasip1_runtime::protocol;
use std::collections::{BTreeMap, BTreeSet};

/// Only imports used for shell I/O and descriptor metadata belong here. Business
/// closes and their replies are matched by the effect checkers that use them.
const fn signature<M: Message>() -> (u8, u32)
where
    M::Payload: WirePayload,
{
    (M::LOGICAL_LABEL, M::Payload::SCHEMA_ID)
}

pub(super) const PATH_OPEN: (u8, u32) = signature::<protocol::PathOpenReqMsg>();

fn shell_io(label: u8, schema: u32, request: bool) -> bool {
    use protocol::*;
    let signatures: &[(u8, u32)] = if request {
        &[
            PATH_OPEN,
            signature::<PathFilestatGetReqMsg>(),
            signature::<FdReaddirReqMsg>(),
            signature::<FdWriteReqMsg>(),
            signature::<FdWriteObjectReqMsg>(),
            signature::<FdReadReqMsg>(),
            signature::<FdFdstatGetReqMsg>(),
            signature::<FdFilestatGetReqMsg>(),
            signature::<FdPrestatGetReqMsg>(),
            signature::<FdPrestatDirNameReqMsg>(),
            signature::<FdCloseReqMsg>(),
            signature::<MemoryGrowReqMsg>(),
        ]
    } else {
        &[
            signature::<PathOpenRetMsg>(),
            signature::<PathFilestatGetRetMsg>(),
            signature::<FdReaddirRetMsg>(),
            signature::<FdWriteRetMsg>(),
            signature::<FdWriteObjectRetMsg>(),
            signature::<FdReadRetMsg>(),
            signature::<FdFdstatGetRetMsg>(),
            signature::<FdFilestatGetRetMsg>(),
            signature::<FdPrestatGetRetMsg>(),
            signature::<FdPrestatDirNameRetMsg>(),
            signature::<FdCloseRetMsg>(),
            signature::<MemoryGrowRetMsg>(),
        ]
    };
    signatures.contains(&(label, schema))
}

fn shell_exit(label: u8, schema: u32) -> bool {
    matches!(label, 240 | 241) && schema == i32::SCHEMA_ID
}

pub(super) fn application_message(
    (source, target): (u64, u64),
    label: u8,
    payload: crate::projection::ProjectedPayload,
    shell_edges: &BTreeSet<(u64, u64)>,
) -> bool {
    use crate::projection::ProjectedPayload::{Endpoint, Wire};
    let schema = match payload {
        // The file metadata owner lends its projected file endpoint to the guest.
        Endpoint(file) => {
            return !(label == 47 && shell_edges.contains(&(u64::from(file), source)));
        }
        Wire(schema) => schema,
    };
    let request = shell_edges.contains(&(source, target));
    let reply = shell_edges.contains(&(target, source));
    !(request && (shell_io(label, schema, true) || shell_exit(label, schema))
        || reply && shell_io(label, schema, false))
}

type ObservedFrame<'a> = (u64, &'a Frame<'a>);
type Observations<'a> = std::vec::IntoIter<ObservedFrame<'a>>;

/// Pair a descriptor's requests and replies in receive-commit order on each side.
/// The caller selects the file's projected operations and checks each pair.
pub(crate) fn exchanges<'a>(
    frames: &'a BTreeMap<u64, Frame<'a>>,
    request: impl Fn(&Frame) -> bool,
    reply: impl Fn(&Frame) -> bool,
) -> Result<std::iter::Zip<Observations<'a>, Observations<'a>>> {
    let mut requests = Vec::new();
    let mut replies = Vec::new();
    for (&id, frame) in frames {
        match (request(frame), reply(frame)) {
            (true, false) => requests.push((id, frame)),
            (false, true) => replies.push((id, frame)),
            (false, false) => {}
            (true, true) => return Err("file observation matches both request and reply".into()),
        }
    }
    pair(requests, replies)
}

fn pair<'a>(
    mut requests: Vec<ObservedFrame<'a>>,
    mut replies: Vec<ObservedFrame<'a>>,
) -> Result<std::iter::Zip<Observations<'a>, Observations<'a>>> {
    if requests.len() != replies.len() {
        return Err("unpaired file requests and replies".into());
    }
    requests.sort_by_key(|(_, f)| f.received);
    replies.sort_by_key(|(_, f)| f.received);
    Ok(requests.into_iter().zip(replies))
}

/// Check ordinary close exchanges and file/guest statuses in the completed run.
pub(super) fn check_results(
    frames: &BTreeMap<u64, Frame>,
    shell_edges: &BTreeSet<(u64, u64)>,
) -> Result<()> {
    use crate::projection::ProjectedPayload::Wire;
    use hibana::runtime::wire::WirePayload;
    use protocol::{FdCloseReq, FdClosedRet, LABEL_WASI_FD_CLOSE, LABEL_WASI_FD_CLOSE_RET};

    let mut edges = BTreeMap::<_, (Vec<_>, Vec<_>)>::new();
    for (&id, frame) in frames {
        match (frame.logical_label, frame.payload) {
            (label, Wire(schema))
                if shell_exit(label, schema)
                    && shell_edges.contains(&(frame.source, frame.target)) =>
            {
                frame.check_exit()?;
            }
            (LABEL_WASI_FD_CLOSE, Wire(FdCloseReq::SCHEMA_ID)) => {
                frame.validate::<FdCloseReq>()?;
                edges
                    .entry((frame.source, frame.target))
                    .or_default()
                    .0
                    .push((id, frame));
            }
            (LABEL_WASI_FD_CLOSE_RET, Wire(FdClosedRet::SCHEMA_ID)) => {
                frame.validate::<FdClosedRet>()?;
                edges
                    .entry((frame.target, frame.source))
                    .or_default()
                    .1
                    .push((id, frame));
            }
            _ => {}
        }
    }
    for (requests, replies) in edges.into_values() {
        for ((_, request), (_, reply)) in pair(requests, replies)? {
            if request.bytes[0] != reply.bytes[0] {
                return Err("WASI close request/result data mismatch".into());
            }
        }
    }
    Ok(())
}

/// Pair a file's ordinary WASI operations with its projected submission and reply.
pub(crate) fn descriptor_exchanges<'a>(
    frames: &'a BTreeMap<u64, Frame<'a>>,
    (file, metadata): (u64, u64),
    (receiver, requests): (u64, &[u8]),
    (sender, replies): (u64, &[u8]),
) -> Result<std::iter::Zip<Observations<'a>, Observations<'a>>> {
    use protocol::*;
    exchanges(
        frames,
        |f| {
            f.direction(file, receiver) && requests.contains(&f.logical_label)
                || f.direction(file, metadata)
                    && matches!(
                        f.logical_label,
                        LABEL_WASI_PATH_OPEN
                            | LABEL_WASI_FD_READ
                            | LABEL_WASI_FD_WRITE_OBJECT
                            | LABEL_WASI_FD_CLOSE
                    )
        },
        |f| {
            f.direction(sender, file) && replies.contains(&f.logical_label)
                || f.direction(metadata, file)
                    && matches!(
                        f.logical_label,
                        LABEL_WASI_PATH_OPEN_RET
                            | LABEL_WASI_FD_READ_RET
                            | LABEL_WASI_FD_WRITE_OBJECT_RET
                            | LABEL_WASI_FD_CLOSE_RET
                    )
        },
    )
}

pub(crate) const CLOSE_OBJECT: &[u8] = &[protocol::LABEL_WASI_FD_CLOSE_OBJECT];
pub(crate) const CLOSE_OBJECT_REPLIES: &[u8] = &[
    protocol::LABEL_WASI_FD_CLOSE_OBJECT_RET,
    protocol::LABEL_WASI_FD_CLOSE_REJECTED,
];

pub(crate) fn same_path(bytes: &[u8], path: &str) -> bool {
    use hibana_wasip1_runtime::choreofs::{ChoreoFsObject, ChoreoFsObjectSet, FdSpec, ObjectId};
    let objects = ChoreoFsObjectSet::new([ChoreoFsObject::new(
        path.as_bytes(),
        ObjectId(0),
        FdSpec::new(0, 0),
    )]);
    objects.choreofs().resolve(bytes) == Some(ObjectId(0))
}

/// Validate the returned slice at this offset, including a short final read or EOF.
pub(crate) fn read_at(
    fd: u8,
    bytes: &[u8],
    offset: usize,
    (request, reply): (&Frame, &Frame),
) -> Result<usize> {
    request.validate::<protocol::FdReadReq>()?;
    reply.validate::<protocol::FdReadDoneRet>()?;
    let end = offset
        .saturating_add(usize::from(request.bytes[1]))
        .min(bytes.len());
    if request.bytes[0] != fd
        || reply.bytes[0] != fd
        || reply.bytes[1..3] != [0, 0]
        || bytes.get(offset..end) != Some(&reply.bytes[4..])
    {
        return Err("read fd or returned file contents differ".into());
    }
    Ok(end)
}

pub(crate) struct FileContents {
    fd: u8,
    pub(crate) bytes: Vec<u8>,
    pub(crate) offset: usize,
    flags: u16,
}

impl FileContents {
    pub(crate) fn new(fd: u8) -> Self {
        Self {
            fd,
            bytes: Vec::new(),
            offset: 0,
            flags: 0,
        }
    }

    pub(crate) fn observe(
        &mut self,
        request: &Frame,
        reply: &Frame,
        matches_path: impl FnOnce(&[u8]) -> bool,
    ) -> Result<()> {
        use protocol::*;
        match (request.logical_label, reply.logical_label) {
            (LABEL_WASI_PATH_OPEN, LABEL_WASI_PATH_OPEN_RET) => {
                self.open(request, reply, matches_path)
            }
            (LABEL_WASI_FD_READ, LABEL_WASI_FD_READ_RET) => {
                self.offset = read_at(self.fd, &self.bytes, self.offset, (request, reply))?;
                Ok(())
            }
            (LABEL_WASI_FD_WRITE_OBJECT, LABEL_WASI_FD_WRITE_OBJECT_RET) => {
                self.write(request, reply)
            }
            (LABEL_WASI_FD_CLOSE, LABEL_WASI_FD_CLOSE_RET) => self.close(request, reply),
            _ => Err("descriptor request and reply are different operations".into()),
        }
    }

    fn open(
        &mut self,
        request: &Frame,
        reply: &Frame,
        matches_path: impl FnOnce(&[u8]) -> bool,
    ) -> Result<()> {
        request.validate::<protocol::PathOpenReq>()?;
        reply.validate::<protocol::PathOpenedRet>()?;
        if reply.bytes[1..3] == [0, 0] {
            if reply.bytes[0] != self.fd
                || request.bytes[0] != 3
                || !matches_path(&request.bytes[14..])
            {
                return Err("successful open names a different file".into());
            }
            if u16::from_be_bytes(request.bytes[9..11].try_into()?) & 8 != 0 {
                self.bytes.clear();
            }
            self.flags = u16::from_be_bytes(request.bytes[11..13].try_into()?);
            self.offset = 0;
        }
        Ok(())
    }

    fn write(&mut self, request: &Frame, reply: &Frame) -> Result<()> {
        request.validate::<protocol::FdWriteObjectReq>()?;
        reply.validate::<protocol::FdWriteDoneRet>()?;
        let count = usize::from(reply.bytes[1]);
        let input = &request.bytes[2..];
        let errno = u16::from_be_bytes(reply.bytes[2..4].try_into()?);
        if request.bytes[0] != self.fd
            || reply.bytes[0] != self.fd
            || count > input.len()
            || (errno != 0 && count != 0)
        {
            return Err("write fd or accepted byte count differs".into());
        }
        if errno == 0 {
            let start = if self.flags & 1 != 0 {
                self.bytes.len()
            } else {
                self.offset
            };
            let end = start.checked_add(count).ok_or("file offset overflow")?;
            self.bytes.resize(self.bytes.len().max(end), 0);
            self.bytes[start..end].copy_from_slice(&input[..count]);
            self.offset = end;
        }
        Ok(())
    }

    pub(crate) fn close(&self, request: &Frame, reply: &Frame) -> Result<()> {
        use protocol::*;
        let errno = match (request.logical_label, reply.logical_label) {
            (LABEL_WASI_FD_CLOSE, LABEL_WASI_FD_CLOSE_RET) => {
                request.validate::<FdCloseReq>()?;
                reply.validate::<FdClosedRet>()?;
                0
            }
            (LABEL_WASI_FD_CLOSE_OBJECT, LABEL_WASI_FD_CLOSE_OBJECT_RET) => {
                request.validate::<FdCloseObjectReq>()?;
                reply.validate::<FdClosedRet>()?;
                0
            }
            (LABEL_WASI_FD_CLOSE_OBJECT, LABEL_WASI_FD_CLOSE_REJECTED) => {
                request.validate::<FdCloseObjectReq>()?;
                reply.validate::<FdCloseRejectedRet>()?;
                28
            }
            _ => return Err("close request and reply are different operations".into()),
        };
        if request.bytes != [self.fd] || reply.bytes != [self.fd, 0, errno] {
            return Err("close fd or result differs".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn frame(bytes: &[u8]) -> Frame<'static> {
        Frame {
            logical_label: 0,
            source: 0,
            target: 0,
            payload: crate::projection::ProjectedPayload::Wire(0),
            bytes: bytes.to_vec(),
            sent: 0,
            first_poll: 0,
            received: 0,
            receipt: &Value::Null,
        }
    }

    #[test]
    fn application_data_uses_projected_schema_and_direction_even_for_invalid_json() {
        use crate::projection::ProjectedPayload::{Endpoint, Wire};
        let edge = BTreeSet::from([(1, 2)]);
        let application = |f: &Frame| {
            application_message((f.source, f.target), f.logical_label, f.payload, &edge)
        };
        let mut f = frame(&[0xff]);
        f.source = 1;
        f.target = 2;
        let (open_label, open_schema) = PATH_OPEN;
        f.logical_label = open_label;
        f.payload = Wire(open_schema);
        assert!(!application(&f));
        f.payload = Wire(u32::SCHEMA_ID);
        assert!(application(&f));
        f.payload = Wire(open_schema);
        f.target = 3;
        assert!(application(&f));
        f.source = 2;
        f.target = 1;
        assert!(application(&f));
        let (reply, schema) = signature::<protocol::PathOpenRetMsg>();
        f.logical_label = reply;
        f.payload = Wire(schema);
        assert!(!application(&f));
        f.logical_label = 241;
        f.payload = Wire(i32::SCHEMA_ID);
        assert!(application(&f));
        f.source = 1;
        f.target = 2;
        assert!(!application(&f));
        f.payload = Endpoint(1);
        f.logical_label = 47;
        assert!(application(&f));
        f.source = 2;
        f.target = 3;
        assert!(!application(&f));
    }

    #[test]
    fn completed_shell_status_is_checked_on_its_projected_edge_only() -> Result<()> {
        use crate::projection::ProjectedPayload::Wire;
        let edges = BTreeSet::from([(1, 2)]);
        for label in [240, 241] {
            let mut status = frame(&[0, 0, 0, 1]);
            status.source = 1;
            status.target = 2;
            status.logical_label = label;
            status.payload = Wire(i32::SCHEMA_ID);
            let mut frames = BTreeMap::from([(8, status)]);
            assert!(check_results(&frames, &edges).is_err());
            check_results(&frames, &BTreeSet::from([(2, 1)]))?;
            let status = frames.get_mut(&8).unwrap();
            status.payload = Wire(u32::SCHEMA_ID);
            check_results(&frames, &edges)?;
            let status = frames.get_mut(&8).unwrap();
            status.payload = Wire(i32::SCHEMA_ID);
            status.bytes = vec![0; 3];
            assert!(check_results(&frames, &edges).is_err());
            frames.get_mut(&8).unwrap().bytes.push(0);
            check_results(&frames, &edges)?;
        }
        Ok(())
    }

    fn message<M: Message>(bytes: &[u8]) -> Frame<'static>
    where
        M::Payload: WirePayload,
    {
        Frame {
            logical_label: M::LOGICAL_LABEL,
            payload: crate::projection::ProjectedPayload::Wire(M::Payload::SCHEMA_ID),
            ..frame(bytes)
        }
    }

    #[test]
    fn close_checks_the_compiled_message_and_the_descriptor_result() -> Result<()> {
        use protocol::*;
        let file = FileContents::new(7);
        let request = message::<FdCloseObjectReqMsg>(&[7]);
        let mut rejected = message::<FdCloseRejectedRetMsg>(&[7, 0, 28]);
        file.close(&request, &rejected)?;
        file.close(&request, &message::<FdCloseObjectRetMsg>(&[7, 0, 0]))?;
        assert!(
            file.close(&request, &message::<FdCloseRetMsg>(&[7, 0, 0]))
                .is_err()
        );
        rejected.bytes[2] = 0;
        assert!(file.close(&request, &rejected).is_err());
        rejected.bytes[2] = 28;
        rejected.payload = crate::projection::ProjectedPayload::Endpoint(7);
        assert!(file.close(&request, &rejected).is_err());
        Ok(())
    }

    #[test]
    fn reconstruct_only_accepted_bytes_across_reopens() -> Result<()> {
        use protocol::*;
        let mut file = FileContents::new(7);
        let mut open = message::<PathOpenReqMsg>(&[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, b'x']);
        let opened = message::<PathOpenRetMsg>(&[7, 0, 0, 0]);
        let write = message::<FdWriteObjectReqMsg>(&[7, 3, b'a', b'b', b'c']);
        let one = message::<FdWriteObjectRetMsg>(&[7, 1, 0, 0]);
        file.open(&open, &opened, |p| p == b"x")?;
        file.write(&write, &one)?;
        assert_eq!(file.bytes, b"a");
        assert!(
            file.write(&write, &message::<FdWriteObjectRetMsg>(&[7, 4, 0, 0]))
                .is_err()
        );
        assert!(
            file.write(&write, &message::<FdWriteObjectRetMsg>(&[7, 1, 0, 28]))
                .is_err()
        );
        assert!(
            file.write(&write, &message::<FdWriteObjectRetMsg>(&[6, 0, 0, 0]))
                .is_err()
        );
        open.bytes[12] = 1; // append
        file.open(&open, &opened, |p| p == b"x")?;
        file.write(&write, &message::<FdWriteObjectRetMsg>(&[7, 2, 0, 0]))?;
        assert_eq!(file.bytes, b"aab");
        open.bytes[12] = 0;
        file.open(&open, &opened, |p| p == b"x")?;
        let read = message::<FdReadReqMsg>(&[7, 2]);
        assert!(
            file.observe(
                &read,
                &message::<FdReadRetMsg>(&[7, 0, 0, 2, b'a', b'b']),
                |_| false
            )
            .is_err()
        );
        file.observe(
            &read,
            &message::<FdReadRetMsg>(&[7, 0, 0, 2, b'a', b'a']),
            |_| false,
        )?;
        open.bytes[10] = 8; // truncate
        file.open(&open, &message::<PathOpenRetMsg>(&[0, 0, 2, 0]), |_| false)?;
        file.observe(&read, &message::<FdReadRetMsg>(&[7, 0, 0, 1, b'b']), |_| {
            false
        })?;
        assert!(file.open(&open, &opened, |p| p == b"y").is_err());
        file.open(&open, &opened, |p| p == b"x")?;
        file.observe(&read, &message::<FdReadRetMsg>(&[7, 0, 0, 0]), |_| false)?;
        assert!(
            file.close(
                &message::<FdCloseReqMsg>(&[7]),
                &message::<FdCloseRetMsg>(&[6, 0, 0])
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn next_receipt_uses_commit_position_and_consumes_each_frame_once() -> Result<()> {
        let observed = |label, commit| {
            let mut item = frame(b"null");
            item.logical_label = label;
            item.received = commit;
            item
        };
        let journal = crate::journal::Journal {
            rows: &[],
            projection: &Value::Null,
            execution: &Value::Null,
            participants: &[],
            contracts: Default::default(),
            calls: Default::default(),
            scored_events: &[],
            simulator_complete: false,
            frames: BTreeMap::from([
                (2, observed(7, 9)),
                (8, observed(7, 4)),
                (1, observed(6, 3)),
            ]),
        };
        // An old answer already in transit is not a reply to a later effect.
        let mut submissions = crate::journal::submission::EffectFrames::new(&journal);
        let call = crate::journal::Call {
            agent: "author",
            tool: "write",
            emitted: 0,
            started: (0, 0.0),
            ended: (1, 1.0),
            result: (2, &Value::Null),
            arguments: &Value::Null,
        };
        assert!(submissions.reply((0, 0, 6), &call).is_err());
        assert_eq!(submissions.take((0, 0, 6), |_| true)?.received, 3);
        let mut used = Default::default();
        let edge = (0, 0, &[7_u64][..]);
        let label = |f: &Frame| f.logical_label == 7;
        assert!(journal.take_receive(edge, None, 0..4, &mut used).is_err());
        assert_eq!(
            journal
                .take_receive(edge, None, 4..10, &mut used)
                .unwrap()
                .0,
            8
        );
        assert!(journal.take_receive(edge, None, 4..9, &mut used).is_err());
        // The selector requiring uniqueness in the entire journal still sees two.
        use crate::journal::ReceiptTime::ReceivedBefore;
        assert!(
            ReceivedBefore(5)
                .check_only(journal.edge(0, 0, 7), &mut used, &Value::Null)
                .is_err()
        );
        assert!(
            ReceivedBefore(3)
                .check_only(journal.edge(0, 0, 6), &mut used, &Value::Null)
                .is_err()
        );
        assert!(
            ReceivedBefore(4)
                .check_only(journal.edge(0, 0, 6), &mut used, &Value::Null)
                .is_ok()
        );
        assert!(
            ReceivedBefore(4)
                .check_only(journal.edge(0, 0, 6), &mut used, &Value::Null)
                .is_err()
        );
        assert!(
            journal
                .take_receive(edge, Some(5), 4..10, &mut used)
                .is_err()
        );
        let mut unmatched = used.clone();
        assert_eq!(
            crate::journal::take_unmatched(&journal.frames, &mut unmatched, label)
                .unwrap()
                .received,
            9
        );
        assert!(crate::journal::take_unmatched(&journal.frames, &mut unmatched, label).is_err());
        assert_eq!(
            journal
                .take_receive(edge, None, 4..10, &mut used)
                .unwrap()
                .0,
            2
        );
        assert!(journal.take_receive(edge, None, 0..10, &mut used).is_err());
        Ok(())
    }

    #[test]
    fn file_pairs_follow_receive_order_and_require_both_sides() -> Result<()> {
        let mut frames = BTreeMap::new();
        for (id, label, received) in [(1, 0, 7), (2, 1, 10), (3, 0, 2), (4, 1, 5)] {
            let mut observed = frame(&[]);
            observed.logical_label = label;
            observed.received = received;
            frames.insert(id, observed);
        }
        let request = |f: &Frame| f.logical_label == 0;
        let reply = |f: &Frame| f.logical_label == 1;
        let ids: Vec<_> = exchanges(&frames, request, reply)?
            .map(|((req, _), (ret, _))| (req, ret))
            .collect();
        assert_eq!(ids, [(3, 4), (1, 2)]);
        assert!(exchanges(&frames, request, request).is_err());
        frames.remove(&2);
        assert!(exchanges(&frames, request, reply).is_err());
        Ok(())
    }
}
