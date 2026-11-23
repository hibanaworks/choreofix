//! Native 10H compile admission on the four module files and both build slots.
use choreofix::shell::{ShellResult, imp::bus::Bus};
use hibana::{
    Endpoint, g,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
    },
};
use std::{cell::Cell, fs, io::Write, path::PathBuf};

const HOST: u8 = 0;
const BUILD: u8 = 1;
const MOUNT: u8 = 2;
const A: u8 = 3;
const B: u8 = 4;
const C: u8 = 5;
const D: u8 = 6;
const CORE: u8 = 7;
const CONFIG: u8 = 8;
const MODELS: u8 = 9;
const API: u8 = 10;
const SLOT_0: u8 = 11;
const SLOT_1: u8 = 12;
type Loan<'r, const R: u8> = g::Msg<R, Endpoint<'r, R>>;
type Order<'a, const F: u8> = g::Msg<F, &'a [u8]>;
type Built<const F: u8> = g::Msg<F, u64>;

fn input<const F: u8, const R: u8>() -> impl Projectable + Copy {
    g::seq(
        g::send::<HOST, BUILD, Loan<R>>(),
        g::send::<R, HOST, Order<F>>(),
    )
}

fn start<const F: u8, const X: u8, const Y: u8>(
    slot: impl Projectable + Copy,
) -> impl Projectable + Copy {
    g::seq(
        g::send::<F, BUILD, Order<F>>(),
        g::par(slot, g::par(input::<F, X>(), input::<F, Y>())),
    )
}

fn finish<const F: u8, const X: u8, const Y: u8>(
    slot_return: impl Projectable + Copy,
) -> impl Projectable + Copy {
    g::seq(
        g::send::<HOST, BUILD, Built<F>>(),
        g::par(
            slot_return,
            g::par(
                g::send::<BUILD, HOST, Loan<X>>(),
                g::send::<BUILD, HOST, Loan<Y>>(),
            ),
        ),
    )
}

// A and B both need CORE and C and D both need API. Assigning one
// anonymous build slot to each group preserves both possible concurrent pairs.
fn source() -> impl Projectable {
    let a = start::<A, CORE, CONFIG>(input::<A, SLOT_0>());
    let b = start::<B, CORE, MODELS>(input::<B, SLOT_0>());
    let c = start::<C, API, MODELS>(input::<C, SLOT_1>());
    let d = start::<D, API, CONFIG>(input::<D, SLOT_1>());
    let ra = finish::<A, CORE, CONFIG>(g::send::<BUILD, HOST, Loan<SLOT_0>>());
    let rb = finish::<B, CORE, MODELS>(g::send::<BUILD, HOST, Loan<SLOT_0>>());
    let rc = finish::<C, API, MODELS>(g::send::<BUILD, HOST, Loan<SLOT_1>>());
    let rd = finish::<D, API, CONFIG>(g::send::<BUILD, HOST, Loan<SLOT_1>>());
    // First admission selects the actual module. It can complete alone, or
    // its disjoint peer can submit before completion. Slots and artifacts
    // must come back before this batch is available to competing modules.
    let batch = g::route(
        g::route(
            g::seq(a, g::route(ra, g::seq(c, g::par(ra, rc)))),
            g::seq(c, g::route(rc, g::seq(a, g::par(ra, rc)))),
        ),
        g::route(
            g::seq(b, g::route(rb, g::seq(d, g::par(rb, rd)))),
            g::seq(d, g::route(rd, g::seq(b, g::par(rb, rd)))),
        ),
    );
    let mounts = g::par(
        g::par(
            g::send::<MOUNT, HOST, Loan<A>>(),
            g::send::<MOUNT, HOST, Loan<B>>(),
        ),
        g::par(
            g::send::<MOUNT, HOST, Loan<C>>(),
            g::send::<MOUNT, HOST, Loan<D>>(),
        ),
    );
    g::seq(mounts, batch.roll())
}

#[hibana_runtime::main]
#[test]
async fn any_module_can_start_and_only_its_disjoint_peer_can_start_before_release()
-> ShellResult<()> {
    let src = source();
    assert_eq!(g::diagnose(&src), None);
    let id = SessionId::new(103);
    let mount_program = project::<MOUNT>(&src);
    let host_program = project::<HOST>(&src);
    let worker_program = project::<BUILD>(&src);
    let file_a = project::<A>(&src);
    let file_b = project::<B>(&src);
    let file_c = project::<C>(&src);
    let file_d = project::<D>(&src);
    let slot0 = project::<SLOT_0>(&src);
    let slot1 = project::<SLOT_1>(&src);
    let core = project::<CORE>(&src);
    let config = project::<CONFIG>(&src);
    let models = project::<MODELS>(&src);
    let api = project::<API>(&src);
    let capture_dir = std::env::var_os("CHOREOFIX_BUILD_SLOT_CAPTURE").map(PathBuf::from);
    if let Some(path) = &capture_dir {
        fs::create_dir(path)?;
        let mut file = fs::File::create_new(path.join("protocol.bin"))?;
        for row in hibana::runtime::tap::projected(&host_program) {
            file.write_all(&<[u8; 16]>::from(row))?;
        }
    }
    for order in [
        &[A][..],
        &[B],
        &[C],
        &[D],
        &[A, C],
        &[C, A],
        &[B, D],
        &[D, B],
    ] {
        let first = order[0];
        let second = order.get(1).copied();
        let (bus, _io, []) = Bus::open(
            [],
            [A, B, C, D, CORE, CONFIG, MODELS, API, SLOT_0, SLOT_1].map(|r| (id, r)),
        );
        let mut host_mem = vec![0; 64 * 1024];
        let mut worker_mem = vec![0; 64 * 1024];
        let records = [Cell::new(Vec::new()), Cell::new(Vec::new())];
        let capture = |producer: usize, event: hibana::runtime::tap::TapEvent| {
            let mut events = records[producer].take();
            events.push(<[u8; 16]>::from(event));
            records[producer].set(events);
        };
        let observe_host = |event| capture(0, event);
        let observe_worker = |event| capture(1, event);
        let mut server = SessionKitStorage::uninit();
        let mut builder = SessionKitStorage::uninit();
        let server = server.init().rendezvous(&mut host_mem, &bus.transport)?;
        let builder = builder.init().rendezvous(&mut worker_mem, &bus.transport)?;
        if capture_dir.is_some() {
            server.observe(&observe_host);
            builder.observe(&observe_worker);
        }
        let mut mount = server.enter(id, &mount_program)?;
        let mut host = server.enter(id, &host_program)?;
        let mut worker = builder.enter(id, &worker_program)?;
        mount.send::<Loan<A>>(server.enter(id, &file_a)?).await?;
        mount.send::<Loan<B>>(server.enter(id, &file_b)?).await?;
        mount.send::<Loan<C>>(server.enter(id, &file_c)?).await?;
        mount.send::<Loan<D>>(server.enter(id, &file_d)?).await?;
        let a = host.recv::<Loan<A>>().await?;
        let b = host.recv::<Loan<B>>().await?;
        let c = host.recv::<Loan<C>>().await?;
        let d = host.recv::<Loan<D>>().await?;
        let (slot_0, slot_1, core, config, models, api) = (
            server.enter(id, &slot0)?,
            server.enter(id, &slot1)?,
            server.enter(id, &core)?,
            server.enter(id, &config)?,
            server.enter(id, &models)?,
            server.enter(id, &api)?,
        );
        let run = async {
            match first {
                A => {
                    compete(
                        (&mut host, &mut worker, &bus, second),
                        (a, slot_0, core, config, b),
                        (c, slot_1, api, models, d),
                    )
                    .await
                }
                C => {
                    compete(
                        (&mut host, &mut worker, &bus, second),
                        (c, slot_1, api, models, d),
                        (a, slot_0, core, config, b),
                    )
                    .await
                }
                B => {
                    compete(
                        (&mut host, &mut worker, &bus, second),
                        (b, slot_0, core, models, a),
                        (d, slot_1, api, config, c),
                    )
                    .await
                }
                D => {
                    compete(
                        (&mut host, &mut worker, &bus, second),
                        (d, slot_1, api, config, c),
                        (b, slot_0, core, models, a),
                    )
                    .await
                }
                _ => unreachable!(),
            }
        };
        hibana_runtime::race(run, async {
            hibana_runtime::host::sleep(std::time::Duration::from_secs(3)).await?;
            Err(choreofix::shell::ShellError::message(format!(
                "10H compile schedule {order:?} did not complete"
            )))
        })
        .await?;
        if let Some(path) = &capture_dir {
            let dir = path.join(
                order
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join("-"),
            );
            fs::create_dir(&dir)?;
            for ((name, checkpoint), records) in [
                ("host", server.tap().checkpoint()),
                ("worker", builder.tap().checkpoint()),
            ]
            .into_iter()
            .zip(&records)
            {
                let checkpoint = checkpoint.expect("producer ordinal");
                let records = records.take();
                assert_eq!(records.len(), checkpoint as usize);
                fs::write(dir.join(format!("{name}.bin")), records.as_flattened())?;
                fs::write(
                    dir.join(format!("{name}.checkpoint")),
                    checkpoint.to_string(),
                )?;
            }
        }
    }
    Ok(())
}

// Drive the entire native observation with ownership moves on the real
// Endpoints. Each tuple supplies a module file, its three resources, and a
// conflicting module file used as a probe.
async fn compete<
    'h,
    const F: u8,
    const S: u8,
    const X: u8,
    const Y: u8,
    const OTHER_X: u8,
    const P: u8,
    const T: u8,
    const U: u8,
    const V: u8,
    const OTHER_Y: u8,
>(
    (host, worker, bus, requested_peer): (
        &mut Endpoint<'h, HOST>,
        &mut Endpoint<'_, BUILD>,
        &Bus,
        Option<u8>,
    ),
    (mut first, slot, x, y, mut blocked_x): (
        Endpoint<'h, F>,
        Endpoint<'h, S>,
        Endpoint<'h, X>,
        Endpoint<'h, Y>,
        Endpoint<'h, OTHER_X>,
    ),
    (mut peer, second_slot, u, v, mut blocked_y): (
        Endpoint<'h, P>,
        Endpoint<'h, T>,
        Endpoint<'h, U>,
        Endpoint<'h, V>,
        Endpoint<'h, OTHER_Y>,
    ),
) -> ShellResult<()> {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    let arguments = |module| match module {
        A => br#"{"module_name":"module_a"}"#.as_slice(),
        B => br#"{"module_name":"module_b"}"#.as_slice(),
        C => br#"{"module_name":"module_c"}"#.as_slice(),
        D => br#"{"module_name":"module_d"}"#.as_slice(),
        _ => unreachable!(),
    };
    let first_request = arguments(F);
    let second_request = arguments(P);
    first.send::<Order<F>>(&first_request).await?;
    assert_eq!(worker.recv::<Order<F>>().await?, first_request);
    host.send::<Loan<S>>(slot).await?;
    let mut slot = worker.recv::<Loan<S>>().await?;
    slot.send::<Order<F>>(&first_request).await?;
    assert_eq!(host.recv::<Order<F>>().await?, first_request);
    host.send::<Loan<X>>(x).await?;
    let mut x = worker.recv::<Loan<X>>().await?;
    x.send::<Order<F>>(&first_request).await?;
    assert_eq!(host.recv::<Order<F>>().await?, first_request);
    host.send::<Loan<Y>>(y).await?;
    let mut y = worker.recv::<Loan<Y>>().await?;
    y.send::<Order<F>>(&first_request).await?;
    assert_eq!(host.recv::<Order<F>>().await?, first_request);

    bus.transport.take_observations().for_each(drop);
    {
        let cx = &mut Context::from_waker(Waker::noop());
        let blocked = arguments(OTHER_X);
        let probe = std::pin::pin!(blocked_x.send::<Order<OTHER_X>>(&blocked));
        match probe.poll(cx) {
            Poll::Pending => (),
            Poll::Ready(result) => assert!(result.unwrap_err().is_unavailable()),
        }
        let blocked = arguments(OTHER_Y);
        let probe = std::pin::pin!(blocked_y.send::<Order<OTHER_Y>>(&blocked));
        match probe.poll(cx) {
            Poll::Pending => (),
            Poll::Ready(result) => assert!(result.unwrap_err().is_unavailable()),
        }
    }
    assert!(
        !bus.transport
            .take_observations()
            .any(|r| r["action"] == "send")
    );

    // Keep the peer's unused or returned assets at the host. Dropping a
    // returned Endpoint retires that resource before the next admission.
    let _available_at_host = if let Some(peer_file) = requested_peer {
        assert_eq!(peer_file, P);
        peer.send::<Order<P>>(&second_request).await?;
        assert_eq!(worker.recv::<Order<P>>().await?, second_request);
        host.send::<Loan<T>>(second_slot).await?;
        let mut second_slot = worker.recv::<Loan<T>>().await?;
        second_slot.send::<Order<P>>(&second_request).await?;
        assert_eq!(host.recv::<Order<P>>().await?, second_request);
        host.send::<Loan<U>>(u).await?;
        let mut u = worker.recv::<Loan<U>>().await?;
        u.send::<Order<P>>(&second_request).await?;
        assert_eq!(host.recv::<Order<P>>().await?, second_request);
        host.send::<Loan<V>>(v).await?;
        let mut v = worker.recv::<Loan<V>>().await?;
        v.send::<Order<P>>(&second_request).await?;
        assert_eq!(host.recv::<Order<P>>().await?, second_request);

        host.send::<Built<P>>(&2).await?;
        assert_eq!(worker.recv::<Built<P>>().await?, 2);
        worker.send::<Loan<T>>(second_slot).await?;
        let returned_slot = host.recv::<Loan<T>>().await?;
        worker.send::<Loan<U>>(u).await?;
        let returned_u = host.recv::<Loan<U>>().await?;
        worker.send::<Loan<V>>(v).await?;
        let returned_v = host.recv::<Loan<V>>().await?;
        (returned_slot, returned_u, returned_v)
    } else {
        (second_slot, u, v)
    };
    host.send::<Built<F>>(&1).await?;
    assert_eq!(worker.recv::<Built<F>>().await?, 1);
    worker.send::<Loan<S>>(slot).await?;
    let _s = host.recv::<Loan<S>>().await?;
    worker.send::<Loan<X>>(x).await?;
    let _x = host.recv::<Loan<X>>().await?;
    worker.send::<Loan<Y>>(y).await?;
    let _y = host.recv::<Loan<Y>>().await?;
    let request = arguments(OTHER_X);
    blocked_x.send::<Order<OTHER_X>>(&request).await?;
    assert_eq!(worker.recv::<Order<OTHER_X>>().await?, request);
    Ok(())
}
