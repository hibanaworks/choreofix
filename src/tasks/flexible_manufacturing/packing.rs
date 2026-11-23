//! A packager can submit a batch to its physical owner and read the actual outcome.
use super::{
    global::{Accepted, Returned, WORKER_A, WORKER_B, WORKER_C, WORKER_D},
    inspection::order_file,
    plant::{DEPOT, DRIVE_A, DRIVE_B, DRIVE_C, DRIVE_D, Part},
};
use crate::shell::{
    GUEST_MEMORY_BYTES, ShellResult,
    global::{Exit, FileExit, Loan, file_metadata, private_io},
    imp::service::SimulatorOperation,
};
use hibana::{
    Endpoint, g,
    runtime::{
        program::Projectable,
        wire::{CodecError, Payload, ReceivedPayload, WireEncode, WirePayload},
    },
};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage, choreofs::ChoreoFsObject,
};

pub(super) const PACKAGER: u8 = 46;
pub(super) const PACKAGER_TERM: u8 = 47;
pub(super) const SHIPPING: u8 = 48;
pub(super) const BATCHES: u8 = 49;
pub(super) const FILES: [ChoreoFsObject<'static>; 4] = [
    order_file(b"service/package_goods/worker_a_batch", 4),
    order_file(b"service/package_goods/worker_b_batch", 5),
    order_file(b"service/package_goods/worker_c_batch", 6),
    order_file(b"service/package_goods/worker_d_batch", 7),
];

pub(super) struct Batch<'a, const WORKER: u8>(&'a [u8]);
impl<const WORKER: u8> Batch<'_, WORKER> {
    pub(super) const NAME: &'static str = match WORKER {
        WORKER_A => "worker_a_batch",
        WORKER_B => "worker_b_batch",
        WORKER_C => "worker_c_batch",
        WORKER_D => "worker_d_batch",
        _ => panic!("invalid batch owner"),
    };
}
impl<const WORKER: u8> WireEncode for Batch<'_, WORKER> {
    fn encode_into(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.0.encode_into(out)
    }
}
impl<const WORKER: u8> WirePayload for Batch<'_, WORKER> {
    const SCHEMA_ID: u32 = 0xac11_7000 + WORKER as u32;
    type Decoded<'a> = ReceivedPayload<'a, Self>;
    fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
        let value: serde_json::Value =
            serde_json::from_slice(input.as_bytes()).map_err(|_| CodecError::Malformed)?;
        if value == serde_json::json!({"batch_id":Self::NAME}) {
            Ok(())
        } else {
            Err(CodecError::Malformed)
        }
    }
    fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
        input
    }
}
impl<const WORKER: u8> SimulatorOperation for Batch<'_, WORKER> {
    const RPC: (&'static str, &'static str) = ("PACKAGER", "package_goods");
}
pub(super) type Pack<'a, const LABEL: u8, const WORKER: u8> = g::Msg<LABEL, Batch<'a, WORKER>>;
pub(super) type Closed<const LABEL: u8> = g::Msg<LABEL, i32>;

fn batch<const WORKER: u8, const DRIVE: u8, const PK: u8, const END: u8>() -> impl Projectable {
    let pack = g::seq(
        g::send::<BATCHES, DRIVE, Pack<PK, WORKER>>(),
        g::seq(
            g::send::<DRIVE, BATCHES, Accepted<PK>>(),
            g::send::<DRIVE, BATCHES, Part<PK>>(),
        ),
    );
    let close = g::send::<BATCHES, DRIVE, Closed<END>>();
    g::route(g::seq(pack.roll(), close), close)
}
pub(super) fn global() -> impl Projectable {
    let files = g::par(
        g::par(
            batch::<WORKER_A, DRIVE_A, 172, 176>(),
            batch::<WORKER_B, DRIVE_B, 173, 177>(),
        ),
        g::par(
            batch::<WORKER_C, DRIVE_C, 174, 178>(),
            batch::<WORKER_D, DRIVE_D, 175, 179>(),
        ),
    );
    let close = g::send::<BATCHES, SHIPPING, FileExit>();
    let metadata = g::route(
        g::seq(file_metadata::<BATCHES, SHIPPING>().roll(), close),
        close,
    );
    g::seq(
        g::send::<DEPOT, PACKAGER, Loan<BATCHES>>(),
        g::seq(
            g::par(
                g::par(files, metadata),
                g::seq(
                    private_io::<PACKAGER, PACKAGER_TERM>(),
                    g::send::<PACKAGER, PACKAGER_TERM, Exit>(),
                ),
            ),
            g::send::<PACKAGER, DEPOT, Returned<BATCHES>>(),
        ),
    )
}

pub(super) async fn packager(mut guest: Endpoint<'_, PACKAGER>, wash: &[u8]) -> ShellResult<()> {
    let batches = guest.recv::<Loan<BATCHES>>().await?;
    let [mut a, mut b, mut c, mut d] = [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
    let [mut ra, mut rb, mut rc, mut rd] = [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
    let file = ChoreoFsFile::new(FILES[0], batches)
        .write_as::<Pack<172, WORKER_A>>(&mut a)
        .close_with::<Accepted<172>>()
        .read_as::<Part<172>>(&mut ra)
        .file(FILES[1])?
        .write_as::<Pack<173, WORKER_B>>(&mut b)
        .close_with::<Accepted<173>>()
        .read_as::<Part<173>>(&mut rb)
        .file(FILES[2])?
        .write_as::<Pack<174, WORKER_C>>(&mut c)
        .close_with::<Accepted<174>>()
        .read_as::<Part<174>>(&mut rc)
        .file(FILES[3])?
        .write_as::<Pack<175, WORKER_D>>(&mut d)
        .close_with::<Accepted<175>>()
        .read_as::<Part<175>>(&mut rd);
    let files = ChoreoFsFiles::new(guest).file(file)?;
    let mut memory = vec![0; GUEST_MEMORY_BYTES];
    let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
    let (exit, files) = storage
        .init(wash, GuestMemory::new(&mut memory), files)?
        .run()
        .await?;
    let status = exit.status() as i32;
    let (mut guest, (file, ())) = files.into_parts();
    let mut batches = file.into_endpoint();
    batches.send::<Closed<176>>(&status).await?;
    batches.send::<Closed<177>>(&status).await?;
    batches.send::<Closed<178>>(&status).await?;
    batches.send::<Closed<179>>(&status).await?;
    batches.send::<FileExit>(&status).await?;
    guest.send::<Exit>(&status).await?;
    guest.send::<Returned<BATCHES>>(batches).await?;
    Ok(())
}
