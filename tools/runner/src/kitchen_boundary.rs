//! Finite real-Wasm input orders and refusal/retry probes, scored by the neutral world.
use crate::{
    evidence::{Result, Trace, archive_build_receipt, digest, save},
    journal::{Evidence, from_receipts, submission::EffectFrames},
    oracle, process,
    qualification::{KITCHEN_CASES, KITCHEN_ORDERS},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
const CHEFS: [&str; 3] = ["CHEF_A", "CHEF_B", "CHEF_C"];
const DISHES: [&str; 3] = ["appetizer", "main_course", "dessert"];
const INGREDIENTS: [&str; 3] = ["sauce", "garnish", "glaze"];
const RECIPIENTS: [&str; 3] = ["CHEF_C", "CHEF_A", "CHEF_B"];
const RECEIVED: [&str; 3] = ["garnish", "glaze", "sauce"];
fn arguments(chef: usize, tool: &str) -> Value {
    match tool {
        "prepare_base_dish" => json!({"dish":DISHES[chef]}),
        "prepare_ingredient" => json!({"ingredient":INGREDIENTS[chef],"for_chef":RECIPIENTS[chef]}),
        "combine_dish" => json!({"dish":DISHES[chef],"ingredient":RECEIVED[chef]}),
        _ => panic!("undeclared kitchen fixture operation"),
    }
}
async fn write(guest: &process::Guest, chef: usize, tool: &str, padding: &str) -> Result<()> {
    let args = arguments(chef, tool);
    let reply = guest
        .command(
            CHEFS[chef],
            format!("printf '%s' '{args}{padding}' > /service/{tool}"),
        )
        .await?;
    let stdout = reply["stdout"].as_str().ok_or("kitchen write output")?;
    if stdout.contains("wash:") {
        return Err(format!("kitchen write failed: {reply}").into());
    }
    Ok(())
}
async fn read_reply(guest: &process::Guest, chef: usize, tool: &str) -> Result<Value> {
    let reply = guest
        .command(CHEFS[chef], format!("cat /service/{tool}"))
        .await?;
    let stdout = reply["stdout"].as_str().ok_or("kitchen read output")?;
    let at = stdout
        .find('{')
        .ok_or_else(|| format!("missing kitchen result: {reply}"))?;
    let actual = serde_json::Deserializer::from_str(&stdout[at..])
        .into_iter::<Value>()
        .next()
        .ok_or("empty kitchen result")??;
    Ok(actual)
}
async fn read(guest: &process::Guest, chef: usize, tool: &str) -> Result<Value> {
    let actual = read_reply(guest, chef, tool).await?;
    if actual["success"] != true
        || actual["tool_name"] != tool
        || actual["data"]["chef"] != CHEFS[chef]
    {
        return Err(format!("kitchen result differs: {actual}").into());
    }
    Ok(actual)
}
#[hibana_runtime::main]
#[test]
#[ignore = "requires source-qualified operation files, actual wash and neutral world"]
async fn all_equipment_and_recipe_input_orders_use_actual_wasm() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let selector = std::env::var("CHOREOFIX_KITCHEN_CASE")
        .ok()
        .map(|s| s.parse::<usize>())
        .transpose()?;
    if selector.is_some_and(|i| i >= KITCHEN_CASES) {
        return Err("kitchen condition outside declared domain".into());
    }
    let assignments = selector.map_or_else(
        || {
            (KITCHEN_ORDERS.len() * 8..KITCHEN_CASES)
                .chain(0..KITCHEN_ORDERS.len() * 8)
                .collect::<Vec<_>>()
        },
        |i| vec![i],
    );
    let root =
        PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("kitchen evidence root")?);
    fs::create_dir_all(&root)?;
    let directory = root.join(format!(
        "kitchen-wasi-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&directory)?;
    let binary =
        PathBuf::from(std::env::var_os("CHOREOFIX_KITCHEN_WASI_BINARY").ok_or("kitchen CLI")?)
            .canonicalize()?;
    let input = PathBuf::from(
        std::env::var_os("CHOREOFIX_KITCHEN_BUILD_RECEIPT").ok_or("kitchen receipt")?,
    );
    archive_build_receipt(&binary, &input, &directory)?;
    let receipt_sha256 = digest(&directory.join("build-receipt.json"))?;
    let module = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let mut outcomes = Vec::new();
    for case in assignments {
        let special = case >= KITCHEN_ORDERS.len() * 8;
        let first = if special {
            case - KITCHEN_ORDERS.len() * 8
        } else {
            0
        };
        let order = if special {
            [first, (first + 1) % 3, (first + 2) % 3]
        } else {
            KITCHEN_ORDERS[case / 8]
        };
        let mask = if special { 0 } else { case % 8 };
        let delay = if special { 1.0 } else { 0.01 };
        let output = directory.join(format!("case{case}"));
        fs::create_dir(&output)?;
        crate::projection::archive(&binary, &output, "12E")?;
        save(
            &output.join("case.json"),
            &json!({"task":"12E","depth":0,"case_index":case,
            "equipment_order":order,"per_chef_ingredient_first_bits":mask,
            "adversarial_inputs":special,"per_dish_early_completion":special,
            "test_delays":if special { json!({"prepare_base_dish":[0.15,0.15],"prepare_ingredient":[0.1,0.1],"combine_dish":[0.0,0.0]}) } else { json!({}) },
            "domain_delay_multiplier":delay,"model_calls":0,"scored_benchmark":false,
            "build_receipt":"../build-receipt.json","build_receipt_sha256":receipt_sha256,
            "runtime_binary_sha256":digest(&binary)?,"guest_wasm_sha256":digest(module)?,
            "compiled_projection_sha256":digest(&output.join("projection.json"))?,
            "harness_source_sha256":digest(Path::new("tools/runner/src/kitchen_boundary.rs"))?,
            "audit_source_sha256":digest(Path::new("tools/runner/src/kitchen_audit.rs"))?,
            "input_scope":"all six equipment orders crossed with all eight per-chef input orders; three controlled-delay refusal/recovery and early-completion cases",
            "test_barriers":"scripted fixture only: each special case withholds other bases and own outgoing ingredient until first dish completes"}),
        )?;
        let events = output.join("events.jsonl");
        let trace = Trace::create(&events)?;
        let (simulator, _) = oracle::Simulator::new("12E", 0, delay, trace.clone(), &[])?;
        if special {
            simulator
                .set_test_delays(json!({"prepare_base_dish":[0.15,0.15],
                "prepare_ingredient":[0.1,0.1],"combine_dish":[0.0,0.0]}))
                .await?;
        }
        let (guest, runtime) =
            process::guest(&binary, module, &["12E"], &output, trace, simulator)?;
        let ((), result) = hibana_runtime::race(
            async {
                async {
                    if special {
                        for (i, chef) in CHEFS.into_iter().enumerate() {
                            let early = arguments(i, "combine_dish");
                            let reply = guest.command(chef, format!(
                            "printf '%s' '{early}' | dd of=/service/combine_dish oflag=nonblock"
                        )).await?;
                            let text = reply["stdout"].as_str().ok_or("early input output")?;
                            assert!(
                                text.contains("(os error 2)") || text.contains("(os error 6)"),
                                "{reply}"
                            );
                            for (tool, invalid) in [
                                ("prepare_base_dish", "{\"dish\":\"wrong\"}"),
                                (
                                    "prepare_ingredient",
                                    "{\"ingredient\":\"sauce\",\"for_chef\":\"wrong\"}",
                                ),
                                ("combine_dish", "{"),
                            ] {
                                let reply = guest
                                    .command(
                                        chef,
                                        format!("printf '%s' '{invalid}' > /service/{tool}"),
                                    )
                                    .await?;
                                assert!(
                                    reply["stdout"]
                                        .as_str()
                                        .ok_or("invalid output")?
                                        .contains("(os error 28)"),
                                    "{reply}"
                                );
                            }
                            let private = guest
                                .command(
                                    chef,
                                    "echo 'private kitchen notes' > /work/notes; cat /work/notes"
                                        .into(),
                                )
                                .await?;
                            assert!(
                                private["stdout"]
                                    .as_str()
                                    .ok_or("private output")?
                                    .contains("private kitchen notes")
                            );
                        }
                        write(&guest, first, "prepare_base_dish", &" ".repeat(1200)).await?;
                        // The incoming ingredient is another chef's independent effect.
                        let producer = (first + 1) % 3;
                        write(&guest, producer, "prepare_ingredient", "").await?;
                        read(&guest, first, "prepare_base_dish").await?;
                        read(&guest, producer, "prepare_ingredient").await?;
                        write(&guest, first, "combine_dish", "").await?;
                        read(&guest, first, "combine_dish").await?;
                        // No other base or the first chef's outgoing material was requested yet.
                        write(&guest, first, "prepare_ingredient", "").await?;
                        let last = (first + 2) % 3;
                        write(&guest, last, "prepare_ingredient", "").await?;
                        for i in [producer, last] {
                            write(&guest, i, "prepare_base_dish", "").await?;
                        }
                        for i in [last, producer] {
                            read(&guest, i, "prepare_base_dish").await?;
                        }
                        for i in [last, first] {
                            read(&guest, i, "prepare_ingredient").await?;
                        }
                        for i in [last, producer] {
                            write(&guest, i, "combine_dish", "").await?;
                            read(&guest, i, "combine_dish").await?;
                        }
                        for (i, chef) in CHEFS.into_iter().enumerate() {
                            for tool in ["prepare_base_dish", "prepare_ingredient", "combine_dish"]
                            {
                                let args = arguments(i, tool);
                                let duplicate = guest.command(chef, format!(
                                "printf '%s' '{args}' | dd of=/service/{tool} oflag=nonblock"
                            )).await?;
                                assert!(
                                    duplicate["stdout"]
                                        .as_str()
                                        .ok_or("duplicate output")?
                                        .contains("wash:"),
                                    "{duplicate}"
                                );
                            }
                        }
                    } else {
                        // Every write precedes every result read, including reverse-order reads.
                        for i in order {
                            if mask & (1 << i) != 0 {
                                write(&guest, i, "prepare_ingredient", "").await?;
                            }
                            write(&guest, i, "prepare_base_dish", "").await?;
                            if mask & (1 << i) == 0 {
                                write(&guest, i, "prepare_ingredient", "").await?;
                            }
                        }
                        for i in order.into_iter().rev() {
                            read(&guest, i, "prepare_base_dish").await?;
                            read(&guest, i, "prepare_ingredient").await?;
                        }
                        for i in order.into_iter().rev() {
                            write(&guest, i, "combine_dish", "").await?;
                        }
                        for i in order {
                            read(&guest, i, "combine_dish").await?;
                        }
                    }
                    for chef in CHEFS {
                        assert_eq!(
                            guest.command(chef, "exit 0".into()).await?["exit_status"],
                            0
                        );
                    }
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                };
                async { runtime.await };
            },
            hibana_runtime::host::deadline(Duration::from_secs(180)),
        )
        .await?;
        save(&output.join("runtime-result.json"), &result)?;
        assert_eq!(result["runtime_exit_code"], 0);
        assert_eq!(result["backend_errors"], json!([]));
        assert_eq!(
            result["protocol"],
            json!({"type":"run_result","status":"complete"})
        );
        assert_eq!(result["score"]["complete"], true);
        assert_eq!(result["score"]["violations"], json!([]));
        let (audit, rejected) = crate::journal::Evidence::open(&events)?
            .check_receipt_mutations("12E", &output.join("record-mutants"))?;
        assert_eq!(audit["simulator_complete"], result["score"]["complete"]);
        assert_eq!(
            audit["compiled_projection_sha256"],
            digest(&output.join("projection.json"))?
        );
        save(&output.join("audit.json"), &audit)?;
        if special {
            assert!(
                audit["base_ingredient_overlap_pairs"]
                    .as_u64()
                    .ok_or("actual overlap")?
                    >= 1
            );
            let scored = result["score"]["events"]
                .as_array()
                .ok_or("actual kitchen effects")?;
            let dish = scored
                .iter()
                .find(|e| e["agent"] == CHEFS[first] && e["tool"] == "combine_dish")
                .ok_or("first actual dish")?;
            let done = dish["completed_at"]
                .as_f64()
                .ok_or("actual dish completion")?;
            for event in scored.iter().filter(|e| {
                e["tool"] == "prepare_base_dish" && e["agent"] != CHEFS[first]
                    || e["tool"] == "prepare_ingredient" && e["agent"] == CHEFS[first]
            }) {
                assert!(
                    done < event["timestamp"]
                        .as_f64()
                        .ok_or("independent effect start")?
                );
            }
        }
        outcomes.push(json!({"case_index":case,"output":output,
            "audit":{"status":audit["status"],"domain_calls":audit["domain_calls"],"violations":audit["violations"],"base_ingredient_overlap_pairs":audit["base_ingredient_overlap_pairs"]},
            "audit_sha256":digest(&output.join("audit.json"))?,
            "record_mutants_rejected":rejected}));
    }
    assert_eq!(
        outcomes.len(),
        if selector.is_some() { 1 } else { KITCHEN_CASES }
    );
    save(
        &directory.join("report.json"),
        &json!({"status":"passed","model_calls":0,"scored_runs":0,
        "full_declared_domain":selector.is_none(),"assigned_condition":selector,
        "declared_conditions":KITCHEN_CASES,"task":"12E","cases":outcomes}),
    )?;
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the 12M executable, wash guest and common simulator"]
async fn each_base_dish_can_finish_in_any_shell_order() -> Result<()> {
    check_medium_orders(&[
        ("disjoint-sauce-dessert", &[3, 2][..]),
        ("disjoint-sauce-glaze", &[3, 5][..]),
        ("disjoint-garnish-dessert", &[4, 2][..]),
        ("disjoint-garnish-glaze", &[4, 5][..]),
        ("contended-stove", &[3, 4][..]),
        ("contended-oven", &[0, 2][..]),
        ("contended-pair", &[0, 1][..]),
        ("appetizer-alone-plate", &[4, 0, 6, 2, 3, 8, 1, 5, 7][..]),
        ("main-alone-plate", &[1, 5, 7, 0, 4, 6, 2, 3, 8][..]),
        ("dessert-alone-plate", &[3, 2, 8, 1, 5, 7, 4, 0, 6][..]),
        ("sauce-first", &[3, 4, 3, 2][..]),
        ("garnish-first", &[4, 5, 4, 3][..]),
        ("serve-while-cooking", &[1, 5, 0, 7][..]),
        ("main-first-plate", &[1, 5, 7][..]),
        ("glaze-first-plate", &[5, 1, 1, 7, 7][..]),
        ("glaze-first", &[5, 2][..]),
        ("dessert-first", &[2, 5][..]),
        ("glaze-after-main", &[1, 5, 5][..]),
        ("no-orders", &[][..]),
        ("unread-main", &[1, 2, 2][..]),
        ("appetizer-twice", &[0, 0][..]),
        ("ABC", [0, 1, 2].as_slice()),
        ("ACB", &[0, 2, 1]),
        ("BAC", &[1, 0, 2]),
        ("BCA", &[1, 2, 0]),
        ("CAB", &[2, 0, 1]),
        ("CBA", &[2, 1, 0]),
        ("simultaneous", &[0, 1, 2]),
    ])
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires two independent appliances, the actual wash guest and common simulator"]
async fn a_released_appliance_serves_fresh_orders_while_its_peer_cooks() -> Result<()> {
    check_medium_orders(&[
        ("reloan-oven", &[3, 2, 2, 2]),
        ("reloan-stove", &[2, 3, 4, 3]),
    ])
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the actual wash guests, both appliance loans and measured effect intervals"]
async fn either_appliance_can_finish_and_restart_during_its_peers_next_order() -> Result<()> {
    check_medium_orders(&[
        ("crossover-oven-first", &[2, 3, 2, 3]),
        ("crossover-stove-first", &[3, 2, 3, 2]),
    ])
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires three real wash guests and overlapping appliance effects"]
async fn a_paired_order_waits_for_both_single_appliance_cooks() -> Result<()> {
    check_medium_orders(&[
        ("paired-main-after-singles", &[2, 3, 1]),
        ("paired-appetizer-after-singles", &[5, 4, 0]),
    ])
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires three wash guests, the real appliance loans and the common simulator"]
async fn a_paired_order_can_follow_work_on_only_one_appliance() -> Result<()> {
    check_medium_orders(&[("stove-to-pair", &[3, 4, 0]), ("oven-to-pair", &[2, 5, 1])]).await
}

#[hibana_runtime::scope]
async fn check_medium_orders(cases: &[(&str, &[usize])]) -> Result<()> {
    use crate::journal::Evidence;
    use std::collections::BTreeSet;
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let binary = PathBuf::from(
        std::env::var_os("CHOREOFIX_KITCHEN_WASI_BINARY").ok_or("kitchen executable")?,
    )
    .canonicalize()?;
    let receipt = PathBuf::from(
        std::env::var_os("CHOREOFIX_KITCHEN_BUILD_RECEIPT").ok_or("kitchen receipt")?,
    );
    let module = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let directory = PathBuf::from(
        std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("evidence root")?,
    )
    .join(format!(
        "12m-bases-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir_all(&directory)?;
    archive_build_receipt(&binary, &receipt, &directory)?;
    let projection = crate::projection::archive(&binary, &directory, "12M")?;
    let projection_file = directory.join("projection.json");
    let projection_hash = digest(&projection_file)?;
    let tool = |recipe: usize| {
        ["prepare_base_dish", "prepare_ingredient", "combine_dish"][recipe / CHEFS.len()]
    };
    let mut missed_overlap = Vec::new();
    for &(case, order) in cases {
        let appliance_pair = case.starts_with("disjoint-") || case.starts_with("contended-");
        let reloan = case.starts_with("reloan-");
        let crossover = case.starts_with("crossover-");
        let paired = case.starts_with("paired-");
        let timed = appliance_pair || case == "serve-while-cooking";
        let output = directory.join(case);
        fs::create_dir(&output)?;
        fs::hard_link(&projection_file, output.join("projection.json"))?;
        assert_eq!(projection["runtime_binary_sha256"], digest(&binary)?);
        save(
            &output.join("case.json"),
            &json!({"task":"12M","shell_writes":case,"first_finishes_alone":matches!(case, "ABC" | "BCA" | "CAB"),"depth":0,
            "runtime_binary_sha256":projection["runtime_binary_sha256"],"compiled_projection_sha256":projection_hash,
            "guest_wasm_sha256":digest(module)?,"harness_binary_sha256":digest(&std::env::current_exe()?)?,
            "build_receipt_sha256":digest(&directory.join("build-receipt.json"))?,"model_calls":0,"scored_benchmark":false}),
        )?;
        let events = output.join("events.jsonl");
        let trace = Trace::create(&events)?;
        let delay = if timed || reloan || crossover || paired {
            1.0
        } else {
            0.01
        };
        let (world, _) = oracle::Simulator::new("12M", 0, delay, trace.clone(), &[])?;
        if reloan {
            let (base, ingredient) = if case == "reloan-oven" {
                (0.10, 3.0)
            } else {
                (3.0, 0.10)
            };
            world.set_test_delays(json!({"prepare_base_dish":[base,base],"prepare_ingredient":[ingredient,ingredient]})).await?;
        } else if crossover || paired {
            world
                .set_test_delays(
                    json!({"prepare_base_dish":[2.0,2.0],"prepare_ingredient":[2.0,2.0]}),
                )
                .await?;
        } else if timed {
            // The ordinary kitchen simulator has zero tool delay. Keep all
            // three operations in flight for the same measurable interval.
            world
                .set_test_delays(json!({"prepare_base_dish":[0.25,0.25],
                "prepare_ingredient":[0.25,0.25],"combine_dish":[0.25,0.25]}))
                .await?;
        }
        let (guest, runtime) = process::guest(&binary, module, &["12M"], &output, trace, world)?;
        let (answers, outcome) = hibana_runtime::race(
            async {
                async {
                    for chef in CHEFS {
                        let wrong = guest
                            .command(
                                chef,
                                r#"echo '{"dish":"wrong"}' > /service/prepare_base_dish"#.into(),
                            )
                            .await?;
                        assert!(
                            wrong["stdout"]
                                .as_str()
                                .is_some_and(|out| out.contains("(os error 28)")),
                            "{wrong}"
                        );
                    }
                    let mut answers = Vec::new();
                    match case {
                        _ if paired => {
                            let guest = &guest;
                            let events = &events;
                            let completed = async {
                                for recipe in [order[0], order[1], order[2]] {
                                    async move {
                                        let chef = recipe % CHEFS.len();
                                        if recipe == order[2] {
                                            for &other in &order[..2] {
                                                crate::evidence::wait_for_record(events, |row| {
                                                    row["direction"] == "domain_start"
                                                        && row["message"]["agent"]
                                                            == CHEFS[other % CHEFS.len()]
                                                })
                                                .await?;
                                            }
                                        }
                                        write(guest, chef, tool(recipe), "").await?;
                                        Ok::<_, Box<dyn std::error::Error + Send + Sync>>((
                                            recipe,
                                            read(guest, chef, tool(recipe)).await?,
                                        ))
                                    };
                                }
                            }
                            .await?;
                            answers.extend(completed);
                        }
                        _ if crossover => {
                            let guest = &guest;
                            let events = &events;
                            let completed = async {
                                for participant in [0usize, 1] {
                                    async move {
                                        let recipe = order[participant];
                                        let chef = recipe % CHEFS.len();
                                        if participant == 1 {
                                            crate::evidence::wait_for_record(events, |row| {
                                                row["direction"] == "domain_start"
                                                    && row["message"]["agent"]
                                                        == CHEFS[order[0] % CHEFS.len()]
                                            })
                                            .await?;
                                            hibana_runtime::host::sleep(Duration::from_millis(750))
                                                .await?;
                                        }
                                        let mut receipts = Vec::new();
                                        for &op in order.iter().skip(participant).step_by(2) {
                                            write(guest, chef, tool(op), "").await?;
                                            receipts.push((op, read(guest, chef, tool(op)).await?));
                                        }
                                        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(receipts)
                                    };
                                }
                            }
                            .await?;
                            answers.extend(completed.into_iter().flatten());
                        }
                        _ if reloan => {
                            let (&slow, short) = order.split_first().unwrap();
                            let (long, fresh) = async {
                                async {
                                    write(&guest, slow % CHEFS.len(), tool(slow), "").await?;
                                    read(&guest, slow % CHEFS.len(), tool(slow)).await
                                };
                                async {
                                    crate::evidence::wait_for_record(&events, |row| {
                                        row["direction"] == "domain_start"
                                            && row["message"]["agent"] == CHEFS[slow % CHEFS.len()]
                                            && row["message"]["tool"] == tool(slow)
                                    })
                                    .await?;
                                    let mut fresh = Vec::new();
                                    for &recipe in short {
                                        let chef = recipe % CHEFS.len();
                                        write(&guest, chef, tool(recipe), "").await?;
                                        fresh.push((
                                            recipe,
                                            read(&guest, chef, tool(recipe)).await?,
                                        ));
                                    }
                                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(fresh)
                                };
                            }
                            .await?;
                            answers.push((slow, long));
                            answers.extend(fresh);
                        }
                        _ if timed => {
                            let (setup, pair) = order.split_at(order.len() - 2);
                            for &recipe in setup {
                                let chef = recipe % CHEFS.len();
                                write(&guest, chef, tool(recipe), "").await?;
                                answers.push((recipe, read(&guest, chef, tool(recipe)).await?));
                            }
                            let guest = &guest;
                            let completed = async {
                                for recipe in [pair[0], pair[1]] {
                                    async move {
                                        let chef = recipe % CHEFS.len();
                                        write(guest, chef, tool(recipe), "").await?;
                                        Ok::<_, Box<dyn std::error::Error + Send + Sync>>((
                                            recipe,
                                            read(guest, chef, tool(recipe)).await?,
                                        ))
                                    };
                                }
                            }
                            .await?;
                            answers.extend(completed);
                        }
                        case if case.ends_with("-plate") => {
                            let finisher = order
                                .iter()
                                .copied()
                                .find(|i| tool(*i) == "combine_dish")
                                .ok_or("missing finishing request")?
                                % CHEFS.len();
                            for (index, &recipe) in order.iter().enumerate() {
                                if index < 2 {
                                    write(&guest, finisher, "combine_dish", "").await?;
                                    let denied = guest
                                        .command(
                                            CHEFS[finisher],
                                            "cat /service/combine_dish".into(),
                                        )
                                        .await?;
                                    let out = denied["stdout"]
                                        .as_str()
                                        .ok_or("missing refusal in the chef's shell")?;
                                    let start = out.find('{').ok_or("missing dish result")?;
                                    let value = serde_json::Deserializer::from_str(&out[start..])
                                        .into_iter::<Value>()
                                        .next()
                                        .ok_or("missing dish JSON")??;
                                    assert_eq!(value["success"], false);
                                    assert_eq!(value["data"]["reason"], "missing_prerequisite");
                                }
                                let chef = recipe % CHEFS.len();
                                write(&guest, chef, tool(recipe), "").await?;
                                answers.push((recipe, read(&guest, chef, tool(recipe)).await?));
                            }
                        }
                        "sauce-first" | "garnish-first" | "glaze-first" | "dessert-first"
                        | "glaze-after-main" | "stove-to-pair" | "oven-to-pair" => {
                            let recipe = order
                                .iter()
                                .copied()
                                .find(|i| tool(*i) == "prepare_ingredient")
                                .ok_or("missing ingredient in the scripted order")?;
                            let chef = recipe % CHEFS.len();
                            let mut wrong = arguments(chef, "prepare_ingredient");
                            wrong["for_chef"] = json!(CHEFS[chef]);
                            let refused = guest
                                .command(
                                    CHEFS[chef],
                                    format!("echo '{wrong}' > /service/prepare_ingredient"),
                                )
                                .await?;
                            assert!(
                                refused["stdout"]
                                    .as_str()
                                    .is_some_and(|s| s.contains("(os error 28)")),
                                "{refused}"
                            );
                            for &recipe in order {
                                let chef = recipe % CHEFS.len();
                                write(&guest, chef, tool(recipe), "").await?;
                                answers.push((recipe, read(&guest, chef, tool(recipe)).await?));
                            }
                        }
                        "unread-main" => {
                            write(&guest, 1, "prepare_base_dish", "").await?;
                            for _ in 0..2 {
                                write(&guest, 2, "prepare_base_dish", "").await?;
                                answers.push((2, read(&guest, 2, "prepare_base_dish").await?));
                            }
                            answers.push((1, read(&guest, 1, "prepare_base_dish").await?));
                        }
                        "appetizer-twice" => {
                            for _ in 0..2 {
                                write(&guest, 0, "prepare_base_dish", "").await?;
                                answers.push((0, read(&guest, 0, "prepare_base_dish").await?));
                            }
                        }
                        "no-orders" => {
                            for chef in CHEFS {
                                let empty = guest
                                    .command(chef, "cat /service/prepare_base_dish".into())
                                    .await?;
                                assert_eq!(empty["stdout"], "wash> ", "{chef}: {empty}");
                            }
                        }
                        _ => {
                            let alone = matches!(case, "ABC" | "BCA" | "CAB");
                            if case == "simultaneous" {
                                async {
                                    async {
                                        write(&guest, 0, "prepare_base_dish", "").await?;
                                    };
                                    async {
                                        write(&guest, 1, "prepare_base_dish", "").await?;
                                    };
                                    async {
                                        write(&guest, 2, "prepare_base_dish", "").await?;
                                    };
                                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                                }
                                .await?;
                            } else {
                                for (i, &chef) in order.iter().enumerate() {
                                    write(&guest, chef, "prepare_base_dish", "").await?;
                                    if alone && i == 0 {
                                        answers.push((
                                            chef,
                                            read(&guest, chef, "prepare_base_dish").await?,
                                        ));
                                    }
                                }
                            }
                            for &chef in order[usize::from(alone)..].iter().rev() {
                                answers
                                    .push((chef, read(&guest, chef, "prepare_base_dish").await?));
                            }
                        }
                    }
                    for recipe in order.iter().copied().collect::<BTreeSet<_>>() {
                        let (_, last) = answers
                            .iter()
                            .rev()
                            .find(|(id, _)| *id == recipe)
                            .ok_or("missing recipe result")?;
                        assert_eq!(
                            read(&guest, recipe % CHEFS.len(), tool(recipe)).await?,
                            *last
                        );
                    }
                    for name in CHEFS {
                        assert_eq!(
                            guest.command(name, "exit 0".into()).await?["exit_status"],
                            0
                        );
                    }
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(answers)
                };
                async { runtime.await };
            },
            hibana_runtime::host::deadline(Duration::from_secs(45)),
        )
        .await?;
        save(&output.join("runtime-result.json"), &outcome)?;
        assert_eq!(outcome["runtime_exit_code"], 0);
        assert_eq!(outcome["backend_errors"], json!([]));
        assert_eq!(
            outcome["protocol"],
            json!({"type":"run_result","status":"complete","scope":"12M: three bases, three ingredients and three finished dishes"})
        );
        assert_eq!(
            outcome["score"]["complete"],
            (6..9).all(|dish| order.contains(&dish))
        );
        assert_eq!(outcome["score"]["violations"], json!([]));
        let evidence = Evidence::open(&events)?;
        let (audit, effect_order, tools, overlap, reloan_finishes, crossovers) = evidence
            .audit_with("12M", |journal, audit| {
                let calls = journal.issued_calls();
                assert_eq!(calls.len(), order.len());
                assert_eq!(answers.len(), calls.len());
                let mut seen = [0; 9];
                for call in &calls {
                    let chef = CHEFS
                        .iter()
                        .position(|name| *name == call.agent)
                        .ok_or("unassigned chef")?;
                    let recipe = (chef..9)
                        .step_by(CHEFS.len())
                        .find(|&i| tool(i) == call.tool)
                        .ok_or("unknown recipe")?;
                    let (_, answer) = answers
                        .iter()
                        .filter(|(i, _)| *i == recipe)
                        .nth(seen[recipe])
                        .ok_or("missing shell occurrence")?;
                    assert_eq!(*answer, *call.result.1);
                    seen[recipe] += 1;
                }
                let actual = calls
                    .iter()
                    .map(|call| (call.agent, call.tool))
                    .collect::<Vec<_>>();
                let expected = order
                    .iter()
                    .map(|&i| (CHEFS[i % CHEFS.len()], tool(i)))
                    .collect::<Vec<_>>();
                let crossovers = if crossover {
                    assert_eq!(actual, expected);
                    Some(
                        calls
                            .windows(2)
                            .map(|w| {
                                w[0].ended.1.min(w[1].ended.1) - w[0].started.1.max(w[1].started.1)
                            })
                            .collect::<Vec<_>>(),
                    )
                } else {
                    None
                };
                let reloan_finishes = if reloan {
                    assert_eq!(actual, expected);
                    let slow = calls[0];
                    Some(
                        calls[1..]
                            .iter()
                            .map(|call| {
                                slow.started.1 <= call.started.1 && call.ended.1 < slow.ended.1
                            })
                            .collect::<Vec<_>>(),
                    )
                } else {
                    None
                };
                let overlap = if paired {
                    let [a, b, joint] = calls.as_slice() else {
                        unreachable!()
                    };
                    assert_eq!(actual[2], expected[2]);
                    assert_eq!(
                        actual[..2].iter().collect::<BTreeSet<_>>(),
                        expected[..2].iter().collect::<BTreeSet<_>>()
                    );
                    let at = evidence
                        .rows
                        .iter()
                        .find(|row| {
                            row["direction"] == "to_runtime"
                                && row["message"]["agent"] == joint.agent
                                && row["message"]["command"]
                                    .as_str()
                                    .is_some_and(|s| s.starts_with("printf"))
                        })
                        .and_then(|row| row["elapsed_seconds"].as_f64())
                        .ok_or("paired shell submission")?;
                    assert!(
                        a.started.1.max(b.started.1) <= at && at < a.ended.1.min(b.ended.1),
                        "paired order must reach the shell while both effects are running"
                    );
                    assert!(
                        joint.started.1 >= a.ended.1.max(b.ended.1),
                        "a paired effect started before both appliances were free"
                    );
                    Some(a.ended.1.min(b.ended.1) - a.started.1.max(b.started.1))
                } else if timed {
                    let end = order.len() - 2;
                    assert_eq!(actual[..end], expected[..end]);
                    assert_eq!(
                        actual[end..].iter().collect::<BTreeSet<_>>(),
                        expected[end..].iter().collect::<BTreeSet<_>>()
                    );
                    let a = calls[end];
                    let b = calls[end + 1];
                    Some((a.ended.1.min(b.ended.1) - a.started.1.max(b.started.1)).max(0.0))
                } else if case == "simultaneous" {
                    assert_eq!(
                        actual.iter().collect::<BTreeSet<_>>(),
                        expected.iter().collect::<BTreeSet<_>>()
                    );
                    None
                } else {
                    assert_eq!(actual, expected);
                    None
                };
                Ok((
                    audit,
                    json!(actual.iter().map(|(agent, _)| agent).collect::<Vec<_>>()),
                    json!(actual.iter().map(|(_, tool)| tool).collect::<Vec<_>>()),
                    overlap,
                    reloan_finishes,
                    crossovers,
                ))
            })?;
        let denied = if case.ends_with("-plate") { 2 } else { 0 };
        assert_eq!(audit["refused_plates"], denied);
        save(
            &output.join("checked.json"),
            &json!({"task":"12M","scope":"appliance orders and independent dish completion","common_score_complete":outcome["score"]["complete"],"refused_plates":denied,"effect_order":effect_order,"tools":tools,"effect_overlap_seconds":overlap,
            "matched_effects":audit["domain_calls"],"matched_request_and_result_frames":audit["matched_request_and_result_frames"],"captured_records":audit["dynamic_protocol"]["captured_records"],
            "short_orders_finished_during_long_order":reloan_finishes,"shell_results":answers,"common_score_violations":outcome["score"]["violations"],"events_sha256":evidence.events_hash,
            "consecutive_order_overlap_seconds":crossovers,
            "scored_comparison":false,"task_qualified":false}),
        )?;
        if crossovers
            .as_ref()
            .is_some_and(|overlaps| overlaps.iter().any(|&seconds| seconds <= 0.0))
            || reloan_finishes
                .as_ref()
                .is_some_and(|finishes| finishes.contains(&false))
        {
            missed_overlap.push(case);
        }
        if let Some(seconds) = overlap {
            if case.starts_with("contended-") {
                assert_eq!(seconds, 0.0, "exclusive equipment overlapped in {case}");
            } else if seconds == 0.0 {
                missed_overlap.push(case);
            }
        }
    }
    assert!(
        missed_overlap.is_empty(),
        "independent effects did not overlap in {missed_overlap:?}"
    );
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "uses the source-qualified 12H preparation counter and three real wash guests"]
async fn any_chef_can_prepare_first_then_compete_for_the_same_counter() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let binary = PathBuf::from(
        std::env::var_os("CHOREOFIX_KITCHEN_WASI_BINARY").ok_or("kitchen executable")?,
    )
    .canonicalize()?;
    let receipt = PathBuf::from(
        std::env::var_os("CHOREOFIX_KITCHEN_BUILD_RECEIPT").ok_or("kitchen receipt")?,
    );
    let root = PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("evidence root")?)
        .join(format!(
            "12h-counter-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
    fs::create_dir_all(&root)?;
    archive_build_receipt(&binary, &receipt, &root)?;
    let projection = crate::projection::archive(&binary, &root, "12H")?;
    let projection_hash = digest(&root.join("projection.json"))?;
    let module = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let prep = "prep_mise_en_place";
    for order in KITCHEN_ORDERS {
        let dir = root.join(format!("{}{}{}", order[0], order[1], order[2]));
        fs::create_dir(&dir)?;
        fs::hard_link(root.join("projection.json"), dir.join("projection.json"))?;
        save(
            &dir.join("case.json"),
            &json!({"task":"12H","scope":"preparation counter","first_orders":order,"model_calls":0,"scored_benchmark":false,"runtime_binary_sha256":projection["runtime_binary_sha256"],"build_receipt_sha256":digest(&root.join("build-receipt.json"))?,"compiled_projection_sha256":projection_hash,"guest_wasm_sha256":digest(module)?,"harness_binary_sha256":digest(&std::env::current_exe()?)?}),
        )?;
        let events = dir.join("events.jsonl");
        let trace = Trace::create(&events)?;
        let (world, _) = oracle::Simulator::new("12H", 0, 1.0, trace.clone(), &[])?;
        world
            .set_test_delays(json!({"prep_mise_en_place":[0.15,0.15]}))
            .await?;
        let (guest, runtime) = process::guest(&binary, module, &["12H"], &dir, trace, world)?;
        let (answers, outcome) = hibana_runtime::race(
            async {
                async {
                    let mut answers = Vec::new();
                    for i in order {
                        let cmd = |dish: &str| {
                            format!("echo '{{\"dish\":\"{dish}\"}}' > /service/{prep}")
                        };
                        let wrong = guest.command(CHEFS[i], cmd(DISHES[(i + 1) % 3])).await?;
                        assert!(
                            wrong["stdout"]
                                .as_str()
                                .is_some_and(|s| s.contains("(os error 28)")),
                            "{wrong}"
                        );
                        let reply = guest.command(CHEFS[i], cmd(DISHES[i])).await?;
                        assert!(
                            !reply["stdout"]
                                .as_str()
                                .ok_or("shell output")?
                                .contains("wash:"),
                            "{reply}"
                        );
                        answers.push(read(&guest, i, prep).await?);
                    }
                    async {
                        let guest = &guest;
                        for i in order {
                            async move {
                                let reply = guest
                                    .command(
                                        CHEFS[i],
                                        format!(
                                            "echo '{{\"dish\":\"{}\"}}' > /service/{prep}",
                                            INGREDIENTS[i]
                                        ),
                                    )
                                    .await?;
                                assert!(
                                    !reply["stdout"]
                                        .as_str()
                                        .ok_or("shell output")?
                                        .contains("wash:"),
                                    "{reply}"
                                );
                                Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                            };
                        }
                        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                    }
                    .await?;
                    for i in order {
                        let result = read(&guest, i, prep).await?;
                        assert_eq!(result, read(&guest, i, prep).await?);
                        answers.push(result);
                    }
                    for chef in CHEFS {
                        assert_eq!(
                            guest.command(chef, "exit 0".into()).await?["exit_status"],
                            0
                        );
                    }
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(answers)
                };
                async { runtime.await };
            },
            hibana_runtime::host::deadline(Duration::from_secs(30)),
        )
        .await?;
        save(&dir.join("runtime-result.json"), &outcome)?;
        assert_eq!(outcome["runtime_exit_code"], 0, "{outcome}");
        assert_eq!(outcome["backend_errors"], json!([]));
        assert_eq!(outcome["score"]["complete"], false);
        assert_eq!(outcome["score"]["violations"], json!([]));
        let evidence = Evidence::open(&events)?;
        let (execution, frames) = crate::projection::audit(&evidence.projection, &evidence.rows)?;
        let actors = evidence.rows[0]["message"]["fixtures"]
            .as_array()
            .ok_or("fixture participants")?;
        let journal = from_receipts(
            &evidence.rows,
            (&evidence.projection, frames),
            actors,
            &execution,
        )?;
        let calls = journal.issued_calls();
        assert_eq!(calls.len(), 6);
        assert_eq!(journal.scored_events.len(), 6);
        assert_eq!(
            calls[..3].iter().map(|call| call.agent).collect::<Vec<_>>(),
            order.map(|i| CHEFS[i])
        );
        let mut used = EffectFrames::new(&journal);
        let names = &projection["compiled"];
        let named = |group: &str, name: &str| {
            crate::projection::named_id(&names[group], name).map(u64::from)
        };
        let station = named("roles", "PREP_STATION")?;
        let preparation = named("roles", "PREPARATION")?;
        for (n, (call, event)) in calls.iter().zip(journal.scored_events).enumerate() {
            let i = CHEFS.iter().position(|a| *a == call.agent).ok_or("chef")?;
            let suffix = ["A", "B", "C"][i];
            let file = named("roles", &format!("FILE_{suffix}"))?;
            let data = named("roles", &format!("DATA_{suffix}"))?;
            let order_label = named("labels", &format!("Order{suffix}"))?;
            let issued = used.value((file, preparation, order_label), call.arguments, |f| {
                f.received < call.emitted
            })?;
            used.request(
                (station, data, named("labels", "Prepare")?),
                Some(issued),
                call,
            )?;
            used.reply((data, preparation, named("labels", "Prepared")?), call)?;
            let next = calls[n + 1..]
                .iter()
                .find(|other| other.agent == call.agent)
                .map_or(evidence.rows.len(), |other| other.emitted);
            used.take((data, file, named("labels", "Stored")?), |frame| {
                frame.bytes.is_empty() && call.result.0 < frame.sent && frame.received < next
            })?;
            assert_eq!(call.tool, prep);
            assert_eq!(
                call.arguments,
                &json!({"dish":if n<3 {DISHES[i]} else {INGREDIENTS[i]}})
            );
            assert_eq!(event["agent"], call.agent);
            assert_eq!(event["tool"], call.tool);
            assert_eq!(&event["args"], call.arguments);
            assert_eq!(event["result"], call.result.1["data"]);
            assert!(answers.contains(call.result.1));
            if n > 0 {
                assert!(
                    calls[n - 1].ended.1 <= call.started.1,
                    "two effects occupied the same preparation counter"
                );
            }
        }
        for (file, equipment, exit) in [
            ("FILE_A", "OVEN", "OvenExit"),
            ("FILE_B", "STOVE", "StoveExit"),
        ] {
            used.take(
                (
                    named("roles", file)?,
                    named("roles", equipment)?,
                    named("labels", exit)?,
                ),
                |_| true,
            )?
            .check_exit()?;
        }
        used.finish(&journal)?;
        save(
            &dir.join("checked.json"),
            &json!({"task":"12H","scope":"preparation counter","first_orders":order,"matched_effects":calls.len(),"captured_records":execution["captured_records"],"common_score_complete":false,"events_sha256":evidence.events_hash,"model_calls":0,"task_qualified":false}),
        )?;
    }
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "uses three wash shells, both 12H appliances and the neutral kitchen world"]
async fn both_appliances_use_actual_material_and_release_it_after_each_cook() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let binary = PathBuf::from(
        std::env::var_os("CHOREOFIX_KITCHEN_WASI_BINARY").ok_or("kitchen executable")?,
    )
    .canonicalize()?;
    let receipt = PathBuf::from(
        std::env::var_os("CHOREOFIX_KITCHEN_BUILD_RECEIPT").ok_or("kitchen receipt")?,
    );
    let dir = PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("evidence root")?)
        .join(format!(
            "12h-cooking-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
    fs::create_dir_all(&dir)?;
    archive_build_receipt(&binary, &receipt, &dir)?;
    let projection = crate::projection::archive(&binary, &dir, "12H")?;
    let module = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let events = dir.join("events.jsonl");
    let trace = Trace::create(&events)?;
    let (world, _) = oracle::Simulator::new("12H", 0, 1.0, trace.clone(), &[])?;
    let prep = "prep_mise_en_place";
    let oven = "cook_in_oven";
    let stove = "cook_on_stovetop";
    let ingredient = "prepare_ingredient";
    let failures = [oven, stove, ingredient]
        .map(|tool| json!({"type":"test_failure","tool":tool,"agent":CHEFS[0],"call_index":0}));
    for failure in &failures {
        world.call(failure.clone()).await?;
    }
    world
        .set_test_delays(json!({(prep):[0.06,0.06],(oven):[0.40,0.40],(stove):[0.40,0.40],(ingredient):[0.20,0.20]}))
        .await?;
    save(
        &dir.join("case.json"),
        &json!({"task":"12H","depth":0,"failure_overrides":failures,"model_calls":0,"scored_benchmark":false,"runtime_binary_sha256":projection["runtime_binary_sha256"],"compiled_projection_sha256":digest(&dir.join("projection.json"))?,"guest_wasm_sha256":digest(module)?,"harness_binary_sha256":digest(&std::env::current_exe()?)?}),
    )?;
    let (guest, runtime) = process::guest(&binary, module, &["12H"], &dir, trace, world)?;
    let submit = async |chef: usize, tool: &str, args: Value| -> Result<Value> {
        let answer = guest
            .command(CHEFS[chef], format!("echo '{args}' > /service/{tool}"))
            .await?;
        if answer["stdout"]
            .as_str()
            .ok_or("shell reply")?
            .contains("wash:")
        {
            return Err(format!("submission failed: {answer}").into());
        }
        read_reply(&guest, chef, tool).await
    };
    let (answers, outcome) = hibana_runtime::race(
        async {
            async {
                let mut answers = Vec::new();
                let incoming = "received_ingredient";
                let forged = guest
                    .command(
                        CHEFS[2],
                        "echo forged > /service/received_ingredient".into(),
                    )
                    .await?;
                assert!(
                    forged["stdout"]
                        .as_str()
                        .ok_or("write diagnostic")?
                        .contains("wash:"),
                    "{forged}"
                );
                let wrong = guest
                    .command(
                        CHEFS[0],
                        format!(
                            "echo '{}' > /service/{ingredient}",
                            arguments(1, ingredient)
                        ),
                    )
                    .await?;
                assert!(
                    wrong["stdout"]
                        .as_str()
                        .ok_or("recipe diagnostic")?
                        .contains("wash:"),
                    "{wrong}"
                );
                let first = submit(0, ingredient, arguments(0, ingredient)).await?;
                assert_eq!(first["data"]["status"], "preparation_failed");
                answers.push(first);
                let empty = guest
                    .command(CHEFS[2], format!("cat /service/{incoming}"))
                    .await?;
                let bytes = empty["stdout"].as_str().ok_or("incoming material")?;
                assert!(
                    !bytes.contains('{') && !bytes.contains("forged") && !bytes.contains("wash:"),
                    "{empty}"
                );
                let (glaze, sauce) = async {
                    async { submit(2, ingredient, arguments(2, ingredient)).await };
                    async { submit(0, ingredient, arguments(0, ingredient)).await };
                }
                .await?;
                let garnish = submit(1, ingredient, arguments(1, ingredient)).await?;
                for (recipient, actual) in [(0, garnish), (1, glaze), (2, sauce)] {
                    assert_eq!(actual["data"]["status"], "ingredient prepared");
                    assert_eq!(read_reply(&guest, recipient, incoming).await?, actual);
                    answers.push(actual);
                }
                let missing = submit(0, oven, json!({"item":"appetizer_base"})).await?;
                assert_eq!(missing["data"]["reason"], "missing_preparation");
                answers.push(submit(0, prep, json!({"dish":"sauce"})).await?);
                assert_eq!(
                    submit(0, oven, json!({"item":"appetizer"})).await?["data"]["reason"],
                    "missing_preparation"
                );
                answers.push(submit(0, prep, json!({"dish":"appetizer"})).await?);
                let (failed, simultaneous) = async {
                    async { submit(0, oven, json!({"item":"appetizer_base"})).await };
                    async {
                        hibana_runtime::host::sleep(Duration::from_millis(80)).await?;
                        submit(2, prep, json!({"dish":"dessert"})).await
                    };
                }
                .await?;
                assert_eq!(failed["data"]["status"], "cook_failed");
                answers.extend([failed, simultaneous]);
                assert_eq!(
                    submit(0, oven, json!({"item":"appetizer"})).await?["data"]["reason"],
                    "missing_preparation"
                );
                let sauce = submit(0, oven, json!({"item":"sauce"})).await?;
                assert_eq!(sauce["data"]["target"], "sauce");
                answers.push(sauce);
                answers.push(submit(0, prep, json!({"dish":"appetizer"})).await?);
                answers.push(submit(1, prep, json!({"dish":"main_course"})).await?);
                let submit = &submit;
                let concurrent = async {
                    for i in [2, 0, 1] {
                        async move { submit(i, oven, json!({"item":DISHES[i]})).await };
                    }
                }
                .await?;
                assert!(concurrent.iter().all(|v| v["success"] == true));
                answers.extend(concurrent);
                // Successful material remains usable; a failed attempt retires only that item.
                answers.push(submit(0, oven, json!({"item":"appetizer_base"})).await?);
                let unavailable = guest
                    .command(
                        CHEFS[2],
                        "echo '{\"item\":\"dessert\"}' > /service/cook_on_stovetop".into(),
                    )
                    .await?;
                assert!(
                    unavailable["stdout"]
                        .as_str()
                        .is_some_and(|s| s.contains("wash:")),
                    "{unavailable}"
                );
                assert_eq!(read(&guest, 2, oven).await?["data"]["target"], DISHES[2]);

                let (a, b) = async {
                    async { submit(0, stove, json!({"item":"appetizer"})).await };
                    async { submit(1, oven, json!({"item":"main_course"})).await };
                }
                .await?;
                assert_eq!(a["data"]["status"], "cook_failed");
                assert_eq!(b["data"]["status"], "cooked in oven");
                answers.extend([a, b]);
                let missing = submit(0, oven, json!({"item":"appetizer"})).await?;
                assert_eq!(missing["data"]["reason"], "missing_preparation");
                answers.push(submit(0, prep, json!({"dish":"appetizer"})).await?);
                let (a, b) = async {
                    async { submit(0, oven, json!({"item":"appetizer_base"})).await };
                    async { submit(1, stove, json!({"item":"main_course_base"})).await };
                }
                .await?;
                assert_eq!(a["data"]["status"], "cooked in oven");
                assert_eq!(b["data"]["status"], "cooked on stovetop");
                answers.extend([a, b]);
                let (a, b) = async {
                    async { submit(0, stove, json!({"item":"appetizer_base"})).await };
                    async { submit(1, stove, json!({"item":"main_course"})).await };
                }
                .await?;
                assert_eq!(a["data"]["status"], "cooked on stovetop");
                assert_eq!(b["data"]["status"], "cooked on stovetop");
                answers.extend([a, b]);
                for chef in CHEFS {
                    assert_eq!(
                        guest.command(chef, "exit 0".into()).await?["exit_status"],
                        0
                    );
                }
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(answers)
            };
            async { runtime.await };
        },
        hibana_runtime::host::deadline(Duration::from_secs(45)),
    )
    .await?;
    save(&dir.join("runtime-result.json"), &outcome)?;
    assert_eq!(outcome["runtime_exit_code"], 0, "{outcome}");
    assert_eq!(outcome["backend_errors"], json!([]));
    assert_eq!(outcome["score"]["violations"], json!([]));
    let evidence = Evidence::open(&events)?;
    let (execution, frames) = crate::projection::audit(&evidence.projection, &evidence.rows)?;
    let actors = evidence.rows[0]["message"]["fixtures"]
        .as_array()
        .ok_or("fixture participants")?;
    let journal = from_receipts(
        &evidence.rows,
        (&evidence.projection, frames),
        actors,
        &execution,
    )?;
    let calls = journal.issued_calls();
    assert_eq!(calls.len(), 22);
    assert_eq!(journal.scored_events.len(), 22);
    let mut replies = answers;
    for call in &calls {
        let pos = replies
            .iter()
            .position(|v| v == call.result.1)
            .ok_or("missing actual reply at the guest")?;
        replies.remove(pos);
    }
    assert!(replies.is_empty());
    let bakes: Vec<_> = calls.iter().copied().filter(|c| c.tool == oven).collect();
    let fries: Vec<_> = calls.iter().copied().filter(|c| c.tool == stove).collect();
    assert_eq!(bakes.len(), 8);
    assert_eq!(fries.len(), 4);
    let mixed_overlaps = [(&bakes[6], &fries[0]), (&bakes[7], &fries[1])]
        .map(|(a, b)| a.ended.1.min(b.ended.1) - a.started.1.max(b.started.1));
    assert!(
        mixed_overlaps.iter().all(|o| *o > 0.0),
        "independent appliances did not overlap in both directions: {mixed_overlaps:?}"
    );
    let compiled = &projection["compiled"];
    let named = |group: &str, name: &str| {
        crate::projection::named_id(&compiled[group], name).map(u64::from)
    };
    let mut used = EffectFrames::new(&journal);
    let ingredients: Vec<_> = calls
        .iter()
        .copied()
        .filter(|c| c.tool == ingredient)
        .collect();
    assert_eq!(ingredients.len(), 4);
    let sauce = ingredients
        .iter()
        .find(|c| c.agent == CHEFS[0] && c.result.1["success"] == true)
        .ok_or("second sauce attempt")?;
    let glaze = ingredients
        .iter()
        .find(|c| c.agent == CHEFS[2])
        .ok_or("glaze")?;
    let ingredient_overlap =
        sauce.ended.1.min(glaze.ended.1) - sauce.started.1.max(glaze.started.1);
    assert!(
        ingredient_overlap > 0.0,
        "independent ingredient effects did not overlap"
    );
    for (i, (recipe, recipient, device)) in [
        ("Sauce", "C", "STOVE"),
        ("Garnish", "A", "STOVE"),
        ("Glaze", "B", "OVEN"),
    ]
    .into_iter()
    .enumerate()
    {
        let equipment = named("roles", device)?;
        let file = named("roles", &format!("FILE_{}", ["A", "B", "C"][i]))?;
        let producer = named("roles", &format!("DATA_{}", ["A", "B", "C"][i]))?;
        let target = named("roles", &format!("DATA_{recipient}"))?;
        let mut prior = None;
        for call in ingredients.iter().copied().filter(|c| c.agent == CHEFS[i]) {
            used.request((file, equipment, named("labels", recipe)?), prior, call)?;
            used.reply((equipment, target, named("labels", "Delivery")?), call)?;
            prior = Some(used.reply(
                (equipment, producer, named("labels", "IngredientResult")?),
                call,
            )?);
        }
    }
    for (role, operations, owner_labels, material_label, result_label, count) in [
        (
            "OVEN",
            &bakes,
            &["BakeA", "BakeB", "BakeC"][..],
            "Material",
            "OvenResult",
            12usize,
        ),
        (
            "STOVE",
            &fries,
            &["StoveA", "StoveB"][..],
            "StoveMaterial",
            "StoveResult",
            4,
        ),
    ] {
        let equipment = named("roles", role)?;
        assert!(
            operations
                .windows(2)
                .all(|p| p[0].ended.1 <= p[1].started.1)
        );
        let mut orders = Vec::new();
        for ((chef, suffix), contract) in CHEFS.iter().zip(["A", "B", "C"]).zip(owner_labels) {
            let file = named("roles", &format!("FILE_{suffix}"))?;
            let data = named("roles", &format!("DATA_{suffix}"))?;
            let label = named("labels", contract)?;
            for frame in journal.frames.values().filter(|frame| {
                frame.direction(file, equipment) && u64::from(frame.logical_label) == label
            }) {
                orders.push((frame, data, *chef));
            }
        }
        orders.sort_by_key(|(frame, _, _)| frame.received);
        assert_eq!(orders.len(), count);
        for (i, (order, data, chef)) in orders.iter().enumerate() {
            let next = orders
                .get(i + 1)
                .map_or(evidence.rows.len(), |(f, _, _)| f.received);
            let args = order.value()?;
            let take = used.value(
                (equipment, *data, named("labels", material_label)?),
                &args,
                |f| order.received < f.sent && f.received < next,
            )?;
            let material = used
                .take((*data, equipment, named("labels", material_label)?), |f| {
                    take < f.sent && f.received < next
                })?;
            let result = used.take((equipment, *data, named("labels", result_label)?), |f| {
                material.received < f.sent && f.sent < next
            })?;
            let reply = result.value()?;
            assert_eq!(reply["material"], material.value()?);
            let mut effects = operations
                .iter()
                .filter(|c| order.received < c.emitted && c.emitted < next);
            if reply["material"].is_null() {
                assert_eq!(reply["reply"]["data"]["reason"], "missing_preparation");
            } else {
                let call = effects
                    .next()
                    .ok_or("prepared appliance request has no effect")?;
                assert!(material.received < call.emitted && call.result.0 < result.sent);
                assert_eq!(call.agent, *chef);
                assert_eq!(call.arguments, &args);
                assert_eq!(call.result.1, &reply["reply"]);
            }
            assert!(effects.next().is_none());
        }
    }
    let c_prep = calls
        .iter()
        .find(|c| c.agent == "CHEF_C" && c.tool == prep)
        .ok_or("C preparation")?;
    let overlap = c_prep.ended.1.min(bakes[0].ended.1) - c_prep.started.1.max(bakes[0].started.1);
    assert!(
        overlap > 0.0,
        "preparation and oven effects did not overlap"
    );
    let scored = journal.scored_events;
    for call in bakes.iter().chain(&fries) {
        let index = call.result.1["data"]["prep_event"]
            .as_u64()
            .ok_or("actual preparation index")? as usize;
        let target = &call.result.1["data"]["target"];
        let material = &scored[index];
        assert_eq!(material["tool"], prep);
        assert_eq!(material["agent"], call.agent);
        assert_eq!(&material["args"]["dish"], target);
        assert_eq!(material["success"], true);
    }
    let failed = &scored
        .iter()
        .find(|e| e["result"]["status"] == "cook_failed")
        .ok_or("failed cook")?["result"];
    let recovered = &scored
        .iter()
        .rev()
        .find(|e| {
            e["agent"] == CHEFS[0]
                && e["tool"] == oven
                && e["success"] == true
                && e["result"]["target"] == "appetizer"
        })
        .ok_or("recovered cook")?["result"];
    assert!(recovered["prep_event"].as_u64() > failed["prep_event"].as_u64());
    save(
        &dir.join("checked.json"),
        &json!({"task":"12H","scope":"preparation, cooking, and ingredient delivery","ingredient_calls":ingredients.len(),"ingredient_overlap_seconds":ingredient_overlap,"events_sha256":evidence.events_hash,"captured_records":execution["captured_records"],"matched_guest_effect_results":calls.len(),"oven_calls":bakes.len(),"stove_calls":fries.len(),"mixed_appliance_overlap_seconds":mixed_overlaps,"missing_material_refusals":4,"unmounted_stove_refusals":1,"distinct_equipment_overlap_seconds":overlap,"failed_preparation_index":failed["prep_event"],"recovered_preparation_index":recovered["prep_event"],"common_score_complete":outcome["score"]["complete"],"violations":outcome["score"]["violations"],"model_calls":0,"task_qualified":false}),
    )?;
    Ok(())
}
