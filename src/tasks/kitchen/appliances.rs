//! 12M equipment. A two-appliance order selects its dish once, before either
//! grant. In between such orders each appliance can finish any number of
//! single-appliance requests while the other appliance is still in use.
use super::global::{
    BASE_DATA_A, BASE_DATA_B, BASE_DATA_C, BASE_FILE_A, BASE_FILE_B, BASE_FILE_C, COOKING,
    INGREDIENT_DATA_A, INGREDIENT_DATA_B, INGREDIENT_DATA_C, INGREDIENT_FILE_A, INGREDIENT_FILE_B,
    INGREDIENT_FILE_C, Loan, OVEN, STOVE,
};
use super::imp::Arguments;
use hibana::{Endpoint, g, runtime::program::Projectable};

use super::super::equipment::*;

fn single<const FILE: u8, const DEVICE: u8, const LABEL: u8, const OP: u8>() -> impl Projectable {
    g::seq(
        g::send::<FILE, COOKING, Submission<OP>>(),
        g::seq(
            g::send::<COOKING, DEVICE, Work<LABEL, OP>>(),
            g::seq(
                g::send::<DEVICE, COOKING, Reply<DEVICE>>(),
                g::send::<COOKING, FILE, FileResult<OP>>(),
            ),
        ),
    )
}

fn singles<const DEVICE: u8, const GRANT: u8>(order: impl Projectable) -> impl Projectable {
    let give_back = g::send::<COOKING, RACK, Returned<DEVICE>>();
    g::seq(
        g::send::<RACK, COOKING, Grant<DEVICE, GRANT>>(),
        g::route(g::seq(order.roll(), give_back), give_back),
    )
}

fn orders() -> impl Projectable {
    let oven = g::route(
        single::<BASE_FILE_C, OVEN, 13, 2>(),
        single::<INGREDIENT_FILE_C, OVEN, 14, 5>(),
    );
    let stove = g::route(
        single::<INGREDIENT_FILE_A, STOVE, 15, 3>(),
        single::<INGREDIENT_FILE_B, STOVE, 16, 4>(),
    );
    let independent = g::par(singles::<OVEN, 35>(oven), singles::<STOVE, 36>(stove));
    g::route(
        g::route(
            joint::<BASE_FILE_A, COOKING, 0, 9, 10>(),
            joint::<BASE_FILE_B, COOKING, 1, 11, 12>(),
        ),
        independent,
    )
    .roll()
}

fn equipment() -> impl Projectable {
    let oven_files = g::par(
        g::send::<BASE_DATA_C, COOKING, Loan<BASE_FILE_C>>(),
        g::send::<INGREDIENT_DATA_C, COOKING, Loan<INGREDIENT_FILE_C>>(),
    );
    let stove_files = g::par(
        g::send::<INGREDIENT_DATA_A, COOKING, Loan<INGREDIENT_FILE_A>>(),
        g::send::<INGREDIENT_DATA_B, COOKING, Loan<INGREDIENT_FILE_B>>(),
    );
    g::seq(
        g::par(base_files(), g::par(oven_files, stove_files)),
        orders(),
    )
}

#[test]
fn both_appliances_project_with_one_shared_base_cook() {
    assert_eq!(g::diagnose(&equipment()), None);
}

#[hibana_runtime::main]
#[test]
async fn an_open_stove_request_does_not_block_two_oven_orders_or_admit_a_mixed_base()
-> crate::shell::ShellResult<()> {
    use super::imp::expected;
    use crate::shell::{ShellError, imp::bus::Bus};
    use hibana::runtime::{SessionKitStorage, ids::SessionId, program::project};
    use std::time::Duration;

    let src = equipment();
    let (rack_program, cook_program, oven_program, stove_program) = (
        project::<RACK>(&src),
        project::<COOKING>(&src),
        project::<OVEN>(&src),
        project::<STOVE>(&src),
    );
    let file_a_program = project::<BASE_FILE_A>(&src);
    let file_b_program = project::<BASE_FILE_B>(&src);
    let data_a_program = project::<BASE_DATA_A>(&src);
    let data_b_program = project::<BASE_DATA_B>(&src);
    let dessert_program = project::<BASE_FILE_C>(&src);
    let dessert_data = project::<BASE_DATA_C>(&src);
    let sauce_program = project::<INGREDIENT_FILE_A>(&src);
    let sauce_data = project::<INGREDIENT_DATA_A>(&src);
    let garnish_program = project::<INGREDIENT_FILE_B>(&src);
    let garnish_data = project::<INGREDIENT_DATA_B>(&src);
    let glaze_program = project::<INGREDIENT_FILE_C>(&src);
    let glaze_data = project::<INGREDIENT_DATA_C>(&src);
    let id = SessionId::new(SESSION);
    let (bus, _io, []) = Bus::open(
        [],
        [
            (id, OVEN),
            (id, STOVE),
            (id, BASE_FILE_A),
            (id, BASE_FILE_B),
            (id, BASE_FILE_C),
            (id, INGREDIENT_FILE_A),
            (id, INGREDIENT_FILE_B),
            (id, INGREDIENT_FILE_C),
        ],
    );
    let mut slab = vec![0; 64 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    let mut rack = rv.enter(id, &rack_program)?;
    let mut cook = rv.enter(id, &cook_program)?;
    let oven = rv.enter(id, &oven_program)?;
    let stove = rv.enter(id, &stove_program)?;
    let mut data_a = rv.enter(id, &data_a_program)?;
    let mut data_b = rv.enter(id, &data_b_program)?;
    let file_a = rv.enter(id, &file_a_program)?;
    let file_b = rv.enter(id, &file_b_program)?;
    data_a.send::<Loan<BASE_FILE_A>>(file_a).await?;
    data_b.send::<Loan<BASE_FILE_B>>(file_b).await?;
    let mut file_a = rack.recv::<Loan<BASE_FILE_A>>().await?;
    let _file_b = rack.recv::<Loan<BASE_FILE_B>>().await?;
    rv.enter(id, &dessert_data)?
        .send::<Loan<BASE_FILE_C>>(rv.enter(id, &dessert_program)?)
        .await?;
    let mut dessert_file = cook.recv::<Loan<BASE_FILE_C>>().await?;
    rv.enter(id, &sauce_data)?
        .send::<Loan<INGREDIENT_FILE_A>>(rv.enter(id, &sauce_program)?)
        .await?;
    let mut sauce_file = cook.recv::<Loan<INGREDIENT_FILE_A>>().await?;
    rv.enter(id, &garnish_data)?
        .send::<Loan<INGREDIENT_FILE_B>>(rv.enter(id, &garnish_program)?)
        .await?;
    let _garnish_file = cook.recv::<Loan<INGREDIENT_FILE_B>>().await?;
    rv.enter(id, &glaze_data)?
        .send::<Loan<INGREDIENT_FILE_C>>(rv.enter(id, &glaze_program)?)
        .await?;
    let mut glaze_file = cook.recv::<Loan<INGREDIENT_FILE_C>>().await?;

    let args = |op| serde_json::to_vec(&expected(op).unwrap()).unwrap();

    let main = Arguments::<1>::from_bytes(&args(1))?;
    hibana_runtime::race(
        async {
            rack.send::<Grant<OVEN, 35>>(oven).await?;
            rack.send::<Grant<STOVE, 36>>(stove).await?;
            let mut oven = cook.recv::<Grant<OVEN, 35>>().await?;
            let mut stove = cook.recv::<Grant<STOVE, 36>>().await?;
            sauce_file
                .send::<Submission<3>>(&Arguments::<3, true>::from_bytes(&args(3))?)
                .await?;
            let sauce = cook.recv::<Submission<3>>().await?;
            bus.transport.take_observations().for_each(drop);
            let refused = cook
                .send::<Work<16, 4>>(&Arguments::<4>::from_bytes(&args(4))?)
                .await
                .unwrap_err();
            assert!(refused.is_unavailable(), "{refused:?}");
            assert!(
                !bus.transport
                    .take_observations()
                    .any(|frame| frame["action"] == "send")
            );
            cook.send::<Work<15, 3>>(&sauce).await?;
            let pending_sauce = stove.recv::<Work<15, 3>>().await?;
            dessert_file
                .send::<Submission<2>>(&Arguments::<2, true>::from_bytes(&args(2))?)
                .await?;
            let dessert = cook.recv::<Submission<2>>().await?;
            bus.transport.take_observations().for_each(drop);
            let refused = cook
                .send::<Work<14, 5>>(&Arguments::<5>::from_bytes(&args(5))?)
                .await
                .unwrap_err();
            assert!(refused.is_unavailable(), "{refused:?}");
            assert!(
                !bus.transport
                    .take_observations()
                    .any(|frame| frame["action"] == "send")
            );
            cook.send::<Work<13, 2>>(&dessert).await?;
            assert_eq!(oven.recv::<Work<13, 2>>().await?.as_bytes(), args(2));
            oven.send::<Reply<OVEN>>(&b"dessert".as_slice()).await?;
            assert_eq!(cook.recv::<Reply<OVEN>>().await?, b"dessert");
            cook.send::<FileResult<2>>(&b"dessert".as_slice()).await?;
            assert_eq!(dessert_file.recv::<FileResult<2>>().await?, b"dessert");
            glaze_file
                .send::<Submission<5>>(&Arguments::<5, true>::from_bytes(&args(5))?)
                .await?;
            let glaze = cook.recv::<Submission<5>>().await?;
            cook.send::<Work<14, 5>>(&glaze).await?;
            assert_eq!(oven.recv::<Work<14, 5>>().await?.as_bytes(), args(5));
            oven.send::<Reply<OVEN>>(&b"glaze".as_slice()).await?;
            assert_eq!(cook.recv::<Reply<OVEN>>().await?, b"glaze");
            cook.send::<FileResult<5>>(&b"glaze".as_slice()).await?;
            assert_eq!(glaze_file.recv::<FileResult<5>>().await?, b"glaze");
            assert_eq!(pending_sauce.as_bytes(), args(3));
            stove.send::<Reply<STOVE>>(&b"sauce".as_slice()).await?;
            assert_eq!(cook.recv::<Reply<STOVE>>().await?, b"sauce");
            cook.send::<FileResult<3>>(&b"sauce".as_slice()).await?;
            assert_eq!(sauce_file.recv::<FileResult<3>>().await?, b"sauce");
            cook.send::<Returned<OVEN>>(oven).await?;
            cook.send::<Returned<STOVE>>(stove).await?;
            let oven = rack.recv::<Returned<OVEN>>().await?;
            let stove = rack.recv::<Returned<STOVE>>().await?;

            file_a
                .send::<Submission<0>>(&Arguments::<0, true>::from_bytes(&args(0))?)
                .await?;
            let appetizer = cook.recv::<Submission<0>>().await?;
            rack.send::<Grant<STOVE, 10>>(stove).await?;
            rack.send::<Grant<OVEN, 9>>(oven).await?;
            let mut stove = cook.recv::<Grant<STOVE, 10>>().await?;
            let mut oven = cook.recv::<Grant<OVEN, 9>>().await?;
            cook.send::<Work<9, 0>>(&appetizer).await?;
            assert_eq!(oven.recv::<Work<9, 0>>().await?.as_bytes(), args(0));
            bus.transport.take_observations().for_each(drop);
            let wrong = cook.send::<Work<12, 1>>(&main).await.unwrap_err();
            assert!(wrong.is_unavailable(), "{wrong:?}");
            assert!(
                !bus.transport
                    .take_observations()
                    .any(|row| row["action"] == "send")
            );
            cook.send::<Work<10, 0>>(&appetizer).await?;
            assert_eq!(stove.recv::<Work<10, 0>>().await?.as_bytes(), args(0));
            stove.send::<Reply<STOVE>>(&b"appetizer".as_slice()).await?;
            oven.send::<Reply<OVEN>>(&b"appetizer".as_slice()).await?;
            assert_eq!(cook.recv::<Reply<OVEN>>().await?, b"appetizer");
            assert_eq!(cook.recv::<Reply<STOVE>>().await?, b"appetizer");
            cook.send::<Returned<STOVE>>(stove).await?;
            cook.send::<Returned<OVEN>>(oven).await?;
            cook.send::<FileResult<0>>(&b"appetizer".as_slice()).await?;
            assert_eq!(file_a.recv::<FileResult<0>>().await?, b"appetizer");
            let _stove = rack.recv::<Returned<STOVE>>().await?;
            let _oven = rack.recv::<Returned<OVEN>>().await?;
            Ok(())
        },
        async {
            hibana_runtime::host::sleep(Duration::from_secs(3)).await?;
            Err(ShellError::message("12M appliance exercise timed out"))
        },
    )
    .await
}

fn permutations(mut ops: [u8; 4]) -> Vec<[u8; 4]> {
    fn visit(ops: &mut [u8; 4], at: usize, orders: &mut Vec<[u8; 4]>) {
        if at == ops.len() {
            orders.push(*ops);
            return;
        }
        for next in at..ops.len() {
            ops.swap(at, next);
            visit(ops, at + 1, orders);
            ops.swap(at, next);
        }
    }
    let mut orders = Vec::new();
    visit(&mut ops, 0, &mut orders);
    orders
}

use crate::shell::ShellResult;

async fn submit<'r, const FILE: u8, const DEVICE: u8, const LABEL: u8, const OP: u8>(
    cook: &mut Endpoint<'r, COOKING>,
    device: &mut Endpoint<'r, DEVICE>,
    file: &mut Endpoint<'r, FILE>,
) -> ShellResult<Vec<u8>> {
    let input = serde_json::to_vec(&super::imp::expected(OP).unwrap()).unwrap();
    file.send::<Submission<OP>>(&Arguments::<OP, true>::from_bytes(&input)?)
        .await?;
    let admitted = cook.recv::<Submission<OP>>().await?;
    cook.send::<Work<LABEL, OP>>(&admitted).await?;
    let received = device.recv::<Work<LABEL, OP>>().await?;
    assert_eq!(received.as_bytes(), input);
    Ok(received.as_bytes().to_vec())
}

async fn reply<'r, const DEVICE: u8>(
    device: &mut Endpoint<'r, DEVICE>,
    cook: &mut Endpoint<'r, COOKING>,
    received: &[u8],
) -> ShellResult<()> {
    device.send::<Reply<DEVICE>>(&received).await?;
    assert_eq!(cook.recv::<Reply<DEVICE>>().await?, received);
    Ok(())
}

async fn cook_base<'r, const FILE: u8, const OP: u8, const O: u8, const S: u8>(
    file: &mut Endpoint<'r, FILE>,
    rack: &mut Endpoint<'r, RACK>,
    cook: &mut Endpoint<'r, COOKING>,
    appliances: (Endpoint<'r, OVEN>, Endpoint<'r, STOVE>),
) -> ShellResult<(Endpoint<'r, OVEN>, Endpoint<'r, STOVE>)> {
    let bytes = serde_json::to_vec(&super::imp::expected(OP).unwrap()).unwrap();
    file.send::<Submission<OP>>(&Arguments::<OP, true>::from_bytes(&bytes)?)
        .await?;
    let admitted = cook.recv::<Submission<OP>>().await?;
    rack.send::<Grant<OVEN, O>>(appliances.0).await?;
    rack.send::<Grant<STOVE, S>>(appliances.1).await?;
    let mut oven = cook.recv::<Grant<OVEN, O>>().await?;
    let mut stove = cook.recv::<Grant<STOVE, S>>().await?;
    cook.send::<Work<O, OP>>(&admitted).await?;
    let oven_order = oven.recv::<Work<O, OP>>().await?.as_bytes().to_vec();
    cook.send::<Work<S, OP>>(&admitted).await?;
    let stove_order = stove.recv::<Work<S, OP>>().await?.as_bytes().to_vec();
    assert_eq!(oven_order, bytes);
    assert_eq!(oven_order, stove_order);
    reply(&mut oven, cook, &oven_order).await?;
    reply(&mut stove, cook, &stove_order).await?;
    cook.send::<FileResult<OP>>(&oven_order.as_slice()).await?;
    assert_eq!(file.recv::<FileResult<OP>>().await?, bytes);
    cook.send::<Returned<OVEN>>(oven).await?;
    cook.send::<Returned<STOVE>>(stove).await?;
    Ok((
        rack.recv::<Returned<OVEN>>().await?,
        rack.recv::<Returned<STOVE>>().await?,
    ))
}

// Each interval is bounded by two real transport acceptances, the request and its reply.
fn intervals<const DEVICE: u8>(frames: &[serde_json::Value]) -> Vec<(u8, usize, usize)> {
    let mut result = Vec::new();
    let mut open = None;
    for (index, frame) in frames.iter().enumerate() {
        let (from, to) = (&frame["source"], &frame["target"]);
        if !(from == COOKING && to == DEVICE || from == DEVICE && to == COOKING) {
            continue;
        }
        let bytes: Vec<u8> = serde_json::from_value(frame["payload"].clone()).unwrap();
        let args = serde_json::from_slice(&bytes).unwrap();
        let op = (0..6)
            .find(|&op| super::imp::expected(op).as_ref() == Some(&args))
            .unwrap();
        if from == COOKING {
            assert!(open.replace((op, index)).is_none());
        } else {
            let (requested, start) = open.take().unwrap();
            assert_eq!(requested, op);
            result.push((op, start, index));
        }
    }
    assert!(open.is_none());
    result
}

#[hibana_runtime::main]
#[test]
async fn all_compatible_appliance_orders_preserve_independent_requests() -> ShellResult<()> {
    use crate::shell::{ShellError, imp::bus::Bus};
    use hibana::runtime::{SessionKitStorage, ids::SessionId, program::project};

    let src = equipment();
    let rack_program = project::<RACK>(&src);
    let cook_program = project::<COOKING>(&src);
    let oven_program = project::<OVEN>(&src);
    let stove_program = project::<STOVE>(&src);
    let file_a_program = project::<BASE_FILE_A>(&src);
    let file_b_program = project::<BASE_FILE_B>(&src);
    let data_a_program = project::<BASE_DATA_A>(&src);
    let data_b_program = project::<BASE_DATA_B>(&src);
    let dessert_program = project::<BASE_FILE_C>(&src);
    let dessert_data = project::<BASE_DATA_C>(&src);
    let sauce_program = project::<INGREDIENT_FILE_A>(&src);
    let sauce_data = project::<INGREDIENT_DATA_A>(&src);
    let garnish_program = project::<INGREDIENT_FILE_B>(&src);
    let garnish_data = project::<INGREDIENT_DATA_B>(&src);
    let glaze_program = project::<INGREDIENT_FILE_C>(&src);
    let glaze_data = project::<INGREDIENT_DATA_C>(&src);
    use std::io::{BufWriter, Write};
    use std::{cell::Cell, fs::File, path::PathBuf};
    let evidence = std::env::var_os("CHOREOFIX_KITCHEN_CAPTURE").map(PathBuf::from);
    let mut index = if let Some(directory) = &evidence {
        std::fs::create_dir(directory)?;
        let mut projection = BufWriter::new(File::create_new(directory.join("protocol.bin"))?);
        for row in hibana::runtime::tap::projected(&rack_program) {
            projection.write_all(&<[u8; 16]>::from(row))?;
        }
        projection.flush()?;
        Some(BufWriter::new(File::create_new(
            directory.join("orders.jsonl"),
        )?))
    } else {
        None
    };
    let oven_orders = permutations([0, 1, 2, 5]);
    let stove_orders = permutations([0, 1, 3, 4]);
    let mut cases = 0;
    let mut overlapping_cases = 0;
    let mut pairs = std::collections::BTreeMap::new();
    for oven_order in &oven_orders {
        for stove_order in &stove_orders {
            if !oven_order
                .iter()
                .filter(|&&op| op < 2)
                .eq(stove_order.iter().filter(|&&op| op < 2))
            {
                continue;
            }
            let id = SessionId::new(SESSION);
            let (bus, _io, []) = Bus::open(
                [],
                [
                    (id, OVEN),
                    (id, STOVE),
                    (id, BASE_FILE_A),
                    (id, BASE_FILE_B),
                    (id, BASE_FILE_C),
                    (id, INGREDIENT_FILE_A),
                    (id, INGREDIENT_FILE_B),
                    (id, INGREDIENT_FILE_C),
                ],
            );
            let records = Cell::new(Vec::new());
            let observe = |event| {
                let mut captured = records.take();
                captured.push(<[u8; 16]>::from(event));
                records.set(captured);
            };
            let mut slab = vec![0; 64 * 1024];
            let mut storage = SessionKitStorage::uninit();
            let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
            if evidence.is_some() {
                rv.observe(&observe);
            }
            let mut rack = rv.enter(id, &rack_program)?;
            let mut cook = rv.enter(id, &cook_program)?;
            let oven = rv.enter(id, &oven_program)?;
            let stove = rv.enter(id, &stove_program)?;
            let mut data_a = rv.enter(id, &data_a_program)?;
            let mut data_b = rv.enter(id, &data_b_program)?;
            let file_a = rv.enter(id, &file_a_program)?;
            let file_b = rv.enter(id, &file_b_program)?;
            data_a.send::<Loan<BASE_FILE_A>>(file_a).await?;
            data_b.send::<Loan<BASE_FILE_B>>(file_b).await?;
            let mut file_a = rack.recv::<Loan<BASE_FILE_A>>().await?;
            let mut file_b = rack.recv::<Loan<BASE_FILE_B>>().await?;
            rv.enter(id, &dessert_data)?
                .send::<Loan<BASE_FILE_C>>(rv.enter(id, &dessert_program)?)
                .await?;
            let mut dessert_file = cook.recv::<Loan<BASE_FILE_C>>().await?;
            rv.enter(id, &sauce_data)?
                .send::<Loan<INGREDIENT_FILE_A>>(rv.enter(id, &sauce_program)?)
                .await?;
            let mut sauce_file = cook.recv::<Loan<INGREDIENT_FILE_A>>().await?;
            rv.enter(id, &garnish_data)?
                .send::<Loan<INGREDIENT_FILE_B>>(rv.enter(id, &garnish_program)?)
                .await?;
            let mut garnish_file = cook.recv::<Loan<INGREDIENT_FILE_B>>().await?;
            rv.enter(id, &glaze_data)?
                .send::<Loan<INGREDIENT_FILE_C>>(rv.enter(id, &glaze_program)?)
                .await?;
            let mut glaze_file = cook.recv::<Loan<INGREDIENT_FILE_C>>().await?;

            let trial = async {
                let mut rights = (oven, stove);
                let (mut on_oven, mut on_stove) = (&oven_order[..], &stove_order[..]);
                while !(on_oven.is_empty() && on_stove.is_empty()) {
                    let oven_singles = on_oven.iter().take_while(|&&op| op >= 2).count();
                    let stove_singles = on_stove.iter().take_while(|&&op| op >= 2).count();
                    if oven_singles > 0 || stove_singles > 0 {
                        rack.send::<Grant<OVEN, 35>>(rights.0).await?;
                        rack.send::<Grant<STOVE, 36>>(rights.1).await?;
                        let mut oven = cook.recv::<Grant<OVEN, 35>>().await?;
                        let mut stove = cook.recv::<Grant<STOVE, 36>>().await?;
                        for i in 0..oven_singles.max(stove_singles) {
                            let oven_input = match on_oven[..oven_singles].get(i) {
                                Some(2) => Some(
                                    submit::<BASE_FILE_C, OVEN, 13, 2>(
                                        &mut cook,
                                        &mut oven,
                                        &mut dessert_file,
                                    )
                                    .await?,
                                ),
                                Some(5) => Some(
                                    submit::<INGREDIENT_FILE_C, OVEN, 14, 5>(
                                        &mut cook,
                                        &mut oven,
                                        &mut glaze_file,
                                    )
                                    .await?,
                                ),
                                None => None,
                                _ => unreachable!(),
                            };
                            let stove_input = match on_stove[..stove_singles].get(i) {
                                Some(3) => Some(
                                    submit::<INGREDIENT_FILE_A, STOVE, 15, 3>(
                                        &mut cook,
                                        &mut stove,
                                        &mut sauce_file,
                                    )
                                    .await?,
                                ),
                                Some(4) => Some(
                                    submit::<INGREDIENT_FILE_B, STOVE, 16, 4>(
                                        &mut cook,
                                        &mut stove,
                                        &mut garnish_file,
                                    )
                                    .await?,
                                ),
                                None => None,
                                _ => unreachable!(),
                            };
                            if let Some(input) = oven_input {
                                reply(&mut oven, &mut cook, &input).await?;
                                match on_oven[i] {
                                    2 => {
                                        cook.send::<FileResult<2>>(&input.as_slice()).await?;
                                        assert_eq!(
                                            dessert_file.recv::<FileResult<2>>().await?,
                                            input
                                        );
                                    }
                                    5 => {
                                        cook.send::<FileResult<5>>(&input.as_slice()).await?;
                                        assert_eq!(
                                            glaze_file.recv::<FileResult<5>>().await?,
                                            input
                                        );
                                    }
                                    _ => unreachable!(),
                                }
                            }
                            if let Some(input) = stove_input {
                                reply(&mut stove, &mut cook, &input).await?;
                                match on_stove[i] {
                                    3 => {
                                        cook.send::<FileResult<3>>(&input.as_slice()).await?;
                                        assert_eq!(
                                            sauce_file.recv::<FileResult<3>>().await?,
                                            input
                                        );
                                    }
                                    4 => {
                                        cook.send::<FileResult<4>>(&input.as_slice()).await?;
                                        assert_eq!(
                                            garnish_file.recv::<FileResult<4>>().await?,
                                            input
                                        );
                                    }
                                    _ => unreachable!(),
                                }
                            }
                        }
                        cook.send::<Returned<OVEN>>(oven).await?;
                        cook.send::<Returned<STOVE>>(stove).await?;
                        rights = (
                            rack.recv::<Returned<OVEN>>().await?,
                            rack.recv::<Returned<STOVE>>().await?,
                        );
                        on_oven = &on_oven[oven_singles..];
                        on_stove = &on_stove[stove_singles..];
                    }
                    if let Some(&base) = on_oven.first() {
                        assert_eq!(Some(&base), on_stove.first());
                        rights = match base {
                            0 => {
                                cook_base::<BASE_FILE_A, 0, 9, 10>(
                                    &mut file_a,
                                    &mut rack,
                                    &mut cook,
                                    rights,
                                )
                                .await?
                            }
                            1 => {
                                cook_base::<BASE_FILE_B, 1, 11, 12>(
                                    &mut file_b,
                                    &mut rack,
                                    &mut cook,
                                    rights,
                                )
                                .await?
                            }
                            _ => unreachable!(),
                        };
                        on_oven = &on_oven[1..];
                        on_stove = &on_stove[1..];
                    }
                }
                Ok::<(), ShellError>(())
            };
            hibana_runtime::race(trial, async {
                hibana_runtime::host::sleep(std::time::Duration::from_secs(3)).await?;
                Err(ShellError::message("appliance order timed out"))
            })
            .await
            .unwrap_or_else(|e| panic!("oven {oven_order:?}, stove {stove_order:?}: {e}"));
            let frames: Vec<_> = bus.transport.take_observations().collect();
            let oven = intervals::<OVEN>(&frames);
            let stove = intervals::<STOVE>(&frames);
            assert!(
                oven.iter()
                    .map(|entry| entry.0)
                    .eq(oven_order.iter().copied())
            );
            assert!(
                stove
                    .iter()
                    .map(|entry| entry.0)
                    .eq(stove_order.iter().copied())
            );
            let mut overlaps = 0;
            for &(a, start_a, end_a) in &oven {
                for &(b, start_b, end_b) in &stove {
                    let intersect = start_a < end_b && start_b < end_a;
                    if a < 2 || b < 2 {
                        assert_eq!(intersect, a == b);
                    } else if intersect {
                        *pairs.entry((a, b)).or_insert(0) += 1;
                        overlaps += 1;
                    }
                }
            }
            if let (Some(directory), Some(index)) = (&evidence, &mut index) {
                let checkpoint = rv.tap().checkpoint().expect("producer ordinal");
                let records = records.take();
                assert_eq!(records.len(), checkpoint as usize);
                let file = format!("{cases:03}.bin");
                let mut capture = BufWriter::new(File::create_new(directory.join(&file))?);
                capture.write_all(records.as_flattened())?;
                capture.flush()?;
                writeln!(
                    index,
                    "{}",
                    serde_json::json!({
                        "file":file,"checkpoint":checkpoint,"oven":oven_order,"stove":stove_order,
                        "overlapping_pairs":overlaps,"accepted_frames":frames.len()
                    })
                )?;
            }
            cases += 1;
            overlapping_cases += usize::from(overlaps > 0);
        }
    }
    if let Some(mut index) = index {
        index.flush()?;
    }
    assert_eq!((cases, overlapping_cases), (288, 192));
    assert_eq!(
        pairs,
        [((2, 3), 60), ((2, 4), 60), ((5, 3), 60), ((5, 4), 60)].into()
    );
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn main_course_read_can_follow_two_desserts_without_permitting_an_early_result()
-> crate::shell::ShellResult<()> {
    use crate::shell::{
        ShellError,
        imp::{bus::Bus, file_data::FileData},
    };
    use hibana::runtime::{SessionKitStorage, ids::SessionId, program::project};
    use hibana_wasip1_runtime::protocol::{FdRead, FdReadReq, FdReadReqMsg, FdReadRetMsg};

    // The completion is delivered to the owner of the file contents. A shell
    // can read those bytes later. Only a real cooking request starts a visit.
    let main = g::seq(
        preparation::<BASE_FILE_B, COOKING, 1, 11, 12>(),
        g::par(
            g::send::<COOKING, RACK, FileResult<1>>(),
            returns::<COOKING>(),
        ),
    );
    let dessert = g::seq(
        g::send::<BASE_FILE_C, COOKING, Submission<2>>(),
        g::seq(
            g::send::<RACK, COOKING, Grant<OVEN, 13>>(),
            g::seq(
                g::send::<COOKING, OVEN, Work<13, 2>>(),
                g::seq(
                    g::send::<OVEN, COOKING, Reply<OVEN>>(),
                    g::par(
                        g::send::<COOKING, RACK, FileResult<2>>(),
                        g::send::<COOKING, RACK, Returned<OVEN>>(),
                    ),
                ),
            ),
        ),
    );
    let mounts = g::par(
        g::send::<BASE_DATA_B, RACK, Loan<BASE_FILE_B>>(),
        g::send::<BASE_DATA_C, RACK, Loan<BASE_FILE_C>>(),
    );
    let read_main = g::seq(
        g::send::<BASE_FILE_B, RACK, FdReadReqMsg>(),
        g::send::<RACK, BASE_FILE_B, FdReadRetMsg>(),
    );
    let source = g::seq(mounts, g::par(g::route(main, dessert).roll(), read_main));
    assert_eq!(g::diagnose(&source), None);
    let id = SessionId::new(SESSION);
    let (bus, _io, []) = Bus::open(
        [],
        [
            (id, OVEN),
            (id, STOVE),
            (id, BASE_FILE_B),
            (id, BASE_FILE_C),
        ],
    );
    let mut slab = vec![0; 64 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    let (
        main_file_program,
        dessert_file_program,
        rack_program,
        cook_program,
        oven_program,
        stove_program,
        main_data_program,
        dessert_data_program,
    ) = (
        project::<BASE_FILE_B>(&source),
        project::<BASE_FILE_C>(&source),
        project::<RACK>(&source),
        project::<COOKING>(&source),
        project::<OVEN>(&source),
        project::<STOVE>(&source),
        project::<BASE_DATA_B>(&source),
        project::<BASE_DATA_C>(&source),
    );
    let mut rack = rv.enter(id, &rack_program)?;
    let mut cook = rv.enter(id, &cook_program)?;
    let mut oven = rv.enter(id, &oven_program)?;
    let stove = rv.enter(id, &stove_program)?;
    let mut main_data = rv.enter(id, &main_data_program)?;
    let mut dessert_data = rv.enter(id, &dessert_data_program)?;
    main_data
        .send::<Loan<BASE_FILE_B>>(rv.enter(id, &main_file_program)?)
        .await?;
    dessert_data
        .send::<Loan<BASE_FILE_C>>(rv.enter(id, &dessert_file_program)?)
        .await?;
    let mut main_file = rack.recv::<Loan<BASE_FILE_B>>().await?;
    let mut dessert_file = rack.recv::<Loan<BASE_FILE_C>>().await?;
    let args_b = super::imp::encode(&super::imp::expected(1).unwrap())?;
    let args_c = super::imp::encode(&super::imp::expected(2).unwrap())?;
    hibana_runtime::race(
        async {
            main_file
                .send::<Submission<1>>(&Arguments::<1, true>::from_bytes(&args_b)?)
                .await?;
            let order = cook.recv::<Submission<1>>().await?;
            bus.transport.take_observations().for_each(drop);
            let refused = cook
                .send::<FileResult<1>>(&b"uncooked".as_slice())
                .await
                .unwrap_err();
            assert!(refused.is_unavailable(), "{refused:?}");
            assert!(
                !bus.transport
                    .take_observations()
                    .any(|frame| frame["action"] == "send")
            );
            rack.send::<Grant<OVEN, 11>>(oven).await?;
            rack.send::<Grant<STOVE, 12>>(stove).await?;
            let mut cooks_oven = cook.recv::<Grant<OVEN, 11>>().await?;
            let mut cooks_stove = cook.recv::<Grant<STOVE, 12>>().await?;
            cook.send::<Work<11, 1>>(&order).await?;
            assert_eq!(cooks_oven.recv::<Work<11, 1>>().await?.as_bytes(), args_b);
            cook.send::<Work<12, 1>>(&order).await?;
            assert_eq!(cooks_stove.recv::<Work<12, 1>>().await?.as_bytes(), args_b);
            reply(&mut cooks_oven, &mut cook, b"main").await?;
            reply(&mut cooks_stove, &mut cook, b"main").await?;
            cook.send::<FileResult<1>>(&b"main".as_slice()).await?;
            let object = super::global::FILES[0];
            let mut file_data = FileData::new(object);
            file_data
                .bytes
                .extend_from_slice(rack.recv::<FileResult<1>>().await?);
            cook.send::<Returned<OVEN>>(cooks_oven).await?;
            cook.send::<Returned<STOVE>>(cooks_stove).await?;
            oven = rack.recv::<Returned<OVEN>>().await?;
            let _stove = rack.recv::<Returned<STOVE>>().await?;
            for result in [b"first dessert".as_slice(), b"second dessert".as_slice()] {
                dessert_file
                    .send::<Submission<2>>(&Arguments::<2, true>::from_bytes(&args_c)?)
                    .await?;
                let order = cook.recv::<Submission<2>>().await?;
                rack.send::<Grant<OVEN, 13>>(oven).await?;
                let mut cooks_oven = cook.recv::<Grant<OVEN, 13>>().await?;
                cook.send::<Work<13, 2>>(&order).await?;
                assert_eq!(cooks_oven.recv::<Work<13, 2>>().await?.as_bytes(), args_c);
                reply(&mut cooks_oven, &mut cook, result).await?;
                cook.send::<FileResult<2>>(&result).await?;
                assert_eq!(rack.recv::<FileResult<2>>().await?, result);
                cook.send::<Returned<OVEN>>(cooks_oven).await?;
                oven = rack.recv::<Returned<OVEN>>().await?;
            }
            main_file
                .send::<FdReadReqMsg>(&FdReadReq(FdRead::new(object.fd().fd(), 4)?))
                .await?;
            let request = rack.recv::<FdReadReqMsg>().await?;
            let reply = file_data.read(request)?;
            rack.send::<FdReadRetMsg>(&reply).await?;
            let result = main_file.recv::<FdReadRetMsg>().await?;
            assert_eq!(
                (result.0.errno(), result.0.as_bytes()),
                (0, b"main".as_slice())
            );
            Ok(())
        },
        async {
            hibana_runtime::host::sleep(std::time::Duration::from_secs(3)).await?;
            Err(ShellError::message("repeated cooking orders timed out"))
        },
    )
    .await
}
