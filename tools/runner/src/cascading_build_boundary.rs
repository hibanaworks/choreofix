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
            let (guest, runtime) = process::guest(
                (&binary, &directory),
                module,
                &["10M"],
                &output,
                trace,
                simulator,
            )?;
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
    four_builder_trials(
        &[
            ([['D', 'B'], ['A', 'C']], &[]),
            ([['A', 'C'], ['D', 'B']], &[]),
            ([['B', 'D'], ['C', 'A']], &[]),
            ([['C', 'A'], ['B', 'D']], &[]),
        ],
        FourBuilderSchedule::AfterInspection,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "B submits a replacement before inspection and reads it after D rebuilds"]
async fn four_builders_leave_a_replacement_unread() -> Result<()> {
    four_builder_trials(
        &[([['B', 'D'], ['C', 'A']], &[])],
        FourBuilderSchedule::AfterD,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "matched early submission with B reading its object before D rebuilds"]
async fn four_builders_read_b_before_d_rebuilds() -> Result<()> {
    four_builder_trials(
        &[([['B', 'D'], ['C', 'A']], &[])],
        FourBuilderSchedule::BeforeD,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "a replacement reply can arrive before either neighbor reads its material notice"]
async fn four_builders_receive_the_rebuild_before_neighbors_read_the_change() -> Result<()> {
    four_builder_trials(
        &[([['B', 'D'], ['C', 'A']], &[])],
        FourBuilderSchedule::BeforePeerUpdates,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "the validator can receive replacement candidates while peer material notices remain unread"]
async fn four_builders_validate_replacements_before_neighbors_read_the_changes() -> Result<()> {
    four_builder_trials(
        &[([['B', 'D'], ['C', 'A']], &[])],
        FourBuilderSchedule::BeforePeerUpdatesAndTests,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "uses seven real shells, unread material publications and the original 10H simulator"]
async fn four_builders_close_with_unread_materials_after_a_successful_link() -> Result<()> {
    four_builder_trials(
        &[([['A', 'C'], ['D', 'B']], &[])],
        FourBuilderSchedule::UnreadMaterialsAtExit,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "seven wash guests complete while the integrator leaves A and D assessments unread"]
async fn four_builders_link_and_exit_with_unread_integration_assessments() -> Result<()> {
    four_builder_trials(
        &[([['A', 'C'], ['D', 'B']], &[])],
        FourBuilderSchedule::UnreadAssessmentsAtExit,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "four-module tests use real passing checks even when validation notices remain unread at exit"]
async fn four_builders_test_current_objects_without_reading_validation_notices() -> Result<()> {
    four_builder_trials(
        &[([['A', 'C'], ['D', 'B']], &[])],
        FourBuilderSchedule::UnreadValidationsAtExit,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the current 10H executable and seven real wash shells"]
async fn waiting_for_d_does_not_block_a_repair() -> Result<()> {
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let root = PathBuf::from(std::env::var("CHOREOFIX_EVIDENCE_ROOT")?);
    let output = root.join(format!(
        "10h-waiting-for-d-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir_all(&output)?;
    let binary = PathBuf::from(std::env::var("CHOREOFIX_CASCADING_BUILD_WASI_BINARY")?);
    let receipt = PathBuf::from(std::env::var("CHOREOFIX_CASCADING_BUILD_BUILD_RECEIPT")?);
    archive_build_receipt(&binary, &receipt, &output)?;
    projection::archive(&binary, &output, "10H")?;
    let trace = Trace::create(&output.join("events.jsonl"))?;
    let (world, fixture) =
        oracle::Simulator::new("10H", 0, 0.1, trace.clone(), &[("run_build_tests", 0)])?;
    save(&output.join("simulator-fixture.json"), &fixture)?;
    let module = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let (guest, runtime) =
        process::guest((&binary, &output), module, &["10H"], &output, trace, world)?;
    let operations = async {
        async {
            let read = guest
                .command("INTEGRATOR", "cat /service/assessment_d".into())
                .await?;
            assert!(
                read["stdout"]
                    .as_str()
                    .is_some_and(|s| s.contains("Operation canceled")),
                "{read}"
            );
        };
        async {
            let build = r#"echo '{"module_name":"module_a"}' > /service/compile_module && cat /service/compiled_object"#;
            let validate = r#"echo '{"artifact":"module_a_artifact"}' > /service/validate_a && cat /service/validate_a"#;
            let test = r#"echo '{"module_name":"module_a"}' > /service/run_build_tests_a && cat /service/run_build_tests_a"#;
            let first = response(&guest.command("BUILDER_A", build.into()).await?)?;
            let original = &first["data"]["object"];
            let object = response(
                &guest
                    .command("VALIDATOR", "cat /service/object_a".into())
                    .await?,
            )?;
            assert_eq!(&object, original);
            let checked = response(&guest.command("VALIDATOR", validate.into()).await?)?;
            assert_eq!(checked["success"], true);
            let failed = response(&guest.command("TEST_RUNNER", test.into()).await?)?;
            assert_eq!(failed["data"]["status"], "injected_failure");
            assert_eq!(&failed["data"]["input_object"], original);
            assert_eq!(
                response(
                    &guest
                        .command("BUILDER_A", "cat /service/assessment".into())
                        .await?
                )?,
                failed
            );
            let rebuilt = response(&guest.command("BUILDER_A", build.into()).await?)?;
            let replacement = &rebuilt["data"]["object"];
            assert_ne!(replacement["id"], original["id"]);
            assert_eq!(replacement["bytes"], original["bytes"]);
            let object = response(
                &guest
                    .command("VALIDATOR", "cat /service/object_a".into())
                    .await?,
            )?;
            assert_eq!(&object, replacement);
            let checked = response(&guest.command("VALIDATOR", validate.into()).await?)?;
            assert_eq!(checked["success"], true);
            assert_eq!(&checked["data"]["input_object"], replacement);
            let interrupt = guest.command("INTEGRATOR", "\u{3}".into()).await?;
            assert_eq!(interrupt, json!({"read_interrupt_delivered":true}));
        };
        Ok(())
    };
    let exited = async {
        let result = runtime.await?;
        Err(format!("10H exited before the replacement was checked: {result}").into())
    };
    hibana_runtime::race(
        hibana_runtime::race(operations, exited),
        hibana_runtime::host::deadline(Duration::from_secs(40)),
    )
    .await
}

#[derive(Clone, Copy, PartialEq)]
enum FourBuilderSchedule {
    BlockingTestAcrossRepair,
    NonblockingRejectedTest,
    UnreadValidationsAtExit,
    UnreadAssessmentsAtExit,
    UnreadMaterialsAtExit,
    BeforePeerUpdates,
    BeforePeerUpdatesAndTests,
    AfterInspection,
    BeforeD,
    AfterD,
}

#[hibana_runtime::main]
#[test]
#[ignore = "uses the frozen Wasm build and the original 10H simulator"]
async fn four_builders_recover_from_actual_validation_and_test_failures() -> Result<()> {
    // The common simulator counts only eligible checks for fault injection.
    // Four current objects pass before a same-byte rebuild replaces one of them.
    four_builder_trials(
        &[
            ([['A', 'C'], ['D', 'B']], &[("run_build_tests", 4)]),
            (
                [['D', 'B'], ['A', 'C']],
                &[("validate_artifact", 4), ("run_build_tests", 4)],
            ),
        ],
        FourBuilderSchedule::AfterInspection,
    )
    .await
}

type FourBuilderTrial<'a> = ([[char; 2]; 2], &'a [(&'a str, u32)]);

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests, current 10H runtime and common simulator"]
async fn four_builders_retry_a_nonblocking_test_after_repair_and_link() -> Result<()> {
    four_builder_trials(
        &[
            ([['A', 'C'], ['D', 'B']], &[]),
            ([['B', 'D'], ['C', 'A']], &[]),
            ([['C', 'A'], ['B', 'D']], &[("run_build_tests", 4)]),
            (
                [['D', 'B'], ['A', 'C']],
                &[("validate_artifact", 4), ("run_build_tests", 4)],
            ),
        ],
        FourBuilderSchedule::NonblockingRejectedTest,
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests, current 10H runtime and common simulator"]
async fn a_blocking_test_submitted_before_repair_uses_only_the_revalidated_object() -> Result<()> {
    four_builder_trials(
        &[([['A', 'C'], ['D', 'B']], &[])],
        FourBuilderSchedule::BlockingTestAcrossRepair,
    )
    .await
}

#[hibana_runtime::scope]
async fn four_builder_trials(
    schedules: &[FourBuilderTrial],
    replacement: FourBuilderSchedule,
) -> Result<()> {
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
                "replacement_read":match replacement {
                    FourBuilderSchedule::BlockingTestAcrossRepair => "one ordinary test write before repair; its result names the revalidated object",
                    FourBuilderSchedule::NonblockingRejectedTest => "nonblocking test after negative validation, ordinary test after repair",
                    FourBuilderSchedule::AfterInspection => "ordinary",
                    FourBuilderSchedule::UnreadValidationsAtExit => "tester leaves all validation publications unread and uses only actual passing checks",
                    FourBuilderSchedule::UnreadAssessmentsAtExit => "the integrator leaves A and D assessments unread through link and shell exit",
                    FourBuilderSchedule::UnreadMaterialsAtExit => "B exits after the successful link with both original material notices unread",
                    FourBuilderSchedule::BeforeD => "B before D's rebuild",
                    FourBuilderSchedule::BeforePeerUpdates => "B before A and C read the changed materials",
                    FourBuilderSchedule::BeforePeerUpdatesAndTests => "B before A and C read the changed materials; notices after functional tests",
                    FourBuilderSchedule::AfterD => "B after D's rebuild",
                },
                "runtime_binary_sha256":artifact["runtime_binary_sha256"],"guest_wasm_sha256":digest(module)?,
                "compiled_projection_sha256":projection_hash
            }),
        )?;
        let events = output.join("events.jsonl");
        let trace = Trace::create(&events)?;
        let (world, fixture) = oracle::Simulator::new("10H", 0, 0.1, trace.clone(), faults)?;
        save(&output.join("simulator-fixture.json"), &fixture)?;
        let (guest, runtime) =
            process::guest((&binary, &output), module, &["10H"], &output, trace, world)?;
        let rejected_test = async |lower: &str, args: &Value, redirect: &str| -> Result<()> {
            if replacement == FourBuilderSchedule::NonblockingRejectedTest {
                let path = format!("/service/run_build_tests_{lower}");
                let command =
                    format!("printf '%s' '{args}' | dd of={path} oflag=nonblock; echo status=$?");
                let reply = guest.command("TEST_RUNNER", command).await?;
                assert_eq!(
                    reply["stdout"],
                    format!(
                        "wash: nonblocking output {path}: Resource temporarily unavailable (os error 6)\nstatus=2\nwash> "
                    )
                );
            } else {
                let reply = guest.command("TEST_RUNNER", redirect.to_owned()).await?;
                assert!(
                    reply["stdout"]
                        .as_str()
                        .is_some_and(|s| s.contains("wash:")),
                    "{reply}"
                );
            }
            Ok(())
        };
        let metadata: Value = serde_json::from_slice(include_bytes!(
            "../../../benchmark/descriptions/10H/metadata.json"
        ))?;
        let dependencies = metadata["agent_resources"]
            .as_object()
            .ok_or("missing builder dependencies")?;
        let trial = async {
            async {
                if replacement == FourBuilderSchedule::BeforePeerUpdatesAndTests {
                    for role in ["VALIDATOR", "TEST_RUNNER"] {
                        let initial = response(
                            &guest
                                .command(role, "cat /service/build_status".into())
                                .await?,
                        )?;
                        assert_eq!(initial.get("last_link"), Some(&Value::Null));
                        let modules = initial["modules"].as_object().ok_or("module snapshot")?;
                        assert_eq!(modules.len(), 4);
                        for name in ["module_a", "module_b", "module_c", "module_d"] {
                            assert_eq!(modules[name], json!({"build":null,"assessment":null}));
                        }
                        let denied = guest
                            .command(role, "echo forged > /service/build_status".into())
                            .await?;
                        assert!(
                            denied["stdout"]
                                .as_str()
                                .is_some_and(|s| s.contains("Permission denied")),
                            "{denied}"
                        );
                    }
                }
                for (role, path) in [
                    ("BUILDER_D", "/service/updates/config"),
                    ("BUILDER_B", "/service/compiled_object"),
                    ("VALIDATOR", "/service/object_b"),
                    ("TEST_RUNNER", "/service/validation_a"),
                    ("INTEGRATOR", "/service/assessment_c"),
                ] {
                    let denied = guest.command(role, format!("echo x > {path}")).await?;
                    assert!(
                        denied["stdout"]
                            .as_str()
                            .is_some_and(|out| out.contains("Permission denied")),
                        "{denied}"
                    );
                }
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
                        "echo '{\"artifact\":\"module_a_artifact\"}' > /service/validate_a; echo status=$?".into(),
                    )
                    .await?;
                let output = early["stdout"].as_str().ok_or("early validation output")?;
                assert!(
                    output.contains("close output /service/validate_a: Permission denied"),
                    "{early}"
                );
                assert!(output.ends_with("status=2\nwash> "), "{early}");
                let early = guest
                    .command(
                        "INTEGRATOR",
                        "dd if=/service/assessment_a iflag=nonblock; echo status=$?".into(),
                    )
                    .await?;
                let output = early["stdout"].as_str().ok_or("nonblocking read output")?;
                assert!(
                    output.contains("Resource temporarily unavailable"),
                    "{early}"
                );
                assert!(output.ends_with("status=2\nwash> "), "{early}");
                let order = "echo '{\"modules\":\"module_d,module_c,module_b,module_a\"}' > /service/link_modules && cat /service/link_modules";
                if replacement == FourBuilderSchedule::BeforePeerUpdatesAndTests {
                    let idle = guest.command("INTEGRATOR", "\u{3}".into()).await?;
                    assert_eq!(idle, json!({"read_interrupt_delivered":false}));
                    async {
                        async {
                            let read = guest
                                .command(
                                    "INTEGRATOR",
                                    "cat /service/assessment_d; echo status=$?".into(),
                                )
                                .await?;
                            let text = read["stdout"].as_str().ok_or("interrupt output")?;
                            assert!(
                                text.contains("os error 11") && text.ends_with("status=2\nwash> "),
                                "{text}"
                            );
                        };
                        async {
                            let other = guest.command("BUILDER_D", "\u{3}".into()).await?;
                            assert_eq!(other, json!({"read_interrupt_delivered":false}));
                            loop {
                                let reply = guest.command("INTEGRATOR", "\u{3}".into()).await?;
                                if reply["read_interrupt_delivered"]
                                    .as_bool()
                                    .ok_or("interrupt receipt")?
                                {
                                    break;
                                }
                            }
                        };
                        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
                    }
                    .await?;
                }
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
                                        .command(&name, "cat /service/compiled_object".into())
                                        .await?,
                                )
                            };
                        }
                    }
                    .await?;
                    replies.extend(objects);
                }
                // A builder may submit its replacement while its first object still awaits inspection.
                let early_b = matches!(
                    replacement,
                    FourBuilderSchedule::BeforeD
                        | FourBuilderSchedule::AfterD
                        | FourBuilderSchedule::BeforePeerUpdates
                        | FourBuilderSchedule::BeforePeerUpdatesAndTests
                );
                if early_b {
                    let write = r#"echo '{"module_name":"module_b"}' > /service/compile_module"#;
                    let closed = guest.command("BUILDER_B", write.into()).await?;
                    assert!(
                        !closed["stdout"]
                            .as_str()
                            .ok_or("no shell output")?
                            .contains("wash:"),
                        "{closed}"
                    );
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
                let initial = replies.clone();
                let read_changes = async || {
                    let mut notifications = Vec::new();
                    for (reader, resources) in dependencies.iter().rev() {
                        if replacement == FourBuilderSchedule::UnreadMaterialsAtExit
                            && reader == "BUILDER_B"
                        {
                            continue;
                        }
                        for material in resources
                            .as_array()
                            .ok_or("builder inputs")?
                            .iter()
                            .filter_map(Value::as_str)
                            .filter(|name| *name != "BUILD_SLOTS")
                        {
                            let changed = crate::journal::one(initial.iter().filter(|r| {
                                r["data"]["agent"] != *reader
                                    && r["data"]["shared_outputs"].get(material).is_some()
                            }))?;
                            let path =
                                format!("/service/updates/{}", material.to_ascii_lowercase());
                            let update =
                                response(&guest.command(reader, format!("cat {path}")).await?)?;
                            assert_eq!(
                                update,
                                json!({"artifact":material, "value":changed["data"]["shared_outputs"][material], "object_id":changed["data"]["object"]["id"], "module":changed["data"]["module"]})
                            );
                            notifications.push((reader.clone(), update));
                        }
                    }
                    let expected_reads =
                        if replacement == FourBuilderSchedule::UnreadMaterialsAtExit {
                            6
                        } else {
                            8
                        };
                    assert_eq!(notifications.len(), expected_reads);
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(notifications)
                };
                let mut initial_notices = if matches!(
                    replacement,
                    FourBuilderSchedule::BeforePeerUpdates
                        | FourBuilderSchedule::BeforePeerUpdatesAndTests
                ) {
                    None
                } else {
                    Some(read_changes().await?)
                };
                let mut b_object = None;
                let mut tests = Vec::new();
                for assessment in &inspections {
                    let module = assessment["data"]["module"]
                        .as_str()
                        .ok_or("validation module")?;
                    let lower = module.strip_prefix("module_").ok_or("invalid module")?;
                    let object = &assessment["data"]["input_object"];
                    let letter = lower.to_ascii_uppercase();
                    if replacement != FourBuilderSchedule::UnreadValidationsAtExit {
                        let notice = response(
                            &guest
                                .command("TEST_RUNNER", format!("cat /service/validation_{lower}"))
                                .await?,
                        )?;
                        assert_eq!(&notice, assessment);
                    }
                    let args = json!({"module_name":module});
                    let submit = format!("printf '%s' '{args}' > /service/run_build_tests_{lower}");
                    let mut current = object.clone();
                    let early_test = if assessment["success"] == false {
                        let queue_test =
                            replacement == FourBuilderSchedule::BlockingTestAcrossRepair;
                        if !queue_test {
                            rejected_test(lower, &args, &submit).await?;
                        }
                        let builder = format!("BUILDER_{letter}");
                        let failed = response(
                            &guest
                                .command(&builder, "cat /service/assessment".into())
                                .await?,
                        )?;
                        assert_eq!(&failed, assessment);
                        if matches!(
                            replacement,
                            FourBuilderSchedule::BeforeD
                                | FourBuilderSchedule::BeforePeerUpdates
                                | FourBuilderSchedule::BeforePeerUpdatesAndTests
                        ) && letter == "D"
                        {
                            b_object = Some(response(
                                &guest
                                    .command("BUILDER_B", "cat /service/compiled_object".into())
                                    .await?,
                            )?);
                            if replacement == FourBuilderSchedule::BeforePeerUpdates {
                                initial_notices = Some(read_changes().await?);
                            }
                        }
                        let repair = async {
                            let rebuilt = if early_b && letter == "B" {
                                if let Some(object) = b_object.take() {
                                    object
                                } else {
                                    response(
                                        &guest
                                            .command(
                                                &builder,
                                                "cat /service/compiled_object".into(),
                                            )
                                            .await?,
                                    )?
                                }
                            } else {
                                let read = format!(
                                    "printf '%s' '{args}' > /service/compile_module && cat /service/compiled_object"
                                );
                                response(&guest.command(&builder, read).await?)?
                            };
                            assert_eq!(rebuilt["success"], true);
                            let current = &rebuilt["data"]["object"];
                            assert_ne!(current["id"], object["id"]);
                            let read = response(
                                &guest
                                    .command("VALIDATOR", format!("cat /service/object_{lower}"))
                                    .await?,
                            )?;
                            assert_eq!(&read, current);
                            let verify = json!({"artifact":format!("{module}_artifact")});
                            let reply=response(&guest.command("VALIDATOR",format!("printf '%s' '{verify}' > /service/validate_{lower} && cat /service/validate_{lower}")).await?)?;
                            assert_eq!(&reply["data"]["input_object"], current);
                            assert_eq!(reply["success"], true, "{reply}");
                            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((rebuilt, reply))
                        };
                        let (early_test, (rebuilt, reply)) = if queue_test {
                            let (test, repaired) = async {
                                async {
                                    let command =
                                        format!("{submit} && cat /service/run_build_tests_{lower}");
                                    response(&guest.command("TEST_RUNNER", command).await?)
                                };
                                async { repair.await };
                            }
                            .await?;
                            (Some(test), repaired)
                        } else {
                            (None, repair.await?)
                        };
                        current = rebuilt["data"]["object"].clone();
                        if replacement != FourBuilderSchedule::UnreadValidationsAtExit {
                            let delivered = response(
                                &guest
                                    .command(
                                        "TEST_RUNNER",
                                        format!("cat /service/validation_{lower}"),
                                    )
                                    .await?,
                            )?;
                            assert_eq!(delivered, reply);
                        }
                        replies.push(rebuilt);
                        early_test
                    } else {
                        None
                    };
                    let test = match early_test {
                        Some(test) => test,
                        None => response(
                            &guest
                                .command(
                                    "TEST_RUNNER",
                                    format!("{submit} && cat /service/run_build_tests_{lower}"),
                                )
                                .await?,
                        )?,
                    };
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
                let notifications = match initial_notices {
                    Some(notices) => notices,
                    None => read_changes().await?,
                };
                for test in tests.iter().rev() {
                    let module = test["data"]["module"]
                        .as_str()
                        .ok_or("missing tested module")?;
                    let lower = module
                        .strip_prefix("module_")
                        .ok_or("invalid tested module")?;
                    if replacement == FourBuilderSchedule::UnreadAssessmentsAtExit
                        && matches!(lower, "a" | "d")
                    {
                        continue;
                    }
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
                    let rebuilt = response(
                        &guest
                            .command(
                                &builder,
                                format!(
                                    "echo '{args}' > /service/compile_module && cat /service/compiled_object"
                                ),
                            )
                            .await?,
                    )?;
                    let object = rebuilt["data"]["object"].clone();
                    assert_eq!(object["bytes"], previous_object["bytes"]);
                    assert_ne!(object["id"], previous_object["id"]);
                    if replacement == FourBuilderSchedule::BeforePeerUpdatesAndTests {
                        let status = response(
                            &guest
                                .command("TEST_RUNNER", "cat /service/build_status".into())
                                .await?,
                        )?;
                        assert_eq!(status["last_link"], *link_replies.last().unwrap());
                        assert_eq!(status["modules"][&name]["build"], object["id"]);
                        assert_eq!(
                            status["modules"][&name]["assessment"]["object"],
                            previous_object["id"]
                        );
                        assert_eq!(
                            status["modules"][&name]["assessment"]["tool"],
                            "run_build_tests"
                        );
                    }
                    previous_object = object.clone();
                    replies.push(rebuilt);
                    let stale = response(&guest.command("INTEGRATOR", order.into()).await?)?;
                    assert_eq!(stale["modules"], json!([name]));
                    assert_eq!(stale["success"], false);
                    link_replies.push(stale.clone());
                    if replacement == FourBuilderSchedule::BeforePeerUpdatesAndTests {
                        for role in ["TEST_RUNNER", "VALIDATOR"] {
                            let observed = response(
                                &guest
                                    .command(role, "cat /service/build_status".into())
                                    .await?,
                            )?;
                            assert_eq!(observed["last_link"], stale);
                        }
                    }
                    let published = response(
                        &guest
                            .command("VALIDATOR", format!("cat /service/object_{lower}"))
                            .await?,
                    )?;
                    assert_eq!(published, object);
                    let validated=response(&guest.command("VALIDATOR",format!(
                        "echo '{validation_args}' > /service/validate_{lower} && cat /service/validate_{lower}")).await?)?;
                    assert_eq!(validated["data"]["input_object"], object);
                    if replacement != FourBuilderSchedule::UnreadValidationsAtExit {
                        let delivered = response(
                            &guest
                                .command("TEST_RUNNER", format!("cat /service/validation_{lower}"))
                                .await?,
                        )?;
                        assert_eq!(delivered, validated);
                    }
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
                        rejected_test(&lower.to_string(), &args, &submit).await?;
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
                    if replacement != FourBuilderSchedule::UnreadAssessmentsAtExit
                        || !matches!(letter, 'A' | 'D')
                    {
                        assert_eq!(
                            response(
                                &guest
                                    .command(
                                        "INTEGRATOR",
                                        format!("cat /service/assessment_{lower}")
                                    )
                                    .await?
                            )?,
                            assessed
                        );
                    }
                    let link = response(&guest.command("INTEGRATOR", order.into()).await?)?;
                    link_replies.push(link.clone());
                    if replacement == FourBuilderSchedule::BeforePeerUpdatesAndTests {
                        for role in ["VALIDATOR", "TEST_RUNNER"] {
                            let observed = response(
                                &guest
                                    .command(role, "cat /service/build_status".into())
                                    .await?,
                            )?;
                            assert_eq!(observed["last_link"], link);
                            assert_eq!(observed["modules"][&name]["build"], object["id"]);
                            assert_eq!(
                                observed["modules"][&name]["assessment"],
                                json!({
                                    "object": object["id"], "tool": assessed["tool_name"], "success": assessed["success"]
                                })
                            );
                        }
                    }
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
        evidence.audit_with("10H", |journal, mut report| {
            assert_eq!(journal.participants.len(), 7);
            assert_eq!(journal.calls.len(), expected_effects);
            assert_eq!(report["overlapping_compile_pairs"], 2);
            assert_eq!(report["peak_simultaneous_compiles"], 2);
            let unread = if replacement == FourBuilderSchedule::UnreadMaterialsAtExit {
                2
            } else {
                0
            };
            assert_eq!(
                report["material_notifications"],
                notifications.len() + unread
            );
            assert_eq!(report["link_attempts"], link_replies.len());
            for letter in ['A', 'B', 'C', 'D'] {
                let agent = format!("BUILDER_{letter}");
                let count = 1
                    + usize::from(pairs[0].contains(&letter))
                    + usize::from(pairs[0][0] == letter) * (1 + faults.len());
                assert_eq!(
                    journal.calls.values().filter(|c| c.agent == agent).count(),
                    count
                );
            }
            for (tool, guest_replies) in [
                ("compile_module", &replies),
                ("validate_artifact", &inspections),
                ("run_build_tests", &tests),
            ] {
                for reply in guest_replies {
                    crate::journal::one(
                        journal
                            .calls
                            .values()
                            .filter(|c| c.tool == tool && c.result.1 == reply),
                    )?;
                }
            }
            if replacement == FourBuilderSchedule::BlockingTestAcrossRepair {
                for failed in inspections.iter().filter(|v| v["success"] == false) {
                    let module = failed["data"]["module"].as_str().ok_or("failed module")?;
                    let lower = module.strip_prefix("module_").ok_or("module prefix")?;
                    let path = format!("/service/run_build_tests_{lower}");
                    let args = json!({"module_name":module});
                    let command = format!("printf '%s' '{args}' > {path} && cat {path}");
                    let (sent, row) = crate::journal::one(
                        evidence.rows.iter().enumerate().filter(|(_, row)| {
                            row["direction"] == "to_runtime"
                                && row["message"]["agent"] == "TEST_RUNNER"
                                && row["message"]["command"] == command
                        }),
                    )?;
                    let validation = crate::journal::one(
                        journal.calls.values().filter(|c| c.result.1 == failed),
                    )?;
                    let repair = journal
                        .calls
                        .values()
                        .filter(|c| {
                            c.tool == "compile_module"
                                && c.arguments == &args
                                && c.emitted > validation.result.0
                        })
                        .min_by_key(|c| c.emitted)
                        .ok_or("missing repair")?;
                    let renewed = crate::journal::one(journal.calls.values().filter(|c| {
                        c.tool == "validate_artifact"
                            && c.result.1["success"] == true
                            && c.result.1["data"]["input_object"]
                                == repair.result.1["data"]["object"]
                    }))?;
                    let test = crate::journal::one(journal.calls.values().filter(|c| {
                        c.tool == "run_build_tests"
                            && c.result.1["data"]["input_object"]
                                == repair.result.1["data"]["object"]
                    }))?;
                    let (answered, _) = crate::journal::one(
                        evidence.rows.iter().enumerate().filter(|(_, reply)| {
                            reply["direction"] == "runtime"
                                && reply["message"]["type"] == "terminal"
                                && reply["message"]["id"] == row["message"]["id"]
                        }),
                    )?;
                    assert!(validation.result.0 < sent && sent < repair.emitted);
                    assert!(
                        repair.result.0 < renewed.emitted
                            && renewed.result.0 < test.emitted
                            && test.result.0 < answered
                    );
                }
            }
            report["compile_replies"] = json!(replies);
            report["initial_inspections"] = json!(inspections);
            report["tests"] = json!(tests);
            report["link_attempts"] = json!(link_replies);
            report["shell_material_reads"] = json!(notifications);
            report["task_qualified"] = json!(false);
            save(&output.join("audit.json"), &report)?;
            let first = journal
                .calls
                .values()
                .min_by_key(|call| call.started.0)
                .ok_or("no compile started")?;
            first_builders.insert(first.agent.to_owned());
            Ok(())
        })?;
    }
    let expected = schedules
        .iter()
        .map(|(pairs, _)| format!("BUILDER_{}", pairs[0][0]))
        .collect();
    assert_eq!(first_builders, expected);
    Ok(())
}
