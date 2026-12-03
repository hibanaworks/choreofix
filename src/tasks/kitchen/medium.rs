//! 12M appliance orders and independent dishes made from their two prepared materials.
use super::{equipment::*, global::*, imp};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, file_metadata, private_io},
    imp::{
        bus::Bus,
        private_fs::PrivateFs,
        service::{ReceivedEffects, ResourceEffects},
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
        g::send::<VM, RACK, Loan<FILE>>(),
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

const SESSION: u32 = super::equipment::SESSION;

fn appliance_work<const DATA: u8, const OP: u8, const DEVICE: u8, const GRANT: u8>()
-> impl Projectable + Copy {
    g::seq(
        g::send::<RACK, COOKING, Grant<DEVICE, GRANT>>(),
        g::send::<DEVICE, DATA, Work<GRANT, OP>>(),
    )
}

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

// At the first reply its appliance becomes available. The other reply or a
// fresh order on the released appliance can arrive next.
fn alongside<const FILE: u8, const DATA: u8, const OP: u8, const DEVICE: u8, const GRANT: u8>(
    first_result: impl Projectable + Copy,
    first_orders: impl Projectable + Copy,
    second_orders: impl Projectable + Copy,
) -> impl Projectable + Copy {
    let second_result = appliance_result::<FILE, DATA, OP, DEVICE>();
    single::<FILE, DATA, OP, DEVICE, GRANT>(g::route(
        g::seq(
            first_result,
            g::route(second_result, g::par(first_orders, second_result)),
        ),
        g::seq(
            second_result,
            g::route(first_result, g::par(second_orders, first_result)),
        ),
    ))
}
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
    let dessert = appliance_result::<BASE_FILE_C, BASE_DATA_C, 2, OVEN>();
    let glaze = appliance_result::<INGREDIENT_FILE_C, INGREDIENT_DATA_C, 5, OVEN>();
    let sauce = appliance_result::<INGREDIENT_FILE_A, INGREDIENT_DATA_A, 3, STOVE>();
    let garnish = appliance_result::<INGREDIENT_FILE_B, INGREDIENT_DATA_B, 4, STOVE>();
    let stove_orders = g::route(
        single::<INGREDIENT_FILE_A, INGREDIENT_DATA_A, 3, STOVE, 15>(sauce),
        single::<INGREDIENT_FILE_B, INGREDIENT_DATA_B, 4, STOVE, 16>(garnish),
    )
    .roll();
    let oven_orders = g::route(
        single::<BASE_FILE_C, BASE_DATA_C, 2, OVEN, 13>(dessert),
        single::<INGREDIENT_FILE_C, INGREDIENT_DATA_C, 5, OVEN, 14>(glaze),
    )
    .roll();
    let order = g::route(
        g::seq(
            preparation::<BASE_FILE_A, COOKING, 0, 9, 10>(),
            g::par(
                stored::<BASE_DATA_A, BASE_FILE_A, 0>(),
                returns::<COOKING>(),
            ),
        ),
        g::route(
            g::seq(
                preparation::<BASE_FILE_B, COOKING, 1, 11, 12>(),
                g::par(
                    stored::<BASE_DATA_B, BASE_FILE_B, 1>(),
                    returns::<COOKING>(),
                ),
            ),
            g::route(
                single::<BASE_FILE_C, BASE_DATA_C, 2, OVEN, 13>(g::route(
                    dessert,
                    g::route(
                        alongside::<INGREDIENT_FILE_A, INGREDIENT_DATA_A, 3, STOVE, 15>(
                            dessert,
                            oven_orders,
                            stove_orders,
                        ),
                        alongside::<INGREDIENT_FILE_B, INGREDIENT_DATA_B, 4, STOVE, 16>(
                            dessert,
                            oven_orders,
                            stove_orders,
                        ),
                    ),
                )),
                g::route(
                    single::<INGREDIENT_FILE_C, INGREDIENT_DATA_C, 5, OVEN, 14>(g::route(
                        glaze,
                        g::route(
                            alongside::<INGREDIENT_FILE_A, INGREDIENT_DATA_A, 3, STOVE, 15>(
                                glaze,
                                oven_orders,
                                stove_orders,
                            ),
                            alongside::<INGREDIENT_FILE_B, INGREDIENT_DATA_B, 4, STOVE, 16>(
                                glaze,
                                oven_orders,
                                stove_orders,
                            ),
                        ),
                    )),
                    g::route(
                        single::<INGREDIENT_FILE_A, INGREDIENT_DATA_A, 3, STOVE, 15>(g::route(
                            sauce,
                            g::route(
                                alongside::<BASE_FILE_C, BASE_DATA_C, 2, OVEN, 13>(
                                    sauce,
                                    stove_orders,
                                    oven_orders,
                                ),
                                alongside::<INGREDIENT_FILE_C, INGREDIENT_DATA_C, 5, OVEN, 14>(
                                    sauce,
                                    stove_orders,
                                    oven_orders,
                                ),
                            ),
                        )),
                        single::<INGREDIENT_FILE_B, INGREDIENT_DATA_B, 4, STOVE, 16>(g::route(
                            garnish,
                            g::route(
                                alongside::<BASE_FILE_C, BASE_DATA_C, 2, OVEN, 13>(
                                    garnish,
                                    stove_orders,
                                    oven_orders,
                                ),
                                alongside::<INGREDIENT_FILE_C, INGREDIENT_DATA_C, 5, OVEN, 14>(
                                    garnish,
                                    stove_orders,
                                    oven_orders,
                                ),
                            ),
                        )),
                    ),
                ),
            ),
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
    let retire = g::seq(
        close,
        g::par(
            g::send::<RACK, COOKING, Loan<OVEN>>(),
            g::send::<RACK, COOKING, Loan<STOVE>>(),
        ),
    );
    let orders = g::route(g::seq(order.roll(), retire), retire);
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
    g::seq(
        mounts,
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
    effects: &impl ReceivedEffects,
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
            label @ 13..=16 => {
                let actual = match label {
                    13 => effects.apply(next.recv::<Work<13, 2>>().await?).await?,
                    14 => effects.apply(next.recv::<Work<14, 5>>().await?).await?,
                    15 => effects.apply(next.recv::<Work<15, 3>>().await?).await?,
                    _ => effects.apply(next.recv::<Work<16, 4>>().await?).await?,
                };
                let (chef, tool) = (
                    usize::from(OP % 3),
                    if OP == 2 {
                        "prepare_base_dish"
                    } else {
                        "prepare_ingredient"
                    },
                );
                let args = imp::expected(OP)
                    .ok_or_else(|| ShellError::message("unknown appliance recipe"))?;
                imp::completed(tool, imp::CHEFS[chef], &args, &actual)?;
                bytes = imp::encode(&actual)?;
                if matches!(label, 13 | 14) {
                    data.send::<Reply<OVEN>>(&bytes.as_slice()).await?;
                } else {
                    data.send::<Reply<STOVE>>(&bytes.as_slice()).await?;
                }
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
        "roles":{"INGREDIENT_FILE_B":INGREDIENT_FILE_B,"INGREDIENT_DATA_B":INGREDIENT_DATA_B,"INGREDIENT_FILE_A":INGREDIENT_FILE_A,"INGREDIENT_DATA_A":INGREDIENT_DATA_A,"CHEF_A":A,"CHEF_B":B,"CHEF_C":C,"COMBINE_FILE_A":COMBINE_FILE_A,"COMBINE_DATA_A":COMBINE_DATA_A,"COMBINE_FILE_C":COMBINE_FILE_C,"COMBINE_DATA_C":COMBINE_DATA_C,"COMBINE_FILE_B":COMBINE_FILE_B,"COMBINE_DATA_B":COMBINE_DATA_B,"RACK":RACK,"COOKING":COOKING,"OVEN":OVEN,"STOVE":STOVE,"BASE_DATA_A":BASE_DATA_A,"BASE_DATA_B":BASE_DATA_B,"BASE_FILE_A":BASE_FILE_A,"BASE_FILE_B":BASE_FILE_B,"A_VM":A_VM,"B_VM":B_VM,"A_IO":A_IO,"B_IO":B_IO,"BASE_DATA_C":BASE_DATA_C,"BASE_FILE_C":BASE_FILE_C,"INGREDIENT_FILE_C":INGREDIENT_FILE_C,"INGREDIENT_DATA_C":INGREDIENT_DATA_C,"C_VM":C_VM,"C_IO":C_IO},
        "labels":{"IngredientIntentB":Submission::<4>::LOGICAL_LABEL,"IngredientResultB":FileResult::<4>::LOGICAL_LABEL,"IngredientStoveRequestB":Work::<16,4>::LOGICAL_LABEL,"IngredientIntentA":Submission::<3>::LOGICAL_LABEL,"IngredientResultA":FileResult::<3>::LOGICAL_LABEL,"IngredientStoveRequestA":Work::<15,3>::LOGICAL_LABEL,"CombineA":CombineA::LOGICAL_LABEL,"DishA":FileResult::<6>::LOGICAL_LABEL,"CombineC":CombineC::LOGICAL_LABEL,"DishC":FileResult::<8>::LOGICAL_LABEL,"CombineB":CombineB::LOGICAL_LABEL,"DishB":FileResult::<7>::LOGICAL_LABEL,"SampleBase":SampleBase::LOGICAL_LABEL,"SampleIngredient":SampleIngredient::LOGICAL_LABEL,"SampledBase":SampledBase::LOGICAL_LABEL,"SampledIngredient":SampledIngredient::LOGICAL_LABEL,"Stock":Loan::<OVEN>::LOGICAL_LABEL,"BaseIntentA":Submission::<0>::LOGICAL_LABEL,"BaseIntentB":Submission::<1>::LOGICAL_LABEL,"BaseResultA":FileResult::<0>::LOGICAL_LABEL,"BaseResultB":FileResult::<1>::LOGICAL_LABEL,
        "BaseOvenRequestA":Work::<9,0>::LOGICAL_LABEL,"BaseStoveRequestA":Work::<10,0>::LOGICAL_LABEL,
        "BaseOvenRequestB":Work::<11,1>::LOGICAL_LABEL,"BaseStoveRequestB":Work::<12,1>::LOGICAL_LABEL,
        "BaseIntentC":Submission::<2>::LOGICAL_LABEL,"BaseResultC":FileResult::<2>::LOGICAL_LABEL,"BaseOvenRequestC":Work::<13,2>::LOGICAL_LABEL,"IngredientIntentC":Submission::<5>::LOGICAL_LABEL,"IngredientResultC":FileResult::<5>::LOGICAL_LABEL,"IngredientOvenRequestC":Work::<14,5>::LOGICAL_LABEL,"OvenReply":Reply::<OVEN>::LOGICAL_LABEL,"StoveReply":Reply::<STOVE>::LOGICAL_LABEL},
        "programs":[rows(&p_garnish),rows(&p_garnish_data),rows(&p_sauce),rows(&p_sauce_data),rows(&p_finish_a),rows(&p_finish_b),rows(&p_finish_c),rows(&p_plate_a),rows(&p_plate_data_a),rows(&p_plate_c),rows(&p_plate_data_c),rows(&p_plate),rows(&p_plate_data),rows(&p_rack),rows(&p_cook),rows(&p_oven),rows(&p_stove),rows(&p_data_a),rows(&p_data_b),rows(&p_file_a),rows(&p_file_b),rows(&p_vm_a),rows(&p_vm_b),rows(&p_io_a),rows(&p_io_b),rows(&p_data_c),rows(&p_file_c),rows(&p_glaze),rows(&p_glaze_data),rows(&p_vm_c),rows(&p_io_c)]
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
    let result =
        hibana_runtime::race(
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
                    async {
                        vm_a.send::<Loan<BASE_FILE_A>>(file_a).await?;
                        let file = rack_a.recv::<Loan<BASE_FILE_A>>().await?;
                        vm_a.send::<Loan<BASE_DATA_A>>(data_a).await?;
                        let data = rack_a.recv::<Loan<BASE_DATA_A>>().await?;
                        vm_a.send::<Loan<INGREDIENT_FILE_A>>(sauce).await?;
                        let sauce = rack_a.recv::<Loan<INGREDIENT_FILE_A>>().await?;
                        vm_a.send::<Loan<INGREDIENT_DATA_A>>(sauce_data).await?;
                        let sauce_data = rack_a.recv::<Loan<INGREDIENT_DATA_A>>().await?;
                        vm_a.send::<Loan<COMBINE_FILE_A>>(plate_a).await?;
                        let plate = rack_a.recv::<Loan<COMBINE_FILE_A>>().await?;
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
                        let file = rack_b.recv::<Loan<BASE_FILE_B>>().await?;
                        vm_b.send::<Loan<BASE_DATA_B>>(data_b).await?;
                        let data = rack_b.recv::<Loan<BASE_DATA_B>>().await?;
                        vm_b.send::<Loan<INGREDIENT_FILE_B>>(garnish).await?;
                        let garnish = rack_b.recv::<Loan<INGREDIENT_FILE_B>>().await?;
                        vm_b.send::<Loan<INGREDIENT_DATA_B>>(garnish_data).await?;
                        let garnish_data = rack_b.recv::<Loan<INGREDIENT_DATA_B>>().await?;
                        vm_b.send::<Loan<COMBINE_FILE_B>>(plate).await?;
                        let plate = rack_b.recv::<Loan<COMBINE_FILE_B>>().await?;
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
                        let file = rack_c.recv::<Loan<BASE_FILE_C>>().await?;
                        vm_c.send::<Loan<BASE_DATA_C>>(data_c).await?;
                        let data = rack_c.recv::<Loan<BASE_DATA_C>>().await?;
                        vm_c.send::<Loan<INGREDIENT_FILE_C>>(glaze).await?;
                        let glaze = rack_c.recv::<Loan<INGREDIENT_FILE_C>>().await?;
                        vm_c.send::<Loan<INGREDIENT_DATA_C>>(glaze_data).await?;
                        let glaze_data = rack_c.recv::<Loan<INGREDIENT_DATA_C>>().await?;
                        vm_c.send::<Loan<COMBINE_FILE_C>>(plate_c).await?;
                        let plate = rack_c.recv::<Loan<COMBINE_FILE_C>>().await?;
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
                let (mut data_a, mut data_b, mut data_c) = (data_a, data_b, data_c);
                let _owners = async {
                async {
                    contents::<BASE_DATA_A, 0>(&mut data_a, &effects).await?;
                };
                async {
                    contents::<BASE_DATA_B, 1>(&mut data_b, &effects).await?;
                };
                async {
                    contents::<BASE_DATA_C, 2>(&mut data_c, &effects).await?;
                };

                async {
                    contents::<INGREDIENT_DATA_A, 3>(&mut sauce_data, &effects).await?;
                };
                async {
                    contents::<INGREDIENT_DATA_B, 4>(&mut garnish_data, &effects).await?;
                };
                async {
                    contents::<INGREDIENT_DATA_C, 5>(&mut glaze_data, &effects).await?;
                };
                async {
                    contents::<COMBINE_DATA_A, 6>(&mut plate_data_a, &effects).await?;
                };
                async {
                    contents::<COMBINE_DATA_C, 8>(&mut plate_data_c, &effects).await?;
                };
                async {
                    contents::<COMBINE_DATA_B, 7>(&mut plate_data, &effects).await?;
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
                    private_io::run(&mut io_a, PrivateFs::new(terminal_a, bus, &FILES)).await?;
                };
                async {
                    private_io::run(&mut io_b, PrivateFs::new(terminal_b, bus, &FILES)).await?;
                };
                async {
                    private_io::run(&mut io_c, PrivateFs::new(terminal_c, bus, &FILES)).await?;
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
                            let (mut root, (plate, (sauce, (base, ())))) = files.into_parts();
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
                            let (mut root, (plate, (garnish, (base, ())))) = files.into_parts();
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
                            let (mut root, (plate, (glaze, (base, ())))) = files.into_parts();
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
                        root_a, root_b, root_c, a, b, c, sauce, garnish, glaze, plate, plate_a,
                        plate_c,
                    ))
                };
                async {
                    let (mut oven, mut stove) = async {
                        let [mut o, mut s] = rack.par()?;
                        async { Ok::<_, ShellError>(o.recv::<Loan<OVEN>>().await?) };
                        async { Ok::<_, ShellError>(s.recv::<Loan<STOVE>>().await?) };
                    }
                    .await?;
                    loop {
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
                                (oven, stove) = async {
                                    let [mut o, mut s] = rack.par()?;
                                    async {
                                        Ok::<_, ShellError>(o.recv::<Returned<OVEN>>().await?)
                                    };
                                    async {
                                        Ok::<_, ShellError>(s.recv::<Returned<STOVE>>().await?)
                                    };
                                }
                                .await?;
                                continue;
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
                                (oven, stove) = async {
                                    let [mut o, mut s] = rack.par()?;
                                    async {
                                        Ok::<_, ShellError>(o.recv::<Returned<OVEN>>().await?)
                                    };
                                    async {
                                        Ok::<_, ShellError>(s.recv::<Returned<STOVE>>().await?)
                                    };
                                }
                                .await?;
                                continue;
                            }
                            13 | 14 => {
                                match label {
                                    13 => rack.send::<Grant<OVEN, 13>>(oven).await?,
                                    14 => rack.send::<Grant<OVEN, 14>>(oven).await?,
                                    _ => return Err(ShellError::message("unexpected oven grant")),
                                }
                                let next = rack.offer().await?.label();
                                if next == Returned::<OVEN>::LOGICAL_LABEL {
                                    oven = rack.recv::<Returned<OVEN>>().await?;
                                    continue;
                                }
                                match next {
                                    15 => rack.send::<Grant<STOVE, 15>>(stove).await?,
                                    16 => rack.send::<Grant<STOVE, 16>>(stove).await?,
                                    _ => return Err(ShellError::message("unexpected stove grant")),
                                }
                            }
                            15 | 16 => {
                                match label {
                                    15 => rack.send::<Grant<STOVE, 15>>(stove).await?,
                                    16 => rack.send::<Grant<STOVE, 16>>(stove).await?,
                                    _ => return Err(ShellError::message("unexpected stove grant")),
                                }
                                let next = rack.offer().await?.label();
                                if next == Returned::<STOVE>::LOGICAL_LABEL {
                                    stove = rack.recv::<Returned<STOVE>>().await?;
                                    continue;
                                }
                                match next {
                                    13 => rack.send::<Grant<OVEN, 13>>(oven).await?,
                                    14 => rack.send::<Grant<OVEN, 14>>(oven).await?,
                                    _ => return Err(ShellError::message("unexpected oven grant")),
                                }
                            }
                            label if label == Loan::<OVEN>::LOGICAL_LABEL => {
                                let [mut o, mut s] = rack.par()?;
                                async {
                                    async {
                                        o.send::<Loan<OVEN>>(oven).await?;
                                    };
                                    async {
                                        s.send::<Loan<STOVE>>(stove).await?;
                                    };
                                    Ok::<(), ShellError>(())
                                }
                                .await?;
                                break;
                            }
                            _ => return Err(ShellError::message("unexpected appliance grant")),
                        }

                        loop {
                            let completed = rack.offer().await?;
                            match completed.label() {
                                label if label == Returned::<OVEN>::LOGICAL_LABEL => {
                                    oven = completed.recv::<Returned<OVEN>>().await?;
                                    let next = rack.offer().await?.label();
                                    if next == Returned::<STOVE>::LOGICAL_LABEL {
                                        stove = rack.recv::<Returned<STOVE>>().await?;
                                        break;
                                    }
                                    match next {
                                        13 => rack.send::<Grant<OVEN, 13>>(oven).await?,
                                        14 => rack.send::<Grant<OVEN, 14>>(oven).await?,
                                        _ => {
                                            return Err(ShellError::message(
                                                "unexpected oven grant",
                                            ));
                                        }
                                    }
                                }
                                label if label == Returned::<STOVE>::LOGICAL_LABEL => {
                                    stove = completed.recv::<Returned<STOVE>>().await?;
                                    let next = rack.offer().await?.label();
                                    if next == Returned::<OVEN>::LOGICAL_LABEL {
                                        oven = rack.recv::<Returned<OVEN>>().await?;
                                        break;
                                    }
                                    match next {
                                        15 => rack.send::<Grant<STOVE, 15>>(stove).await?,
                                        16 => rack.send::<Grant<STOVE, 16>>(stove).await?,
                                        _ => {
                                            return Err(ShellError::message(
                                                "unexpected stove grant",
                                            ));
                                        }
                                    }
                                }
                                _ => return Err(ShellError::message("unexpected appliance return")),
                            }
                        }
                    }
                    Ok::<(), ShellError>(())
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
                        let (mut oven, mut stove) = match label {
                            0 => {
                                let admitted = cook.recv::<Submission<0>>().await?;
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
                                let actual = {
                                    let [mut o, mut s] = cook.par()?;
                                    let (left, right) = async {
                                        async {
                                            async {
                                                o.send::<Work<9, 0>>(&admitted).await?;
                                            };
                                            Ok::<_, ShellError>(oven.recv::<Work<9, 0>>().await?)
                                        };
                                        async {
                                            async {
                                                s.send::<Work<10, 0>>(&admitted).await?;
                                            };
                                            Ok::<_, ShellError>(stove.recv::<Work<10, 0>>().await?)
                                        };
                                    }
                                    .await?;
                                    if imp::decode(left.as_bytes())? != admitted.value() {
                                        return Err(ShellError::message(
                                            "appliance request differs from the submitted recipe",
                                        ));
                                    }
                                    effects.apply_resources([left.into(), right.into()]).await?
                                };
                                imp::completed(
                                    "prepare_base_dish",
                                    imp::CHEFS[0],
                                    &admitted.value(),
                                    &actual,
                                )?;
                                let reply = imp::encode(&actual)?;
                                async {
                                    let [mut o, mut s] = cook.par()?;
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
                                async {
                                    let [mut file, mut oven_return, mut stove_return] =
                                        cook.par()?;
                                    async {
                                        file.send::<FileResult<0>>(&reply.as_slice()).await?;
                                    };
                                    async {
                                        oven_return.send::<Returned<OVEN>>(oven).await?;
                                    };
                                    async {
                                        stove_return.send::<Returned<STOVE>>(stove).await?;
                                    };
                                    Ok::<(), ShellError>(())
                                }
                                .await?;
                                continue;
                            }
                            1 => {
                                let admitted = cook.recv::<Submission<1>>().await?;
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
                                let actual = {
                                    let [mut o, mut s] = cook.par()?;
                                    let (left, right) = async {
                                        async {
                                            async {
                                                o.send::<Work<11, 1>>(&admitted).await?;
                                            };
                                            Ok::<_, ShellError>(oven.recv::<Work<11, 1>>().await?)
                                        };
                                        async {
                                            async {
                                                s.send::<Work<12, 1>>(&admitted).await?;
                                            };
                                            Ok::<_, ShellError>(stove.recv::<Work<12, 1>>().await?)
                                        };
                                    }
                                    .await?;
                                    if imp::decode(left.as_bytes())? != admitted.value() {
                                        return Err(ShellError::message(
                                            "appliance request differs from the submitted recipe",
                                        ));
                                    }
                                    effects.apply_resources([left.into(), right.into()]).await?
                                };
                                imp::completed(
                                    "prepare_base_dish",
                                    imp::CHEFS[1],
                                    &admitted.value(),
                                    &actual,
                                )?;
                                let reply = imp::encode(&actual)?;
                                async {
                                    let [mut o, mut s] = cook.par()?;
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
                                async {
                                    let [mut file, mut oven_return, mut stove_return] =
                                        cook.par()?;
                                    async {
                                        file.send::<FileResult<1>>(&reply.as_slice()).await?;
                                    };
                                    async {
                                        oven_return.send::<Returned<OVEN>>(oven).await?;
                                    };
                                    async {
                                        stove_return.send::<Returned<STOVE>>(stove).await?;
                                    };
                                    Ok::<(), ShellError>(())
                                }
                                .await?;
                                continue;
                            }
                            2 | 5 => {
                                let oven = match label {
                                    2 => {
                                        let order = cook.recv::<Submission<2>>().await?;
                                        let mut oven = cook.recv::<Grant<OVEN, 13>>().await?;
                                        oven.send::<Work<13, 2>>(&order).await?;
                                        oven
                                    }
                                    5 => {
                                        let order = cook.recv::<Submission<5>>().await?;
                                        let mut oven = cook.recv::<Grant<OVEN, 14>>().await?;
                                        oven.send::<Work<14, 5>>(&order).await?;
                                        oven
                                    }
                                    _ => return Err(ShellError::message("unexpected oven order")),
                                };
                                let next = cook.offer().await?.label();
                                if next == Reply::<OVEN>::LOGICAL_LABEL {
                                    cook.recv::<Reply<OVEN>>().await?;
                                    cook.send::<Returned<OVEN>>(oven).await?;
                                    continue;
                                }
                                let stove = match next {
                                    3 => {
                                        let order = cook.recv::<Submission<3>>().await?;
                                        let mut stove = cook.recv::<Grant<STOVE, 15>>().await?;
                                        stove.send::<Work<15, 3>>(&order).await?;
                                        stove
                                    }
                                    4 => {
                                        let order = cook.recv::<Submission<4>>().await?;
                                        let mut stove = cook.recv::<Grant<STOVE, 16>>().await?;
                                        stove.send::<Work<16, 4>>(&order).await?;
                                        stove
                                    }
                                    _ => return Err(ShellError::message("unexpected stove order")),
                                };
                                (oven, stove)
                            }
                            3 | 4 => {
                                let stove = match label {
                                    3 => {
                                        let order = cook.recv::<Submission<3>>().await?;
                                        let mut stove = cook.recv::<Grant<STOVE, 15>>().await?;
                                        stove.send::<Work<15, 3>>(&order).await?;
                                        stove
                                    }
                                    4 => {
                                        let order = cook.recv::<Submission<4>>().await?;
                                        let mut stove = cook.recv::<Grant<STOVE, 16>>().await?;
                                        stove.send::<Work<16, 4>>(&order).await?;
                                        stove
                                    }
                                    _ => return Err(ShellError::message("unexpected stove order")),
                                };
                                let next = cook.offer().await?.label();
                                if next == Reply::<STOVE>::LOGICAL_LABEL {
                                    cook.recv::<Reply<STOVE>>().await?;
                                    cook.send::<Returned<STOVE>>(stove).await?;
                                    continue;
                                }
                                let oven = match next {
                                    2 => {
                                        let order = cook.recv::<Submission<2>>().await?;
                                        let mut oven = cook.recv::<Grant<OVEN, 13>>().await?;
                                        oven.send::<Work<13, 2>>(&order).await?;
                                        oven
                                    }
                                    5 => {
                                        let order = cook.recv::<Submission<5>>().await?;
                                        let mut oven = cook.recv::<Grant<OVEN, 14>>().await?;
                                        oven.send::<Work<14, 5>>(&order).await?;
                                        oven
                                    }
                                    _ => return Err(ShellError::message("unexpected oven order")),
                                };
                                (oven, stove)
                            }
                            label if label == Loan::<OVEN>::LOGICAL_LABEL => {
                                let [mut o, mut s] = cook.par()?;
                                break Ok::<_, ShellError>(
                                    async {
                                        async {
                                            Ok::<_, ShellError>(o.recv::<Loan<OVEN>>().await?)
                                        };
                                        async {
                                            Ok::<_, ShellError>(s.recv::<Loan<STOVE>>().await?)
                                        };
                                    }
                                    .await?,
                                );
                            }
                            _ => {
                                return Err(ShellError::message("unexpected kitchen file request"));
                            }
                        };
                        loop {
                            let completed = cook.offer().await?;
                            match completed.label() {
                                label if label == Reply::<OVEN>::LOGICAL_LABEL => {
                                    completed.recv::<Reply<OVEN>>().await?;
                                    cook.send::<Returned<OVEN>>(oven).await?;
                                    let next = cook.offer().await?.label();
                                    if next == Reply::<STOVE>::LOGICAL_LABEL {
                                        cook.recv::<Reply<STOVE>>().await?;
                                        cook.send::<Returned<STOVE>>(stove).await?;
                                        break;
                                    }
                                    oven = match next {
                                        2 => {
                                            let order = cook.recv::<Submission<2>>().await?;
                                            let mut oven = cook.recv::<Grant<OVEN, 13>>().await?;
                                            oven.send::<Work<13, 2>>(&order).await?;
                                            oven
                                        }
                                        5 => {
                                            let order = cook.recv::<Submission<5>>().await?;
                                            let mut oven = cook.recv::<Grant<OVEN, 14>>().await?;
                                            oven.send::<Work<14, 5>>(&order).await?;
                                            oven
                                        }
                                        _ => {
                                            return Err(ShellError::message(
                                                "unexpected oven order",
                                            ));
                                        }
                                    };
                                }
                                label if label == Reply::<STOVE>::LOGICAL_LABEL => {
                                    completed.recv::<Reply<STOVE>>().await?;
                                    cook.send::<Returned<STOVE>>(stove).await?;
                                    let next = cook.offer().await?.label();
                                    if next == Reply::<OVEN>::LOGICAL_LABEL {
                                        cook.recv::<Reply<OVEN>>().await?;
                                        cook.send::<Returned<OVEN>>(oven).await?;
                                        break;
                                    }
                                    stove = match next {
                                        3 => {
                                            let order = cook.recv::<Submission<3>>().await?;
                                            let mut stove = cook.recv::<Grant<STOVE, 15>>().await?;
                                            stove.send::<Work<15, 3>>(&order).await?;
                                            stove
                                        }
                                        4 => {
                                            let order = cook.recv::<Submission<4>>().await?;
                                            let mut stove = cook.recv::<Grant<STOVE, 16>>().await?;
                                            stove.send::<Work<16, 4>>(&order).await?;
                                            stove
                                        }
                                        _ => {
                                            return Err(ShellError::message(
                                                "unexpected stove order",
                                            ));
                                        }
                                    };
                                }
                                _ => return Err(ShellError::message("unexpected cooking result")),
                            }
                        }
                    }
                };
            }
            .await?;
                Ok::<(), ShellError>(())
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
            mount::<C_VM, INGREDIENT_FILE_C, INGREDIENT_DATA_C>(),
            g::seq(
                mount::<A_VM, INGREDIENT_FILE_A, INGREDIENT_DATA_A>(),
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
        let oven_grant = g::seq(
            g::send::<BASE_FILE_A, COOKING, Work<9, 0>>(),
            g::send::<RACK, A, Grant<OVEN, 9>>(),
        );
        let stove_grant = g::seq(
            g::send::<BASE_FILE_A, COOKING, Work<10, 0>>(),
            g::send::<RACK, A, Grant<STOVE, 10>>(),
        );
        let grants = g::par(
            g::route(g::seq(glaze.roll(), oven_grant), oven_grant),
            g::route(g::seq(sauce.roll(), stove_grant), stove_grant),
        );
        let source = g::seq(
            mounts,
            g::seq(
                g::par(grants, g::send::<BASE_FILE_A, A, Submission<0>>()),
                g::seq(
                    g::par(
                        g::send::<A, OVEN, Work<9, 0>>(),
                        g::send::<A, STOVE, Work<10, 0>>(),
                    ),
                    g::seq(
                        g::par(
                            g::send::<OVEN, A, Reply<OVEN>>(),
                            g::send::<STOVE, A, Reply<STOVE>>(),
                        ),
                        g::par(g::send::<A, BASE_FILE_A, FileResult<0>>(), returns::<A>()),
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
        let chef_a = project::<A>(&source);
        for (oven_orders, premature) in [(4, None), (0, None), (0, Some(OVEN)), (0, Some(STOVE))] {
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
                    let mut chef = rv.enter(id, &chef_a)?;
                    c.send::<Loan<INGREDIENT_FILE_C>>(rv.enter(id, &glaze_file)?)
                        .await?;
                    c.send::<Loan<INGREDIENT_DATA_C>>(rv.enter(id, &glaze_data)?)
                        .await?;
                    let mut sauce_file = rack.recv::<Loan<INGREDIENT_FILE_A>>().await?;
                    let mut sauce_data = rack.recv::<Loan<INGREDIENT_DATA_A>>().await?;
                    let mut appetizer = rack.recv::<Loan<BASE_FILE_A>>().await?;
                    let mut glaze_file = rack.recv::<Loan<INGREDIENT_FILE_C>>().await?;
                    let mut glaze_data = rack.recv::<Loan<INGREDIENT_DATA_C>>().await?;

                    if let Some(device) = premature {
                        bus.transport.take_observations().for_each(drop);
                        let mut grant = std::pin::pin!(async {
                            if device == OVEN {
                                rack.send::<Grant<OVEN, 9>>(oven).await
                            } else {
                                rack.send::<Grant<STOVE, 10>>(stove).await
                            }
                        });
                        std::future::poll_fn(|cx| {
                            if let std::task::Poll::Ready(result) = grant.as_mut().poll(cx) {
                                let error = result.expect_err("loan before paired order");
                                assert!(error.is_unavailable(), "{error:?}");
                            }
                            std::task::Poll::Ready(())
                        })
                        .await;
                        assert!(
                            !bus.transport
                                .take_observations()
                                .any(|row| row["action"] == "send")
                        );
                        return Ok(());
                    }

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
                    let paired = chef.recv::<Submission<0>>().await?;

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
                    if oven_orders == 0 {
                        appetizer.send::<Work<10, 0>>(&paired).await?;
                        assert_eq!(cook.recv::<Work<10, 0>>().await?.as_bytes(), base);
                        appetizer.send::<Work<9, 0>>(&paired).await?;
                        assert_eq!(cook.recv::<Work<9, 0>>().await?.as_bytes(), base);
                    } else {
                        appetizer.send::<Work<9, 0>>(&paired).await?;
                        assert_eq!(cook.recv::<Work<9, 0>>().await?.as_bytes(), base);
                        appetizer.send::<Work<10, 0>>(&paired).await?;
                        assert_eq!(cook.recv::<Work<10, 0>>().await?.as_bytes(), base);
                    }
                    rack.send::<Grant<OVEN, 9>>(oven).await?;
                    rack.send::<Grant<STOVE, 10>>(stove).await?;
                    let mut oven = chef.recv::<Grant<OVEN, 9>>().await?;
                    let mut stove = chef.recv::<Grant<STOVE, 10>>().await?;
                    chef.send::<Work<9, 0>>(&paired).await?;
                    chef.send::<Work<10, 0>>(&paired).await?;
                    assert_eq!(oven.recv::<Work<9, 0>>().await?.as_bytes(), base);
                    assert_eq!(stove.recv::<Work<10, 0>>().await?.as_bytes(), base);
                    let reply = b"appetizer".as_slice();
                    oven.send::<Reply<OVEN>>(&reply).await?;
                    stove.send::<Reply<STOVE>>(&reply).await?;
                    assert_eq!(chef.recv::<Reply<OVEN>>().await?, reply);
                    assert_eq!(chef.recv::<Reply<STOVE>>().await?, reply);
                    chef.send::<FileResult<0>>(&reply).await?;
                    assert_eq!(appetizer.recv::<FileResult<0>>().await?, reply);
                    chef.send::<Returned<OVEN>>(oven).await?;
                    chef.send::<Returned<STOVE>>(stove).await?;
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
                if let Some(device) = premature {
                    directory.push(format!("premature-{device}"));
                } else if oven_orders == 0 {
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
