//! Three chefs prepare, cook, exchange ingredients and plate at the shared counter.
use super::global::{A, A_IO, A_VM, B, B_IO, B_VM, C, C_IO, C_VM, OVEN, STOVE, object};
use super::imp::{Arguments, CHEFS, DISHES, INGREDIENTS, RECEIVED, RECIPIENTS, decode, encode};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, Loan, file_metadata, private_io},
    imp::{
        bus::Bus,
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
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, ChoreoFsObjectSet},
    protocol,
};
use serde_json::{Value, json};

const SESSION: u32 = 122;
const RACK: u8 = 11;
const PREP_STATION: u8 = 12;
const PREPARATION: u8 = 13;
const BAKING: u8 = 14;
const FRYING: u8 = 15;
const FILE_A: u8 = 16;
const FILE_B: u8 = 17;
const FILE_C: u8 = 18;
const DATA_A: u8 = 48;
const DATA_B: u8 = 49;
const DATA_C: u8 = 50;
const FILE: ChoreoFsObject<'static> = object(b"service/prep_mise_en_place", 4);

const OVEN_FILE: ChoreoFsObject<'static> = object(b"service/cook_in_oven", 5);
const STOVE_FILE: ChoreoFsObject<'static> = object(b"service/cook_on_stovetop", 6);
const INGREDIENT_FILE: ChoreoFsObject<'static> = object(b"service/prepare_ingredient", 7);
const INCOMING: ChoreoFsObject<'static> = ChoreoFsObject::readable(
    b"service/received_ingredient",
    hibana_wasip1_runtime::choreofs::ObjectId(8),
    hibana_wasip1_runtime::choreofs::FdSpec::new(8, 2),
    b"",
    protocol::FdBinding {
        read: Some(protocol::FdReadRow::Base),
        write: None,
        readdir: None,
    },
);
const PLATE_FILE: ChoreoFsObject<'static> = object(b"service/plate_dish", 9);
const FILES: [ChoreoFsObject<'static>; 6] = [
    FILE,
    OVEN_FILE,
    INGREDIENT_FILE,
    INCOMING,
    PLATE_FILE,
    STOVE_FILE,
];
const OVEN_REPLY: u8 = 64;
const STOVE_REPLY: u8 = 68;

fn ingredient_slot(chef: u8, target: &str) -> Option<usize> {
    let chef = usize::from(chef);
    if DISHES
        .get(chef)
        .is_some_and(|&dish| dish == target || target.strip_suffix("_base") == Some(dish))
    {
        Some(0)
    } else if INGREDIENTS.get(chef) == Some(&target) {
        Some(1)
    } else {
        None
    }
}

fn prepared_for<const CHEF: u8>(order: &[u8], material: &[u8]) -> ShellResult<Value> {
    let prep = decode(material)?;
    if prep.is_null() {
        return Ok(prep);
    }
    let args = decode(order)?;
    let slot = args["item"]
        .as_str()
        .and_then(|item| ingredient_slot(CHEF, item))
        .ok_or_else(|| ShellError::message("invalid cooking item"))?;
    let target = [DISHES[CHEF as usize], INGREDIENTS[CHEF as usize]][slot];
    if prep["success"] != true
        || prep["tool_name"] != "prep_mise_en_place"
        || prep["data"]["chef"] != CHEFS[CHEF as usize]
        || prep["data"]["status"] != "mise en place done"
        || prep["data"]["target"] != target
        || prep["data"]["dish"] != target
    {
        return Err(ShellError::message(
            "appliance received a different prepared material",
        ));
    }
    Ok(prep)
}

struct CookItem<'a, const CHEF: u8, const APPLIANCE: u8>(&'a [u8]);
impl<const CHEF: u8, const APPLIANCE: u8> WireEncode for CookItem<'_, CHEF, APPLIANCE> {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(output)
    }
}
impl<const CHEF: u8, const APPLIANCE: u8> WirePayload for CookItem<'_, CHEF, APPLIANCE> {
    const SCHEMA_ID: u32 = 0xac12_3000 | ((APPLIANCE as u32) << 8) | CHEF as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let v: Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        if v.as_object().is_some_and(|o| o.len() == 1)
            && v["item"]
                .as_str()
                .and_then(|s| ingredient_slot(CHEF, s))
                .is_some()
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
impl<const CHEF: u8, const APPLIANCE: u8> SimulatorOperation for CookItem<'_, CHEF, APPLIANCE> {
    const RPC: (&'static str, &'static str) = (
        CHEFS[CHEF as usize],
        match APPLIANCE {
            OVEN => "cook_in_oven",
            STOVE => "cook_on_stovetop",
            _ => panic!("unknown kitchen appliance"),
        },
    );
}
type Cook<'a, const LABEL: u8, const CHEF: u8, const APPLIANCE: u8> =
    g::Msg<LABEL, CookItem<'a, CHEF, APPLIANCE>>;
type Material<'a, const APPLIANCE: u8> = g::Msg<APPLIANCE, &'a [u8]>;
type CookResult<'a, const REPLY: u8> = g::Msg<REPLY, &'a [u8]>;
type CookStored<const REPLY: u8> = g::Msg<REPLY, ()>;
type Ingredient<const RECIPE: u8> = g::Msg<RECIPE, Arguments<RECIPE>>;
type Delivery<'a> = g::Msg<70, &'a [u8]>;
type IngredientResult<'a> = g::Msg<71, &'a [u8]>;
type IngredientStored = g::Msg<72, ()>;
type CookExit = g::Msg<66, i32>;

struct CounterRequest<'a, const CHEF: u8, const PLATE: bool, const SUBMISSION: bool = false>(
    &'a [u8],
);

impl<const CHEF: u8, const PLATE: bool, const SUBMISSION: bool> WireEncode
    for CounterRequest<'_, CHEF, PLATE, SUBMISSION>
{
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(output)
    }
}

impl<const CHEF: u8, const PLATE: bool, const SUBMISSION: bool> WirePayload
    for CounterRequest<'_, CHEF, PLATE, SUBMISSION>
{
    const SCHEMA_ID: u32 =
        0xac12_2000 | ((PLATE as u32) << 9) | ((SUBMISSION as u32) << 8) | CHEF as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;

    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let chef = usize::from(CHEF);
        let target = value
            .get("dish")
            .and_then(Value::as_str)
            .ok_or(CodecError::Malformed)?;
        if PLATE {
            if value.as_object().is_some_and(|v| v.len() == 2)
                && DISHES.get(chef) == Some(&target)
                && value["ingredient"]
                    .as_str()
                    .is_some_and(|item| RECEIVED.get(chef) == Some(&item))
            {
                return Ok(());
            }
            return Err(CodecError::Malformed);
        }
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
impl<const CHEF: u8, const PLATE: bool> SimulatorOperation for CounterRequest<'_, CHEF, PLATE> {
    const RPC: (&'static str, &'static str) = (
        CHEFS[CHEF as usize],
        if PLATE {
            "plate_dish"
        } else {
            "prep_mise_en_place"
        },
    );
}

type Order<'a, const CHEF: u8> = g::Msg<CHEF, CounterRequest<'a, CHEF, false, true>>;
type Prepare<'a, const CHEF: u8> = g::Msg<59, CounterRequest<'a, CHEF, false>>;
type PlateOrder<'a, const FILE_ROLE: u8, const CHEF: u8> =
    g::Msg<FILE_ROLE, CounterRequest<'a, CHEF, true, true>>;
type Plate<'a, const CHEF: u8> = g::Msg<73, CounterRequest<'a, CHEF, true>>;
type Counter<'r> = g::Msg<55, Endpoint<'r, PREP_STATION>>;
type Prepared<'a> = g::Msg<60, &'a [u8]>;
type Stored = g::Msg<61, ()>;

fn counter<const OBJECT: u8, const DATA: u8, Request: Message, Work: Message>()
-> impl Projectable + Copy {
    g::seq(
        g::send::<OBJECT, PREPARATION, Request>(),
        g::seq(
            g::send::<RACK, PREPARATION, Counter>(),
            g::seq(
                g::send::<PREP_STATION, DATA, Work>(),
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

fn cooking<
    const CHEF: u8,
    const LABEL: u8,
    const OBJECT: u8,
    const DATA: u8,
    const APPLIANCE: u8,
    const REPLY: u8,
>() -> impl Projectable + Copy {
    g::seq(
        g::send::<OBJECT, APPLIANCE, Cook<LABEL, CHEF, APPLIANCE>>(),
        g::seq(
            g::send::<APPLIANCE, DATA, Material<APPLIANCE>>(),
            g::seq(
                g::send::<DATA, APPLIANCE, Material<APPLIANCE>>(),
                g::seq(
                    g::send::<APPLIANCE, DATA, CookResult<REPLY>>(),
                    g::send::<DATA, OBJECT, CookStored<REPLY>>(),
                ),
            ),
        ),
    )
}

fn ingredient<
    const RECIPE: u8,
    const FILE_ROLE: u8,
    const PRODUCER: u8,
    const RECIPIENT: u8,
    const EQUIPMENT: u8,
>() -> impl Projectable + Copy {
    g::seq(
        g::send::<FILE_ROLE, EQUIPMENT, Ingredient<RECIPE>>(),
        g::seq(
            g::send::<EQUIPMENT, RECIPIENT, Delivery>(),
            g::seq(
                g::send::<EQUIPMENT, PRODUCER, IngredientResult>(),
                g::send::<PRODUCER, FILE_ROLE, IngredientStored>(),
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
        g::route(
            counter::<FILE_A, DATA_A, Order<A>, Prepare<A>>(),
            counter::<FILE_A, DATA_A, PlateOrder<FILE_A, A>, Plate<A>>(),
        ),
        g::route(
            g::route(
                counter::<FILE_B, DATA_B, Order<B>, Prepare<B>>(),
                counter::<FILE_B, DATA_B, PlateOrder<FILE_B, B>, Plate<B>>(),
            ),
            g::route(
                counter::<FILE_C, DATA_C, Order<C>, Prepare<C>>(),
                counter::<FILE_C, DATA_C, PlateOrder<FILE_C, C>, Plate<C>>(),
            ),
        ),
    );
    let baking = g::route(
        cooking::<A, 50, FILE_A, DATA_A, OVEN, OVEN_REPLY>(),
        g::route(
            cooking::<B, 51, FILE_B, DATA_B, OVEN, OVEN_REPLY>(),
            cooking::<C, 52, FILE_C, DATA_C, OVEN, OVEN_REPLY>(),
        ),
    );
    let frying = g::route(
        cooking::<A, 50, FILE_A, DATA_A, STOVE, STOVE_REPLY>(),
        cooking::<B, 51, FILE_B, DATA_B, STOVE, STOVE_REPLY>(),
    );
    let baking = g::route(baking, ingredient::<5, FILE_C, DATA_C, DATA_B, OVEN>());
    let frying = g::route(
        frying,
        g::route(
            ingredient::<3, FILE_A, DATA_A, DATA_C, STOVE>(),
            ingredient::<4, FILE_B, DATA_B, DATA_A, STOVE>(),
        ),
    );
    let close_oven = g::send::<FILE_A, OVEN, CookExit>();
    let close_stove = g::send::<FILE_B, STOVE, CookExit>();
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
        g::seq(
            g::send::<RACK, BAKING, Loan<OVEN>>(),
            g::send::<RACK, FRYING, Loan<STOVE>>(),
        ),
        g::seq(
            g::par(mounts, g::send::<PREPARATION, RACK, Loan<PREP_STATION>>()),
            g::par(
                g::par(
                    g::route(g::seq(orders.roll(), close), close),
                    g::par(
                        g::route(g::seq(baking.roll(), close_oven), close_oven),
                        g::route(g::seq(frying.roll(), close_stove), close_stove),
                    ),
                ),
                g::par(
                    access::<A_VM, A_IO, FILE_A, DATA_A>(),
                    g::par(
                        access::<B_VM, B_IO, FILE_B, DATA_B>(),
                        access::<C_VM, C_IO, FILE_C, DATA_C>(),
                    ),
                ),
            ),
        ),
    )
}

async fn materials<const CHEF: u8, const DATA: u8>(
    mut data: Endpoint<'_, DATA>,
    effects: &impl ReceivedEffects,
) -> ShellResult<()> {
    let mut prepared: [Option<Value>; 2] = [None, None];
    let mut cooked_base: Option<Value> = None;
    let mut contents: [Vec<u8>; FILES.len()] = core::array::from_fn(|_| Vec::new());
    let mut offsets = [0; FILES.len()];
    loop {
        let next = data.offer().await?;
        let descriptors = core::array::from_fn::<_, { FILES.len() }, _>(|i| {
            if FILES[i].object() == INCOMING.object() {
                return ChoreoFsObject::readable(
                    INCOMING.path(),
                    INCOMING.object(),
                    INCOMING.fd(),
                    &contents[i],
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: None,
                        readdir: None,
                    },
                );
            }
            ChoreoFsObject::read_write(
                FILES[i].path(),
                FILES[i].object(),
                FILES[i].fd(),
                &contents[i],
                protocol::FdBinding {
                    read: Some(protocol::FdReadRow::Base),
                    write: Some(protocol::FdWriteRow::Object),
                    readdir: None,
                },
            )
        });
        let objects = ChoreoFsObjectSet::new(if CHEF == C {
            &descriptors[..5]
        } else {
            &descriptors[..]
        });
        let label = next.label();
        match label {
            Prepare::<CHEF>::LOGICAL_LABEL => {
                let received = next.recv::<Prepare<CHEF>>().await?;
                let args: Value = decode(received.as_bytes())?;
                let reply = effects.apply(received).await?;
                let target = args["dish"]
                    .as_str()
                    .ok_or_else(|| ShellError::message("missing preparation target"))?;
                if reply["success"] != true
                    || reply["tool_name"] != "prep_mise_en_place"
                    || reply["data"]["chef"] != CHEFS[usize::from(CHEF)]
                    || reply["data"]["target"] != target
                    || reply["data"]["dish"] != target
                    || reply["data"]["status"] != "mise en place done"
                {
                    return Err(ShellError::message(
                        "preparation reply differs from the received order",
                    ));
                }
                let slot = ingredient_slot(CHEF, target)
                    .ok_or_else(|| ShellError::message("unknown preparation target"))?;
                contents[0] = encode(&reply)?;
                prepared[slot] = Some(reply);
                offsets[0] = 0;
                data.send::<Prepared>(&contents[0].as_slice()).await?;
                data.send::<Stored>(&()).await?;
            }
            Plate::<CHEF>::LOGICAL_LABEL => {
                let received = next.recv::<Plate<CHEF>>().await?;
                let args = decode(received.as_bytes())?;
                let reply = if let Some(cooked) =
                    cooked_base.as_ref().filter(|_| !contents[3].is_empty())
                {
                    let actual = effects.apply(received).await?;
                    let plated = &actual["data"];
                    if actual["tool_name"] != "plate_dish"
                        || actual["success"] != true
                        || plated["chef"] != CHEFS[CHEF as usize]
                        || plated["status"] != "dish plated"
                        || plated["dish"] != args["dish"]
                        || plated["ingredient"] != args["ingredient"]
                        || plated["prep_event"].as_u64().is_none()
                        || plated["prep_event"] != cooked["data"]["prep_event"]
                        || plated["cook_event"].as_u64().is_none()
                        || plated["ingredient_event"].as_u64().is_none()
                    {
                        return Err(ShellError::message(
                            "plated dish differs from the actual order or cooked base",
                        ));
                    }
                    actual
                } else {
                    json!({"success":false,"tool_name":"plate_dish","data":{"dish":args["dish"],"ingredient":args["ingredient"],"status":"error","reason":"missing_prerequisite"}})
                };
                contents[4] = encode(&reply)?;
                offsets[4] = 0;
                data.send::<Prepared>(&contents[4].as_slice()).await?;
                data.send::<Stored>(&()).await?;
            }
            Delivery::LOGICAL_LABEL => {
                let receipt = next.recv::<Delivery>().await?;
                let result = decode(receipt)?;
                if result["data"]["for_chef"] != CHEFS[CHEF as usize]
                    || result["data"]["ingredient"] != RECEIVED[CHEF as usize]
                {
                    return Err(ShellError::message(
                        "ingredient delivered to the wrong kitchen",
                    ));
                }
                if result["success"] == true {
                    contents[3] = receipt.to_vec();
                    offsets[3] = 0;
                }
            }
            IngredientResult::LOGICAL_LABEL => {
                let receipt = next.recv::<IngredientResult>().await?;
                if decode(receipt)?["data"]["chef"] != CHEFS[CHEF as usize] {
                    return Err(ShellError::message(
                        "ingredient reply for the wrong producer",
                    ));
                }
                contents[2] = receipt.to_vec();
                offsets[2] = 0;
                data.send::<IngredientStored>(&()).await?;
            }
            OVEN | STOVE => {
                let request = if label == OVEN {
                    next.recv::<Material<OVEN>>().await?
                } else {
                    next.recv::<Material<STOVE>>().await?
                };
                let args: Value = decode(request)?;
                let slot = args["item"]
                    .as_str()
                    .and_then(|item| ingredient_slot(CHEF, item))
                    .ok_or_else(|| ShellError::message("unknown cooking target"))?;
                let material = encode(&prepared[slot].take().unwrap_or(Value::Null))?;
                if label == OVEN {
                    data.send::<Material<OVEN>>(&material.as_slice()).await?;
                } else {
                    data.send::<Material<STOVE>>(&material.as_slice()).await?;
                }
            }
            OVEN_REPLY | STOVE_REPLY => {
                let payload = if label == OVEN_REPLY {
                    next.recv::<CookResult<OVEN_REPLY>>().await?
                } else {
                    next.recv::<CookResult<STOVE_REPLY>>().await?
                };
                let mut result: Value = decode(payload)?;
                if result["reply"]["data"]["target"] == DISHES[CHEF as usize] {
                    cooked_base =
                        (result["reply"]["success"] == true).then(|| result["reply"].clone());
                }
                if result["reply"]["success"] == true {
                    let target = result["material"]["data"]["target"]
                        .as_str()
                        .ok_or_else(|| ShellError::message("missing cooked material"))?;
                    let slot = ingredient_slot(CHEF, target)
                        .ok_or_else(|| ShellError::message("unknown cooked target"))?;
                    prepared[slot].get_or_insert_with(|| result["material"].take());
                }
                let file = if label == OVEN_REPLY { 1 } else { 5 };
                contents[file] = encode(&result["reply"])?;
                offsets[file] = 0;
                if label == OVEN_REPLY {
                    data.send::<CookStored<OVEN_REPLY>>(&()).await?;
                } else {
                    data.send::<CookStored<STOVE_REPLY>>(&()).await?;
                }
            }
            protocol::LABEL_WASI_PATH_OPEN => {
                let req = next.recv::<protocol::PathOpenReqMsg>().await?;
                if <protocol::PathOpenReq as hibana_wasip1_runtime::choreofs::ChoreoFsRequest>::request(&req).0.preopen_fd() != 3 {
                    data.send::<protocol::PathOpenRetMsg>(&protocol::PathOpenedRet(protocol::PathOpened::new(0, 8))).await?;
                    continue;
                }
                let opened = objects.choreofs().path_open(req);
                let index = FILES.iter().position(|f| Some(f.fd().fd()) == opened.fd());
                let truncate = opened.request().open_flags() & 8 != 0;
                let response = opened.opened_ret();
                if let Some(i) = index.filter(|_| response.0.errno() == 0) {
                    offsets[i] = 0;
                    if truncate {
                        contents[i].clear();
                    }
                }
                data.send::<protocol::PathOpenRetMsg>(&response).await?;
            }
            protocol::LABEL_WASI_FD_READ => {
                let received = next.recv::<protocol::FdReadReqMsg>().await?;
                let read = objects.choreofs().fd_read(received);
                let i = FILES.iter().position(|f| Some(f.object()) == read.object());
                let (response, end) = read.read_from(i.map_or(0, |i| offsets[i]))?;
                if let Some(i) = i {
                    offsets[i] = end;
                }
                data.send::<protocol::FdReadRetMsg>(&response).await?;
            }
            protocol::LABEL_WASI_FD_WRITE_OBJECT => {
                let response = objects
                    .choreofs()
                    .fd_write(next.recv::<protocol::FdWriteObjectReqMsg>().await?)
                    .written();
                data.send::<protocol::FdWriteObjectRetMsg>(&response)
                    .await?;
            }
            protocol::LABEL_WASI_FD_FDSTAT_GET => {
                let response = objects
                    .choreofs()
                    .fd_fdstat_get(next.recv::<protocol::FdFdstatGetReqMsg>().await?);
                data.send::<protocol::FdFdstatGetRetMsg>(&response).await?;
            }
            protocol::LABEL_WASI_FD_FILESTAT_GET => {
                let response = objects
                    .choreofs()
                    .fd_filestat_get(next.recv::<protocol::FdFilestatGetReqMsg>().await?);
                data.send::<protocol::FdFilestatGetRetMsg>(&response)
                    .await?;
            }
            protocol::LABEL_WASI_PATH_FILESTAT_GET => {
                let response = objects
                    .choreofs()
                    .path_filestat_get(next.recv::<protocol::PathFilestatGetReqMsg>().await?);
                data.send::<protocol::PathFilestatGetRetMsg>(&response)
                    .await?;
            }
            protocol::LABEL_WASI_FD_CLOSE => {
                let response = objects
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

async fn shell<
    'r,
    const CHEF: u8,
    const VM: u8,
    const OBJECT: u8,
    const BAKE: u8,
    const RECIPE: u8,
>(
    module: &[u8],
    vm: Endpoint<'r, VM>,
    file: Endpoint<'r, OBJECT>,
) -> ShellResult<(Endpoint<'r, VM>, Endpoint<'r, OBJECT>, i32)> {
    let mut request = vec![0; GUEST_MEMORY_BYTES];
    let mut oven_request = vec![0; GUEST_MEMORY_BYTES];
    let mut ingredient_request = vec![0; GUEST_MEMORY_BYTES];
    let mut plate_request = vec![0; GUEST_MEMORY_BYTES];
    let file = ChoreoFsFile::new(FILE, file)
        .write_as::<Order<CHEF>>(&mut request)
        .close_with::<Stored>()
        .file(OVEN_FILE)?
        .write_as::<Cook<BAKE, CHEF, OVEN>>(&mut oven_request)
        .close_with::<CookStored<OVEN_REPLY>>()
        .file(INGREDIENT_FILE)?
        .write_as::<Ingredient<RECIPE>>(&mut ingredient_request)
        .close_with::<IngredientStored>()
        .file(INCOMING)?
        .file(PLATE_FILE)?
        .write_as::<PlateOrder<OBJECT, CHEF>>(&mut plate_request)
        .close_with::<Stored>();
    let mut memory = vec![0; GUEST_MEMORY_BYTES];
    let (exit, root, file) = if CHEF == C {
        let mut storage = HibanaWasiGuestStorage::uninit();
        let files = ChoreoFsFiles::new(vm).file(file)?;
        let (exit, files) = storage
            .init(module, GuestMemory::new(&mut memory), files)?
            .run()
            .await?;
        let (root, (file, ())) = files.into_parts();
        (exit, root, file.into_endpoint())
    } else {
        let mut stove_request = vec![0; GUEST_MEMORY_BYTES];
        let mut storage = HibanaWasiGuestStorage::uninit();
        let files = ChoreoFsFiles::new(vm).file(
            file.file(STOVE_FILE)?
                .write_as::<Cook<BAKE, CHEF, STOVE>>(&mut stove_request)
                .close_with::<CookStored<STOVE_REPLY>>(),
        )?;
        let (exit, files) = storage
            .init(module, GuestMemory::new(&mut memory), files)?
            .run()
            .await?;
        let (root, (file, ())) = files.into_parts();
        (exit, root, file.into_endpoint())
    };
    let mut root = root;
    let status = exit.status() as i32;
    root.send::<Exit>(&status).await?;
    Ok((root, file, status))
}

async fn appliance<const APPLIANCE: u8, const REPLY: u8>(
    mut equipment: Endpoint<'_, APPLIANCE>,
    effects: &impl ReceivedEffects,
) -> ShellResult<()> {
    let tool = CookItem::<A, APPLIANCE>::RPC.1;
    let cooked_status = match APPLIANCE {
        OVEN => "cooked in oven",
        STOVE => "cooked on stovetop",
        _ => unreachable!(),
    };
    loop {
        let choice = equipment.offer().await?;
        let label = choice.label();
        if let 3..=5 = label {
            let (chef, reply) = match label {
                3 => (
                    A,
                    effects.apply(choice.recv::<Ingredient<3>>().await?).await?,
                ),
                4 => (
                    B,
                    effects.apply(choice.recv::<Ingredient<4>>().await?).await?,
                ),
                5 => (
                    C,
                    effects.apply(choice.recv::<Ingredient<5>>().await?).await?,
                ),
                _ => unreachable!(),
            };
            let i = usize::from(chef);
            if reply["tool_name"] != "prepare_ingredient"
                || reply["data"]["chef"] != CHEFS[i]
                || reply["data"]["ingredient"] != INGREDIENTS[i]
                || reply["data"]["for_chef"] != RECIPIENTS[i]
                || match reply["success"].as_bool() {
                    Some(true) => reply["data"]["status"] != "ingredient prepared",
                    Some(false) => reply["data"]["status"] != "preparation_failed",
                    None => true,
                }
            {
                return Err(ShellError::message(
                    "ingredient reply differs from the received recipe",
                ));
            }
            let receipt = encode(&reply)?;
            equipment.send::<Delivery>(&receipt.as_slice()).await?;
            equipment
                .send::<IngredientResult>(&receipt.as_slice())
                .await?;
            continue;
        }
        let (order, material, outcome) = match label {
            50 => {
                let request = choice.recv::<Cook<50, A, APPLIANCE>>().await?;
                let order = request.as_bytes().to_vec();
                let cook = effects.apply(request);
                equipment
                    .send::<Material<APPLIANCE>>(&order.as_slice())
                    .await?;
                let material =
                    prepared_for::<A>(&order, equipment.recv::<Material<APPLIANCE>>().await?)?;
                let actual = if material.is_null() {
                    None
                } else {
                    Some(cook.await?)
                };
                (order, material, actual)
            }
            51 => {
                let request = choice.recv::<Cook<51, B, APPLIANCE>>().await?;
                let order = request.as_bytes().to_vec();
                let cook = effects.apply(request);
                equipment
                    .send::<Material<APPLIANCE>>(&order.as_slice())
                    .await?;
                let material =
                    prepared_for::<B>(&order, equipment.recv::<Material<APPLIANCE>>().await?)?;
                let actual = if material.is_null() {
                    None
                } else {
                    Some(cook.await?)
                };
                (order, material, actual)
            }
            52 => {
                let request = choice.recv::<Cook<52, C, APPLIANCE>>().await?;
                let order = request.as_bytes().to_vec();
                let cook = effects.apply(request);
                equipment
                    .send::<Material<APPLIANCE>>(&order.as_slice())
                    .await?;
                let material =
                    prepared_for::<C>(&order, equipment.recv::<Material<APPLIANCE>>().await?)?;
                let actual = if material.is_null() {
                    None
                } else {
                    Some(cook.await?)
                };
                (order, material, actual)
            }
            CookExit::LOGICAL_LABEL => {
                choice.recv::<CookExit>().await?;
                break;
            }
            _ => return Err(ShellError::message("unexpected appliance request")),
        };
        let args: Value = decode(&order)?;
        let reply = if let Some(actual) = outcome {
            let data = &actual["data"];
            if actual["tool_name"] != tool
                || data["item"] != args["item"]
                || data["chef"] != material["data"]["chef"]
                || data["target"] != material["data"]["target"]
                || data["prep_event"].as_u64().is_none()
                || match actual["success"].as_bool() {
                    Some(true) => data["status"] != cooked_status,
                    Some(false) => data["status"] != "cook_failed",
                    None => true,
                }
            {
                return Err(ShellError::message(
                    "cooking result differs from its actual material or request",
                ));
            }
            actual
        } else {
            json!({"success":false,"tool_name":tool,"data":{"item":args["item"],"status":"error","reason":"missing_preparation"}})
        };
        let result = encode(&json!({"material":material,"reply":reply}))?;
        equipment
            .send::<CookResult<REPLY>>(&result.as_slice())
            .await?;
    }
    Ok(())
}

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    use crate::imp::projection::rows;
    let source = source();
    let p_stove = project::<STOVE>(&source);
    let p_frying = project::<FRYING>(&source);
    let p_baking = project::<BAKING>(&source);
    let p_oven = project::<OVEN>(&source);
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
        "roles":{"STOVE":STOVE,"FRYING":FRYING,"BAKING":BAKING,"OVEN":OVEN,"RACK":RACK,"PREPARATION":PREPARATION,"PREP_STATION":PREP_STATION,"FILE_A":FILE_A,"FILE_B":FILE_B,"FILE_C":FILE_C,"DATA_A":DATA_A,"DATA_B":DATA_B,"DATA_C":DATA_C,"A_VM":A_VM,"B_VM":B_VM,"C_VM":C_VM,"A_IO":A_IO,"B_IO":B_IO,"C_IO":C_IO},
        "labels":{"PlateA":PlateOrder::<FILE_A,A>::LOGICAL_LABEL,"PlateB":PlateOrder::<FILE_B,B>::LOGICAL_LABEL,"PlateC":PlateOrder::<FILE_C,C>::LOGICAL_LABEL,"Plate":Plate::<A>::LOGICAL_LABEL,"Sauce":Ingredient::<3>::LOGICAL_LABEL,"Garnish":Ingredient::<4>::LOGICAL_LABEL,"Glaze":Ingredient::<5>::LOGICAL_LABEL,"Delivery":Delivery::LOGICAL_LABEL,"IngredientResult":IngredientResult::LOGICAL_LABEL,"IngredientStored":IngredientStored::LOGICAL_LABEL,"BakeA":Cook::<50,A,OVEN>::LOGICAL_LABEL,"BakeB":Cook::<51,B,OVEN>::LOGICAL_LABEL,"BakeC":Cook::<52,C,OVEN>::LOGICAL_LABEL,"TakeMaterial":OVEN,"Material":OVEN,"OvenResult":OVEN_REPLY,"OvenStored":OVEN_REPLY,"OvenExit":CookExit::LOGICAL_LABEL,"StoveA":Cook::<50,A,STOVE>::LOGICAL_LABEL,"StoveB":Cook::<51,B,STOVE>::LOGICAL_LABEL,"StoveMaterial":STOVE,"StoveResult":STOVE_REPLY,"StoveStored":STOVE_REPLY,"StoveExit":CookExit::LOGICAL_LABEL,"OrderA":Order::<A>::LOGICAL_LABEL,"OrderB":Order::<B>::LOGICAL_LABEL,"OrderC":Order::<C>::LOGICAL_LABEL,"Prepare":Prepare::<A>::LOGICAL_LABEL,"Prepared":Prepared::LOGICAL_LABEL,"Stored":Stored::LOGICAL_LABEL},
        "programs":[rows(&p_frying),rows(&p_stove),rows(&p_baking),rows(&p_oven),rows(&p_rack),rows(&p_preparation),rows(&p_prep_station),rows(&p_file_a),rows(&p_file_b),rows(&p_file_c),rows(&p_data_a),rows(&p_data_b),rows(&p_data_c),rows(&p_a_vm),rows(&p_b_vm),rows(&p_c_vm),rows(&p_a_io),rows(&p_b_io),rows(&p_c_io)]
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
            (id, OVEN),
            (id, STOVE),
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
            let mut baking = rv.enter(id, &p_baking)?;
            let oven = rv.enter(id, &p_oven)?;
            rack.send::<Loan<OVEN>>(oven).await?;
            let oven = baking.recv::<Loan<OVEN>>().await?;
            let mut frying = rv.enter(id, &p_frying)?;
            let stove = rv.enter(id, &p_stove)?;
            rack.send::<Loan<STOVE>>(stove).await?;
            let stove = frying.recv::<Loan<STOVE>>().await?;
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
                        let station = match next.label() {
                            A => {
                                let order = next.recv::<Order<A>>().await?.as_bytes().to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Prepare<A>>(&CounterRequest(&order)).await?;
                                station
                            }
                            FILE_A => {
                                let order = next
                                    .recv::<PlateOrder<FILE_A, A>>()
                                    .await?
                                    .as_bytes()
                                    .to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Plate<A>>(&CounterRequest(&order)).await?;
                                station
                            }
                            B => {
                                let order = next.recv::<Order<B>>().await?.as_bytes().to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Prepare<B>>(&CounterRequest(&order)).await?;
                                station
                            }
                            FILE_B => {
                                let order = next
                                    .recv::<PlateOrder<FILE_B, B>>()
                                    .await?
                                    .as_bytes()
                                    .to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Plate<B>>(&CounterRequest(&order)).await?;
                                station
                            }
                            C => {
                                let order = next.recv::<Order<C>>().await?.as_bytes().to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Prepare<C>>(&CounterRequest(&order)).await?;
                                station
                            }
                            FILE_C => {
                                let order = next
                                    .recv::<PlateOrder<FILE_C, C>>()
                                    .await?
                                    .as_bytes()
                                    .to_vec();
                                let mut station = preparation.recv::<Counter>().await?;
                                station.send::<Plate<C>>(&CounterRequest(&order)).await?;
                                station
                            }
                            Loan::<PREP_STATION>::LOGICAL_LABEL => {
                                break Ok::<_, ShellError>(
                                    next.recv::<Loan<PREP_STATION>>().await?,
                                );
                            }
                            _ => return Err(ShellError::message("unexpected counter request")),
                        };
                        preparation.recv::<Prepared>().await?;
                        preparation.send::<Loan<PREP_STATION>>(station).await?;
                    }
                };

                async {
                    appliance::<OVEN, OVEN_REPLY>(oven, &effects).await?;
                };
                async {
                    appliance::<STOVE, STOVE_REPLY>(stove, &effects).await?;
                };
                async {
                    materials::<A, DATA_A>(data_a, &effects).await?;
                };
                async {
                    terminal::run(&mut io_a, PrivateFs::new(term_a, bus, &FILES)).await?;
                };
                async {
                    materials::<B, DATA_B>(data_b, &effects).await?;
                };
                async {
                    terminal::run(&mut io_b, PrivateFs::new(term_b, bus, &FILES)).await?;
                };
                async {
                    materials::<C, DATA_C>(data_c, &effects).await?;
                };
                async {
                    terminal::run(&mut io_c, PrivateFs::new(term_c, bus, &FILES[..5])).await?;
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
                        async { shell::<A, A_VM, FILE_A, 50, 3>(&module, vm_a, file_a).await };
                        async { shell::<B, B_VM, FILE_B, 51, 4>(&module, vm_b, file_b).await };
                        async { shell::<C, C_VM, FILE_C, 52, 5>(&module, vm_c, file_c).await };
                    }
                    .await?;
                    async {
                        async {
                            file_a.send::<CookExit>(&sa).await?;
                            file_a.send::<FileExit>(&sa).await?;
                        };
                        async {
                            file_b.send::<CookExit>(&sb).await?;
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
    io.finish(
        bus,
        result,
        Some("12H: preparation counter, oven and stovetop"),
    )
    .await
}
