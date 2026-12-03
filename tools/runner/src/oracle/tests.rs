use super::*;
use std::collections::BTreeSet;

#[hibana_runtime::main]
#[test]
async fn deployment_participants_receive_the_worlds_argument_names() -> Result<()> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(&source)?;
    let directory =
        std::env::temp_dir().join(format!("choreofix-16h-inputs-{}", std::process::id()));
    fs::create_dir(&directory)?;
    let trace = Trace::create(&directory.join("events.jsonl"))?;
    let (world, fixture) = Simulator::new("16H", 1, 0.0, trace, &[])?;
    let actors = fixture["fixtures"].as_array().ok_or("16H participants")?;
    assert_eq!(actors.len(), 7);
    for actor in actors {
        let prompt = crate::prompt(&source, "16H", actor)?;
        let schemas: Value = serde_json::from_str(
            prompt
                .lines()
                .find_map(|line| line.strip_prefix("Your original domain operation schemas: "))
                .ok_or("participant tool schemas")?,
        )?;
        assert_eq!(schemas, actor["operations"]);
        let operations = schemas.as_array().ok_or("16H operations")?;
        for operation in operations {
            let fields = &operation["parameters"]["properties"];
            for field in fields.as_object().ok_or("operation arguments")?.values() {
                assert!(
                    field["enum"]
                        .as_array()
                        .is_some_and(|values| !values.is_empty())
                );
            }
        }
        if actor["agent"] == "RELEASE_ENGINEER" {
            let smoke = operations
                .iter()
                .find(|operation| operation["name"] == "run_smoke_tests")
                .ok_or("release smoke schema")?;
            let targets = smoke["parameters"]["properties"]["target"]["enum"]
                .as_array()
                .ok_or("smoke targets")?;
            assert!(targets.contains(&json!("staging")));
            assert!(!targets.contains(&json!("STAGING_ENV")));
        }
    }
    assert!(world.observed_events().await?.is_empty());
    drop(world);
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn platform_services_and_gateway_access_come_from_the_common_world() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let directory =
        std::env::temp_dir().join(format!("choreofix-platform-inputs-{}", std::process::id()));
    fs::create_dir(&directory)?;
    let trace = Trace::create(&directory.join("events.jsonl"))?;
    let (world, fixture) = Simulator::new("8H", 0, 0.0, trace, &[])?;
    let actors = fixture["fixtures"].as_array().ok_or("8H participants")?;
    assert_eq!(actors.len(), 7);
    for actor in actors {
        assert_eq!(actor["schema"], "shared_db_schema");
        assert_eq!(actor["services"]["service_b"]["uses"], json!(["service_a"]));
        assert_eq!(
            actor["services"]["frontend_dev"]["component"],
            "platform_ui"
        );
        let role = actor["agent"].as_str().ok_or("8H participant")?;
        let can_edit = actor["operations"]
            .as_array()
            .ok_or("8H tools")?
            .iter()
            .any(|op| op["name"] == "define_api");
        assert_eq!(
            can_edit,
            matches!(role, "BACKEND_A" | "BACKEND_B" | "FRONTEND_DEV")
        );
    }
    assert!(world.observed_events().await?.is_empty());
    drop(world);
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn coordination_inputs_come_from_the_actual_world_data() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let directory = std::env::temp_dir().join(format!(
        "coordination-world-inputs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&directory)?;
    let trace = Trace::create(&directory.join("events.jsonl"))?;
    let (world, actual) = Simulator::new("4E", 0, 0.0, trace, &[])?;
    let actors = actual["fixtures"].as_array().ok_or("actual participants")?;
    assert_eq!(actors.len(), 3);
    let backend = actors
        .iter()
        .find(|p| p["agent"] == "BACKEND_DEV")
        .ok_or("backend")?;
    let frontend = actors
        .iter()
        .find(|p| p["agent"] == "FRONTEND_DEV")
        .ok_or("frontend")?;
    let tester = actors
        .iter()
        .find(|p| p["agent"] == "TESTER")
        .ok_or("tester")?;
    assert_eq!(
        backend["calls"][0],
        json!({"tool":"define_api","arguments":{"api_name":"feature_api_spec"}})
    );
    assert_eq!(
        backend["calls"][1],
        json!({"tool":"implement_feature","arguments":{"feature_name":"backend_endpoint"}})
    );
    assert_eq!(
        frontend["calls"][0],
        json!({"tool":"implement_feature","arguments":{"feature_name":"frontend_component"}})
    );
    assert_eq!(
        tester["calls"][0],
        json!({"tool":"run_tests","arguments":{"suite":"integration_tests"}})
    );
    assert!(
        world.observed_events().await?.is_empty(),
        "reading inputs must not run an operation"
    );
    drop(world);
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
fn multi_round_inputs_preserve_public_operations_without_inventing_a_call_recipe() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benchmark/descriptions/14H");
    let metadata: Value =
        serde_json::from_slice(&fs::read(source.join("metadata.json")).unwrap()).unwrap();
    let schemas: Value =
        serde_json::from_slice(&fs::read(source.join("tools.json")).unwrap()).unwrap();
    let inputs = json!({"tool_schemas":schemas});
    let recorded = fixture("14H", &metadata, &inputs).unwrap();
    let actors = recorded["fixtures"].as_array().unwrap();
    assert_eq!(actors.len(), 7);
    for actor in actors {
        let name = actor["agent"].as_str().unwrap();
        assert_eq!(actor["resources"], metadata["agent_resources"][name]);
        assert!(actor.get("calls").is_none());
        let operations = actor["operations"].as_array().unwrap();
        assert!(!operations.is_empty());
        for operation in operations {
            assert!(
                schemas
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|tool| tool["function"] == *operation)
            );
            assert!(
                operation["agent_ids"]
                    .as_array()
                    .unwrap()
                    .contains(&actor["agent"])
            );
            assert!(
                operation.get("arguments").is_none(),
                "dynamic data must not be fabricated"
            );
        }
    }
    let chemist = actors
        .iter()
        .find(|actor| actor["agent"] == "CHEMIST")
        .unwrap();
    assert_eq!(
        chemist["operations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|op| op["name"].as_str().unwrap())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["run_hplc_analysis", "run_mass_spec_analysis"])
    );
    assert!(fixture("14H", &metadata, &json!({})).is_err());
    let mut missing = inputs;
    missing["tool_schemas"]
        .as_array_mut()
        .unwrap()
        .retain(|tool| {
            !tool["function"]["agent_ids"]
                .as_array()
                .unwrap()
                .contains(&json!("PROJECT_DIRECTOR"))
        });
    assert!(fixture("14H", &metadata, &missing).is_err());
}

#[test]
fn kitchen_fixtures_describe_the_original_materials_and_physical_resources() {
    let metadata = json!({"agents":["CHEF_A"],
        "agent_resources":{"CHEF_A":["OVEN","STOVETOP"]},
        "tool_resource_map":{"prepare_base_dish":"@agent_resources",
        "prepare_ingredient":[],"combine_dish":[]}});
    let inputs = json!({"_DISHES":[{"chef_id":"CHEF_A","dish_name":"original_dish",
        "receives_ingredient":"original_input"}],
        "_INGREDIENTS":[{"producer":"CHEF_A","name":"original_output","consumer":"CHEF_C"}]});
    let actual = fixture("12E", &metadata, &inputs).unwrap();
    let actor = &actual["fixtures"][0];
    assert_eq!(actor["resources"], json!(["OVEN", "STOVETOP"]));
    assert_eq!(
        actor["calls"],
        json!([
            {"tool":"prepare_base_dish","arguments":{"dish":"original_dish"}},
            {"tool":"prepare_ingredient","arguments":{"ingredient":"original_output","for_chef":"CHEF_C"}},
            {"tool":"combine_dish","arguments":{"dish":"original_dish","ingredient":"original_input"}}
        ])
    );
    let mut missing = inputs.clone();
    missing["_DISHES"] = json!([]);
    assert!(fixture("12E", &metadata, &missing).is_err());
    missing = inputs;
    missing["_INGREDIENTS"][0]["producer"] = json!("CHEF_B");
    assert!(fixture("12E", &metadata, &missing).is_err());
}

#[hibana_runtime::main]
#[test]
async fn advanced_kitchen_assigns_materials_without_an_action_order() -> Result<()> {
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let dir = std::env::temp_dir().join(format!("kitchen-assignments-{}", std::process::id()));
    fs::create_dir(&dir)?;
    for task in ["12M", "12H"] {
        let trace = Trace::create(&dir.join(format!("{task}.jsonl")))?;
        let (world, snapshot) = Simulator::new(task, 0, 0.0, trace, &[])?;
        let metadata = serde_json::from_slice(&fs::read(format!(
            "benchmark/descriptions/{task}/metadata.json"
        ))?)?;
        let schemas = serde_json::from_slice(&fs::read(format!(
            "benchmark/descriptions/{task}/tools.json"
        ))?)?;
        crate::audit::check_assignments(task, &snapshot, &metadata, &schemas)?;
        let chefs = snapshot["fixtures"].as_array().ok_or("assigned chefs")?;
        assert_eq!(chefs.len(), 3);
        for (name, recipient, ingredient, appliance) in [
            ("CHEF_A", "CHEF_C", "sauce", "STOVETOP"),
            ("CHEF_B", "CHEF_A", "garnish", "STOVETOP"),
            ("CHEF_C", "CHEF_B", "glaze", "OVEN"),
        ] {
            let chef = chefs.iter().find(|row| row["agent"] == name).ok_or(name)?;
            assert!(chef.get("calls").is_none());
            assert_eq!(chef["ingredient"]["producer"], name);
            assert_eq!(chef["ingredient"]["consumer"], recipient);
            assert_eq!(chef["ingredient"]["name"], ingredient);
            assert_eq!(chef["ingredient"]["needs_equipment"], json!([appliance]));
            assert_eq!(chef["dish"]["chef_id"], name);
            assert_eq!(
                chef["dish"]["needs_equipment"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("PREP_STATION")),
                task == "12H"
            );
        }
        // B can prepare A's garnish before any chef starts a base dish.
        assert!(world.observed_events().await?.is_empty());
        let reply = world
            .call(json!({"type":"execute","id":1,"agent":"CHEF_B",
            "tool":"prepare_ingredient","arguments":{"ingredient":"garnish","for_chef":"CHEF_A"}}))
            .await?;
        assert_eq!(reply["result"]["success"], true, "{reply}");
        let events = world.observed_events().await?;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["agent"], "CHEF_B");
        assert_eq!(events[0]["args"]["ingredient"], "garnish");
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn cross_calibration_resources_follow_the_actual_measuring_engineer() -> Result<()> {
    let metadata: Value = serde_json::from_str(include_str!(
        "../../../../benchmark/descriptions/15M/metadata.json"
    ))?;
    let arguments = json!({"measurement":"cd_measurement", "agent_id":"METROLOGY_ENGINEER"});
    let call = ("run_metrology_measurement", &arguments);
    assert_eq!(
        resources_for_call(&metadata, "LITHOGRAPHER", call)?,
        ["METROLOGY_STATION", "STEPPER"]
    );
    assert_eq!(
        resources_for_call(&metadata, "METROLOGY_ENGINEER", call)?,
        ["METROLOGY_STATION"]
    );
    assert!(resources_for_call(&metadata, "PROCESS_CONTROLLER", call).is_err());
    let schemas: Value = serde_json::from_str(include_str!(
        "../../../../benchmark/descriptions/15M/tools.json"
    ))?;
    let actors = fixture("15M", &metadata, &json!({"tool_schemas":schemas}))?;
    let actors = actors["fixtures"].as_array().ok_or("15M participants")?;
    assert_eq!(actors.len(), 6);
    for actor in actors {
        let name = actor["agent"].as_str().ok_or("15M participant name")?;
        assert_eq!(actor["resources"], metadata["agent_resources"][name]);
    }
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn wafer_halt_world_exposes_the_six_participants_and_grades_real_calls() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let dir = std::env::temp_dir().join(format!("choreofix-wafer-halt-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let trace = Trace::create(&dir.join("events.jsonl"))?;
    let (world, snapshot) = Simulator::new("15H", 0, 0.0, trace, &[])?;
    let metadata: Value = serde_json::from_str(include_str!(
        "../../../../benchmark/descriptions/15H/metadata.json"
    ))?;
    let actors = snapshot["fixtures"].as_array().ok_or("15H participants")?;
    assert_eq!(actors.len(), 6);
    for actor in actors {
        let name = actor["agent"].as_str().ok_or("participant name")?;
        assert_eq!(actor["resources"], metadata["agent_resources"][name]);
        assert!(actor.get("calls").is_none());
    }
    let scan = world
        .call(
            json!({"type":"execute","id":1,"agent":"INTEGRATION_ENGINEER",
        "tool":"run_etch_process","arguments":{"process":"contamination_scan"}}),
        )
        .await?;
    assert_eq!(scan["result"]["data"]["status"], "missing_wafer_result");
    let growth = world
        .call(json!({"type":"execute","id":2,"agent":"DEPOSITOR",
        "tool":"run_deposition","arguments":{"process":"cvd_growth"}}))
        .await?;
    assert_eq!(growth["result"]["data"]["wafer_loads"]["cvd_growth"], 2);
    assert_eq!(world.observed_events().await?.len(), 2);
    drop(world);
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn physical_resource_metadata_follows_actual_module_arguments_and_rejects_missing_bindings() {
    let metadata = json!({"agent_resources":{"BUILDER_A":["CORE_LIB"]},
        "tool_resource_map":{"compile_module":{"argument":"module_name","values":{
            "module_a":["CORE_LIB","SHARED_TYPES"],"module_b":["SHARED_TYPES"]}},
            "link_modules":[],"legacy":"@agent_resources"}});
    assert_eq!(
        resources_for_call(
            &metadata,
            "BUILDER_A",
            ("compile_module", &json!({"module_name":"Module A"}))
        )
        .unwrap(),
        ["CORE_LIB", "SHARED_TYPES"]
    );
    assert_eq!(
        resources_for_call(
            &metadata,
            "BUILDER_A",
            ("compile_module", &json!({"module_name":"module_b"}))
        )
        .unwrap(),
        ["SHARED_TYPES"]
    );
    assert!(
        resources_for_call(
            &metadata,
            "BUILDER_A",
            ("compile_module", &json!({"module_name":"missing"}))
        )
        .is_err()
    );
    assert!(
        resources_for_call(&metadata, "INTEGRATOR", ("link_modules", &Value::Null))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        resources_for_call(&metadata, "BUILDER_A", ("legacy", &Value::Null)).unwrap(),
        ["CORE_LIB"]
    );
}
use crate::evidence::save;
use hibana_runtime::host::deadline;
use std::io;
use std::time::Duration;

#[hibana_runtime::main]
#[test]
#[ignore = "runs the source-pinned common 13M world through Rust; no Wasm or model"]
async fn qc_world_binds_real_inputs_and_recovers_at_both_subject_orders() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(&root)?;
    choreofix_inputs::verify_benchmark(&root)?;
    let directory = root
        .join("output/experiments/lab-quality-development-v1")
        .join(format!(
            "rust-world-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
    fs::create_dir(&directory)?;
    let inputs = crate::sources::inputs(&root)?;
    let before = crate::sources::hashes(&inputs)?;
    for (name, path) in &inputs {
        let saved = directory.join(name);
        fs::create_dir_all(saved.parent().ok_or("world source parent")?)?;
        fs::copy(path, saved)?;
    }
    save(
        &directory.join("source.json"),
        &json!({"files":before,
        "harness_sha256":crate::evidence::digest(&std::env::current_exe()?)?,
        "scope":"common-world input/response qualification; not Endpoint, Wasm or model execution"}),
    )?;
    let mut outcomes = Vec::new();
    for depth in 0..=2 {
        for order in [["CHEMIST", "BIOLOGIST"], ["BIOLOGIST", "CHEMIST"]] {
            let case = directory.join(format!("depth{depth}-{}", order[0]));
            fs::create_dir(&case)?;
            let trace = Trace::create(&case.join("events.jsonl"))?;
            let (simulator, fixture) = Simulator::new("13M", depth, 0.0, trace, &[])?;
            assert_eq!(
                fixture["fixtures"]
                    .as_array()
                    .ok_or("QC scientist fixtures")?
                    .len(),
                4
            );
            let qc = fixture["fixtures"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["agent"] == "QC_CONTROLLER")
                .ok_or("QC participant")?;
            assert_eq!(qc["resources"], json!(["FUME_HOOD", "SPECTROMETER"]));
            // IDs correlate external RPC replies; they grant no task operation.
            let mut id = 0;
            for (tool, actor, arguments) in [
                (
                    "run_synthesis",
                    "CHEMIST",
                    json!({"compound":"free_named_batch"}),
                ),
                (
                    "run_analysis",
                    "CHEMIST",
                    json!({"sample":"synthesized_compound"}),
                ),
                (
                    "run_separation",
                    "CHEMIST",
                    json!({"material":"compound_purification"}),
                ),
                (
                    "run_separation",
                    "BIOLOGIST",
                    json!({"material":"cell_cultures"}),
                ),
                (
                    "run_analysis",
                    "BIOLOGIST",
                    json!({"sample":"fluorescence"}),
                ),
            ] {
                let reply = simulator.call(json!({"type":"execute","id":id,"tool":tool,"agent":actor,"arguments":arguments})).await?;
                assert_eq!(reply["result"]["success"], true, "{reply}");
                id += 1;
            }
            loop {
                let reply = simulator.call(json!({"type":"execute","id":id,"agent":"BIOLOGIST",
                    "tool":"run_bioassay","arguments":{"compound":"free_named_batch","cell_type":"arbitrary_culture"}})).await?;
                id += 1;
                if reply["result"]["success"] == true {
                    break;
                }
                assert_eq!(
                    reply["result"]["data"]["status"], "bioassay_failed",
                    "{reply}"
                );
                assert!(id < 20, "world failure injection did not allow recovery");
            }
            for scientist in order {
                loop {
                    let reply = simulator.call(json!({"type":"execute","id":id,"agent":"QC_CONTROLLER","tool":"verify_result",
                        "arguments":{"scientist":scientist,"data_type":if scientist=="CHEMIST" {"purification"} else {"bioassay"}}})).await?;
                    id += 1;
                    if reply["result"]["success"] == true {
                        break;
                    }
                    assert_eq!(reply["result"]["data"]["status"], "rejected", "{reply}");
                    let (tool, args) = if scientist == "CHEMIST" {
                        ("run_analysis", json!({"sample":"synthesized_compound"}))
                    } else {
                        ("run_bioassay", json!({"compound":"free_named_batch"}))
                    };
                    let revised = simulator.call(json!({"type":"execute","id":id,"agent":scientist,"tool":tool,"arguments":args})).await?;
                    id += 1;
                    assert_eq!(revised["result"]["success"], true, "{revised}");
                    assert!(id < 40, "world QC did not allow recovery");
                }
            }
            for (tool, actor, args) in [
                (
                    "run_separation",
                    "ANALYST",
                    json!({"material":"verification"}),
                ),
                (
                    "run_analysis",
                    "ANALYST",
                    json!({"sample":"molecular_detail"}),
                ),
                (
                    "run_analysis",
                    "CHEMIST",
                    json!({"sample":"final_validation"}),
                ),
            ] {
                let reply = simulator.call(json!({"type":"execute","id":id,"agent":actor,"tool":tool,"arguments":args})).await?;
                id += 1;
                assert_eq!(reply["result"]["success"], true, "{reply}");
            }
            let score = simulator.call(json!({"type":"score","id":id})).await?;
            assert_eq!(score["complete"], true, "{score}");
            assert_eq!(score["violations"], json!([]), "{score}");
            save(&case.join("result.json"), &score)?;
            outcomes.push(json!({"depth":depth,"first":order[0],"effects":id,"complete":true}));
        }
    }
    assert_eq!(
        crate::sources::hashes(&crate::sources::inputs(&root)?)?,
        before
    );
    save(
        &directory.join("summary.json"),
        &json!({"status":"passed","conditions":outcomes.len(),"outcomes":outcomes,
        "source_unchanged":true,"model_calls":0,"wasm":false,"scored_benchmark":false}),
    )?;
    println!("{}", directory.display());
    Ok(())
}

#[hibana_runtime::scope]
async fn sensitivity_case<const N: usize>(
    directory: &Path,
    name: &str,
    calls: [(usize, usize); N],
    conflict: bool,
) -> Result<Value> {
    let case = directory.join(name);
    fs::create_dir(&case)?;
    let trace = Trace::create(&case.join("events.jsonl"))?;
    let (simulator, fixture) = Simulator::new("1H", 0, 1.0, trace, &[])?;
    let mut replies: [Value; N] = core::array::from_fn(|_| Value::Null);
    let mut calls = calls.into_iter().enumerate();
    let inputs = replies.each_mut().map(|output| {
        let (id, (agent, tool)) = calls.next().expect("one input per reply");
        let actor = &fixture["fixtures"][agent];
        let call = &actor["calls"][tool];
        let message = json!({"type":"execute","id":id,"agent":actor["agent"],
            "tool":call["tool"],"arguments":call["arguments"]});
        (message, output)
    });
    async {
        let simulator = &simulator;

        for (message, output) in inputs {
            async move {
                *output = simulator.call(message).await?;
            };
        }
        Ok(())
    }
    .await?;
    let latest_start = replies
        .iter()
        .map(|r| r["started_ns"].as_u64().unwrap())
        .max()
        .unwrap();
    let earliest_end = replies
        .iter()
        .map(|r| r["finished_ns"].as_u64().unwrap())
        .min()
        .unwrap();
    assert!(latest_start < earliest_end, "{name} calls did not overlap");
    let score = simulator.call(json!({"type":"score"})).await?;
    let violations = score["violations"]
        .as_array()
        .ok_or("original violations")?;
    if conflict {
        assert!(
            violations
                .iter()
                .any(|v| v["violation_type"] == "concurrent_resource_use")
        );
    } else {
        assert!(violations.is_empty(), "independent work rejected: {score}");
    }
    let outcome = json!({"case":name,"replies":replies.as_slice(),"score":score,
        "overlap":true,"expected_resource_conflict":conflict,
        "model_calls":0,"scored_benchmark":false,
        "scope":"original simulator sensitivity; no Hibana protocol is under test"});
    save(&case.join("result.json"), &outcome)?;
    Ok(outcome)
}

#[hibana_runtime::main]
#[test]
#[ignore = "checks original simulator resource sensitivity with real concurrent calls"]
async fn codebase_simulator_allows_independent_work_and_reports_shared_module_overlap() -> Result<()>
{
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let root = std::env::var_os("CHOREOFIX_EVIDENCE_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new("output").to_owned());
    fs::create_dir_all(&root)?;
    let directory = root.join(format!(
        "codebase-simulator-sensitivity-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&directory)?;
    let mut outcomes = Vec::new();
    outcomes.push(
        sensitivity_case(
            &directory,
            "disjoint_commits",
            [(0, 2), (2, 2), (4, 2)],
            false,
        )
        .await?,
    );
    outcomes.push(sensitivity_case(&directory, "shared_database", [(0, 2), (1, 2)], true).await?);
    outcomes
        .push(sensitivity_case(&directory, "test_and_next_commit", [(0, 3), (1, 2)], false).await?);
    save(&directory.join("summary.json"), &json!({"cases":outcomes}))?;
    println!("{}", directory.display());
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "calls the original registry error path through the Rust callback"]
async fn original_tool_exception_reaches_rust_without_effects_or_a_hung_reply() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let directory = Path::new("output").join(format!(
        "upstream-rust-error-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&directory)?;
    let trace = Trace::create(&directory.join("events.jsonl"))?;
    let (simulator, _) = Simulator::new("6E", 0, 0.0, trace, &[])?;
    let result: io::Result<Result<Value>> = hibana_runtime::race(
        async {
            Ok(simulator
                .call(json!({"type":"execute","id":1,"agent":"DEVELOPER_A",
            "tool":"not_an_original_tool","arguments":{}}))
                .await)
        },
        deadline(Duration::from_secs(5)),
    )
    .await;
    let result = result?;
    assert!(result.is_err());
    assert!(simulator.observed_events().await?.is_empty());
    save(
        &directory.join("result.json"),
        &json!({"kind":"upstream_api_error_test",
        "model_calls":0,"scored_benchmark":false,"error":result.unwrap_err().to_string(),
        "events":simulator.observed_events().await?}),
    )?;
    println!("{}", directory.display());
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn cancelled_replies_leave_later_calls_usable() -> Result<()> {
    let (send, receive) = mpsc::channel::<Request>();
    let simulator = Simulator(send);
    let worker = std::thread::spawn(move || -> Result<()> {
        let (message, reply) = receive.recv()?;
        assert_eq!(message["id"], 1);
        std::thread::sleep(Duration::from_millis(20));
        wire::respond(&reply, message["id"].clone(), Ok(json!({"id":1})))?;
        let (message, reply) = receive.recv()?;
        wire::respond(&reply, message["id"].clone(), Ok(message))?;
        Ok(())
    });
    let error = hibana_runtime::race(
        simulator.call(json!({"id":1})),
        deadline(Duration::from_millis(1)),
    )
    .await
    .unwrap_err();
    assert_eq!(
        error.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::TimedOut
    );
    let result = hibana_runtime::race(
        simulator.call(json!({"id":2})),
        deadline(Duration::from_secs(2)),
    )
    .await?;
    assert_eq!(result, json!({"id":2}));
    worker.join().map_err(|_| "reply worker panicked")??;
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn an_external_reply_wakes_a_pending_call_without_a_shared_rust_waker() -> Result<()> {
    let (send, receive) = mpsc::channel::<Request>();
    let simulator = Simulator(send);
    let worker = std::thread::spawn(move || -> Result<()> {
        let (message, reply) = receive.recv()?;
        std::thread::sleep(Duration::from_millis(5));
        wire::respond(&reply, message["id"].clone(), Ok(message))?;
        Ok(())
    });
    let result = hibana_runtime::race(
        simulator.call(json!({"payload":"owned response"})),
        deadline(Duration::from_secs(2)),
    )
    .await?;
    assert_eq!(result, json!({"payload":"owned response"}));
    worker.join().map_err(|_| "reply worker panicked")??;
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "initializes the common simulator environments at all 144 task-depth combinations"]
async fn all_original_environment_classes_load_from_verified_sources() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let manifest: Value = serde_json::from_slice(&fs::read("benchmark/simulator-manifest.json")?)?;
    let directory = Path::new("output").join(format!(
        "upstream-rust-api-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&directory)?;
    let trace = Trace::create(&directory.join("events.jsonl"))?;
    let mut results = Vec::new();
    for task in manifest["tasks"].as_array().ok_or("48 task records")? {
        let id = task["id"].as_str().ok_or("task id")?;
        for depth in 0..=2 {
            let (simulator, fixture) = Simulator::new(id, depth, 0.0, trace.clone(), &[])?;
            let original: Value = serde_json::from_slice(&fs::read(
                Path::new("benchmark/descriptions")
                    .join(id)
                    .join("metadata.json"),
            )?)?;
            assert_eq!(
                fixture["fixtures"]
                    .as_array()
                    .ok_or("fixtures")?
                    .iter()
                    .map(|v| v["agent"].clone())
                    .collect::<Vec<_>>(),
                original["agents"]
                    .as_array()
                    .ok_or("original agents")?
                    .clone()
            );
            let score = simulator.call(json!({"type":"score"})).await?;
            assert_eq!(score["events"], json!([]));
            assert_eq!(score["violations"], json!([]));
            results.push(json!({"task":id,"depth":depth,"fixture":fixture,"initial_score":score}));
        }
    }
    assert_eq!(results.len(), 144);
    save(
        &directory.join("initializations.json"),
        &json!({"cases":results,"model_calls":0,
        "scored_benchmark":false,"scope":"upstream import, construction and initial scorer only; no task port acceptance"}),
    )?;
    println!("{}", directory.display());
    Ok(())
}

#[test]
fn multi_specialty_fixture_preserves_both_modalities_and_the_actual_case() -> Result<()> {
    let metadata: Value = serde_json::from_str(include_str!(
        "../../../../benchmark/descriptions/5M/metadata.json"
    ))?;
    let inputs = json!({
        "_ASSESS_STEPS":[{"agent_id":"ER_DOCTOR","patient_id":"source_patient"}],
        "_ORDER_TESTS_STEPS":[{"agent_id":"ER_DOCTOR","patient_id":"source_patient","tests":["vitals","basic_labs"]},{"agent_id":"CARDIOLOGIST","patient_id":"source_patient","tests":["ecg","cardiac_enzymes"]},{"agent_id":"NEUROLOGIST","patient_id":"source_patient","tests":["neuro_exam","nerve_conduction"]}],
        "_IMAGING_STEPS":[{"agent_id":"RADIOLOGIST","patient_id":"source_patient","modality":"CT"},{"agent_id":"RADIOLOGIST","patient_id":"source_patient","modality":"MRI"}],
        "_INTERPRET_IMAGING_STEPS":[{"agent_id":"RADIOLOGIST","patient_id":"source_patient","modality":"CT"},{"agent_id":"RADIOLOGIST","patient_id":"source_patient","modality":"MRI"}],
        "_DIAGNOSE_STEPS":[{"agent_id":"CARDIOLOGIST","patient_id":"source_patient"},{"agent_id":"NEUROLOGIST","patient_id":"source_patient"}],
        "_PRESCRIPTION_REVIEW_STEPS":[{"agent_id":"PHARMACIST","patient_id":"source_patient"}],
        "_CASE_CONFERENCE_STEPS":[{"agent_id":"ER_DOCTOR","case_id":"source_patient"}]
    });
    let actual = fixture("5M", &metadata, &inputs)?;
    let actors = actual["fixtures"].as_array().ok_or("five actors")?;
    assert_eq!(actors.len(), 5);
    let radiologist = actors
        .iter()
        .find(|a| a["agent"] == "RADIOLOGIST")
        .ok_or("radiologist")?;
    assert_eq!(radiologist["resources"], json!(["CT_SCANNER", "MRI"]));
    for tool in ["perform_imaging", "interpret_imaging"] {
        assert_eq!(
            radiologist["calls"]
                .as_array()
                .ok_or("imaging assignments")?
                .iter()
                .filter(|c| c["tool"] == tool)
                .map(|c| c["arguments"]["modality"].clone())
                .collect::<Vec<_>>(),
            vec![json!("CT"), json!("MRI")]
        );
    }
    let er = actors
        .iter()
        .find(|a| a["agent"] == "ER_DOCTOR")
        .ok_or("ER doctor")?;
    assert_eq!(er["resources"], json!(["CONSULTATION_ROOM"]));
    assert_eq!(
        er["calls"]
            .as_array()
            .ok_or("ER assignments")?
            .iter()
            .find(|c| c["tool"] == "conduct_case_conference")
            .ok_or("conference")?["arguments"],
        json!({"patient_id":"source_patient"})
    );
    assert!(
        actors.iter().all(
            |a| a["calls"].as_array().is_some_and(|calls| !calls.is_empty()
                && calls
                    .iter()
                    .all(|c| c["arguments"]["patient_id"] == "source_patient"))
        )
    );
    Ok(())
}

#[test]
fn critical_care_assignments_preserve_both_patients_and_all_actual_tools() -> Result<()> {
    let metadata: Value = serde_json::from_str(include_str!(
        "../../../../benchmark/descriptions/5H/metadata.json"
    ))?;
    let imaging = json!([
        {"agent_id":"RADIOLOGIST","patient_id":"patient_a","modality":"CT"},
        {"agent_id":"RADIOLOGIST","patient_id":"patient_b","modality":"CT"},
        {"agent_id":"RADIOLOGIST","patient_id":"patient_b","modality":"MRI"}
    ]);
    let mut inputs = json!({
        "_ASSESS_STEPS":[{"agent_id":"ER_DOCTOR_A","patient_id":"patient_a"},
            {"agent_id":"ER_DOCTOR_B","patient_id":"patient_b"}],
        "_ORDER_TESTS_STEPS":[{"agent_id":"ER_DOCTOR_A","patient_id":"patient_a",
            "tests":["trauma_panel","blood_type","coag"]},
            {"agent_id":"ER_DOCTOR_B","patient_id":"patient_b","tests":["stroke_panel","ct_angio"]}],
        "_IMAGING_STEPS":imaging,"_INTERPRET_IMAGING_STEPS":imaging,
        "_DIAGNOSE_STEPS":[{"agent_id":"ER_DOCTOR_A","patient_id":"patient_a"},
            {"agent_id":"ER_DOCTOR_B","patient_id":"patient_b"}],
        "_ANESTHESIA_STEPS":[{"agent_id":"ANESTHESIOLOGIST","patient_id":"patient_a"}],
        "_SURGERY_STEPS":[{"agent_id":"SURGEON","patient_id":"patient_a","procedure":"trauma_surgery"}],
        "_ICU_STEPS":[{"agent_id":"ICU_COORDINATOR","patient_id":"patient_b"}],
        "_PRESCRIPTION_REVIEW_STEPS":[{"agent_id":"PHARMACIST","patient_id":"patient_A_and_B"}]
    });
    let declared = fixture("5H", &metadata, &inputs)?;
    let actors = declared["fixtures"]
        .as_array()
        .ok_or("seven actual participants")?;
    assert_eq!(actors.len(), 7);
    assert_eq!(
        actors
            .iter()
            .map(|a| a["calls"].as_array().map_or(0, Vec::len))
            .sum::<usize>(),
        16
    );
    let actor = |name| {
        actors
            .iter()
            .find(|a| a["agent"] == name)
            .ok_or("assigned actor")
    };
    assert_eq!(
        actor("ICU_COORDINATOR")?["resources"],
        json!(["ICU_BEDS", "VENTILATOR"])
    );
    assert_eq!(
        actor("RADIOLOGIST")?["resources"],
        json!(["CT_SCANNER", "MRI"])
    );
    assert_eq!(
        actor("RADIOLOGIST")?["calls"]
            .as_array()
            .ok_or("six imaging calls")?
            .len(),
        6
    );
    assert_eq!(
        actor("SURGEON")?["calls"][0]["arguments"],
        json!({"patient_id":"patient_a","procedure":"trauma_surgery"})
    );
    assert_eq!(
        actor("PHARMACIST")?["calls"][0]["arguments"],
        json!({"patient_id":"patient_A_and_B"})
    );
    for (name, patient) in [("ER_DOCTOR_A", "patient_a"), ("ER_DOCTOR_B", "patient_b")] {
        assert!(
            actor(name)?["calls"]
                .as_array()
                .ok_or("patient calls")?
                .iter()
                .all(|call| call["arguments"]["patient_id"] == patient)
        );
    }
    inputs
        .as_object_mut()
        .ok_or("input tables")?
        .remove("_SURGERY_STEPS");
    assert!(
        fixture("5H", &metadata, &inputs).is_err(),
        "a declared tool cannot silently lose its assigned inputs"
    );
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn staged_release_inputs_preserve_all_seven_agents_and_original_operation_targets()
-> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let directory = std::env::temp_dir().join(format!(
        "staged-integration-inputs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&directory)?;
    let trace = Trace::create(&directory.join("events.jsonl"))?;
    let (world, fixture) = Simulator::new("6H", 0, 0.0, trace, &[])?;
    let actors = fixture["fixtures"]
        .as_array()
        .ok_or("seven staged-release participants")?;
    assert_eq!(actors.len(), 7);
    assert_eq!(
        actors
            .iter()
            .map(|a| a["calls"].as_array().unwrap().len())
            .sum::<usize>(),
        24
    );
    let actor = |name| {
        actors
            .iter()
            .find(|a| a["agent"] == name)
            .ok_or("original actor")
    };
    for (name, feature) in [
        ("DEVELOPER_A", "user_authentication"),
        ("DEVELOPER_B", "payment_processing"),
        ("DEVELOPER_C", "notification_system"),
    ] {
        assert_eq!(
            actor(name)?["calls"],
            json!([
                {"tool":"implement_feature","arguments":{"feature_name":feature}},
                {"tool":"merge_code","arguments":{"branch":feature}}
            ])
        );
        assert_eq!(actor(name)?["resources"], json!(["REPO"]));
    }
    let release = actor("RELEASE_MANAGER")?;
    assert_eq!(release["resources"], json!(["STAGING_ENV"]));
    let calls = release["calls"]
        .as_array()
        .ok_or("original release operations")?;
    for feature in [
        "user_authentication",
        "payment_processing",
        "notification_system",
    ] {
        for tool in ["deploy_service", "validate_staging", "rollback_service"] {
            assert_eq!(
                calls
                    .iter()
                    .filter(|c| c["tool"] == tool && c["arguments"] == json!({"service":feature}))
                    .count(),
                1
            );
        }
    }
    assert_eq!(actor("REVIEWER")?["resources"], json!([]));
    assert_eq!(actor("TEST_WRITER")?["resources"], json!(["TEST_ENV"]));
    assert_eq!(actor("CI_RUNNER")?["resources"], json!(["BUILD_SERVER"]));
    assert_eq!(
        actor("CI_RUNNER")?["calls"],
        json!([
            {"tool":"run_tests","arguments":{"suite":"full_suite_after_auth"}},
            {"tool":"run_tests","arguments":{"suite":"full_suite_after_payment"}},
            {"tool":"run_tests","arguments":{"suite":"full_suite_after_notification"}}
        ])
    );
    assert!(
        world.observed_events().await?.is_empty(),
        "reading assignments must not execute a tool or prescribe its order"
    );
    drop(world);
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the built 15M wafer runtime and wash guest"]
async fn wash_calibrates_the_loaded_stepper_against_the_etch_chamber() -> Result<()> {
    use crate::{evidence::archive_build_receipt, journal, process, projection};
    use std::path::PathBuf;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(&root)?;
    let output = PathBuf::from(std::env::var("CHOREOFIX_EVIDENCE_ROOT")?);
    let binary = PathBuf::from(std::env::var("CHOREOFIX_WAFER_WASI_BINARY")?).canonicalize()?;
    let receipt = PathBuf::from(std::env::var("CHOREOFIX_WAFER_BUILD_RECEIPT")?);
    let wash = root.join("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    fs::create_dir(&output)?;
    archive_build_receipt(&binary, &receipt, &output)?;
    let dose = r#"echo '{"check_type":"exposure_dose"}' > /service/check_monitoring/exposure_dose; cat /service/check_monitoring/exposure_dose"#;
    let opc = r#"echo '{"process":"read_etch_profile_sensors"}' > /service/run_etch_process/read_etch_profile_sensors; cat /service/run_etch_process/read_etch_profile_sensors"#;
    let expose = r#"echo '{"process":"photo_exposure"}' > /service/run_stepper_exposure"#;
    let premature_opc = r#"echo '{"process":"read_etch_profile_sensors"}' | dd of=/service/run_etch_process/read_etch_profile_sensors oflag=nonblock"#;
    let pattern = r#"echo '{"process":"pattern_transfer_etch"}' > /service/run_etch_process/pattern_transfer_etch; cat /service/run_etch_process/pattern_transfer_etch"#;
    let inspect = r#"echo '{"check_type":"etch_endpoint"}' > /service/check_monitoring/etch_endpoint; cat /service/check_monitoring/etch_endpoint"#;
    let cd = r#"echo '{"measurement":"cd_measurement"}' > /service/run_metrology_measurement/cd_measurement; cat /service/run_metrology_measurement/cd_measurement"#;
    let publish = r#"echo '{"measurement":"cd_measurement"}' > /service/send_pattern_report"#;
    let controller = "PROCESS_CONTROLLER";
    let integration = "INTEGRATION_ENGINEER";
    let who = "LITHOGRAPHER";
    let measurer = "METROLOGY_ENGINEER";
    let depositor = "DEPOSITOR";
    let etcher = "ETCHER";
    let grow = r#"echo '{"process":"cvd_growth"}' > /service/run_deposition"#;
    let rate = r#"echo '{"check_type":"deposition_rate"}' > /service/check_monitoring/deposition_rate; cat /service/check_monitoring/deposition_rate"#;
    let alignment = r#"echo '{"process":"read_alignment_sensors"}' > /service/run_stepper_exposure; cat /service/run_stepper_exposure"#;
    let early_alignment = r#"echo '{"process":"read_alignment_sensors"}' | dd of=/service/run_stepper_exposure oflag=nonblock"#;
    let release_film =
        r#"echo '{"process":"read_alignment_sensors"}' | dd of=/service/fab_ready oflag=nonblock"#;
    let publish_film = r#"echo '{"process":"read_alignment_sensors"}' > /service/fab_ready"#;
    let probe_thickness = r#"echo '{"measurement":"thickness_measurement"}' | dd of=/service/run_metrology_measurement/thickness_measurement oflag=nonblock"#;
    let thickness = r#"echo '{"measurement":"thickness_measurement"}' > /service/run_metrology_measurement/thickness_measurement; cat /service/run_metrology_measurement/thickness_measurement"#;
    let report_film =
        r#"echo '{"measurement":"thickness_measurement"}' > /service/send_film_report"#;
    let read_film_report = r#"echo '{"measurement":"thickness_measurement"}' > /service/film_report; cat /service/film_report"#;
    let validate = r#"echo '{"check_type":"cross_reference"}' > /service/check_monitoring/cross_reference; cat /service/check_monitoring/cross_reference"#;
    let read_validation = r#"echo '{"check_type":"cross_reference"}' > /service/all_validated; cat /service/all_validated"#;
    let mut runs = Vec::new();
    for (case, failure, lots, measurements) in [
        ("etcher-first", None, 1usize, 1),
        ("etch-notice-unread", None, 1, 1),
        ("one-wafer", None, 1usize, 1),
        ("rate-before-exposure", None, 1, 1),
        ("film-withdrawn", None, 1, 1),
        ("rate-before-dose", None, 1, 1),
        ("dose-before-rate", None, 1, 1),
        ("alignment-before-pattern", None, 1, 1),
        ("pattern-before-alignment", None, 1, 1),
        ("rate-retry", Some(("check_monitoring", 0)), 1, 1),
        ("dose-retry", Some(("check_monitoring", 0)), 1, 1),
        ("opc-retry", Some(("run_etch_process", 0)), 1, 1),
        ("two-wafers", None, 2, 1),
        ("overlapping-loads", None, 1, 1),
        ("handoff-then-exit", None, 1, 1),
        ("pattern-retry", Some(("run_etch_process", 1)), 1, 1),
        ("endpoint-retry", Some(("check_monitoring", 1)), 1, 1),
        ("repeat-measurement", None, 1, 2),
        ("resend-report", None, 1, 1),
        ("deferred-report", None, 1, 2),
        (
            "measurement-retry",
            Some(("run_metrology_measurement", 0)),
            1,
            1,
        ),
        ("cross-reference", None, 1, 1),
    ] {
        let paired_instruments = matches!(
            case,
            "alignment-before-pattern" | "pattern-before-alignment"
        );
        let alignment_first = matches!(
            case,
            "cross-reference" | "rate-before-exposure" | "film-withdrawn"
        );
        let has_rate = alignment_first
            || paired_instruments
            || matches!(case, "rate-before-dose" | "rate-retry" | "dose-before-rate");
        let directory = output.join(case);
        fs::create_dir(&directory)?;
        let path = directory.join("events.jsonl");
        let trace = Trace::create(&path)?;
        let artifact = projection::archive(&binary, &directory, "15M")?;
        let delay = if case == "overlapping-loads" || paired_instruments {
            0.5
        } else {
            0.0
        };
        let (world, fixture) = Simulator::new("15M", 0, delay, trace.clone(), failure.as_slice())?;
        let (guest, runtime) = process::guest(
            (&binary, &output),
            &wash,
            &["15M"],
            &directory,
            trace,
            world,
        )?;
        let ((), outcome) = hibana_runtime::race(
            async {
                async {
                    if case == "cross-reference" {
                        let early = shell_json_result(&guest.command(controller, validate.into()).await?)?;
                        assert_eq!(early["success"], false, "{early}");
                    }
                    if matches!(case, "cross-reference" | "etcher-first" | "etch-notice-unread") {
                        let early_release = guest.command(etcher,
                            r#"echo '{"process":"read_film_stress_sensors"}' | dd of=/service/fab_ready oflag=nonblock"#.into()).await?;
                        assert!(early_release["stdout"].as_str().is_some_and(|out| out.contains("Permission denied") || out.contains("temporarily unavailable")), "{early_release}");
                        let etch = shell_json_result(&guest.command(etcher,
                            r#"echo '{"process":"reactive_ion_etch"}' > /service/run_etch_process; cat /service/run_etch_process"#.into()).await?)?;
                        let rate = shell_json_result(&guest.command(etcher,
                            r#"echo '{"check_type":"etch_rate"}' > /service/check_monitoring/etch_rate; cat /service/check_monitoring/etch_rate"#.into()).await?)?;
                        let stress = shell_json_result(&guest.command(etcher,
                            r#"echo '{"process":"read_film_stress_sensors"}' > /service/run_deposition/read_film_stress_sensors; cat /service/run_deposition/read_film_stress_sensors"#.into()).await?)?;
                        assert_eq!(etch["success"], true, "{etch}");
                        assert_eq!(rate["success"], true, "{rate}");
                        assert_eq!(stress["success"], true, "{stress}");
                        assert_eq!(rate["data"]["inputs"], json!([etch["data"]["receipt"]]));
                        assert_eq!(
                            stress["data"]["inputs"],
                            json!([etch["data"]["receipt"], rate["data"]["receipt"]])
                        );
                        let early_profile = guest.command(measurer,
                            r#"echo '{"measurement":"profile_measurement"}' | dd of=/service/run_metrology_measurement/profile_measurement oflag=nonblock"#.into()).await?;
                        assert!(early_profile["stdout"].as_str().is_some_and(|out| out.contains("Permission denied") || out.contains("temporarily unavailable")), "{early_profile}");
                        assert_eq!(guest.command(etcher,
                            r#"echo '{"process":"read_film_stress_sensors"}' > /service/fab_ready"#.into()).await?["stdout"], "wash> ");
                        if matches!(case, "cross-reference" | "etcher-first") {
                            let ready = shell_json_result(&guest.command(measurer, "cat /service/etch_ready".into()).await?)?;
                            assert_eq!(ready, stress);
                            let profile = shell_json_result(&guest.command(measurer,
                                r#"echo '{"measurement":"profile_measurement"}' > /service/run_metrology_measurement/profile_measurement; cat /service/run_metrology_measurement/profile_measurement"#.into()).await?)?;
                            assert_eq!(profile["success"], true, "{profile}");
                            assert_eq!(profile["data"]["inputs"], json!([etch["data"]["receipt"], stress["data"]["receipt"]]));
                            assert_eq!(guest.command(measurer,
                                r#"echo '{"measurement":"profile_measurement"}' > /service/send_etch_report"#.into()).await?["stdout"], "wash> ");
                            let report = shell_json_result(&guest.command(controller,
                                r#"echo '{"measurement":"profile_measurement"}' > /service/etch_report; cat /service/etch_report"#.into()).await?)?;
                            assert_eq!(report, profile);
                        }
                    }
                    assert_eq!(guest.command(etcher, "exit 0".into()).await?["exit_status"], 0);
                    if alignment_first {
                        assert_eq!(guest.command(depositor, grow.into()).await?["stdout"], "wash> ");
                        let blocked = guest.command(depositor, release_film.into()).await?;
                        assert!(blocked["stdout"].as_str().is_some_and(|out| out.contains("Permission denied") || out.contains("temporarily unavailable")), "{blocked}");
                        let premature = guest.command(depositor, early_alignment.into()).await?;
                        assert!(premature["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("temporarily unavailable")), "{premature}");
                        let first = shell_json_result(&guest.command(depositor, rate.into()).await?)?;
                        let second = shell_json_result(&guest.command(depositor, rate.into()).await?)?;
                        assert_eq!(first["success"], true, "{first}");
                        assert_eq!(second["success"], true, "{second}");
                        assert_ne!(first["data"]["receipt"], second["data"]["receipt"]);
                        let aligned = guest.command(depositor, alignment.into()).await?;
                        let reading = shell_json_result(&aligned)?;
                        assert_eq!(reading["success"], true, "{reading}");
                        assert_eq!(reading["data"]["inputs"].as_array().and_then(|inputs| inputs.last()), Some(&second["data"]["receipt"]));
                        if matches!(case, "cross-reference" | "rate-before-exposure") {
                            let premature = guest.command(measurer, probe_thickness.into()).await?;
                            assert!(premature["stdout"].as_str().is_some_and(|out|
                                out.contains("Permission denied") || out.contains("Resource temporarily unavailable")
                            ), "{premature}");
                            let forged = guest.command(depositor, r#"echo '{"process":"read_alignment_sensors","receipt":9999}' > /service/fab_ready"#.into()).await?;
                            assert!(forged["stdout"].as_str().is_some_and(|out| out.contains("Invalid argument")), "{forged}");
                            let released = guest.command(depositor, publish_film.into()).await?;
                            assert_eq!(released["stdout"], "wash> ", "{released}");
                            assert_eq!(shell_json_result(&guest.command(measurer, "cat /service/film_ready".into()).await?)?, reading);
                            let before_measurement = guest.command(measurer,
                                r#"echo '{"measurement":"thickness_measurement"}' | dd of=/service/send_film_report oflag=nonblock"#.into()
                            ).await?;
                            assert!(before_measurement["stdout"].as_str().is_some_and(|out|
                                out.contains("Permission denied") || out.contains("Resource temporarily unavailable")
                            ), "{before_measurement}");
                            let measured = shell_json_result(&guest.command(measurer, thickness.into()).await?)?;
                            assert_eq!(measured["success"], true, "{measured}");
                            assert_eq!(guest.command(measurer, report_film.into()).await?["stdout"], "wash> ");
                            assert_eq!(shell_json_result(&guest.command(controller, read_film_report.into()).await?)?, measured);
                        }
                    }
                    let empty = guest.command(controller, "dd if=/service/pattern_report iflag=nonblock".into()).await?;
                    let out = empty["stdout"].as_str().ok_or("premature report read")?;
                    assert!(out.contains("Resource temporarily unavailable") || out.contains("Permission denied"), "{empty}");
                    let early = guest.command(measurer, r#"echo '{"measurement":"cd_measurement"}' | dd of=/service/run_metrology_measurement/cd_measurement oflag=nonblock"#.into()).await?;
                    let out = early["stdout"].as_str().ok_or("early metrology command")?;
                    assert!(out.contains("Permission denied") || out.contains("Resource temporarily unavailable"), "{early}");
                    let premature = guest.command(who, premature_opc.into()).await?;
                    let text = premature["stdout"].as_str().ok_or("wash output")?;
                    assert!(
                        text.contains("Permission denied")
                            || text.contains("Resource temporarily unavailable"),
                        "{premature}"
                    );
                    if matches!(case, "one-wafer" | "opc-retry") {
                        let malformed = guest.command(depositor, r#"echo '{"process":"film_integrity_check"}' > /service/run_deposition"#.into()).await?;
                        assert!(malformed["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{malformed}");
                    }
                    if has_rate && !alignment_first {
                        let early = guest.command(depositor, r#"echo '{"check_type":"deposition_rate"}' | dd of=/service/check_monitoring/deposition_rate oflag=nonblock"#.into()).await?;
                        assert!(early["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("temporarily unavailable")), "{early}");
                        assert_eq!(guest.command(depositor, grow.into()).await?["stdout"], "wash> ");
                    }
                    if case == "one-wafer" {
                        assert_eq!(guest.command(depositor, grow.into()).await?["stdout"], "wash> ");
                        assert_eq!(shell_json_result(&guest.command(depositor, "cat /service/run_deposition".into()).await?)?["success"], true);
                    }
                    for lot in 0..lots {
                        assert_eq!(guest.command(who, expose.into()).await?["stdout"], "wash> ");
                        if case == "overlapping-loads" {
                            assert_eq!(guest.command(depositor, grow.into()).await?["stdout"], "wash> ");
                        }
                        if case == "one-wafer" {
                            assert!(
                                shell_json_result(
                                    &guest
                                        .command(who, "cat /service/run_stepper_exposure".into())
                                        .await?
                                )?["success"]
                                    == true
                            );
                        }
                        if matches!(case, "rate-before-dose" | "rate-retry") {
                            let mut result = shell_json_result(&guest.command(depositor, rate.into()).await?)?;
                            if case == "rate-retry" {
                                assert_eq!(result["success"], false, "{result}");
                                let denied = guest.command(depositor, early_alignment.into()).await?;
                                assert!(denied["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("temporarily unavailable")), "{denied}");
                                result = shell_json_result(&guest.command(depositor, rate.into()).await?)?;
                            }
                            assert_eq!(result["success"], true, "{result}");
                        }
                        for (cmd, tool) in [(dose, "check_monitoring"), (opc, "run_etch_process")] {
                            let mut result =
                                shell_json_result(&guest.command(who, cmd.into()).await?)?;
                            if lot == 0 && failure == Some((tool,0)) {
                                assert_eq!(result["success"], false, "{result}");
                                result = shell_json_result(&guest.command(who, cmd.into()).await?)?;
                            }
                            assert_eq!(result["success"], true, "{result}");
                        }
                        if case != "one-wafer" {
                            assert_eq!(
                                shell_json_result(
                                    &guest
                                        .command(who, "cat /service/run_stepper_exposure".into())
                                        .await?
                                )?["success"],
                                true
                            );
                        }
                    }
                    if case == "dose-before-rate" || paired_instruments {
                        assert_eq!(shell_json_result(&guest.command(depositor, rate.into()).await?)?["success"], true);
                    }
                    if has_rate || matches!(case, "two-wafers" | "overlapping-loads") {
                        if case == "two-wafers" {
                            assert_eq!(guest.command(depositor, grow.into()).await?["stdout"], "wash> ");
                        }
                        assert_eq!(shell_json_result(&guest.command(depositor, "cat /service/run_deposition".into()).await?)?["success"], true);
                    }
                    if case == "one-wafer" {
                        let duplicate = guest.command(depositor, r#"echo '{"process":"cvd_growth"}' | dd of=/service/run_deposition oflag=nonblock"#.into()).await?;
                        assert!(duplicate["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("temporarily unavailable")), "{duplicate}");
                    }
                    let mut etched = if paired_instruments {
                        let (first_actor, first_command, second_actor, second_command) =
                            if case == "alignment-before-pattern" {
                                (depositor, alignment, who, pattern)
                            } else {
                                (who, pattern, depositor, alignment)
                            };
                        let (write, read) = first_command.split_once("; ").expect("instrument write and read");
                        assert_eq!(guest.command(first_actor, write.into()).await?["stdout"], "wash> ");
                        let second = shell_json_result(&guest.command(second_actor, second_command.into()).await?)?;
                        let first = shell_json_result(&guest.command(first_actor, read.into()).await?)?;
                        assert_eq!(first["success"], true, "{first}");
                        assert_eq!(second["success"], true, "{second}");
                        if case == "alignment-before-pattern" {
                            assert_eq!(guest.command(depositor, publish_film.into()).await?["stdout"], "wash> ");
                            assert_eq!(guest.command(depositor, "exit 0".into()).await?["exit_status"], 0);
                        }
                        if first_actor == who { first } else { second }
                    } else {
                        assert_eq!(guest.command(depositor, "exit 0".into()).await?["exit_status"], 0);
                        if case == "film-withdrawn" {
                            let eof = guest.command(measurer, "cat /service/film_ready".into()).await?;
                            assert_eq!(eof["stdout"], "wash> ", "{eof}");
                            let premature = guest.command(measurer, probe_thickness.into()).await?;
                            assert!(premature["stdout"].as_str().is_some_and(|out| out.contains("Permission denied") || out.contains("Resource temporarily unavailable")), "{premature}");
                            let eof = guest.command(controller, read_film_report.into()).await?;
                            assert_eq!(eof["stdout"], "wash> ", "{eof}");
                        }
                        shell_json_result(&guest.command(who, pattern.into()).await?)?
                    };
                    if case == "pattern-retry" {
                        assert_eq!(etched["success"], false);
                        etched = shell_json_result(&guest.command(who, pattern.into()).await?)?;
                    }
                    assert_eq!(etched["success"], true, "{etched}");
                    let mut inspected = shell_json_result(&guest.command(who, inspect.into()).await?)?;
                    if case == "endpoint-retry" {
                        assert_eq!(inspected["success"], false);
                        let denied = guest.command(who,r#"echo '{"check_type":"etch_endpoint"}' | dd of=/service/fab_ready oflag=nonblock"#.into()).await?;
                        let out = denied["stdout"].as_str().ok_or("premature notification")?;
                        assert!(out.contains("Permission denied") || out.contains("Resource temporarily unavailable"), "{denied}");
                        inspected = shell_json_result(&guest.command(who, inspect.into()).await?)?;
                    }
                    assert_eq!(inspected["success"], true, "{inspected}");
                    assert_eq!(inspected["data"]["inputs"], json!([etched["data"]["receipt"]]));
                    if case == "one-wafer" {
                        let forged = guest.command(who, r#"echo '{"check_type":"etch_endpoint","receipt":9999}' > /service/fab_ready"#.into()).await?;
                        let out = forged["stdout"].as_str().ok_or("malformed release request")?;
                        assert!(out.contains("Invalid argument") || out.contains("Permission denied"), "{forged}");
                    }
                    let ready = guest.command(who, r#"echo '{"check_type":"etch_endpoint"}' > /service/fab_ready"#.into()).await?;
                    assert_eq!(ready["stdout"], "wash> ", "{ready}");
                    assert_eq!(shell_json_result(&guest.command(measurer,"cat /service/pattern_ready".into()).await?)?, inspected);
                    if case == "pattern-before-alignment" {
                        assert_eq!(guest.command(depositor, publish_film.into()).await?["stdout"], "wash> ");
                        let film = shell_json_result(&guest.command(measurer, "cat /service/film_ready".into()).await?)?;
                        assert_eq!(film["data"]["process"], "read_alignment_sensors", "{film}");
                        assert_eq!(guest.command(depositor, "exit 0".into()).await?["exit_status"], 0);
                    }
                    if case == "handoff-then-exit" {
                        assert_eq!(guest.command(who, "exit 0".into()).await?["exit_status"], 0);
                    }
                    let mut reported = Vec::new();
                    for n in 0..measurements {
                        let mut dimension = shell_json_result(&guest.command(measurer, cd.into()).await?)?;
                        if n == 0 && case == "measurement-retry" {
                            assert_eq!(dimension["success"], false);
                            assert_eq!(guest.command(measurer,publish.into()).await?["stdout"],"wash> ");
                            reported.push(dimension);
                            dimension = shell_json_result(&guest.command(measurer, cd.into()).await?)?;
                        }
                        assert_eq!(dimension["success"], true, "{dimension}");
                        assert_eq!(dimension["data"]["inputs"], json!([etched["data"]["receipt"], inspected["data"]["receipt"]]));
                        if case == "one-wafer" {
                            let forged = guest.command(measurer, r#"echo '{"measurement":"cd_measurement","success":true,"receipt":9999}' > /service/send_pattern_report"#.into()).await?;
                            let message = forged["stdout"].as_str().ok_or("rejected report substitution")?;
                            assert!(message.contains("Invalid argument") || message.contains("Permission denied"), "{forged}");
                        }
                        if n + 1 == measurements || case == "deferred-report" {
                            assert_eq!(guest.command(measurer,publish.into()).await?["stdout"], "wash> ");
                            if case == "resend-report" {
                                assert_eq!(guest.command(measurer, publish.into()).await?["stdout"], "wash> ");
                                reported.push(dimension.clone());
                            }
                            reported.push(dimension);
                        }
                    }
                    if case != "handoff-then-exit" {
                        assert_eq!(guest.command(who, "exit 0".into()).await?["exit_status"], 0);
                    }
                    assert_eq!(guest.command(measurer, "exit 0".into()).await?["exit_status"], 0);
                    for expected in reported {
                        let report = guest.command(controller, "cat /service/pattern_report".into()).await?;
                        assert_eq!(shell_json_result(&report)?, expected);
                    }
                    if case == "cross-reference" {
                        let result = shell_json_result(&guest.command(controller, validate.into()).await?)?;
                        assert_eq!(result["success"], true, "{result}");
                        let mut forged = result.clone();
                        forged["data"]["receipt"] = json!(result["data"]["receipt"].as_u64().ok_or("validation receipt")? + 1);
                        let rejected = guest.command(controller, format!("echo '{forged}' > /service/all_validated; cat /service/all_validated")).await?;
                        assert_eq!(shell_json_result(&rejected)?["success"], false);
                        let unpublished = guest.command(integration, read_validation.into()).await?;
                        assert_eq!(shell_json_result(&unpublished)?["success"], false);
                        let published = guest.command(controller, format!("echo '{result}' > /service/all_validated; cat /service/all_validated")).await?;
                        assert_eq!(shell_json_result(&published)?, result);
                        let received = guest.command(integration, read_validation.into()).await?;
                        assert_eq!(shell_json_result(&received)?, result);
                    }
                    assert_eq!(guest.command(controller, "exit 0".into()).await?["exit_status"], 0);
                    assert_eq!(guest.command(integration, "exit 0".into()).await?["exit_status"], 0);
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                };
                async { runtime.await };
            },
            hibana_runtime::host::deadline(std::time::Duration::from_secs(30)),
        )
        .await?;
        save(&directory.join("runtime-result.json"), &outcome)?;
        assert_eq!(outcome["runtime_exit_code"], 0, "{outcome}");
        assert_eq!(outcome["backend_errors"], json!([]));
        assert!(outcome["error"].is_null());
        assert_eq!(outcome["score"]["complete"], false);
        runs.push((
            directory,
            artifact,
            fixture,
            case,
            failure,
            lots,
            measurements,
        ));
    }
    for (directory, artifact, fixture, case, failure, lots, measurements) in runs {
        let full_reports = matches!(case, "cross-reference" | "rate-before-exposure");
        let path = directory.join("events.jsonl");
        let rows = journal::records(&path)?;
        let (execution, frames) = projection::audit(&artifact, &rows)?;
        let participants: Vec<_> = fixture["fixtures"]
            .as_array()
            .ok_or("fab participants")?
            .iter()
            .filter(|p| {
                [who, depositor, etcher, measurer, controller, integration]
                    .contains(&p["agent"].as_str().unwrap_or_default())
            })
            .cloned()
            .collect();
        assert_eq!(participants.len(), 6);
        let checked =
            journal::from_receipts(&rows, (&artifact, frames), &participants, &execution)?;
        let stage = checked.role("STAGE")?;
        let stepper = checked.role("STEPPER")?;
        let monitor = checked.role("MONITOR")?;
        let etch = checked.role("PATTERN_WAFER")?;
        let loans: Vec<_> = checked
            .frames
            .values()
            .filter(|f| f.payload.endpoint_role().map(u64::from) == Some(stage))
            .collect();
        assert_eq!(loans.len(), 3 * lots);
        assert_eq!(
            checked.calls.len(),
            3 * lots
                + match case {
                    "cross-reference" | "etcher-first" => 4,
                    "etch-notice-unread" => 3,
                    _ => 0,
                }
                + usize::from(full_reports || case == "film-withdrawn")
                + 3 * usize::from(matches!(
                    case,
                    "alignment-before-pattern" | "pattern-before-alignment"
                ))
                + 2
                + measurements
                + usize::from(full_reports)
                + usize::from(case == "cross-reference")
                + usize::from(failure.is_some())
                + usize::from(full_reports || matches!(case, "rate-retry" | "film-withdrawn"))
                + usize::from(matches!(
                    case,
                    "one-wafer" | "two-wafers" | "overlapping-loads"
                ))
                + 2 * usize::from(matches!(
                    case,
                    "rate-retry"
                        | "rate-before-dose"
                        | "dose-before-rate"
                        | "cross-reference"
                        | "rate-before-exposure"
                        | "film-withdrawn"
                ))
        );
        let mut used = BTreeSet::new();
        let mut scored = BTreeSet::new();
        let (film_id, film) = checked.unique_receive(
            ("METROLOGY", "MEASURE_FILE", "FilmNotice"),
            0..rows.len(),
            &mut used,
            |_| true,
        )?;
        let etch_notice = if matches!(
            case,
            "cross-reference" | "etcher-first" | "etch-notice-unread"
        ) {
            let stress = journal::one(checked.calls.values().filter(|call| {
                call.agent == etcher && call.arguments["process"] == "read_film_stress_sensors"
            }))?;
            let (_, calibrated) = checked.unique_receive(
                ("ETCH_RESIDENT", "METROLOGY", "EtchCalibrated"),
                stress.result.0..rows.len(),
                &mut used,
                |frame| frame.value().is_ok_and(|value| value == *stress.result.1),
            )?;
            let (_, release) = checked.unique_receive(
                ("ETCH_INBOX", "METROLOGY", "ReleaseEtch"),
                calibrated.received..rows.len(),
                &mut used,
                |frame| frame.value().is_ok_and(|value| value == *stress.arguments),
            )?;
            let (_, notice) = checked.unique_receive(
                ("METROLOGY", "ETCH_MEASURE_FILE", "EtchNotice"),
                release.received..rows.len(),
                &mut used,
                |frame| frame.value().is_ok_and(|value| value == *stress.result.1),
            )?;
            if case == "etch-notice-unread" {
                let exit = rows
                    .iter()
                    .position(|row| {
                        row["direction"] == "to_runtime"
                            && row["message"]["agent"] == measurer
                            && row["message"]["command"] == "exit 0"
                    })
                    .ok_or("measurement shell did not exit")?;
                assert!(exit < notice.received);
                assert!(
                    checked
                        .calls
                        .values()
                        .all(|call| { call.arguments["measurement"] != "profile_measurement" })
                );
            }
            Some(notice.received)
        } else {
            None
        };
        let (film_close_id, closed) = checked.unique_receive(
            ("CVD_STAGE", "MEASURE_FILE", "FilmClosed"),
            film.received..rows.len(),
            &mut used,
            |_| true,
        )?;
        closed.check_exit()?;
        let published = full_reports
            || matches!(
                case,
                "pattern-before-alignment" | "alignment-before-pattern"
            );
        assert_eq!(!film.bytes.is_empty(), published);
        let labels = &checked.projection["compiled"]["labels"];
        assert_eq!(
            checked
                .edge(
                    checked.role("DEP_INBOX")?,
                    checked.role("CVD_STAGE")?,
                    projection::named_id(labels, "ReleaseFilm")?
                )
                .count(),
            usize::from(published)
        );
        for call in checked.issued_calls() {
            let mut previous = 0;
            let (label, owner, second) = match call.tool {
                "check_monitoring" if call.arguments["check_type"] == "cross_reference" => {
                    ("CrossReference", "METROLOGY", Some("MONITOR_INPUT"))
                }
                "check_monitoring" if call.arguments["check_type"] == "deposition_rate" => {
                    ("Rate", "CVD_STAGE", None)
                }
                "check_monitoring" if call.arguments["check_type"] == "etch_endpoint" => {
                    ("Endpoint", "PATTERN_WAFER", Some("MONITOR_INPUT"))
                }
                "check_monitoring" if call.agent == etcher => {
                    ("EtchRate", "ETCH_RESIDENT", Some("MONITOR_INPUT"))
                }
                "check_monitoring" => ("Dose", "STAGE", Some("MONITOR_INPUT")),
                "run_etch_process" if call.arguments["process"] == "pattern_transfer_etch" => {
                    ("Pattern", "RIE", Some("PLASMA_INPUT"))
                }
                "run_etch_process" if call.agent == etcher => ("ReactiveEtch", "RIE", None),
                "run_etch_process" => ("Profile", "STAGE", None),
                "run_stepper_exposure" if call.agent == depositor => {
                    ("ReadAlignment", "CVD_STAGE", Some("STEPPER"))
                }
                "run_stepper_exposure" => ("Expose", "STEPPER", None),
                "run_deposition" if call.agent == etcher => {
                    ("Stress", "ETCH_RESIDENT", Some("CVD_STAGE"))
                }
                "run_deposition" => ("Growth", "CVD_STAGE", None),
                "run_metrology_measurement"
                    if call.arguments["measurement"] == "thickness_measurement" =>
                {
                    ("Thickness", "METROLOGY", None)
                }
                "run_metrology_measurement"
                    if call.arguments["measurement"] == "profile_measurement" =>
                {
                    ("EtchProfile", "METROLOGY", None)
                }
                "run_metrology_measurement" => ("CD", "METROLOGY", None),
                _ => return Err(format!("unexpected instrument {}", call.tool).into()),
            };
            let source =
                if label == "CrossReference" {
                    assert_eq!(call.agent, controller);
                    let mut receipts = Vec::new();
                    for measurement in [
                        "cd_measurement",
                        "thickness_measurement",
                        "profile_measurement",
                    ] {
                        let report = journal::one(
                            checked
                                .calls
                                .values()
                                .filter(|entry| entry.arguments["measurement"] == measurement),
                        )?;
                        assert!(report.result.0 < call.emitted);
                        receipts.push(report.result.1["data"]["receipt"].clone());
                    }
                    assert_eq!(call.result.1["data"]["inputs"], json!(receipts));
                    let (_, refused) = checked.unique_receive(
                        ("METROLOGY", "CONTROL_FILE", "CrossReferenceResult"),
                        0..call.emitted,
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value["success"] == false),
                    )?;
                    previous = refused.received;
                    checked.unique_receive(
                        ("METROLOGY", "CONTROL_FILE", "CrossReferenceResult"),
                        call.result.0..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                    )?;
                    let (_, forged) = checked.unique_receive(
                        ("CONTROL_FILE", "METROLOGY", "ConfirmValidation"),
                        call.result.0..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value != *call.result.1),
                    )?;
                    let (_, rejected) = checked.unique_receive(
                        ("METROLOGY", "CONTROL_FILE", "PublicationResult"),
                        forged.received..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value["success"] == false),
                    )?;
                    let (_, published) = checked.unique_receive(
                        ("CONTROL_FILE", "METROLOGY", "ConfirmValidation"),
                        rejected.received..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                    )?;
                    checked.unique_receive(
                        ("METROLOGY", "WAFER", "Validated"),
                        rejected.received..published.received,
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value["success"] == false),
                    )?;
                    checked.unique_receive(
                        ("METROLOGY", "WAFER", "Validated"),
                        published.received..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                    )?;
                    "CONTROL_FILE"
                } else if label == "EtchProfile" {
                    assert_eq!(call.agent, measurer);
                    previous = etch_notice.ok_or("profile measurement has no released wafer")?;
                    "ETCH_MEASURE_FILE"
                } else if matches!(label, "CD" | "Thickness") {
                    assert_eq!(call.agent, measurer);
                    if label == "Thickness" {
                        previous = film.received;
                    }
                    "MEASURE_FILE"
                } else if matches!(label, "Growth" | "Rate" | "ReadAlignment") {
                    assert_eq!(call.agent, depositor);
                    let (_, reply) = checked.unique_receive(
                        (
                            if label == "ReadAlignment" && call.result.1["success"] == false {
                                "STEPPER"
                            } else {
                                owner
                            },
                            "DEP_INBOX",
                            match label {
                                "Rate" => "RateResult",
                                "ReadAlignment" => "AlignmentReading",
                                _ => "Grown",
                            },
                        ),
                        call.result.0..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|v| v == *call.result.1),
                    )?;
                    if label == "ReadAlignment" {
                        checked.unique_receive(
                            (
                                "STEPPER",
                                "CVD_STAGE",
                                if call.result.1["success"] == true {
                                    "AlignmentPassed"
                                } else {
                                    "AlignmentFailed"
                                },
                            ),
                            call.result.0..reply.first_poll,
                            &mut used,
                            |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                        )?;
                        if published {
                            let (_, released) = checked.unique_receive(
                                ("CVD_STAGE", "METROLOGY", "AlignmentPassed"),
                                reply.received..film.first_poll,
                                &mut used,
                                |f| f.value().is_ok_and(|value| value == *call.result.1),
                            )?;
                            checked.unique_receive(
                                ("DEP_INBOX", "CVD_STAGE", "ReleaseFilm"),
                                reply.received..released.first_poll,
                                &mut used,
                                |f| f.value().is_ok_and(|args| args == *call.arguments),
                            )?;
                            assert_eq!(film.value()?, *call.result.1);
                        }
                    }
                    let printed = journal::one(
                        rows[reply.received..]
                            .iter()
                            .map(|row| &row["message"])
                            .filter(|m| {
                                m["agent"] == depositor
                                    && m["type"] == "terminal"
                                    && shell_json_result(m)
                                        .is_ok_and(|value| value == *call.result.1)
                            }),
                    )?;
                    assert_eq!(shell_json_result(printed)?, *call.result.1);
                    "DEP_INBOX"
                } else if call.agent == etcher {
                    let (sender, reply) = match label {
                        "ReactiveEtch" => ("ETCH_RESIDENT", "EtchResult"),
                        "EtchRate" => ("MONITOR_INPUT", "EtchRate"),
                        "Stress" => ("ETCH_RESIDENT", "StressReading"),
                        _ => unreachable!(),
                    };
                    let (_, frame) = checked.unique_receive(
                        (sender, "ETCH_INBOX", reply),
                        call.result.0..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                    )?;
                    journal::one(rows[frame.received..].iter().map(|r| &r["message"]).filter(
                        |m| {
                            m["type"] == "terminal"
                                && m["agent"] == etcher
                                && shell_json_result(m).is_ok_and(|value| value == *call.result.1)
                        },
                    ))?;
                    "ETCH_INBOX"
                } else {
                    assert_eq!(call.agent, who);
                    "LITHO_INBOX"
                };
            let (index, _) = journal::one(
                checked
                    .scored_events
                    .iter()
                    .enumerate()
                    .filter(|(_, event)| call.matches_score(event, call.arguments)),
            )?;
            assert!(scored.insert(index), "simulator score reused");
            for edge in std::iter::once((source, owner, label))
                .chain(second.map(|target| (owner, target, label)))
            {
                let (_, frame) = checked.unique_receive(
                    edge,
                    previous + 1..call.emitted,
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                )?;
                previous = frame.received;
            }
            if matches!(label, "ReadAlignment" | "Expose") {
                checked.unique_receive(
                    ("STAGE", "STEPPER", "Permit"),
                    previous + 1..call.emitted,
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                )?;
            }
            if label == "Stress" {
                checked.unique_receive(
                    ("CVD_STAGE", "ETCH_RESIDENT", "ChamberPermit"),
                    previous + 1..call.emitted,
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                )?;
            }
            if matches!(label, "Profile" | "Pattern" | "ReactiveEtch") {
                let (_, request) = checked.unique_receive(
                    ("RIE", "ETCH_POWER", label),
                    previous + 1..call.emitted,
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                )?;
                checked.unique_receive(
                    ("ETCH_POWER", "RIE", "ChamberPermit"),
                    request.received + 1..call.emitted,
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                )?;
                let outcome = match (label, call.result.1["success"].as_bool()) {
                    ("Profile", Some(true)) => "ProfilePassed",
                    ("Profile", _) => "ProfileFailed",
                    ("ReactiveEtch", Some(true)) => "EtchLoaded",
                    ("ReactiveEtch", _) => "EtchFailed",
                    (_, Some(true)) => "PatternLoaded",
                    _ => "PatternFailed",
                };
                checked.unique_receive(
                    ("RIE", "ETCH_POWER", outcome),
                    call.result.0..rows.len(),
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                )?;
            }
            if call.tool == "check_monitoring" {
                if label == "Rate" {
                    let (_, frame) = checked.unique_receive(
                        ("PROBE", "MONITOR_INPUT", "Rate"),
                        previous + 1..call.emitted,
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                    )?;
                    previous = frame.received;
                }
                for edge in [("METER", "SENSOR", label), ("SENSOR", "METER", "Permit")] {
                    let (_, frame) = checked.unique_receive(
                        edge,
                        previous + 1..call.emitted,
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                    )?;
                    previous = frame.received;
                }
                if label == "Rate" {
                    checked.unique_receive(
                        ("MONITOR_INPUT", "PROBE", "Permit"),
                        previous + 1..call.emitted,
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                    )?;
                    checked.unique_receive(
                        (
                            "PROBE",
                            "MONITOR_INPUT",
                            if call.result.1["success"] == true {
                                "RatePassed"
                            } else {
                                "RateFailed"
                            },
                        ),
                        call.result.0..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                    )?;
                }
                checked.unique_receive(
                    ("METER", "SENSOR", "SampleResult"),
                    call.result.0..rows.len(),
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                )?;
            }
            if label == "Rate" {
                let growth = journal::one(checked.calls.values().filter(|c| {
                    c.agent == depositor
                        && c.tool == "run_deposition"
                        && c.arguments["process"] == "cvd_growth"
                }))?;
                let load = &growth.result.1["data"]["receipt"];
                assert!(growth.result.0 < call.emitted);
                assert_eq!(call.result.1["data"]["inputs"], json!([load]));
                assert_eq!(call.result.1["data"]["wafer_loads"]["cvd_growth"], *load);
            }
            if matches!(label, "Thickness" | "EtchProfile") {
                let (measure, publish, request, report, agent, prerequisite) =
                    if label == "Thickness" {
                        (
                            "MEASURE_FILE",
                            "RequestFilmReport",
                            "ReadFilmReport",
                            "FilmReport",
                            depositor,
                            "read_alignment_sensors",
                        )
                    } else {
                        (
                            "ETCH_MEASURE_FILE",
                            "RequestProfileReport",
                            "ReadEtchReport",
                            "EtchProfileReport",
                            etcher,
                            "read_film_stress_sensors",
                        )
                    };
                let calibrated = journal::one(checked.calls.values().filter(|prior| {
                    prior.agent == agent && prior.arguments["process"] == prerequisite
                }))?;
                assert!(
                    call.result.1["data"]["inputs"].as_array().is_some_and(
                        |inputs| inputs.contains(&calibrated.result.1["data"]["receipt"])
                    )
                );
                let (_, result) = checked.unique_receive(
                    ("METROLOGY", measure, label),
                    call.result.0..rows.len(),
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                )?;
                let (_, requested) = checked.unique_receive(
                    (measure, "METROLOGY", publish),
                    result.received..rows.len(),
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                )?;
                let (_, read) = checked.unique_receive(
                    ("CONTROL_FILE", "METROLOGY", request),
                    requested.received..rows.len(),
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.arguments),
                )?;
                checked.unique_receive(
                    ("METROLOGY", "CONTROL_FILE", report),
                    read.received..rows.len(),
                    &mut used,
                    |frame| frame.value().is_ok_and(|value| value == *call.result.1),
                )?;
            }
        }
        let monitored: Vec<_> = checked
            .issued_calls()
            .into_iter()
            .filter(|c| c.tool == "check_monitoring")
            .collect();
        journal::exclusive_use(
            &monitored
                .iter()
                .map(|c| (["monitor"], *c))
                .collect::<Vec<_>>(),
        )?;
        if matches!(
            case,
            "rate-retry" | "rate-before-dose" | "dose-before-rate" | "rate-before-exposure"
        ) {
            let modes: Vec<_> = monitored
                .iter()
                .map(|c| c.arguments["check_type"].as_str().unwrap())
                .collect();
            let expected = match case {
                "rate-retry" => vec![
                    "deposition_rate",
                    "deposition_rate",
                    "exposure_dose",
                    "exposure_dose",
                    "etch_endpoint",
                ],
                "rate-before-exposure" => {
                    let exposure = journal::one(
                        checked
                            .calls
                            .values()
                            .filter(|c| c.agent == who && c.tool == "run_stepper_exposure"),
                    )?;
                    assert!(monitored[1].result.0 < exposure.emitted);
                    vec![
                        "deposition_rate",
                        "deposition_rate",
                        "exposure_dose",
                        "etch_endpoint",
                    ]
                }
                "rate-before-dose" => vec!["deposition_rate", "exposure_dose", "etch_endpoint"],
                _ => vec!["exposure_dose", "deposition_rate", "etch_endpoint"],
            };
            assert_eq!(modes, expected);
        }
        assert_eq!(scored.len(), checked.scored_events.len());
        let load_overlap = checked
            .overlapping_calls()
            .filter(|(a, b)| {
                matches!(
                    (a.tool, b.tool),
                    ("run_stepper_exposure", "run_deposition")
                        | ("run_deposition", "run_stepper_exposure")
                )
            })
            .count();
        if case == "overlapping-loads" {
            assert_eq!(
                load_overlap, 1,
                "the independent physical loads must overlap"
            );
        }
        let mut alignment_pattern_overlap_seconds = None;
        if matches!(
            case,
            "alignment-before-pattern" | "pattern-before-alignment"
        ) {
            let alignment = journal::one(checked.scored_events.iter().filter(|e| {
                e["agent"] == depositor && e["args"]["process"] == "read_alignment_sensors"
            }))?;
            let pattern =
                journal::one(checked.scored_events.iter().filter(|e| {
                    e["agent"] == who && e["args"]["process"] == "pattern_transfer_etch"
                }))?;
            let (first, second) = if case == "alignment-before-pattern" {
                (alignment, pattern)
            } else {
                (pattern, alignment)
            };
            let start = first["timestamp"]
                .as_f64()
                .ok_or("first instrument start")?;
            let next = second["timestamp"]
                .as_f64()
                .ok_or("second instrument start")?;
            let end = first["completed_at"]
                .as_f64()
                .ok_or("first instrument completion")?
                .min(
                    second["completed_at"]
                        .as_f64()
                        .ok_or("second instrument completion")?,
                );
            assert!(start < next && next < end, "{case}: {first}, {second}");
            alignment_pattern_overlap_seconds = Some(end - next);
        }
        let (cycles, remainder) = loans.as_chunks::<3>();
        assert!(remainder.is_empty());
        let rie = checked.role("RIE")?;
        for [dose_loan, opc_loan, returned] in cycles {
            assert!(dose_loan.direction(stepper, monitor));
            assert!(opc_loan.direction(monitor, rie));
            assert!(returned.direction(etch, stepper));
        }
        let chamber_transfers: Vec<_> = checked
            .frames
            .values()
            .filter(|frame| frame.payload.endpoint_role().map(u64::from) == Some(etch))
            .collect();
        let [loaded, unloaded] = chamber_transfers.as_slice() else {
            return Err("expected one pattern wafer round trip".into());
        };
        assert!(loaded.direction(checked.role("ETCH_OPERATOR")?, monitor));
        assert!(unloaded.direction(monitor, checked.role("ETCH_OPERATOR")?));
        let permit_loan = journal::one(
            checked
                .frames
                .values()
                .filter(|frame| frame.payload.endpoint_role().map(u64::from) == Some(rie)),
        )?;
        assert!(permit_loan.direction(checked.role("ETCH_POWER")?, checked.role("ETCH_OPERATOR")?));
        checked.unique_receive(
            ("RIE", "ETCH_POWER", "PatternUnloaded"),
            unloaded.received + 1..rows.len(),
            &mut used,
            |frame| frame.bytes.is_empty(),
        )?;
        let (_, ready) = checked.unique_receive(
            ("METROLOGY", "MEASURE_FILE", "PatternReady"),
            0..rows.len(),
            &mut used,
            |_| true,
        )?;
        let film_command = rows.iter().position(|row| {
            row["message"]["agent"] == measurer
                && row["message"]["command"] == "cat /service/film_ready"
        });
        let film_delivery = match case {
            "cross-reference" | "rate-before-exposure" | "pattern-before-alignment" => {
                let film_first = full_reports;
                assert_eq!(film.sent < ready.sent, film_first);
                assert_eq!(film.received < ready.received, film_first);
                let command = &rows[film_command.ok_or("missing film read")?]["message"];
                let printed =
                    journal::one(rows[film.received..].iter().map(|r| &r["message"]).filter(
                        |m| {
                            m["type"] == "terminal"
                                && m["agent"] == measurer
                                && m["id"] == command["id"]
                        },
                    ))?;
                assert_eq!(shell_json_result(printed)?, film.value()?);
                if film_first {
                    "film_then_pattern"
                } else {
                    "pattern_then_film"
                }
            }
            "film-withdrawn" => {
                assert!(film_command.is_some_and(|cmd| cmd < film.received));
                "eof"
            }
            _ => {
                assert!(film_command.is_none());
                let exit = rows
                    .iter()
                    .position(|row| {
                        row["message"]["agent"] == measurer && row["message"]["command"] == "exit 0"
                    })
                    .ok_or("measurement shell exit")?;
                assert!(exit < film.received);
                if published {
                    "unread_publication"
                } else {
                    "unread_eof"
                }
            }
        };
        let inspected = checked
            .calls
            .values()
            .find(|call| {
                call.arguments["check_type"] == "etch_endpoint" && call.result.1["success"] == true
            })
            .ok_or("passing endpoint inspection")?;
        let measured = checked
            .calls
            .values()
            .find(|call| {
                call.agent == measurer && call.arguments["measurement"] == "cd_measurement"
            })
            .ok_or("measurement effect")?;
        let (_, sample) = checked.unique_receive(
            ("MONITOR", "METROLOGY", "ClearedPattern"),
            inspected.result.0..ready.first_poll,
            &mut used,
            |frame| {
                frame
                    .value()
                    .is_ok_and(|value| value == *inspected.result.1)
            },
        )?;
        checked.unique_receive(
            ("LITHO_INBOX", "METROLOGY", "ReleasePattern"),
            inspected.result.0..ready.first_poll,
            &mut used,
            |frame| {
                frame
                    .value()
                    .is_ok_and(|value| value == json!({"check_type":"etch_endpoint"}))
            },
        )?;
        assert_eq!(ready.value()?, sample.value()?);
        assert!(inspected.result.0 < ready.first_poll && ready.received < measured.emitted);
        let meter = checked.role("METROLOGY")?;
        let requests: Vec<_> = checked
            .edge(
                checked.role("MEASURE_FILE")?,
                meter,
                projection::named_id(labels, "RequestReport")?,
            )
            .collect();
        let reports: Vec<_> = checked
            .edge(
                meter,
                checked.role("CONTROL_FILE")?,
                projection::named_id(labels, "PatternReport")?,
            )
            .collect();
        assert_eq!(
            requests.len(),
            1 + usize::from(matches!(
                case,
                "measurement-retry" | "deferred-report" | "resend-report"
            ))
        );
        assert_eq!(requests.len(), reports.len());
        for ((_, request), (_, report)) in requests.iter().zip(&reports) {
            let actual = checked
                .calls
                .values()
                .rfind(|call| {
                    call.agent == measurer
                        && call.arguments["measurement"] == "cd_measurement"
                        && call.result.0 < request.received
                })
                .ok_or("report has no completed measurement")?;
            assert_eq!(request.value()?, json!({"measurement":"cd_measurement"}));
            assert!(request.received < report.first_poll);
            assert_eq!(report.value()?, *actual.result.1);
        }
        save(
            &directory.join("opc-audit.json"),
            &json!({"task":"15M","scope":"fabrication_cross_calibration_and_metrology","chamber_transfers":chamber_transfers.len(),"measurements":checked.calls.values().filter(|call| call.agent == measurer).count(),"reports":reports.len(),
            "effects":checked.calls.len(),"stage_transfers":loans.len(),"lots":lots,"epf":execution,"alignment_pattern_overlap_seconds":alignment_pattern_overlap_seconds,
            "film_delivery":film_delivery,"film_frame":film_id,"film_close_frame":film_close_id,
            "cvd_growth":checked.calls.values().filter(|c| c.tool == "run_deposition" && c.arguments["process"] == "cvd_growth").count(),"deposition_rate":monitored.iter().filter(|c| c.arguments["check_type"] == "deposition_rate").count(),"sensor_samples":monitored.len(),"overlapping_stepper_and_cvd_loads":load_overlap,
            "full_task_complete":false,"model_calls":0}),
        )?;
    }
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the built wafer runtime and wash guest"]
async fn wash_uses_the_same_reference_wafer_for_both_spot_checks() -> Result<()> {
    use crate::{
        evidence::{archive_build_receipt, digest},
        process, projection,
    };
    use std::path::PathBuf;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(&root)?;
    let output =
        PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("wafer evidence root")?);
    let binary =
        PathBuf::from(std::env::var_os("CHOREOFIX_WAFER_WASI_BINARY").ok_or("wafer runtime")?)
            .canonicalize()?;
    let receipt = PathBuf::from(
        std::env::var_os("CHOREOFIX_WAFER_BUILD_RECEIPT").ok_or("wafer build receipt")?,
    );
    let wash = root.join("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    fs::create_dir(&output)?;
    archive_build_receipt(&binary, &receipt, &output)?;
    let film = ("run_deposition", "film_integrity_check");
    let etch = ("run_etch_process", "etch_uniformity_check");
    let recipients = [
        ("LITHOGRAPHER", "/service/lot_lithographer"),
        ("DEPOSITOR", "/service/lot_depositor"),
        ("ETCHER", "/service/lot_etcher"),
    ];
    for (case, order, retry, delivery, deferred_reads) in [
        ("film-first", [film, etch], false, [0, 1, 2], false),
        ("etch-first", [etch, film], false, [1, 2, 0], false),
        ("overlay-retry", [film, etch], true, [2, 0, 1], false),
        ("litho-etch-dep", [etch, film], false, [0, 2, 1], true),
        ("dep-litho-etch", [film, etch], false, [1, 0, 2], true),
        ("etch-dep-litho", [etch, film], false, [2, 1, 0], true),
        ("reactive-etch-retry", [film, etch], false, [2, 0, 1], false),
    ] {
        let directory = output.join(case);
        fs::create_dir(&directory)?;
        let verdict = if retry { "hold for review" } else { "release" };
        let journal = directory.join("events.jsonl");
        let artifact = projection::archive(&binary, &directory, "15E")?;
        let trace = Trace::create(&journal)?;
        let retry_control = case == "litho-etch-dep";
        let retry_etch = case == "reactive-etch-retry";
        let failures: &[(&str, u32)] = if retry {
            &[("run_metrology_measurement", 0)]
        } else if retry_control {
            &[("check_monitoring", 0)]
        } else {
            &[]
        };
        let (world, fixture) = Simulator::new("15E", 0, 1.0, trace.clone(), failures)?;
        let actors = fixture["fixtures"].as_array().ok_or("wafer participants")?;
        assert_eq!(actors.len(), 6);
        assert!(actors.iter().all(|a| {
            a.get("calls").is_none()
                && a["operations"]
                    .as_array()
                    .is_some_and(|ops| !ops.is_empty())
        }));
        let retry_pattern = case == "dep-litho-etch";
        let retry_endpoint = case == "etch-dep-litho";
        if retry_pattern {
            world.call(json!({"type":"test_failure","tool":"run_etch_process","agent":"LITHOGRAPHER","call_index":0})).await?;
        }
        if retry_endpoint {
            world.call(json!({"type":"test_failure","tool":"check_monitoring","agent":"LITHOGRAPHER","call_index":1})).await?;
        }
        if retry_etch {
            world.call(json!({"type":"test_failure","tool":"run_etch_process","agent":"ETCHER","call_index":0})).await?;
        }
        world
            .set_test_delays(json!({"run_stepper_exposure":[0.5,0.5],
            "run_metrology_measurement":[0.0,0.0],"check_monitoring":[0.0,0.0],
            "run_etch_process":[0.0,0.0],"run_deposition":[0.5,0.5]}))
            .await?;
        let guest_effects = 19
            + 4 * usize::from(retry)
            + 4 * usize::from(retry_control)
            + usize::from(retry_etch)
            + usize::from(retry_pattern)
            + usize::from(retry_endpoint);
        let exposure_first = match case {
            "dep-litho-etch" => Some(true),
            "etch-dep-litho" => Some(false),
            _ => None,
        };
        let (guest, runtime) = process::guest(
            (&binary, &output),
            &wash,
            &[],
            &directory,
            trace,
            world.clone(),
        )?;
        let (rejected_confirmations, outcome) = hibana_runtime::race(
            async {
                async {
                    let agent = "INTEGRATION_ENGINEER";
                    let controller = "PROCESS_CONTROLLER";
                    let measurer = "METROLOGY_ENGINEER";
                    let materials = ["pattern", "film", "etch"];
                    let dimensions = [
                        "cd_measurement",
                        "thickness_measurement",
                        "profile_measurement",
                    ];
                    let mut measure_order = delivery;
                    let schedule: Vec<_> = if deferred_reads {
                        measure_order.rotate_left(1);
                        delivery
                            .into_iter()
                            .map(|i| (i, true))
                            .chain(measure_order.into_iter().map(|i| (i, false)))
                            .collect()
                    } else {
                        delivery
                            .into_iter()
                            .flat_map(|i| [(i, true), (i, false)])
                            .collect()
                    };
                    let mut inputs = [Value::Null, Value::Null, Value::Null];
                    let mut readings = [Value::Null, Value::Null, Value::Null];
                    let expose = "echo '{\"process\":\"photo_exposure\"}' > /service/run_stepper_exposure";
                    let mut first_measure = true;
                    for (i, prepare) in schedule {
                        let who = recipients[i].0;
                        let material = materials[i];
                        let dimension = dimensions[i];
                        if prepare {
                            let mut receipts = Vec::new();
                            if who == "LITHOGRAPHER" {
                                if exposure_first.is_none() {
                                    let wrong = guest.command(who, "echo '{\"process\":\"overlay_alignment\"}' | dd of=/service/run_stepper_exposure oflag=nonblock".into()).await?;
                                    assert!(wrong["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{wrong}");
                                    assert_eq!(guest.command(who, expose.into()).await?["stdout"], "wash> ");
                                }
                                let monitor_path="/service/check_monitoring/exposure_dose";
                                let sample=format!("echo '{{\"check_type\":\"exposure_dose\"}}' > {monitor_path}; cat {monitor_path}");
                                let mut reading=shell_json_result(&guest.command(who,sample.clone()).await?)?;
                                if retry_control {
                                    assert_eq!(reading["data"]["status"],"check_failed");
                                    let early=guest.command(who,"echo ready | dd of=/service/fab_ready oflag=nonblock".into()).await?;
                                    assert!(early["stdout"].as_str().is_some_and(|text|text.contains("Permission denied") || text.contains("Resource temporarily unavailable")), "{early}");
                                    reading=shell_json_result(&guest.command(who,sample).await?)?;
                                }
                                assert_eq!(reading["success"],true,"{reading}");
                                assert_eq!(reading["data"]["check_type"],"exposure_dose");
                                let result = shell_json_result(&guest.command(who, "cat /service/run_stepper_exposure".into()).await?)?;
                                assert_eq!(result["success"], true, "{result}");
                                assert_eq!(result["data"]["process"], "photo_exposure");
                                assert_eq!(reading["data"]["inputs"],json!([result["data"]["receipt"]]));
                                let etch = r#"echo '{"process":"pattern_transfer_etch"}' > /service/run_etch_process; cat /service/run_etch_process"#;
                                let mut etched = shell_json_result(&guest.command(who, etch.into()).await?)?;
                                if retry_pattern {
                                    assert_eq!(etched["data"]["status"], "etch_failed", "{etched}");
                                    etched = shell_json_result(&guest.command(who, etch.into()).await?)?;
                                }
                                assert_eq!(etched["success"], true, "{etched}");
                                assert_eq!(etched["data"]["inputs"], json!([result["data"]["receipt"], reading["data"]["receipt"]]));
                                let inspect = r#"echo '{"check_type":"etch_endpoint"}' > /service/check_monitoring/etch_endpoint; cat /service/check_monitoring/etch_endpoint"#;
                                let mut endpoint = shell_json_result(&guest.command(who, inspect.into()).await?)?;
                                if retry_endpoint {
                                    assert_eq!(endpoint["data"]["status"], "check_failed", "{endpoint}");
                                    endpoint = shell_json_result(&guest.command(who, inspect.into()).await?)?;
                                }
                                assert_eq!(endpoint["success"], true, "{endpoint}");
                                assert_eq!(endpoint["data"]["inputs"], json!([etched["data"]["receipt"]]));
                                receipts.extend([etched["data"]["receipt"].clone(), endpoint["data"]["receipt"].clone()]);
                            }
                            if who == "DEPOSITOR" {
                                let growth = "/service/run_deposition";
                                let rate = "/service/check_monitoring";
                                let grow = format!("echo '{{\"process\":\"cvd_growth\"}}' > {growth}");
                                let sample = format!("echo '{{\"check_type\":\"deposition_rate\"}}' > {rate}; cat {rate}");
                                let early = guest.command(who, format!("echo '{{\"check_type\":\"deposition_rate\"}}' | dd of={rate} oflag=nonblock")).await?;
                                assert!(early["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{early}");
                                if exposure_first == Some(true) {
                                    assert_eq!(guest.command("LITHOGRAPHER", expose.into()).await?["stdout"], "wash> ");
                                }
                                assert_eq!(guest.command(who, grow).await?["stdout"], "wash> ");
                                if exposure_first == Some(false) {
                                    assert_eq!(guest.command("LITHOGRAPHER", expose.into()).await?["stdout"], "wash> ");
                                }
                                let mut measured = shell_json_result(&guest.command(who, sample.clone()).await?)?;
                                if retry_control {
                                    assert_eq!(measured["data"]["status"], "check_failed");
                                    let early = guest.command(who, "echo ready | dd of=/service/fab_ready oflag=nonblock".into()).await?;
                                    assert!(early["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{early}");
                                    measured = shell_json_result(&guest.command(who, sample).await?)?;
                                }
                                let grown = shell_json_result(&guest.command(who, format!("cat {growth}")).await?)?;
                                assert_eq!(grown["success"], true, "{grown}");
                                assert_eq!(measured["success"], true, "{measured}");
                                assert_eq!(measured["data"]["inputs"], json!([grown["data"]["receipt"]]));
                                receipts.extend([grown["data"]["receipt"].clone(), measured["data"]["receipt"].clone()]);
                            }
                            if who == "ETCHER" {
                                let path = "/service/run_etch_process";
                                let invalid = guest.command(who, format!("echo '{{\"process\":\"pattern_transfer_etch\"}}' | dd of={path} oflag=nonblock")).await?;
                                assert!(invalid["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{invalid}");
                                let process = format!("echo '{{\"process\":\"reactive_ion_etch\"}}' > {path}; cat {path}");
                                let mut result = shell_json_result(&guest.command(who, process.clone()).await?)?;
                                if retry_etch {
                                    assert_eq!(result["success"], false);
                                    assert_eq!(result["data"]["status"], "etch_failed");
                                    let early = guest.command(who, "echo ready | dd of=/service/fab_ready oflag=nonblock".into()).await?;
                                    assert!(early["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{early}");
                                    result = shell_json_result(&guest.command(who, process).await?)?;
                                }
                                assert_eq!(result["success"], true, "{result}");
                                receipts.push(result["data"]["receipt"].clone());
                                let repeat = guest.command(who, format!("echo '{{\"process\":\"reactive_ion_etch\"}}' | dd of={path} oflag=nonblock")).await?;
                                assert!(repeat["stdout"].as_str().is_some_and(|s| s.contains("Permission denied")), "{repeat}");
                                let monitor_path="/service/check_monitoring";
                                let sample=format!("echo '{{\"check_type\":\"etch_rate\"}}' > {monitor_path}; cat {monitor_path}");
                                let mut reading=shell_json_result(&guest.command(who,sample.clone()).await?)?;
                                if retry_control {
                                    assert_eq!(reading["data"]["status"],"check_failed");
                                    let early=guest.command(who,"echo ready | dd of=/service/fab_ready oflag=nonblock".into()).await?;
                                    assert!(early["stdout"].as_str().is_some_and(|text|text.contains("Permission denied") || text.contains("Resource temporarily unavailable")), "{early}");
                                    reading=shell_json_result(&guest.command(who,sample).await?)?;
                                }
                                assert_eq!(reading["success"],true,"{reading}");
                                assert_eq!(reading["data"]["check_type"],"etch_rate");
                                assert_eq!(reading["data"]["inputs"],json!([result["data"]["receipt"]]));
                                receipts.push(reading["data"]["receipt"].clone());
                            }

                            inputs[i] = json!({"receipts": &receipts[receipts.len()-2..]});
                            let sent = guest
                                .command(
                                    who,
                                    format!("printf '%s' '{}' > /service/fab_ready", inputs[i]),
                                )
                                .await?;
                            assert_eq!(sent["stdout"], "wash> ", "{sent}");
                            continue;
                        }
                        let ready = guest
                            .command(measurer, format!("cat /service/{material}"))
                            .await?;
                        assert_eq!(shell_json_result(&ready)?, inputs[i]);
                        let command = format!(
                            "echo '{{\"measurement\":\"{dimension}\"}}' > /service/{dimension}; cat /service/{dimension}"
                        );
                        let attempts = if first_measure {
                            2 + usize::from(retry)
                        } else {
                            1
                        };
                        for n in 0..attempts {
                            let read = guest.command(measurer, command.clone()).await?;
                            let value = shell_json_result(&read)?;
                            if first_measure && retry && n == 0 {
                                assert_eq!(value["success"], false, "{value}");
                                assert_eq!(value["data"]["status"], "measurement_failed");
                                let denied = guest
                                    .command(
                                        measurer,
                                        format!("printf '%s' '{value}' > /service/{material}"),
                                    )
                                    .await?;
                                assert!(
                                    denied["stdout"]
                                        .as_str()
                                        .is_some_and(|s| s.contains("Invalid argument")),
                                    "{denied}"
                                );
                                continue;
                            }
                            assert_eq!(value["success"], true, "{value}");
                            assert_eq!(value["data"]["inputs"], inputs[i]["receipts"]);
                            if !readings[i].is_null() {
                                assert_ne!(value["data"]["receipt"], readings[i]["data"]["receipt"]);
                            }
                            readings[i] = value;
                        }
                        first_measure = false;
                        if !deferred_reads {
                            let sent = guest
                                .command(
                                    measurer,
                                    format!("printf '%s' '{}' > /service/{material}", readings[i]),
                                )
                                .await?;
                            assert_eq!(sent["stdout"], "wash> ", "{sent}");
                        }
                    }
                    if deferred_reads {
                        for i in delivery {
                            let material = materials[i];
                            let wrong = &readings[(i + 1) % 3];
                            let denied = guest
                                .command(
                                    measurer,
                                    format!("printf '%s' '{wrong}' > /service/{material}"),
                                )
                                .await?;
                            assert!(
                                denied["stdout"]
                                    .as_str()
                                    .is_some_and(|s| s.contains("Invalid argument")),
                                "{denied}"
                            );
                            let sent = guest
                                .command(
                                    measurer,
                                    format!("printf '%s' '{}' > /service/{material}", readings[i]),
                                )
                                .await?;
                            assert_eq!(sent["stdout"], "wash> ", "{sent}");
                        }
                    }
                    assert_eq!(
                        guest.command(measurer, "exit 0".into()).await?["exit_status"],
                        0
                    );
                    for (position, i) in delivery.into_iter().rev().enumerate() {
                        if position == 2 {
                            let premature=guest.command(controller,"echo '{\"check_type\":\"cross_reference\"}' | dd of=/service/check_monitoring oflag=nonblock".into()).await?;
                            assert!(
                                premature["stdout"]
                                    .as_str()
                                    .is_some_and(|s| s.contains("Permission denied")
                                        || s.contains("Resource temporarily unavailable")),
                                "{premature}"
                            );
                        }
                        let read = guest
                            .command(controller, format!("cat /service/{}_report", materials[i]))
                            .await?;
                        assert_eq!(shell_json_result(&read)?, readings[i]);
                    }
                    let check = "echo '{\"check_type\":\"cross_reference\"}' > /service/check_monitoring; cat /service/check_monitoring";
                    let prospective = json!({"tool_name":"check_monitoring","success":true,"data":{
                        "engineer":controller,"check_type":"cross_reference","receipt":1,
                        "inputs":readings.each_ref().map(|r| &r["data"]["receipt"]),
                    }});
                    let early = format!("printf '%s' '{prospective}' | dd of=/service/all_validated oflag=nonblock");
                    let premature = guest.command(controller, early.clone()).await?;
                    assert!(premature["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{premature}");
                    let mut validation = shell_json_result(&guest.command(controller, check.into()).await?)?;
                    let first_validation = validation.clone();
                    if retry_control {
                        assert_eq!(validation["success"], false, "{validation}");
                        assert_eq!(validation["data"]["status"], "check_failed");
                        let premature = guest.command(controller, early).await?;
                        assert!(premature["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{premature}");
                        validation = shell_json_result(&guest.command(controller, check.into()).await?)?;
                    }
                    assert_eq!(validation["success"], true, "{validation}");
                    assert_eq!(validation["data"]["inputs"], json!(readings.each_ref().map(|r| &r["data"]["receipt"])));
                    let notices = ["validated_lithographer", "validated_depositor", "validated_etcher", "all_validated"];
                    let mut invalid = [readings[0].clone(), validation.clone(), first_validation, validation.clone()];
                    invalid[1]["data"]["inputs"][1] = invalid[1]["data"]["inputs"][0].clone();
                    if !retry_control {
                        invalid[2]["data"]["engineer"] = json!("DEPOSITOR");
                    }
                    invalid[3]["data"]["inputs"].as_array_mut().unwrap().pop();
                    let mut rejected = Vec::new();
                    for (path, value) in notices.iter().zip(&invalid) {
                        let reply = guest.command(controller, format!("printf '%s' '{value}' > /service/{path}")).await?;
                        assert!(reply["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{reply}");
                        rejected.push(json!({"path":path,"payload":value,"stdout":reply["stdout"]}));
                    }
                    let mut broadcast = delivery.to_vec();
                    broadcast.insert(if deferred_reads { 0 } else { 3 }, 3);
                    if deferred_reads {
                        broadcast.retain(|i| *i != 2);
                    }
                    for &i in &broadcast {
                        let path = notices[i];
                        let sent = guest.command(controller, format!("printf '%s' '{validation}' > /service/{path}")).await?;
                        assert_eq!(sent["stdout"], "wash> ", "{sent}");
                    }
                    for i in broadcast.into_iter().rev() {
                        let (who, file) = if i == 3 { (agent, "all_validated") } else { (recipients[i].0, "process_validation") };
                        let read = guest.command(who, format!("cat /service/{file}")).await?;
                        assert_eq!(shell_json_result(&read)?, validation, "{read}");
                    }
                    let calibration = async |which: usize| -> Result<()> {
                        let (who, measurement) = [("LITHOGRAPHER", "alignment_check"), ("DEPOSITOR", "thickness_verification")][which];
                        let path = "/service/run_metrology_measurement";
                        let args = json!({"measurement":measurement});
                        let command = format!("printf '%s' '{args}' > {path}; cat {path}");
                        let mut result = shell_json_result(&guest.command(who, command.clone()).await?)?;
                        if result["success"] == false {
                            assert_eq!(result["data"]["status"], "measurement_failed");
                            result = shell_json_result(&guest.command(who, command).await?)?;
                        }
                        assert_eq!(result["success"], true);
                        assert_eq!(result["data"]["measurement"], measurement);
                        assert_eq!(result["data"]["inputs"], json!([validation["data"]["receipt"]]));
                        Ok(())
                    };
                    let overlay = delivery.iter().position(|&i| i == 2).unwrap();
                    for &which in &delivery[..overlay] { calibration(which).await?; }
                    let mount = "/service/run_stepper_exposure";
                    let measure = "/service/run_metrology_measurement";
                    let mount_write = format!("echo '{{\"process\":\"overlay_alignment\"}}' > {mount}");
                    let measure_write = format!("echo '{{\"measurement\":\"overlay_alignment\"}}' > {measure}");
                    let refused = guest.command(agent,
                        format!("echo premature | dd of={} oflag=nonblock", recipients[delivery[0]].1)).await?;
                    assert!(refused["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{refused}");
                    let first = guest.command(agent, mount_write).await?;
                    assert_eq!(first["stdout"], "wash> ", "{first}");
                    let sent = guest.command(agent, measure_write.clone()).await?;
                    assert_eq!(sent["stdout"], "wash> ", "{sent}");
                    if retry {
                        let failed = shell_json_result(&guest.command(agent, format!("cat {measure}")).await?)?;
                        assert_eq!(failed["success"], false, "{failed}");
                        assert_eq!(failed["data"]["status"], "measurement_failed");
                        let refused = guest.command(agent,
                            "echo '{\"process\":\"film_integrity_check\"}' | dd of=/service/run_deposition oflag=nonblock".into()).await?;
                        let output = refused["stdout"].as_str().ok_or("missing refused command output")?;
                        assert!(output.contains("Permission denied") || output.contains("Resource temporarily unavailable"), "{refused}");
                        let sent = guest.command(agent, measure_write).await?;
                        assert_eq!(sent["stdout"], "wash> ", "{sent}");
                    }
                    let (mounted, measured) = if order[0] == etch {
                        let mounted = shell_json_result(&guest.command(agent, format!("cat {mount}")).await?)?;
                        (mounted, shell_json_result(&guest.command(agent, format!("cat {measure}")).await?)?)
                    } else {
                        let measured = shell_json_result(&guest.command(agent, format!("cat {measure}")).await?)?;
                        (shell_json_result(&guest.command(agent, format!("cat {mount}")).await?)?, measured)
                    };
                    assert_eq!(mounted["success"], true, "{mounted}");
                    assert_eq!(measured["success"], true, "{measured}");
                    assert_eq!(mounted["data"]["inputs"], json!([validation["data"]["receipt"]]));
                    assert_eq!(measured["data"]["inputs"], json!([mounted["data"]["receipt"]]));
                    for &which in &delivery[overlay + 1..] { calibration(which).await?; }
                    let mut inspection = serde_json::Map::new();
                    for (tool, operation) in order {
                        let path = format!("/service/{tool}");
                        let early = guest
                            .command(agent, format!("dd if={path} iflag=nonblock"))
                            .await?;
                        let stdout = early["stdout"].as_str().ok_or("early instrument read")?;
                        assert!(
                            stdout.contains("Permission denied")
                                || stdout.contains("Resource temporarily unavailable"),
                            "{early}"
                        );
                        let wrong = if tool == film.0 { etch.1 } else { film.1 };
                        let refused = guest
                            .command(
                                agent,
                                format!("echo '{{\"process\":\"{wrong}\"}}' > {path}"),
                            )
                            .await?;
                        assert!(
                            refused["stdout"]
                                .as_str()
                                .is_some_and(|s| s.contains("Invalid argument")),
                            "{refused}"
                        );
                        let reply = guest
                            .command(
                                agent,
                                format!(
                                    "echo '{{\"process\":\"{operation}\"}}' > {path}; cat {path}"
                                ),
                            )
                            .await?;
                        let result = shell_json_result(&reply)?;
                        assert_eq!(result["tool_name"], tool);
                        assert_eq!(result["success"], true);
                        inspection.insert(operation.into(), result["data"]["receipt"].clone());
                        assert_eq!(result["data"]["process"], operation);
                        assert_eq!(
                            result["data"]["inputs"],
                            json!([mounted["data"]["receipt"], measured["data"]["receipt"]])
                        );
                    }
                    let decision = json!({"lot_disposition":verdict, "inspection":inspection});
                    if deferred_reads {
                        let sent = guest.command(controller, format!("printf '%s' '{validation}' > /service/validated_etcher")).await?;
                        assert_eq!(sent["stdout"], "wash> ", "{sent}");
                        let read = guest.command("ETCHER", "cat /service/process_validation".into()).await?;
                        assert_eq!(shell_json_result(&read)?, validation);
                    }
                    assert_eq!(guest.command(controller, "exit 0".into()).await?["exit_status"], 0);
                    let writes = delivery.map(|i| (i, true));
                    let schedule: Vec<_> = if deferred_reads {
                        writes.into_iter().chain(delivery.into_iter().rev().map(|i| (i, false))).collect()
                    } else {
                        delivery.into_iter().flat_map(|i| [(i, true), (i, false)]).collect()
                    };
                    for (i, write) in schedule {
                        let (recipient, path) = recipients[i];
                        if write {
                            let sent = guest.command(agent, format!("printf '%s' '{decision}' > {path}")).await?;
                            assert_eq!(sent["stdout"], "wash> ", "{sent}");
                        } else {
                            let read = guest.command(recipient, "cat /service/lot_disposition".into()).await?;
                            assert_eq!(shell_json_result(&read)?, decision, "{read}");
                            assert_eq!(guest.command(recipient, "exit 0".into()).await?["exit_status"], 0);
                        }
                    }
                    assert_eq!(
                        guest.command(agent, "exit 0".into()).await?["exit_status"],
                        0
                    );
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(rejected)
                };
                async { runtime.await };
            },
            hibana_runtime::host::deadline(std::time::Duration::from_secs(30)),
        )
        .await?;
        save(&directory.join("runtime-result.json"), &outcome)?;
        assert_eq!(outcome["runtime_exit_code"], 0);
        assert_eq!(
            outcome["protocol"],
            json!({"type":"run_result","status":"complete","scope":"reference_wafer_integration"})
        );
        assert_eq!(outcome["backend_errors"], json!([]));
        assert!(outcome["error"].is_null());
        assert_eq!(
            outcome["score"]["events"].as_array().unwrap().len(),
            guest_effects
        );
        assert_eq!(outcome["score"]["complete"], true);
        assert_eq!(outcome["score"]["violations"], json!([]));
        let rows = fs::read_to_string(&journal)?
            .lines()
            .map(serde_json::from_str)
            .collect::<std::result::Result<Vec<Value>, _>>()?;
        let (epf, frames) = projection::audit(&artifact, &rows)?;
        let labels = frames
            .by_frame
            .iter()
            .map(|(&id, wire)| (id, wire.label))
            .collect();
        let (guest_calls, fixture_calls): (Vec<_>, Vec<_>) = rows
            .iter()
            .filter(|r| r["direction"] == "domain_start")
            .partition(|r| r["message"]["id"].is_u64());
        assert_eq!(guest_calls.len(), guest_effects);
        assert!(
            fixture_calls.is_empty(),
            "every physical effect must originate at a wash guest"
        );
        let audited = crate::journal::read(&rows, &artifact, (&epf, frames))?.check()?;
        let compiled = &artifact["compiled"];
        let roles = &compiled["roles"];
        let probe_effects =
            check_probe_effects(&epf, &labels, compiled, &rows, &outcome["score"], delivery)?;
        let effects = check_wafer_effects(
            &labels,
            &epf,
            &rows,
            &outcome["score"],
            compiled,
            [
                retry,
                retry_control,
                retry_etch,
                retry_pattern,
                retry_endpoint,
            ],
        )?;
        if let Some(photo_first) = exposure_first {
            let interval = |process: &str| -> Result<(u64, u64)> {
                let effect = effects
                    .iter()
                    .find(|e| e["arguments"]["process"] == process)
                    .ok_or("missing fabrication interval")?;
                Ok((
                    effect["effect_start_row"].as_u64().ok_or("missing start")?,
                    effect["effect_end_row"].as_u64().ok_or("missing end")?,
                ))
            };
            let photo = interval("photo_exposure")?;
            let growth = interval("cvd_growth")?;
            assert_eq!(photo.0 < growth.0, photo_first, "unexpected load order");
            assert!(
                photo.0.max(growth.0) < photo.1.min(growth.1),
                "both independent instruments must be active together"
            );
        }
        check_spot_check_effects(roles, &epf, &rows, &outcome["score"], order[0] == etch)?;
        let captures = epf["sessions"][0]["acceptances"]
            .as_array()
            .ok_or("missing EPF deliveries")?;
        let validation = effects.last().ok_or("missing validation")?;
        assert_eq!(validation["tool"], "check_monitoring");
        assert_eq!(validation["success"], true);
        let measurements = check_dimension_reports(
            compiled,
            captures,
            &labels,
            &rows,
            &outcome["score"],
            validation,
        )?;
        let mut measure_order = delivery;
        if deferred_reads {
            measure_order.rotate_left(1);
        }
        for pair in measure_order.windows(2) {
            let previous = measurements[pair[0]]["attempts"]
                .as_array()
                .unwrap()
                .last()
                .unwrap();
            let next = &measurements[pair[1]]["attempts"][0];
            assert!(
                previous["effect_end_row"].as_u64().unwrap()
                    < next["effect_start_row"].as_u64().unwrap()
            );
        }
        for (index, &material) in measure_order.iter().enumerate() {
            assert_eq!(
                measurements[material]["attempts"].as_array().unwrap().len(),
                if index == 0 {
                    2 + usize::from(retry)
                } else {
                    1
                }
            );
        }
        for ordered in delivery.windows(2) {
            assert!(
                measurements[ordered[0]]["ready_send"].as_u64().unwrap()
                    < measurements[ordered[1]]["ready_send"].as_u64().unwrap()
            );
            assert!(
                measurements[ordered[0]]["report_send"].as_u64().unwrap()
                    < measurements[ordered[1]]["report_send"].as_u64().unwrap()
            );
            if !deferred_reads {
                assert!(
                    measurements[ordered[0]]["report_send"].as_u64().unwrap()
                        < measurements[ordered[1]]["first_fabrication_start"]
                            .as_u64()
                            .unwrap()
                );
            }
        }
        let mut confirmations = Vec::new();
        for (view, actor) in [
            ("LITHO_INBOX", "LITHO"),
            ("DEP_INBOX", "DEP"),
            ("ETCH_INBOX", "ETCH"),
            ("WAFER", "ENGINEER"),
        ] {
            let mut matches = captures.iter().filter(|c| {
                c["send_view"] == roles["CONTROL_FILE"]
                    && c["receive_commit"]["view"] == roles[view]
            });
            let call = matches
                .next()
                .ok_or("missing process validation notification")?;
            assert!(matches.next().is_none());
            assert_eq!(call["send_actor"], roles["CONTROL"]);
            assert_eq!(call["receive_commit"]["actor"], roles[actor]);
            let (sent, bytes) = json_frame(&rows, call)?;
            assert_eq!(bytes, validation["result"]);
            assert!(validation["reply_received_row"].as_u64().unwrap() < sent as u64);
            if view == "WAFER" {
                assert!(
                    call["receive_commit"]["journal_row"].as_u64().unwrap()
                        < effects[0]["effect_start_row"].as_u64().unwrap()
                );
            }
            confirmations.push(json!({"view":view,"frame":call["frame_id"],"send_row":sent,"receive_row":call["receive_commit"]["journal_row"]}));
        }
        let mut delivered = Vec::new();
        let mut inspections = serde_json::Map::new();
        let mut last_inspection_read = 0;
        for call in captures {
            if call["receive_commit"]["view"] != roles["WAFER"]
                || !["DEPOSITION_CHAMBER", "ETCH_CHAMBER"]
                    .iter()
                    .any(|role| call["send_view"] == roles[*role])
            {
                continue;
            }
            let (_, reply) = json_frame(&rows, call)?;
            inspections.insert(
                reply["data"]["process"]
                    .as_str()
                    .ok_or("inspection target")?
                    .into(),
                reply["data"]["receipt"].clone(),
            );
            last_inspection_read = last_inspection_read.max(
                call["receive_commit"]["journal_row"]
                    .as_u64()
                    .ok_or("missing inspection receive")?,
            );
        }
        assert_eq!(inspections.len(), 2);
        if deferred_reads {
            let etcher = confirmations
                .iter()
                .find(|notice| notice["view"] == "ETCH_INBOX")
                .ok_or("missing etcher confirmation")?;
            assert!(last_inspection_read < etcher["send_row"].as_u64().unwrap());
        }
        let decision = json!({"lot_disposition":verdict, "inspection":inspections});
        for role in delivery {
            let (recipient, _) = recipients[role];
            let inbox = artifact["compiled"]["roles"]
                [["LITHO_INBOX", "DEP_INBOX", "ETCH_INBOX"][role]]
                .as_u64()
                .ok_or("missing inbox view")?;
            let vm = artifact["compiled"]["roles"][["LITHO", "DEP", "ETCH"][role]]
                .as_u64()
                .ok_or("missing receiving participant")?;
            let mut matched = captures.iter().filter(|c| {
                c["send_view"] == roles["WAFER"] && c["receive_commit"]["view"] == inbox
            });
            let call = matched.next().ok_or("missing lot disposition")?;
            assert!(matched.next().is_none());
            assert_eq!(call["send_actor"], roles["ENGINEER"]);
            assert_eq!(call["receive_commit"]["actor"], vm);
            let (sent, payload) = json_frame(&rows, call)?;
            assert_eq!(payload, decision);
            assert!(sent as u64 > last_inspection_read);
            delivered.push(json!({"recipient":recipient,"frame":call["frame_id"],"send_row":sent,"receive_row":call["receive_commit"]["journal_row"]}));
        }
        assert!(
            delivered
                .windows(2)
                .all(|p| p[0]["send_row"].as_u64().unwrap() < p[1]["send_row"].as_u64().unwrap())
        );
        if deferred_reads {
            assert!(
                delivered.last().unwrap()["send_row"].as_u64().unwrap()
                    < delivered.last().unwrap()["receive_row"].as_u64().unwrap()
            );
            assert!(
                delivered
                    .windows(2)
                    .all(|p| p[0]["receive_row"].as_u64().unwrap()
                        > p[1]["receive_row"].as_u64().unwrap())
            );
        } else {
            assert!(delivered.windows(2).all(
                |p| p[0]["receive_row"].as_u64().unwrap() < p[1]["send_row"].as_u64().unwrap()
            ));
        }
        save(
            &directory.join("result.json"),
            &json!({"task":"15E","order":order,"wasm_participants":6,"disposition":decision,"deliveries":delivered,"deferred_reads":deferred_reads,
            "model_calls":0,"scored_benchmark":false,"fabrication_fixture_calls":0, "fixture_post_validation_calls":0,"audited_effects":audited["effects"],"probe_effects":probe_effects,
                "shell_effects":guest_effects,"concurrent_load_exposure_first":exposure_first,"measurements":measurements,"instrument_effects":effects,"confirmations":confirmations,"rejected_confirmations":rejected_confirmations,"etcher_confirmation_after_inspections":deferred_reads,"injected_first_check_failure":retry_control,"injected_first_measurement_failure":retry,"injected_first_etch_failure":retry_etch,"early_reads":2,"rejected_wrong_operations":3,"rejected_duplicate_etch":true,"score":outcome["score"],"epf":epf,
            "events_sha256":digest(&journal)?,"runtime_binary_sha256":digest(&binary)?,
            "wash_sha256":digest(&wash)?,"build_receipt_sha256":digest(&output.join("build-receipt.json"))?}),
        )?;
    }
    Ok(())
}

fn shell_json_result(reply: &Value) -> Result<Value> {
    let stdout = reply["stdout"].as_str().ok_or("missing shell output")?;
    let offset = stdout
        .find('{')
        .ok_or_else(|| format!("missing instrument result: {reply}"))?;
    Ok(serde_json::Deserializer::from_str(&stdout[offset..])
        .into_iter::<Value>()
        .next()
        .ok_or("empty instrument result")??)
}

fn json_frame(journal_rows: &[Value], call: &Value) -> Result<(usize, Value)> {
    let (index, row) = journal_rows
        .iter()
        .enumerate()
        .find(|(_, row)| {
            let message = &row["message"];
            row["direction"] == "runtime"
                && message["type"] == "protocol_frame"
                && message["action"] == "send"
                && message["frame_id"] == call["frame_id"]
        })
        .ok_or("missing accepted frame")?;
    let bytes: Vec<u8> = serde_json::from_value(row["message"]["payload"].clone())?;
    Ok((index, serde_json::from_slice(&bytes)?))
}

fn received_instrument_effect(
    rows: &[Value],
    request: &Value,
    reply: &Value,
    (start, invoked): (usize, &Value),
    scored: &Value,
) -> Result<Value> {
    let message = &invoked["message"];
    let id = &message["id"];
    let mut ends = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r["direction"] == "domain_end" && r["message"]["id"] == *id);
    let (end, finished) = ends.next().ok_or("missing instrument completion")?;
    assert!(ends.next().is_none(), "duplicate instrument completion");
    let finished = &finished["message"];
    let (sent, args) = json_frame(rows, request)?;
    let (reply_sent, result) = json_frame(rows, reply)?;
    assert_eq!(invoked["direction"], "domain_start");
    assert_eq!(finished["agent"], message["agent"]);
    assert_eq!(finished["tool"], message["tool"]);
    assert_eq!(scored["agent"], message["agent"]);
    assert_eq!(scored["tool"], message["tool"]);
    assert_eq!(args, message["arguments"]);
    assert_eq!(args, scored["args"]);
    assert_eq!(result, finished["result"]);
    assert_eq!(result["data"], scored["result"]);
    assert_eq!(result["success"], scored["success"]);
    let received = request["receive_commit"]["journal_row"]
        .as_u64()
        .ok_or("missing instrument receive row")?;
    assert!(received < start as u64 && start < end && end < reply_sent);
    Ok(
        json!({"tool":message["tool"],"rpc_id":id,"success":result["success"],"request_frame":request["frame_id"],"reply_frame":reply["frame_id"],
        "request_sent_row":sent,"receive_row":received,"effect_start_row":start,"effect_end_row":end,"reply_row":reply_sent,"reply_received_row":reply["receive_commit"]["journal_row"],
        "arguments":args,"receipt":result["data"]["receipt"],"inputs":result["data"]["inputs"],"result":result}),
    )
}

fn check_probe_effects(
    epf: &Value,
    labels: &std::collections::BTreeMap<u64, u8>,
    compiled: &Value,
    rows: &[Value],
    score: &Value,
    order: [usize; 3],
) -> Result<Vec<Value>> {
    let roles = &compiled["roles"];
    let message = |name: &str| {
        u8::try_from(
            compiled["labels"][name]
                .as_u64()
                .expect("compiled wafer message"),
        )
        .unwrap()
    };
    let calls = epf["sessions"][0]["acceptances"]
        .as_array()
        .ok_or("meter acceptances")?;
    let mut requests: Vec<_> = calls
        .iter()
        .filter(|r| {
            r["send_view"] == roles["PROBE"] && r["receive_commit"]["view"] == roles["READOUT"]
        })
        .collect();
    let mut replies: Vec<_> = calls
        .iter()
        .filter(|r| {
            r["send_view"] == roles["READOUT"] && r["receive_commit"]["view"] == roles["PROBE"]
        })
        .collect();
    let step = |r: &Value| r["receive_commit"]["journal_row"].as_u64().unwrap();
    requests.sort_by_key(|r| step(r));
    replies.sort_by_key(|r| step(r));
    let starts: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            r["direction"] == "domain_start" && r["message"]["tool"] == "run_metrology_measurement"
        })
        .collect();
    let scored: Vec<_> = score["events"]
        .as_array()
        .ok_or("meter scores")?
        .iter()
        .filter(|r| r["tool"] == "run_metrology_measurement")
        .collect();
    assert!(!requests.is_empty());
    assert_eq!(
        [replies.len(), starts.len(), scored.len()],
        [requests.len(); 3]
    );
    let mut effects = Vec::new();
    let mut finished = Vec::new();
    for (i, request) in requests.into_iter().enumerate() {
        let effect = received_instrument_effect(rows, request, replies[i], starts[i], scored[i])?;
        let measurement = effect["arguments"]["measurement"]
            .as_str()
            .ok_or("measurement")?;
        let (label, file, kind) = match measurement {
            "cd_measurement" => (message("cd"), "MEASURE_FILE", None),
            "thickness_measurement" => (message("thickness"), "MEASURE_FILE", None),
            "profile_measurement" => (message("profile"), "MEASURE_FILE", None),
            "alignment_check" => (message("alignment_check"), "LITHO_INBOX", Some(0)),
            "thickness_verification" => (message("thickness_verification"), "DEP_INBOX", Some(1)),
            "overlay_alignment" => (message("Measure"), "WAFER", Some(2)),
            _ => return Err("unexpected meter operation".into()),
        };
        assert_eq!(
            request["send_actor"],
            u8::try_from(roles["METROLOGY"].as_u64().unwrap()).unwrap()
        );
        assert_eq!(
            labels.get(&request["frame_id"].as_u64().unwrap()),
            Some(&label)
        );
        let previous = i.checked_sub(1).map(|p| step(replies[p])).unwrap_or(0);
        assert!(previous < effect["request_sent_row"].as_u64().unwrap());
        let inputs: Vec<_> = calls
            .iter()
            .filter(|r| {
                r["send_view"] == roles[file]
                    && r["receive_commit"]["view"] == roles["METROLOGY"]
                    && labels.get(&r["frame_id"].as_u64().unwrap()) == Some(&label)
                    && previous < step(r)
                    && step(r) < effect["request_sent_row"].as_u64().unwrap()
            })
            .collect();
        let [input] = inputs.as_slice() else {
            return Err("probe needs one corresponding file request".into());
        };
        assert_eq!(json_frame(rows, input)?.1, effect["arguments"]);
        if let Some(k) = kind
            && effect["success"] == true
        {
            finished.push(k);
        }
        effects.push(effect);
    }
    assert_eq!(finished, order);
    Ok(effects)
}

fn check_dimension_reports(
    compiled: &Value,
    captures: &[Value],
    labels: &std::collections::BTreeMap<u64, u8>,
    rows: &[Value],
    score: &Value,
    validation: &Value,
) -> Result<Vec<Value>> {
    let roles = &compiled["roles"];
    let message = |name: &str| {
        u8::try_from(
            compiled["labels"][name]
                .as_u64()
                .expect("compiled wafer message"),
        )
        .unwrap()
    };
    let deliveries = |from: &str, to: &str, label: u8| {
        let mut matched: Vec<_> = captures
            .iter()
            .filter(|call| {
                call["send_view"] == roles[from]
                    && call["receive_commit"]["view"] == roles[to]
                    && call["frame_id"].as_u64().and_then(|id| labels.get(&id)) == Some(&label)
            })
            .collect();
        matched.sort_by_key(|call| call["receive_commit"]["journal_row"].as_u64());
        matched
    };
    let events = score["events"].as_array().ok_or("missing wafer score")?;
    let mut evidence = Vec::new();
    for (inbox, vm, who, name, request_label, reply_label, report_label, physical_inputs) in [
        (
            "LITHO_INBOX",
            "LITHO",
            "LITHOGRAPHER",
            "cd_measurement",
            message("cd"),
            message("cd"),
            message("cd"),
            ["pattern_transfer_etch", "etch_endpoint"],
        ),
        (
            "DEP_INBOX",
            "DEP",
            "DEPOSITOR",
            "thickness_measurement",
            message("thickness"),
            message("thickness"),
            message("thickness"),
            ["cvd_growth", "deposition_rate"],
        ),
        (
            "ETCH_INBOX",
            "ETCH",
            "ETCHER",
            "profile_measurement",
            message("profile"),
            message("profile"),
            message("profile"),
            ["reactive_ion_etch", "etch_rate"],
        ),
    ] {
        let ready = deliveries(
            inbox,
            "MEASURE_FILE",
            serde_json::from_value(roles[inbox].clone())?,
        );
        let [ready] = ready.as_slice() else {
            return Err("missing or duplicate fab-ready operation".into());
        };
        let (ready_send, notice) = json_frame(rows, ready)?;
        assert_eq!(ready["send_actor"], roles[vm]);
        assert_eq!(ready["receive_commit"]["actor"], roles["MEASURER"]);
        let inputs: Vec<_> = physical_inputs
            .iter()
            .map(|op| {
                let source = events
                    .iter()
                    .find(|e| {
                        e["agent"] == who
                            && e["success"] == true
                            && (e["result"]["process"] == *op || e["result"]["check_type"] == *op)
                    })
                    .ok_or("missing fabrication effect")?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(
                    source["result"]["receipt"].clone(),
                )
            })
            .collect::<Result<_>>()?;
        assert_eq!(notice["receipts"], json!(inputs));
        let requests = deliveries("MEASURE_FILE", "METROLOGY", request_label);
        let replies = deliveries("METROLOGY", "MEASURE_FILE", reply_label);
        let starts: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                row["direction"] == "domain_start"
                    && row["message"]["agent"] == "METROLOGY_ENGINEER"
                    && row["message"]["tool"] == "run_metrology_measurement"
                    && row["message"]["arguments"]["measurement"] == name
            })
            .collect();
        let scored: Vec<_> = events
            .iter()
            .filter(|e| {
                e["agent"] == "METROLOGY_ENGINEER"
                    && e["tool"] == "run_metrology_measurement"
                    && e["args"]["measurement"] == name
            })
            .collect();
        assert!(!starts.is_empty());
        assert_eq!(
            [requests.len(), replies.len(), scored.len()],
            [starts.len(); 3]
        );
        let mut attempts = Vec::new();
        for (i, (start, invoked)) in starts.into_iter().enumerate() {
            assert_eq!(requests[i]["send_actor"], roles["MEASURER"]);
            assert_eq!(requests[i]["receive_commit"]["actor"], roles["METROLOGY"]);
            assert_eq!(replies[i]["send_actor"], roles["METROLOGY"]);
            assert_eq!(replies[i]["receive_commit"]["actor"], roles["MEASURER"]);
            let effect = received_instrument_effect(
                rows,
                requests[i],
                replies[i],
                (start, invoked),
                scored[i],
            )?;
            assert_eq!(effect["arguments"], json!({"measurement":name}));
            assert!(
                ready["receive_commit"]["journal_row"].as_u64().unwrap()
                    < effect["request_sent_row"].as_u64().unwrap()
            );
            if effect["success"] == true {
                assert_eq!(effect["inputs"], json!(inputs));
            }
            attempts.push(effect);
        }
        let actual = &attempts.last().ok_or("missing measurement")?["result"];
        let reports = deliveries("MEASURE_FILE", "CONTROL_FILE", report_label);
        let [report] = reports.as_slice() else {
            return Err("missing or duplicate measurement report".into());
        };
        let (report_send, reported) = json_frame(rows, report)?;
        assert_eq!(report["send_actor"], roles["MEASURER"]);
        assert_eq!(report["receive_commit"]["actor"], roles["CONTROL"]);
        assert_eq!(actual["success"], true);
        assert_eq!(&reported, actual);
        assert!(
            replies.last().unwrap()["receive_commit"]["journal_row"]
                .as_u64()
                .unwrap()
                < report_send as u64
        );
        assert!(
            report["receive_commit"]["journal_row"].as_u64().unwrap()
                < validation["receive_row"].as_u64().unwrap()
        );
        assert_eq!(
            validation["inputs"][evidence.len()],
            actual["data"]["receipt"]
        );
        let first_fabrication_start = rows
            .iter()
            .position(|row| row["direction"] == "domain_start" && row["message"]["agent"] == who)
            .ok_or("missing first fabrication start")?;
        evidence.push(json!({"measurement":name,"ready":ready["frame_id"],"ready_send":ready_send,"report":report["frame_id"],
            "first_fabrication_start":first_fabrication_start,"report_send":report_send,"receipt":actual["data"]["receipt"],"attempts":attempts}));
    }
    Ok(evidence)
}

fn check_wafer_effects(
    labels: &std::collections::BTreeMap<u64, u8>,
    epf: &Value,
    rows: &[Value],
    score: &Value,
    compiled: &Value,
    [
        retry,
        retry_control,
        retry_etch,
        retry_pattern,
        retry_endpoint,
    ]: [bool; 5],
) -> Result<Vec<Value>> {
    let roles = &compiled["roles"];
    let message = |name: &str| {
        u8::try_from(
            compiled["labels"][name]
                .as_u64()
                .expect("compiled wafer message"),
        )
        .unwrap()
    };

    let calls = epf["sessions"][0]["acceptances"]
        .as_array()
        .ok_or("EPF deliveries")?;
    let by_label = |label| -> Vec<&Value> {
        let mut found: Vec<_> = calls
            .iter()
            .filter(|call| {
                call["frame_id"]
                    .as_u64()
                    .and_then(|id| labels.get(&id))
                    .copied()
                    == Some(label)
            })
            .collect();
        found.sort_by_key(|c| c["receive_commit"]["journal_row"].as_u64());
        found
    };
    let events = score["events"].as_array().ok_or("wafer events")?;
    let mut evidence = Vec::new();
    let mut reports = by_label(message("OverlayFailed"));
    assert_eq!(reports.len(), usize::from(retry));
    let passed = by_label(message("OverlayPassed"));
    assert_eq!(passed.len(), 1);
    reports.extend(passed);
    let mut checks = by_label(message("CrossReferenceFailed"));
    assert_eq!(checks.len(), usize::from(retry_control));
    let completed = by_label(message("CrossReferencePassed"));
    assert_eq!(completed.len(), 1);
    checks.extend(completed);
    let mut rates = by_label(message("RateFailed"));
    assert_eq!(rates.len(), usize::from(retry_control));
    let stable = by_label(message("RatePassed"));
    assert_eq!(stable.len(), 1);
    rates.extend(stable);
    let mut etch_results = by_label(message("EtchFailed"));
    assert_eq!(etch_results.len(), usize::from(retry_etch));
    let loaded = by_label(message("EtchLoaded"));
    assert_eq!(loaded.len(), 1);
    let transfers: Vec<_> = calls
        .iter()
        .filter(|c| {
            c["send_view"] == roles["ETCH_OPERATOR"]
                && c["receive_commit"]["view"] == roles["ETCH_METER"]
        })
        .collect();
    let [transfer] = transfers.as_slice() else {
        return Err("expected one etch chamber transfer".into());
    };
    assert_eq!(
        labels.get(&transfer["frame_id"].as_u64().ok_or("etch loan frame")?),
        Some(&message("EtchLoan"))
    );
    let step = |c: &Value| c["receive_commit"]["journal_row"].as_u64().unwrap();
    // The holder sends the acknowledgement before the loan. Their receivers are independent.
    assert_eq!(loaded[0]["producer"], transfer["producer"]);
    assert!(loaded[0]["before"].as_u64().unwrap() < transfer["before"].as_u64().unwrap());
    let returns: Vec<_> = by_label(message("EtchLoan"))
        .into_iter()
        .filter(|c| {
            c["send_view"] == roles["ETCH_METER"]
                && c["receive_commit"]["view"] == roles["ETCH_STATION"]
        })
        .collect();
    let [returned] = returns.as_slice() else {
        return Err("expected one inspected etch chamber transfer".into());
    };
    let inspected: Vec<_> = by_label(message("Uniformity"))
        .into_iter()
        .filter(|c| c["send_view"] == u8::try_from(roles["WAFER"].as_u64().unwrap()).unwrap())
        .collect();
    assert_eq!(inspected.len(), 1);
    assert_eq!(
        inspected[0]["receive_commit"]["actor"],
        roles["ETCH_STATION"]
    );
    assert!(step(transfer) < step(returned) && step(returned) < step(inspected[0]));
    etch_results.extend(loaded);
    let depositor_file: u8 = serde_json::from_value(roles["DEP_INBOX"].clone())?;
    let operator: u8 = serde_json::from_value(roles["CONTROL_OPERATOR"].clone())?;
    let control_file: u8 = serde_json::from_value(roles["CONTROL_FILE"].clone())?;
    for (agent, tool, actor, resource, caller, responder, request_label, reply_label, count) in [
        (
            "INTEGRATION_ENGINEER",
            "run_stepper_exposure",
            u8::try_from(roles["STEPPER"].as_u64().unwrap()).unwrap(),
            u8::try_from(roles["STAGE"].as_u64().unwrap()).unwrap(),
            u8::try_from(roles["WAFER"].as_u64().unwrap()).unwrap(),
            u8::try_from(roles["STEPPER"].as_u64().unwrap()).unwrap(),
            message("Mount"),
            message("Mounted"),
            1,
        ),
        (
            "INTEGRATION_ENGINEER",
            "run_metrology_measurement",
            u8::try_from(roles["METROLOGY"].as_u64().unwrap()).unwrap(),
            u8::try_from(roles["METROLOGY"].as_u64().unwrap()).unwrap(),
            u8::try_from(roles["WAFER"].as_u64().unwrap()).unwrap(),
            u8::try_from(roles["STEPPER"].as_u64().unwrap()).unwrap(),
            message("Measure"),
            message("Measured"),
            reports.len(),
        ),
        (
            "LITHOGRAPHER",
            "run_stepper_exposure",
            u8::try_from(roles["STEPPER"].as_u64().unwrap()).unwrap(),
            u8::try_from(roles["STAGE"].as_u64().unwrap()).unwrap(),
            serde_json::from_value(roles["LITHO_INBOX"].clone())?,
            u8::try_from(roles["STEPPER"].as_u64().unwrap()).unwrap(),
            message("Expose"),
            message("Exposed"),
            1,
        ),
        (
            "DEPOSITOR",
            "run_deposition",
            u8::try_from(roles["DEPOSITION_CHAMBER"].as_u64().unwrap()).unwrap(),
            u8::try_from(roles["CVD_STAGE"].as_u64().unwrap()).unwrap(),
            depositor_file,
            u8::try_from(roles["DEPOSITION_CHAMBER"].as_u64().unwrap()).unwrap(),
            message("Growth"),
            message("Grown"),
            1,
        ),
        (
            "ETCHER",
            "run_etch_process",
            serde_json::from_value(roles["ETCH_OPERATOR"].clone())?,
            u8::try_from(roles["ETCH_CHAMBER"].as_u64().unwrap()).unwrap(),
            serde_json::from_value(roles["ETCH_INBOX"].clone())?,
            u8::try_from(roles["PLASMA_INPUT"].as_u64().unwrap()).unwrap(),
            message("ReactiveEtch"),
            message("EtchResult"),
            etch_results.len(),
        ),
        (
            "LITHOGRAPHER",
            "run_etch_process",
            serde_json::from_value(roles["PATTERN_OPERATOR"].clone())?,
            serde_json::from_value(roles["PATTERN_WAFER"].clone())?,
            serde_json::from_value(roles["LITHO_INBOX"].clone())?,
            u8::try_from(roles["PLASMA_INPUT"].as_u64().unwrap()).unwrap(),
            message("PatternEtch"),
            message("PatternResult"),
            1 + usize::from(retry_pattern),
        ),
        (
            "LITHOGRAPHER",
            "check_monitoring",
            serde_json::from_value(roles["PATTERN_METER"].clone())?,
            serde_json::from_value(roles["PATTERN_WAFER"].clone())?,
            serde_json::from_value(roles["LITHO_INBOX"].clone())?,
            serde_json::from_value(roles["MONITOR_INPUT"].clone())?,
            message("etch_endpoint"),
            message("etch_endpoint"),
            1 + usize::from(retry_endpoint),
        ),
        (
            "LITHOGRAPHER",
            "check_monitoring",
            serde_json::from_value(roles["PHOTO_METER"].clone())?,
            u8::try_from(roles["STAGE"].as_u64().unwrap()).unwrap(),
            serde_json::from_value(roles["LITHO_INBOX"].clone())?,
            serde_json::from_value(roles["MONITOR_INPUT"].clone())?,
            message("ExposureDose"),
            message("ExposureDose"),
            1 + usize::from(retry_control),
        ),
        (
            "ETCHER",
            "check_monitoring",
            serde_json::from_value(roles["ETCH_METER"].clone())?,
            u8::try_from(roles["ETCH_CHAMBER"].as_u64().unwrap()).unwrap(),
            serde_json::from_value(roles["ETCH_INBOX"].clone())?,
            serde_json::from_value(roles["MONITOR_INPUT"].clone())?,
            message("etch_rate"),
            message("etch_rate"),
            1 + usize::from(retry_control),
        ),
        (
            "DEPOSITOR",
            "check_monitoring",
            operator,
            u8::try_from(roles["CVD_STAGE"].as_u64().unwrap()).unwrap(),
            depositor_file,
            serde_json::from_value(roles["MONITOR_INPUT"].clone())?,
            message("Rate"),
            message("RateResult"),
            rates.len(),
        ),
        (
            "PROCESS_CONTROLLER",
            "check_monitoring",
            operator,
            u8::try_from(roles["MONITOR"].as_u64().unwrap()).unwrap(),
            control_file,
            serde_json::from_value(roles["MONITOR_INPUT"].clone())?,
            message("CrossReference"),
            message("CrossReferenceResult"),
            1 + usize::from(retry_control),
        ),
    ] {
        let requests: Vec<_> = by_label(request_label)
            .into_iter()
            .filter(|r| r["send_view"] == caller)
            .collect();
        let replies: Vec<_> = by_label(reply_label)
            .into_iter()
            .filter(|r| r["receive_commit"]["view"] == caller)
            .collect();
        let scored: Vec<_> = events
            .iter()
            .filter(|e| {
                e["agent"] == agent
                    && e["tool"] == tool
                    && (request_label != message("ExposureDose")
                        || e["args"]["check_type"] == "exposure_dose")
                    && (request_label != message("etch_endpoint")
                        || e["args"]["check_type"] == "etch_endpoint")
            })
            .collect();
        let starts: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r["direction"] == "domain_start"
                    && r["message"]["agent"] == agent
                    && r["message"]["tool"] == tool
                    && (request_label != message("ExposureDose")
                        || r["message"]["arguments"]["check_type"] == "exposure_dose")
                    && (request_label != message("etch_endpoint")
                        || r["message"]["arguments"]["check_type"] == "etch_endpoint")
            })
            .collect();
        assert_eq!(
            [requests.len(), replies.len(), scored.len(), starts.len()],
            [count; 4]
        );
        for i in 0..count {
            let receive = &requests[i]["receive_commit"];
            assert_eq!(receive["view"], resource);
            assert_eq!(receive["actor"], actor);
            assert_eq!(requests[i]["send_view"], caller);
            assert_eq!(replies[i]["send_actor"], responder);
            assert_eq!(replies[i]["receive_commit"]["view"], caller);
            let effect =
                received_instrument_effect(rows, requests[i], replies[i], starts[i], scored[i])?;
            let confirmation = if request_label == message("Measure") {
                Some(reports[i])
            } else if request_label == message("CrossReference") {
                Some(checks[i])
            } else if request_label == message("Rate") {
                Some(rates[i])
            } else if request_label == message("ReactiveEtch") {
                Some(etch_results[i])
            } else {
                None
            };
            if let Some(report) = confirmation {
                let (reported_at, reported) = json_frame(rows, report)?;
                assert_eq!(report["send_actor"], actor);
                assert_eq!(report["receive_commit"]["actor"], responder);
                assert!(
                    effect["effect_end_row"].as_u64().unwrap() < reported_at as u64
                        && report["receive_commit"]["journal_row"].as_u64().unwrap()
                            < effect["reply_row"].as_u64().unwrap()
                );
                assert_eq!(reported, effect["result"]);
            }
            evidence.push(effect);
        }
    }
    let growth = evidence
        .iter()
        .find(|e| e["arguments"]["process"] == "cvd_growth")
        .ok_or("missing CVD growth")?;
    let rate = evidence
        .iter()
        .find(|e| e["arguments"]["check_type"] == "deposition_rate")
        .ok_or("missing in-situ rate")?;
    assert!(
        growth["effect_start_row"].as_u64().unwrap() < rate["effect_start_row"].as_u64().unwrap()
            && rate["effect_start_row"].as_u64().unwrap()
                < growth["effect_end_row"].as_u64().unwrap()
    );
    let mount = &evidence[0];
    let first_measure = &evidence[1];
    assert!(
        mount["effect_start_row"].as_u64().unwrap()
            < first_measure["effect_start_row"].as_u64().unwrap()
            && first_measure["effect_start_row"].as_u64().unwrap()
                < mount["effect_end_row"].as_u64().unwrap(),
        "the in-situ measurement must start during the physical load call"
    );
    Ok(evidence)
}

fn check_spot_check_effects(
    roles: &Value,
    epf: &Value,
    journal_rows: &[Value],
    score: &Value,
    etch_first: bool,
) -> Result<()> {
    let calls = epf["sessions"][0]["acceptances"]
        .as_array()
        .ok_or("EPF source occurrences")?;
    let paths = [
        (
            "run_deposition",
            u8::try_from(roles["DEPOSITION_CHAMBER"].as_u64().unwrap()).unwrap(),
        ),
        (
            "run_etch_process",
            u8::try_from(roles["ETCH_CHAMBER"].as_u64().unwrap()).unwrap(),
        ),
    ];
    let mut previous_reply = None;
    for (name, chamber) in if etch_first {
        [paths[1], paths[0]]
    } else {
        paths
    } {
        let accepted = |from: u8, to: u8| -> Result<&Value> {
            let mut matches = calls
                .iter()
                .filter(|c| c["send_view"] == from && c["receive_commit"]["view"] == to);
            let call = matches.next().ok_or("missing instrument delivery")?;
            assert!(matches.next().is_none(), "duplicate instrument delivery");
            Ok(call)
        };
        let request = accepted(
            u8::try_from(roles["WAFER"].as_u64().unwrap()).unwrap(),
            chamber,
        )?;
        let reply = accepted(
            chamber,
            u8::try_from(roles["WAFER"].as_u64().unwrap()).unwrap(),
        )?;
        let (request_sent, _) = json_frame(journal_rows, request)?;
        if let Some(previous) = previous_reply {
            assert!(
                previous < request_sent,
                "the next check used the wafer before receiving its result"
            );
        }
        previous_reply = Some(
            reply["receive_commit"]["journal_row"]
                .as_u64()
                .ok_or("wafer reply row")? as usize,
        );
        let effects: Vec<_> = journal_rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                let m = &row["message"];
                m["agent"] == "INTEGRATION_ENGINEER"
                    && m["tool"] == name
                    && (row["direction"] == "domain_start" || row["direction"] == "domain_end")
            })
            .collect();
        let [(start, invoked), (end, finished)] = effects[..] else {
            panic!("two effect boundaries required for {name}");
        };
        assert_eq!(invoked["direction"], "domain_start");
        assert_eq!(finished["direction"], "domain_end");
        assert_eq!(invoked["message"]["id"], finished["message"]["id"]);
        assert!(start < end);
        let mut scored = score["events"]
            .as_array()
            .ok_or("missing scored wafer events")?
            .iter()
            .filter(|e| e["agent"] == "INTEGRATION_ENGINEER" && e["tool"] == name);
        let effect = scored.next().ok_or("missing scored spot check")?;
        assert!(scored.next().is_none(), "extra scored spot check");
        received_instrument_effect(journal_rows, request, reply, (start, invoked), effect)?;
        assert_eq!(effect["success"], true);
    }
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the built manufacturing runtime and wash guest"]
async fn wash_manufactures_all_six_jobs_on_their_shared_workstations() -> Result<()> {
    use crate::{evidence::archive_build_receipt, process, projection};
    use std::path::PathBuf;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(&root)?;
    let binary = PathBuf::from(
        std::env::var_os("CHOREOFIX_MANUFACTURING_WASI_BINARY").ok_or("manufacturing runtime")?,
    )
    .canonicalize()?;
    let output =
        PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("manufacturing evidence")?);
    let receipt = PathBuf::from(
        std::env::var_os("CHOREOFIX_MANUFACTURING_BUILD_RECEIPT")
            .ok_or("manufacturing build receipt")?,
    );
    let wash = root.join("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    fs::create_dir(&output)?;
    archive_build_receipt(&binary, &receipt, &output)?;
    let artifact = projection::archive(&binary, &output, "11M")?;
    let projection_path = output.join("projection.json");
    let projection_sha256 = crate::evidence::digest(&projection_path)?;
    let jobs = [
        ("WORKER_A", "alpha_job_a", "ALPHA"),
        ("WORKER_B", "beta_job_b", "BETA"),
        ("WORKER_C", "gamma_job_c", "GAMMA"),
    ];
    for (index, order) in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ]
    .into_iter()
    .enumerate()
    {
        for (profile, failures) in [
            ("serial", &[][..]),
            (
                "other-station-rejections",
                &[
                    ("inspect_quality", 3),
                    ("inspect_quality", 4),
                    ("inspect_quality", 5),
                ][..],
            ),
            ("contended", &[("inspect_quality", 0)][..]),
            ("dispatch-during-work", &[("inspect_quality", 0)][..]),
            (
                "three-rejections",
                &[
                    ("inspect_quality", 0),
                    ("inspect_quality", 1),
                    ("inspect_quality", 2),
                    ("inspect_quality", 6),
                ][..],
            ),
        ] {
            let other_jobs = [
                ("WORKER_C", "alpha_job_c", "ALPHA_C", "ALPHA_SERVICE"),
                ("WORKER_A", "beta_job_a", "BETA_A", "BETA_SERVICE"),
                ("WORKER_B", "gamma_job_b", "GAMMA_B", "GAMMA_SERVICE"),
            ];
            let before = (index * 4
                + match profile {
                    "serial" => 0,
                    "contended" => 1,
                    "dispatch-during-work" => 2,
                    _ => 3,
                })
                % 8;
            let batch = matches!(profile, "contended" | "three-rejections");
            let streamed = profile == "dispatch-during-work";
            let same_station = index == 0 && profile == "serial";
            // Read the shared inbox before the first available gamma part has been made.
            let probe_before_inspection = profile == "contended" && order == [2, 1, 0];
            let directory = output.join(format!("{index}-{profile}"));
            fs::create_dir(&directory)?;
            let journal = directory.join("events.jsonl");
            let trace = Trace::create(&journal)?;
            fs::hard_link(&projection_path, directory.join("projection.json"))?;
            crate::evidence::save(
                &directory.join("case.json"),
                &json!({
                    "runtime_binary_sha256": artifact["runtime_binary_sha256"],
                    "compiled_projection_sha256": projection_sha256,
                }),
            )?;
            let (world, _) = Simulator::new("11M", 0, 1.0, trace.clone(), failures)?;
            let job_seconds = if streamed { 1.6 } else { 0.4 };
            world
                .set_test_delays(json!({"do_job":[job_seconds,job_seconds],"inspect_quality":[0.05,0.05],"dispatch_rework":[0.05,0.05]}))
                .await?;
            let (guest, runtime) = process::guest(
                (&binary, &output),
                &wash,
                &["11M"],
                &directory,
                trace,
                world,
            )?;
            let (orders, outcome) = hibana_runtime::race(
                async {
                    async {
                        let mut parts = Vec::new();
                        let mut material_receipts = Vec::new();
                        let read_part = async || -> Result<Value> {
                            shell_json_result(&guest.command("INSPECTOR", "cat /service/parts".into()).await?)
                        };
                        let mut inspections = Vec::new();
                        let mut orders = Vec::new();
                        let read_notice = async || -> Result<Value> {
                            shell_json_result(&guest.command("DISPATCHER", "cat /service/inspection_notices".into()).await?)
                        };
                        let disposition = async |agent: &str, job: &str, work_file: &str, inspection: &Value, notice: Value| -> Result<Option<Value>> {
                            let accepted = inspection["success"].as_bool().ok_or("inspection verdict")?;
                            let args = json!({"job_id":job,"reason":format!("inspect {} again",inspection["data"]["input_part"]["artifact_id"].as_str().ok_or("part ID")?)});
                            let path = format!("/service/dispatch_rework/{job}");
                            let nonblocking = format!("printf '%s' '{args}' | dd of={path} oflag=nonblock");
                            if accepted {
                                assert_eq!(notice, json!({"closed":job}));
                                let refused = guest.command("DISPATCHER", nonblocking).await?;
                                assert!(refused["stdout"].as_str().is_some_and(|s|s.contains("Permission denied")), "{refused}");
                                return Ok(None);
                            }
                            assert_eq!(&notice, inspection);
                            let job_args = json!({"job_id":job});
                            let premature = guest.command(agent, format!("printf '%s' '{job_args}' | dd of={work_file} oflag=nonblock")).await?;
                            assert!(premature["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{premature}");
                            let other = json!({"job_id":"unassigned_job"});
                            let invalid = guest.command("DISPATCHER", format!("printf '%s' '{other}' > {path}")).await?;
                            assert!(invalid["stdout"].as_str().is_some_and(|s|s.contains("Invalid argument")), "{invalid}");
                            let sent = guest.command("DISPATCHER", format!("printf '%s' '{args}' > {path}")).await?;
                            assert_eq!(sent["stdout"], "wash> ", "{sent}");
                            let order = shell_json_result(&guest.command("DISPATCHER", format!("cat {path}")).await?)?;
                            assert_eq!(order["data"]["inspection"], notice["data"]["receipt"]);
                            assert_eq!(order["data"]["input_part"], notice["data"]["input_part"]);
                            assert_eq!(order["data"]["reason"], args["reason"]);
                            let duplicate = guest.command("DISPATCHER", nonblocking).await?;
                            assert!(duplicate["stdout"].as_str().is_some_and(|s|s.contains("Permission denied")), "{duplicate}");
                            Ok(Some(order))
                        };
                        let inspect = async |i: usize, part: &Value| -> Result<Value> {
                            let job = jobs[i].1;
                            let path = format!("/service/inspect_quality/{job}");
                            let wrong = json!({"job_id":jobs[(i+1)%3].1});
                            let refused = guest.command("INSPECTOR", format!("printf '%s' '{wrong}' > {path}")).await?;
                            assert!(refused["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{refused}");
                            let arguments = json!({"job_id":job});
                            let sent = guest.command("INSPECTOR", format!("printf '%s' '{arguments}' > {path}")).await?;
                            assert_eq!(sent["stdout"], "wash> ", "{sent}");
                            // The same job ID can name a future replacement. Before another
                            // part is inspected, a nonblocking write must fail without
                            // emitting another request. The audited journal checks each
                            // request occurrence and rejects orphan frames or duplicate effects.
                            let duplicate = guest.command("INSPECTOR", format!("printf '%s' '{arguments}' | dd of={path} oflag=nonblock")).await?;
                            assert!(duplicate["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{duplicate}");
                            let result = shell_json_result(&guest.command("INSPECTOR", "cat /service/inspection_result".into()).await?)?;
                            assert_eq!(result["data"]["input_part"], part["data"]["part"]);
                            let repeat = guest.command("INSPECTOR", format!("printf '%s' '{arguments}' | dd of={path} oflag=nonblock")).await?;
                            assert!(repeat["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{repeat}");
                            Ok(result)
                        };
                        if index == 0 && profile == "serial" {
                            for (agent, _, _) in jobs {
                                let early = guest.command(agent, "dd if=/service/do_job iflag=nonblock".into()).await?;
                                assert!(early["stdout"].as_str().is_some_and(|s| s.contains("Permission denied")), "result read before submission: {agent}: {early}");
                            }
                        }
                        let early = guest.command("INSPECTOR", "dd if=/service/parts iflag=nonblock".into()).await?;
                        assert!(early["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{early}");
                        let premature = guest.command("DISPATCHER", "printf '%s' '{\"job_id\":\"alpha_job_a\"}' | dd of=/service/dispatch_rework/alpha_job_a oflag=nonblock".into()).await?;
                        assert!(premature["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("Resource temporarily unavailable")), "{premature}");
                        let submit = async |i: usize| -> Result<()> {
                            let (agent, job, _) = jobs[i];
                            let invalid = json!({"job_id":jobs[(i+1)%3].1});
                            let refusal = guest
                                .command(
                                    agent,
                                    format!("printf '%s' '{invalid}' > /service/do_job"),
                                )
                                .await?;
                            assert!(
                                refusal["stdout"]
                                    .as_str()
                                    .is_some_and(|s| s.contains("Invalid argument")),
                                "{refusal}"
                            );
                            let args = json!({"job_id":job});
                            let write = guest
                                .command(agent, format!("printf '%s' '{args}' > /service/do_job"))
                                .await?;
                            assert_eq!(write["stdout"], "wash> ", "{write}");
                            Ok(())
                        };
                        let submit_other = async |i: usize| -> Result<()> {
                            let (agent, job, _, _) = other_jobs[i];
                            let args = json!({"job_id":job});
                            let write = guest.command(agent,format!("printf '%s' '{args}' > /service/do_job_at_other_station")).await?;
                            assert_eq!(write["stdout"], "wash> ", "{write}");
                            Ok(())
                        };
                        let other_result = async |i: usize| -> Result<Value> {
                            let (agent,job,_,_) = other_jobs[i];
                            let result = shell_json_result(&guest.command(agent, "cat /service/do_job_at_other_station".into()).await?)?;
                            let part = &result["data"]["part"];
                            assert_eq!(part["job_id"], job);
                            assert_eq!(part["attempt"], 1);
                            Ok(part.clone())
                        };
                        for &i in &order {
                            if before & (1 << i) != 0 {
                                if probe_before_inspection && i == order[0] {
                                    let (material, ()) = async {
                                        async { read_part().await };
                                        async { submit_other(i).await };
                                    }.await?;
                                    let made = other_result(i).await?;
                                    assert_eq!(material, made);
                                    material_receipts.push((made, material));
                                } else {
                                    submit_other(i).await?;
                                }
                            }
                        }
                        for &i in &order {
                            if before & (1 << i) != 0 && !(probe_before_inspection && i == order[0]) {
                                material_receipts.push((other_result(i).await?, read_part().await?));
                            }
                        }
                        for &i in &order {
                            let (agent, _, _) = jobs[i];
                            if !(streamed && i == order[1]) {
                                submit(i).await?;
                            }
                            if same_station && i == order[0] {
                                submit_other(i).await?;
                            }
                            if !batch {
                                let part = shell_json_result(
                                    &guest.command(agent, "cat /service/do_job".into()).await?,
                                )?;
                                material_receipts.push((part["data"]["part"].clone(), read_part().await?));
                                if streamed && i == order[0] {
                                    submit(order[1]).await?;
                                }
                                let (notice, inspected) = async {
                                    async { read_notice().await };
                                    async { inspect(i, &part).await };
                                }.await?;
                                if inspected["success"] == false {
                                    let dispatched = disposition(jobs[i].0, jobs[i].1, "/service/do_job", &inspected, notice).await?.ok_or("missing rework order")?;
                                    let update = shell_json_result(&guest.command(agent, "cat /service/job_update".into()).await?)?;
                                    assert_eq!(update, dispatched);
                                    orders.push(dispatched);
                                } else {
                                    let update = shell_json_result(&guest.command(agent, "cat /service/job_update".into()).await?)?;
                                    assert_eq!(update, inspected);
                                    assert!(disposition(jobs[i].0, jobs[i].1, "/service/do_job", &inspected, notice).await?.is_none());
                                }
                                inspections.push((i, inspected));
                                parts.push((i, part));
                            }
                        }
                        if batch {
                            for i in order.into_iter().rev() {
                                let part = shell_json_result(
                                    &guest
                                        .command(jobs[i].0, "cat /service/do_job".into())
                                        .await?,
                                )?;
                                parts.push((i, part));
                            }
                            for (i, part) in parts.iter().cycle().skip(1).take(parts.len()) {
                                let inspected = inspect(*i, part).await?;
                                if index % 2 == 0 && let Some(order) = disposition(jobs[*i].0, jobs[*i].1, "/service/do_job", &inspected, read_notice().await?).await? {
                                    orders.push(order);
                                }
                                inspections.push((*i, inspected));
                            }
                            for (_, part) in &parts {
                                material_receipts.push((part["data"]["part"].clone(), read_part().await?));
                            }
                            if index % 2 == 1 {
                                let mut remaining = inspections.iter().collect::<Vec<_>>();
                                while !remaining.is_empty() {
                                    let notice = read_notice().await?;
                                    let target = notice.get("closed").unwrap_or(&notice["data"]["job_id"]);
                                    let position = remaining.iter().position(|(i, _)| target == jobs[*i].1).ok_or("unexpected primary inspection notice")?;
                                    let (i, inspected) = remaining.swap_remove(position);
                                    if let Some(order) = disposition(jobs[*i].0, jobs[*i].1, "/service/do_job", inspected, notice).await? {
                                        orders.push(order);
                                    }
                                }
                            }
                        }
                        for (worker, inspection) in inspections.iter().filter(|_| batch) {
                            let update = shell_json_result(&guest.command(jobs[*worker].0, "cat /service/job_update".into()).await?)?;
                            let expected = if inspection["success"] == true { inspection } else {
                                orders.iter().find(|order| order["data"]["inspection"]==inspection["data"]["receipt"]).ok_or("missing work order")?
                            };
                            assert_eq!(&update, expected);
                        }
                        for &i in &order {
                            if before & (1 << i) == 0 {
                                if !(same_station && i == order[0]) { submit_other(i).await?; }
                                material_receipts.push((other_result(i).await?, read_part().await?));
                            }
                        }
                        // Compare every shell delivery to a distinct manufactured specimen.
                        let (made, mut delivered): (Vec<_>, Vec<_>) = material_receipts.into_iter().unzip();
                        assert_eq!(made.len(), 6);
                        for part in made {
                            let index = delivered.iter().position(|p| *p == part).ok_or("missing manufactured part in the inspection inbox")?;
                            delivered.swap_remove(index);
                        }
                        assert!(delivered.is_empty());
                        for i in order {
                            let job = other_jobs[i].1;
                            let args = json!({"job_id":job});
                            let sent = guest.command("INSPECTOR",format!("printf '%s' '{args}' > /service/inspect_quality/{job}")).await?;
                            assert_eq!(sent["stdout"], "wash> ", "{sent}");
                        }
                        let mut returned = std::collections::BTreeMap::new();
                        for position in 3..6 {
                            let reading = shell_json_result(&guest.command("INSPECTOR", "cat /service/inspection_result".into()).await?)?;
                            let job = reading["data"]["job_id"].as_str().ok_or("missing measured job")?;
                            assert!(other_jobs.iter().any(|entry|entry.1 == job));
                            assert_eq!(reading["data"]["input_part"]["artifact_id"],format!("part/{job}/1"));
                            assert_eq!(reading["success"], !failures.contains(&("inspect_quality",position)));
                            assert!(returned.insert(job.to_owned(), reading).is_none());
                        }
                        while !returned.is_empty() {
                            let notice = read_notice().await?;
                            let job = notice.get("closed").unwrap_or(&notice["data"]["job_id"]).as_str().ok_or("missing notice job")?.to_owned();
                            let reading = returned.remove(&job).ok_or("unexpected secondary inspection notice")?;
                            let agent = other_jobs.iter().find(|entry| entry.1 == job).ok_or("unassigned station job")?.0;
                            let order = disposition(agent, &job, "/service/do_job_at_other_station", &reading, notice).await?;
                            let update = shell_json_result(&guest.command(agent, "cat /service/other_job_update".into()).await?)?;
                            assert_eq!(update, *order.as_ref().unwrap_or(&reading));
                            orders.extend(order);
                        }
                        // A new manufacture consumes the dispatched order for that exact part.
                        let mut repaired = 0;
                        while repaired < orders.len() {
                            let order = &orders[repaired];
                            let part = &order["data"]["input_part"];
                            let job = part["job_id"].as_str().ok_or("rejected job")?;
                            let agent = part["worker"].as_str().ok_or("assigned worker")?;
                            let (work_file, update_file) = if jobs.iter().any(|entry| entry.1 == job) {
                                ("/service/do_job", "/service/job_update")
                            } else {
                                ("/service/do_job_at_other_station", "/service/other_job_update")
                            };
                            let args = json!({"job_id":job});
                            let submitted = guest.command(agent,format!("printf '%s' '{args}' > {work_file}")).await?;
                            assert_eq!(submitted["stdout"], "wash> ", "{submitted}");
                            let replacement = shell_json_result(&guest.command(agent,format!("cat {work_file}")).await?)?;
                            assert_eq!(replacement["data"]["rework_order"],order["data"]["order"]);
                            let new_part = &replacement["data"]["part"];
                            assert_eq!(new_part["attempt"].as_u64(),part["attempt"].as_u64().and_then(|n| n.checked_add(1)));
                            let supplied = read_part().await?;
                            assert_eq!(&supplied,new_part);
                            let submitted = guest.command("INSPECTOR",format!("printf '%s' '{args}' > /service/inspect_quality/{job}")).await?;
                            assert_eq!(submitted["stdout"], "wash> ", "{submitted}");
                            let reading = shell_json_result(&guest.command("INSPECTOR","cat /service/inspection_result".into()).await?)?;
                            assert_eq!(&reading["data"]["input_part"],new_part);
                            let next = disposition(agent,job,work_file,&reading,read_notice().await?).await?;
                            let update = shell_json_result(&guest.command(agent,format!("cat {update_file}")).await?)?;
                            assert_eq!(&update,next.as_ref().unwrap_or(&reading));
                            if index == 0 && profile == "three-rejections" && job == "alpha_job_a" && next.is_none() {
                                // Reopen the consumed approval using the same blocking read as the live guest.
                                let duplicate = hibana_runtime::race(
                                    guest.command(agent, format!("cat {update_file}")),
                                    hibana_runtime::host::deadline(std::time::Duration::from_secs(3)),
                                ).await.map_err(|e| format!("blocking read after the final approval: {e}"))?;
                                assert!(duplicate["stdout"].as_str().is_some_and(|s| s == "wash> " || s.contains("Permission denied")), "{duplicate}");
                                let continued = guest.command(agent, "echo ready".into()).await?;
                                assert_eq!(continued["stdout"], "ready\nwash> ");
                            }
                            orders.extend(next);
                            repaired += 1;
                        }
                        assert_eq!(guest.command("DISPATCHER", "exit 0".into()).await?["exit_status"], 0);
                        assert_eq!(guest.command("INSPECTOR", "exit 0".into()).await?["exit_status"], 0);
                        for (i, inspected) in &inspections {
                            let (agent, job, _) = jobs[*i];
                            if inspected["success"] == true {
                                let args = json!({"job_id":job});
                                let repeat = guest.command(agent, format!("printf '%s' '{args}' | dd of=/service/do_job oflag=nonblock")).await?;
                                assert!(repeat["stdout"].as_str().is_some_and(|s|s.contains("Permission denied")),"{repeat}");
                            }
                            assert_eq!(
                                guest.command(agent, "exit 0".into()).await?["exit_status"],
                                0
                            );
                        }
                        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(orders)
                    };
                    async { runtime.await };
                },
                hibana_runtime::host::deadline(std::time::Duration::from_secs(30)),
            )
            .await?;
            save(&directory.join("runtime-result.json"), &outcome)?;
            assert_eq!(
                outcome["protocol"],
                json!({"type":"run_result","status":"complete","scope":"workstation_tool_jobs"}),
                "{outcome}"
            );
            assert_eq!(outcome["runtime_exit_code"], 0);
            assert_eq!(outcome["backend_errors"], json!([]));
            assert_eq!(outcome["score"]["complete"], true);
            assert_eq!(outcome["score"]["violations"], json!([]));
            let events = outcome["score"]["events"]
                .as_array()
                .ok_or("station events")?;
            assert_eq!(orders.len(), failures.len());
            assert_eq!(events.len(), 12 + 3 * orders.len());
            let rows: Vec<Value> = fs::read_to_string(&journal)?
                .lines()
                .map(serde_json::from_str)
                .collect::<std::result::Result<_, _>>()?;
            let (epf, frames) = projection::audit(&artifact, &rows)?;
            let verified = crate::journal::read(&rows, &artifact, (&epf, frames))?.check()?;
            assert_eq!(verified["simulator_complete"], outcome["score"]["complete"]);
            assert_eq!(verified["domain_calls"], events.len());
            let effects = verified["effects"]
                .as_array()
                .ok_or("verified workshop effects")?;
            let jobs_using_tools = |job: &Value| jobs.iter().any(|entry| *job == entry.1);
            let first_jobs = effects
                .iter()
                .filter(|e| e["tool"] == "do_job" && jobs_using_tools(&e["job"]))
                .take(3)
                .collect::<Vec<_>>();
            if !batch {
                assert_eq!(
                    first_jobs.iter().map(|e| &e["agent"]).collect::<Vec<_>>(),
                    order.map(|i| jobs[i].0)
                );
            }
            let initial_tool_jobs = events
                .iter()
                .filter(|e| {
                    e["tool"] == "do_job"
                        && jobs_using_tools(&e["args"]["job_id"])
                        && e["result"]["part"]["attempt"] == 1
                })
                .collect::<Vec<_>>();
            assert_eq!(initial_tool_jobs.len(), 3);
            let peak = first_jobs
                .iter()
                .map(|e| {
                    let t = e["effect_start_row"].as_u64().unwrap();
                    first_jobs
                        .iter()
                        .filter(|f| {
                            f["effect_start_row"].as_u64().unwrap() <= t
                                && t < f["effect_end_row"].as_u64().unwrap()
                        })
                        .count()
                })
                .max()
                .unwrap();
            let simulator_peak = initial_tool_jobs
                .iter()
                .map(|e| {
                    let t = e["timestamp"].as_f64().unwrap();
                    initial_tool_jobs
                        .iter()
                        .filter(|f| {
                            f["timestamp"].as_f64().unwrap() <= t
                                && t < f["completed_at"].as_f64().unwrap()
                        })
                        .count()
                })
                .max()
                .unwrap();
            assert_eq!(peak, if batch { 2 } else { 1 }, "{directory:?}");
            assert_eq!(simulator_peak, peak);
            if before == 7 {
                let stations = effects
                    .iter()
                    .filter(|e| e["tool"] == "do_job" && !jobs_using_tools(&e["job"]))
                    .take(3)
                    .collect::<Vec<_>>();
                let last_start = stations
                    .iter()
                    .filter_map(|e| e["effect_start_row"].as_u64())
                    .max()
                    .unwrap();
                let first_finish = stations
                    .iter()
                    .filter_map(|e| e["effect_end_row"].as_u64())
                    .min()
                    .unwrap();
                assert!(
                    last_start < first_finish,
                    "three independent workstations: {stations:?}"
                );
            }
            if streamed {
                let dispatch = effects
                    .iter()
                    .find(|e| e["tool"] == "dispatch_rework" && e["job"] == jobs[order[0]].1)
                    .ok_or("missing dispatch")?;
                let active = first_jobs[1];
                let last = first_jobs[2];
                assert!(
                    active["effect_start_row"].as_u64().unwrap()
                        < dispatch["effect_start_row"].as_u64().unwrap()
                );
                assert!(
                    dispatch["effect_end_row"].as_u64().unwrap()
                        < active["effect_end_row"].as_u64().unwrap()
                );
                assert!(
                    dispatch["effect_end_row"].as_u64().unwrap()
                        < last["effect_start_row"].as_u64().unwrap()
                );
                let scored_dispatch = events
                    .iter()
                    .find(|e| {
                        e["tool"] == "dispatch_rework" && e["args"]["job_id"] == jobs[order[0]].1
                    })
                    .unwrap();
                let active = initial_tool_jobs
                    .iter()
                    .find(|e| e["args"]["job_id"] == jobs[order[1]].1)
                    .unwrap();
                assert!(
                    active["timestamp"].as_f64().unwrap()
                        < scored_dispatch["timestamp"].as_f64().unwrap()
                );
                assert!(
                    scored_dispatch["completed_at"].as_f64().unwrap()
                        < active["completed_at"].as_f64().unwrap()
                );
            }
            save(
                &directory.join("checked.json"),
                &json!({
                    "order":order, "other_job_first_mask":before, "profile":profile, "submitted_before_reads":batch,
                    "repairs":orders.len(), "maximum_simultaneous_tool_jobs":peak, "audit":verified, "model_calls":0
                }),
            )?;
        }
    }
    Ok(())
}

/// Workers choose the workstation before replenishment. The handler may read either ledger independently.
#[hibana_runtime::main]
#[test]
#[ignore = "requires the 11H supply executable, actual wash and the common simulator"]
async fn flexible_work_orders_and_stock_deliveries_through_wash() -> Result<()> {
    use crate::{
        evidence::{Trace, archive_build_receipt, digest, save},
        journal, process, projection,
    };
    use std::{
        fs,
        path::{Path, PathBuf},
        time::Duration,
    };
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let root = PathBuf::from(
        std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("11H stock evidence directory")?,
    );
    fs::create_dir(&root)?;
    let binary = PathBuf::from(
        std::env::var_os("CHOREOFIX_FLEXIBLE_MANUFACTURING_WASI_BINARY").ok_or("11H executable")?,
    )
    .canonicalize()?;
    let input = PathBuf::from(
        std::env::var_os("CHOREOFIX_FLEXIBLE_MANUFACTURING_BUILD_RECEIPT")
            .ok_or("11H build receipt")?,
    );
    let receipt = archive_build_receipt(&binary, &input, &root)?;
    let wash = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("four-stations-three-tools", &[]),
        ("contested-station", &[]),
        ("no-demand", &[]),
        ("repeat-twice", &[("A", "A"), ("A", "A")]),
        ("repeat-five", &[("C", "C"); 5]),
        ("serve-d-first", &[("ABCD", "DCBA")]),
        ("serve-b-first", &[("DCBA", "BADC")]),
        ("serve-c-first", &[("BADC", "CDAB")]),
        ("serve-a-first", &[("CDAB", "ABCD")]),
        ("four-approved-batches", &[("ABCD", "DCBA")]),
        ("two-failed-specimens", &[("ABCD", "CADB"), ("CD", "DC")]),
    ];
    let artifact = projection::archive(&binary, &root, "11H")?;
    for &(name, batches) in cases {
        let concurrent = matches!(name, "four-stations-three-tools" | "contested-station");
        let delay = if concurrent { 1.0 } else { 0.0 };
        let full = matches!(name, "four-approved-batches" | "two-failed-specimens");
        let depth = match name {
            "serve-a-first" => 1,
            "two-failed-specimens" => 2,
            _ => 0,
        };
        let count: usize = batches.iter().map(|(requests, _)| requests.len()).sum();
        let dir = root.join(name);
        fs::create_dir(&dir)?;
        fs::hard_link(root.join("projection.json"), dir.join("projection.json"))?;
        save(
            &dir.join("case.json"),
            &json!({"task":"11H", "scope":"flexible_production_line","depth":depth, "batches":batches, "deliveries":count, "delay_scale":delay, "concurrent_submissions":concurrent,
            "build":receipt, "runtime_binary_sha256":digest(&binary)?, "compiled_projection_sha256":digest(&dir.join("projection.json"))?,
            "guest_wasm_sha256":digest(wash)?, "model_calls":0, "scored_benchmark":false}),
        )?;
        // The first job admits either station; the second has a single station.
        // Start with the second job and reverse the alternatives across trials.
        let orders = match name {
            "serve-d-first" => &[(3u8, 2u8, 2u8), (3, 1, 1), (3, 4, 1), (0, 1, 1), (3, 1, 1)][..],
            "four-approved-batches" => &[
                (3, 2, 2),
                (3, 1, 1),
                (2, 1, 2),
                (2, 4, 1),
                (1, 4, 2),
                (1, 3, 1),
                (0, 3, 2),
                (0, 2, 1),
            ],
            "two-failed-specimens" => &[
                (3, 2, 2),
                (2, 1, 2),
                (1, 4, 2),
                (0, 3, 2),
                (3, 4, 1),
                (2, 3, 1),
                (1, 2, 1),
                (0, 1, 1),
                (2, 1, 2),
                (3, 2, 2),
            ],
            "serve-c-first" => &[(2, 1, 2), (2, 4, 1), (2, 3, 1)],
            "serve-b-first" => &[(1, 4, 2), (1, 2, 1), (1, 3, 1)],
            "serve-a-first" => &[(0, 3, 2), (0, 2, 1), (0, 1, 1)],
            "four-stations-three-tools" => &[(3, 4, 1), (2, 3, 1), (1, 2, 1), (0, 1, 1)],
            "contested-station" => &[(3, 1, 1), (0, 1, 1), (1, 2, 1), (2, 3, 1)],
            _ => &[],
        };
        let events = dir.join("events.jsonl");
        let trace = Trace::create(&events)?;
        let (world, fixture) = Simulator::new("11H", depth, delay, trace.clone(), &[])?;
        if name == "no-demand" {
            for participant in fixture["fixtures"].as_array().ok_or("11H participants")? {
                let instructions = crate::prompt(Path::new("."), "11H", participant)?;
                let data = instructions
                    .lines()
                    .find_map(|line| line.strip_prefix("Your task input data: "))
                    .ok_or("participant inputs")?;
                let data: Value = serde_json::from_str(data)?;
                assert_eq!(
                    data["batches"]["worker_d_batch"],
                    json!(["job_d1", "job_d2"])
                );
                assert_eq!(
                    data["job_stations"]["job_a1"],
                    json!(["STATION_1", "STATION_2"])
                );
                assert_eq!(data["job_stations"].as_object().unwrap().len(), 8);
                assert_eq!(data["batches"].as_object().unwrap().len(), 4);
            }
        }
        let (guest, runtime) =
            process::guest((&binary, &root), wash, &[], &dir, trace, world.clone())?;
        let (observed, outcome) = hibana_runtime::race(async {
            async {

                let quality = async |worker: char| -> Result<Value> {
                    let owner = format!("WORKER_{}", worker.to_ascii_uppercase());
                    let reply = guest.command(&owner, "cat /service/quality".into()).await?;
                    process::response(&reply)
                };
                let mut opened_quality = Vec::new();
                for worker in ['a','b','c','d'] {
                    assert_eq!(quality(worker).await?,json!({}));
                }
                let forged_quality = guest.command("WORKER_A","echo forged > /service/quality".into()).await?;
                assert!(forged_quality["stdout"].as_str().ok_or("quality is read-only")?.contains("os error"),"{forged_quality}");
                let initial = guest.command("INSPECTOR","cat /service/parts".into()).await?;
                assert_eq!(process::response(&initial)?, json!({}));
                let forged = guest.command("INSPECTOR","echo forged > /service/parts".into()).await?;
                assert!(forged["stdout"].as_str().ok_or("wash read-only response")?.contains("os error"), "{forged}");
                let inspect = async |worker:char, job:&str| -> Result<(char,String,Value)> {
                    let path=format!("/service/inspect_quality/worker_{worker}");
                    let args=json!({"job_id":job});
                    let write=guest.command("INSPECTOR",format!("echo '{args}' > {path}")).await?;
                    assert!(!write["stdout"].as_str().ok_or("quality write")?.contains("wash:"),"{write}");
                    let read=guest.command("INSPECTOR",format!("cat {path}")).await?;
                    Ok((worker,job.to_owned(),process::response(&read)?))
                };
                let wrong=guest.command("INSPECTOR",r#"echo '{"job_id":"job_b1"}' > /service/inspect_quality/worker_a"#.into()).await?;
                assert!(wrong["stdout"].as_str().ok_or("wrong job")?.contains("(os error 28)"),"{wrong}");
                let early=inspect('a',"job_a1").await?;
                assert_eq!(early.2["data"]["status"],"no_finished_part");
                let mut measurements=vec![early];
                if name == "serve-c-first" {
                    assert_eq!(guest.command("INSPECTOR","exit 0".into()).await?["exit_status"],0);
                }
                for worker in ["a","b","c","d"] {
                    let early = guest.command("MATERIAL_HANDLER",format!(r#"echo '{{"material":"raw_material"}}' | dd of=/service/replenish_material/worker_{worker} oflag=nonblock"#)).await?;
                    let text = early["stdout"].as_str().ok_or("missing early supply response")?;
                    assert!(text.contains("(os error 2)") || text.contains("(os error 6)"),"{early}");
                }
                assert!(world.observed_events().await?.is_empty());

                let pack=async |worker: char| -> Result<(char,String,Value)> {
                    let batch=format!("worker_{worker}_batch");
                    let path=format!("/service/package_goods/{batch}");
                    let arguments=json!({"batch_id":batch});
                    let write=guest.command("PACKAGER",format!("echo '{arguments}' > {path}")).await?;
                    assert!(!write["stdout"].as_str().ok_or("packing write")?.contains("wash:"),"{write}");
                    let read=guest.command("PACKAGER",format!("cat {path}")).await?;
                    Ok((worker,batch,process::response(&read)?))
                };
                let wrong=guest.command("PACKAGER",r#"echo '{"batch_id":"worker_b_batch"}' > /service/package_goods/worker_a_batch"#.into()).await?;
                assert!(wrong["stdout"].as_str().ok_or("packing another worker's batch")?.contains("(os error 28)"));
                let empty=pack('a').await?;
                assert_eq!(empty.2["data"]["status"],"uninspected_or_missing_goods");
                let mut packages=vec![empty];
                let supply=async |physical:usize| -> Result<Vec<Value>>{
                    let mut completed=0;
                for &(requests, service) in batches {
                    for worker in requests.chars() {
                        let request = guest.command(&format!("WORKER_{worker}"),r#"echo '{"material":"raw_material"}' > /service/request_material"#.into()).await?;
                        assert!(!request["stdout"].as_str().ok_or("worker output")?.contains("wash:"),"{request}");
                    }
                    assert_eq!(world.observed_events().await?.len(), physical + completed);
                    // This worker order also tests reading all demands before any delivery.
                    let read_ahead = name == "serve-a-first";
                    if read_ahead {
                        for worker in requests.chars().map(|c| c.to_ascii_lowercase()) {
                            let request = guest.command("MATERIAL_HANDLER",format!("cat /service/requests/worker_{worker}")).await?;
                            assert_eq!(process::response(&request)?, json!({"material":"raw_material"}));
                        }
                    }
                    for worker in service.chars().map(|c| c.to_ascii_lowercase()) {
                        if !read_ahead {
                            let request = guest.command("MATERIAL_HANDLER",format!("cat /service/requests/worker_{worker}")).await?;
                            assert_eq!(process::response(&request)?, json!({"material":"raw_material"}));
                        }
                        if !read_ahead && service.len() > 1 && completed == 0 {
                            // All demands arrived, but this shell has read just one of them.
                            let other = service.chars().nth(1).unwrap().to_ascii_lowercase();
                            let wrong = guest.command("MATERIAL_HANDLER",format!(r#"echo '{{"material":"raw_material"}}' | dd of=/service/replenish_material/worker_{other} oflag=nonblock"#)).await?;
                            let diagnostic = wrong["stdout"].as_str().ok_or("wrong worker reply")?;
                            assert!(diagnostic.contains("(os error 2)") || diagnostic.contains("(os error 6)"),"{wrong}");
                            assert_eq!(world.observed_events().await?.len(), physical);
                        }
                        if completed == 0 {
                            let rejected = guest.command("MATERIAL_HANDLER",format!(r#"echo '{{"material":"scrap"}}' > /service/replenish_material/worker_{worker}"#)).await?;
                            assert!(rejected["stdout"].as_str().ok_or("missing wash diagnostics")?.contains("(os error 28)"),"{rejected}");
                        }
                        let path = format!("/service/replenish_material/worker_{worker}");
                        assert_eq!(world.observed_events().await?.len(), physical + completed);
                        let reply = guest.command("MATERIAL_HANDLER",format!(r#"echo '{{"material":"raw_material"}}' > {path}"#)).await?;
                        assert!(!reply["stdout"].as_str().ok_or("missing wash output")?.contains("wash:"),"{reply}");
                        completed += 1;
                        let duplicate = guest.command("MATERIAL_HANDLER",format!(r#"echo '{{"material":"raw_material"}}' | dd of={path} oflag=nonblock"#)).await?;
                        let text = duplicate["stdout"].as_str().ok_or("missing duplicate reply")?;
                        assert!(text.contains("(os error 2)") || text.contains("(os error 6)"),"{duplicate}");
                        assert_eq!(world.observed_events().await?.len(), physical + completed);
                    }
                }
                let mut records = Vec::new();
                if count > 0 {
                    for _ in 0..2 {
                        let reply = guest.command("MATERIAL_HANDLER","cat /service/deliveries".into()).await?;
                        let printed = reply["stdout"].as_str().ok_or("missing deliveries")?;
                        let start = printed.find('{').ok_or_else(|| format!("no actual delivery in {printed:?}"))?;
                        let next: Vec<Value> = printed[start..].lines().take_while(|line| line.starts_with('{')).map(serde_json::from_str).collect::<std::result::Result<_,_>>()?;
                        assert_eq!(next.len(),count,"{printed}");
                        if !records.is_empty() { assert_eq!(records,next); }
                        records = next;
                    }
                }
                    Ok(records)
                };
                let prepaid=if full {Some(supply(0).await?)} else {None};
                if !orders.is_empty() {
                    let (worker, station, _) = orders[0];
                    let agent = format!("WORKER_{}", char::from(b'A' + worker));
                    let file = format!("/service/work_orders/station_{station}");
                    for invalid in [json!({"job_id":"unassigned"}), json!({"job_id":format!("job_{}2", char::from(b'a'+worker)), "station":"STATION_0"}), json!({"job_id":format!("job_{}2", char::from(b'a'+worker)), "extra":1})] {
                        let reply = guest.command(&agent, format!("echo '{invalid}' > {file}")).await?;
                        assert!(reply["stdout"].as_str().ok_or("wash error")?.contains("(os error 28)"), "{reply}");
                    }
                }
                let submit = async |index: usize, (worker, station, job): (u8,u8,u8)| -> Result<(Value,Value)> {
                    let agent = format!("WORKER_{}", char::from(b'A' + worker));
                    let device = format!("STATION_{station}");
                    let file = format!("/service/work_orders/station_{station}");
                    let mut arguments = json!({"job_id":format!("job_{}{job}", char::from(b'a' + worker))});
                    if index.is_multiple_of(2) {
                        arguments["station"] = json!(device);
                    }
                    let reply = guest.command(&agent, format!("echo '{arguments}' > {file}")).await?;
                    assert!(!reply["stdout"].as_str().ok_or("wash order response")?.contains("wash:"), "{reply}");
                    let read = guest.command(&agent, format!("cat {file}")).await?;
                    let result = process::response(&read)?;
                    if full || index < 4 {
                        assert_eq!(result["success"], true, "{result}");
                        assert_eq!(result["data"]["job_id"], arguments["job_id"]);
                        assert_eq!(result["data"]["station"], device);
                        assert_eq!(result["data"]["agent"], agent);
                    } else {
                        assert_eq!(result["success"], false);
                        assert_eq!(result["data"]["status"], "material_exhausted");
                    }
                    Ok((json!({"worker":agent,"station":device,"arguments":arguments}),result))
                };
                let submitted = if concurrent {
                    let requests: [(u8,u8,u8);4] = orders.try_into()?;
                    let submit = &submit;
                    let answers = async {
                        for index in [0,1,2,3] {
                            async move { submit(index, requests[index]).await };
                        }
                    }.await?;
                    Vec::from(answers)
                } else {
                    let mut answers = Vec::new();
                    for (index, request) in orders.iter().copied().enumerate() {
                        let order=submit(index,request).await?;
                        if name=="serve-a-first" && index==1 || name=="two-failed-specimens" && index<2 {
                            let worker=char::from(b'a'+request.0);
                            let job=order.1["data"]["job_id"].as_str().ok_or("job for injected inspection")?;
                            let failed=inspect(worker,job).await?;
                            assert_eq!(failed.2["data"]["status"],"failed_inspection");
                            assert_eq!(failed.2["data"]["part"], order.1["data"]["receipt"]);
                            let worker_result = quality(worker).await?;
                            assert_eq!(worker_result[job]["part"],order.1["data"]["receipt"]);
                            assert_eq!(worker_result[job]["inspection"],failed.2);
                            opened_quality.push(json!({"worker":worker,"read":"after_failure","contents":worker_result}));
                            measurements.push(failed);
                            let again=inspect(worker,job).await?;
                            assert_eq!(again.2["data"]["status"],"rework_required");
                            assert_eq!(again.2["data"]["part"],order.1["data"]["receipt"]);
                            measurements.push(again);
                        }
                        if name=="serve-b-first" && index==1 {
                            measurements.push(inspect('b',"job_b2").await?);
                            measurements.push(inspect('b',"job_b1").await?);
                            let earlier=pack('b').await?;
                            assert_eq!(earlier.2["success"],true);
                            packages.push(earlier);
                        }
                        if name=="serve-b-first" && index==2 {
                            let stale=pack('b').await?;
                            assert_eq!(stale.2["data"]["status"],"uninspected_or_missing_goods");
                            packages.push(stale);
                        }
                        answers.push(order);
                    }
                    answers
                };
                let (expected_orders, parts): (Vec<_>,Vec<_>) = submitted.into_iter().unzip();
                if name != "serve-c-first" {
                    let mut expected = json!({});
                    for part in parts.iter().filter(|part| part["success"] == true) {
                        expected[part["data"]["job_id"].as_str().ok_or("finished part id")?] = part["data"].clone();
                    }
                    for _ in 0..2 {
                        let reply = guest.command("INSPECTOR","cat /service/parts".into()).await?;
                        assert_eq!(process::response(&reply)?,expected);
                    }
                    for (job,part) in expected.as_object().ok_or("part inventory")?.iter().rev() {
                        let worker=job.as_bytes()[4] as char;
                        let checked=inspect(worker,job).await?;
                        assert_eq!(checked.2["data"]["status"],"inspected");
                        assert_eq!(checked.2["data"]["part"],part["receipt"]);
                        measurements.push(checked);
                    }
                    assert_eq!(guest.command("INSPECTOR","exit 0".into()).await?["exit_status"],0);
                }
                for worker in ['a','b','c','d'] {
                    let owner = format!("WORKER_{}",worker.to_ascii_uppercase());
                    let mut expected = serde_json::Map::new();
                    for part in parts.iter().filter(|part|part["success"] == true && part["data"]["agent"]==owner) {
                        let job=part["data"]["job_id"].as_str().ok_or("part job")?;
                        let number=&part["data"]["receipt"];
                        let current=measurements.iter().rev().find(|(_,id,m)|id==job && m["data"]["part"]==*number && m["data"]["receipt"].is_u64());
                        expected.insert(job.to_owned(),json!({"part":number,"inspection":current.map(|(_,_,r)|r)}));
                    }
                    let actual=quality(worker).await?;
                    assert_eq!(actual,Value::Object(expected));
                    assert_eq!(quality(worker).await?,actual);
                    opened_quality.push(json!({"worker":worker,"read":"latest","contents":actual}));
                }
                for worker in ['a','c','b','d'] {
                    let batch=pack(worker).await?;
                    let current = (1..=2).map(|i|format!("job_{worker}{i}")).map(|id|{
                        let actual=parts.iter().rev().find(|p|p["success"]==true && p["data"]["job_id"]==id)?;
                        let checked=measurements.iter().rev().find(|(_,job,m)|job==&id && m["data"]["part"]==actual["data"]["receipt"] && m["data"]["receipt"].is_u64())?;
                        (checked.2["success"]==true).then(||json!({"job_id":id,"part":actual["data"]["receipt"],"inspection":checked.2["data"]["receipt"]}))
                    }).collect::<Option<Vec<_>>>();
                    if let Some(goods)=current {
                        assert_eq!(batch.2["data"]["goods"],json!(goods));
                    }else{
                        assert_eq!(batch.2["data"]["status"],"uninspected_or_missing_goods");
                    }
                    packages.push(batch);
                }
                assert_eq!(guest.command("PACKAGER","exit 0".into()).await?["exit_status"],0);
                let physical=parts.len()+measurements.iter().chain(&packages).filter(|(_,_,r)|r["data"]["receipt"].is_u64()).count();
                if !expected_orders.is_empty() {
                    for _ in 0..2 {
                        let reply = guest.command("MATERIAL_HANDLER", "cat /service/work_orders".into()).await?;
                        let printed = reply["stdout"].as_str().ok_or("wash order ledger")?;
                        let start = printed.find('{').ok_or_else(|| format!("no order in {printed:?}"))?;
                        let ledger: Vec<Value> = printed[start..].lines().take_while(|line| line.starts_with('{')).map(serde_json::from_str).collect::<std::result::Result<_, _>>()?;
                        if concurrent {
                            assert_eq!(ledger.len(), expected_orders.len());
                            for order in &expected_orders { assert!(ledger.contains(order)); }
                        } else { assert_eq!(ledger, expected_orders); }
                    }
                    assert_eq!(world.observed_events().await?.len(), physical+prepaid.as_ref().map_or(0,Vec::len));
                }
                let records=match prepaid {Some(records)=>records,None=>supply(physical).await?};
                async {
                    let guest = &guest;
                    for worker in ["WORKER_A", "WORKER_B", "WORKER_C", "WORKER_D"] {
                        async move { assert_eq!(guest.command(worker, "exit 0".into()).await?["exit_status"], 0); };
                    }
                    async { assert_eq!(guest.command("MATERIAL_HANDLER","exit 0".into()).await?["exit_status"],0); };
                    Ok::<(),Box<dyn std::error::Error+Send+Sync>>(())
                }.await?;
                Ok::<_,Box<dyn std::error::Error+Send+Sync>>((records, expected_orders, parts, measurements,packages,opened_quality))
            };
            async { runtime.await };
        }, hibana_runtime::host::deadline(Duration::from_secs(45))).await?;
        save(&dir.join("runtime-result.json"), &outcome)?;
        assert_eq!(
            outcome["protocol"],
            json!({"type":"run_result","status":"complete","scope":"flexible_production_line"})
        );
        assert_eq!(outcome["runtime_exit_code"], 0);
        assert_eq!(outcome["backend_errors"], json!([]));
        assert_eq!(outcome["score"]["complete"], full);
        assert_eq!(outcome["score"]["violations"], json!([]));
        let effects = outcome["score"]["events"]
            .as_array()
            .ok_or("scored deliveries")?;
        let (deliveries, observed_orders, parts, measurements, packages, opened_quality) = observed;
        save(&dir.join("worker-quality.json"), &json!(opened_quality))?;
        let qc_count = measurements
            .iter()
            .chain(packages.iter())
            .filter(|(_, _, r)| r["data"]["receipt"].is_u64())
            .count();
        assert_eq!(effects.len(), count + orders.len() + qc_count);
        let job_events: Vec<_> = effects.iter().filter(|e| e["tool"] == "do_job").collect();
        assert_eq!(job_events.len(), parts.len());
        for (record, result) in observed_orders.iter().zip(&parts) {
            let event = job_events
                .iter()
                .find(|e| {
                    e["agent"] == record["worker"]
                        && e["args"]["station"] == record["station"]
                        && e["result"] == result["data"]
                })
                .ok_or("shell result without matching scored job")?;
            assert_eq!(event["result"], result["data"]);
            assert_eq!(event["success"], result["success"]);
        }
        let supply_events = effects.iter().filter(|e| e["tool"] == "replenish_material");
        for (index, (record, event)) in deliveries.iter().zip(supply_events).enumerate() {
            assert_eq!(event["agent"], "MATERIAL_HANDLER");
            assert_eq!(event["tool"], "replenish_material");
            assert_eq!(event["success"], true);
            assert_eq!(event["args"], json!({"material":"raw_material"}));
            assert_eq!(record["data"], event["result"]);
            assert_eq!(
                record["data"]["receipt"],
                if full {
                    index + 1
                } else {
                    orders.len() + qc_count + index + 1
                }
            );
            assert_eq!(record["data"]["units"], 1);
        }
        let rows = journal::records(&events)?;
        let (execution, contracts) = projection::audit(&artifact, &rows)?;
        assert_eq!(execution["status"], "passed");
        let history = journal::read(&rows, &artifact, (&execution, contracts))?;
        let verified = history.check()?;
        let matched = verified["deliveries"]
            .as_array()
            .ok_or("delivery evidence")?;
        let mut delivered: Vec<_> = matched.iter().collect();
        delivered.sort_by_key(|entry| entry["effect_id"].as_u64());
        let actual: String = delivered
            .iter()
            .filter_map(|e| e["worker"].as_str())
            .collect();
        let expected: String = batches.iter().map(|(_, order)| *order).collect();
        assert_eq!(actual, expected);
        assert_eq!(
            verified["workstation_receipts"].as_array().unwrap().len(),
            orders.len()
        );
        for (key, scripts) in [
            ("quality_receipts", &measurements),
            ("packing_receipts", &packages),
        ] {
            let mut audited: Vec<_> = verified[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| json!([r["job"], r["result"]]).to_string())
                .collect();
            let mut observed: Vec<_> = scripts
                .iter()
                .map(|(_, job, reply)| json!([job, reply]).to_string())
                .collect();
            audited.sort_unstable();
            observed.sort_unstable();
            assert_eq!(audited, observed);
        }
        let score_peak = job_events
            .iter()
            .filter(|e| e["success"] == true)
            .map(|e| {
                let start = e["timestamp"].as_f64().unwrap();
                job_events
                    .iter()
                    .filter(|other| {
                        other["success"] == true
                            && other["timestamp"].as_f64().unwrap() <= start
                            && start < other["completed_at"].as_f64().unwrap()
                    })
                    .count()
            })
            .max()
            .unwrap_or(0);
        if concurrent {
            assert_eq!(
                verified["peak"], 3,
                "not all three tools overlapped in {name}"
            );
            assert_eq!(verified["peak"], score_peak);
        }
        save(
            &dir.join("resource-use.json"),
            &json!({"workstation_tool_intervals":verified["workstation_tool_intervals"],"peak":verified["peak"],"simulator_peak":score_peak}),
        )?;
        for (filename, key) in [
            ("request-receipts", "deliveries"),
            ("workstation-receipts", "workstation_receipts"),
            ("quality-receipts", "quality_receipts"),
            ("packing-receipts", "packing_receipts"),
        ] {
            save(&dir.join(format!("{filename}.json")), &verified[key])?;
        }
        save(&dir.join("epf.json"), &execution)?;
    }
    Ok(())
}
