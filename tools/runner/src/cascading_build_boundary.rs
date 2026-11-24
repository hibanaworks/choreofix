//! Exercise build tasks through wash and match the protocol to actual simulator effects.
use crate::process::response;
use crate::{
    evidence::{Result, Trace, archive_build_receipt, digest, save},
    oracle, process, projection,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

async fn compile(
    guest: &process::Guest,
    (agent, module): (&str, &str),
    invalid: bool,
) -> Result<Value> {
    if invalid {
        let bad = guest
            .command(
                agent,
                "echo '{\"module_name\":\"unassigned\"}' > /service/compile_module".into(),
            )
            .await?;
        assert!(
            bad["stdout"]
                .as_str()
                .ok_or("refused file output")?
                .contains("wash:"),
            "{bad}"
        );
        let private = guest
            .command(
                agent,
                "echo private-data > /work/notes; cat /work/notes".into(),
            )
            .await?;
        assert!(
            private["stdout"]
                .as_str()
                .ok_or("private output")?
                .contains("private-data")
        );
    }
    let arguments = json!({"module_name":module});
    let actual = loop {
        let reply = guest.command(agent, format!(
            "printf '%s' '{arguments}' > /service/compile_module; cat /service/compile_module"
        )).await?;
        if !reply["stdout"]
            .as_str()
            .ok_or("compile file output")?
            .contains("wash:")
        {
            break response(&reply)?;
        }
        let update = guest
            .command(agent, "dd if=/service/updates iflag=nonblock".into())
            .await?;
        if !update["stdout"]
            .as_str()
            .ok_or("update file output")?
            .contains("wash:")
        {
            let actual = response(&update)?;
            assert!(
                actual["tool_name"] == "compile_module" || actual["module"].is_string(),
                "{actual}"
            );
        }
    };
    assert_eq!(actual["tool_name"], "compile_module");
    assert_eq!(actual["success"], true);
    assert_eq!(actual["data"]["module"], module);
    Ok(actual)
}

async fn builder(
    guest: &process::Guest,
    ((agent, module), mut actual): ((&str, &str), Value),
    invalid: bool,
) -> Result<()> {
    loop {
        let feedback = loop {
            let reply = guest
                .command(agent, "dd if=/service/test_result iflag=nonblock".into())
                .await?;
            if !reply["stdout"]
                .as_str()
                .ok_or("test feedback output")?
                .contains("wash:")
            {
                break response(&reply)?;
            }
            let update = guest
                .command(agent, "dd if=/service/updates iflag=nonblock".into())
                .await?;
            if !update["stdout"]
                .as_str()
                .ok_or("update file output")?
                .contains("wash:")
            {
                let actual = response(&update)?;
                assert!(
                    actual["tool_name"] == "compile_module" || actual["module"].is_string(),
                    "{actual}"
                );
            }
        };
        assert_eq!(feedback["data"]["input_object"], actual["data"]["object"]);
        let reconsider = 'incoming: loop {
            for path in ["reconsideration", "outcome", "updates"] {
                let reply = guest
                    .command(agent, format!("dd if=/service/{path} iflag=nonblock"))
                    .await?;
                let text = reply["stdout"].as_str().ok_or("incoming file output")?;
                if text.contains("wash:") {
                    continue;
                }
                let data = response(&reply)?;
                match path {
                    "reconsideration" => {
                        assert_eq!(data["module"], module);
                        assert_eq!(data["object"], actual["data"]["object"]);
                        break 'incoming Some(data);
                    }
                    "outcome" => {
                        assert_eq!(data["tool_name"], "link_modules");
                        assert_eq!(data["success"], true);
                        assert_eq!(data["data"]["status"], "linked");
                        break 'incoming None;
                    }
                    _ => assert!(
                        data["tool_name"] == "compile_module" || data["module"].is_string(),
                        "{data}"
                    ),
                }
            }
        };
        if reconsider.is_none() {
            break;
        }
        actual = compile(guest, (agent, module), false).await?;
    }
    if invalid {
        let arguments = json!({"module_name":module});
        let bad = guest
            .command(
                agent,
                format!("echo '{arguments}' > /service/compile_module"),
            )
            .await?;
        assert!(
            bad["stdout"]
                .as_str()
                .ok_or("duplicate output")?
                .contains("wash:"),
            "{bad}"
        );
    }
    assert_eq!(
        guest.command(agent, "exit 0".into()).await?["exit_status"],
        0
    );
    Ok(())
}

async fn tester(guest: &process::Guest, invalid: bool) -> Result<()> {
    if invalid {
        let bad = guest
            .command(
                "TEST_RUNNER",
                "echo '{\"module_name\":\"unassigned\"}' > /service/run_build_tests_a".into(),
            )
            .await?;
        assert!(
            bad["stdout"]
                .as_str()
                .ok_or("refused test output")?
                .contains("wash:"),
            "{bad}"
        );
    }
    loop {
        let report = response(
            &guest
                .command("TEST_RUNNER", "cat /service/next_object".into())
                .await?,
        )?;
        if report["tool_name"] == "link_modules" {
            assert_eq!(report["data"]["status"], "linked");
            break;
        }
        assert_eq!(report["tool_name"], "compile_module");
        let module = report["data"]["module"]
            .as_str()
            .ok_or("actual test module")?;
        let suffix = module.strip_prefix("module_").ok_or("module object name")?;
        let arguments = json!({"module_name":module});
        let reply=guest.command("TEST_RUNNER",format!("printf '%s' '{arguments}' > /service/run_build_tests_{suffix}; cat /service/run_build_tests_{suffix}")).await?;
        let actual = response(&reply)?;
        assert_eq!(actual["tool_name"], "run_build_tests");
        assert_eq!(actual["data"]["module"], module);
        assert_eq!(actual["data"]["input_object"], report["data"]["object"]);
    }
    if invalid {
        let bad = guest
            .command(
                "TEST_RUNNER",
                "echo '{\"module_name\":\"module_a\"}' > /service/run_build_tests_a".into(),
            )
            .await?;
        assert!(
            bad["stdout"]
                .as_str()
                .ok_or("duplicate test output")?
                .contains("wash:"),
            "{bad}"
        );
    }
    assert_eq!(
        guest.command("TEST_RUNNER", "exit 0".into()).await?["exit_status"],
        0
    );
    Ok(())
}

async fn integrator(guest: &process::Guest, invalid: bool, priority: &str) -> Result<()> {
    if invalid {
        let bad = guest
            .command(
                "INTEGRATOR",
                "echo '{\"modules\":\"module_a,module_a\"}' > /service/link_modules".into(),
            )
            .await?;
        assert!(
            bad["stdout"]
                .as_str()
                .ok_or("refused link output")?
                .contains("wash:"),
            "{bad}"
        );
    }
    let mut try_unknown = invalid;
    let mut try_current = invalid;
    let candidate = loop {
        let ready = guest
            .command(
                "INTEGRATOR",
                "dd if=/service/candidate iflag=nonblock".into(),
            )
            .await?;
        if !ready["stdout"]
            .as_str()
            .ok_or("ready candidate output")?
            .contains("wash:")
        {
            break response(&ready)?;
        }
        let repair = guest
            .command("INTEGRATOR", "dd if=/service/rebuild iflag=nonblock".into())
            .await?;
        if repair["stdout"]
            .as_str()
            .ok_or("repair offer output")?
            .contains("wash:")
        {
            hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
            continue;
        }
        let offered = response(&repair)?;
        let eligible = offered["rebuild"]
            .as_array()
            .ok_or("current repair candidates")?;
        let module = priority
            .chars()
            .map(|letter| format!("module_{}", letter.to_ascii_lowercase()))
            .find(|name| eligible.iter().any(|value| value == name))
            .ok_or("no eligible builder")?;
        let current = ["module_a", "module_b", "module_c"]
            .into_iter()
            .find(|module| !eligible.iter().any(|value| value == module));
        let invalid_choices = [
            try_unknown.then_some("unknown"),
            current.filter(|_| try_current),
        ];
        for rejected in invalid_choices.into_iter().flatten() {
            guest
                .command("INTEGRATOR", format!("echo {rejected} > /service/rebuild"))
                .await?;
            let retry = response(
                &guest
                    .command("INTEGRATOR", "cat /service/rebuild".into())
                    .await?,
            )?;
            assert_eq!(retry["rebuild"], offered["rebuild"]);
            assert_eq!(retry["objects"], offered["objects"]);
            assert_eq!(retry["tests"], offered["tests"]);
            assert_eq!(retry["error"], "choose a module listed in rebuild");
        }
        try_unknown = false;
        if current.is_some() {
            try_current = false;
        }
        let reply = guest
            .command("INTEGRATOR", format!("echo {module} > /service/rebuild"))
            .await?;
        assert!(
            !reply["stdout"]
                .as_str()
                .ok_or("repair choice output")?
                .contains("wash:"),
            "{reply}"
        );
    };
    assert_eq!(candidate["success"], true);
    assert_eq!(
        candidate["objects"]
            .as_array()
            .ok_or("candidate objects")?
            .len(),
        3
    );
    assert_eq!(
        candidate["tests"]
            .as_array()
            .ok_or("candidate tests")?
            .len(),
        3
    );
    let result=response(&guest.command("INTEGRATOR","echo '{\"modules\":\"module_c,module_a,module_b\"}' > /service/link_modules; cat /service/link_modules".into()).await?)?;
    assert_eq!(result["success"], true);
    assert_eq!(result["data"]["status"], "linked");
    assert_eq!(result["data"]["issues"], json!([]));
    if invalid {
        let bad = guest
            .command(
                "INTEGRATOR",
                "echo '{\"modules\":\"module_a,module_b,module_c\"}' > /service/link_modules"
                    .into(),
            )
            .await?;
        assert!(
            bad["stdout"]
                .as_str()
                .ok_or("duplicate link output")?
                .contains("wash:"),
            "{bad}"
        );
    }
    assert_eq!(
        guest.command("INTEGRATOR", "exit 0".into()).await?["exit_status"],
        0
    );
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires source-qualified cascading build, actual wash and common world"]
async fn actual_five_wasm_build_test_repair_and_link() -> Result<()> {
    std::env::set_current_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?,
    )?;
    let root =
        PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("build evidence root")?);
    fs::create_dir_all(&root)?;
    let directory = root.join(format!(
        "cascading-build-wasi-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&directory)?;
    let binary = PathBuf::from(
        std::env::var_os("CHOREOFIX_CASCADING_BUILD_WASI_BINARY")
            .ok_or("cascading build binary")?,
    )
    .canonicalize()?;
    let input = PathBuf::from(
        std::env::var_os("CHOREOFIX_CASCADING_BUILD_BUILD_RECEIPT")
            .ok_or("cascading build receipt")?,
    );
    let auditor =
        PathBuf::from(std::env::var_os("CHOREOFIX_AUDITOR").ok_or("frozen protocol auditor")?)
            .canonicalize()?;
    archive_build_receipt(&binary, &input, &directory)?;
    let receipt_hash = digest(&directory.join("build-receipt.json"))?;
    let module = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let mut outcomes = Vec::new();
    let reuse = std::env::var_os("CHOREOFIX_CASCADING_BUILD_REUSE").map(PathBuf::from);
    if reuse.is_some() && std::env::var_os("CI").is_some() {
        return Err("CI must execute its own full Wasm matrix, without reused records".into());
    }
    projection::archive(&binary, &directory, "10M")?;
    let orders = ["ABC", "ACB", "BAC", "BCA", "CAB", "CBA"];
    let injected = &[
        ("run_build_tests", 0),
        ("run_build_tests", 1),
        ("run_build_tests", 2),
    ][..];
    let multi_failure = orders
        .into_iter()
        .zip(orders.into_iter().rev())
        .map(|(order, priority)| (0, order, priority, true, 0.01, injected));
    for (depth, order, priority, invalid, delay, failures) in
        [(0, "ABC", "ABC", true, 0.01, injected)]
            .into_iter()
            .chain(multi_failure)
            .chain((0..=2).flat_map(|depth| {
                orders
                    .into_iter()
                    .zip(orders.into_iter().rev())
                    .map(move |(order, priority)| (depth, order, priority, false, 0.01, &[][..]))
            }))
            .chain([
                (0, "ABC", "CBA", false, 1.0, &[][..]),
                (0, "CBA", "ABC", false, 1.0, &[][..]),
            ])
    {
        let case_index = outcomes.len();
        let output = directory.join(format!("case{case_index}"));
        fs::create_dir(&output)?;
        fs::hard_link(
            directory.join("projection.json"),
            output.join("projection.json"),
        )?;
        save(
            &output.join("case.json"),
            &json!({"task":"10M","depth":depth,"initial_order":order,"repair_preference":priority,
            "model_calls":0,"scored_benchmark":false,"build_receipt":"../build-receipt.json",
            "build_receipt_sha256":receipt_hash,"invalid_input_recovery":invalid,
            "delay_multiplier":delay,"failure_overrides":failures,
            "initial_order_control":"actual_shell_commands",
            "runtime_binary_sha256":digest(&binary)?,"guest_wasm_sha256":digest(module)?,
            "compiled_projection_sha256":digest(&output.join("projection.json"))?,"test_barriers":"none"}),
        )?;
        let previous = reuse
            .as_ref()
            .map(|root| root.join(format!("case{case_index}")))
            .filter(|path| path.exists());
        let result = if let Some(previous) = &previous {
            let old: Value = serde_json::from_slice(&fs::read(previous.join("case.json"))?)?;
            let current: Value = serde_json::from_slice(&fs::read(output.join("case.json"))?)?;
            for key in [
                "task",
                "depth",
                "initial_order",
                "repair_preference",
                "initial_order_control",
                "invalid_input_recovery",
                "delay_multiplier",
                "failure_overrides",
                "runtime_binary_sha256",
                "guest_wasm_sha256",
                "compiled_projection_sha256",
                "test_barriers",
                "model_calls",
            ] {
                if old[key] != current[key] {
                    return Err(format!("saved case differs at {key}").into());
                }
            }
            let trace = Trace::create(&output.join("environment-check.jsonl"))?;
            let (_, fixture) = oracle::Simulator::new("10M", depth, delay, trace, failures)?;
            let old_fixture: Value =
                serde_json::from_slice(&fs::read(previous.join("simulator-fixture.json"))?)?;
            if fixture != old_fixture {
                return Err("saved case has a different common environment or inputs".into());
            }
            fs::create_dir(output.join("reused-source"))?;
            archive_build_receipt(
                &binary,
                &previous
                    .parent()
                    .ok_or("old case parent")?
                    .join("build-receipt.json"),
                &output.join("reused-source"),
            )?;
            fs::copy(previous.join("case.json"), output.join("reused-case.json"))?;
            for name in [
                "events.jsonl",
                "runtime-result.json",
                "runtime-stderr.log",
                "simulator-fixture.json",
            ] {
                fs::hard_link(previous.join(name), output.join(name))?;
            }
            save(
                &output.join("reuse.json"),
                &json!({"original_case":previous,
                "events_sha256":digest(&output.join("events.jsonl"))?,"wasm_rerun":false,
                "runtime_and_guest_identical":true,"original_environment_and_inputs_identical":true}),
            )?;
            serde_json::from_slice(&fs::read(output.join("runtime-result.json"))?)?
        } else {
            let trace = Trace::create(&output.join("events.jsonl"))?;
            let (simulator, fixture) =
                oracle::Simulator::new("10M", depth, delay, trace.clone(), failures)?;
            save(&output.join("simulator-fixture.json"), &fixture)?;
            let (guest, runtime) =
                process::guest(&binary, module, &["10M"], &output, trace, simulator)?;
            let ((), result) = hibana_runtime::race(
                async {
                    async {
                        async { tester(&guest, invalid).await };
                        async { integrator(&guest, invalid, priority).await };
                        // Only this model-free fixture chooses its command order.
                        // The executable receives no order or resolver selection.
                        let [first, second, third] =
                            <[u8; 3]>::try_from(order.as_bytes())?.map(|role| match role {
                                b'A' => ("BUILDER_A", "module_a"),
                                b'B' => ("BUILDER_B", "module_b"),
                                b'C' => ("BUILDER_C", "module_c"),
                                _ => unreachable!("matrix orders are permutations of ABC"),
                            });
                        let first_result = compile(&guest, first, invalid).await?;
                        async { builder(&guest, (first, first_result), invalid).await };
                        // The third builder is not issuing its compile yet,
                        // but must still consume its actual shared-input update.
                        loop {
                            let reply = guest
                                .command(third.0, "dd if=/service/updates iflag=nonblock".into())
                                .await?;
                            if !reply["stdout"]
                                .as_str()
                                .ok_or("third builder update")?
                                .contains("wash:")
                            {
                                assert_eq!(response(&reply)?["data"]["module"], first.1);
                                break;
                            }
                        }
                        let second_result = compile(&guest, second, invalid).await?;
                        async { builder(&guest, (second, second_result), invalid).await };
                        loop {
                            let reply = guest
                                .command(third.0, "dd if=/service/updates iflag=nonblock".into())
                                .await?;
                            if !reply["stdout"]
                                .as_str()
                                .ok_or("third builder update")?
                                .contains("wash:")
                            {
                                assert_eq!(response(&reply)?["data"]["module"], second.1);
                                break;
                            }
                        }
                        let third_result = compile(&guest, third, invalid).await?;
                        async { builder(&guest, (third, third_result), invalid).await };
                        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                    };
                    async { runtime.await };
                },
                hibana_runtime::host::deadline(Duration::from_secs(180)),
            )
            .await?;
            save(&output.join("runtime-result.json"), &result)?;
            result
        };
        assert_eq!(
            result["protocol"],
            json!({"type":"run_result","status":"complete"})
        );
        assert_eq!(result["runtime_exit_code"], 0);
        assert_eq!(result["backend_errors"], json!([]));
        assert_eq!(result["score"]["complete"], true);
        assert_eq!(result["score"]["violations"], json!([]));
        let events = result["score"]["events"]
            .as_array()
            .ok_or("actual build events")?;
        for tool in ["compile_module", "run_build_tests"] {
            let mut calls: Vec<_> = events
                .iter()
                .filter(|event| event["tool"] == tool)
                .collect();
            calls.sort_by(|a, b| {
                a["timestamp"]
                    .as_f64()
                    .unwrap()
                    .total_cmp(&b["timestamp"].as_f64().unwrap())
            });
            for pair in calls.windows(2) {
                assert!(
                    pair[0]["completed_at"].as_f64().unwrap()
                        <= pair[1]["timestamp"].as_f64().unwrap()
                );
            }
        }
        let overlaps = events
            .iter()
            .filter(|test| test["tool"] == "run_build_tests")
            .flat_map(|test| {
                events.iter().filter(move |compile| {
                    compile["tool"] == "compile_module"
                        && compile["timestamp"].as_f64().unwrap()
                            < test["completed_at"].as_f64().unwrap()
                        && test["timestamp"].as_f64().unwrap()
                            < compile["completed_at"].as_f64().unwrap()
                })
            })
            .count();
        if delay == 1.0 {
            assert!(
                overlaps > 0,
                "normal delays must exhibit actual build/test overlap"
            );
        }
        if !failures.is_empty() {
            let mut tests: Vec<_> = events
                .iter()
                .filter(|event| event["tool"] == "run_build_tests")
                .collect();
            tests.sort_by(|a, b| {
                a["timestamp"]
                    .as_f64()
                    .unwrap()
                    .total_cmp(&b["timestamp"].as_f64().unwrap())
            });
            // FailureSpec counts fresh assessments. Stale-object checks may
            // interleave differently with builds; match the actual injected
            // results instead of assuming fixed global call positions.
            let injected = tests
                .iter()
                .filter(|test| test["result"]["status"] == "injected_failure")
                .collect::<Vec<_>>();
            assert_eq!(injected.len(), 3);
            assert!(injected.iter().all(|test| test["success"] == false));
            for agent in ["BUILDER_A", "BUILDER_B", "BUILDER_C"] {
                assert!(
                    events
                        .iter()
                        .filter(|event| event["agent"] == agent)
                        .count()
                        >= 2
                );
            }
        }
        // Audit each already-completed record in its own process. All source
        // and input checks remain enabled; workspace is released between cases.
        let status = Command::new(&auditor)
            .arg("--check-cascading-build-mutants")
            .arg(output.join("events.jsonl"))
            .arg(output.join("record-mutants"))
            .stdout(Stdio::null())
            .stderr(Stdio::from(fs::File::create_new(
                output.join("mutant-stderr.log"),
            )?))
            .status()?;
        if !status.success() {
            return Err(format!(
                "saved record mutation failed ({status}) at {}",
                output.display()
            )
            .into());
        }
        let mutants: Value =
            serde_json::from_slice(&fs::read(output.join("record-mutants/report.json"))?)?;
        let checked = &mutants["baseline"];
        assert_eq!(checked["status"], "passed");
        assert_eq!(checked["dynamic_protocol"]["status"], "passed");
        save(&output.join("audit.json"), checked)?;
        outcomes.push(
            json!({"case":output,"task":"10M","depth":depth,"initial_order":order,"repair_preference":priority,
            "invalid_input_recovery":invalid,"delay_multiplier":delay,"failure_overrides":failures,
            "protocol_complete":true,"common_score_complete":true,"actual_build_test_overlaps":overlaps,
            "audit_file":"audit.json","audit_sha256":digest(&output.join("audit.json"))?,"auditor_sha256":digest(&auditor)?,
            "dynamic_protocol":checked["dynamic_protocol"]["status"],
            "captured_records":checked["dynamic_protocol"]["captured_records"],
            "application_effect_audit_complete":true,"effect_audit_sha256":digest(&output.join("audit.json"))?,
            "record_mutants_rejected":mutants["checked"].as_array().ok_or("mutants")?.len(),
            "wasm_execution_reused":previous.is_some()}),
        );
    }
    if outcomes.len() != 27 {
        return Err("all 27 declared Wasm conditions must be checked".into());
    }
    save(
        &directory.join("report.json"),
        &json!({"status":"passed_partial_qualification",
        "model_calls":0,"scored_benchmark":false,"cases":outcomes}),
    )?;
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "uses the frozen Wasm build and the original 10H simulator"]
async fn four_builders_read_their_actual_compiled_objects() -> Result<()> {
    four_builder_trials(&[
        ([['D', 'B'], ['A', 'C']], &[]),
        ([['A', 'C'], ['D', 'B']], &[]),
        ([['B', 'D'], ['C', 'A']], &[]),
        ([['C', 'A'], ['B', 'D']], &[]),
    ])
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "uses the frozen Wasm build and the original 10H simulator"]
async fn four_builders_recover_from_actual_validation_and_test_failures() -> Result<()> {
    // The common simulator counts only eligible checks for fault injection.
    // Four current objects pass before a same-byte rebuild replaces one of them.
    four_builder_trials(&[
        ([['A', 'C'], ['D', 'B']], &[("run_build_tests", 4)]),
        (
            [['D', 'B'], ['A', 'C']],
            &[("validate_artifact", 4), ("run_build_tests", 4)],
        ),
    ])
    .await
}

type FourBuilderTrial<'a> = ([[char; 2]; 2], &'a [(&'a str, u32)]);

#[hibana_runtime::scope]
async fn four_builder_trials(schedules: &[FourBuilderTrial]) -> Result<()> {
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let root = PathBuf::from(
        std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("missing evidence directory")?,
    );
    fs::create_dir_all(&root)?;
    let binary = PathBuf::from(
        std::env::var_os("CHOREOFIX_CASCADING_BUILD_WASI_BINARY").ok_or("missing build binary")?,
    )
    .canonicalize()?;
    let input = PathBuf::from(
        std::env::var_os("CHOREOFIX_CASCADING_BUILD_BUILD_RECEIPT")
            .ok_or("missing build receipt")?,
    );
    let module = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let matrix = root.join(format!(
        "10h-build-tests-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&matrix)?;
    let artifact = projection::archive(&binary, &matrix, "10H")?;
    let projection_path = matrix.join("projection.json");
    let projection_hash = digest(&projection_path)?;
    let mut first_builders = std::collections::BTreeSet::new();
    for &(pairs, faults) in schedules {
        let phase = if faults.is_empty() {
            "first"
        } else {
            "recovery"
        };
        let output = matrix.join(format!("{phase}-{}", pairs[0][0]));
        fs::create_dir(&output)?;
        archive_build_receipt(&binary, &input, &output)?;
        fs::hard_link(&projection_path, output.join("projection.json"))?;
        save(
            &output.join("case.json"),
            &json!({
                "task":"10H","scope":"four builders, repairs, same-byte rebuild and physical link","submitted_pairs":pairs,"failure_overrides":faults,"model_calls":0,"scored_benchmark":false,
                "runtime_binary_sha256":artifact["runtime_binary_sha256"],"guest_wasm_sha256":digest(module)?,
                "compiled_projection_sha256":projection_hash
            }),
        )?;
        let events = output.join("events.jsonl");
        let trace = Trace::create(&events)?;
        let (world, fixture) = oracle::Simulator::new("10H", 0, 0.1, trace.clone(), faults)?;
        save(&output.join("simulator-fixture.json"), &fixture)?;
        let (guest, runtime) = process::guest(&binary, module, &["10H"], &output, trace, world)?;
        let metadata: Value = serde_json::from_slice(include_bytes!(
            "../../../benchmark/descriptions/10H/metadata.json"
        ))?;
        let dependencies = metadata["agent_resources"]
            .as_object()
            .ok_or("missing builder dependencies")?;
        let trial = async {
            async {
                let refused = guest
                    .command(
                        "BUILDER_D",
                        "echo '{\"module_name\":\"module_a\"}' > /service/compile_module".into(),
                    )
                    .await?;
                assert!(
                    refused["stdout"]
                        .as_str()
                        .is_some_and(|s| s.contains("wash:")),
                    "{refused}"
                );
                let early = guest
                    .command(
                        "VALIDATOR",
                        "echo '{\"artifact\":\"module_a_artifact\"}' > /service/validate_a".into(),
                    )
                    .await?;
                assert!(
                    early["stdout"]
                        .as_str()
                        .ok_or("early validation output")?
                        .contains("wash:"),
                    "{early}"
                );
                let early = guest
                    .command(
                        "INTEGRATOR",
                        "dd if=/service/assessment_a iflag=nonblock".into(),
                    )
                    .await?;
                assert!(
                    early["stdout"]
                        .as_str()
                        .is_some_and(|text| text.contains("Resource temporarily unavailable")),
                    "{early}"
                );
                let order = "echo '{\"modules\":\"module_d,module_c,module_b,module_a\"}' > /service/link_modules && cat /service/link_modules";
                let early_link = response(&guest.command("INTEGRATOR", order.into()).await?)?;
                assert_eq!(early_link["success"], false, "{early_link}");
                assert_eq!(
                    early_link["modules"],
                    json!(["module_a", "module_b", "module_c", "module_d"])
                );
                let mut replies = Vec::new();
                for pair in pairs {
                    // Each close submits the request. Reading the object waits for the effect.
                    for letter in pair {
                        let args = json!({"module_name":format!("module_{}", letter.to_ascii_lowercase())});
                        let write = format!("printf '%s' '{args}' > /service/compile_module");
                        let closed = guest.command(&format!("BUILDER_{letter}"), write).await?;
                        assert!(
                            !closed["stdout"]
                                .as_str()
                                .ok_or("no shell output")?
                                .contains("wash:"),
                            "{closed}"
                        );
                    }
                    let guest = &guest;
                    let objects = async {
                        for letter in pair {
                            async move {
                                let name = format!("BUILDER_{letter}");
                                response(
                                    &guest
                                        .command(&name, "cat /service/compile_module".into())
                                        .await?,
                                )
                            };
                        }
                    }
                    .await?;
                    replies.extend(objects);
                }
                let mut inspections = Vec::new();
                for (index, letter) in pairs.as_flattened().iter().copied().enumerate().rev() {
                    let lower = letter.to_ascii_lowercase();
                    let artifact = format!("module_{lower}_artifact");
                    let object = response(
                        &guest
                            .command("VALIDATOR", format!("cat /service/object_{lower}"))
                            .await?,
                    )?;
                    assert_eq!(object, replies[index]["data"]["object"]);
                    let command = format!(
                        "echo '{{\"artifact\":\"{artifact}\"}}' > /service/validate_{lower} && cat /service/validate_{lower}"
                    );
                    let reply = response(&guest.command("VALIDATOR", command).await?)?;
                    assert_eq!(reply["data"]["input_object"], object, "{reply}");
                    assert_eq!(reply["data"]["artifact"], artifact);
                    assert_eq!(
                        reply["success"],
                        index >= 2,
                        "the second pair modified inputs of the first pair: {reply}"
                    );
                    inspections.push(reply);
                }
                // No builder has read its neighbors' changes while all four builds and initial validations ran.
                let mut notifications = Vec::new();
                for (reader, resources) in dependencies.iter().rev() {
                    for material in resources
                        .as_array()
                        .ok_or("builder inputs")?
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|name| *name != "BUILD_SLOTS")
                    {
                        let changed = crate::journal::one(replies.iter().filter(|r| {
                            r["data"]["agent"] != *reader
                                && r["data"]["shared_outputs"].get(material).is_some()
                        }))?;
                        let path = format!("/service/updates/{}", material.to_ascii_lowercase());
                        let update =
                            response(&guest.command(reader, format!("cat {path}")).await?)?;
                        assert_eq!(
                            update,
                            json!({"artifact":material, "value":changed["data"]["shared_outputs"][material], "object_id":changed["data"]["object"]["id"], "module":changed["data"]["module"]})
                        );
                        notifications.push((reader.clone(), update));
                    }
                }
                assert_eq!(notifications.len(), 8);
                let mut tests = Vec::new();
                for assessment in &inspections {
                    let module = assessment["data"]["module"]
                        .as_str()
                        .ok_or("validation module")?;
                    let lower = module.strip_prefix("module_").ok_or("invalid module")?;
                    let object = &assessment["data"]["input_object"];
                    let letter = lower.to_ascii_uppercase();
                    let notice = response(
                        &guest
                            .command("TEST_RUNNER", format!("cat /service/validation_{lower}"))
                            .await?,
                    )?;
                    assert_eq!(&notice, assessment);
                    let args = json!({"module_name":module});
                    let submit = format!("printf '%s' '{args}' > /service/run_build_tests_{lower}");
                    let mut current = object.clone();
                    if assessment["success"] == false {
                        let denied = guest.command("TEST_RUNNER", submit.clone()).await?;
                        assert!(
                            denied["stdout"]
                                .as_str()
                                .is_some_and(|text| text.contains("wash:")),
                            "{denied}"
                        );
                        let builder = format!("BUILDER_{letter}");
                        let failed = response(
                            &guest
                                .command(&builder, "cat /service/assessment".into())
                                .await?,
                        )?;
                        assert_eq!(&failed, assessment);
                        let rebuilt = response(&guest.command(&builder, format!("printf '%s' '{args}' > /service/compile_module && cat /service/compile_module")).await?)?;
                        assert_eq!(rebuilt["success"], true);
                        current = rebuilt["data"]["object"].clone();
                        assert_ne!(current["id"], object["id"]);
                        let read = response(
                            &guest
                                .command("VALIDATOR", format!("cat /service/object_{lower}"))
                                .await?,
                        )?;
                        assert_eq!(read, current);
                        let verify = json!({"artifact":format!("{module}_artifact")});
                        let reply=response(&guest.command("VALIDATOR",format!("printf '%s' '{verify}' > /service/validate_{lower} && cat /service/validate_{lower}")).await?)?;
                        assert_eq!(reply["data"]["input_object"], current);
                        assert_eq!(reply["success"], true, "{reply}");
                        let delivered = response(
                            &guest
                                .command("TEST_RUNNER", format!("cat /service/validation_{lower}"))
                                .await?,
                        )?;
                        assert_eq!(delivered, reply);
                        replies.push(rebuilt);
                    }
                    let test = response(
                        &guest
                            .command(
                                "TEST_RUNNER",
                                format!("{submit} && cat /service/run_build_tests_{lower}"),
                            )
                            .await?,
                    )?;
                    assert_eq!(test["data"]["input_object"], current);
                    assert_eq!(test["success"], true, "{test}");
                    let outcome = response(
                        &guest
                            .command(
                                &format!("BUILDER_{letter}"),
                                "cat /service/assessment".into(),
                            )
                            .await?,
                    )?;
                    assert_eq!(outcome, test);
                    tests.push(test);
                }
                // The integration guest chooses a different read order after all tests finished.
                for test in tests.iter().rev() {
                    let module = test["data"]["module"]
                        .as_str()
                        .ok_or("missing tested module")?;
                    let lower = module
                        .strip_prefix("module_")
                        .ok_or("invalid tested module")?;
                    if let Some(failed) = inspections
                        .iter()
                        .find(|v| v["success"] == false && v["data"]["module"] == module)
                    {
                        let negative = response(
                            &guest
                                .command("INTEGRATOR", format!("cat /service/assessment_{lower}"))
                                .await?,
                        )?;
                        assert_eq!(&negative, failed);
                    }
                    let observed = response(
                        &guest
                            .command("INTEGRATOR", format!("cat /service/assessment_{lower}"))
                            .await?,
                    )?;
                    assert_eq!(&observed, test);
                }
                // Rebuilding the first module now preserves the bytes but replaces its occurrence.
                let letter = pairs[0][0];
                let lower = letter.to_ascii_lowercase();
                let name = format!("module_{lower}");
                let builder = format!("BUILDER_{letter}");
                let previous = tests
                    .iter()
                    .find(|r| r["data"]["module"] == name)
                    .ok_or("no previous test")?;
                let mut previous_object = previous["data"]["input_object"].clone();
                let args = json!({"module_name":name});
                let validation_args = json!({"artifact":format!("{name}_artifact")});
                let mut link_replies = vec![early_link];
                let mut injected = Vec::new();
                loop {
                    let rebuilt = response(&guest.command(&builder, format!(
                        "echo '{args}' > /service/compile_module && cat /service/compile_module")).await?)?;
                    let object = rebuilt["data"]["object"].clone();
                    assert_eq!(object["bytes"], previous_object["bytes"]);
                    assert_ne!(object["id"], previous_object["id"]);
                    previous_object = object.clone();
                    replies.push(rebuilt);
                    let stale = response(&guest.command("INTEGRATOR", order.into()).await?)?;
                    assert_eq!(stale["modules"], json!([name]));
                    assert_eq!(stale["success"], false);
                    link_replies.push(stale.clone());
                    let published = response(
                        &guest
                            .command("VALIDATOR", format!("cat /service/object_{lower}"))
                            .await?,
                    )?;
                    assert_eq!(published, object);
                    let validated=response(&guest.command("VALIDATOR",format!(
                        "echo '{validation_args}' > /service/validate_{lower} && cat /service/validate_{lower}")).await?)?;
                    assert_eq!(validated["data"]["input_object"], object);
                    let delivered = response(
                        &guest
                            .command("TEST_RUNNER", format!("cat /service/validation_{lower}"))
                            .await?,
                    )?;
                    assert_eq!(delivered, validated);
                    let submit = format!("echo '{args}' > /service/run_build_tests_{lower}");
                    let assessed = if validated["success"] == true {
                        let untested = response(&guest.command("INTEGRATOR", order.into()).await?)?;
                        assert_eq!(untested, stale);
                        link_replies.push(untested);
                        let test = response(
                            &guest
                                .command(
                                    "TEST_RUNNER",
                                    format!("{submit} && cat /service/run_build_tests_{lower}"),
                                )
                                .await?,
                        )?;
                        assert_eq!(test["data"]["input_object"], object);
                        tests.push(test.clone());
                        test
                    } else {
                        let refused = guest.command("TEST_RUNNER", submit).await?;
                        assert!(
                            refused["stdout"]
                                .as_str()
                                .is_some_and(|s| s.contains("wash:")),
                            "{refused}"
                        );
                        validated.clone()
                    };
                    assert_eq!(
                        response(
                            &guest
                                .command(&builder, "cat /service/assessment".into())
                                .await?
                        )?,
                        assessed
                    );
                    assert_eq!(
                        response(
                            &guest
                                .command("INTEGRATOR", format!("cat /service/assessment_{lower}"))
                                .await?
                        )?,
                        assessed
                    );
                    let link = response(&guest.command("INTEGRATOR", order.into()).await?)?;
                    link_replies.push(link.clone());
                    if assessed["success"] == true {
                        assert_eq!(link["data"]["status"], "linked", "{link}");
                        assert_eq!(link["data"]["issues"], json!([]));
                        assert_eq!(link["data"]["inputs"][&name], object);
                        assert_eq!(
                            link["data"]["checks"][&name]["validate_artifact"],
                            validated["data"]["receipt"]
                        );
                        assert_eq!(
                            link["data"]["checks"][&name]["run_build_tests"],
                            assessed["data"]["receipt"]
                        );
                        break;
                    }
                    assert_eq!(link, stale);
                    assert_eq!(assessed["data"]["status"], "injected_failure");
                    let tool = assessed["tool_name"]
                        .as_str()
                        .ok_or("missing failed tool")?
                        .to_owned();
                    assert_eq!(Some(tool.as_str()), faults.get(injected.len()).map(|f| f.0));
                    injected.push(tool);
                }
                assert_eq!(injected.len(), faults.len());
                for (reader, notice) in &notifications {
                    let material = notice["artifact"]
                        .as_str()
                        .ok_or("missing artifact")?
                        .to_ascii_lowercase();
                    let empty = guest
                        .command(
                            reader,
                            format!("dd if=/service/updates/{material} iflag=nonblock"),
                        )
                        .await?;
                    assert!(
                        empty["stdout"]
                            .as_str()
                            .is_some_and(|s| s.contains("Resource temporarily unavailable")),
                        "{empty}"
                    );
                }
                for name in [
                    "BUILDER_A",
                    "BUILDER_B",
                    "BUILDER_C",
                    "BUILDER_D",
                    "VALIDATOR",
                    "TEST_RUNNER",
                    "INTEGRATOR",
                ] {
                    let exit = guest.command(name, "exit 0".into()).await?;
                    assert_eq!(exit["exit_status"], 0, "{exit}");
                }
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>((
                    replies,
                    inspections,
                    tests,
                    link_replies,
                    notifications,
                ))
            };
            async { runtime.await };
        };
        let ((replies, inspections, tests, link_replies, notifications), result) =
            hibana_runtime::race(
                trial,
                hibana_runtime::host::deadline(Duration::from_secs(40)),
            )
            .await?;
        save(&output.join("runtime-result.json"), &result)?;
        assert_eq!(result["protocol"]["status"], "complete", "{result}");
        assert_eq!(result["runtime_exit_code"], 0);
        assert_eq!(result["backend_errors"], json!([]));
        assert_eq!(result["score"]["complete"], true);
        assert_eq!(result["score"]["violations"], json!([]));
        let actual = result["score"]["events"]
            .as_array()
            .ok_or("missing simulator events")?;
        // Each failed validation needs a new build and validation; a failed test needs all three.
        let expected_effects = 20
            + faults
                .iter()
                .map(|(tool, _)| if *tool == "validate_artifact" { 2 } else { 3 })
                .sum::<usize>();
        assert_eq!(actual.len(), expected_effects);
        let evidence = crate::journal::Evidence::open(&events)?;
        let (dynamic, contracts) = projection::audit(&evidence.projection, &evidence.rows)?;
        let participants = fixture["fixtures"]
            .as_array()
            .ok_or("missing simulator participants")?;
        assert_eq!(participants.len(), 7);
        let journal = crate::journal::from_receipts(
            &evidence.rows,
            (&evidence.projection, contracts),
            participants,
            &dynamic,
        )?;
        use crate::journal::ReceiptTime::{ReceivedBefore, SentAfter};
        let mut used = std::collections::BTreeSet::new();
        let mut uses = Vec::new();
        let physical = journal.role("LINK_SERVICE")?;
        for (letter, inputs) in [
            ("A", ["SLOT_0", "CORE", "CONFIG"]),
            ("B", ["SLOT_0", "CORE", "MODELS"]),
            ("C", ["SLOT_1", "API", "MODELS"]),
            ("D", ["SLOT_1", "API", "CONFIG"]),
        ] {
            let name = format!("BUILDER_{letter}");
            let who = journal.role(letter)?;
            let file = journal.role(&format!("FILE_{letter}"))?;
            let effect = journal.role(&format!("EFFECT_{letter}"))?;
            let vf = journal.role(&format!("VERIFY_{letter}"))?;
            let tf = journal.role(&format!("TEST_{letter}"))?;
            let service = journal.role("INSPECTOR")?;
            let tester = journal.role("TESTER")?;
            let builds: Vec<_> = journal.calls.values().filter(|c| c.agent == name).collect();
            assert_eq!(
                builds.len(),
                1 + usize::from(pairs[0].iter().any(|ch| ch.to_string() == letter))
                    + usize::from(pairs[0][0].to_string() == letter) * (1 + faults.len())
            );
            for call in builds {
                assert_eq!(call.tool, "compile_module");
                assert!(replies.iter().any(|reply| reply == call.result.1));
                let order = ReceivedBefore(call.emitted).check(
                    journal.edge(file, who, who as u8),
                    &mut used,
                    call.arguments,
                )?;
                for input in inputs {
                    let resource = journal.role(input)?;
                    let work = ReceivedBefore(call.emitted).check(
                        journal.edge(resource, effect, resource as u8),
                        &mut used,
                        call.arguments,
                    )?;
                    assert!(order.received < work.sent);
                }
                let stored = SentAfter(call.result.0).check(
                    journal.edge(effect, physical, who as u8),
                    &mut used,
                    call.result.1,
                )?;
                let built = SentAfter(stored.received).check(
                    journal.edge(physical, who, who as u8),
                    &mut used,
                    call.result.1,
                )?;
                SentAfter(built.received).check(
                    journal.edge(who, file, who as u8),
                    &mut used,
                    call.result.1,
                )?;
                let object = &call.result.1["data"]["object"];
                let verify = crate::journal::one(journal.calls.values().filter(|c| {
                    c.tool == "validate_artifact"
                        && c.agent == "VALIDATOR"
                        && &c.result.1["data"]["input_object"] == object
                }))?;
                let candidate = SentAfter(call.result.0).check(
                    journal.edge(effect, vf, 54),
                    &mut used,
                    object,
                )?;
                let requested = ReceivedBefore(verify.emitted).check(
                    journal.edge(vf, service, who as u8),
                    &mut used,
                    verify.arguments,
                )?;
                assert!(candidate.received < requested.sent);
                let positive = verify.result.1["success"] == true;
                let decision = SentAfter(verify.result.0).check(
                    journal.edge(service, tester, if positive { vf as u8 } else { tf as u8 }),
                    &mut used,
                    verify.result.1,
                )?;
                SentAfter(verify.result.0).check(
                    journal.edge(service, vf, vf as u8),
                    &mut used,
                    verify.result.1,
                )?;
                let test = journal.calls.values().filter(|c| {
                    c.agent == "TEST_RUNNER"
                        && c.tool == "run_build_tests"
                        && &c.result.1["data"]["input_object"] == object
                });
                let (after, returned, label, file_label) = if positive {
                    let test = crate::journal::one(test)?;
                    let delivered = SentAfter(decision.received).check(
                        journal.edge(tester, tf, vf as u8),
                        &mut used,
                        verify.result.1,
                    )?;
                    let order = ReceivedBefore(test.emitted).check(
                        journal.edge(tf, tester, who as u8),
                        &mut used,
                        test.arguments,
                    )?;
                    assert!(delivered.received < order.sent);
                    assert!(tests.iter().any(|value| value == test.result.1));
                    (test.result.0, test.result.1, effect as u8, tf as u8)
                } else {
                    assert_eq!(test.count(), 0);
                    (decision.received, verify.result.1, who as u8, vf as u8)
                };
                let received = SentAfter(after).check(
                    journal.edge(tester, effect, label),
                    &mut used,
                    returned,
                )?;
                for (to, label) in [(tf, file_label), (file, 70), (physical, effect as u8)] {
                    SentAfter(received.received).check(
                        journal.edge(effect, to, label),
                        &mut used,
                        returned,
                    )?;
                }
                SentAfter(received.received).check(
                    journal.edge(physical, journal.role("INTEGRATION_FILE")?, effect as u8),
                    &mut used,
                    returned,
                )?;
                uses.push((inputs, call));
            }
        }
        for (reader, update) in &notifications {
            let name = update["artifact"].as_str().ok_or("missing update name")?;
            let resource = journal.role(match name {
                "CORE_LIB" => "CORE",
                "DATA_MODELS" => "MODELS",
                "API_TYPES" => "API",
                "CONFIG" => "CONFIG",
                _ => return Err("unexpected shared build material".into()),
            })?;
            let built = crate::journal::one(journal.calls.values().filter(|call| {
                call.tool == "compile_module"
                    && call.result.1["data"]["object"]["id"] == update["object_id"]
            }))?;
            assert_eq!(
                built.result.1["data"]["shared_outputs"][name],
                update["value"]
            );
            let from = journal.role(&format!(
                "EFFECT_{}",
                built.agent.trim_start_matches("BUILDER_")
            ))?;
            let to = journal.role(&format!("FILE_{}", reader.trim_start_matches("BUILDER_")))?;
            let edge = journal.edge(from, to, resource as u8);
            assert_eq!(edge.count(), 1);
            SentAfter(built.result.0).check(
                journal.edge(from, to, resource as u8),
                &mut used,
                update,
            )?;
        }
        assert_eq!(journal.calls.len(), expected_effects);
        let call =
            crate::journal::one(journal.calls.values().filter(|c| c.tool == "link_modules"))?;
        let link_file = journal.role("LINK_FILE")?;
        let linker = journal.role("LINKER")?;
        let mut after = 0;
        for reply in &link_replies {
            let order = SentAfter(after).check(
                journal.edge(link_file, linker, linker as u8),
                &mut used,
                call.arguments,
            )?;
            let mut last = order.received;
            for slot in ["SLOT_0", "SLOT_1"] {
                let slot = journal.role(slot)?;
                let received = SentAfter(order.received).check(
                    journal.edge(slot, physical, slot as u8),
                    &mut used,
                    call.arguments,
                )?;
                last = last.max(received.received);
            }
            if reply["success"] == true {
                assert_eq!(call.result.1, reply);
                assert!(last < call.emitted);
                last = call.result.0;
            }
            let r = SentAfter(last).check(
                journal.edge(physical, linker, physical as u8),
                &mut used,
                reply,
            )?;
            after = SentAfter(r.received)
                .check(
                    journal.edge(linker, link_file, physical as u8),
                    &mut used,
                    reply,
                )?
                .received;
        }
        for call in journal.calls.values() {
            let event = crate::journal::one(actual.iter().filter(|e| {
                e["tool"] == call.tool
                    && e["agent"] == call.agent
                    && &e["args"] == call.arguments
                    && e["result"] == call.result.1["data"]
            }))?;
            assert_eq!(event["success"], call.result.1["success"]);
        }
        let overlap = crate::journal::exclusive_use(&uses)?;
        assert_eq!((overlap.pairs, overlap.peak), (2, 2));
        save(
            &output.join("audit.json"),
            &json!({"task":"10H","run":evidence.events_hash,"dynamic_protocol":dynamic,"compile_replies":replies,"material_notifications":notifications,"initial_inspections":inspections,"tests":tests,"link_attempts":link_replies,
            "matched_request_and_result_receipts":used.len(),"overlapping_compile_pairs":overlap.pairs,
            "peak_simultaneous_compiles":overlap.peak,"task_qualified":false}),
        )?;
        let first = journal
            .calls
            .values()
            .min_by_key(|call| call.started.0)
            .ok_or("no compile started")?;
        first_builders.insert(first.agent.to_owned());
    }
    let expected = schedules
        .iter()
        .map(|(pairs, _)| format!("BUILDER_{}", pairs[0][0]))
        .collect();
    assert_eq!(first_builders, expected);
    Ok(())
}
