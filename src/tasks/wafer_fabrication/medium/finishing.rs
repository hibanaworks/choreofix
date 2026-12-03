use super::{DEP_INBOX, Dimension, InstrumentRequest, Loan, METROLOGY, STAGE, STEPPER};
use crate::{ALIGNER, Measure, Mount, THICKNESS_VERIFICATION, WAFER};
use choreofix::shell::{ShellResult, imp::bus::Bus};
use core::{
    cell::RefCell,
    future::{Future, poll_fn},
    task::Poll,
};
use hibana::{
    Endpoint, g,
    runtime::{SessionKitStorage, ids::SessionId, program::project, tap},
};
use hibana_epf::{Acceptance, AuditStorage, Capture, ExecutionStorage, Protocol, RecordId, Unfold};

type VerifyRequested = g::Msg<113, InstrumentRequest<THICKNESS_VERIFICATION>>;
type MountRequested = g::Msg<114, InstrumentRequest<STEPPER>>;
type VerifyStage<'r> = g::Msg<115, Endpoint<'r, STAGE>>;
type ReferenceStage<'r> = g::Msg<116, Endpoint<'r, STAGE>>;
type Datum = g::Msg<117, ()>;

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
        let count = equipment_events.len() + operator_events.len();
        let capacity = count * 2 + 1;
        let mut source_workspace = vec![0; Protocol::workspace_len(&snapshot).unwrap()];
        let protocol = Protocol::new(&snapshot, &mut source_workspace).unwrap();
        let mut workspace = vec![0; protocol.audit_workspace_len(&captures, capacity).unwrap()];
        let mut unfolding = vec![Unfold::Source; capacity];
        let id = RecordId {
            producer: 0,
            ordinal: 0,
        };
        let mut order = vec![id; count];
        let mut occurrences = vec![None; count];
        let mut acceptances = vec![
            Acceptance {
                first_poll: id,
                before: 0
            };
            count
        ];
        let producers = observed_producers.borrow();
        let audit = protocol
            .audit(
                &captures,
                AuditStorage {
                    unfolding: &mut unfolding,
                    execution: ExecutionStorage {
                        session: session.raw(),
                        observed_producers: &producers,
                        order: &mut order,
                        occurrences: &mut occurrences,
                        acceptances: &mut acceptances,
                    },
                },
                &mut workspace,
            )
            .unwrap();
        assert_eq!(audit.execution().order.len(), count);
        let first = if depositor_first {
            "DEPOSITOR"
        } else {
            "INTEGRATION_ENGINEER"
        };
        println!("{first} first: {count} observations across two runtimes");
    }
    Ok::<(), choreofix::shell::ShellError>(())
}
