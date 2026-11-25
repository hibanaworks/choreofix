//! Physical workstation and pooled tool custody for 11H.
use super::global::*;
use crate::shell::global::{FileExit, Loan};
use crate::shell::imp::file_data::FileData;
use hibana::{Endpoint, g, runtime::program::Projectable};
use hibana_wasip1_runtime::{
    choreofs::{ChoreoFsObjectSet, ChoreoFsRequest},
    protocol,
};

pub(super) const MACHINE_1: u8 = 24;
pub(super) const MACHINE_2: u8 = 25;
pub(super) const MACHINE_3: u8 = 26;
pub(super) const MACHINE_4: u8 = 27;
pub(super) const DRIVE_A: u8 = 28;
pub(super) const DRIVE_B: u8 = 29;
pub(super) const DRIVE_C: u8 = 30;
pub(super) const DRIVE_D: u8 = 31;
pub(super) const PORT_A: u8 = 32;
pub(super) const PORT_B: u8 = 33;
pub(super) const PORT_C: u8 = 34;
pub(super) const PORT_D: u8 = 35;
pub(super) const TOOL_1: u8 = 36;
pub(super) const TOOL_2: u8 = 37;
pub(super) const TOOL_3: u8 = 38;
pub(super) const CABINET: u8 = 39;
pub(super) const DESK: u8 = 40;
pub(super) const DEPOT: u8 = 41;

pub(super) type Run<'a, const LABEL: u8, const WORKER: u8> = g::Msg<LABEL, Job<'a, WORKER>>;
pub(super) type Part<'a, const LABEL: u8> = g::Msg<LABEL, &'a [u8]>;
pub(super) type Shutdown<const STATION: u8> = g::Msg<STATION, i32>;
pub(super) type MachineIdle<const MACHINE: u8> = g::Msg<MACHINE, i32>;
pub(super) type DeskStop = g::Msg<DESK, i32>;
pub(super) type DriveStop<const DRIVE: u8> = g::Msg<DRIVE, i32>;
pub(super) type ToolNeeded<const ID: u8> = g::Msg<ID, ()>;
pub(super) type Grant<'r, const TOOL: u8, const TAG: u8> = g::Msg<TAG, Endpoint<'r, TOOL>>;
pub(super) const fn grant(tool: u8, worker: u8) -> u8 {
    100 + (tool - TOOL_1) * 4 + (worker - WORKER_A) / 4
}

fn cut<const MACHINE: u8, const DRIVE: u8, const WORKER: u8, const ID: u8>() -> impl Projectable {
    g::seq(
        g::send::<MACHINE, DRIVE, Run<ID, WORKER>>(),
        g::seq(
            g::send::<MACHINE, DESK, ToolNeeded<ID>>(),
            g::send::<DRIVE, MACHINE, Part<ID>>(),
        ),
    )
}

fn workstation<const MACHINE: u8, const STATION: u8>(jobs: impl Projectable) -> impl Projectable {
    use super::inspection::{BENCH, CutResult, Recorded};
    let deposited = g::seq(
        jobs,
        g::seq(
            g::send::<MACHINE, BENCH, CutResult<MACHINE>>(),
            g::send::<BENCH, MACHINE, Recorded<MACHINE>>(),
        ),
    );
    let stop = g::seq(
        g::send::<MACHINE, BENCH, MachineIdle<STATION>>(),
        g::send::<BENCH, DEPOT, MachineIdle<MACHINE>>(),
    );
    g::seq(
        g::send::<DEPOT, STATION, Loan<MACHINE>>(),
        g::seq(
            g::route(g::seq(deposited.roll(), stop), stop),
            g::send::<STATION, DEPOT, Returned<MACHINE>>(),
        ),
    )
}

fn use_tool<const TOOL: u8, const PORT: u8, const WORKER: u8, const TAG: u8>() -> impl Projectable {
    g::seq(
        g::send::<CABINET, PORT, Grant<TOOL, TAG>>(),
        g::seq(
            g::send::<TOOL, PORT, Run<TOOL, WORKER>>(),
            g::seq(
                g::send::<PORT, TOOL, Part<TOOL>>(),
                g::send::<PORT, CABINET, Returned<TOOL>>(),
            ),
        ),
    )
}
fn tool_slot<const TOOL: u8, const A: u8, const B: u8, const C: u8, const D: u8>()
-> impl Projectable {
    let use_one = g::route(
        g::route(
            use_tool::<TOOL, PORT_A, WORKER_A, A>(),
            use_tool::<TOOL, PORT_B, WORKER_B, B>(),
        ),
        g::route(
            use_tool::<TOOL, PORT_C, WORKER_C, C>(),
            use_tool::<TOOL, PORT_D, WORKER_D, D>(),
        ),
    );
    let retire = g::send::<CABINET, DEPOT, Returned<TOOL>>();
    g::seq(
        g::send::<DEPOT, CABINET, Returned<TOOL>>(),
        g::route(g::seq(use_one.roll(), retire), retire),
    )
}

pub(super) fn equipment() -> impl Projectable {
    let s1 = workstation::<MACHINE_1, STATION_1>(g::route(
        cut::<MACHINE_1, DRIVE_A, WORKER_A, A_AT_1>(),
        g::route(
            cut::<MACHINE_1, DRIVE_C, WORKER_C, C_AT_1>(),
            cut::<MACHINE_1, DRIVE_D, WORKER_D, D_AT_1>(),
        ),
    ));
    let s2 = workstation::<MACHINE_2, STATION_2>(g::route(
        cut::<MACHINE_2, DRIVE_A, WORKER_A, A_AT_2>(),
        g::route(
            cut::<MACHINE_2, DRIVE_B, WORKER_B, B_AT_2>(),
            cut::<MACHINE_2, DRIVE_D, WORKER_D, D_AT_2>(),
        ),
    ));
    let s3 = workstation::<MACHINE_3, STATION_3>(g::route(
        cut::<MACHINE_3, DRIVE_A, WORKER_A, A_AT_3>(),
        g::route(
            cut::<MACHINE_3, DRIVE_B, WORKER_B, B_AT_3>(),
            cut::<MACHINE_3, DRIVE_C, WORKER_C, C_AT_3>(),
        ),
    ));
    let s4 = workstation::<MACHINE_4, STATION_4>(g::route(
        cut::<MACHINE_4, DRIVE_B, WORKER_B, B_AT_4>(),
        g::route(
            cut::<MACHINE_4, DRIVE_C, WORKER_C, C_AT_4>(),
            cut::<MACHINE_4, DRIVE_D, WORKER_D, D_AT_4>(),
        ),
    ));
    let machines = g::par(g::par(s1, s2), g::par(s3, s4));
    let tools = g::par(
        tool_slot::<
            TOOL_1,
            { grant(TOOL_1, WORKER_A) },
            { grant(TOOL_1, WORKER_B) },
            { grant(TOOL_1, WORKER_C) },
            { grant(TOOL_1, WORKER_D) },
        >(),
        g::par(
            tool_slot::<
                TOOL_2,
                { grant(TOOL_2, WORKER_A) },
                { grant(TOOL_2, WORKER_B) },
                { grant(TOOL_2, WORKER_C) },
                { grant(TOOL_2, WORKER_D) },
            >(),
            tool_slot::<
                TOOL_3,
                { grant(TOOL_3, WORKER_A) },
                { grant(TOOL_3, WORKER_B) },
                { grant(TOOL_3, WORKER_C) },
                { grant(TOOL_3, WORKER_D) },
            >(),
        ),
    );
    let retired_machines = g::seq(machines, g::send::<DEPOT, DESK, DeskStop>());
    g::par(retired_machines, tools)
}
pub(super) fn retire_drives() -> impl Projectable {
    g::par(
        g::par(
            g::send::<DEPOT, DRIVE_A, DriveStop<DRIVE_A>>(),
            g::send::<DEPOT, DRIVE_B, DriveStop<DRIVE_B>>(),
        ),
        g::par(
            g::send::<DEPOT, DRIVE_C, DriveStop<DRIVE_C>>(),
            g::send::<DEPOT, DRIVE_D, DriveStop<DRIVE_D>>(),
        ),
    )
}
use crate::shell::{
    ShellError, ShellResult,
    imp::service::{ResourceEffects, ResourceReceipt},
};
use hibana::g::Message;

enum Tool<'r> {
    First(Endpoint<'r, TOOL_1>),
    Second(Endpoint<'r, TOOL_2>),
    Third(Endpoint<'r, TOOL_3>),
}

#[hibana_runtime::scope]
pub(super) async fn tool_cabinet(
    mut desk: Endpoint<DESK>,
    mut cabinet: Endpoint<CABINET>,
) -> ShellResult<()> {
    let [mut first, mut second, mut third] = cabinet.par()?;
    loop {
        let next = desk.offer().await?;
        let worker = match next.label() {
            A_AT_1 => {
                next.recv::<ToolNeeded<A_AT_1>>().await?;
                WORKER_A
            }
            C_AT_1 => {
                next.recv::<ToolNeeded<C_AT_1>>().await?;
                WORKER_C
            }
            D_AT_1 => {
                next.recv::<ToolNeeded<D_AT_1>>().await?;
                WORKER_D
            }
            A_AT_2 => {
                next.recv::<ToolNeeded<A_AT_2>>().await?;
                WORKER_A
            }
            B_AT_2 => {
                next.recv::<ToolNeeded<B_AT_2>>().await?;
                WORKER_B
            }
            D_AT_2 => {
                next.recv::<ToolNeeded<D_AT_2>>().await?;
                WORKER_D
            }
            A_AT_3 => {
                next.recv::<ToolNeeded<A_AT_3>>().await?;
                WORKER_A
            }
            B_AT_3 => {
                next.recv::<ToolNeeded<B_AT_3>>().await?;
                WORKER_B
            }
            C_AT_3 => {
                next.recv::<ToolNeeded<C_AT_3>>().await?;
                WORKER_C
            }
            B_AT_4 => {
                next.recv::<ToolNeeded<B_AT_4>>().await?;
                WORKER_B
            }
            C_AT_4 => {
                next.recv::<ToolNeeded<C_AT_4>>().await?;
                WORKER_C
            }
            D_AT_4 => {
                next.recv::<ToolNeeded<D_AT_4>>().await?;
                WORKER_D
            }
            DeskStop::LOGICAL_LABEL => {
                next.recv::<DeskStop>().await?;
                break;
            }
            label => {
                return Err(ShellError::message(format!(
                    "unexpected tool request {label}"
                )));
            }
        };
        let tool = hibana_runtime::race(
            async { Ok::<_, ShellError>(Tool::First(first.recv::<Returned<TOOL_1>>().await?)) },
            hibana_runtime::race(
                async { Ok(Tool::Second(second.recv::<Returned<TOOL_2>>().await?)) },
                async { Ok(Tool::Third(third.recv::<Returned<TOOL_3>>().await?)) },
            ),
        )
        .await?;
        match (tool, worker) {
            (Tool::First(tool), WORKER_A) => {
                first
                    .send::<Grant<TOOL_1, { grant(TOOL_1, WORKER_A) }>>(tool)
                    .await?
            }
            (Tool::First(tool), WORKER_B) => {
                first
                    .send::<Grant<TOOL_1, { grant(TOOL_1, WORKER_B) }>>(tool)
                    .await?
            }
            (Tool::First(tool), WORKER_C) => {
                first
                    .send::<Grant<TOOL_1, { grant(TOOL_1, WORKER_C) }>>(tool)
                    .await?
            }
            (Tool::First(tool), WORKER_D) => {
                first
                    .send::<Grant<TOOL_1, { grant(TOOL_1, WORKER_D) }>>(tool)
                    .await?
            }
            (Tool::Second(tool), WORKER_A) => {
                second
                    .send::<Grant<TOOL_2, { grant(TOOL_2, WORKER_A) }>>(tool)
                    .await?
            }
            (Tool::Second(tool), WORKER_B) => {
                second
                    .send::<Grant<TOOL_2, { grant(TOOL_2, WORKER_B) }>>(tool)
                    .await?
            }
            (Tool::Second(tool), WORKER_C) => {
                second
                    .send::<Grant<TOOL_2, { grant(TOOL_2, WORKER_C) }>>(tool)
                    .await?
            }
            (Tool::Second(tool), WORKER_D) => {
                second
                    .send::<Grant<TOOL_2, { grant(TOOL_2, WORKER_D) }>>(tool)
                    .await?
            }
            (Tool::Third(tool), WORKER_A) => {
                third
                    .send::<Grant<TOOL_3, { grant(TOOL_3, WORKER_A) }>>(tool)
                    .await?
            }
            (Tool::Third(tool), WORKER_B) => {
                third
                    .send::<Grant<TOOL_3, { grant(TOOL_3, WORKER_B) }>>(tool)
                    .await?
            }
            (Tool::Third(tool), WORKER_C) => {
                third
                    .send::<Grant<TOOL_3, { grant(TOOL_3, WORKER_C) }>>(tool)
                    .await?
            }
            (Tool::Third(tool), WORKER_D) => {
                third
                    .send::<Grant<TOOL_3, { grant(TOOL_3, WORKER_D) }>>(tool)
                    .await?
            }
            _ => unreachable!(),
        }
    }
    async {
        let tool = first.recv::<Returned<TOOL_1>>().await?;
        first.send::<Returned<TOOL_1>>(tool).await?;
    };
    async {
        let tool = second.recv::<Returned<TOOL_2>>().await?;
        second.send::<Returned<TOOL_2>>(tool).await?;
    };
    async {
        let tool = third.recv::<Returned<TOOL_3>>().await?;
        third.send::<Returned<TOOL_3>>(tool).await?;
    };
    Ok(())
}

fn quality_bytes(
    specimens: &std::collections::BTreeMap<String, (u64, Option<serde_json::Value>)>,
) -> ShellResult<Vec<u8>> {
    let rows = specimens
        .iter()
        .map(|(job, (part, measurement))| {
            (
                job.clone(),
                serde_json::json!({"part":part,"inspection":measurement}),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    serde_json::to_vec(&rows).map_err(|err| ShellError::message(err.to_string()))
}

/// The physical cut consumes a machine receive and a receive from a borrowed tool.
pub(super) async fn drive<
    'r,
    const WORKER: u8,
    const DRIVE: u8,
    const PORT: u8,
    const FIRST: u8,
    const SECOND: u8,
    const FIXED: u8,
    const T1: u8,
    const T2: u8,
    const T3: u8,
    const PK: u8,
    const PACK_END: u8,
>(
    mut drive: Endpoint<'r, DRIVE>,
    mut port: Endpoint<'r, PORT>,
    effects: &impl ResourceEffects<2>,
) -> ShellResult<()> {
    // This receiver owns the actual current specimens for its worker. A new cut
    // replaces the specimen and its measurement together.
    let mut specimens =
        std::collections::BTreeMap::<String, (u64, Option<serde_json::Value>)>::new();
    let descriptors = worker_files::<FIRST, SECOND, FIXED>(b"{}");
    let mut data = descriptors.map(FileData::new);
    let mut opened = Vec::new();
    let mut quality_offset = 0;
    loop {
        let next = drive.offer().await?;
        let id = next.label();
        let machine = match id {
            protocol::LABEL_WASI_PATH_OPEN => {
                let request = next.recv::<protocol::PathOpenReqMsg>().await?;
                let files = ChoreoFsObjectSet::new(descriptors);
                let open = protocol::PathOpenReq::request(&request).0;
                let path = open.path();
                let object = files
                    .choreofs()
                    .resolve(path.strip_prefix(b"/").unwrap_or(path));
                let reply = if let Some(index) = descriptors[..4]
                    .iter()
                    .position(|file| Some(file.object()) == object)
                {
                    data[index].open(request)
                } else if open.preopen_fd() != 3 {
                    protocol::PathOpenedRet(protocol::PathOpened::new(0, 8))
                } else {
                    let opened_file = files.choreofs().path_open(request);
                    if opened_file.fd().is_some() {
                        opened = quality_bytes(&specimens)?;
                        quality_offset = 0;
                    }
                    opened_file.opened_ret()
                };
                drive.send::<protocol::PathOpenRetMsg>(&reply).await?;
                continue;
            }
            protocol::LABEL_WASI_FD_READ => {
                let request = next.recv::<protocol::FdReadReqMsg>().await?;
                let files =
                    ChoreoFsObjectSet::new([worker_files::<FIRST, SECOND, FIXED>(&opened)[4]]);
                let (reply, offset) = files
                    .choreofs()
                    .fd_read(request)
                    .read_from(quality_offset)?;
                quality_offset = offset;
                drive.send::<protocol::FdReadRetMsg>(&reply).await?;
                continue;
            }
            protocol::LABEL_WASI_FD_WRITE_OBJECT => {
                let request = next.recv::<protocol::FdWriteObjectReqMsg>().await?;
                let fd = protocol::FdWriteObjectReq::request(&request).0.fd();
                let reply = if let Some(index) = descriptors[..4]
                    .iter()
                    .position(|object| object.fd().fd() == fd)
                {
                    data[index].write(request)?
                } else {
                    ChoreoFsObjectSet::new(descriptors)
                        .choreofs()
                        .fd_write(request)
                        .written()
                };
                drive.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
                continue;
            }
            protocol::LABEL_WASI_FD_FDSTAT_GET => {
                let request = next.recv::<protocol::FdFdstatGetReqMsg>().await?;
                let reply = ChoreoFsObjectSet::new(descriptors)
                    .choreofs()
                    .fd_fdstat_get(request);
                drive.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
                continue;
            }
            protocol::LABEL_WASI_FD_FILESTAT_GET | protocol::LABEL_WASI_PATH_FILESTAT_GET => {
                let latest;
                let quality = if id == protocol::LABEL_WASI_PATH_FILESTAT_GET {
                    latest = quality_bytes(&specimens)?;
                    &latest
                } else {
                    &opened
                };
                let files = worker_files::<FIRST, SECOND, FIXED>(quality);
                let material = core::array::from_fn::<_, 5, _>(|i| {
                    if i == 4 {
                        files[i]
                    } else {
                        hibana_wasip1_runtime::choreofs::ChoreoFsObject::read_write(
                            files[i].path(),
                            files[i].object(),
                            files[i].fd(),
                            &data[i].bytes,
                            protocol::FdBinding {
                                read: Some(protocol::FdReadRow::Base),
                                write: Some(protocol::FdWriteRow::Object),
                                readdir: None,
                            },
                        )
                    }
                });
                let files = ChoreoFsObjectSet::new(material);
                if id == protocol::LABEL_WASI_PATH_FILESTAT_GET {
                    let request = next.recv::<protocol::PathFilestatGetReqMsg>().await?;
                    let reply = files.choreofs().path_filestat_get(request);
                    drive
                        .send::<protocol::PathFilestatGetRetMsg>(&reply)
                        .await?;
                } else {
                    let request = next.recv::<protocol::FdFilestatGetReqMsg>().await?;
                    let reply = files.choreofs().fd_filestat_get(request);
                    drive.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
                }
                continue;
            }
            protocol::LABEL_WASI_FD_PRESTAT_GET => {
                let request = next.recv::<protocol::FdPrestatGetReqMsg>().await?;
                let reply = protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(
                    request.0.fd(),
                    0,
                    8,
                ));
                drive.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
                continue;
            }
            protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                let request = next.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
                let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                    request.0.fd(),
                    b"",
                    8,
                )?);
                drive
                    .send::<protocol::FdPrestatDirNameRetMsg>(&reply)
                    .await?;
                continue;
            }
            protocol::LABEL_WASI_FD_CLOSE => {
                let request = next.recv::<protocol::FdCloseReqMsg>().await?;
                let reply = ChoreoFsObjectSet::new(descriptors)
                    .choreofs()
                    .fd_close(request);
                drive.send::<protocol::FdCloseRetMsg>(&reply).await?;
                continue;
            }
            FileExit::LOGICAL_LABEL => {
                let status = next.recv::<FileExit>().await?;
                if status != 0 {
                    return Err(ShellError::message(format!("worker exited with {status}")));
                }
                continue;
            }
            n if n == PK => {
                let received = next.recv::<super::packing::Pack<PK, WORKER>>().await?;
                let goods=super::inspection::Sample::<WORKER>::JOBS.map(|job|{
                    let (part,measurement)=specimens.get(job)?;
                    let approved=measurement.as_ref().filter(|r|r["success"]==true)?;
                    Some(serde_json::json!({"job_id":job,"part":part,"inspection":approved["data"]["receipt"]}))
                });
                let result = if let [Some(first), Some(second)] = goods {
                    let result = effects.apply(received).await?;
                    if result["success"] != true
                        || result["data"]["status"] != "packaged"
                        || result["data"]["agent"] != "PACKAGER"
                        || result["data"]["batch_id"] != super::packing::Batch::<WORKER>::NAME
                        || result["data"]["goods"] != serde_json::json!([first, second])
                        || !result["data"]["receipt"].is_u64()
                    {
                        return Err(ShellError::message(
                            "packaged goods differ from the two inspected specimens",
                        ));
                    }
                    result
                } else {
                    serde_json::json!({"success":false,"data":{"status":"uninspected_or_missing_goods","batch_id":super::packing::Batch::<WORKER>::NAME}})
                };
                drive.send::<Accepted<PK>>(&()).await?;
                let bytes = result.to_string().into_bytes();
                drive.send::<Part<PK>>(&bytes.as_slice()).await?;
                continue;
            }
            n if n == PACK_END => {
                next.recv::<super::packing::Closed<PACK_END>>().await?;
                continue;
            }
            n if n == WORKER => {
                let received = next.recv::<super::inspection::Check<WORKER>>().await?;
                let arguments: serde_json::Value = serde_json::from_slice(received.as_bytes())
                    .map_err(|e| ShellError::message(e.to_string()))?;
                let job = arguments["job_id"]
                    .as_str()
                    .ok_or_else(|| ShellError::message("missing inspection job"))?;
                let result = match specimens.get_mut(job) {
                    None => {
                        serde_json::json!({"success":false,"data":{"status":"no_finished_part"}})
                    }
                    Some((part, Some(measurement))) if measurement["success"] == false => {
                        serde_json::json!({"success":false,"data":{"status":"rework_required","part":part}})
                    }
                    Some((part, measurement)) => {
                        let result = effects.apply(received).await?;
                        if result["data"]["part"].as_u64() != Some(*part)
                            || result["data"]["job_id"] != job
                            || result["data"]["agent"] != "INSPECTOR"
                            || result["data"]["receipt"].as_u64().is_none()
                            || !matches!(
                                (
                                    result["success"].as_bool(),
                                    result["data"]["status"].as_str()
                                ),
                                (Some(true), Some("inspected"))
                                    | (Some(false), Some("failed_inspection"))
                            )
                        {
                            return Err(ShellError::message(
                                "quality result does not identify the current specimen",
                            ));
                        }
                        *measurement = Some(result.clone());
                        result
                    }
                };
                drive.send::<Accepted<WORKER>>(&()).await?;
                let bytes = result.to_string().into_bytes();
                drive.send::<Part<WORKER>>(&bytes.as_slice()).await?;
                continue;
            }
            n if n == PORT => {
                next.recv::<super::inspection::InspectionClosed<PORT>>()
                    .await?;
                continue;
            }
            n if n == FIRST => ResourceReceipt::retain(next.recv::<Run<FIRST, WORKER>>().await?),
            n if n == SECOND => ResourceReceipt::retain(next.recv::<Run<SECOND, WORKER>>().await?),
            n if n == FIXED => ResourceReceipt::retain(next.recv::<Run<FIXED, WORKER>>().await?),
            n if n == DRIVE => {
                next.recv::<DriveStop<DRIVE>>().await?;
                return Ok(());
            }
            _ => return Err(ShellError::message(format!("unexpected machine cut {id}"))),
        };
        let arguments = machine.as_bytes().to_vec();
        let next = port.offer().await?;
        let part = match next.label() {
            n if n == T1 => {
                let mut tool = next.recv::<Grant<TOOL_1, T1>>().await?;
                tool.send::<Run<TOOL_1, WORKER>>(&Job(&arguments)).await?;
                let tool_request = port.recv::<Run<TOOL_1, WORKER>>().await?;
                let result = effects
                    .apply_resources([machine, tool_request.into()])
                    .await?;
                let bytes = result.to_string().into_bytes();
                port.send::<Part<TOOL_1>>(&bytes.as_slice()).await?;
                let part = tool.recv::<Part<TOOL_1>>().await?.to_vec();
                port.send::<Returned<TOOL_1>>(tool).await?;
                part
            }
            n if n == T2 => {
                let mut tool = next.recv::<Grant<TOOL_2, T2>>().await?;
                tool.send::<Run<TOOL_2, WORKER>>(&Job(&arguments)).await?;
                let tool_request = port.recv::<Run<TOOL_2, WORKER>>().await?;
                let result = effects
                    .apply_resources([machine, tool_request.into()])
                    .await?;
                let bytes = result.to_string().into_bytes();
                port.send::<Part<TOOL_2>>(&bytes.as_slice()).await?;
                let part = tool.recv::<Part<TOOL_2>>().await?.to_vec();
                port.send::<Returned<TOOL_2>>(tool).await?;
                part
            }
            n if n == T3 => {
                let mut tool = next.recv::<Grant<TOOL_3, T3>>().await?;
                tool.send::<Run<TOOL_3, WORKER>>(&Job(&arguments)).await?;
                let tool_request = port.recv::<Run<TOOL_3, WORKER>>().await?;
                let result = effects
                    .apply_resources([machine, tool_request.into()])
                    .await?;
                let bytes = result.to_string().into_bytes();
                port.send::<Part<TOOL_3>>(&bytes.as_slice()).await?;
                let part = tool.recv::<Part<TOOL_3>>().await?.to_vec();
                port.send::<Returned<TOOL_3>>(tool).await?;
                part
            }
            label => return Err(ShellError::message(format!("unexpected tool loan {label}"))),
        };
        let report: serde_json::Value =
            serde_json::from_slice(&part).map_err(|e| ShellError::message(e.to_string()))?;
        if report["success"] == true {
            let job = report["data"]["job_id"]
                .as_str()
                .ok_or_else(|| ShellError::message("missing manufactured job"))?;
            let number = report["data"]["receipt"]
                .as_u64()
                .ok_or_else(|| ShellError::message("missing manufactured part receipt"))?;
            specimens.insert(job.to_owned(), (number, None));
        }
        match id {
            n if n == FIRST => drive.send::<Part<FIRST>>(&part.as_slice()).await?,
            n if n == SECOND => drive.send::<Part<SECOND>>(&part.as_slice()).await?,
            _ => drive.send::<Part<FIXED>>(&part.as_slice()).await?,
        }
    }
}
