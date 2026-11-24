//! 15M lithography up to release of the calibrated wafer from the stepper.
use super::{
    DoseFailed, DosePassed, ETCH_CHAMBER, ETCH_PROFILE, EXPOSURE_DOSE, Expose, Exposed,
    InstrumentRequest, LITHO, LITHO_FILES, LITHO_INBOX, LITHO_TERM, MONITOR, MonitorReading,
    MonitorRequest, STAGE, STEPPER, recipient_io,
};
use choreofix::{
    imp::{json::encode, projection::rows},
    shell::{
        GUEST_MEMORY_BYTES, ShellError, ShellResult,
        global::{Exit, FileExit, Loan},
        imp::{
            bus::Bus,
            private_fs::PrivateFs,
            review_reply::ReviewReply,
            service::{PairedEffects, ReceivedEffects, ResourceReceipt},
        },
        localside,
    },
};
use hibana::{
    g::{self, Message},
    runtime::{SessionKitStorage, ids::SessionId, program::project},
};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, FdSpec, ObjectId},
    protocol::{FdBinding, FdReadRow, FdWriteRow},
};
use serde_json::json;

type Profile = g::Msg<ETCH_PROFILE, InstrumentRequest<ETCH_PROFILE>>;
type ProfileReading<'a> = g::Msg<93, &'a [u8]>;
type ProfilePassed<'a> = g::Msg<94, ReviewReply<'a, true>>;
type ProfileFailed<'a> = g::Msg<95, ReviewReply<'a, false>>;

#[hibana_runtime::scope]
pub(super) async fn run(path: &str) -> ShellResult<()> {
    let dose = g::seq(
        g::send::<LITHO_INBOX, STAGE, MonitorRequest<EXPOSURE_DOSE>>(),
        g::send::<STAGE, MONITOR, MonitorRequest<EXPOSURE_DOSE>>(),
    );
    let read_dose = g::send::<MONITOR, LITHO_INBOX, MonitorReading<EXPOSURE_DOSE>>();
    let passed_dose = g::seq(
        g::send::<MONITOR, STAGE, DosePassed>(),
        g::seq(g::send::<MONITOR, ETCH_CHAMBER, Loan<STAGE>>(), read_dose),
    );
    let failed_dose = g::seq(
        g::send::<MONITOR, STAGE, DoseFailed>(),
        g::seq(read_dose, dose),
    );
    let profile = g::seq(
        g::send::<LITHO_INBOX, STAGE, Profile>(),
        g::send::<STAGE, ETCH_CHAMBER, Profile>(),
    );
    let read_profile = g::send::<ETCH_CHAMBER, LITHO_INBOX, ProfileReading>();
    let passed_profile = g::seq(
        g::send::<ETCH_CHAMBER, STAGE, ProfilePassed>(),
        g::seq(
            g::send::<ETCH_CHAMBER, STEPPER, Loan<STAGE>>(),
            read_profile,
        ),
    );
    let failed_profile = g::seq(
        g::send::<ETCH_CHAMBER, STAGE, ProfileFailed>(),
        g::seq(read_profile, profile),
    );
    let load = g::seq(
        g::send::<LITHO_INBOX, STAGE, Expose>(),
        g::send::<STEPPER, MONITOR, Loan<STAGE>>(),
    );
    let wafer = g::seq(
        load,
        g::par(
            g::send::<STEPPER, LITHO_INBOX, Exposed>(),
            g::seq(
                g::seq(
                    dose,
                    g::route(passed_dose, g::seq(failed_dose.roll(), passed_dose)),
                ),
                g::seq(
                    profile,
                    g::route(
                        passed_profile,
                        g::seq(failed_profile.roll(), passed_profile),
                    ),
                ),
            ),
        ),
    );
    let source = g::seq(
        g::send::<LITHO_FILES, LITHO, Loan<LITHO_INBOX>>(),
        g::par(
            wafer.roll(),
            recipient_io::<LITHO, LITHO_INBOX, LITHO_FILES, LITHO_TERM>(),
        ),
    );

    let vm_p = project::<LITHO>(&source);
    let file_p = project::<LITHO_INBOX>(&source);
    let meta_p = project::<LITHO_FILES>(&source);
    let term_p = project::<LITHO_TERM>(&source);
    let stepper_p = project::<STEPPER>(&source);
    let stage_p = project::<STAGE>(&source);
    let monitor_p = project::<MONITOR>(&source);
    let etch_p = project::<ETCH_CHAMBER>(&source);
    const SESSION: u32 = 151;
    let projection = json!({"type":"compiled_projection","format_version":1,"task":"15M","session":SESSION,
        "roles":{"LITHO":LITHO,"LITHO_INBOX":LITHO_INBOX,"LITHO_FILES":LITHO_FILES,"LITHO_TERM":LITHO_TERM,
        "STEPPER":STEPPER,"STAGE":STAGE,"MONITOR":MONITOR,"ETCH_CHAMBER":ETCH_CHAMBER},
        "labels":{"Expose":Expose::LOGICAL_LABEL,"Exposed":Exposed::LOGICAL_LABEL,"Dose":EXPOSURE_DOSE,"Profile":ETCH_PROFILE,"ProfileReading":ProfileReading::LOGICAL_LABEL},
        "programs":[rows(&vm_p),rows(&file_p),rows(&meta_p),rows(&term_p),rows(&stepper_p),rows(&stage_p),rows(&monitor_p),rows(&etch_p)]});
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }

    let module = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (mut connection, mut io, [shell]) =
        Bus::open(["LITHOGRAPHER"], [(session, LITHO_INBOX), (session, STAGE)]);
    let (bus, effects) = connection.split();
    bus.projected(projection);
    let capture = |event| bus.capture(event);
    let mut slab = vec![0; 1024 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&capture);
    let tap = rv.tap();

    let files = [
        (b"service/run_stepper_exposure".as_slice(), 4u8),
        (b"service/check_monitoring", 5),
        (b"service/run_etch_process", 6),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(fd.into()),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });

    let trial = async {
        let mut vm = rv.enter(session, &vm_p)?;
        let mut metadata = rv.enter(session, &meta_p)?;
        let file = rv.enter(session, &file_p)?;
        let mut terminal = rv.enter(session, &term_p)?;
        async {
            let inbox = vm.recv::<Loan<LITHO_INBOX>>().await?;
            let [
                mut load,
                mut loaded,
                mut dose,
                mut dosed,
                mut profile,
                mut profiled,
            ] = [(); 6].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(files[0], inbox)
                .write_as::<Expose>(&mut load)
                .read_as::<Exposed>(&mut loaded)
                .file(files[1])?
                .write_as::<MonitorRequest<EXPOSURE_DOSE>>(&mut dose)
                .read_as::<MonitorReading<EXPOSURE_DOSE>>(&mut dosed)
                .file(files[2])?
                .write_as::<Profile>(&mut profile)
                .read_as::<ProfileReading>(&mut profiled);
            let mounts = ChoreoFsFiles::new(vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            file.into_endpoint().send::<FileExit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        async { localside::file_metadata::run(&mut metadata, file, files).await };
        async {
            localside::private_io::run(&mut terminal, PrivateFs::new(shell, bus, &files)).await
        };
        Ok::<(), ShellError>(())
    };
    let instruments = async {
        async {
            let mut stepper = rv.enter(session, &stepper_p)?;
            let mut stage = rv.enter(session, &stage_p)?;
            loop {
                let result = effects.apply(stage.recv::<Expose>().await?).await?;
                let bytes = encode(&result)?;
                stepper.send::<Loan<STAGE>>(stage).await?;
                stepper.send::<Exposed>(&bytes.as_slice()).await?;
                stage = stepper.recv::<Loan<STAGE>>().await?;
            }
        };
        async {
            let mut monitor = rv.enter(session, &monitor_p)?;
            loop {
                let mut stage = monitor.recv::<Loan<STAGE>>().await?;
                loop {
                    let first = ResourceReceipt::retain(
                        stage.recv::<MonitorRequest<EXPOSURE_DOSE>>().await?,
                    );
                    let arguments = InstrumentRequest::<EXPOSURE_DOSE>::try_from(first.as_bytes())?;
                    stage
                        .send::<MonitorRequest<EXPOSURE_DOSE>>(&arguments)
                        .await?;
                    let second = monitor.recv::<MonitorRequest<EXPOSURE_DOSE>>().await?;
                    let result = effects.apply_pair(first, second).await?;
                    let bytes = encode(&result)?;
                    if result["success"] == true {
                        monitor
                            .send::<DosePassed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                        stage.recv::<DosePassed>().await?;
                        monitor.send::<Loan<STAGE>>(stage).await?;
                        monitor
                            .send::<MonitorReading<EXPOSURE_DOSE>>(&bytes.as_slice())
                            .await?;
                        break;
                    }
                    monitor
                        .send::<DoseFailed>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                    stage.recv::<DoseFailed>().await?;
                    monitor
                        .send::<MonitorReading<EXPOSURE_DOSE>>(&bytes.as_slice())
                        .await?;
                }
            }
        };
        let mut chamber = rv.enter(session, &etch_p)?;
        loop {
            let mut stage = chamber.recv::<Loan<STAGE>>().await?;
            loop {
                let first = ResourceReceipt::retain(stage.recv::<Profile>().await?);
                let arguments = InstrumentRequest::<ETCH_PROFILE>::try_from(first.as_bytes())?;
                stage.send::<Profile>(&arguments).await?;
                let second = chamber.recv::<Profile>().await?;
                let result = effects.apply_pair(first, second).await?;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    chamber
                        .send::<ProfilePassed>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                    stage.recv::<ProfilePassed>().await?;
                    chamber.send::<Loan<STAGE>>(stage).await?;
                    chamber.send::<ProfileReading>(&bytes.as_slice()).await?;
                    break;
                }
                chamber
                    .send::<ProfileFailed>(&ReviewReply::from_bytes(&bytes)?)
                    .await?;
                stage.recv::<ProfileFailed>().await?;
                chamber.send::<ProfileReading>(&bytes.as_slice()).await?;
            }
        }
    };
    let result = hibana_runtime::race(hibana_runtime::race(trial, instruments), io.run(bus)).await;
    bus.checkpoint(SESSION, tap.checkpoint());
    io.finish(
        bus,
        result,
        Some("15M lithographer exposure, dose and OPC cross-calibration"),
    )
    .await
}
