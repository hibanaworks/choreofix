//! The two recipes which consume both appliances in the 12M kitchen.
use super::{equipment::*, global::*, imp};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, file_metadata, private_io},
    imp::{bus::Bus, private_fs::PrivateFs, service::PairedEffects},
    localside::{file_metadata, private_io},
};
use hibana::{
    Endpoint, g,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
    },
};
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};
const SESSION: u32 = super::equipment::SESSION;

fn source() -> impl Projectable {
    let reply_a = g::send::<A, BASE_FILE_A, FileResult<0>>();
    let reply_b = g::send::<B, BASE_FILE_B, FileResult<1>>();
    let orders = g::route(
        g::seq(
            preparation::<BASE_FILE_A, A, 0, 9, 10>(),
            g::par(
                reply_a,
                g::seq(returns::<A>(), joint::<BASE_FILE_B, B, 1, 11, 12>()),
            ),
        ),
        g::seq(
            preparation::<BASE_FILE_B, B, 1, 11, 12>(),
            g::par(
                reply_b,
                g::seq(returns::<B>(), joint::<BASE_FILE_A, A, 0, 9, 10>()),
            ),
        ),
    );
    let terminals = g::par(
        g::seq(private_io::<A_VM, A_IO>(), g::send::<A_VM, A_IO, Exit>()),
        g::seq(private_io::<B_VM, B_IO>(), g::send::<B_VM, B_IO, Exit>()),
    );
    let files = g::par(
        g::seq(
            file_metadata::<BASE_FILE_A, BASE_DATA_A>().roll(),
            g::send::<BASE_FILE_A, BASE_DATA_A, FileExit>(),
        ),
        g::seq(
            file_metadata::<BASE_FILE_B, BASE_DATA_B>().roll(),
            g::send::<BASE_FILE_B, BASE_DATA_B, FileExit>(),
        ),
    );
    g::seq(base_files(), g::par(orders, g::par(files, terminals)))
}

async fn chef_shell<'r, const VM: u8, const FILE: u8, const OP: u8>(
    module: &[u8],
    root: Endpoint<'r, VM>,
    file: Endpoint<'r, FILE>,
) -> ShellResult<()> {
    let mut request = vec![0; GUEST_MEMORY_BYTES];
    let mut result = vec![0; GUEST_MEMORY_BYTES];
    let mount = ChoreoFsFile::new(FILES[0], file)
        .write_as::<Submission<OP>>(&mut request)
        .read_as::<FileResult<OP>>(&mut result);
    let files = ChoreoFsFiles::new(root).file(mount)?;
    let mut memory = vec![0; GUEST_MEMORY_BYTES];
    let mut storage = HibanaWasiGuestStorage::uninit();
    let guest = storage.init(module, GuestMemory::new(&mut memory), files)?;
    let (exit, files) = guest.run().await?;
    let (mut root, (file, ())) = files.into_parts();
    let status = exit.status() as i32;
    file.into_endpoint().send::<FileExit>(&status).await?;
    root.send::<Exit>(&status).await?;
    Ok(())
}

// Each base recipe has its own chef. The received file request selects that
// chef before the rack lends either appliance.
#[hibana_runtime::scope]
async fn chef<const OP: u8, const O: u8, const S: u8>(
    chef: &mut Endpoint<OP>,
    effects: &impl PairedEffects,
) -> ShellResult<()>
where
    imp::Arguments<OP>: for<'a> crate::shell::imp::service::SimulatorOperation<
            2,
            Decoded<'a> = hibana::runtime::wire::ReceivedPayload<'a, imp::Arguments<OP>>,
        >,
{
    let admitted = chef.recv::<Submission<OP>>().await?;
    let (mut oven, mut stove) = async {
        let [mut o, mut s] = chef.par()?;
        async { Ok::<_, ShellError>(o.recv::<Grant<OVEN, O>>().await?) };
        async { Ok::<_, ShellError>(s.recv::<Grant<STOVE, S>>().await?) };
    }
    .await?;
    let actual = {
        let [mut o, mut s] = chef.par()?;
        let (left, right) = async {
            async {
                async {
                    o.send::<Work<O, OP>>(&admitted).await?;
                };
                Ok::<_, ShellError>(oven.recv::<Work<O, OP>>().await?)
            };
            async {
                async {
                    s.send::<Work<S, OP>>(&admitted).await?;
                };
                Ok::<_, ShellError>(stove.recv::<Work<S, OP>>().await?)
            };
        }
        .await?;
        if imp::decode(left.as_bytes())? != admitted.value() {
            return Err(ShellError::message(
                "appliance request differs from the submitted recipe",
            ));
        }
        effects.apply_pair(left, right).await?
    };
    imp::completed(
        "prepare_base_dish",
        imp::CHEFS[usize::from(OP)],
        &admitted.value(),
        &actual,
    )?;
    let reply = imp::encode(&actual)?;
    async {
        let [mut o, mut s] = chef.par()?;
        async {
            async {
                oven.send::<Reply<OVEN>>(&reply.as_slice()).await?;
            };
            if o.recv::<Reply<OVEN>>().await? != reply.as_slice() {
                return Err(ShellError::message(
                    "oven returned a different cooking result",
                ));
            }
            Ok::<(), ShellError>(())
        };
        async {
            async {
                stove.send::<Reply<STOVE>>(&reply.as_slice()).await?;
            };
            if s.recv::<Reply<STOVE>>().await? != reply.as_slice() {
                return Err(ShellError::message(
                    "stovetop returned a different cooking result",
                ));
            }
            Ok::<(), ShellError>(())
        };
        Ok::<(), ShellError>(())
    }
    .await?;
    let [mut file, mut oven_return, mut stove_return] = chef.par()?;
    async {
        file.send::<FileResult<OP>>(&reply.as_slice()).await?;
    };
    async {
        oven_return.send::<Returned<OVEN>>(oven).await?;
    };
    async {
        stove_return.send::<Returned<STOVE>>(stove).await?;
    };
    Ok(())
}

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    use crate::imp::projection::rows;
    use hibana::g::Message;
    use serde_json::json;
    let source = source();
    let p_rack = project::<RACK>(&source);
    let p_a = project::<A>(&source);
    let p_b = project::<B>(&source);
    let p_oven = project::<OVEN>(&source);
    let p_stove = project::<STOVE>(&source);
    let p_data_a = project::<BASE_DATA_A>(&source);
    let p_data_b = project::<BASE_DATA_B>(&source);
    let p_file_a = project::<BASE_FILE_A>(&source);
    let p_file_b = project::<BASE_FILE_B>(&source);
    let p_vm_a = project::<A_VM>(&source);
    let p_vm_b = project::<B_VM>(&source);
    let p_io_a = project::<A_IO>(&source);
    let p_io_b = project::<B_IO>(&source);
    let projection = json!({
        "type":"compiled_projection","format_version":1,"task":"12M","session":SESSION,
        "roles":{"RACK":RACK,"CHEF_A":A,"CHEF_B":B,"OVEN":OVEN,"STOVE":STOVE,"BASE_DATA_A":BASE_DATA_A,"BASE_DATA_B":BASE_DATA_B,"BASE_FILE_A":BASE_FILE_A,"BASE_FILE_B":BASE_FILE_B,"A_VM":A_VM,"B_VM":B_VM,"A_IO":A_IO,"B_IO":B_IO},
        "labels":{"BaseIntentA":Submission::<0>::LOGICAL_LABEL,"BaseIntentB":Submission::<1>::LOGICAL_LABEL,"BaseResultA":FileResult::<0>::LOGICAL_LABEL,"BaseResultB":FileResult::<1>::LOGICAL_LABEL,
        "OvenRequestA":Work::<9,0>::LOGICAL_LABEL,"StoveRequestA":Work::<10,0>::LOGICAL_LABEL,
        "OvenRequestB":Work::<11,1>::LOGICAL_LABEL,"StoveRequestB":Work::<12,1>::LOGICAL_LABEL,
        "OvenReply":Reply::<OVEN>::LOGICAL_LABEL,"StoveReply":Reply::<STOVE>::LOGICAL_LABEL},
        "programs":[rows(&p_rack),rows(&p_a),rows(&p_b),rows(&p_oven),rows(&p_stove),rows(&p_data_a),rows(&p_data_b),rows(&p_file_a),rows(&p_file_b),rows(&p_vm_a),rows(&p_vm_b),rows(&p_io_a),rows(&p_io_b)]
    });
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let module = std::fs::read(path)?;
    let id = SessionId::new(SESSION);
    let (mut connection, mut io, [terminal_a, terminal_b]) = Bus::open(
        [imp::CHEFS[0], imp::CHEFS[1]],
        [
            (id, OVEN),
            (id, STOVE),
            (id, BASE_FILE_A),
            (id, BASE_FILE_B),
        ],
    );
    let (bus, effects) = connection.split();
    bus.projected(projection);
    let observe = |event| bus.capture(event);
    let mut slab = vec![0; 2 * 1024 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&observe);
    let producer = rv.tap();
    let result = hibana_runtime::race(
        async {
            let mut rack = rv.enter(id, &p_rack)?;
            let mut a = rv.enter(id, &p_a)?;
            let mut b = rv.enter(id, &p_b)?;
            let mut oven = rv.enter(id, &p_oven)?;
            let mut stove = rv.enter(id, &p_stove)?;
            let mut data_a = rv.enter(id, &p_data_a)?;
            let mut data_b = rv.enter(id, &p_data_b)?;
            let file_a = rv.enter(id, &p_file_a)?;
            let file_b = rv.enter(id, &p_file_b)?;
            let vm_a = rv.enter(id, &p_vm_a)?;
            let vm_b = rv.enter(id, &p_vm_b)?;
            let mut io_a = rv.enter(id, &p_io_a)?;
            let mut io_b = rv.enter(id, &p_io_b)?;
            async {
                file_metadata::run(&mut data_a, file_a, [FILES[0]]).await?;
            };
            async {
                file_metadata::run(&mut data_b, file_b, [FILES[0]]).await?;
            };
            let (file_a, file_b) = async {
                let [mut a, mut b] = rack.par()?;
                async { Ok::<_, ShellError>(a.recv::<Loan<BASE_FILE_A>>().await?) };
                async { Ok::<_, ShellError>(b.recv::<Loan<BASE_FILE_B>>().await?) };
            }
            .await?;
            let objects = [FILES[0]];
            async {
                private_io::run(&mut io_a, PrivateFs::new(terminal_a, bus, &objects)).await?;
            };
            async {
                private_io::run(&mut io_b, PrivateFs::new(terminal_b, bus, &objects)).await?;
            };
            async {
                chef_shell::<A_VM, BASE_FILE_A, 0>(&module, vm_a, file_a).await?;
            };
            async {
                chef_shell::<B_VM, BASE_FILE_B, 1>(&module, vm_b, file_b).await?;
            };
            async {
                for _ in 0..2 {
                    let label = rack.offer().await?.label();
                    match label {
                        9 | 10 => {
                            async {
                                let [mut o, mut s] = rack.par()?;
                                async {
                                    o.send::<Grant<OVEN, 9>>(oven).await?;
                                };
                                async {
                                    s.send::<Grant<STOVE, 10>>(stove).await?;
                                };
                                Ok::<(), ShellError>(())
                            }
                            .await?;
                        }
                        11 | 12 => {
                            async {
                                let [mut o, mut s] = rack.par()?;
                                async {
                                    o.send::<Grant<OVEN, 11>>(oven).await?;
                                };
                                async {
                                    s.send::<Grant<STOVE, 12>>(stove).await?;
                                };
                                Ok::<(), ShellError>(())
                            }
                            .await?;
                        }
                        _ => return Err(ShellError::message("unexpected appliance grant")),
                    }
                    (oven, stove) = async {
                        let [mut o, mut s] = rack.par()?;
                        async { Ok::<_, ShellError>(o.recv::<Returned<OVEN>>().await?) };
                        async { Ok::<_, ShellError>(s.recv::<Returned<STOVE>>().await?) };
                    }
                    .await?;
                }
                Ok::<(), ShellError>(())
            };
            async {
                chef::<A, 9, 10>(&mut a, &effects).await?;
            };
            async {
                chef::<B, 11, 12>(&mut b, &effects).await?;
            };
            Ok::<(), ShellError>(())
        },
        io.run(bus),
    )
    .await;
    bus.checkpoint(SESSION, producer.checkpoint());
    io.finish(
        bus,
        result,
        Some("12M: two base dishes using both appliances"),
    )
    .await
}
