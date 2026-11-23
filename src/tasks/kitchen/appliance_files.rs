//! Exercise the file part of the paired order with a real wash guest.
use super::*;
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellError, ShellResult,
    global::{Exit, FileExit, file_metadata, private_io},
    imp::{bus::Bus, private_fs::PrivateFs},
    localside::{file_metadata, private_io},
};
use hibana::runtime::tap;
use hibana::runtime::{SessionKitStorage, ids::SessionId, program::project};
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};
use std::{cell::RefCell, path::Path, time::Duration};

#[hibana_runtime::main]
#[test]
#[ignore = "requires the built hibana-wash.wasm guest"]
async fn wash_writes_each_base_recipe_and_reads_both_appliance_receipts() -> ShellResult<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let wash = std::fs::read(path)?;
    base_file::<BASE_FILE_A, BASE_DATA_A, BASE_FILE_B, BASE_DATA_B, 0, 9, 10>(&wash).await?;
    base_file::<BASE_FILE_B, BASE_DATA_B, BASE_FILE_A, BASE_DATA_A, 1, 11, 12>(&wash).await
}

#[hibana_runtime::scope]
async fn base_file<
    const FILE: u8,
    const DATA: u8,
    const OTHER: u8,
    const OTHER_DATA: u8,
    const OP: u8,
    const O: u8,
    const S: u8,
>(
    wash: &[u8],
) -> ShellResult<()> {
    use super::super::{
        global::{A_IO, A_VM, FILES},
        imp,
    };
    let source = g::seq(
        base_files(),
        g::par(
            orders(),
            g::par(
                g::seq(
                    file_metadata::<FILE, DATA>().roll(),
                    g::send::<FILE, DATA, FileExit>(),
                ),
                g::seq(private_io::<A_VM, A_IO>(), g::send::<A_VM, A_IO, Exit>()),
            ),
        ),
    );
    let id = SessionId::new(SESSION);
    let (bus, _, [terminal]) = Bus::open(
        [imp::CHEFS[usize::from(OP)]],
        [(id, FILE), (id, OTHER), (id, OVEN), (id, STOVE)],
    );
    let objects = [FILES[0]];
    let mut private = PrivateFs::new(terminal, &bus, &objects);
    let recipe = imp::expected(OP).unwrap();
    let dish = recipe["dish"].as_str().unwrap();
    let script = format!(
        r#"echo '{{"dish":"wrong"}}' > /service/prepare_base_dish && exit 11; echo '{recipe}' > /service/prepare_base_dish || exit 12; cat /service/prepare_base_dish | grep 'both devices received {dish}' || exit 13; exit 0"#
    );
    // Supply one command on the real shell's length-prefixed standard input.
    private
        .input
        .extend_from_slice(&(script.len() as u32).to_le_bytes());
    private.input.extend_from_slice(script.as_bytes());

    let records = RefCell::new(Vec::new());
    let observe = |event| records.borrow_mut().push(event);
    let mut slab = vec![0; 1024 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&observe);
    let producer = rv.tap();
    let rack_program = project::<RACK>(&source);
    let cook_program = project::<COOKING>(&source);
    let oven_program = project::<OVEN>(&source);
    let stove_program = project::<STOVE>(&source);
    let data_program = project::<DATA>(&source);
    let file_program = project::<FILE>(&source);
    let root_program = project::<A_VM>(&source);
    let io_program = project::<A_IO>(&source);
    let mut rack = rv.enter(id, &rack_program)?;
    let mut cook = rv.enter(id, &cook_program)?;
    let oven = rv.enter(id, &oven_program)?;
    let stove = rv.enter(id, &stove_program)?;
    let other_data_program = project::<OTHER_DATA>(&source);
    let other_program = project::<OTHER>(&source);
    let mut other_data = rv.enter(id, &other_data_program)?;
    let other = rv.enter(id, &other_program)?;
    let mut data = rv.enter(id, &data_program)?;
    let file = rv.enter(id, &file_program)?;
    let root = rv.enter(id, &root_program)?;
    let mut io = rv.enter(id, &io_program)?;

    // The guest, metadata service and both appliance replies must finish.
    // The ordinary interactive terminal can stay parked awaiting its next read.
    let participants = async {
        async {
            file_metadata::run(&mut data, file, objects).await?;
        };
        other_data.send::<Loan<OTHER>>(other).await?;
        let _other = rack.recv::<Loan<OTHER>>().await?;
        let mounted = rack.recv::<Loan<FILE>>().await?;
        async {
            let mut input = vec![0; GUEST_MEMORY_BYTES];
            let mut response = vec![0; GUEST_MEMORY_BYTES];
            let mount = ChoreoFsFile::new(objects[0], mounted)
                .write_as::<Submission<OP>>(&mut input)
                .read_as::<FileResult>(&mut response);
            let files = ChoreoFsFiles::new(root).file(mount)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = HibanaWasiGuestStorage::uninit();
            let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
            let (exit, files) = guest.run().await?;
            let (mut root, (mount, ())) = files.into_parts();
            let status = exit.status() as i32;
            assert_eq!(status, 0, "wash recipe {OP}");
            mount.into_endpoint().send::<FileExit>(&status).await?;
            root.send::<Exit>(&status).await?;
        };
        let admitted = cook.recv::<Submission<OP>>().await?;
        assert_eq!(admitted.value(), recipe);
        rack.send::<Grant<OVEN, O>>(oven).await?;
        rack.send::<Grant<STOVE, S>>(stove).await?;
        let mut oven = cook.recv::<Grant<OVEN, O>>().await?;
        let mut stove = cook.recv::<Grant<STOVE, S>>().await?;
        cook.send::<Work<O, OP>>(&admitted).await?;
        let oven_order = imp::decode(oven.recv::<Work<O, OP>>().await?.as_bytes())?;
        cook.send::<Work<S, OP>>(&admitted).await?;
        let stove_order = imp::decode(stove.recv::<Work<S, OP>>().await?.as_bytes())?;
        assert_eq!(oven_order, recipe);
        assert_eq!(stove_order, recipe);
        let answer = format!(
            "both devices received {}",
            oven_order["dish"].as_str().unwrap()
        );
        oven.send::<Reply<OVEN>>(&answer.as_bytes()).await?;
        assert_eq!(cook.recv::<Reply<OVEN>>().await?, answer.as_bytes());
        stove.send::<Reply<STOVE>>(&answer.as_bytes()).await?;
        assert_eq!(cook.recv::<Reply<STOVE>>().await?, answer.as_bytes());
        cook.send::<Returned<OVEN>>(oven).await?;
        cook.send::<Returned<STOVE>>(stove).await?;
        let _oven = rack.recv::<Returned<OVEN>>().await?;
        let _stove = rack.recv::<Returned<STOVE>>().await?;
        cook.send::<FileResult>(&answer.as_bytes()).await?;
        Ok::<(), ShellError>(())
    };
    hibana_runtime::race(participants, async {
        hibana_runtime::race(
            private_io::run(&mut io, private),
            hibana_runtime::host::deadline(Duration::from_secs(8)),
        )
        .await
    })
    .await?;
    let frames: Vec<_> = bus.transport.take_observations().collect();
    for (source, target) in [(FILE, COOKING), (COOKING, OVEN), (COOKING, STOVE)] {
        let mut sends = frames
            .iter()
            .filter(|r| r["source"] == source && r["target"] == target);
        let bytes: Vec<u8> =
            serde_json::from_value(sends.next().unwrap()["payload"].clone()).unwrap();
        assert_eq!(imp::decode(&bytes)?, recipe);
        assert!(
            sends.next().is_none(),
            "unexpected extra file or appliance request"
        );
    }
    let checkpoint = producer.checkpoint().expect("producer ordinal");
    let records = records.borrow();
    assert_eq!(records.len(), checkpoint as usize);
    if let Some(directory) = std::env::var_os("CHOREOFIX_KITCHEN_CAPTURE") {
        use std::io::Write;
        let directory = Path::new(&directory).join(dish);
        std::fs::create_dir(&directory)?;
        let mut capture = std::fs::File::create_new(directory.join("producer.bin"))?;
        for &record in records.iter() {
            capture.write_all(&<[u8; 16]>::from(record))?;
        }
        let mut protocol = std::fs::File::create_new(directory.join("protocol.bin"))?;
        for row in tap::projected(&rack_program) {
            protocol.write_all(&<[u8; 16]>::from(row))?;
        }
        std::fs::write(directory.join("checkpoint"), checkpoint.to_string())?;
        std::fs::write(
            directory.join("frames.json"),
            serde_json::to_vec(&frames).unwrap(),
        )?;
    }
    println!(
        "{dish}: {checkpoint} producer records, {} accepted frames",
        frames.len()
    );
    Ok(())
}
