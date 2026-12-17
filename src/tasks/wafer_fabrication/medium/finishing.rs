use super::super::{ALIGNER, Measure, Mount, THICKNESS_VERIFICATION, WAFER};
use super::{DEP_INBOX, Dimension, InstrumentRequest, Loan, METROLOGY, STAGE, STEPPER};
use choreofix::shell::{
    ShellResult,
    imp::{bus::Bus, review_reply::ReviewReply},
};
use core::{
    cell::RefCell,
    future::{Future, poll_fn},
    task::Poll,
};
use hibana::{
    Endpoint, g,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
        tap,
    },
};
use hibana_epf::{Acceptance, AuditStorage, Capture, ExecutionStorage, Protocol, RecordId, Unfold};

type VerifyRequested = g::Msg<113, InstrumentRequest<THICKNESS_VERIFICATION>>;
type MountRequested = g::Msg<114, InstrumentRequest<STEPPER>>;
type VerifyStage<'r> = g::Msg<115, Endpoint<'r, STAGE>>;
type ReferenceStage<'r> = g::Msg<116, Endpoint<'r, STAGE>>;
type Datum = g::Msg<117, ()>;

const ADMISSION: u8 = 0;
const EXPOSURE: u8 = 1;
const DEPOSITION: u8 = 2;
const ETCH: u8 = 3;

type Granted<const ROLE: u8> = g::Msg<ROLE, u32>;
type CollectCalibration<const ROLE: u8> = g::Msg<ROLE, ()>;
type Calibrated<const ROLE: u8> = g::Msg<ROLE, u64>;

const FIRST_SLOT: u8 = 4;
const SECOND_SLOT: u8 = 5;
const INSTRUMENT: u8 = 6;
const CALIBRATOR: u8 = 7;
const FIRST_FAILED: u8 = 8;
const SECOND_FAILED: u8 = 9;

type SlotCalibrated<'a, const SLOT: u8> = g::Msg<SLOT, ReviewReply<'a, true>>;
type SlotCalibrationFailed<'a, const LABEL: u8> = g::Msg<LABEL, ReviewReply<'a, false>>;
type RetryCalibration<const SLOT: u8> = g::Msg<SLOT, u64>;

fn calibration_slot<const SLOT: u8, const FAILED: u8>() -> impl Projectable + Copy {
    let attempt = g::seq(
        g::send::<SLOT, INSTRUMENT, RetryCalibration<SLOT>>(),
        g::route(
            g::send::<INSTRUMENT, SLOT, SlotCalibrated<SLOT>>(),
            g::send::<INSTRUMENT, SLOT, SlotCalibrationFailed<FAILED>>(),
        ),
    );
    g::seq(
        g::send::<ADMISSION, CALIBRATOR, Loan<SLOT>>(),
        g::seq(
            g::send::<SLOT, INSTRUMENT, Granted<SLOT>>(),
            g::seq(
                attempt.roll(),
                g::seq(
                    g::send::<SLOT, ADMISSION, SlotCalibrated<SLOT>>(),
                    g::send::<CALIBRATOR, ADMISSION, Loan<SLOT>>(),
                ),
            ),
        ),
    )
    .roll()
}

fn check_capture(
    snapshot: &[tap::TapEvent],
    captures: &[Capture<'_>],
    observed_producers: &[usize],
    session: SessionId,
) -> usize {
    let count = observed_producers.len();
    let capacity = count * 2 + 1;
    let mut source_workspace = vec![0; Protocol::workspace_len(snapshot).unwrap()];
    let protocol = Protocol::new(snapshot, &mut source_workspace).unwrap();
    let mut workspace = vec![0; protocol.audit_workspace_len(captures, capacity).unwrap()];
    let mut unfolding = vec![Unfold::Source; capacity];
    let mut prospective_unfolding = vec![
        Unfold::Source;
        protocol
            .prospective_unfolding_capacity(unfolding.len())
            .unwrap()
    ];
    let id = RecordId {
        producer: 0,
        ordinal: 0,
    };
    let mut order = vec![id; count];
    let mut occurrences = vec![None; count];
    let mut acceptances = vec![
        Acceptance {
            first_poll: id,
            before: 0,
        };
        count
    ];
    let audit = protocol
        .audit(
            captures,
            AuditStorage {
                unfolding: &mut unfolding,
                execution: ExecutionStorage {
                    prospective_unfolding: &mut prospective_unfolding,
                    session: session.raw(),
                    observed_producers,
                    order: &mut order,
                    occurrences: &mut occurrences,
                    acceptances: &mut acceptances,
                },
            },
            &mut workspace,
        )
        .unwrap();
    assert_eq!(audit.execution().order.len(), count);
    audit.execution().acceptances.len()
}

#[hibana_runtime::main]
#[test]
async fn calibration_grants_can_reuse_two_endpoint_slots() -> ShellResult<()> {
    let source = g::par(
        calibration_slot::<FIRST_SLOT, FIRST_FAILED>(),
        calibration_slot::<SECOND_SLOT, SECOND_FAILED>(),
    );
    assert_eq!(g::diagnose(&source), None);

    let session = SessionId::new(15);
    let (mut connection, _, _) = Bus::open([], [(session, FIRST_SLOT), (session, SECOND_SLOT)]);
    let (bus, _) = connection.split();
    let wire = &bus.transport;
    let captures = RefCell::new(std::array::from_fn::<_, 3, _>(|_| Vec::new()));
    let observed_producers = RefCell::new(Vec::new());
    let [dispatch_observer, calibrator_observer, instrument_observer] = [0, 1, 2].map(|producer| {
        let captures = &captures;
        let observed_producers = &observed_producers;
        move |event| {
            captures.borrow_mut()[producer].push(event);
            observed_producers.borrow_mut().push(producer);
        }
    });
    let [
        mut admission_slab,
        mut calibration_slab,
        mut instrument_slab,
    ] = std::array::from_fn(|_| vec![0; 64 * 1024]);
    let [
        mut admission_storage,
        mut calibration_storage,
        mut instrument_storage,
    ] = std::array::from_fn(|_| SessionKitStorage::uninit());
    let admission = admission_storage
        .init()
        .rendezvous(&mut admission_slab, wire)?;
    let calibration = calibration_storage
        .init()
        .rendezvous(&mut calibration_slab, wire)?;
    let instrument = instrument_storage
        .init()
        .rendezvous(&mut instrument_slab, wire)?;
    admission.observe(&dispatch_observer);
    calibration.observe(&calibrator_observer);
    instrument.observe(&instrument_observer);
    let dispatch_program = project::<ADMISSION>(&source);
    let mut dispatch = admission.enter(session, &dispatch_program)?;
    let mut calibrator = calibration.enter(session, &project::<CALIBRATOR>(&source))?;
    let mut receiver = instrument.enter(session, &project::<INSTRUMENT>(&source))?;
    let calibrated = [11, 22, 33, 44].map(|receipt| {
        serde_json::json!({"success": true, "data": {"receipt": receipt}}).to_string()
    });
    let failed = br#"{"success":false,"data":{"receipt":10}}"#;

    dispatch
        .send::<Loan<FIRST_SLOT>>(admission.enter(session, &project::<FIRST_SLOT>(&source))?)
        .await?;
    let mut first = calibrator.recv::<Loan<FIRST_SLOT>>().await?;
    first.send::<Granted<FIRST_SLOT>>(&1).await?;
    assert_eq!(receiver.recv::<Granted<FIRST_SLOT>>().await?, 1);
    first.send::<RetryCalibration<FIRST_SLOT>>(&1).await?;
    assert_eq!(receiver.recv::<RetryCalibration<FIRST_SLOT>>().await?, 1);

    dispatch
        .send::<Loan<SECOND_SLOT>>(admission.enter(session, &project::<SECOND_SLOT>(&source))?)
        .await?;
    let mut second = calibrator.recv::<Loan<SECOND_SLOT>>().await?;
    second.send::<Granted<SECOND_SLOT>>(&2).await?;
    assert_eq!(receiver.recv::<Granted<SECOND_SLOT>>().await?, 2);
    second.send::<RetryCalibration<SECOND_SLOT>>(&2).await?;
    assert_eq!(receiver.recv::<RetryCalibration<SECOND_SLOT>>().await?, 2);

    receiver
        .send::<SlotCalibrationFailed<FIRST_FAILED>>(&ReviewReply::from_bytes(failed)?)
        .await?;
    let result = first.offer().await?;
    assert_eq!(result.label(), FIRST_FAILED);
    assert_eq!(
        result.recv::<SlotCalibrationFailed<FIRST_FAILED>>().await?,
        failed
    );
    assert!(wire.take_observations().count() > 0);
    assert!(ReviewReply::<true>::from_bytes(failed).is_err());
    let early =
        poll_fn(|cx| Poll::Ready(core::pin::pin!(first.send::<Granted<FIRST_SLOT>>(&3)).poll(cx)))
            .await;
    assert!(!matches!(early, Poll::Ready(Ok(_))));
    assert_eq!(wire.take_observations().count(), 0);

    first.send::<RetryCalibration<FIRST_SLOT>>(&10).await?;
    assert_eq!(receiver.recv::<RetryCalibration<FIRST_SLOT>>().await?, 10);

    receiver
        .send::<SlotCalibrationFailed<FIRST_FAILED>>(&ReviewReply::from_bytes(failed)?)
        .await?;
    assert_eq!(
        first.recv::<SlotCalibrationFailed<FIRST_FAILED>>().await?,
        failed
    );
    first.send::<RetryCalibration<FIRST_SLOT>>(&10).await?;
    assert_eq!(receiver.recv::<RetryCalibration<FIRST_SLOT>>().await?, 10);
    receiver
        .send::<SlotCalibrated<FIRST_SLOT>>(&ReviewReply::from_bytes(calibrated[0].as_bytes())?)
        .await?;
    let result = first.recv::<SlotCalibrated<FIRST_SLOT>>().await?.to_vec();
    assert_eq!(result, calibrated[0].as_bytes());
    first
        .send::<SlotCalibrated<FIRST_SLOT>>(&ReviewReply::from_bytes(&result)?)
        .await?;
    assert_eq!(dispatch.recv::<SlotCalibrated<FIRST_SLOT>>().await?, result);
    calibrator.send::<Loan<FIRST_SLOT>>(first).await?;
    let returned = dispatch.recv::<Loan<FIRST_SLOT>>().await?;
    dispatch.send::<Loan<FIRST_SLOT>>(returned).await?;
    let mut first = calibrator.recv::<Loan<FIRST_SLOT>>().await?;
    first.send::<Granted<FIRST_SLOT>>(&3).await?;
    assert_eq!(receiver.recv::<Granted<FIRST_SLOT>>().await?, 3);
    first.send::<RetryCalibration<FIRST_SLOT>>(&3).await?;
    assert_eq!(receiver.recv::<RetryCalibration<FIRST_SLOT>>().await?, 3);

    receiver
        .send::<SlotCalibrated<SECOND_SLOT>>(&ReviewReply::from_bytes(calibrated[1].as_bytes())?)
        .await?;
    let result = second.recv::<SlotCalibrated<SECOND_SLOT>>().await?.to_vec();
    assert_eq!(result, calibrated[1].as_bytes());
    second
        .send::<SlotCalibrated<SECOND_SLOT>>(&ReviewReply::from_bytes(&result)?)
        .await?;
    assert_eq!(
        dispatch.recv::<SlotCalibrated<SECOND_SLOT>>().await?,
        result
    );
    calibrator.send::<Loan<SECOND_SLOT>>(second).await?;
    let returned = dispatch.recv::<Loan<SECOND_SLOT>>().await?;
    dispatch.send::<Loan<SECOND_SLOT>>(returned).await?;
    let mut second = calibrator.recv::<Loan<SECOND_SLOT>>().await?;
    second.send::<Granted<SECOND_SLOT>>(&4).await?;
    assert_eq!(receiver.recv::<Granted<SECOND_SLOT>>().await?, 4);
    second.send::<RetryCalibration<SECOND_SLOT>>(&4).await?;
    assert_eq!(receiver.recv::<RetryCalibration<SECOND_SLOT>>().await?, 4);

    receiver
        .send::<SlotCalibrated<FIRST_SLOT>>(&ReviewReply::from_bytes(calibrated[2].as_bytes())?)
        .await?;
    let result = first.recv::<SlotCalibrated<FIRST_SLOT>>().await?.to_vec();
    assert_eq!(result, calibrated[2].as_bytes());
    first
        .send::<SlotCalibrated<FIRST_SLOT>>(&ReviewReply::from_bytes(&result)?)
        .await?;
    assert_eq!(dispatch.recv::<SlotCalibrated<FIRST_SLOT>>().await?, result);
    calibrator.send::<Loan<FIRST_SLOT>>(first).await?;
    let first = dispatch.recv::<Loan<FIRST_SLOT>>().await?;
    receiver
        .send::<SlotCalibrated<SECOND_SLOT>>(&ReviewReply::from_bytes(calibrated[3].as_bytes())?)
        .await?;
    let result = second.recv::<SlotCalibrated<SECOND_SLOT>>().await?.to_vec();
    assert_eq!(result, calibrated[3].as_bytes());
    second
        .send::<SlotCalibrated<SECOND_SLOT>>(&ReviewReply::from_bytes(&result)?)
        .await?;
    assert_eq!(
        dispatch.recv::<SlotCalibrated<SECOND_SLOT>>().await?,
        result
    );
    calibrator.send::<Loan<SECOND_SLOT>>(second).await?;
    let second = dispatch.recv::<Loan<SECOND_SLOT>>().await?;
    drop((first, second, dispatch, calibrator, receiver));

    let snapshots: Vec<_> = tap::projected(&dispatch_program).collect();
    let records = captures.borrow();
    let captures = [
        Capture::new(&records[0], admission.tap().checkpoint()).unwrap(),
        Capture::new(&records[1], calibration.tap().checkpoint()).unwrap(),
        Capture::new(&records[2], instrument.tap().checkpoint()).unwrap(),
    ];
    let producers = observed_producers.borrow();
    assert_eq!(
        check_capture(&snapshots, &captures, &producers, session),
        28
    );
    println!(
        "calibration slots: {} observations across three runtimes",
        producers.len()
    );
    Ok(())
}

fn first_calibration<const FIRST: u8, const SECOND: u8, const THIRD: u8>() -> impl Projectable {
    let first = g::send::<ADMISSION, FIRST, Granted<FIRST>>();
    let second = g::send::<ADMISSION, SECOND, Granted<SECOND>>();
    let third = g::send::<ADMISSION, THIRD, Granted<THIRD>>();
    let clear_first = g::seq(
        g::send::<ADMISSION, FIRST, CollectCalibration<FIRST>>(),
        g::send::<FIRST, ADMISSION, Calibrated<FIRST>>(),
    );
    let clear_second = g::seq(
        g::send::<ADMISSION, SECOND, CollectCalibration<SECOND>>(),
        g::send::<SECOND, ADMISSION, Calibrated<SECOND>>(),
    );
    let clear_third = g::seq(
        g::send::<ADMISSION, THIRD, CollectCalibration<THIRD>>(),
        g::send::<THIRD, ADMISSION, Calibrated<THIRD>>(),
    );
    let second_done = g::seq(second, clear_second);
    let third_done = g::seq(third, clear_third);
    g::seq(
        first,
        g::route(
            g::seq(clear_first, g::par(second_done, third_done)),
            g::route(
                g::seq(
                    second,
                    g::route(
                        g::seq(clear_first, g::par(clear_second, third_done)),
                        g::seq(clear_second, g::par(clear_first, third_done)),
                    ),
                ),
                g::seq(
                    third,
                    g::route(
                        g::seq(clear_first, g::par(clear_third, second_done)),
                        g::seq(clear_third, g::par(clear_first, second_done)),
                    ),
                ),
            ),
        ),
    )
}

#[hibana_runtime::main]
#[test]
async fn initial_calibration_keeps_a_third_instrument_available() -> ShellResult<()> {
    let source = g::route(
        first_calibration::<EXPOSURE, DEPOSITION, ETCH>(),
        g::route(
            first_calibration::<DEPOSITION, ETCH, EXPOSURE>(),
            first_calibration::<ETCH, EXPOSURE, DEPOSITION>(),
        ),
    );
    assert_eq!(g::diagnose(&source), None);
    for second_calibrates_first in [None, Some(false), Some(true)] {
        check_calibration::<EXPOSURE, DEPOSITION, ETCH>(&source, second_calibrates_first).await?;
        check_calibration::<EXPOSURE, ETCH, DEPOSITION>(&source, second_calibrates_first).await?;
        check_calibration::<DEPOSITION, EXPOSURE, ETCH>(&source, second_calibrates_first).await?;
        check_calibration::<DEPOSITION, ETCH, EXPOSURE>(&source, second_calibrates_first).await?;
        check_calibration::<ETCH, EXPOSURE, DEPOSITION>(&source, second_calibrates_first).await?;
        check_calibration::<ETCH, DEPOSITION, EXPOSURE>(&source, second_calibrates_first).await?;
    }
    Ok(())
}

async fn check_calibration<const FIRST: u8, const SECOND: u8, const THIRD: u8>(
    source: &impl Projectable,
    second_calibrates_first: Option<bool>,
) -> ShellResult<()> {
    let session = SessionId::new(15);
    let (mut connection, _, _) = Bus::open(["ADMISSION", "FIRST", "SECOND", "THIRD"], []);
    let (bus, _) = connection.split();
    let wire = &bus.transport;
    let [mut admission_slab, mut fabricator_slab] = std::array::from_fn(|_| vec![0; 256 * 1024]);
    let [mut admission_storage, mut fabricator_storage] =
        std::array::from_fn(|_| SessionKitStorage::uninit());
    let admission = admission_storage
        .init()
        .rendezvous(&mut admission_slab, wire)?;
    let fabricators = fabricator_storage
        .init()
        .rendezvous(&mut fabricator_slab, wire)?;
    let mut intake = admission.enter(session, &project::<ADMISSION>(source))?;
    let mut first = fabricators.enter(session, &project::<FIRST>(source))?;
    let mut second = fabricators.enter(session, &project::<SECOND>(source))?;
    let mut third = fabricators.enter(session, &project::<THIRD>(source))?;

    intake.send::<Granted<FIRST>>(&1).await?;
    assert_eq!(first.recv::<Granted<FIRST>>().await?, 1);
    if second_calibrates_first.is_some() {
        intake.send::<Granted<SECOND>>(&2).await?;
        assert_eq!(second.recv::<Granted<SECOND>>().await?, 2);
        assert!(wire.take_observations().count() > 0);
        let early =
            poll_fn(|cx| Poll::Ready(core::pin::pin!(intake.send::<Granted<THIRD>>(&3)).poll(cx)))
                .await;
        assert!(!matches!(early, Poll::Ready(Ok(_))));
        assert_eq!(wire.take_observations().count(), 0);
    }

    if second_calibrates_first == Some(true) {
        intake.send::<CollectCalibration<SECOND>>(&()).await?;
        second.recv::<CollectCalibration<SECOND>>().await?;
    } else {
        intake.send::<CollectCalibration<FIRST>>(&()).await?;
        first.recv::<CollectCalibration<FIRST>>().await?;
    }

    if second_calibrates_first.is_some() {
        assert!(wire.take_observations().count() > 0);
        let early =
            poll_fn(|cx| Poll::Ready(core::pin::pin!(intake.send::<Granted<THIRD>>(&3)).poll(cx)))
                .await;
        assert!(!matches!(early, Poll::Ready(Ok(_))));
        assert_eq!(wire.take_observations().count(), 0);
    }

    if second_calibrates_first == Some(true) {
        second.send::<Calibrated<SECOND>>(&22).await?;
        assert_eq!(intake.recv::<Calibrated<SECOND>>().await?, 22);
    } else {
        first.send::<Calibrated<FIRST>>(&11).await?;
        assert_eq!(intake.recv::<Calibrated<FIRST>>().await?, 11);
    }

    if second_calibrates_first.is_none() {
        intake.send::<Granted<SECOND>>(&2).await?;
        assert_eq!(second.recv::<Granted<SECOND>>().await?, 2);
    }
    intake.send::<Granted<THIRD>>(&3).await?;
    assert_eq!(third.recv::<Granted<THIRD>>().await?, 3);
    intake.send::<CollectCalibration<THIRD>>(&()).await?;
    third.recv::<CollectCalibration<THIRD>>().await?;
    third.send::<Calibrated<THIRD>>(&33).await?;
    assert_eq!(intake.recv::<Calibrated<THIRD>>().await?, 33);

    if second_calibrates_first == Some(true) {
        intake.send::<CollectCalibration<FIRST>>(&()).await?;
        first.recv::<CollectCalibration<FIRST>>().await?;
        first.send::<Calibrated<FIRST>>(&11).await?;
        assert_eq!(intake.recv::<Calibrated<FIRST>>().await?, 11);
    } else {
        intake.send::<CollectCalibration<SECOND>>(&()).await?;
        second.recv::<CollectCalibration<SECOND>>().await?;
        second.send::<Calibrated<SECOND>>(&22).await?;
        assert_eq!(intake.recv::<Calibrated<SECOND>>().await?, 22);
    }
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn either_finishing_fixture_can_start_while_the_other_remains_free() -> ShellResult<()> {
    let verify = g::seq(
        g::send::<ALIGNER, DEP_INBOX, VerifyStage>(),
        g::seq(
            g::send::<STAGE, METROLOGY, Dimension<THICKNESS_VERIFICATION>>(),
            g::seq(
                g::send::<STAGE, STEPPER, Datum>(),
                g::send::<DEP_INBOX, ALIGNER, Loan<STAGE>>(),
            ),
        ),
    );
    let reference = g::seq(
        g::send::<ALIGNER, WAFER, ReferenceStage>(),
        g::seq(
            g::send::<STAGE, STEPPER, Mount>(),
            g::seq(
                g::send::<STAGE, METROLOGY, Measure>(),
                g::send::<WAFER, ALIGNER, Loan<STAGE>>(),
            ),
        ),
    );
    let finishing = g::par(
        g::par(
            g::send::<DEP_INBOX, ALIGNER, VerifyRequested>(),
            g::send::<WAFER, ALIGNER, MountRequested>(),
        ),
        g::route(g::seq(verify, reference), g::seq(reference, verify)),
    );
    let aligner_program = project::<ALIGNER>(&finishing);
    let depositor_program = project::<DEP_INBOX>(&finishing);
    let integration_program = project::<WAFER>(&finishing);
    let stage_program = project::<STAGE>(&finishing);
    let metrology_program = project::<METROLOGY>(&finishing);
    let stepper_program = project::<STEPPER>(&finishing);
    let snapshot: Vec<_> = tap::projected(&aligner_program).collect();
    let thickness = br#"{"measurement":"thickness_verification"}"#.as_slice();
    let mount = br#"{"process":"overlay_alignment"}"#.as_slice();
    let overlay = br#"{"measurement":"overlay_alignment"}"#.as_slice();
    for depositor_first in [true, false] {
        let session = SessionId::new(15);
        let (mut connection, _, _) =
            Bus::open(["DEPOSITOR", "INTEGRATION_ENGINEER"], [(session, STAGE)]);
        let (bus, _) = connection.split();
        let wire = &bus.transport;
        let [mut equipment_slab, mut operator_slab] = std::array::from_fn(|_| vec![0; 256 * 1024]);
        let captures = RefCell::new([Vec::new(), Vec::new()]);
        let observed_producers = RefCell::new(Vec::new());
        let [equipment_observer, operator_observer] = [0, 1].map(|actor| {
            let captures = &captures;
            let observed_producers = &observed_producers;
            move |event| {
                captures.borrow_mut()[actor].push(event);
                observed_producers.borrow_mut().push(actor);
            }
        });
        let [mut equipment_storage, mut operator_storage] =
            std::array::from_fn(|_| SessionKitStorage::uninit());
        let equipment = equipment_storage
            .init()
            .rendezvous(&mut equipment_slab, wire)?;
        let operators = operator_storage
            .init()
            .rendezvous(&mut operator_slab, wire)?;
        equipment.observe(&equipment_observer);
        operators.observe(&operator_observer);
        let mut aligner = equipment.enter(session, &aligner_program)?;
        let mut depositor = operators.enter(session, &depositor_program)?;
        let mut integration = operators.enter(session, &integration_program)?;
        let stage = equipment.enter(session, &stage_program)?;
        let mut metrology = equipment.enter(session, &metrology_program)?;
        let mut stepper = equipment.enter(session, &stepper_program)?;
        let [mut verify_requests, mut mount_requests, mut fixtures] = aligner.par()?;

        if depositor_first {
            depositor
                .send::<VerifyRequested>(&thickness.try_into()?)
                .await?;
            assert_eq!(
                verify_requests.recv::<VerifyRequested>().await?.as_bytes(),
                thickness
            );
            fixtures.send::<VerifyStage>(stage).await?;
            let mut held = depositor.recv::<VerifyStage>().await?;
            held.send::<Dimension<THICKNESS_VERIFICATION>>(&thickness.try_into()?)
                .await?;
            assert_eq!(
                metrology
                    .recv::<Dimension<THICKNESS_VERIFICATION>>()
                    .await?
                    .as_bytes(),
                thickness
            );
            integration
                .send::<MountRequested>(&mount.try_into()?)
                .await?;
            assert_eq!(
                mount_requests.recv::<MountRequested>().await?.as_bytes(),
                mount
            );
            let frames = wire.take_observations().count();
            assert!(frames > 0);
            let waiting = poll_fn(|cx| {
                Poll::Ready(core::pin::pin!(integration.recv::<ReferenceStage>()).poll(cx))
            })
            .await;
            assert!(matches!(waiting, Poll::Pending));
            assert_eq!(wire.take_observations().count(), 0);
            held.send::<Datum>(&()).await?;
            stepper.recv::<Datum>().await?;
            depositor.send::<Loan<STAGE>>(held).await?;
            let stage = fixtures.recv::<Loan<STAGE>>().await?;
            fixtures.send::<ReferenceStage>(stage).await?;
            let mut held = integration.recv::<ReferenceStage>().await?;
            held.send::<Mount>(&mount.try_into()?).await?;
            assert_eq!(stepper.recv::<Mount>().await?.as_bytes(), mount);
            held.send::<Measure>(&overlay.try_into()?).await?;
            assert_eq!(metrology.recv::<Measure>().await?.as_bytes(), overlay);
            integration.send::<Loan<STAGE>>(held).await?;
        } else {
            integration
                .send::<MountRequested>(&mount.try_into()?)
                .await?;
            assert_eq!(
                mount_requests.recv::<MountRequested>().await?.as_bytes(),
                mount
            );
            fixtures.send::<ReferenceStage>(stage).await?;
            let mut held = integration.recv::<ReferenceStage>().await?;
            held.send::<Mount>(&mount.try_into()?).await?;
            assert_eq!(stepper.recv::<Mount>().await?.as_bytes(), mount);
            depositor
                .send::<VerifyRequested>(&thickness.try_into()?)
                .await?;
            assert_eq!(
                verify_requests.recv::<VerifyRequested>().await?.as_bytes(),
                thickness
            );
            let frames = wire.take_observations().count();
            assert!(frames > 0);
            let waiting = poll_fn(|cx| {
                Poll::Ready(core::pin::pin!(depositor.recv::<VerifyStage>()).poll(cx))
            })
            .await;
            assert!(matches!(waiting, Poll::Pending));
            assert_eq!(wire.take_observations().count(), 0);
            held.send::<Measure>(&overlay.try_into()?).await?;
            assert_eq!(metrology.recv::<Measure>().await?.as_bytes(), overlay);
            integration.send::<Loan<STAGE>>(held).await?;
            let stage = fixtures.recv::<Loan<STAGE>>().await?;
            fixtures.send::<VerifyStage>(stage).await?;
            let mut held = depositor.recv::<VerifyStage>().await?;
            held.send::<Dimension<THICKNESS_VERIFICATION>>(&thickness.try_into()?)
                .await?;
            assert_eq!(
                metrology
                    .recv::<Dimension<THICKNESS_VERIFICATION>>()
                    .await?
                    .as_bytes(),
                thickness
            );
            held.send::<Datum>(&()).await?;
            stepper.recv::<Datum>().await?;
            depositor.send::<Loan<STAGE>>(held).await?;
        }
        let stage = fixtures.recv::<Loan<STAGE>>().await?;
        drop((stage, verify_requests, mount_requests, fixtures));
        drop((aligner, depositor, integration, metrology, stepper));

        let [equipment_events, operator_events] = &*captures.borrow();
        let captures = [
            Capture::new(equipment_events, equipment.tap().checkpoint()).unwrap(),
            Capture::new(operator_events, operators.tap().checkpoint()).unwrap(),
        ];
        let producers = observed_producers.borrow();
        check_capture(&snapshot, &captures, &producers, session);
        let first = if depositor_first {
            "DEPOSITOR"
        } else {
            "INTEGRATION_ENGINEER"
        };
        println!(
            "{first} first: {} observations across two runtimes",
            producers.len()
        );
    }
    Ok::<(), choreofix::shell::ShellError>(())
}
