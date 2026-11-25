//! 12M appliance orders and independent dishes made from their two prepared materials.
use super::{equipment::*, global::*, imp};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, file_metadata, private_io},
    imp::{
        bus::Bus,
        private_fs::PrivateFs,
        service::{PairedEffects, ReceivedEffects},
    },
    localside::private_io,
};
use hibana::{
    Endpoint, g,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
    },
};
use hibana_wasip1_runtime::choreofs::{ChoreoFsObject, ChoreoFsObjectSet};
use hibana_wasip1_runtime::protocol;
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};

type Stored<const OP: u8> = g::Msg<OP, ()>;
type SampleBase = g::Msg<60, ()>;
type SampleIngredient = g::Msg<61, ()>;
type SampledBase<'a> = g::Msg<25, &'a [u8]>;
type SampledIngredient<'a> = g::Msg<32, &'a [u8]>;
type Combine<const LABEL: u8, const OP: u8> = g::Msg<LABEL, imp::Arguments<OP>>;

fn stored<const DATA: u8, const FILE: u8, const OP: u8>() -> impl Projectable {
    g::seq(
        g::send::<COOKING, DATA, FileResult<OP>>(),
        g::send::<DATA, FILE, Stored<OP>>(),
    )
}

fn mount<const VM: u8, const FILE: u8, const DATA: u8>() -> impl Projectable {
    g::seq(
        g::send::<VM, COOKING, Loan<FILE>>(),
        g::send::<VM, RACK, Loan<DATA>>(),
    )
}

fn metadata<const FILE: u8, const DATA: u8>() -> impl Projectable {
    g::route(
        file_metadata::<FILE, DATA>(),
        g::seq(
            g::send::<FILE, DATA, protocol::FdReadReqMsg>(),
            g::send::<DATA, FILE, protocol::FdReadRetMsg>(),
        ),
    )
    .roll()
}

const OVEN_COOK: u8 = 58;
const STOVE_COOK: u8 = 59;

const SESSION: u32 = super::equipment::SESSION;

#[cfg(test)]
fn appliance_work<const DATA: u8, const OP: u8, const DEVICE: u8, const GRANT: u8>()
-> impl Projectable + Copy {
    g::seq(
        g::send::<RACK, COOKING, Grant<DEVICE, GRANT>>(),
        g::send::<DEVICE, DATA, Work<GRANT, OP>>(),
    )
}

#[cfg(test)]
fn appliance_result<const FILE: u8, const DATA: u8, const OP: u8, const DEVICE: u8>()
-> impl Projectable + Copy {
    g::seq(
        g::send::<DATA, COOKING, Reply<DEVICE>>(),
        g::par(
            g::send::<DATA, FILE, Stored<OP>>(),
            g::send::<COOKING, RACK, Returned<DEVICE>>(),
        ),
    )
}

#[cfg(test)]
fn single<const FILE: u8, const DATA: u8, const OP: u8, const DEVICE: u8, const GRANT: u8>(
    completion: impl Projectable + Copy,
) -> impl Projectable + Copy {
    g::seq(
        g::send::<FILE, COOKING, Submission<OP>>(),
        g::seq(appliance_work::<DATA, OP, DEVICE, GRANT>(), completion),
    )
}
fn plating<
    const CHEF: u8,
    const FILE: u8,
    const DATA: u8,
    const BASE: u8,
    const INGREDIENT: u8,
    const LABEL: u8,
    const OP: u8,
>() -> impl Projectable {
    let combine = g::seq(
        g::send::<FILE, CHEF, Combine<LABEL, OP>>(),
        g::seq(
            g::par(
                g::seq(
                    g::send::<CHEF, BASE, SampleBase>(),
                    g::send::<BASE, CHEF, SampledBase>(),
                ),
                g::seq(
                    g::send::<CHEF, INGREDIENT, SampleIngredient>(),
                    g::send::<INGREDIENT, CHEF, SampledIngredient>(),
                ),
            ),
            g::seq(
                g::send::<CHEF, DATA, FileResult<OP>>(),
                g::send::<DATA, FILE, Stored<OP>>(),
            ),
        ),
    );
    let close_plate = g::seq(
        g::send::<FILE, CHEF, FileExit>(),
        g::send::<CHEF, DATA, FileExit>(),
    );
    g::route(g::seq(combine.roll(), close_plate), close_plate)
}

fn source() -> impl Projectable {
    let dessert = g::send::<BASE_FILE_C, RACK, Submission<2>>();
    let dessert_work = g::seq(
        g::send::<RACK, OVEN_COOK, Grant<OVEN, 13>>(),
        g::send::<RACK, OVEN, Work<13, 2>>(),
    );
    let dessert_done = g::seq(
        g::send::<OVEN, BASE_DATA_C, Reply<OVEN>>(),
        g::send::<BASE_DATA_C, BASE_FILE_C, Stored<2>>(),
    );
    let glaze = g::send::<INGREDIENT_FILE_C, RACK, Submission<5>>();
    let glaze_work = g::seq(
        g::send::<RACK, OVEN_COOK, Grant<OVEN, 14>>(),
        g::send::<RACK, OVEN, Work<14, 5>>(),
    );
    let glaze_done = g::seq(
        g::send::<OVEN, INGREDIENT_DATA_C, Reply<OVEN>>(),
        g::send::<INGREDIENT_DATA_C, INGREDIENT_FILE_C, Stored<5>>(),
    );
    let sauce = g::send::<INGREDIENT_FILE_A, RACK, Submission<3>>();
    let sauce_work = g::seq(
        g::send::<RACK, STOVE_COOK, Grant<STOVE, 15>>(),
        g::send::<RACK, STOVE, Work<15, 3>>(),
    );
    let sauce_done = g::seq(
        g::send::<STOVE, INGREDIENT_DATA_A, Reply<STOVE>>(),
        g::send::<INGREDIENT_DATA_A, INGREDIENT_FILE_A, Stored<3>>(),
    );
    let garnish = g::send::<INGREDIENT_FILE_B, RACK, Submission<4>>();
    let garnish_work = g::seq(
        g::send::<RACK, STOVE_COOK, Grant<STOVE, 16>>(),
        g::send::<RACK, STOVE, Work<16, 4>>(),
    );
    let garnish_done = g::seq(
        g::send::<STOVE, INGREDIENT_DATA_B, Reply<STOVE>>(),
        g::send::<INGREDIENT_DATA_B, INGREDIENT_FILE_B, Stored<4>>(),
    );
    let return_oven = g::send::<OVEN_COOK, RACK, Returned<OVEN>>();
    let renew_oven = g::route(
        g::seq(
            dessert,
            g::seq(return_oven, g::seq(dessert_work, dessert_done)),
        ),
        g::seq(glaze, g::seq(return_oven, g::seq(glaze_work, glaze_done))),
    )
    .roll();
    let release_oven = g::route(g::seq(renew_oven, return_oven), return_oven);
    let return_stove = g::send::<STOVE_COOK, RACK, Returned<STOVE>>();
    let renew_stove = g::route(
        g::seq(sauce, g::seq(return_stove, g::seq(sauce_work, sauce_done))),
        g::seq(
            garnish,
            g::seq(return_stove, g::seq(garnish_work, garnish_done)),
        ),
    )
    .roll();
    let release_stove = g::route(g::seq(renew_stove, return_stove), return_stove);
    let dessert_finish = g::seq(dessert_done, release_oven);
    let glaze_finish = g::seq(glaze_done, release_oven);
    let sauce_finish = g::seq(sauce_done, release_stove);
    let garnish_finish = g::seq(garnish_done, release_stove);
    let dessert_order = g::seq(
        dessert,
        g::seq(
            dessert_work,
            g::route(
                dessert_finish,
                g::route(
                    g::seq(
                        sauce,
                        g::seq(sauce_work, g::par(dessert_finish, sauce_finish)),
                    ),
                    g::seq(
                        garnish,
                        g::seq(garnish_work, g::par(dessert_finish, garnish_finish)),
                    ),
                ),
            ),
        ),
    );
    let glaze_order = g::seq(
        glaze,
        g::seq(
            glaze_work,
            g::route(
                glaze_finish,
                g::route(
                    g::seq(
                        sauce,
                        g::seq(sauce_work, g::par(glaze_finish, sauce_finish)),
                    ),
                    g::seq(
                        garnish,
                        g::seq(garnish_work, g::par(glaze_finish, garnish_finish)),
                    ),
                ),
            ),
        ),
    );
    let sauce_order = g::seq(
        sauce,
        g::seq(
            sauce_work,
            g::route(
                sauce_finish,
                g::route(
                    g::seq(
                        dessert,
                        g::seq(dessert_work, g::par(sauce_finish, dessert_finish)),
                    ),
                    g::seq(
                        glaze,
                        g::seq(glaze_work, g::par(sauce_finish, glaze_finish)),
                    ),
                ),
            ),
        ),
    );
    let garnish_order = g::seq(
        garnish,
        g::seq(
            garnish_work,
            g::route(
                garnish_finish,
                g::route(
                    g::seq(
                        dessert,
                        g::seq(dessert_work, g::par(garnish_finish, dessert_finish)),
                    ),
                    g::seq(
                        glaze,
                        g::seq(glaze_work, g::par(garnish_finish, glaze_finish)),
                    ),
                ),
            ),
        ),
    );
    let order = g::route(
        g::route(
            g::seq(
                g::seq(
                    g::send::<BASE_FILE_A, RACK, Submission<0>>(),
                    g::seq(
                        g::par(
                            g::send::<RACK, COOKING, Grant<OVEN, 9>>(),
                            g::send::<RACK, COOKING, Grant<STOVE, 10>>(),
                        ),
                        g::par(
                            g::send::<RACK, OVEN, Work<9, 0>>(),
                            g::send::<RACK, STOVE, Work<10, 0>>(),
                        ),
                    ),
                ),
                g::par(
                    stored::<BASE_DATA_A, BASE_FILE_A, 0>(),
                    returns::<COOKING>(),
                ),
            ),
            g::seq(
                g::seq(
                    g::send::<BASE_FILE_B, RACK, Submission<1>>(),
                    g::seq(
                        g::par(
                            g::send::<RACK, COOKING, Grant<OVEN, 11>>(),
                            g::send::<RACK, COOKING, Grant<STOVE, 12>>(),
                        ),
                        g::par(
                            g::send::<RACK, OVEN, Work<11, 1>>(),
                            g::send::<RACK, STOVE, Work<12, 1>>(),
                        ),
                    ),
                ),
                g::par(
                    stored::<BASE_DATA_B, BASE_FILE_B, 1>(),
                    returns::<COOKING>(),
                ),
            ),
        ),
        g::route(
            g::route(dessert_order, glaze_order),
            g::route(sauce_order, garnish_order),
        ),
    );
    let stock = g::par(
        g::send::<COOKING, RACK, Loan<OVEN>>(),
        g::send::<COOKING, RACK, Loan<STOVE>>(),
    );
    let close = g::par(
        g::par(
            g::send::<BASE_FILE_A, BASE_DATA_A, FileExit>(),
            g::send::<INGREDIENT_FILE_A, INGREDIENT_DATA_A, FileExit>(),
        ),
        g::par(
            g::par(
                g::send::<BASE_FILE_B, BASE_DATA_B, FileExit>(),
                g::send::<INGREDIENT_FILE_B, INGREDIENT_DATA_B, FileExit>(),
            ),
            g::par(
                g::send::<BASE_FILE_C, BASE_DATA_C, FileExit>(),
                g::send::<INGREDIENT_FILE_C, INGREDIENT_DATA_C, FileExit>(),
            ),
        ),
    );
    let orders = g::route(g::seq(order.roll(), close), close);
    let plates = g::par(
        plating::<A, COMBINE_FILE_A, COMBINE_DATA_A, BASE_DATA_A, INGREDIENT_DATA_B, 36, 6>(),
        g::par(
            plating::<B, COMBINE_FILE_B, COMBINE_DATA_B, BASE_DATA_B, INGREDIENT_DATA_C, 37, 7>(),
            plating::<C, COMBINE_FILE_C, COMBINE_DATA_C, BASE_DATA_C, INGREDIENT_DATA_A, 38, 8>(),
        ),
    );
    let terminals = g::par(
        g::par(
            g::seq(private_io::<A_VM, A_IO>(), g::send::<A_VM, A_IO, Exit>()),
            g::seq(private_io::<B_VM, B_IO>(), g::send::<B_VM, B_IO, Exit>()),
        ),
        g::seq(private_io::<C_VM, C_IO>(), g::send::<C_VM, C_IO, Exit>()),
    );
    let files = g::par(
        g::par(
            metadata::<BASE_FILE_A, BASE_DATA_A>(),
            g::par(
                metadata::<INGREDIENT_FILE_A, INGREDIENT_DATA_A>(),
                metadata::<COMBINE_FILE_A, COMBINE_DATA_A>(),
            ),
        ),
        g::par(
            g::par(
                g::par(
                    metadata::<BASE_FILE_B, BASE_DATA_B>(),
                    metadata::<INGREDIENT_FILE_B, INGREDIENT_DATA_B>(),
                ),
                metadata::<COMBINE_FILE_B, COMBINE_DATA_B>(),
            ),
            g::par(
                metadata::<BASE_FILE_C, BASE_DATA_C>(),
                g::par(
                    metadata::<INGREDIENT_FILE_C, INGREDIENT_DATA_C>(),
                    metadata::<COMBINE_FILE_C, COMBINE_DATA_C>(),
                ),
            ),
        ),
    );
    let mounts = g::par(
        g::par(
            g::seq(
                mount::<A_VM, BASE_FILE_A, BASE_DATA_A>(),
                g::seq(
                    mount::<A_VM, INGREDIENT_FILE_A, INGREDIENT_DATA_A>(),
                    mount::<A_VM, COMBINE_FILE_A, COMBINE_DATA_A>(),
                ),
            ),
            g::seq(
                g::seq(
                    mount::<B_VM, BASE_FILE_B, BASE_DATA_B>(),
                    mount::<B_VM, INGREDIENT_FILE_B, INGREDIENT_DATA_B>(),
                ),
                mount::<B_VM, COMBINE_FILE_B, COMBINE_DATA_B>(),
            ),
        ),
        g::seq(
            mount::<C_VM, BASE_FILE_C, BASE_DATA_C>(),
            g::seq(
                mount::<C_VM, INGREDIENT_FILE_C, INGREDIENT_DATA_C>(),
                mount::<C_VM, COMBINE_FILE_C, COMBINE_DATA_C>(),
            ),
        ),
    );
    let stations = g::par(
        g::send::<RACK, COOKING, Loan<OVEN_COOK>>(),
        g::send::<RACK, COOKING, Loan<STOVE_COOK>>(),
    );
    g::seq(
        g::seq(mounts, stations),
        g::seq(
            stock,
            g::par(g::par(orders, plates), g::par(files, terminals)),
        ),
    )
}

/// This file owner retains the last actual cooking reply. The write payload is
/// already retained by the guest's write_as binding until its typed send.
async fn contents<'run, const DATA: u8, const OP: u8>(
    data: &mut Endpoint<'run, DATA>,
) -> ShellResult<()> {
    use hibana::g::Message;
    let object = FILES[usize::from(OP / 3)];
    let mut bytes = Vec::new();
    let mut offset = 0;
    loop {
        let next = data.offer().await?;
        let files = ChoreoFsObjectSet::new([ChoreoFsObject::read_write(
            object.path(),
            object.object(),
            object.fd(),
            &bytes,
            protocol::FdBinding {
                read: Some(protocol::FdReadRow::Base),
                write: Some(protocol::FdWriteRow::Object),
                readdir: None,
            },
        )]);
        match next.label() {
            SampleBase::LOGICAL_LABEL => {
                next.recv::<SampleBase>().await?;
                data.send::<SampledBase>(&bytes.as_slice()).await?;
            }
            SampleIngredient::LOGICAL_LABEL => {
                next.recv::<SampleIngredient>().await?;
                data.send::<SampledIngredient>(&bytes.as_slice()).await?;
            }
            label
                if (matches!(OP, 2 | 5) && label == Reply::<OVEN>::LOGICAL_LABEL)
                    || (matches!(OP, 3 | 4) && label == Reply::<STOVE>::LOGICAL_LABEL) =>
            {
                let result = if matches!(OP, 2 | 5) {
                    next.recv::<Reply<OVEN>>().await?
                } else {
                    next.recv::<Reply<STOVE>>().await?
                };
                bytes.clear();
                bytes.extend_from_slice(result);
                data.send::<Stored<OP>>(&()).await?;
            }
            label if label == OP => {
                let completed = next.recv::<FileResult<OP>>().await?;
                bytes.clear();
                bytes.extend_from_slice(completed);
                data.send::<Stored<OP>>(&()).await?;
            }
            protocol::LABEL_WASI_PATH_OPEN => {
                let request = next.recv::<protocol::PathOpenReqMsg>().await?;
                let opened = files.choreofs().path_open(request).opened_ret();
                if opened.0.errno() == 0 {
                    offset = 0;
                }
                data.send::<protocol::PathOpenRetMsg>(&opened).await?;
            }
            protocol::LABEL_WASI_FD_READ => {
                let request = next.recv::<protocol::FdReadReqMsg>().await?;
                let (answer, end) = files.choreofs().fd_read(request).read_from(offset)?;
                offset = end;
                data.send::<protocol::FdReadRetMsg>(&answer).await?;
            }
            protocol::LABEL_WASI_FD_WRITE_OBJECT => {
                let request = next.recv::<protocol::FdWriteObjectReqMsg>().await?;
                let answer = files.choreofs().fd_write(request).written();
                data.send::<protocol::FdWriteObjectRetMsg>(&answer).await?;
            }
            protocol::LABEL_WASI_FD_FDSTAT_GET => {
                let request = next.recv::<protocol::FdFdstatGetReqMsg>().await?;
                let answer = files.choreofs().fd_fdstat_get(request);
                data.send::<protocol::FdFdstatGetRetMsg>(&answer).await?;
            }
            protocol::LABEL_WASI_FD_FILESTAT_GET => {
                let request = next.recv::<protocol::FdFilestatGetReqMsg>().await?;
                let answer = files.choreofs().fd_filestat_get(request);
                data.send::<protocol::FdFilestatGetRetMsg>(&answer).await?;
            }
            protocol::LABEL_WASI_PATH_FILESTAT_GET => {
                let request = next.recv::<protocol::PathFilestatGetReqMsg>().await?;
                let answer = files.choreofs().path_filestat_get(request);
                data.send::<protocol::PathFilestatGetRetMsg>(&answer)
                    .await?;
            }
            protocol::LABEL_WASI_FD_CLOSE => {
                let request = next.recv::<protocol::FdCloseReqMsg>().await?;
                let answer = files.choreofs().fd_close(request);
                data.send::<protocol::FdCloseRetMsg>(&answer).await?;
            }
            protocol::LABEL_WASI_FD_PRESTAT_GET => {
                let request = next.recv::<protocol::FdPrestatGetReqMsg>().await?;
                let answer = protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(
                    request.0.fd(),
                    0,
                    8,
                ));
                data.send::<protocol::FdPrestatGetRetMsg>(&answer).await?;
            }
            protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
                let request = next.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
                let answer = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                    request.0.fd(),
                    b"",
                    8,
                )?);
                data.send::<protocol::FdPrestatDirNameRetMsg>(&answer)
                    .await?;
            }
            241 => {
                let status = next.recv::<FileExit>().await?;
                return if status == 0 {
                    Ok(())
                } else {
                    Err(ShellError::message(format!("shell exited with {status}")))
                };
            }
            other => {
                return Err(ShellError::message(format!(
                    "unexpected kitchen file operation {other}"
                )));
            }
        }
    }
}

#[hibana_runtime::scope]
async fn finish<'r, const CHEF: u8, const LABEL: u8, const OP: u8>(
    mut finish: Endpoint<'r, CHEF>,
    effects: &impl ReceivedEffects,
) -> ShellResult<()>
where
    imp::Arguments<OP>: crate::shell::imp::service::SimulatorOperation
        + for<'a> hibana::runtime::wire::WirePayload<
            Decoded<'a> = hibana::runtime::wire::ReceivedPayload<'a, imp::Arguments<OP>>,
        >,
{
    use hibana::g::Message;
    use serde_json::json;
    let chef = usize::from(OP - 6);
    let producer = imp::INGREDIENTS
        .iter()
        .position(|name| *name == imp::RECEIVED[chef])
        .expect("assigned ingredient producer");
    loop {
        let request = finish.offer().await?;
        match request.label() {
            label if label == LABEL => {
                let received = request.recv::<Combine<LABEL, OP>>().await?;
                let args = imp::decode(received.as_bytes())?;
                // Keep the unpolled effect while the two reads borrow this Endpoint.
                let combine = effects.apply(received);
                let (base, ingredient) = async {
                    let [mut b, mut g] = finish.par()?;
                    async {
                        b.send::<SampleBase>(&()).await?;
                        Ok::<_, ShellError>(b.recv::<SampledBase>().await?.to_vec())
                    };
                    async {
                        g.send::<SampleIngredient>(&()).await?;
                        Ok::<_, ShellError>(g.recv::<SampledIngredient>().await?.to_vec())
                    };
                }
                .await?;
                let result = if base.is_empty() || ingredient.is_empty() {
                    json!({"success":false,"tool_name":"combine_dish","data":{"reason":"missing_prerequisite","dish":args["dish"],"ingredient":args["ingredient"]}})
                } else {
                    imp::completed(
                        "prepare_base_dish",
                        imp::CHEFS[chef],
                        &imp::expected(chef as u8).expect("assigned base"),
                        &imp::decode(&base)?,
                    )?;
                    imp::completed(
                        "prepare_ingredient",
                        imp::CHEFS[producer],
                        &imp::expected(3 + producer as u8).expect("assigned ingredient"),
                        &imp::decode(&ingredient)?,
                    )?;
                    let result = combine.await?;
                    imp::completed("combine_dish", imp::CHEFS[chef], &args, &result)?;
                    result
                };
                let reply = imp::encode(&result)?;
                finish.send::<FileResult<OP>>(&reply.as_slice()).await?;
            }
            FileExit::LOGICAL_LABEL => {
                let status = request.recv::<FileExit>().await?;
                finish.send::<FileExit>(&status).await?;
                break;
            }
            other => {
                return Err(ShellError::message(format!(
                    "unexpected plate operation {other}"
                )));
            }
        }
    }
    Ok::<(), ShellError>(())
}

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    use crate::imp::projection::rows;
    use hibana::g::Message;
    use serde_json::json;
    let source = source();
    let p_rack = project::<RACK>(&source);
    let p_oven_cook = project::<OVEN_COOK>(&source);
    let p_stove_cook = project::<STOVE_COOK>(&source);
    let p_cook = project::<COOKING>(&source);
    let p_oven = project::<OVEN>(&source);
    let p_stove = project::<STOVE>(&source);
    let p_data_a = project::<BASE_DATA_A>(&source);
    let p_data_b = project::<BASE_DATA_B>(&source);
    let p_data_c = project::<BASE_DATA_C>(&source);
    let p_file_a = project::<BASE_FILE_A>(&source);
    let p_file_b = project::<BASE_FILE_B>(&source);
    let p_file_c = project::<BASE_FILE_C>(&source);
    let p_finish_a = project::<A>(&source);
    let p_finish_b = project::<B>(&source);
    let p_finish_c = project::<C>(&source);
    let p_plate_a = project::<COMBINE_FILE_A>(&source);
    let p_plate_data_a = project::<COMBINE_DATA_A>(&source);
    let p_plate_c = project::<COMBINE_FILE_C>(&source);
    let p_plate_data_c = project::<COMBINE_DATA_C>(&source);
    let p_plate = project::<COMBINE_FILE_B>(&source);
    let p_plate_data = project::<COMBINE_DATA_B>(&source);
    let p_sauce = project::<INGREDIENT_FILE_A>(&source);
    let p_sauce_data = project::<INGREDIENT_DATA_A>(&source);
    let p_garnish = project::<INGREDIENT_FILE_B>(&source);
    let p_garnish_data = project::<INGREDIENT_DATA_B>(&source);
    let p_glaze = project::<INGREDIENT_FILE_C>(&source);
    let p_glaze_data = project::<INGREDIENT_DATA_C>(&source);
    let p_vm_a = project::<A_VM>(&source);
    let p_vm_b = project::<B_VM>(&source);
    let p_vm_c = project::<C_VM>(&source);
    let p_io_a = project::<A_IO>(&source);
    let p_io_b = project::<B_IO>(&source);
    let p_io_c = project::<C_IO>(&source);
    let projection = json!({
        "type":"compiled_projection","format_version":1,"task":"12M","session":SESSION,
        "roles":{"INGREDIENT_FILE_B":INGREDIENT_FILE_B,"INGREDIENT_DATA_B":INGREDIENT_DATA_B,"INGREDIENT_FILE_A":INGREDIENT_FILE_A,"INGREDIENT_DATA_A":INGREDIENT_DATA_A,"CHEF_A":A,"CHEF_B":B,"CHEF_C":C,"COMBINE_FILE_A":COMBINE_FILE_A,"COMBINE_DATA_A":COMBINE_DATA_A,"COMBINE_FILE_C":COMBINE_FILE_C,"COMBINE_DATA_C":COMBINE_DATA_C,"COMBINE_FILE_B":COMBINE_FILE_B,"COMBINE_DATA_B":COMBINE_DATA_B,"RACK":RACK,"OVEN_COOK":OVEN_COOK,"STOVE_COOK":STOVE_COOK,"COOKING":COOKING,"OVEN":OVEN,"STOVE":STOVE,"BASE_DATA_A":BASE_DATA_A,"BASE_DATA_B":BASE_DATA_B,"BASE_FILE_A":BASE_FILE_A,"BASE_FILE_B":BASE_FILE_B,"A_VM":A_VM,"B_VM":B_VM,"A_IO":A_IO,"B_IO":B_IO,"BASE_DATA_C":BASE_DATA_C,"BASE_FILE_C":BASE_FILE_C,"INGREDIENT_FILE_C":INGREDIENT_FILE_C,"INGREDIENT_DATA_C":INGREDIENT_DATA_C,"C_VM":C_VM,"C_IO":C_IO},
        "labels":{"IngredientIntentB":Submission::<4>::LOGICAL_LABEL,"IngredientResultB":FileResult::<4>::LOGICAL_LABEL,"IngredientStoveRequestB":Work::<16,4>::LOGICAL_LABEL,"IngredientIntentA":Submission::<3>::LOGICAL_LABEL,"IngredientResultA":FileResult::<3>::LOGICAL_LABEL,"IngredientStoveRequestA":Work::<15,3>::LOGICAL_LABEL,"CombineA":CombineA::LOGICAL_LABEL,"DishA":FileResult::<6>::LOGICAL_LABEL,"CombineC":CombineC::LOGICAL_LABEL,"DishC":FileResult::<8>::LOGICAL_LABEL,"CombineB":CombineB::LOGICAL_LABEL,"DishB":FileResult::<7>::LOGICAL_LABEL,"SampleBase":SampleBase::LOGICAL_LABEL,"SampleIngredient":SampleIngredient::LOGICAL_LABEL,"SampledBase":SampledBase::LOGICAL_LABEL,"SampledIngredient":SampledIngredient::LOGICAL_LABEL,"Stock":Loan::<OVEN>::LOGICAL_LABEL,"BaseIntentA":Submission::<0>::LOGICAL_LABEL,"BaseIntentB":Submission::<1>::LOGICAL_LABEL,"BaseResultA":FileResult::<0>::LOGICAL_LABEL,"BaseResultB":FileResult::<1>::LOGICAL_LABEL,
        "BaseOvenRequestA":Work::<9,0>::LOGICAL_LABEL,"BaseStoveRequestA":Work::<10,0>::LOGICAL_LABEL,
        "BaseOvenRequestB":Work::<11,1>::LOGICAL_LABEL,"BaseStoveRequestB":Work::<12,1>::LOGICAL_LABEL,
        "BaseIntentC":Submission::<2>::LOGICAL_LABEL,"BaseResultC":FileResult::<2>::LOGICAL_LABEL,"BaseOvenRequestC":Work::<13,2>::LOGICAL_LABEL,"IngredientIntentC":Submission::<5>::LOGICAL_LABEL,"IngredientResultC":FileResult::<5>::LOGICAL_LABEL,"IngredientOvenRequestC":Work::<14,5>::LOGICAL_LABEL,"OvenReply":Reply::<OVEN>::LOGICAL_LABEL,"StoveReply":Reply::<STOVE>::LOGICAL_LABEL},
        "programs":[rows(&p_oven_cook),rows(&p_stove_cook),rows(&p_garnish),rows(&p_garnish_data),rows(&p_sauce),rows(&p_sauce_data),rows(&p_finish_a),rows(&p_finish_b),rows(&p_finish_c),rows(&p_plate_a),rows(&p_plate_data_a),rows(&p_plate_c),rows(&p_plate_data_c),rows(&p_plate),rows(&p_plate_data),rows(&p_rack),rows(&p_cook),rows(&p_oven),rows(&p_stove),rows(&p_data_a),rows(&p_data_b),rows(&p_file_a),rows(&p_file_b),rows(&p_vm_a),rows(&p_vm_b),rows(&p_io_a),rows(&p_io_b),rows(&p_data_c),rows(&p_file_c),rows(&p_glaze),rows(&p_glaze_data),rows(&p_vm_c),rows(&p_io_c)]
    });
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let module = std::fs::read(path)?;
    let id = SessionId::new(SESSION);
    let (mut connection, mut io, [terminal_a, terminal_b, terminal_c]) = Bus::open(
        imp::CHEFS,
        [
            (id, OVEN_COOK),
            (id, STOVE_COOK),
            (id, OVEN),
            (id, STOVE),
            (id, BASE_FILE_A),
            (id, BASE_FILE_B),
            (id, BASE_FILE_C),
            (id, BASE_DATA_A),
            (id, BASE_DATA_B),
            (id, BASE_DATA_C),
            (id, INGREDIENT_FILE_A),
            (id, INGREDIENT_DATA_A),
            (id, INGREDIENT_FILE_B),
            (id, INGREDIENT_DATA_B),
            (id, INGREDIENT_FILE_C),
            (id, INGREDIENT_DATA_C),
            (id, COMBINE_FILE_A),
            (id, COMBINE_DATA_A),
            (id, COMBINE_FILE_C),
            (id, COMBINE_DATA_C),
            (id, COMBINE_FILE_B),
            (id, COMBINE_DATA_B),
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
            let mut cook = rv.enter(id, &p_cook)?;
            let oven = rv.enter(id, &p_oven)?;
            let stove = rv.enter(id, &p_stove)?;
            let mut vm_a = rv.enter(id, &p_vm_a)?;
            let mut vm_b = rv.enter(id, &p_vm_b)?;
            let mut vm_c = rv.enter(id, &p_vm_c)?;
            let data_a = rv.enter(id, &p_data_a)?;
            let data_b = rv.enter(id, &p_data_b)?;
            let data_c = rv.enter(id, &p_data_c)?;
            let file_a = rv.enter(id, &p_file_a)?;
            let file_b = rv.enter(id, &p_file_b)?;
            let file_c = rv.enter(id, &p_file_c)?;
            let finish_a = rv.enter(id, &p_finish_a)?;
            let finish_b = rv.enter(id, &p_finish_b)?;
            let finish_c = rv.enter(id, &p_finish_c)?;
            let plate_a = rv.enter(id, &p_plate_a)?;
            let plate_data_a = rv.enter(id, &p_plate_data_a)?;
            let plate_c = rv.enter(id, &p_plate_c)?;
            let plate_data_c = rv.enter(id, &p_plate_data_c)?;
            let plate = rv.enter(id, &p_plate)?;
            let plate_data = rv.enter(id, &p_plate_data)?;
            let sauce = rv.enter(id, &p_sauce)?;
            let sauce_data = rv.enter(id, &p_sauce_data)?;
            let garnish = rv.enter(id, &p_garnish)?;
            let garnish_data = rv.enter(id, &p_garnish_data)?;
            let glaze = rv.enter(id, &p_glaze)?;
            let glaze_data = rv.enter(id, &p_glaze_data)?;
            let mut io_a = rv.enter(id, &p_io_a)?;
            let mut io_b = rv.enter(id, &p_io_b)?;
            let mut io_c = rv.enter(id, &p_io_c)?;
            let (
                (file_a, data_a, sauce, mut sauce_data, plate_a, mut plate_data_a),
                (file_b, data_b, garnish, mut garnish_data, plate, mut plate_data),
                (file_c, data_c, glaze, mut glaze_data, plate_c, mut plate_data_c),
            ) = async {
                let [mut rack_a, mut rack_b, mut rack_c] = rack.par()?;
                let [mut cook_a, mut cook_b, mut cook_c] = cook.par()?;
                async {
                    vm_a.send::<Loan<BASE_FILE_A>>(file_a).await?;
                    let file = cook_a.recv::<Loan<BASE_FILE_A>>().await?;
                    vm_a.send::<Loan<BASE_DATA_A>>(data_a).await?;
                    let data = rack_a.recv::<Loan<BASE_DATA_A>>().await?;
                    vm_a.send::<Loan<INGREDIENT_FILE_A>>(sauce).await?;
                    let sauce = cook_a.recv::<Loan<INGREDIENT_FILE_A>>().await?;
                    vm_a.send::<Loan<INGREDIENT_DATA_A>>(sauce_data).await?;
                    let sauce_data = rack_a.recv::<Loan<INGREDIENT_DATA_A>>().await?;
                    vm_a.send::<Loan<COMBINE_FILE_A>>(plate_a).await?;
                    let plate = cook_a.recv::<Loan<COMBINE_FILE_A>>().await?;
                    vm_a.send::<Loan<COMBINE_DATA_A>>(plate_data_a).await?;
                    Ok::<_, ShellError>((
                        file,
                        data,
                        sauce,
                        sauce_data,
                        plate,
                        rack_a.recv::<Loan<COMBINE_DATA_A>>().await?,
                    ))
                };
                async {
                    vm_b.send::<Loan<BASE_FILE_B>>(file_b).await?;
                    let file = cook_b.recv::<Loan<BASE_FILE_B>>().await?;
                    vm_b.send::<Loan<BASE_DATA_B>>(data_b).await?;
                    let data = rack_b.recv::<Loan<BASE_DATA_B>>().await?;
                    vm_b.send::<Loan<INGREDIENT_FILE_B>>(garnish).await?;
                    let garnish = cook_b.recv::<Loan<INGREDIENT_FILE_B>>().await?;
                    vm_b.send::<Loan<INGREDIENT_DATA_B>>(garnish_data).await?;
                    let garnish_data = rack_b.recv::<Loan<INGREDIENT_DATA_B>>().await?;
                    vm_b.send::<Loan<COMBINE_FILE_B>>(plate).await?;
                    let plate = cook_b.recv::<Loan<COMBINE_FILE_B>>().await?;
                    vm_b.send::<Loan<COMBINE_DATA_B>>(plate_data).await?;
                    Ok::<_, ShellError>((
                        file,
                        data,
                        garnish,
                        garnish_data,
                        plate,
                        rack_b.recv::<Loan<COMBINE_DATA_B>>().await?,
                    ))
                };
                async {
                    vm_c.send::<Loan<BASE_FILE_C>>(file_c).await?;
                    let file = cook_c.recv::<Loan<BASE_FILE_C>>().await?;
                    vm_c.send::<Loan<BASE_DATA_C>>(data_c).await?;
                    let data = rack_c.recv::<Loan<BASE_DATA_C>>().await?;
                    vm_c.send::<Loan<INGREDIENT_FILE_C>>(glaze).await?;
                    let glaze = cook_c.recv::<Loan<INGREDIENT_FILE_C>>().await?;
                    vm_c.send::<Loan<INGREDIENT_DATA_C>>(glaze_data).await?;
                    let glaze_data = rack_c.recv::<Loan<INGREDIENT_DATA_C>>().await?;
                    vm_c.send::<Loan<COMBINE_FILE_C>>(plate_c).await?;
                    let plate = cook_c.recv::<Loan<COMBINE_FILE_C>>().await?;
                    vm_c.send::<Loan<COMBINE_DATA_C>>(plate_data_c).await?;
                    Ok::<_, ShellError>((
                        file,
                        data,
                        glaze,
                        glaze_data,
                        plate,
                        rack_c.recv::<Loan<COMBINE_DATA_C>>().await?,
                    ))
                };
            }
            .await?;
            rack.send::<Loan<OVEN_COOK>>(rv.enter(id, &p_oven_cook)?)
                .await?;
            rack.send::<Loan<STOVE_COOK>>(rv.enter(id, &p_stove_cook)?)
                .await?;
            let mut oven_cook = cook.recv::<Loan<OVEN_COOK>>().await?;
            let mut stove_cook = cook.recv::<Loan<STOVE_COOK>>().await?;
            let (mut data_a, mut data_b, mut data_c) = (data_a, data_b, data_c);
            hibana_runtime::race(
                async {
                    let _owners = async {
                        async {
                            contents::<BASE_DATA_A, 0>(&mut data_a).await?;
                        };
                        async {
                            contents::<BASE_DATA_B, 1>(&mut data_b).await?;
                        };
                        async {
                            contents::<BASE_DATA_C, 2>(&mut data_c).await?;
                        };

                        async {
                            contents::<INGREDIENT_DATA_A, 3>(&mut sauce_data).await?;
                        };
                        async {
                            contents::<INGREDIENT_DATA_B, 4>(&mut garnish_data).await?;
                        };
                        async {
                            contents::<INGREDIENT_DATA_C, 5>(&mut glaze_data).await?;
                        };
                        async {
                            contents::<COMBINE_DATA_A, 6>(&mut plate_data_a).await?;
                        };
                        async {
                            contents::<COMBINE_DATA_C, 8>(&mut plate_data_c).await?;
                        };
                        async {
                            contents::<COMBINE_DATA_B, 7>(&mut plate_data).await?;
                        };
                        async {
                            finish::<A, 36, 6>(finish_a, &effects).await?;
                        };
                        async {
                            finish::<B, 37, 7>(finish_b, &effects).await?;
                        };
                        async {
                            finish::<C, 38, 8>(finish_c, &effects).await?;
                        };
                        async {
                            private_io::run(&mut io_a, PrivateFs::new(terminal_a, bus, &FILES))
                                .await?;
                        };
                        async {
                            private_io::run(&mut io_b, PrivateFs::new(terminal_b, bus, &FILES))
                                .await?;
                        };
                        async {
                            private_io::run(&mut io_c, PrivateFs::new(terminal_c, bus, &FILES))
                                .await?;
                        };
                        async {
                            let (
                                (root_a, mut a, mut sauce, mut plate_a, sa),
                                (root_b, mut b, mut garnish, mut plate, sb),
                                (root_c, mut c, mut glaze, mut plate_c, sc),
                            ) = async {
                                async {
                                    let mut base_request = vec![0; GUEST_MEMORY_BYTES];
                                    let mut plate_request = vec![0; GUEST_MEMORY_BYTES];
                                    let mut sauce_request = vec![0; GUEST_MEMORY_BYTES];
                                    let files = ChoreoFsFiles::new(vm_a)
                                        .file(
                                            ChoreoFsFile::new(FILES[0], file_a)
                                                .write_as::<Submission<0>>(&mut base_request)
                                                .close_with::<Stored<0>>(),
                                        )?
                                        .file(
                                            ChoreoFsFile::new(FILES[1], sauce)
                                                .write_as::<Submission<3>>(&mut sauce_request)
                                                .close_with::<Stored<3>>(),
                                        )?
                                        .file(
                                            ChoreoFsFile::new(FILES[2], plate_a)
                                                .write_as::<CombineA>(&mut plate_request)
                                                .close_with::<Stored<6>>(),
                                        )?;
                                    let mut memory = vec![0; GUEST_MEMORY_BYTES];
                                    let mut storage = HibanaWasiGuestStorage::uninit();
                                    let (exit, files) = storage
                                        .init(&module, GuestMemory::new(&mut memory), files)?
                                        .run()
                                        .await?;
                                    let (mut root, (plate, (sauce, (base, ())))) =
                                        files.into_parts();
                                    let status = exit.status() as i32;
                                    root.send::<Exit>(&status).await?;
                                    Ok::<_, ShellError>((
                                        root,
                                        base.into_endpoint(),
                                        sauce.into_endpoint(),
                                        plate.into_endpoint(),
                                        status,
                                    ))
                                };
                                async {
                                    let mut base_request = vec![0; GUEST_MEMORY_BYTES];
                                    let mut plate_request = vec![0; GUEST_MEMORY_BYTES];
                                    let mut garnish_request = vec![0; GUEST_MEMORY_BYTES];
                                    let files = ChoreoFsFiles::new(vm_b)
                                        .file(
                                            ChoreoFsFile::new(FILES[0], file_b)
                                                .write_as::<Submission<1>>(&mut base_request)
                                                .close_with::<Stored<1>>(),
                                        )?
                                        .file(
                                            ChoreoFsFile::new(FILES[1], garnish)
                                                .write_as::<Submission<4>>(&mut garnish_request)
                                                .close_with::<Stored<4>>(),
                                        )?
                                        .file(
                                            ChoreoFsFile::new(FILES[2], plate)
                                                .write_as::<CombineB>(&mut plate_request)
                                                .close_with::<Stored<7>>(),
                                        )?;
                                    let mut memory = vec![0; GUEST_MEMORY_BYTES];
                                    let mut storage = HibanaWasiGuestStorage::uninit();
                                    let (exit, files) = storage
                                        .init(&module, GuestMemory::new(&mut memory), files)?
                                        .run()
                                        .await?;
                                    let (mut root, (plate, (garnish, (base, ())))) =
                                        files.into_parts();
                                    let status = exit.status() as i32;
                                    root.send::<Exit>(&status).await?;
                                    Ok::<_, ShellError>((
                                        root,
                                        base.into_endpoint(),
                                        garnish.into_endpoint(),
                                        plate.into_endpoint(),
                                        status,
                                    ))
                                };
                                async {
                                    let mut base_request = vec![0; GUEST_MEMORY_BYTES];
                                    let mut plate_request = vec![0; GUEST_MEMORY_BYTES];
                                    let mut glaze_request = vec![0; GUEST_MEMORY_BYTES];
                                    let files = ChoreoFsFiles::new(vm_c)
                                        .file(
                                            ChoreoFsFile::new(FILES[0], file_c)
                                                .write_as::<Submission<2>>(&mut base_request)
                                                .close_with::<Stored<2>>(),
                                        )?
                                        .file(
                                            ChoreoFsFile::new(FILES[1], glaze)
                                                .write_as::<Submission<5>>(&mut glaze_request)
                                                .close_with::<Stored<5>>(),
                                        )?
                                        .file(
                                            ChoreoFsFile::new(FILES[2], plate_c)
                                                .write_as::<CombineC>(&mut plate_request)
                                                .close_with::<Stored<8>>(),
                                        )?;
                                    let mut memory = vec![0; GUEST_MEMORY_BYTES];
                                    let mut storage = HibanaWasiGuestStorage::uninit();
                                    let (exit, files) = storage
                                        .init(&module, GuestMemory::new(&mut memory), files)?
                                        .run()
                                        .await?;
                                    let (mut root, (plate, (glaze, (base, ())))) =
                                        files.into_parts();
                                    let status = exit.status() as i32;
                                    root.send::<Exit>(&status).await?;
                                    Ok::<_, ShellError>((
                                        root,
                                        base.into_endpoint(),
                                        glaze.into_endpoint(),
                                        plate.into_endpoint(),
                                        status,
                                    ))
                                };
                            }
                            .await?;
                            async {
                                async {
                                    a.send::<FileExit>(&sa).await?;
                                };
                                async {
                                    b.send::<FileExit>(&sb).await?;
                                };
                                async {
                                    sauce.send::<FileExit>(&sa).await?;
                                };
                                async {
                                    garnish.send::<FileExit>(&sb).await?;
                                };
                                async {
                                    plate_a.send::<FileExit>(&sa).await?;
                                };
                                async {
                                    plate_c.send::<FileExit>(&sc).await?;
                                };
                                async {
                                    plate.send::<FileExit>(&sb).await?;
                                };
                                async {
                                    c.send::<FileExit>(&sc).await?;
                                };
                                async {
                                    glaze.send::<FileExit>(&sc).await?;
                                };
                                Ok::<(), ShellError>(())
                            }
                            .await?;
                            Ok::<_, ShellError>((
                                root_a, root_b, root_c, a, b, c, sauce, garnish, glaze, plate,
                                plate_a, plate_c,
                            ))
                        };
                    }
                    .await?;
                    Ok::<(), ShellError>(())
                },
                async {
                    async {
                        let (oven, stove) = async {
                            let [mut o, mut s] = rack.par()?;
                            async { Ok::<_, ShellError>(o.recv::<Loan<OVEN>>().await?) };
                            async { Ok::<_, ShellError>(s.recv::<Loan<STOVE>>().await?) };
                        }
                        .await?;
                        let mut oven = Some(oven);
                        let mut stove = Some(stove);
                        loop {
                            let next = rack.offer().await?;
                            match next.label() {
                                0 => {
                                    let args = next.recv::<Submission<0>>().await?;
                                    let oven_loan = match oven.take() {
                                        Some(owned) => owned,
                                        None => rack.recv::<Returned<OVEN>>().await?,
                                    };
                                    let stove_loan = match stove.take() {
                                        Some(owned) => owned,
                                        None => rack.recv::<Returned<STOVE>>().await?,
                                    };
                                    async {
                                        let [mut o, mut s] = rack.par()?;
                                        async {
                                            o.send::<Grant<OVEN, 9>>(oven_loan).await?;
                                        };
                                        async {
                                            s.send::<Grant<STOVE, 10>>(stove_loan).await?;
                                        };
                                        Ok::<(), ShellError>(())
                                    }
                                    .await?;
                                    async {
                                        let [mut o, mut s] = rack.par()?;
                                        async {
                                            o.send::<Work<9, 0>>(&args).await?;
                                        };
                                        async {
                                            s.send::<Work<10, 0>>(&args).await?;
                                        };
                                        Ok::<(), ShellError>(())
                                    }
                                    .await?;
                                }
                                1 => {
                                    let args = next.recv::<Submission<1>>().await?;
                                    let oven_loan = match oven.take() {
                                        Some(owned) => owned,
                                        None => rack.recv::<Returned<OVEN>>().await?,
                                    };
                                    let stove_loan = match stove.take() {
                                        Some(owned) => owned,
                                        None => rack.recv::<Returned<STOVE>>().await?,
                                    };
                                    async {
                                        let [mut o, mut s] = rack.par()?;
                                        async {
                                            o.send::<Grant<OVEN, 11>>(oven_loan).await?;
                                        };
                                        async {
                                            s.send::<Grant<STOVE, 12>>(stove_loan).await?;
                                        };
                                        Ok::<(), ShellError>(())
                                    }
                                    .await?;
                                    async {
                                        let [mut o, mut s] = rack.par()?;
                                        async {
                                            o.send::<Work<11, 1>>(&args).await?;
                                        };
                                        async {
                                            s.send::<Work<12, 1>>(&args).await?;
                                        };
                                        Ok::<(), ShellError>(())
                                    }
                                    .await?;
                                }
                                2 => {
                                    let args = next.recv::<Submission<2>>().await?;
                                    let appliance = match oven.take() {
                                        Some(owned) => owned,
                                        None => rack.recv::<Returned<OVEN>>().await?,
                                    };
                                    rack.send::<Grant<OVEN, 13>>(appliance).await?;
                                    rack.send::<Work<13, 2>>(&args).await?;
                                }
                                3 => {
                                    let args = next.recv::<Submission<3>>().await?;
                                    let appliance = match stove.take() {
                                        Some(owned) => owned,
                                        None => rack.recv::<Returned<STOVE>>().await?,
                                    };
                                    rack.send::<Grant<STOVE, 15>>(appliance).await?;
                                    rack.send::<Work<15, 3>>(&args).await?;
                                }
                                4 => {
                                    let args = next.recv::<Submission<4>>().await?;
                                    let appliance = match stove.take() {
                                        Some(owned) => owned,
                                        None => rack.recv::<Returned<STOVE>>().await?,
                                    };
                                    rack.send::<Grant<STOVE, 16>>(appliance).await?;
                                    rack.send::<Work<16, 4>>(&args).await?;
                                }
                                5 => {
                                    let args = next.recv::<Submission<5>>().await?;
                                    let appliance = match oven.take() {
                                        Some(owned) => owned,
                                        None => rack.recv::<Returned<OVEN>>().await?,
                                    };
                                    rack.send::<Grant<OVEN, 14>>(appliance).await?;
                                    rack.send::<Work<14, 5>>(&args).await?;
                                }
                                label if label == Returned::<OVEN>::LOGICAL_LABEL => {
                                    oven = Some(next.recv::<Returned<OVEN>>().await?);
                                }
                                label if label == Returned::<STOVE>::LOGICAL_LABEL => {
                                    stove = Some(next.recv::<Returned<STOVE>>().await?);
                                }
                                _ => {
                                    return Err(ShellError::message(
                                        "unexpected kitchen rack request",
                                    ));
                                }
                            }
                        }
                    };
                    async {
                        async {
                            let [mut o, mut s] = cook.par()?;
                            async {
                                o.send::<Loan<OVEN>>(oven).await?;
                            };
                            async {
                                s.send::<Loan<STOVE>>(stove).await?;
                            };
                            Ok::<(), ShellError>(())
                        }
                        .await?;
                        loop {
                            let label = cook.offer().await?.label();
                            match label {
                                9 | 10 => {
                                    let (mut oven, mut stove) = async {
                                        let [mut o, mut s] = cook.par()?;
                                        async {
                                            Ok::<_, ShellError>(o.recv::<Grant<OVEN, 9>>().await?)
                                        };
                                        async {
                                            Ok::<_, ShellError>(s.recv::<Grant<STOVE, 10>>().await?)
                                        };
                                    }
                                    .await?;
                                    let (left, right) = async {
                                        async {
                                            Ok::<_, ShellError>(oven.recv::<Work<9, 0>>().await?)
                                        };
                                        async {
                                            Ok::<_, ShellError>(stove.recv::<Work<10, 0>>().await?)
                                        };
                                    }
                                    .await?;
                                    let args = imp::decode(left.as_bytes())?;
                                    let actual = effects.apply_pair(left, right).await?;
                                    imp::completed(
                                        "prepare_base_dish",
                                        imp::CHEFS[0],
                                        &args,
                                        &actual,
                                    )?;
                                    let reply = imp::encode(&actual)?;
                                    async {
                                        let [mut file, mut o, mut s] = cook.par()?;
                                        async {
                                            file.send::<FileResult<0>>(&reply.as_slice()).await?;
                                        };
                                        async {
                                            o.send::<Returned<OVEN>>(oven).await?;
                                        };
                                        async {
                                            s.send::<Returned<STOVE>>(stove).await?;
                                        };
                                        Ok::<(), ShellError>(())
                                    }
                                    .await?;
                                }
                                11 | 12 => {
                                    let (mut oven, mut stove) = async {
                                        let [mut o, mut s] = cook.par()?;
                                        async {
                                            Ok::<_, ShellError>(o.recv::<Grant<OVEN, 11>>().await?)
                                        };
                                        async {
                                            Ok::<_, ShellError>(s.recv::<Grant<STOVE, 12>>().await?)
                                        };
                                    }
                                    .await?;
                                    let (left, right) = async {
                                        async {
                                            Ok::<_, ShellError>(oven.recv::<Work<11, 1>>().await?)
                                        };
                                        async {
                                            Ok::<_, ShellError>(stove.recv::<Work<12, 1>>().await?)
                                        };
                                    }
                                    .await?;
                                    let args = imp::decode(left.as_bytes())?;
                                    let actual = effects.apply_pair(left, right).await?;
                                    imp::completed(
                                        "prepare_base_dish",
                                        imp::CHEFS[1],
                                        &args,
                                        &actual,
                                    )?;
                                    let reply = imp::encode(&actual)?;
                                    async {
                                        let [mut file, mut o, mut s] = cook.par()?;
                                        async {
                                            file.send::<FileResult<1>>(&reply.as_slice()).await?;
                                        };
                                        async {
                                            o.send::<Returned<OVEN>>(oven).await?;
                                        };
                                        async {
                                            s.send::<Returned<STOVE>>(stove).await?;
                                        };
                                        Ok::<(), ShellError>(())
                                    }
                                    .await?;
                                }
                                _ => {
                                    return Err(ShellError::message(
                                        "unexpected paired cooking request",
                                    ));
                                }
                            }
                        }
                    };
                    async {
                        loop {
                            let grant = oven_cook.offer().await?;
                            let (mut appliance, actual) = match grant.label() {
                                13 => {
                                    let mut appliance = grant.recv::<Grant<OVEN, 13>>().await?;
                                    let request = appliance.recv::<Work<13, 2>>().await?;
                                    let args = imp::decode(request.as_bytes())?;
                                    let actual = effects.apply(request).await?;
                                    imp::completed(
                                        "prepare_base_dish",
                                        imp::CHEFS[2],
                                        &args,
                                        &actual,
                                    )?;
                                    (appliance, actual)
                                }
                                14 => {
                                    let mut appliance = grant.recv::<Grant<OVEN, 14>>().await?;
                                    let request = appliance.recv::<Work<14, 5>>().await?;
                                    let args = imp::decode(request.as_bytes())?;
                                    let actual = effects.apply(request).await?;
                                    imp::completed(
                                        "prepare_ingredient",
                                        imp::CHEFS[2],
                                        &args,
                                        &actual,
                                    )?;
                                    (appliance, actual)
                                }
                                _ => return Err(ShellError::message("unexpected oven recipe")),
                            };
                            let reply = imp::encode(&actual)?;
                            appliance.send::<Reply<OVEN>>(&reply.as_slice()).await?;
                            oven_cook.send::<Returned<OVEN>>(appliance).await?;
                        }
                    };
                    async {
                        loop {
                            let grant = stove_cook.offer().await?;
                            let (mut appliance, actual) = match grant.label() {
                                15 => {
                                    let mut appliance = grant.recv::<Grant<STOVE, 15>>().await?;
                                    let request = appliance.recv::<Work<15, 3>>().await?;
                                    let args = imp::decode(request.as_bytes())?;
                                    let actual = effects.apply(request).await?;
                                    imp::completed(
                                        "prepare_ingredient",
                                        imp::CHEFS[0],
                                        &args,
                                        &actual,
                                    )?;
                                    (appliance, actual)
                                }
                                16 => {
                                    let mut appliance = grant.recv::<Grant<STOVE, 16>>().await?;
                                    let request = appliance.recv::<Work<16, 4>>().await?;
                                    let args = imp::decode(request.as_bytes())?;
                                    let actual = effects.apply(request).await?;
                                    imp::completed(
                                        "prepare_ingredient",
                                        imp::CHEFS[1],
                                        &args,
                                        &actual,
                                    )?;
                                    (appliance, actual)
                                }
                                _ => return Err(ShellError::message("unexpected stove recipe")),
                            };
                            let reply = imp::encode(&actual)?;
                            appliance.send::<Reply<STOVE>>(&reply.as_slice()).await?;
                            stove_cook.send::<Returned<STOVE>>(appliance).await?;
                        }
                    };
                    Ok::<(), ShellError>(())
                },
            )
            .await
        },
        io.run(bus),
    )
    .await;
    bus.checkpoint(SESSION, producer.checkpoint());
    io.finish(
        bus,
        result,
        Some("12M: three bases, three ingredients and three finished dishes"),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::imp::bus::Bus;

    #[hibana_runtime::main]
    #[test]
    async fn fresh_oven_loans_can_finish_while_a_stove_order_is_outstanding() -> ShellResult<()> {
        let mounts = g::par(
            g::seq(
                g::send::<C_VM, RACK, Loan<INGREDIENT_FILE_C>>(),
                g::send::<C_VM, RACK, Loan<INGREDIENT_DATA_C>>(),
            ),
            g::seq(
                g::seq(
                    g::send::<A_VM, RACK, Loan<INGREDIENT_FILE_A>>(),
                    g::send::<A_VM, RACK, Loan<INGREDIENT_DATA_A>>(),
                ),
                g::send::<A_VM, RACK, Loan<BASE_FILE_A>>(),
            ),
        );
        let glaze =
            single::<INGREDIENT_FILE_C, INGREDIENT_DATA_C, 5, OVEN, 14>(appliance_result::<
                INGREDIENT_FILE_C,
                INGREDIENT_DATA_C,
                5,
                OVEN,
            >());
        let sauce =
            single::<INGREDIENT_FILE_A, INGREDIENT_DATA_A, 3, STOVE, 15>(appliance_result::<
                INGREDIENT_FILE_A,
                INGREDIENT_DATA_A,
                3,
                STOVE,
            >());
        let oven_grant = g::send::<RACK, COOKING, Grant<OVEN, 9>>();
        let stove_grant = g::send::<RACK, COOKING, Grant<STOVE, 10>>();
        let grants = g::par(
            g::route(g::seq(glaze.roll(), oven_grant), oven_grant),
            g::route(g::seq(sauce.roll(), stove_grant), stove_grant),
        );
        let source = g::seq(
            mounts,
            g::seq(
                g::par(grants, g::send::<BASE_FILE_A, COOKING, Submission<0>>()),
                g::seq(
                    g::par(
                        g::send::<COOKING, OVEN, Work<9, 0>>(),
                        g::send::<COOKING, STOVE, Work<10, 0>>(),
                    ),
                    g::seq(
                        g::par(
                            g::send::<OVEN, COOKING, Reply<OVEN>>(),
                            g::send::<STOVE, COOKING, Reply<STOVE>>(),
                        ),
                        g::par(
                            g::send::<COOKING, BASE_FILE_A, FileResult<0>>(),
                            returns::<COOKING>(),
                        ),
                    ),
                ),
            ),
        );
        assert_eq!(g::diagnose(&source), None);
        let (rack, cook, oven, stove) = (
            project::<RACK>(&source),
            project::<COOKING>(&source),
            project::<OVEN>(&source),
            project::<STOVE>(&source),
        );
        let (a, sauce_file, sauce_data) = (
            project::<A_VM>(&source),
            project::<INGREDIENT_FILE_A>(&source),
            project::<INGREDIENT_DATA_A>(&source),
        );
        let (c, glaze_file, glaze_data) = (
            project::<C_VM>(&source),
            project::<INGREDIENT_FILE_C>(&source),
            project::<INGREDIENT_DATA_C>(&source),
        );
        let id = SessionId::new(SESSION);
        let appetizer = project::<BASE_FILE_A>(&source);
        for oven_orders in [4, 0] {
            let (bus, _io, []) = Bus::open(
                [],
                [
                    OVEN,
                    STOVE,
                    INGREDIENT_FILE_A,
                    INGREDIENT_DATA_A,
                    INGREDIENT_FILE_C,
                    INGREDIENT_DATA_C,
                    BASE_FILE_A,
                ]
                .map(|role| (id, role)),
            );
            let records = std::cell::Cell::new(Vec::new());
            let observe = |event| {
                let mut buffer = records.take();
                buffer.push(<[u8; 16]>::from(event));
                records.set(buffer);
            };
            let mut slab = vec![0; 64 * 1024];
            let mut storage = SessionKitStorage::uninit();
            let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
            let evidence = std::env::var_os("CHOREOFIX_KITCHEN_LOAN_CAPTURE");
            if evidence.is_some() {
                rv.observe(&observe);
            }
            let projection = hibana::runtime::tap::projected(&rack);
            hibana_runtime::race(
                async {
                    let mut a = rv.enter(id, &a)?;
                    let mut c = rv.enter(id, &c)?;
                    let mut rack = rv.enter(id, &rack)?;
                    let mut cook = rv.enter(id, &cook)?;
                    let mut oven = rv.enter(id, &oven)?;
                    let stove = rv.enter(id, &stove)?;
                    a.send::<Loan<INGREDIENT_FILE_A>>(rv.enter(id, &sauce_file)?)
                        .await?;
                    a.send::<Loan<INGREDIENT_DATA_A>>(rv.enter(id, &sauce_data)?)
                        .await?;
                    a.send::<Loan<BASE_FILE_A>>(rv.enter(id, &appetizer)?)
                        .await?;
                    c.send::<Loan<INGREDIENT_FILE_C>>(rv.enter(id, &glaze_file)?)
                        .await?;
                    c.send::<Loan<INGREDIENT_DATA_C>>(rv.enter(id, &glaze_data)?)
                        .await?;
                    let mut sauce_file = rack.recv::<Loan<INGREDIENT_FILE_A>>().await?;
                    let mut sauce_data = rack.recv::<Loan<INGREDIENT_DATA_A>>().await?;
                    let mut appetizer = rack.recv::<Loan<BASE_FILE_A>>().await?;
                    let mut glaze_file = rack.recv::<Loan<INGREDIENT_FILE_C>>().await?;
                    let mut glaze_data = rack.recv::<Loan<INGREDIENT_DATA_C>>().await?;

                    let sauce = imp::encode(&imp::expected(3).unwrap())?;
                    let glaze = imp::encode(&imp::expected(5).unwrap())?;
                    sauce_file
                        .send::<Submission<3>>(&imp::Arguments::from_bytes(&sauce)?)
                        .await?;
                    let order = cook.recv::<Submission<3>>().await?;
                    rack.send::<Grant<STOVE, 15>>(stove).await?;
                    let mut stove = cook.recv::<Grant<STOVE, 15>>().await?;
                    stove.send::<Work<15, 3>>(&order).await?;
                    assert_eq!(sauce_data.recv::<Work<15, 3>>().await?.as_bytes(), sauce);

                    // A paired order can arrive while the stove is occupied.
                    let base = imp::encode(&imp::expected(0).unwrap())?;
                    appetizer
                        .send::<Submission<0>>(&imp::Arguments::from_bytes(&base)?)
                        .await?;
                    let paired = cook.recv::<Submission<0>>().await?;

                    for (visit, reply) in [b"first".as_slice(), b"second", b"third", b"fourth"]
                        .into_iter()
                        .take(oven_orders)
                        .enumerate()
                    {
                        bus.transport.take_observations().for_each(drop);
                        let request = imp::Arguments::<5, true>::from_bytes(&glaze)?;
                        let ((), order) = async {
                            async { rack.send::<Grant<OVEN, 14>>(oven).await };
                            async {
                                hibana_runtime::yield_now().await;
                                assert!(
                                    !bus.transport
                                        .take_observations()
                                        .any(|row| row["action"] == "send")
                                );
                                glaze_file.send::<Submission<5>>(&request).await?;
                                cook.recv::<Submission<5>>().await
                            };
                        }
                        .await?;
                        let mut borrowed = cook.recv::<Grant<OVEN, 14>>().await?;
                        borrowed.send::<Work<14, 5>>(&order).await?;
                        assert_eq!(glaze_data.recv::<Work<14, 5>>().await?.as_bytes(), glaze);
                        // The first three oven orders finish during the original stove loan.
                        // The next stove order starts while the fourth oven loan is still in use.
                        if visit == 3 {
                            sauce_data
                                .send::<Reply<STOVE>>(&b"first sauce".as_slice())
                                .await?;
                            assert_eq!(cook.recv::<Reply<STOVE>>().await?, b"first sauce");
                            sauce_data.send::<Stored<3>>(&()).await?;
                            sauce_file.recv::<Stored<3>>().await?;
                            cook.send::<Returned<STOVE>>(stove).await?;
                            let returned = rack.recv::<Returned<STOVE>>().await?;
                            sauce_file
                                .send::<Submission<3>>(&imp::Arguments::from_bytes(&sauce)?)
                                .await?;
                            let next = cook.recv::<Submission<3>>().await?;
                            rack.send::<Grant<STOVE, 15>>(returned).await?;
                            stove = cook.recv::<Grant<STOVE, 15>>().await?;
                            stove.send::<Work<15, 3>>(&next).await?;
                            assert_eq!(sauce_data.recv::<Work<15, 3>>().await?.as_bytes(), sauce);
                        }
                        glaze_data.send::<Reply<OVEN>>(&reply).await?;
                        assert_eq!(cook.recv::<Reply<OVEN>>().await?, reply);
                        glaze_data.send::<Stored<5>>(&()).await?;
                        glaze_file.recv::<Stored<5>>().await?;
                        cook.send::<Returned<OVEN>>(borrowed).await?;
                        oven = rack.recv::<Returned<OVEN>>().await?;
                    }
                    sauce_data
                        .send::<Reply<STOVE>>(&b"sauce".as_slice())
                        .await?;
                    assert_eq!(cook.recv::<Reply<STOVE>>().await?, b"sauce");
                    sauce_data.send::<Stored<3>>(&()).await?;
                    sauce_file.recv::<Stored<3>>().await?;
                    cook.send::<Returned<STOVE>>(stove).await?;
                    let stove = rack.recv::<Returned<STOVE>>().await?;
                    let stove = if oven_orders == 0 {
                        sauce_file
                            .send::<Submission<3>>(&imp::Arguments::from_bytes(&sauce)?)
                            .await?;
                        let next = cook.recv::<Submission<3>>().await?;
                        rack.send::<Grant<STOVE, 15>>(stove).await?;
                        let mut stove = cook.recv::<Grant<STOVE, 15>>().await?;
                        stove.send::<Work<15, 3>>(&next).await?;
                        assert_eq!(sauce_data.recv::<Work<15, 3>>().await?.as_bytes(), sauce);
                        sauce_data
                            .send::<Reply<STOVE>>(&b"second sauce".as_slice())
                            .await?;
                        assert_eq!(cook.recv::<Reply<STOVE>>().await?, b"second sauce");
                        sauce_data.send::<Stored<3>>(&()).await?;
                        sauce_file.recv::<Stored<3>>().await?;
                        cook.send::<Returned<STOVE>>(stove).await?;
                        rack.recv::<Returned<STOVE>>().await?
                    } else {
                        stove
                    };
                    rack.send::<Grant<OVEN, 9>>(oven).await?;
                    rack.send::<Grant<STOVE, 10>>(stove).await?;
                    let mut oven = cook.recv::<Grant<OVEN, 9>>().await?;
                    let mut stove = cook.recv::<Grant<STOVE, 10>>().await?;
                    cook.send::<Work<9, 0>>(&paired).await?;
                    cook.send::<Work<10, 0>>(&paired).await?;
                    assert_eq!(oven.recv::<Work<9, 0>>().await?.as_bytes(), base);
                    assert_eq!(stove.recv::<Work<10, 0>>().await?.as_bytes(), base);
                    let reply = b"appetizer".as_slice();
                    oven.send::<Reply<OVEN>>(&reply).await?;
                    stove.send::<Reply<STOVE>>(&reply).await?;
                    assert_eq!(cook.recv::<Reply<OVEN>>().await?, reply);
                    assert_eq!(cook.recv::<Reply<STOVE>>().await?, reply);
                    cook.send::<FileResult<0>>(&reply).await?;
                    assert_eq!(appetizer.recv::<FileResult<0>>().await?, reply);
                    cook.send::<Returned<OVEN>>(oven).await?;
                    cook.send::<Returned<STOVE>>(stove).await?;
                    let _oven = rack.recv::<Returned<OVEN>>().await?;
                    let _stove = rack.recv::<Returned<STOVE>>().await?;
                    Ok::<(), ShellError>(())
                },
                hibana_runtime::host::deadline(std::time::Duration::from_secs(3)),
            )
            .await?;
            if let Some(path) = evidence {
                use std::{fs, io::Write, path::PathBuf};
                let mut directory = PathBuf::from(path);
                if oven_orders == 0 {
                    directory.push("stove-only");
                }
                fs::create_dir(&directory)?;
                let checkpoint = rv.tap().checkpoint().expect("producer ordinal");
                let captured = records.take();
                assert_eq!(captured.len(), checkpoint as usize);
                let mut protocol = fs::File::create_new(directory.join("protocol.bin"))?;
                for row in projection {
                    protocol.write_all(&<[u8; 16]>::from(row))?;
                }
                fs::write(directory.join("capture.bin"), captured.as_flattened())?;
                fs::write(directory.join("checkpoint"), checkpoint.to_string())?;
            }
        }
        Ok(())
    }
}
