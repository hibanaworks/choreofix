//! Preparation counter in the 12H multi-step kitchen.
use super::global::{A, A_IO, A_VM, B, B_IO, B_VM, C, C_IO, C_VM, object};
use super::imp::{CHEFS, DISHES, INGREDIENTS};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, Loan, file_metadata, private_io},
    imp::{
        bus::Bus,
        file_data::FileData,
        private_fs::PrivateFs,
        service::{ReceivedEffects, SimulatorOperation},
    },
    localside::private_io as terminal,
};
use hibana::{
    Endpoint,
    g::{self, Message},
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
        wire::{CodecError, Payload, ReceivedPayload, WireEncode, WirePayload},
    },
};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage, choreofs::ChoreoFsObject,
    protocol,
};
use serde_json::{Value, json};

const SESSION: u32 = 122;
const RACK: u8 = 11;
const PREP_STATION: u8 = 12;
const PREPARATION: u8 = 13;
const FILE_A: u8 = 16;
const FILE_B: u8 = 17;
const FILE_C: u8 = 18;
const DATA_A: u8 = 48;
const DATA_B: u8 = 49;
const DATA_C: u8 = 50;
const FILE: ChoreoFsObject<'static> = object(b"service/prep_mise_en_place", 4);

struct MiseEnPlace<'a, const CHEF: u8, const SUBMISSION: bool = false>(&'a [u8]);

impl<const CHEF: u8, const SUBMISSION: bool> WireEncode for MiseEnPlace<'_, CHEF, SUBMISSION> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(output)
    }
}

impl<const CHEF: u8, const SUBMISSION: bool> WirePayload for MiseEnPlace<'_, CHEF, SUBMISSION> {
    const SCHEMA_ID: u32 = 0xac12_2000 | ((SUBMISSION as u32) << 8) | CHEF as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;

    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let chef = usize::from(CHEF);
        let target = value
            .get("dish")
            .and_then(Value::as_str)
            .ok_or(CodecError::Malformed)?;
        if value.as_object().is_some_and(|v| v.len() == 1)
            && (DISHES.get(chef) == Some(&target) || INGREDIENTS.get(chef) == Some(&target))
        {
            Ok(())
        } else {
            Err(CodecError::Malformed)
        }
    }

    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl<const CHEF: u8> SimulatorOperation for MiseEnPlace<'_, CHEF> {
    const RPC: (&'static str, &'static str) = (CHEFS[CHEF as usize], "prep_mise_en_place");
}

type Order<'a, const CHEF: u8> = g::Msg<CHEF, MiseEnPlace<'a, CHEF, true>>;
type Prepare<'a, const CHEF: u8> = g::Msg<59, MiseEnPlace<'a, CHEF>>;
type Counter<'r> = g::Msg<55, Endpoint<'r, PREP_STATION>>;
type Prepared<'a> = g::Msg<60, &'a [u8]>;
type Stored = g::Msg<61, ()>;

fn prepare<const CHEF: u8, const OBJECT: u8, const DATA: u8>() -> impl Projectable + Copy {
    g::seq(
        g::send::<OBJECT, PREPARATION, Order<CHEF>>(),
        g::seq(
            g::send::<RACK, PREPARATION, Counter>(),
            g::seq(
                g::send::<PREP_STATION, DATA, Prepare<CHEF>>(),
                g::seq(
                    g::send::<DATA, PREPARATION, Prepared>(),
                    g::par(
                        g::send::<PREPARATION, RACK, Loan<PREP_STATION>>(),
                        g::send::<DATA, OBJECT, Stored>(),
                    ),
                ),
            ),
        ),
    )
}

fn mount<const VM: u8, const OBJECT: u8, const DATA: u8>() -> impl Projectable {
    g::seq(
        g::send::<VM, RACK, Loan<OBJECT>>(),
        g::send::<VM, RACK, Loan<DATA>>(),
    )
}

fn access<const VM: u8, const IO: u8, const OBJECT: u8, const DATA: u8>() -> impl Projectable + Copy
{
    g::par(
        g::seq(private_io::<VM, IO>(), g::send::<VM, IO, Exit>()),
        g::route(
            file_metadata::<OBJECT, DATA>(),
            g::seq(
                g::send::<OBJECT, DATA, protocol::FdReadReqMsg>(),
                g::send::<DATA, OBJECT, protocol::FdReadRetMsg>(),
            ),
        )
        .roll(),
    )
}
fn source() -> impl Projectable + Copy {
    let mounts = g::par(
        mount::<A_VM, FILE_A, DATA_A>(),
        g::par(
            mount::<B_VM, FILE_B, DATA_B>(),
            mount::<C_VM, FILE_C, DATA_C>(),
        ),
    );
    let orders = g::route(
        prepare::<A, FILE_A, DATA_A>(),
        g::route(
            prepare::<B, FILE_B, DATA_B>(),
            prepare::<C, FILE_C, DATA_C>(),
        ),
    );
    let close = g::seq(
        g::par(
            g::send::<FILE_A, DATA_A, FileExit>(),
            g::par(
                g::send::<FILE_B, DATA_B, FileExit>(),
                g::send::<FILE_C, DATA_C, FileExit>(),
            ),
        ),
        g::send::<RACK, PREPARATION, Loan<PREP_STATION>>(),
    );
    g::seq(
        g::par(mounts, g::send::<PREPARATION, RACK, Loan<PREP_STATION>>()),
        g::par(
            g::route(g::seq(orders.roll(), close), close),
            g::par(
                access::<A_VM, A_IO, FILE_A, DATA_A>(),
                g::par(
                    access::<B_VM, B_IO, FILE_B, DATA_B>(),
                    access::<C_VM, C_IO, FILE_C, DATA_C>(),
                ),
            ),
        ),
    )
}

async fn materials<const CHEF: u8, const DATA: u8>(
    mut data: Endpoint<'_, DATA>,
    effects: &impl ReceivedEffects,
) -> ShellResult<()> {
    let mut file = FileData::new(FILE);
    loop {
        let next = data.offer().await?;
        match next.label() {
            Prepare::<CHEF>::LOGICAL_LABEL => {
                let reply = effects.apply(next.recv::<Prepare<CHEF>>().await?).await?;
                file.replace(reply)?;
                data.send::<Prepared>(&file.bytes.as_slice()).await?;
                data.send::<Stored>(&()).await?;
            }
            protocol::LABEL_WASI_PATH_OPEN => {
                let response = file.open(next.recv::<protocol::PathOpenReqMsg>().await?);
                data.send::<protocol::PathOpenRetMsg>(&response).await?;
            }
            protocol::LABEL_WASI_FD_READ => {
                let response = file.read(next.recv::<protocol::FdReadReqMsg>().await?)?;
                data.send::<protocol::FdReadRetMsg>(&response).await?;
            }
            protocol::LABEL_WASI_FD_WRITE_OBJECT => {
                let received = next.recv::<protocol::FdWriteObjectReqMsg>().await?;
                let response = file.objects().choreofs().fd_write(received).written();
                data.send::<protocol::FdWriteObjectRetMsg>(&response)
                    .await?;
            }
            protocol::LABEL_WASI_FD_FDSTAT_GET => {
                let response = file
                    .objects()
                    .choreofs()
                    .fd_fdstat_get(next.recv::<protocol::FdFdstatGetReqMsg>().await?);
                data.send::<protocol::FdFdstatGetRetMsg>(&response).await?;
            }
            protocol::LABEL_WASI_FD_FILESTAT_GET => {
                let response = file
                    .objects()
                    .choreofs()
                    .fd_filestat_get(next.recv::<protocol::FdFilestatGetReqMsg>().await?);
                data.send::<protocol::FdFilestatGetRetMsg>(&response)
                    .await?;
            }
            protocol::LABEL_WASI_PATH_FILESTAT_GET => {
                let response = file
                    .objects()
                    .choreofs()
                    .path_filestat_get(next.recv::<protocol::PathFilestatGetReqMsg>().await?);
                data.send::<protocol::PathFilestatGetRetMsg>(&response)
                    .await?;
            }
            protocol::LABEL_WASI_FD_CLOSE => {
                let response = file
                    .objects()
                    .choreofs()
                    .fd_close(next.recv::<protocol::FdCloseReqMsg>().await?);
                data.send::<protocol::FdCloseRetMsg>(&response).await?;
            }
            protocol::LABEL_WASI_FD_PRESTAT_GET => {
                let request = next.recv::<protocol::FdPrestatGetReqMsg>().await?;
                data.send::<protocol::FdPrestatGetRetMsg>(&protocol::FdPrestatRet(
                    protocol::FdPrestat::new_with_errno(request.0.fd(), 0, 8),
                ))
                .await?;
            }
            protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                let request = next.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
                data.send::<protocol::FdPrestatDirNameRetMsg>(&protocol::FdPrestatDirNameRet(
                    protocol::FdPrestatDirNameDone::new(request.0.fd(), b"", 8)?,
                ))
                .await?;
            }
            FileExit::LOGICAL_LABEL => {
                if next.recv::<FileExit>().await? != 0 {
                    return Err(ShellError::message(
                        "preparation shell exited unsuccessfully",
                    ));
                }
                return Ok(());
            }
            _ => return Err(ShellError::message("unexpected preparation file operation")),
        }
    }
}

async fn shell<'r, const CHEF: u8, const VM: u8, const OBJECT: u8>(
    module: &[u8],
    vm: Endpoint<'r, VM>,
    file: Endpoint<'r, OBJECT>,
) -> ShellResult<(Endpoint<'r, VM>, Endpoint<'r, OBJECT>, i32)> {
    let mut request = vec![0; GUEST_MEMORY_BYTES];
    let files = ChoreoFsFiles::new(vm).file(
        ChoreoFsFile::new(FILE, file)
            .write_as::<Order<CHEF>>(&mut request)
            .close_with::<Stored>(),
    )?;
    let mut memory = vec![0; GUEST_MEMORY_BYTES];
    let mut storage = HibanaWasiGuestStorage::uninit();
    let (exit, files) = storage
        .init(module, GuestMemory::new(&mut memory), files)?
        .run()
        .await?;
    let (mut root, (file, ())) = files.into_parts();
    let status = exit.status() as i32;
    root.send::<Exit>(&status).await?;
    Ok((root, file.into_endpoint(), status))
}

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    use crate::imp::projection::rows;
    let source = source();
    let p_rack = project::<RACK>(&source);
    let p_preparation = project::<PREPARATION>(&source);
    let p_prep_station = project::<PREP_STATION>(&source);
    let p_file_a = project::<FILE_A>(&source);
    let p_file_b = project::<FILE_B>(&source);
    let p_file_c = project::<FILE_C>(&source);
    let p_data_a = project::<DATA_A>(&source);
    let p_data_b = project::<DATA_B>(&source);
    let p_data_c = project::<DATA_C>(&source);
    let p_a_vm = project::<A_VM>(&source);
    let p_b_vm = project::<B_VM>(&source);
    let p_c_vm = project::<C_VM>(&source);
    let p_a_io = project::<A_IO>(&source);
    let p_b_io = project::<B_IO>(&source);
    let p_c_io = project::<C_IO>(&source);
    let projection = json!({
        "type":"compiled_projection","format_version":1,"task":"12H","session":SESSION,
        "roles":{"RACK":RACK,"PREPARATION":PREPARATION,"PREP_STATION":PREP_STATION,"FILE_A":FILE_A,"FILE_B":FILE_B,"FILE_C":FILE_C,"DATA_A":DATA_A,"DATA_B":DATA_B,"DATA_C":DATA_C,"A_VM":A_VM,"B_VM":B_VM,"C_VM":C_VM,"A_IO":A_IO,"B_IO":B_IO,"C_IO":C_IO},
        "labels":{"OrderA":Order::<A>::LOGICAL_LABEL,"OrderB":Order::<B>::LOGICAL_LABEL,"OrderC":Order::<C>::LOGICAL_LABEL,"Prepare":Prepare::<A>::LOGICAL_LABEL,"Prepared":Prepared::LOGICAL_LABEL,"Stored":Stored::LOGICAL_LABEL},
        "programs":[rows(&p_rack),rows(&p_preparation),rows(&p_prep_station),rows(&p_file_a),rows(&p_file_b),rows(&p_file_c),rows(&p_data_a),rows(&p_data_b),rows(&p_data_c),rows(&p_a_vm),rows(&p_b_vm),rows(&p_c_vm),rows(&p_a_io),rows(&p_b_io),rows(&p_c_io)]
    });
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let module = std::fs::read(path)?;
    let id = SessionId::new(SESSION);
    let (mut connection, mut io, [term_a, term_b, term_c]) = Bus::open(
        CHEFS,
        [
            (id, PREP_STATION),
            (id, FILE_A),
            (id, FILE_B),
            (id, FILE_C),
            (id, DATA_A),
            (id, DATA_B),
            (id, DATA_C),
        ],
    );
    let (bus, effects) = connection.split();
    bus.projected(projection);
    let record = |event| bus.capture(event);
    let mut slab = vec![0; 2 * 1024 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&record);
    let producer = rv.tap();
    let result = hibana_runtime::race(
        async {
            let mut rack = rv.enter(id, &p_rack)?;
            let mut preparation = rv.enter(id, &p_preparation)?;
            let mut vm_a = rv.enter(id, &p_a_vm)?;
            let mut io_a = rv.enter(id, &p_a_io)?;
            let data_a = rv.enter(id, &p_data_a)?;
            let file_a = rv.enter(id, &p_file_a)?;
            let mut vm_b = rv.enter(id, &p_b_vm)?;
            let mut io_b = rv.enter(id, &p_b_io)?;
            let data_b = rv.enter(id, &p_data_b)?;
            let file_b = rv.enter(id, &p_file_b)?;
            let mut vm_c = rv.enter(id, &p_c_vm)?;
            let mut io_c = rv.enter(id, &p_c_io)?;
            let data_c = rv.enter(id, &p_data_c)?;
            let file_c = rv.enter(id, &p_file_c)?;
            let station = rv.enter(id, &p_prep_station)?;
            let ((file_a, data_a), (file_b, data_b), (file_c, data_c), mut station) = async {
                let [mut a, mut b, mut c, mut counter] = rack.par()?;
                async {
                    vm_a.send::<Loan<FILE_A>>(file_a).await?;
                    let file = a.recv::<Loan<FILE_A>>().await?;
                    vm_a.send::<Loan<DATA_A>>(data_a).await?;
                    Ok::<_, ShellError>((file, a.recv::<Loan<DATA_A>>().await?))
                };
                async {
                    vm_b.send::<Loan<FILE_B>>(file_b).await?;
                    let file = b.recv::<Loan<FILE_B>>().await?;
                    vm_b.send::<Loan<DATA_B>>(data_b).await?;
                    Ok::<_, ShellError>((file, b.recv::<Loan<DATA_B>>().await?))
                };
                async {
                    vm_c.send::<Loan<FILE_C>>(file_c).await?;
                    let file = c.recv::<Loan<FILE_C>>().await?;
                    vm_c.send::<Loan<DATA_C>>(data_c).await?;
                    Ok::<_, ShellError>((file, c.recv::<Loan<DATA_C>>().await?))
                };
                async {
                    preparation.send::<Loan<PREP_STATION>>(station).await?;
                    Ok::<_, ShellError>(counter.recv::<Loan<PREP_STATION>>().await?)
                };
            }
            .await?;
            let _owners = async {
                async {
                    loop {
                        let next = preparation.offer().await?;
                        match next.label() {
                            A => {
                                let order = next.recv::<Order<A>>().await?.as_bytes().to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Prepare<A>>(&MiseEnPlace(&order)).await?;
                                preparation.recv::<Prepared>().await?;
                                preparation.send::<Loan<PREP_STATION>>(station).await?;
                            }
                            B => {
                                let order = next.recv::<Order<B>>().await?.as_bytes().to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Prepare<B>>(&MiseEnPlace(&order)).await?;
                                preparation.recv::<Prepared>().await?;
                                preparation.send::<Loan<PREP_STATION>>(station).await?;
                            }
                            C => {
                                let order = next.recv::<Order<C>>().await?.as_bytes().to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Prepare<C>>(&MiseEnPlace(&order)).await?;
                                preparation.recv::<Prepared>().await?;
                                preparation.send::<Loan<PREP_STATION>>(station).await?;
                            }
                            Loan::<PREP_STATION>::LOGICAL_LABEL => {
                                break Ok::<_, ShellError>(
                                    next.recv::<Loan<PREP_STATION>>().await?,
                                );
                            }
                            _ => return Err(ShellError::message("unexpected preparation order")),
                        }
                    }
                };

                async {
                    materials::<A, DATA_A>(data_a, &effects).await?;
                };
                async {
                    terminal::run(&mut io_a, PrivateFs::new(term_a, bus, &[FILE])).await?;
                };
                async {
                    materials::<B, DATA_B>(data_b, &effects).await?;
                };
                async {
                    terminal::run(&mut io_b, PrivateFs::new(term_b, bus, &[FILE])).await?;
                };
                async {
                    materials::<C, DATA_C>(data_c, &effects).await?;
                };
                async {
                    terminal::run(&mut io_c, PrivateFs::new(term_c, bus, &[FILE])).await?;
                };
                async {
                    loop {
                        let grant = rack.offer().await?;
                        match grant.label() {
                            Counter::LOGICAL_LABEL => grant.send::<Counter>(station).await?,
                            Loan::<PREP_STATION>::LOGICAL_LABEL => {
                                grant.send::<Loan<PREP_STATION>>(station).await?;
                                break;
                            }
                            _ => {
                                return Err(ShellError::message(
                                    "unexpected preparation counter grant",
                                ));
                            }
                        }
                        station = rack.recv::<Loan<PREP_STATION>>().await?;
                    }
                    Ok::<(), ShellError>(())
                };
                async {
                    let (
                        (root_a, mut file_a, sa),
                        (root_b, mut file_b, sb),
                        (root_c, mut file_c, sc),
                    ) = async {
                        async { shell::<A, A_VM, FILE_A>(&module, vm_a, file_a).await };
                        async { shell::<B, B_VM, FILE_B>(&module, vm_b, file_b).await };
                        async { shell::<C, C_VM, FILE_C>(&module, vm_c, file_c).await };
                    }
                    .await?;
                    async {
                        async {
                            file_a.send::<FileExit>(&sa).await?;
                        };
                        async {
                            file_b.send::<FileExit>(&sb).await?;
                        };
                        async {
                            file_c.send::<FileExit>(&sc).await?;
                        };
                        Ok::<(), ShellError>(())
                    }
                    .await?;
                    Ok::<_, ShellError>((root_a, root_b, root_c, file_a, file_b, file_c))
                };
            }
            .await?;
            Ok::<(), ShellError>(())
        },
        io.run(bus),
    )
    .await;
    bus.checkpoint(SESSION, producer.checkpoint());
    io.finish(bus, result, Some("12H: preparation counter only"))
        .await
}
