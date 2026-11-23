//! The four 10H builders share two build slots and four physical inputs.
use crate::shell::{
    ShellError, ShellResult,
    global::{Exit, FileExit, file_metadata, private_io},
    imp::service::{PairedEffects, SimulatorOperation},
};
use hibana::{
    Endpoint, g,
    runtime::{
        program::{Projectable, project},
        wire::{CodecError, Payload, ReceivedPayload, WireEncode, WirePayload},
    },
};
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};
use serde_json::Value;

const MOUNT: u8 = 0;
const RACK: u8 = 1;
const BUILDERS: u8 = 2;
const FILE_A: u8 = 3;
const FILE_B: u8 = 4;
const FILE_C: u8 = 5;
const FILE_D: u8 = 6;
const CORE: u8 = 7;
const CONFIG: u8 = 8;
const MODELS: u8 = 9;
const API: u8 = 10;
const SLOT_0: u8 = 11;
const SLOT_1: u8 = 12;
const A: u8 = 13;
const B: u8 = 14;
const C: u8 = 15;
const D: u8 = 16;
const EFFECT_A: u8 = 17;
const EFFECT_B: u8 = 18;
const EFFECT_C: u8 = 19;
const EFFECT_D: u8 = 20;
const CORE_STORE: u8 = 21;
const CONFIG_STORE: u8 = 22;
const MODELS_STORE: u8 = 23;
const API_STORE: u8 = 24;
const SLOT_0_STORE: u8 = 25;
const SLOT_1_STORE: u8 = 26;
const A_VM: u8 = 27;
const B_VM: u8 = 28;
const C_VM: u8 = 29;
const D_VM: u8 = 30;
const A_IO: u8 = 31;
const B_IO: u8 = 32;
const C_IO: u8 = 33;
const D_IO: u8 = 34;
const A_DATA: u8 = 35;
const B_DATA: u8 = 36;
const C_DATA: u8 = 37;
const D_DATA: u8 = 38;
const SESSION: u32 = 103;
const AGENTS: [&str; 4] = ["BUILDER_A", "BUILDER_B", "BUILDER_C", "BUILDER_D"];
const MODULES: [&str; 4] = ["module_a", "module_b", "module_c", "module_d"];

struct Compile<'a, const WHO: u8>(&'a [u8]);
impl<const WHO: u8> WireEncode for Compile<'_, WHO> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl<const WHO: u8> WirePayload for Compile<'_, WHO> {
    const SCHEMA_ID: u32 = 0x4348_0000 | WHO as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let json: Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        let fields = json
            .as_object()
            .filter(|m| m.len() == 1)
            .ok_or(CodecError::Malformed)?;
        let name = fields
            .get("module_name")
            .and_then(Value::as_str)
            .ok_or(CodecError::Malformed)?;
        if name.trim().to_ascii_lowercase().replace(' ', "_") != MODULES[(WHO - A) as usize] {
            return Err(CodecError::Malformed);
        }
        Ok(())
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl<const WHO: u8> SimulatorOperation<2> for Compile<'_, WHO> {
    const RPC: (&'static str, &'static str) = (AGENTS[(WHO - A) as usize], "compile_module");
}
type Loan<'r, const R: u8> = g::Msg<R, Endpoint<'r, R>>;
type Grant<'r, const WHO: u8, const R: u8> = g::Msg<WHO, Endpoint<'r, R>>;
type Order<'a, const WHO: u8> = g::Msg<WHO, Compile<'a, WHO>>;
type Work<'a, const R: u8, const WHO: u8> = g::Msg<R, Compile<'a, WHO>>;
type ResultBytes<'a, const WHO: u8> = g::Msg<WHO, &'a [u8]>;

fn input<const WHO: u8, const RESOURCE: u8, const STORE: u8, const EFFECT: u8>()
-> impl Projectable + Copy {
    g::seq(
        g::send::<STORE, WHO, Grant<WHO, RESOURCE>>(),
        g::send::<RESOURCE, EFFECT, Work<RESOURCE, WHO>>(),
    )
}
fn start<const FILE: u8, const WHO: u8>(
    inputs: impl Projectable + Copy,
) -> impl Projectable + Copy {
    g::seq(g::send::<FILE, WHO, Order<WHO>>(), inputs)
}
fn release<const WHO: u8, const RESOURCE: u8, const STORE: u8>() -> impl Projectable + Copy {
    g::send::<WHO, STORE, Loan<RESOURCE>>()
}
fn finish<const FILE: u8, const WHO: u8, const EFFECT: u8>(
    returns: impl Projectable + Copy,
) -> impl Projectable + Copy {
    g::seq(
        g::send::<EFFECT, WHO, ResultBytes<WHO>>(),
        g::par(returns, g::send::<WHO, FILE, ResultBytes<WHO>>()),
    )
}
fn mount<const ROLE: u8, const OWNER: u8>() -> impl Projectable {
    g::send::<MOUNT, OWNER, Loan<ROLE>>()
}
fn access<const FILE: u8, const DATA: u8, const VM: u8, const IO: u8>() -> impl Projectable {
    g::par(
        g::seq(private_io::<VM, IO>(), g::send::<VM, IO, Exit>()),
        g::seq(
            file_metadata::<FILE, DATA>().roll(),
            g::send::<FILE, DATA, FileExit>(),
        ),
    )
}
fn source() -> impl Projectable {
    let sa = start::<FILE_A, A>(g::par(
        input::<A, SLOT_0, SLOT_0_STORE, EFFECT_A>(),
        g::par(
            input::<A, CORE, CORE_STORE, EFFECT_A>(),
            input::<A, CONFIG, CONFIG_STORE, EFFECT_A>(),
        ),
    ));
    let ra = finish::<FILE_A, A, EFFECT_A>(g::par(
        release::<A, SLOT_0, SLOT_0_STORE>(),
        g::par(
            release::<A, CORE, CORE_STORE>(),
            release::<A, CONFIG, CONFIG_STORE>(),
        ),
    ));
    let sb = start::<FILE_B, B>(g::par(
        input::<B, SLOT_0, SLOT_0_STORE, EFFECT_B>(),
        g::par(
            input::<B, CORE, CORE_STORE, EFFECT_B>(),
            input::<B, MODELS, MODELS_STORE, EFFECT_B>(),
        ),
    ));
    let rb = finish::<FILE_B, B, EFFECT_B>(g::par(
        release::<B, SLOT_0, SLOT_0_STORE>(),
        g::par(
            release::<B, CORE, CORE_STORE>(),
            release::<B, MODELS, MODELS_STORE>(),
        ),
    ));
    let sc = start::<FILE_C, C>(g::par(
        input::<C, SLOT_1, SLOT_1_STORE, EFFECT_C>(),
        g::par(
            input::<C, API, API_STORE, EFFECT_C>(),
            input::<C, MODELS, MODELS_STORE, EFFECT_C>(),
        ),
    ));
    let rc = finish::<FILE_C, C, EFFECT_C>(g::par(
        release::<C, SLOT_1, SLOT_1_STORE>(),
        g::par(
            release::<C, API, API_STORE>(),
            release::<C, MODELS, MODELS_STORE>(),
        ),
    ));
    let sd = start::<FILE_D, D>(g::par(
        input::<D, SLOT_1, SLOT_1_STORE, EFFECT_D>(),
        g::par(
            input::<D, API, API_STORE, EFFECT_D>(),
            input::<D, CONFIG, CONFIG_STORE, EFFECT_D>(),
        ),
    ));
    let rd = finish::<FILE_D, D, EFFECT_D>(g::par(
        release::<D, SLOT_1, SLOT_1_STORE>(),
        g::par(
            release::<D, API, API_STORE>(),
            release::<D, CONFIG, CONFIG_STORE>(),
        ),
    ));
    let batches = g::route(
        g::route(
            g::seq(sa, g::route(ra, g::seq(sc, g::par(ra, rc)))),
            g::seq(sc, g::route(rc, g::seq(sa, g::par(ra, rc)))),
        ),
        g::route(
            g::seq(sb, g::route(rb, g::seq(sd, g::par(rb, rd)))),
            g::seq(sd, g::route(rd, g::seq(sb, g::par(rb, rd)))),
        ),
    );
    let mounts = g::par(
        g::par(
            g::par(
                g::par(mount::<FILE_A, RACK>(), mount::<FILE_B, RACK>()),
                g::par(mount::<FILE_C, RACK>(), mount::<FILE_D, RACK>()),
            ),
            g::par(
                g::par(mount::<EFFECT_A, RACK>(), mount::<EFFECT_B, RACK>()),
                g::par(
                    mount::<EFFECT_C, RACK>(),
                    g::par(mount::<EFFECT_D, RACK>(), mount::<CORE_STORE, RACK>()),
                ),
            ),
        ),
        g::par(
            g::par(
                g::par(mount::<CONFIG_STORE, RACK>(), mount::<MODELS_STORE, RACK>()),
                g::par(mount::<API_STORE, RACK>(), mount::<SLOT_0_STORE, RACK>()),
            ),
            g::par(
                g::par(mount::<SLOT_1_STORE, RACK>(), mount::<A, BUILDERS>()),
                g::par(
                    mount::<B, BUILDERS>(),
                    g::par(mount::<C, BUILDERS>(), mount::<D, BUILDERS>()),
                ),
            ),
        ),
    );
    g::seq(
        mounts,
        g::par(
            batches.roll(),
            g::par(
                g::par(
                    access::<FILE_A, A_DATA, A_VM, A_IO>(),
                    access::<FILE_B, B_DATA, B_VM, B_IO>(),
                ),
                g::par(
                    access::<FILE_C, C_DATA, C_VM, C_IO>(),
                    access::<FILE_D, D_DATA, D_VM, D_IO>(),
                ),
            ),
        ),
    )
}

/// Each store owns just the physical resource it lends. Its projected row
/// identifies the borrower selected by an actual file submission.
async fn store<'r, const STORE: u8, const RESOURCE: u8, const LEFT: u8, const RIGHT: u8>(
    mut shelf: Endpoint<'r, STORE>,
    mut resource: Endpoint<'r, RESOURCE>,
) -> ShellResult<()> {
    loop {
        let label = shelf.offer().await?.label();
        if label == LEFT {
            shelf.send::<Grant<LEFT, RESOURCE>>(resource).await?;
        } else if label == RIGHT {
            shelf.send::<Grant<RIGHT, RESOURCE>>(resource).await?;
        } else {
            return Err(ShellError::message("unexpected build input borrower"));
        }
        resource = shelf.recv::<Loan<RESOURCE>>().await?;
    }
}

#[hibana_runtime::scope]
async fn builder<const WHO: u8, const SLOT: u8, const X: u8, const Y: u8>(
    mut builder: Endpoint<'_, WHO>,
) -> ShellResult<()> {
    loop {
        let bytes = builder.recv::<Order<WHO>>().await?.as_bytes().to_vec();
        let order = Compile::<WHO>(&bytes);
        let (slot, x, y) = async {
            let [mut slot_loan, mut x_loan, mut y_loan] = builder.par()?;
            async {
                let mut slot = slot_loan.recv::<Grant<WHO, SLOT>>().await?;
                slot.send::<Work<SLOT, WHO>>(&order).await?;
                Ok::<_, ShellError>(slot)
            };
            async {
                let mut x = x_loan.recv::<Grant<WHO, X>>().await?;
                x.send::<Work<X, WHO>>(&order).await?;
                Ok::<_, ShellError>(x)
            };
            async {
                let mut y = y_loan.recv::<Grant<WHO, Y>>().await?;
                y.send::<Work<Y, WHO>>(&order).await?;
                Ok::<_, ShellError>(y)
            };
        }
        .await?;
        let object = builder.recv::<ResultBytes<WHO>>().await?.to_vec();
        async {
            let [mut slot_return, mut x_return, mut y_return, mut file] = builder.par()?;
            async {
                slot_return.send::<Loan<SLOT>>(slot).await?;
            };
            async {
                x_return.send::<Loan<X>>(x).await?;
            };
            async {
                y_return.send::<Loan<Y>>(y).await?;
            };
            async {
                file.send::<ResultBytes<WHO>>(&object.as_slice()).await?;
            };
            Ok::<(), ShellError>(())
        }
        .await?;
    }
}

#[hibana_runtime::scope]
async fn compiler<const WHO: u8, const EFFECT: u8, const SLOT: u8, const X: u8, const Y: u8>(
    mut receiver: Endpoint<'_, EFFECT>,
    effects: &impl PairedEffects,
) -> ShellResult<()> {
    loop {
        // A receipt from each physical input must belong to this module and
        // carry the arguments admitted through the slot.
        // A file submission selects the module before its three inputs fork.
        let arrived = receiver.offer().await?;
        if ![SLOT, X, Y].contains(&arrived.label()) {
            return Err(ShellError::message("unexpected compile input"));
        }
        drop(arrived);
        let [mut slot, mut x, mut y] = receiver.par()?;
        let (order, first, second) = async {
            async { slot.recv::<Work<SLOT, WHO>>().await };
            async { x.recv::<Work<X, WHO>>().await };
            async { y.recv::<Work<Y, WHO>>().await };
        }
        .await?;
        if order.as_bytes() != first.as_bytes() || order.as_bytes() != second.as_bytes() {
            return Err(ShellError::message(
                "build inputs differ from the slot request",
            ));
        }
        let result = effects.apply_pair(first, second).await?;
        let bytes = serde_json::to_vec(&result).map_err(|e| ShellError::message(e.to_string()))?;
        drop((slot, x, y));
        receiver.send::<ResultBytes<WHO>>(&bytes.as_slice()).await?;
    }
}

#[hibana_runtime::scope]
async fn wash<'r, const WHO: u8, const FILE: u8, const VM: u8>(
    module: &[u8],
    vm: Endpoint<'r, VM>,
    file: Endpoint<'r, FILE>,
) -> ShellResult<()> {
    let mut input = vec![0; crate::shell::GUEST_MEMORY_BYTES];
    let mut output = vec![0; crate::shell::GUEST_MEMORY_BYTES];
    let files = ChoreoFsFiles::new(vm).file(
        ChoreoFsFile::new(super::global::BUILDER_FILES[0], file)
            .write_as::<Order<WHO>>(&mut input)
            .read_as::<ResultBytes<WHO>>(&mut output),
    )?;
    let mut memory = vec![0; crate::shell::GUEST_MEMORY_BYTES];
    let mut storage = HibanaWasiGuestStorage::uninit();
    let guest = storage.init(module, GuestMemory::new(&mut memory), files)?;
    let (exit, files) = guest.run().await?;
    let (mut vm, (file, ())) = files.into_parts();
    let status = exit.status() as i32;
    file.into_endpoint().send::<FileExit>(&status).await?;
    vm.send::<Exit>(&status).await?;
    Ok(())
}
#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    use crate::imp::projection::rows;
    use crate::shell::{
        imp::{bus::Bus, private_fs::PrivateFs},
        localside::{file_metadata, private_io},
    };
    use hibana::runtime::{SessionKitStorage, ids::SessionId};
    let src = source();
    let p_mount = project::<MOUNT>(&src);
    let p_rack = project::<RACK>(&src);
    let p_builders = project::<BUILDERS>(&src);
    let p_file_a = project::<FILE_A>(&src);
    let p_file_b = project::<FILE_B>(&src);
    let p_file_c = project::<FILE_C>(&src);
    let p_file_d = project::<FILE_D>(&src);
    let p_effect_a = project::<EFFECT_A>(&src);
    let p_effect_b = project::<EFFECT_B>(&src);
    let p_effect_c = project::<EFFECT_C>(&src);
    let p_effect_d = project::<EFFECT_D>(&src);
    let p_core_store = project::<CORE_STORE>(&src);
    let p_config_store = project::<CONFIG_STORE>(&src);
    let p_models_store = project::<MODELS_STORE>(&src);
    let p_api_store = project::<API_STORE>(&src);
    let p_slot_0_store = project::<SLOT_0_STORE>(&src);
    let p_slot_1_store = project::<SLOT_1_STORE>(&src);
    let p_a = project::<A>(&src);
    let p_b = project::<B>(&src);
    let p_c = project::<C>(&src);
    let p_d = project::<D>(&src);
    let p_core = project::<CORE>(&src);
    let p_config = project::<CONFIG>(&src);
    let p_models = project::<MODELS>(&src);
    let p_api = project::<API>(&src);
    let p_slot_0 = project::<SLOT_0>(&src);
    let p_slot_1 = project::<SLOT_1>(&src);
    let p_a_vm = project::<A_VM>(&src);
    let p_a_io = project::<A_IO>(&src);
    let p_a_data = project::<A_DATA>(&src);
    let p_b_vm = project::<B_VM>(&src);
    let p_b_io = project::<B_IO>(&src);
    let p_b_data = project::<B_DATA>(&src);
    let p_c_vm = project::<C_VM>(&src);
    let p_c_io = project::<C_IO>(&src);
    let p_c_data = project::<C_DATA>(&src);
    let p_d_vm = project::<D_VM>(&src);
    let p_d_io = project::<D_IO>(&src);
    let p_d_data = project::<D_DATA>(&src);
    let roles = [
        ("MOUNT", MOUNT),
        ("RACK", RACK),
        ("BUILDERS", BUILDERS),
        ("FILE_A", FILE_A),
        ("FILE_B", FILE_B),
        ("FILE_C", FILE_C),
        ("FILE_D", FILE_D),
        ("EFFECT_A", EFFECT_A),
        ("EFFECT_B", EFFECT_B),
        ("EFFECT_C", EFFECT_C),
        ("EFFECT_D", EFFECT_D),
        ("CORE_STORE", CORE_STORE),
        ("CONFIG_STORE", CONFIG_STORE),
        ("MODELS_STORE", MODELS_STORE),
        ("API_STORE", API_STORE),
        ("SLOT_0_STORE", SLOT_0_STORE),
        ("SLOT_1_STORE", SLOT_1_STORE),
        ("A", A),
        ("B", B),
        ("C", C),
        ("D", D),
        ("CORE", CORE),
        ("CONFIG", CONFIG),
        ("MODELS", MODELS),
        ("API", API),
        ("SLOT_0", SLOT_0),
        ("SLOT_1", SLOT_1),
        ("A_VM", A_VM),
        ("A_IO", A_IO),
        ("A_DATA", A_DATA),
        ("B_VM", B_VM),
        ("B_IO", B_IO),
        ("B_DATA", B_DATA),
        ("C_VM", C_VM),
        ("C_IO", C_IO),
        ("C_DATA", C_DATA),
        ("D_VM", D_VM),
        ("D_IO", D_IO),
        ("D_DATA", D_DATA),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();
    let programs = [
        rows(&p_mount),
        rows(&p_rack),
        rows(&p_builders),
        rows(&p_file_a),
        rows(&p_file_b),
        rows(&p_file_c),
        rows(&p_file_d),
        rows(&p_effect_a),
        rows(&p_effect_b),
        rows(&p_effect_c),
        rows(&p_effect_d),
        rows(&p_core_store),
        rows(&p_config_store),
        rows(&p_models_store),
        rows(&p_api_store),
        rows(&p_slot_0_store),
        rows(&p_slot_1_store),
        rows(&p_a),
        rows(&p_b),
        rows(&p_c),
        rows(&p_d),
        rows(&p_core),
        rows(&p_config),
        rows(&p_models),
        rows(&p_api),
        rows(&p_slot_0),
        rows(&p_slot_1),
        rows(&p_a_vm),
        rows(&p_a_io),
        rows(&p_a_data),
        rows(&p_b_vm),
        rows(&p_b_io),
        rows(&p_b_data),
        rows(&p_c_vm),
        rows(&p_c_io),
        rows(&p_c_data),
        rows(&p_d_vm),
        rows(&p_d_io),
        rows(&p_d_data),
    ];
    let projection = serde_json::json!({"type":"compiled_projection","format_version":1,"task":"10H","session":SESSION,"roles":roles,"programs":programs.as_slice()});
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let module = std::fs::read(path)?;
    let id = SessionId::new(SESSION);
    let (mut connection, mut io, [term_a, term_b, term_c, term_d]) = Bus::open(
        AGENTS,
        [
            FILE_A,
            FILE_B,
            FILE_C,
            FILE_D,
            EFFECT_A,
            EFFECT_B,
            EFFECT_C,
            EFFECT_D,
            CORE_STORE,
            CONFIG_STORE,
            MODELS_STORE,
            API_STORE,
            SLOT_0_STORE,
            SLOT_1_STORE,
            A,
            B,
            C,
            D,
            CORE,
            CONFIG,
            MODELS,
            API,
            SLOT_0,
            SLOT_1,
        ]
        .map(|role| (id, role)),
    );
    let (bus, effects) = connection.split();
    bus.projected(projection);
    let observe = |event| bus.capture(event);
    let mut memory = vec![0; 2 * 1024 * 1024];
    let mut kit = SessionKitStorage::uninit();
    let rv = kit.init().rendezvous(&mut memory, &bus.transport)?;
    rv.observe(&observe);
    let producer = rv.tap();
    let result = hibana_runtime::race(
        async {
            let mut mount = rv.enter(id, &p_mount)?;
            let mut rack = rv.enter(id, &p_rack)?;
            let mut builders = rv.enter(id, &p_builders)?;
            mount.send::<Loan<FILE_A>>(rv.enter(id, &p_file_a)?).await?;
            let file_a = rack.recv::<Loan<FILE_A>>().await?;
            mount.send::<Loan<FILE_B>>(rv.enter(id, &p_file_b)?).await?;
            let file_b = rack.recv::<Loan<FILE_B>>().await?;
            mount.send::<Loan<FILE_C>>(rv.enter(id, &p_file_c)?).await?;
            let file_c = rack.recv::<Loan<FILE_C>>().await?;
            mount.send::<Loan<FILE_D>>(rv.enter(id, &p_file_d)?).await?;
            let file_d = rack.recv::<Loan<FILE_D>>().await?;
            mount
                .send::<Loan<EFFECT_A>>(rv.enter(id, &p_effect_a)?)
                .await?;
            let effect_a = rack.recv::<Loan<EFFECT_A>>().await?;
            mount
                .send::<Loan<EFFECT_B>>(rv.enter(id, &p_effect_b)?)
                .await?;
            let effect_b = rack.recv::<Loan<EFFECT_B>>().await?;
            mount
                .send::<Loan<EFFECT_C>>(rv.enter(id, &p_effect_c)?)
                .await?;
            let effect_c = rack.recv::<Loan<EFFECT_C>>().await?;
            mount
                .send::<Loan<EFFECT_D>>(rv.enter(id, &p_effect_d)?)
                .await?;
            let effect_d = rack.recv::<Loan<EFFECT_D>>().await?;
            mount
                .send::<Loan<CORE_STORE>>(rv.enter(id, &p_core_store)?)
                .await?;
            let core_store = rack.recv::<Loan<CORE_STORE>>().await?;
            mount
                .send::<Loan<CONFIG_STORE>>(rv.enter(id, &p_config_store)?)
                .await?;
            let config_store = rack.recv::<Loan<CONFIG_STORE>>().await?;
            mount
                .send::<Loan<MODELS_STORE>>(rv.enter(id, &p_models_store)?)
                .await?;
            let models_store = rack.recv::<Loan<MODELS_STORE>>().await?;
            mount
                .send::<Loan<API_STORE>>(rv.enter(id, &p_api_store)?)
                .await?;
            let api_store = rack.recv::<Loan<API_STORE>>().await?;
            mount
                .send::<Loan<SLOT_0_STORE>>(rv.enter(id, &p_slot_0_store)?)
                .await?;
            let slot_0_store = rack.recv::<Loan<SLOT_0_STORE>>().await?;
            mount
                .send::<Loan<SLOT_1_STORE>>(rv.enter(id, &p_slot_1_store)?)
                .await?;
            let slot_1_store = rack.recv::<Loan<SLOT_1_STORE>>().await?;
            mount.send::<Loan<A>>(rv.enter(id, &p_a)?).await?;
            let a = builders.recv::<Loan<A>>().await?;
            mount.send::<Loan<B>>(rv.enter(id, &p_b)?).await?;
            let b = builders.recv::<Loan<B>>().await?;
            mount.send::<Loan<C>>(rv.enter(id, &p_c)?).await?;
            let c = builders.recv::<Loan<C>>().await?;
            mount.send::<Loan<D>>(rv.enter(id, &p_d)?).await?;
            let d = builders.recv::<Loan<D>>().await?;
            hibana_runtime::race(
                async {
                    async {
                        wash::<A, FILE_A, A_VM>(&module, rv.enter(id, &p_a_vm)?, file_a).await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_a_io)?,
                            PrivateFs::new(term_a, bus, &super::global::BUILDER_FILES[..1]),
                        )
                        .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_a_data)?;
                        file_metadata::serve(
                            &mut data.borrow(&mut ()),
                            [super::global::BUILDER_FILES[0]],
                        )
                        .await?;
                    };
                    async {
                        wash::<B, FILE_B, B_VM>(&module, rv.enter(id, &p_b_vm)?, file_b).await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_b_io)?,
                            PrivateFs::new(term_b, bus, &super::global::BUILDER_FILES[..1]),
                        )
                        .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_b_data)?;
                        file_metadata::serve(
                            &mut data.borrow(&mut ()),
                            [super::global::BUILDER_FILES[0]],
                        )
                        .await?;
                    };
                    async {
                        wash::<C, FILE_C, C_VM>(&module, rv.enter(id, &p_c_vm)?, file_c).await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_c_io)?,
                            PrivateFs::new(term_c, bus, &super::global::BUILDER_FILES[..1]),
                        )
                        .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_c_data)?;
                        file_metadata::serve(
                            &mut data.borrow(&mut ()),
                            [super::global::BUILDER_FILES[0]],
                        )
                        .await?;
                    };
                    async {
                        wash::<D, FILE_D, D_VM>(&module, rv.enter(id, &p_d_vm)?, file_d).await?;
                    };
                    async {
                        private_io::run(
                            &mut rv.enter(id, &p_d_io)?,
                            PrivateFs::new(term_d, bus, &super::global::BUILDER_FILES[..1]),
                        )
                        .await?;
                    };
                    async {
                        let mut data = rv.enter(id, &p_d_data)?;
                        file_metadata::serve(
                            &mut data.borrow(&mut ()),
                            [super::global::BUILDER_FILES[0]],
                        )
                        .await?;
                    };
                    Ok::<(), ShellError>(())
                },
                async {
                    async {
                        store::<CORE_STORE, CORE, A, B>(core_store, rv.enter(id, &p_core)?).await?;
                    };
                    async {
                        store::<CONFIG_STORE, CONFIG, A, D>(config_store, rv.enter(id, &p_config)?)
                            .await?;
                    };
                    async {
                        store::<MODELS_STORE, MODELS, B, C>(models_store, rv.enter(id, &p_models)?)
                            .await?;
                    };
                    async {
                        store::<API_STORE, API, C, D>(api_store, rv.enter(id, &p_api)?).await?;
                    };
                    async {
                        store::<SLOT_0_STORE, SLOT_0, A, B>(slot_0_store, rv.enter(id, &p_slot_0)?)
                            .await?;
                    };
                    async {
                        store::<SLOT_1_STORE, SLOT_1, C, D>(slot_1_store, rv.enter(id, &p_slot_1)?)
                            .await?;
                    };
                    async {
                        builder::<A, SLOT_0, CORE, CONFIG>(a).await?;
                    };
                    async {
                        compiler::<A, EFFECT_A, SLOT_0, CORE, CONFIG>(effect_a, &effects).await?;
                    };
                    async {
                        builder::<B, SLOT_0, CORE, MODELS>(b).await?;
                    };
                    async {
                        compiler::<B, EFFECT_B, SLOT_0, CORE, MODELS>(effect_b, &effects).await?;
                    };
                    async {
                        builder::<C, SLOT_1, API, MODELS>(c).await?;
                    };
                    async {
                        compiler::<C, EFFECT_C, SLOT_1, API, MODELS>(effect_c, &effects).await?;
                    };
                    async {
                        builder::<D, SLOT_1, API, CONFIG>(d).await?;
                    };
                    async {
                        compiler::<D, EFFECT_D, SLOT_1, API, CONFIG>(effect_d, &effects).await?;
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
        Some("10H compilation with two slots and four material inputs"),
    )
    .await
}
