use crate::{
    evidence::{Result, Trace, archive_build_receipt, digest, save},
    oracle, process, projection,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and the source-bound 16H runtime"]
async fn migration_requires_security_approval_before_using_either_resource() -> Result<()> {
    published_images(
        "16h-migration",
        &[
            ("exit-unused", "frontend", false),
            ("unread-order-exit", "backend", false),
            ("unread-result-exit", "frontend", false),
            ("production-first", "backend", false),
            ("retry", "frontend", false),
        ],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the current 16M runtime, build receipt and wash guest"]
async fn actual_wash_pipeline_recovers_builds_qa_and_deployment() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(root)?;
    let runtime = PathBuf::from(
        std::env::var_os("CHOREOFIX_CICD_PIPELINE_WASI_BINARY").ok_or("16M executable")?,
    );
    let receipt = PathBuf::from(
        std::env::var_os("CHOREOFIX_CICD_PIPELINE_BUILD_RECEIPT").ok_or("16M build receipt")?,
    );
    let evidence =
        PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("16M evidence root")?);
    fs::create_dir_all(&evidence)?;
    let output = evidence.join("cicd-pipeline-wasi");
    fs::create_dir(&output)?;
    let build = archive_build_receipt(&runtime, &receipt, &output)?;
    let runtime_sha = digest(&runtime)?;
    let artifact = projection::archive(&runtime, &output, "16M")?;
    assert_eq!(artifact["runtime_binary_sha256"], runtime_sha);
    let projection = output.join("projection.json");
    let projection_sha = digest(&projection)?;
    let wasm = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let wasm_sha = digest(wasm)?;
    let mut cases = Vec::new();
    for (case, failures, first, expected_effects, expected_production, repair) in [
        ("backend-first", &[][..], "backend", 14, 1, None),
        (
            "staging-deploy-failure",
            &[("deploy_staging", 0)][..],
            "backend",
            11,
            0,
            None,
        ),
        (
            "staging-rejection",
            &[("run_smoke_tests", 0)][..],
            "frontend",
            12,
            0,
            None,
        ),
        (
            "production-smoke-failure",
            &[("run_smoke_tests", 1)][..],
            "frontend",
            14,
            1,
            None,
        ),
        (
            "both-compile-recovery",
            &[("compile_code", 0)][..],
            "frontend",
            16,
            1,
            None,
        ),
        (
            "both-unit-recovery",
            &[("run_unit_tests", 0)][..],
            "backend",
            18,
            1,
            None,
        ),
        (
            "repeated-compile-recovery",
            &[("compile_code", 0), ("compile_code", 1)][..],
            "frontend",
            18,
            1,
            None,
        ),
        (
            "qa-repair-frontend",
            &[("run_integration_tests", 0)][..],
            "backend",
            20,
            1,
            Some(("frontend", true)),
        ),
        (
            "qa-repair-backend",
            &[("run_e2e_tests", 0)][..],
            "frontend",
            20,
            1,
            Some(("backend", true)),
        ),
        (
            "qa-repair-both",
            &[("run_e2e_tests", 0)][..],
            "backend",
            23,
            1,
            Some(("both", true)),
        ),
        (
            "qa-repair-rejected",
            &[("run_integration_tests", 0), ("run_integration_tests", 1)][..],
            "frontend",
            15,
            0,
            Some(("backend", false)),
        ),
        (
            "build-and-qa-recovery",
            &[
                ("compile_code", 0),
                ("run_unit_tests", 0),
                ("run_integration_tests", 0),
                ("run_e2e_tests", 0),
            ][..],
            "frontend",
            26,
            1,
            Some(("backend", true)),
        ),
    ] {
        let directory = output.join(case);
        fs::create_dir(&directory)?;
        let trace = Trace::create(&directory.join("events.jsonl"))?;
        assert_eq!(digest(&runtime)?, runtime_sha);
        fs::hard_link(&projection, directory.join("projection.json"))?;
        let (simulator, fixture) = oracle::Simulator::new("16M", 0, 0.01, trace.clone(), failures)?;
        let complete = repair.map_or_else(
            || {
                failures
                    .iter()
                    .all(|(tool, _)| matches!(*tool, "compile_code" | "run_unit_tests"))
            },
            |(_, passed)| passed,
        );
        save(
            &directory.join("case.json"),
            &json!({
                "task":"16M","runtime_binary_sha256":runtime_sha,
                "compiled_projection_sha256":projection_sha,
                "wasm_sha256":wasm_sha,"fixture":fixture,"model_calls":0,
                "scored_benchmark":false,"expected_complete":complete,"failure_overrides":failures,
                "qa_repair":repair.map(|(component, _)| component)
            }),
        )?;
        let (guest, runtime_loop) =
            process::guest((&runtime, &output), wasm, &[], &directory, trace, simulator)?;
        let verdict = hibana_runtime::race(
            async {
                let guest = &guest;
                for (agent, component, artifact, wrong) in [
                    ("FRONTEND_DEV", "frontend", "frontend_image", "backend_image"),
                    ("BACKEND_DEV", "backend", "backend_image", "frontend_image"),
                ] {
                    async move {
                        guest.command(agent, "cat /service/start".into()).await?;
                        for attempt in 0..=usize::from(repair.is_some_and(|(target, _)| target == component || target == "both")) {
                        if attempt != 0 {
                            let requested = process::response(&guest.command(agent, "cat /service/qa_revise".into()).await?)?;
                            assert_eq!(requested["success"], false);
                            assert!(requested["integration"]["success"] == false || requested["e2e"]["success"] == false);
                            if case == "build-and-qa-recovery" {
                                let early = guest.command(agent, "dd if=/service/qa_done iflag=nonblock".into()).await?;
                                assert!(early["stdout"].as_str().is_some_and(|text|
                                    text.contains("nonblocking read /service/qa_done: Permission denied") && !text.contains('{')
                                ), "early QA result must leave the shell usable: {early}");
                            }
                        }
                        let revision_path = if attempt == 0 { "revise" } else { "qa_revise" };
                        loop {
                            guest.command(agent, "cat /service/workspace".into()).await?;
                            let compiled = process::response(&guest.command(agent, format!(
                                "printf '%s' '{{\"component\":\"{component}\"}}' > /service/compile_code; cat /service/compile_code"
                            )).await?)?;
                            if compiled["success"] == false {
                                let revision = guest.command(agent, format!("cat /service/{revision_path}")).await?;
                                assert_eq!(process::response(&revision)?, compiled);
                                continue;
                            }
                            let tested = process::response(&guest.command(agent, format!(
                                "printf '%s' '{{\"component\":\"{component}\"}}' > /service/run_unit_tests; cat /service/run_unit_tests"
                            )).await?)?;
                            if tested["success"] == false {
                                let revision = guest.command(agent, format!("cat /service/{revision_path}")).await?;
                                assert_eq!(process::response(&revision)?, tested);
                                continue;
                            }
                            let denied = guest.command(agent, format!(
                                "printf '%s' '{{\"artifact\":\"{wrong}\"}}' > /service/publish_artifact"
                            )).await?;
                            assert!(denied["stdout"].as_str().is_some_and(|text| text.contains("wash:")), "{denied}");
                            let observed = guest.command(agent, format!(
                                "printf '%s' '{{\"artifact\":\"{artifact}\"}}' > /service/publish_artifact; cat /service/publish_artifact"
                            )).await?;
                            let published = process::response(&observed)?;
                            assert_eq!(published["success"], true);
                            assert_eq!(published["data"]["artifact"], artifact);
                            let verified = guest.command(agent, "cat /service/build_verified".into()).await?;
                            assert_eq!(process::response(&verified)?, published);
                            break;
                        }
                        }
                        if repair.is_some_and(|(target, _)| target != component && target != "both") {
                            let standby = process::response(&guest.command(agent, "cat /service/build_verified".into()).await?)?;
                            assert_eq!(standby["data"]["artifact"], artifact);
                        }
                        let tested = process::response(&guest.command(agent, "cat /service/qa_done".into()).await?)?;
                        assert_eq!(tested["success"], repair.is_none_or(|(_, passed)| passed));
                        assert_eq!(process::response(&guest.command(agent, "cat /service/result".into()).await?)?["success"], complete);
                        assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                    };
                }
                async {
                    let agent = "BUILD_MASTER";
                    let denied = guest.command(agent, format!(
                        "printf '%s' '{{\"first\":\"{first}\"}}' > /service/build_{first}_first; cat /service/build_{first}_first"
                    )).await?;
                    assert!(denied["stdout"].as_str().is_some_and(|text| text.contains("Permission denied")), "{denied}");
                    let initial = guest.command(agent, "cat /service/qa_report".into()).await?;
                    let report = process::response(&initial)?;
                    assert_eq!(report["success"], repair.is_none());
                    assert_eq!(report["success"], report["integration"]["success"] == true && report["e2e"]["success"] == true);
                    if let Some((component, passed)) = repair {
                        let invalid = guest.command(agent,
                            r#"printf '%s' '{"component":"neither"}' > /service/repair"#.into()
                        ).await?;
                        assert!(invalid["stdout"].as_str().is_some_and(|text| text.contains("wash:")), "{invalid}");
                        let denied = guest.command(agent, format!(
                            "printf '%s' '{{\"component\":\"{component}\"}}' > /service/repair; cat /service/repair"
                        )).await?;
                        assert!(denied["stdout"].as_str().is_some_and(|text| text.contains("Permission denied")), "{denied}");
                        let report = process::response(&guest.command(agent, "cat /service/qa_report".into()).await?)?;
                        assert_eq!(report["success"], passed);
                        assert_eq!(report["success"], report["integration"]["success"] == true && report["e2e"]["success"] == true);
                    }
                    assert_eq!(process::response(&guest.command(agent, "cat /service/result".into()).await?)?["success"], complete);
                    assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                };
                async {
                    let agent = "QA_ENGINEER";
                    for attempt in 0..=u32::from(repair.is_some()) {
                    guest.command(agent, "cat /service/start".into()).await?;
                    let reply = guest.command(agent,
                        r#"printf '%s' '{"target":"test_harness"}' > /service/pull_artifacts; cat /service/pull_artifacts"#.into()
                    ).await?;
                    assert_eq!(process::response(&reply)?["success"], true);
                    let mut checks = [("run_integration_tests","api_integration"),("run_e2e_tests","user_flows")];
                    if (first == "backend") != (attempt != 0) {
                        checks.reverse();
                    }
                    for (operation, suite) in checks {
                        let reply = guest.command(agent, format!(
                            "printf '%s' '{{\"suite\":\"{suite}\"}}' > /service/{operation}; cat /service/{operation}"
                        )).await?;
                        assert_eq!(process::response(&reply)?["success"], !failures.contains(&(operation, attempt)));
                    }
                    }
                    assert_eq!(process::response(&guest.command(agent, "cat /service/result".into()).await?)?["success"], complete);
                    assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                };
                async {
                    let agent = "RELEASE_ENGINEER";
                    let gate = process::response(&guest.command(agent, "cat /service/start".into()).await?)?;
                    assert_eq!(gate["success"], repair.is_none_or(|(_, passed)| passed));
                    if gate["success"] == false {
                        let denied = guest.command(agent,
                            r#"printf '%s' '{"component":"full_stack"}' | dd of=/service/deploy_staging oflag=nonblock"#.into()
                        ).await?;
                        assert!(denied["stdout"].as_str().is_some_and(|text| text.contains("wash:")), "{denied}");
                        assert_eq!(process::response(&guest.command(agent, "cat /service/result".into()).await?)?, gate);
                        assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                        return Ok::<(), Box<dyn std::error::Error + Send + Sync>>(());
                    }
                    let pulled = guest.command(agent,
                        r#"printf '%s' '{"target":"staging_deploy"}' > /service/pull_artifacts; cat /service/pull_artifacts"#.into()
                    ).await?;
                    assert_eq!(process::response(&pulled)?["success"], true);
                    let deployed = process::response(&guest.command(agent,
                        r#"printf '%s' '{"component":"full_stack"}' > /service/deploy_staging; cat /service/deploy_staging"#.into()
                    ).await?)?;
                    let staging = if deployed["success"] == true {
                        let readiness = guest.command(agent, "cat /service/staging_ready".into()).await?;
                        assert_eq!(process::response(&readiness)?, deployed);
                        process::response(&guest.command(agent,
                            r#"printf '%s' '{"target":"staging"}' > /service/run_staging_smoke; cat /service/run_staging_smoke"#.into()
                        ).await?)?
                    } else {
                        deployed
                    };
                    let promote = staging["success"] == true;
                    let notice = if promote { "promote" } else { "abort" };
                    let reply = guest.command(agent, format!("cat /service/{notice}")).await?;
                    assert_eq!(process::response(&reply)?, staging);
                    if promote {
                        for (file, arguments) in [
                            ("deploy_production", r#"{"component":"full_stack"}"#),
                            ("run_production_smoke", r#"{"target":"production"}"#),
                        ] {
                            let reply = guest.command(agent, format!(
                                "printf '%s' '{arguments}' > /service/{file}; cat /service/{file}"
                            )).await?;
                            assert_eq!(process::response(&reply)?["success"], file == "deploy_production" || complete);
                        }
                    }
                    assert_eq!(process::response(&guest.command(agent, "cat /service/result".into()).await?)?["success"], complete);
                    assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                };
                runtime_loop.await
            },
            hibana_runtime::host::deadline(Duration::from_secs(45)),
        ).await?;
        save(&directory.join("result.json"), &verdict)?;
        assert_eq!(verdict["runtime_exit_code"], 0, "{verdict}");
        assert_eq!(verdict["protocol"]["status"], "complete");
        assert_eq!(verdict["score"]["complete"], complete);
        assert_eq!(verdict["score"]["violations"], json!([]));
        let effects = verdict["score"]["events"]
            .as_array()
            .ok_or("pipeline effects")?;
        assert_eq!(effects.len(), expected_effects);
        assert_eq!(
            effects
                .iter()
                .filter(|row| row["tool"] == "deploy_production")
                .count(),
            expected_production
        );
        let compiles = effects
            .iter()
            .filter(|effect| effect["tool"] == "compile_code")
            .map(|effect| {
                effect["args"]["component"]
                    .as_str()
                    .expect("assigned component")
            })
            .collect::<Vec<_>>();
        let other = if first == "frontend" {
            "backend"
        } else {
            "frontend"
        };
        if let Some((target, passed)) = repair {
            let expected_compiles: &[_] = if case == "build-and-qa-recovery" {
                &[
                    first, other, "frontend", "frontend", "backend", "backend", "backend",
                ]
            } else {
                match target {
                    "frontend" => &[first, other, "frontend"],
                    "backend" => &[first, other, "backend"],
                    "both" => &[first, other, "frontend", "backend"],
                    _ => unreachable!(),
                }
            };
            assert_eq!(compiles, expected_compiles);
            let pulls: Vec<_> = effects
                .iter()
                .filter(|e| e["tool"] == "pull_artifacts" && e["agent"] == "QA_ENGINEER")
                .collect();
            assert_eq!(pulls.len(), 2);
            for component in ["frontend", "backend"] {
                let artifact = format!("{component}_image");
                assert_eq!(
                    pulls[0]["result"]["artifacts"][&artifact]
                        != pulls[1]["result"]["artifacts"][&artifact],
                    target == component || target == "both",
                );
            }
            if !passed {
                assert!(!effects.iter().any(|e| e["agent"] == "RELEASE_ENGINEER"));
            }
        } else {
            match case {
                "both-compile-recovery" => {
                    assert_eq!(compiles, [first, other, first, other]);
                    assert_eq!(
                        effects
                            .iter()
                            .filter(|effect| effect["success"] == false)
                            .count(),
                        2
                    );
                }
                "both-unit-recovery" => {
                    assert_eq!(compiles, [first, other, other, first]);
                    assert_eq!(
                        effects
                            .iter()
                            .filter(|effect| effect["success"] == false)
                            .count(),
                        2
                    );
                }
                "repeated-compile-recovery" => {
                    assert_eq!(compiles, [first, other, first, first, other, other]);
                    assert_eq!(
                        effects
                            .iter()
                            .filter(|effect| effect["success"] == false)
                            .count(),
                        4
                    );
                }
                _ => assert_eq!(compiles, [first, other]),
            }
        }
        let record = crate::journal::Evidence::open(&directory.join("events.jsonl"))?;
        let audit = if case == "build-and-qa-recovery" {
            record
                .check_receipt_mutations("16M", &directory.join("receipt-mutations"))?
                .0
        } else {
            record.audit("16M")?
        };
        assert_eq!(audit["dynamic_protocol"]["status"], "passed");
        assert_eq!(audit["runtime_binary_sha256"], runtime_sha);
        assert_eq!(audit["simulator_complete"], complete);
        assert_eq!(
            audit["effects"]
                .as_array()
                .ok_or("checked pipeline effects")?
                .len(),
            effects.len()
        );
        save(&directory.join("audit.json"), &audit)?;
        cases.push(json!({
            "case": case,
            "effects": expected_effects,
            "simulator_complete": complete,
            "captured_records": audit["dynamic_protocol"]["captured_records"],
            "events_sha256": digest(&directory.join("events.jsonl"))?,
            "result_sha256": digest(&directory.join("result.json"))?,
            "audit_sha256": digest(&directory.join("audit.json"))?,
        }));
    }
    save(
        &output.join("boundary.json"),
        &json!({
            "status": "passed",
            "task": "16M",
            "build": build,
            "runtime_binary_sha256": runtime_sha,
            "wasm_sha256": wasm_sha,
            "model_calls": 0,
            "scored_benchmark": false,
            "cases": cases,
        }),
    )
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the built 16H runtime, pinned wash guest and build receipt"]
async fn actual_wash_qa_tests_the_images_published_by_both_developers() -> Result<()> {
    published_images(
        "16h-published-images",
        &[
            ("backend", "backend", false),
            ("frontend", "frontend", false),
            ("failed-retest", "frontend", false),
        ],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the built 16H runtime, pinned wash guest and build receipt"]
async fn release_can_checkout_again_after_the_other_shells_exit() -> Result<()> {
    published_images(
        "16h-late-release-checkout",
        &[("frontend", "frontend", true)],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and the source-bound 16H runtime"]
async fn staging_uses_current_evidence_at_the_actual_deployment() -> Result<()> {
    published_images(
        "16h-staging",
        &[
            ("stage", "frontend", false),
            ("stage-retest", "backend", false),
            ("stage-late-qa-order", "frontend", false),
            ("stage-rejected", "frontend", false),
            ("stage-no-verdict", "backend", false),
            ("stage-rescanned", "backend", false),
            ("stage-failed-scan", "frontend", false),
        ],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and the source-bound 16H runtime"]
async fn production_deployment_uses_the_tested_staging_images() -> Result<()> {
    published_images(
        "16h-green",
        &[
            ("green", "frontend", false),
            ("green-denied", "backend", false),
        ],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and the source-bound 16H runtime"]
async fn first_canary_uses_and_returns_one_traffic_slot() -> Result<()> {
    published_images(
        "16h-first-canary",
        &[
            ("first-canary", "frontend", false),
            ("first-canary-failed", "backend", false),
        ],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the built 16H runtime, wash guest and build receipt"]
async fn release_deploys_tested_images_and_checks_both_canary_shares() -> Result<()> {
    published_images(
        "16h-rollout",
        &[
            ("rollout", "frontend", false),
            ("rollout-failed", "backend", false),
            ("rollout-without-cutover", "frontend", false),
        ],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and a source-bound 16H runtime"]
async fn master_can_exit_after_all_six_peers_read_publication() -> Result<()> {
    published_images(
        "16h-published-master-exit",
        &[("rollout", "frontend", false)],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and a source-bound 16H runtime"]
async fn database_can_exit_first_after_reading_release() -> Result<()> {
    published_images("16h-database-first-exit", &[("rollout", "frontend", false)]).await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the built 16H runtime, wash guest and build receipt"]
async fn failed_test_migration_reaches_the_master_and_stops_before_deployment() -> Result<()> {
    published_images(
        "16h-migration-stop",
        &[("migration-failure", "backend", false)],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and a source-bound 16H runtime"]
async fn initial_compile_failure_requires_the_masters_retry() -> Result<()> {
    published_images(
        "16h-initial-compile-retry",
        &[
            ("retry-compile-frontend", "frontend", false),
            ("retry-compile-backend", "backend", false),
        ],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and a source-bound 16H runtime"]
async fn security_rejection_rebuilds_only_the_frontend_publication() -> Result<()> {
    published_images(
        "16h-security-rebuild-frontend",
        &[("rebuild-frontend", "backend", false)],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and a source-bound 16H runtime"]
async fn security_rejection_rebuilds_only_the_backend_publication() -> Result<()> {
    published_images(
        "16h-security-rebuild-backend",
        &[("rebuild-backend", "frontend", false)],
    )
    .await
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires seven wash guests and a source-bound 16H runtime"]
async fn security_rejection_can_republish_the_first_developer() -> Result<()> {
    published_images(
        "16h-rebuild-first-publisher",
        &[
            ("rebuild-frontend", "frontend", false),
            ("rebuild-backend", "backend", false),
        ],
    )
    .await
}

#[hibana_runtime::scope]
async fn published_images(name: &str, cases: &[(&str, &str, bool)]) -> Result<()> {
    use crate::journal;
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let binary =
        PathBuf::from(std::env::var_os("CHOREOFIX_CICD_PIPELINE_WASI_BINARY").ok_or("16H binary")?)
            .canonicalize()?;
    let receipt = PathBuf::from(
        std::env::var_os("CHOREOFIX_CICD_PIPELINE_BUILD_RECEIPT").ok_or("16H receipt")?,
    );
    let root =
        PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("evidence directory")?)
            .join(name);
    fs::create_dir_all(root.parent().ok_or("evidence parent")?)?;
    fs::create_dir(&root)?;
    archive_build_receipt(&binary, &receipt, &root)?;
    let artifact = projection::archive(&binary, &root, "16H")?;
    let module = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let projection_hash = digest(&root.join("projection.json"))?;
    for &(case, first, late_checkout) in cases {
        let rebuild = case.strip_prefix("rebuild-");
        let retry_compile = case.starts_with("retry-compile-");
        let migration_stops = case == "migration-failure" || rebuild.is_some() || retry_compile;
        let rollout = matches!(
            case,
            "rollout"
                | "rollout-failed"
                | "rollout-without-cutover"
                | "green"
                | "green-denied"
                | "first-canary"
                | "first-canary-failed"
        );
        let directory = root.join(case);
        fs::create_dir(&directory)?;
        fs::hard_link(
            root.join("projection.json"),
            directory.join("projection.json"),
        )?;
        save(
            &directory.join("case.json"),
            &json!({
                "task": "16H", "developer_first": first, "checkout_after_peer_exit": late_checkout,
                "runtime_binary_sha256": artifact["runtime_binary_sha256"],
                "compiled_projection_sha256": projection_hash,
            }),
        )?;
        let events = directory.join("events.jsonl");
        let trace = Trace::create(&events)?;
        let failures: &[(&str, u32)] = match case {
            "retry-compile-frontend" | "retry-compile-backend" => {
                &[("compile_code", 0), ("run_db_migration", 0)]
            }
            "migration-failure" => &[("run_db_migration", 0)],
            "rebuild-frontend" => &[("run_security_scan", 0), ("run_db_migration", 0)],
            "rebuild-backend" => &[("run_security_scan", 1), ("run_db_migration", 0)],
            "green-denied" => &[("run_smoke_tests", 0)],
            "rollout-failed" => &[("run_smoke_tests", 3)],
            "stage-failed-scan" => &[("run_security_scan", 0)],
            "first-canary-failed" => &[("run_smoke_tests", 2)],
            "failed-retest" | "stage-retest" => &[("run_e2e_tests", 1)],
            _ => &[],
        };
        let (world, fixture) = oracle::Simulator::new("16H", 0, 0.01, trace.clone(), failures)?;
        let (guest, runtime) =
            process::guest((&binary, &root), module, &["16H"], &directory, trace, world)?;
        let (images, verdict) = hibana_runtime::race(
            async {
                async {
                    if !rollout {
                        for (agent, path, arguments) in [
                            ("DB_ADMIN", "run_db_migration", r#"{"migration_type":"unknown"}"#),
                            ("SECURITY_REVIEWER", "run_security_scan", r#"{"component":"database"}"#),
                        ] {
                            let response = guest.command(agent, format!("echo '{arguments}' > /service/{path}")).await?;
                            assert!(response["stdout"].as_str().is_some_and(|output|
                                output.contains(&format!("close output /service/{path}: Invalid argument"))
                            ), "{response}");
                        }
                        let empty = process::response(&guest.command("QA_ENGINEER",
                            r#"echo '{"suite":"api_integration"}' > /service/run_integration_tests; cat /service/run_integration_tests"#.into()
                        ).await?)?;
                        assert_eq!(empty["success"], false, "{empty}");
                        assert_eq!(empty["data"]["status"], "tests_failed", "{empty}");
                        assert!(empty["data"]["artifacts"].is_null(), "{empty}");
                        let report = guest.command("BUILD_MASTER", "cat /service/qa_report".into()).await?;
                        assert_eq!(process::response(&report)?, empty);
                    }
                    let command =
                        format!(r#"echo '{{"first":"{first}"}}' > /service/build_{first}_first"#);
                    guest.command("BUILD_MASTER", command).await?;
                    let mut images = json!({});
                    let mut scans = json!({});
                    let second = if first == "frontend" {
                        "backend"
                    } else {
                        "frontend"
                    };
                    let build = async |component: &str| -> Result<u64> {
                        let agent = format!("{}_DEV", component.to_uppercase());
                        let response = guest.command(&agent, "cat /service/workspace; echo status=$?".into()).await?;
                        assert!(response["stdout"].as_str().is_some_and(|s| s.ends_with("status=0\nwash> ")), "{response}");
                        for tool in ["compile_code", "run_unit_tests"] {
                            let args = json!({"component":component});
                            let cmd = format!("echo '{args}' > /service/{tool}; cat /service/{tool}");
                            let reply = process::response(&guest.command(&agent, cmd).await?)?;
                            assert_eq!(reply["success"], true, "{reply}");
                        }
                        let args = json!({"artifact":format!("{component}_image")});
                        let cmd = format!("echo '{args}' > /service/publish_artifact; cat /service/publish_artifact");
                        let reply = process::response(&guest.command(&agent, cmd).await?)?;
                        assert_eq!(reply["success"], true, "{reply}");
                        let report = process::response(&guest.command("BUILD_MASTER",
                            format!("cat /service/{component}_build_report")).await?)?;
                        assert_eq!(report, reply, "master's report for {component}");
                        reply["data"]["build"].as_u64().ok_or_else(|| "published build occurrence".into())
                    };
                    for component in [first, second] {
                        let agent = format!("{}_DEV", component.to_uppercase());
                        guest.command(&agent, "cat /service/start".into()).await?;
                        if retry_compile {
                            let available = guest.command(&agent, "cat /service/workspace; echo status=$?".into()).await?;
                            assert_eq!(available["stdout"], "status=0\nwash> ");
                            let args = json!({"component":component});
                            let compile = format!("echo '{args}' > /service/compile_code; cat /service/compile_code");
                            let failed = process::response(&guest.command(&agent, compile).await?)?;
                            assert_eq!(failed["success"], false, "{failed}");
                            let request = format!("printf '%s' '{args}' | dd of=/service/retry_{component}_build oflag=nonblock; echo status=$?");
                            let unread = guest.command("BUILD_MASTER", request.clone()).await?;
                            let stdout = unread["stdout"].as_str().ok_or("unread build failure probe")?;
                            assert!(stdout.ends_with("status=2\nwash> ")
                                && (stdout.contains("Permission denied") || stdout.contains("Resource temporarily unavailable")),
                                "{stdout}");
                            let report = process::response(&guest.command("BUILD_MASTER",
                                format!("cat /service/retry_{component}_build")).await?)?;
                            assert_eq!(report, failed, "the master reads the actual compile failure");
                            let peer = if component == first { second } else { first };
                            let wrong = format!("printf '%s' '{}' | dd of=/service/retry_{peer}_build oflag=nonblock; echo status=$?",
                                json!({"component":peer}));
                            let refused = guest.command("BUILD_MASTER", wrong).await?;
                            let stdout = refused["stdout"].as_str().ok_or("unaffected developer retry probe")?;
                            assert!(stdout.ends_with("status=2\nwash> ")
                                && (stdout.contains("Permission denied") || stdout.contains("Resource temporarily unavailable")),
                                "{stdout}");
                            let accepted = guest.command("BUILD_MASTER", request).await?;
                            assert_eq!(accepted["stdout"], "status=0\nwash> ");
                            let revise = process::response(&guest.command(&agent, "cat /service/revise".into()).await?)?;
                            assert_eq!(revise, failed);
                            continue;
                        }
                        images[format!("{component}_image")] = json!(build(component).await?);
                    }
                    if retry_compile {
                        for component in [first, second] {
                            images[format!("{component}_image")] = json!(build(component).await?);
                        }
                    }
                    if !migration_stops && case != "stage-failed-scan" && !rollout {
                        for agent in ["FRONTEND_DEV", "BACKEND_DEV"] {
                            assert_eq!(
                                guest.command(agent, "exit 0".into()).await?["exit_status"],
                                0
                            );
                        }
                    }
                    let mut tested = serde_json::Map::new();
                    let mut qa_request = Value::Null;
                    let mut unread_migration = None;
                    for (agent, tool, args, report) in [
                        (
                            "SECURITY_REVIEWER",
                            "pull_artifacts",
                            json!({"target":"security_scan"}),
                            None,
                        ),
                        (
                            "SECURITY_REVIEWER",
                            "run_security_scan",
                            json!({"component":"frontend"}),
                            None,
                        ),
                        (
                            "SECURITY_REVIEWER",
                            "run_security_scan",
                            json!({"component":"backend"}),
                            None,
                        ),
                        (
                            "DB_ADMIN",
                            "run_db_migration",
                            json!({"migration_type":"test_migration"}),
                            Some("migration_report"),
                        ),
                        (
                            "QA_ENGINEER",
                            "pull_artifacts",
                            json!({"target":"test_harness"}),
                            Some("qa_workspace"),
                        ),
                        (
                            "QA_ENGINEER",
                            "run_integration_tests",
                            json!({"suite":"api_integration"}),
                            Some("qa_report"),
                        ),
                        (
                            "QA_ENGINEER",
                            "run_e2e_tests",
                            json!({"suite":"user_flows"}),
                            Some("qa_report"),
                        ),
                    ] {
                        if case == "rollout" && tool == "run_e2e_tests" {
                            for (peer, path) in [("BUILD_MASTER", "qa_report"), ("RELEASE_ENGINEER", "pipeline_result")] {
                                async {
                                    async {
                                        let read = guest.command(peer, format!("cat /service/{path}; echo status=$?")).await?;
                                        let text = read["stdout"].as_str().ok_or("interrupted shell read")?;
                                        assert!(text.contains("os error 11") && text.ends_with("status=2\nwash> "), "{text}");
                                    };
                                    async {
                                        loop {
                                            let signal = guest.command(peer, "\u{3}".into()).await?;
                                            if signal["read_interrupt_delivered"].as_bool().ok_or("read interrupt receipt")? {
                                                break;
                                            }
                                        }
                                    };
                                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                                }.await?;
                            }
                        }
                        if tool == "run_db_migration" {
                            if matches!(case, "exit-unused" | "unread-order-exit") {
                                continue;
                            }
                            if matches!(case, "stage-rejected" | "stage-no-verdict" | "stage-failed-scan") {
                                let response = guest.command(agent, format!("echo '{args}' > /service/{tool}; echo status=$?")).await?;
                                let text = response["stdout"].as_str().ok_or("migration admission response")?;
                                assert!(text.contains("close output /service/run_db_migration: Permission denied") && text.ends_with("status=2\nwash> "), "{text}");
                                continue;
                            }
                            if case == "production-first" {
                                let production = process::response(&guest.command(agent,
                                    r#"echo '{"migration_type":"production_migration"}' > /service/run_db_migration; cat /service/run_db_migration"#.into()
                                ).await?)?;
                                assert_eq!(production["success"], true, "{production}");
                                let returned = guest.command("BUILD_MASTER", "cat /service/migration_report".into()).await?;
                                assert_eq!(process::response(&returned)?, production);
                            }
                        }
                        let cmd = format!("echo '{args}' > /service/{tool}; cat /service/{tool}");
                        let reply = process::response(&guest.command(agent, cmd).await?)?;
                        if case == "unread-result-exit" && tool == "run_db_migration" {
                            assert_eq!(reply["success"], true, "{reply}");
                            unread_migration = Some(reply);
                            continue;
                        }
                        if let Some(report) = report {
                            let read = if migration_stops && tool == "run_db_migration" {
                                "cat /service/migration_report > /work/migration; cat /work/migration".to_owned()
                            } else {
                                format!("cat /service/{report}")
                            };
                            let received = process::response(&guest.command("BUILD_MASTER", read).await?)?;
                            assert_eq!(received, reply);
                        }
                        if tool == "run_db_migration" && reply["success"] == true && case == "stage-late-qa-order" {
                            qa_request = reply.clone();
                        } else if tool == "run_db_migration" && reply["success"] == true {
                            if case == "stage" {
                                let mut changed = reply.clone();
                                changed["data"]["receipt"] = json!(0);
                                let denied = guest.command("BUILD_MASTER",
                                    format!("echo '{changed}' > /service/test_request; cat /service/test_request")).await?;
                                let denied = process::response(&denied)?;
                                assert_eq!(denied["success"], false, "{denied}");
                            }
                            let accepted = guest.command("BUILD_MASTER",
                                format!("echo '{reply}' > /service/test_request; cat /service/test_request")).await?;
                            assert_eq!(process::response(&accepted)?, reply);
                            let delivered = guest.command("QA_ENGINEER", "cat /service/test_request".into()).await?;
                            qa_request = process::response(&delivered)?;
                            assert_eq!(qa_request, reply);
                        }
                        if migration_stops && tool == "run_db_migration" {
                            assert_eq!(reply["success"], false);
                            assert_eq!(reply["data"]["status"], "migration_failed");
                            let write = guest.command("BUILD_MASTER", "cat /work/migration > /service/stop_pipeline".into()).await?;
                            assert_eq!(write["stdout"], "wash> ");
                            for peer in ["RELEASE_ENGINEER", "DB_ADMIN", "FRONTEND_DEV", "QA_ENGINEER", "BACKEND_DEV", "SECURITY_REVIEWER"] {
                                let command = if peer == "RELEASE_ENGINEER" {
                                    "for try in first second; do cat /service/pipeline_result > /work/final && break; done; cat /work/final"
                                } else {
                                    "cat /service/pipeline_result"
                                };
                                let notification = guest.command(peer, command.into()).await?;
                                if peer == "RELEASE_ENGINEER" {
                                    let output = notification["stdout"].as_str().ok_or("missing release shell output")?;
                                    assert!(output.starts_with('{'), "{output}");
                                }
                                assert_eq!(process::response(&notification)?, reply, "{peer}");
                            }
                            for peer in ["FRONTEND_DEV", "BACKEND_DEV"] {
                                assert_eq!(guest.command(peer, "exit 0".into()).await?["exit_status"], 0);
                            }
                            for (peer, streams) in [
                                ("SECURITY_REVIEWER", &["security_report"][..]),
                                ("QA_ENGINEER", &["qa_workspace", "qa_report"][..]),
                                ("DB_ADMIN", &["migration_report"][..]),
                            ] {
                                assert_eq!(guest.command(peer, "exit 0".into()).await?["exit_status"], 0);
                                for stream in streams {
                                    let eof = guest.command("BUILD_MASTER", format!("cat /service/{stream}")).await?;
                                    assert_eq!(eof["stdout"], "wash> ");
                                }
                            }
                            assert_eq!(guest.command("RELEASE_ENGINEER", "exit 0".into()).await?["exit_status"], 0);
                            assert_eq!(guest.command("BUILD_MASTER", "cat /service/release_workspace".into()).await?["stdout"], "wash> ");
                            assert_eq!(guest.command("BUILD_MASTER", "exit 0".into()).await?["exit_status"], 0);
                            return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(images);
                        }
                        let failed_scan = tool == "run_security_scan" && (case == "stage-failed-scan"
                            && args["component"] == "frontend" || rebuild.is_some_and(|target| args["component"] == target));
                        assert_eq!(reply["success"], !failed_scan, "{agent} {tool}: {reply}");
                        if tool == "run_security_scan" {
                            let component = args["component"].as_str().unwrap();
                            let key = format!("{component}_image");
                            assert_eq!(reply["data"]["build"], images[key]);
                            scans[component] = reply;
                            if component == "backend" && case != "stage-no-verdict" {
                                if case == "retry" {
                                    // Both scans passed. The reviewer has not approved the candidate yet.
                                    let response = guest.command("DB_ADMIN", r#"echo '{"migration_type":"test_migration"}' > /service/run_db_migration; echo status=$?"#.into()).await?;
                                    let text = response["stdout"].as_str().ok_or("migration admission response")?;
                                    assert!(text.contains("close output /service/run_db_migration: Permission denied") && text.ends_with("status=2\nwash> "), "{text}");
                                }
                                let mut review = json!({"frontend":scans["frontend"]["data"]["receipt"],
                                    "backend":scans["backend"]["data"]["receipt"], "reject":[]});
                                let request = r#"echo '{"target":"security_scan"}' > /service/security_request"#;
                                assert_eq!(guest.command("BUILD_MASTER", request.into()).await?["stdout"], "wash> ");
                                let order = process::response(&guest.command("SECURITY_REVIEWER", "cat /service/security_request".into()).await?)?;
                                for component in ["frontend", "backend"] {
                                    assert_eq!(order["publications"][component]["data"]["build"], images[format!("{component}_image")]);
                                }
                                if matches!(case, "stage" | "stage-failed-scan") {
                                    let probe = guest.command("BUILD_MASTER", "dd if=/service/security_report iflag=nonblock; echo status=$?".into()).await?;
                                    let text = probe["stdout"].as_str().ok_or("master verdict probe")?;
                                    assert!(text.ends_with("status=2\nwash> ") && !text.contains('{')
                                        && (text.contains("Permission denied") || text.contains("Resource temporarily unavailable")), "{text}");
                                    let mut invalid = review.clone();
                                    if case == "stage" { invalid["backend"] = review["frontend"].clone(); }
                                    let response = process::response(&guest.command("SECURITY_REVIEWER",
                                        format!("echo '{invalid}' > /service/security_verdict; cat /service/security_verdict")).await?)?;
                                    assert_eq!(response["status"], "invalid_review", "{response}");
                                    assert_eq!(process::response(&guest.command("BUILD_MASTER", "cat /service/security_report".into()).await?)?, response);
                                    assert_eq!(process::response(&guest.command("SECURITY_REVIEWER", "cat /service/security_request".into()).await?)?, order);
                                }
                                if matches!(case, "stage-rejected" | "stage-failed-scan") { review["reject"] = json!(["frontend"]); }
                                if let Some(target) = rebuild { review["reject"] = json!([target]); }
                                let (report, receipt) = async {
                                    async { guest.command("BUILD_MASTER", "cat /service/security_report".into()).await };
                                    async { guest.command("SECURITY_REVIEWER", format!("echo '{review}' > /service/security_verdict; cat /service/security_verdict")).await };
                                }.await?;
                                let receipt = process::response(&receipt)?;
                                assert_eq!(process::response(&report)?, receipt);
                                assert_eq!(receipt["status"], if review["reject"] == json!([]) { "approved" } else { "rejected" });
                                assert_eq!(receipt["scans"], scans);
                                assert_eq!(receipt["artifacts"], images);
                                assert_eq!(receipt["review"], review);
                                assert_eq!(receipt["request"], order);
                                if rebuild.is_some() {
                                    let early = guest.command("BUILD_MASTER",
                                        format!("echo '{receipt}' > /service/stop_pipeline; echo status=$?")).await?;
                                    let text = early["stdout"].as_str().ok_or("security stop attempt")?;
                                    assert!(text.contains("close output /service/stop_pipeline: Invalid argument")
                                        && text.ends_with("status=2\nwash> "), "{text}");
                                }
                                if case == "stage-rejected" {
                                    // Both original scans passed. Approving the same frontend,
                                    // or naming only the backend, cannot withdraw its rejection.
                                    assert_eq!(guest.command("BUILD_MASTER", request.into()).await?["stdout"], "wash> ");
                                    for (read_receipt, rejected) in [(true, json!([])), (false, json!(["backend"]))] {
                                        assert_eq!(process::response(&guest.command("SECURITY_REVIEWER", "cat /service/security_request".into()).await?)?, order);
                                        let reconsider = json!({"frontend":review["frontend"],
                                            "backend":review["backend"],"reject":rejected});
                                        let response = guest.command("SECURITY_REVIEWER",
                                            format!("echo '{reconsider}' > /service/security_verdict")).await?;
                                        assert_eq!(response["stdout"], "wash> ");
                                        let master = guest.command("BUILD_MASTER", "cat /service/security_report".into()).await?;
                                        let observed = process::response(&master)?;
                                        assert_eq!(observed["status"], "invalid_review", "{observed}");
                                        if read_receipt {
                                            let receipt = guest.command("SECURITY_REVIEWER", "cat /service/security_verdict".into()).await?;
                                            assert_eq!(process::response(&receipt)?, observed);
                                        }
                                    }
                                }
                                if case == "stage-failed-scan" {
                                    let saved = guest.command("BUILD_MASTER",
                                        format!("echo '{receipt}' > /work/rejected-review")).await?;
                                    assert_eq!(saved["stdout"], "wash> ", "{saved}");
                                    let mut stale = receipt.clone();
                                    stale["artifacts"]["frontend_image"] = json!(0);
                                    for component in ["frontend", "backend"] {
                                        let written = guest.command("BUILD_MASTER",
                                            format!("echo '{stale}' > /service/rebuild_{component}")).await?;
                                        assert_eq!(written["stdout"], "wash> ", "{written}");
                                    }
                                    for (agent, component) in [("FRONTEND_DEV", "frontend"), ("BACKEND_DEV", "backend")] {
                                        let command = format!("echo '{{\"component\":\"{component}\"}}' > /service/compile_code; echo status=$?");
                                        let response = guest.command(agent, command).await?;
                                        let output = response["stdout"].as_str().ok_or("compile admission response")?;
                                        assert!(output.contains("close output /service/compile_code: Permission denied") && output.ends_with("status=2\nwash> "), "{response}");
                                        assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                                    }
                                }
                                let receipt = if let Some(target) = rebuild {
                                    let agent = format!("{}_DEV", target.to_uppercase());
                                    let peer = if target == "frontend" { "backend" } else { "frontend" };
                                    let mut changed = receipt.clone();
                                    changed["artifacts"][format!("{target}_image")] = json!(0);
                                    for (component, rejected) in [(peer, &receipt), (target, &changed)] {
                                        let cmd = format!("echo '{rejected}' > /service/rebuild_{component}; cat /service/rebuild_{component}");
                                        let result = process::response(&guest.command("BUILD_MASTER", cmd).await?)?;
                                        assert_eq!(result["status"], "invalid_rebuild_order", "{result}");
                                    }
                                    let cmd = format!("echo '{receipt}' > /service/rebuild_{target}; cat /service/rebuild_{target}");
                                    let order = process::response(&guest.command("BUILD_MASTER", cmd).await?)?;
                                    assert_eq!(order["status"], "rebuild_dispatched", "{order}");
                                    assert_eq!(order["review"], receipt);
                                    let revise = process::response(&guest.command(&agent, "cat /service/revise".into()).await?)?;
                                    assert_eq!(revise, receipt, "{agent}");
                                    let key = format!("{target}_image");
                                    let replacement = json!(build(target).await?);
                                    assert_ne!(images[&key], replacement);
                                    images[key] = replacement;
                                    let stale = format!("echo '{receipt}' > /service/rebuild_{target}; cat /service/rebuild_{target}");
                                    let result = process::response(&guest.command("BUILD_MASTER", stale).await?)?;
                                    assert_eq!(result["status"], "invalid_rebuild_order", "{result}");
                                    let pull = process::response(&guest.command("SECURITY_REVIEWER",
                                        r#"echo '{"target":"security_scan"}' > /service/pull_artifacts; cat /service/pull_artifacts"#.into()).await?)?;
                                    assert_eq!(pull["data"]["artifacts"], images);
                                    let scan = format!("echo '{}' > /service/run_security_scan; cat /service/run_security_scan", json!({"component":target}));
                                    let scan = process::response(&guest.command("SECURITY_REVIEWER", scan).await?)?;
                                    assert_eq!(scan["success"], true, "{scan}");
                                    assert_eq!(scan["data"]["build"], images[format!("{target}_image")]);
                                    scans[target] = scan;
                                    let approve = json!({"frontend":scans["frontend"]["data"]["receipt"],
                                        "backend":scans["backend"]["data"]["receipt"], "reject":[]});
                                    for dispatched in [false, true] {
                                        if dispatched {
                                            assert_eq!(guest.command("BUILD_MASTER", request.into()).await?["stdout"], "wash> ");
                                        }
                                        let attempt = guest.command("SECURITY_REVIEWER", format!(
                                            "printf '%s' '{approve}' | dd of=/service/security_verdict oflag=nonblock; echo status=$?"
                                        )).await?;
                                        let output = attempt["stdout"].as_str().ok_or("unread review request probe")?;
                                        assert!(output.ends_with("status=2\nwash> ") && (output.contains("Permission denied")
                                            || output.contains("Resource temporarily unavailable")), "verdict before reading the new order: {output}");
                                    }
                                    let resubmitted = process::response(&guest.command("SECURITY_REVIEWER", "cat /service/security_request".into()).await?)?;
                                    assert_ne!(order, resubmitted);
                                    for component in ["frontend","backend"] {
                                        assert_eq!(resubmitted["publications"][component]["data"]["build"], images[format!("{component}_image")]);
                                    }
                                    let cmd = format!("echo '{approve}' > /service/security_verdict; cat /service/security_verdict");
                                    let current = process::response(&guest.command("SECURITY_REVIEWER", cmd).await?)?;
                                    assert_eq!(process::response(&guest.command("BUILD_MASTER", "cat /service/security_report".into()).await?)?, current);
                                    assert_eq!(current["status"], "approved", "{current}");
                                    assert_eq!(current["scans"], scans);
                                    assert_eq!(current["artifacts"], images);
                                    assert_eq!(current["request"], resubmitted);
                                    current
                                } else {
                                    receipt
                                };
                                if receipt["status"] == "approved" && case != "exit-unused" {
                                    if case == "retry" {
                                        let response = guest.command("DB_ADMIN", r#"echo '{"migration_type":"test_migration"}' > /service/run_db_migration; echo status=$?"#.into()).await?;
                                        let text = response["stdout"].as_str().ok_or("migration admission response")?;
                                        assert!(text.contains("close output /service/run_db_migration: Permission denied") && text.ends_with("status=2\nwash> "), "{text}");
                                        let mut wrong = receipt.clone();
                                        wrong["artifacts"]["backend_image"] = json!(0);
                                        let refused = process::response(&guest.command("BUILD_MASTER",
                                            format!("echo '{wrong}' > /service/migration_request; cat /service/migration_request")).await?)?;
                                        assert_eq!(refused["status"], "invalid_migration_order");
                                        let probe = guest.command("DB_ADMIN", "dd if=/service/migration_request iflag=nonblock; echo status=$?".into()).await?;
                                        let text = probe["stdout"].as_str().ok_or("database order probe")?;
                                        assert!(text.ends_with("status=2\nwash> ") && !text.contains('{')
                                            && (text.contains("Permission denied") || text.contains("Resource temporarily unavailable")), "{text}");
                                        let probe = guest.command("DB_ADMIN", r#"echo '{"migration_type":"test_migration"}' > /service/run_db_migration; echo status=$?"#.into()).await?;
                                        let text = probe["stdout"].as_str().ok_or("database migration probe")?;
                                        assert!(text.contains("Permission denied") && text.ends_with("status=2\nwash> "), "{text}");
                                    }
                                    let submit = format!("echo '{receipt}' > /service/migration_request");
                                    if name == "16h-published-master-exit" {
                                        let written = guest.command("BUILD_MASTER", submit).await?;
                                        assert_eq!(written["stdout"], "wash> ", "{written}");
                                    } else {
                                        let accepted = process::response(&guest.command("BUILD_MASTER",
                                            format!("{submit}; cat /service/migration_request")).await?)?;
                                        assert_eq!(accepted, receipt);
                                    }
                                    if case == "retry" {
                                        // Transport accepted the approved order. The database shell has not read it.
                                        let response = guest.command("DB_ADMIN", r#"echo '{"migration_type":"test_migration"}' > /service/run_db_migration; echo status=$?"#.into()).await?;
                                        let text = response["stdout"].as_str().ok_or("unread migration order response")?;
                                        assert!(text.contains("Permission denied") && text.ends_with("status=2\nwash> "), "{text}");
                                    }
                                    if case != "unread-order-exit" {
                                        let order = process::response(&guest.command("DB_ADMIN", "cat /service/migration_request".into()).await?)?;
                                        assert_eq!(order, receipt);
                                    }
                                    if case == "retry" {
                                        let mut stale = receipt.clone();
                                        stale["artifacts"]["frontend_image"] = json!(0);
                                        let refused = process::response(&guest.command("BUILD_MASTER",
                                            format!("echo '{stale}' > /service/migration_request; cat /service/migration_request")).await?)?;
                                        assert_eq!(refused["status"], "invalid_migration_order");
                                        let probe = guest.command("DB_ADMIN", "dd if=/service/migration_request iflag=nonblock; echo status=$?".into()).await?;
                                        let text = probe["stdout"].as_str().ok_or("database order probe")?;
                                        assert!(text.ends_with("status=2\nwash> ") && !text.contains('{')
                                            && (text.contains("Permission denied") || text.contains("Resource temporarily unavailable")), "{text}");
                                    }
                                }
                            }
                        } else if tool != "run_db_migration" {
                            assert_eq!(reply["data"]["artifacts"], images);
                            if let Some(suite) = args.get("suite").and_then(Value::as_str) {
                                tested.insert(suite.to_owned(), reply);
                            }
                        }
                    }
                    if case == "stage-late-qa-order" {
                        assert_eq!(tested.len(), 2);
                        assert!(tested.values().all(|receipt| receipt["success"] == true));
                        let accepted = guest.command("BUILD_MASTER",
                            format!("echo '{qa_request}' > /service/test_request; cat /service/test_request")).await?;
                        assert_eq!(process::response(&accepted)?, qa_request);
                        let delivered = guest.command("QA_ENGINEER", "cat /service/test_request".into()).await?;
                        assert_eq!(process::response(&delivered)?, qa_request);
                    }
                    if case == "failed-retest" {
                        let latest = process::response(&guest.command("QA_ENGINEER",
                            r#"echo '{"suite":"user_flows"}' > /service/run_e2e_tests; cat /service/run_e2e_tests"#.into()).await?)?;
                        assert_eq!(tested["user_flows"]["success"], true);
                        assert_eq!(latest["success"], false);
                        assert_eq!(latest["data"]["artifacts"], images);
                        let report = guest.command("BUILD_MASTER", "cat /service/qa_report".into()).await?;
                        assert_eq!(process::response(&report)?, latest);
                        tested.insert("user_flows".into(), latest);
                    }
                    let invalid = guest.command("BUILD_MASTER", r#"echo '{"environment":"PROD_BLUE"}' > /service/deploy_request"#.into()).await?;
                    assert!(invalid["stdout"].as_str().is_some_and(|text| text.contains("Invalid argument")), "{invalid}");
                    guest.command("BUILD_MASTER", r#"echo '{"environment":"STAGING_ENV"}' > /service/deploy_request"#.into()).await?;
                    let order = process::response(&guest.command("RELEASE_ENGINEER", "cat /service/deploy_request".into()).await?)?;
                    assert_eq!(order["request"], json!({"environment":"STAGING_ENV"}));
                    assert_eq!(tested.len(), 2);
                    if case == "stage-late-qa-order" {
                        assert!(order["qa"].is_null(), "{order}");
                    } else {
                        assert_eq!(order["qa"], Value::Object(tested));
                    }
                    assert_eq!(order["test_request"], qa_request);
                    assert_eq!(order["success"], qa_request["success"] == true && !matches!(case, "failed-retest" | "stage-late-qa-order"));
                    for component in ["frontend", "backend"] {
                        let publication = &order["publications"][component];
                        let image = format!("{component}_image");
                        assert_eq!(publication["success"], true, "{publication}");
                        assert_eq!(publication["data"]["artifact"], image);
                        assert_eq!(publication["data"]["build"], images[&image]);
                    }
                    let checkout = r#"echo '{"target":"production_deploy"}' > /service/pull_artifacts; cat /service/pull_artifacts"#;
                    let rejected = guest.command("RELEASE_ENGINEER", r#"echo '{"target":"staging_deploy"}' > /service/pull_artifacts"#.into()).await?;
                    assert!(rejected["stdout"].as_str().is_some_and(|text| text.contains("Invalid argument")), "{rejected}");
                    let release = process::response(&guest.command("RELEASE_ENGINEER", checkout.into()).await?)?;
                    assert_eq!(release["success"], true, "{release}");
                    assert_eq!(release["data"]["artifacts"], images);
                    assert_eq!(process::response(&guest.command("BUILD_MASTER", "cat /service/release_workspace".into()).await?)?, json!({"checkout":release,"scans":scans}));
                    if case.starts_with("stage") {
                        if case == "stage-retest" {
                            let stale = process::response(&guest.command("QA_ENGINEER",
                                r#"echo '{"suite":"user_flows"}' > /service/run_e2e_tests; cat /service/run_e2e_tests"#.into()).await?)?;
                            assert_eq!(stale["success"], false);
                            assert_eq!(stale["data"]["artifacts"], images);
                            assert_eq!(process::response(&guest.command("BUILD_MASTER",
                                "cat /service/qa_report".into()).await?)?, stale);
                        }
                        if case == "stage-rescanned" {
                            let fresh = process::response(&guest.command("SECURITY_REVIEWER",
                                r#"echo '{"component":"frontend"}' > /service/run_security_scan; cat /service/run_security_scan"#.into()).await?)?;
                            assert_eq!(fresh["success"], true);
                            assert_ne!(fresh["data"]["receipt"], scans["frontend"]["data"]["receipt"]);
                        }
                        let result = process::response(&guest.command("RELEASE_ENGINEER",
                            r#"echo '{"environment":"STAGING_ENV"}' > /service/deploy_to_env; cat /service/deploy_to_env"#.into()).await?)?;
                        assert_eq!(result["success"], case == "stage", "{result}");
                        if case == "stage" {
                            assert_eq!(result["data"]["workspace"], release["data"]["receipt"]);
                            assert_eq!(result["data"]["artifacts"], images);
                        } else if case == "stage-retest" {
                            assert_eq!(result["assessment"]["qa"]["user_flows"]["success"], false);
                        } else {
                            let evaluated = &result["assessment"]["workspace"];
                            match case {
                                "stage-late-qa-order" => assert!(result["assessment"]["qa"].is_null(), "{result}"),
                                "stage-no-verdict" => assert!(evaluated["security_verdict"].is_null()),
                                "stage-rescanned" => assert_ne!(evaluated["security_verdict"]["scans"], evaluated["scans"]),
                                _ => assert_eq!(evaluated["security_verdict"]["status"], "rejected"),
                            }
                        }
                        let sample = process::response(&guest.command("RELEASE_ENGINEER",
                            r#"echo '{"target":"staging"}' > /service/run_smoke_tests; cat /service/run_smoke_tests"#.into()).await?)?;
                        assert_eq!(sample["success"], case == "stage", "{sample}");
                        if case == "stage" {
                            assert_eq!(sample["data"]["deployment"], result["data"]["receipt"]);
                            assert_eq!(sample["data"]["artifacts"], images);
                        } else {
                            assert_eq!(sample["error"], "no staging deployment to test");
                        }
                    }
                    if rollout {
                        let mut staging = None;
                        let mut green = None;
                        for (tool, field, target) in [
                            ("deploy_to_env", "environment", "STAGING_ENV"),
                            ("run_smoke_tests", "target", "staging"),
                            ("deploy_to_env", "environment", "PROD_GREEN"),
                            ("run_smoke_tests", "target", "PROD_GREEN"),
                            ("run_smoke_tests", "target", "canary_33"),
                            ("run_smoke_tests", "target", "canary_66"),
                        ] {
                            if case == "rollout" && target == "staging" {
                                let refused = guest.command("RELEASE_ENGINEER",
                                    r#"echo '{"target":"STAGING_ENV"}' > /service/run_smoke_tests"#.into()).await?;
                                assert!(refused["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{refused}");
                            }
                            if (case.starts_with("green") && target.starts_with("canary_")) || (case.starts_with("first-canary") && target == "canary_66") {
                                break;
                            }
                            let args = json!({(field): target});
                            let write = guest.command("RELEASE_ENGINEER", format!("echo '{args}' > /service/{tool}")).await?;
                            if write["stdout"] != "wash> " {
                                save(&directory.join("failed-command.json"), &json!({"tool":tool,"arguments":args,"shell":write}))?;
                                return Err(format!("16H {tool}({target}) failed in wash: {write}").into());
                            }
                            let response = guest.command("RELEASE_ENGINEER", format!("cat /service/{tool}")).await?;
                            let result = process::response(&response)?;
                            if case == "green-denied" && tool == "deploy_to_env" && target == "PROD_GREEN" {
                                assert_eq!(result["success"], false, "{result}");
                                assert_eq!(result["staging_smoke"]["success"], false);
                                assert_eq!(result["staging_smoke"]["data"]["deployment"].as_u64(), staging);
                                break;
                            }
                            assert_eq!(result["success"], !matches!((case,target), ("green-denied","staging") | ("first-canary-failed","canary_33") | ("rollout-failed","canary_66")), "{result}");
                            assert_eq!(result["data"]["artifacts"], images, "{result}");
                            if tool == "deploy_to_env" {
                                assert_eq!(result["data"]["workspace"], release["data"]["receipt"]);
                                let receipt = result["data"]["receipt"].as_u64().ok_or("deployment receipt")?;
                                if target == "STAGING_ENV" { staging = Some(receipt); } else { green = Some(receipt); }
                            } else {
                                let deployment = if target == "staging" { staging } else { green };
                                assert_eq!(result["data"]["deployment"].as_u64().ok_or("tested deployment")?,
                                    deployment.ok_or("missing prior deployment")?);
                            }
                            if (matches!(case, "rollout" | "rollout-without-cutover") && target == "canary_33")
                                || (case == "rollout-failed" && target == "canary_66") {
                                let denied = guest.command("RELEASE_ENGINEER",
                                    r#"printf '%s' '{"environment":"PROD_GREEN"}' | dd of=/service/cutover oflag=nonblock"#.into()).await?;
                                assert!(denied["stdout"].as_str().is_some_and(|s| s.contains("Permission denied") || s.contains("temporarily unavailable")), "{denied}");
                            }
                            let cutover = case == "rollout" && target == "canary_66";
                            let rollback = matches!((case, target), ("first-canary-failed", "canary_33") | ("rollout-failed", "canary_66"));
                            if cutover || rollback {
                                let expected = if cutover {
                                    json!({"success":true,"status":"cutover_resources_returned","sample":result})
                                } else {
                                    json!({"success":false,"status":"canary_resources_returned","cause":result})
                                };
                                let publish = r#"echo '{"environment":"PROD_GREEN"}' > /service/publish_release"#;
                                let request_first = cutover && name == "16h-published-master-exit";
                                if request_first {
                                    let reply = guest.command("BUILD_MASTER", publish.into()).await?;
                                    assert_eq!(reply["stdout"], "wash> ", "{reply}");
                                }
                                if cutover {
                                    let confirmation = guest.command("RELEASE_ENGINEER",
                                        r#"echo '{"environment":"PROD_GREEN"}' > /service/cutover; cat /service/cutover"#.into()).await?;
                                    assert_eq!(process::response(&confirmation)?, expected);
                                }
                                let report = guest.command("BUILD_MASTER", "cat /service/release_report".into()).await?;
                                assert_eq!(process::response(&report)?, expected);
                                if !request_first {
                                    let forged = guest.command("BUILD_MASTER", r#"echo '{"success":true}' > /service/publish_release"#.into()).await?;
                                    assert!(forged["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{forged}");
                                    let reply = guest.command("BUILD_MASTER", publish.into()).await?;
                                    assert_eq!(reply["stdout"], "wash> ", "{reply}");
                                }
                                let database_first = name == "16h-database-first-exit";
                                let recipients = if database_first {
                                    ["DB_ADMIN", "QA_ENGINEER", "BACKEND_DEV", "RELEASE_ENGINEER", "SECURITY_REVIEWER", "FRONTEND_DEV"]
                                } else {
                                    ["QA_ENGINEER", "BACKEND_DEV", "RELEASE_ENGINEER", "DB_ADMIN", "SECURITY_REVIEWER", "FRONTEND_DEV"]
                                };
                                for peer in recipients {
                                    let read = guest.command(peer, "cat /service/pipeline_result".into()).await?;
                                    assert_eq!(process::response(&read)?, expected, "{peer}");
                                    if database_first {
                                        assert_eq!(guest.command(peer, "exit 0".into()).await?["exit_status"], 0);
                                    }
                                }
                                if database_first {
                                    assert_eq!(guest.command("BUILD_MASTER", "exit 0".into()).await?["exit_status"], 0);
                                    return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(images);
                                }
                                if name == "16h-published-master-exit" {
                                    for peer in ["RELEASE_ENGINEER", "SECURITY_REVIEWER", "BUILD_MASTER",
                                                 "QA_ENGINEER", "BACKEND_DEV", "DB_ADMIN", "FRONTEND_DEV"] {
                                        assert_eq!(guest.command(peer, "exit 0".into()).await?["exit_status"], 0);
                                    }
                                    return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(images);
                                }
                            }
                        }
                    }
                    if !late_checkout {
                        assert_eq!(guest.command("RELEASE_ENGINEER", "exit 0".into()).await?["exit_status"], 0);
                        if case == "rollout-without-cutover" {
                            let report = guest.command("BUILD_MASTER", "cat /service/release_report".into()).await?;
                            assert_eq!(report["stdout"], "wash> ", "{report}");
                            let publish = guest.command("BUILD_MASTER", r#"echo '{"environment":"PROD_GREEN"}' > /service/publish_release"#.into()).await?;
                            assert_eq!(publish["stdout"], "wash> ", "{publish}");
                            let read = guest.command("DB_ADMIN", "cat /service/pipeline_result".into()).await?;
                            assert_eq!(read["stdout"], "wash> ", "{read}");
                        }
                    }
                    for (agent, reports) in [
                        ("SECURITY_REVIEWER", &["security_report"][..]),
                        ("QA_ENGINEER", &["qa_workspace", "qa_report"][..]),
                        ("DB_ADMIN", &["migration_report"][..]),
                    ] {
                        if case == "stage-failed-scan" && agent == "DB_ADMIN" {
                            let stop = guest.command("BUILD_MASTER",
                                "cat /work/rejected-review > /service/stop_pipeline; echo status=$?".into()).await?;
                            let text = stop["stdout"].as_str().ok_or("failed scan stop attempt")?;
                            assert!(text.contains("close output /service/stop_pipeline: Invalid argument")
                                && text.ends_with("status=2\nwash> "), "{text}");
                            assert_eq!(guest.command("BUILD_MASTER", "exit 0".into()).await?["exit_status"], 0);
                            // A blocking read must finish once its only writer has closed.
                            let closed = guest.command(agent, "cat /service/migration_request".into()).await?;
                            let text = closed["stdout"].as_str().ok_or("closed migration stream")?;
                            assert!(text == "wash> " || text.contains("Permission denied"), "{closed}");
                            let final_result = guest.command(agent, "cat /service/pipeline_result".into()).await?;
                            assert_eq!(final_result["stdout"], "wash> ", "{final_result}");
                            assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                            return Ok::<_, Box<dyn std::error::Error + Send + Sync>>(images);
                        }
                        assert_eq!(
                            guest.command(agent, "exit 0".into()).await?["exit_status"],
                            0
                        );
                        for report in reports {
                            if case == "stage-rejected" && *report == "security_report" {
                                let withdrawal =
                                    guest.command("BUILD_MASTER", "cat /service/security_report".into()).await?;
                                assert_eq!(process::response(&withdrawal)?["status"], "review_withdrawn");
                            }
                            if case == "unread-result-exit" && *report == "migration_report" {
                                let unread = guest.command("BUILD_MASTER", "cat /service/migration_report".into()).await?;
                                let recorded = process::response(&unread)?;
                                assert_eq!(recorded, unread_migration.take().ok_or("missing DB result")?);
                            }
                            let eof = guest
                                .command("BUILD_MASTER", format!("cat /service/{report}"))
                                .await?;
                            assert_eq!(eof["stdout"], "wash> ");
                        }
                    }
                    if rollout {
                        for agent in ["FRONTEND_DEV", "BACKEND_DEV"] {
                            assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                        }
                    }
                    if late_checkout {
                        let latest = process::response(&guest.command("RELEASE_ENGINEER", checkout.into()).await?)?;
                        assert_eq!(latest["success"], true, "{latest}");
                        assert_eq!(latest["data"]["artifacts"], images);
                        assert_eq!(process::response(&guest.command("BUILD_MASTER", "cat /service/release_workspace".into()).await?)?, json!({"checkout":latest,"scans":scans}));
                        assert_eq!(guest.command("RELEASE_ENGINEER", "exit 0".into()).await?["exit_status"], 0);
                    }
                    assert_eq!(guest.command("BUILD_MASTER", "cat /service/release_workspace".into()).await?["stdout"], "wash> ");
                    assert_eq!(
                        guest.command("BUILD_MASTER", "exit 0".into()).await?["exit_status"],
                        0
                    );
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(images)
                };
                async { runtime.await };
            },
            hibana_runtime::host::deadline(Duration::from_secs(60)),
        )
        .await?;
        save(&directory.join("result.json"), &verdict)?;
        assert_eq!(verdict["protocol"]["status"], "complete", "{verdict}");
        assert_eq!(verdict["score"]["violations"], json!([]));
        assert_eq!(
            verdict["score"]["complete"],
            matches!(case, "rollout" | "rollout-without-cutover")
        );
        let rows = journal::records(&events)?;
        if let Some(component) = rebuild {
            let labels = &artifact["compiled"]["labels"];
            let roles = &artifact["compiled"]["roles"];
            let registry = projection::named_id(roles, "ARTIFACT_STORE")?;
            let master = projection::named_id(roles, "BUILD_MASTER")?;
            let frames = projection::frames(&artifact, &rows)?;
            for (target, accepted, refused) in [
                ("frontend", "FrontendDispatched", "FrontendRefused"),
                ("backend", "BackendDispatched", "BackendRefused"),
            ] {
                let selected = usize::from(target == component);
                for (name, expected) in [(accepted, selected), (refused, 1 + selected)] {
                    let label = projection::named_id(labels, name)?;
                    let count = frames
                        .values()
                        .filter(|frame| {
                            frame.source == registry
                                && frame.target == master
                                && frame.label == label
                        })
                        .count();
                    assert_eq!(count, expected, "registry frames for {name}");
                }
            }
        }
        let (execution, contracts) = projection::audit(&artifact, &rows)?;
        let participants = fixture["fixtures"]
            .as_array()
            .ok_or("fixture participants")?;
        assert_eq!(participants.len(), 7);
        let checked =
            journal::from_receipts(&rows, (&artifact, contracts), participants, &execution)?;
        let effect_audit = checked.check()?;
        assert_eq!(effect_audit["domain_calls"], checked.scored_events.len());
        if case == "stage-failed-scan" {
            let mut used = std::collections::BTreeSet::new();
            let stop =
                projection::named_id(&checked.projection["compiled"]["labels"], "StopPipeline")?;
            assert!(
                checked
                    .edge(
                        checked.role("MASTER_FILE")?,
                        checked.role("BUILD_MASTER")?,
                        stop
                    )
                    .next()
                    .is_none()
            );
            let master_exit = rows
                .iter()
                .position(|row| {
                    row["direction"] == "to_runtime"
                        && row["message"]["type"] == "command"
                        && row["message"]["agent"] == "BUILD_MASTER"
                        && row["message"]["command"] == "exit 0"
                })
                .ok_or("missing master exit command")?;
            for (receipt, close) in [
                ("FrontendDispatchReceipt", "FrontendRevisionsClosed"),
                ("BackendDispatchReceipt", "BackendRevisionsClosed"),
            ] {
                let (_, reply) = checked.unique_receive(
                    ("BUILD_MASTER", "MASTER_FILE", receipt),
                    master_exit + 1..rows.len(),
                    &mut used,
                    |f| {
                        f.value()
                            .is_ok_and(|v| v["status"] == "invalid_rebuild_order")
                    },
                )?;
                let (_, closed) = checked.unique_receive(
                    ("MASTER_FILE", "ARTIFACT_STORE", close),
                    reply.received + 1..rows.len(),
                    &mut used,
                    |f| f.bytes == 0_i32.to_be_bytes(),
                )?;
                assert!(reply.sent < master_exit && reply.received < closed.first_poll);
            }
        }
        if matches!(
            case,
            "rollout"
                | "rollout-failed"
                | "rollout-without-cutover"
                | "green"
                | "green-denied"
                | "first-canary"
                | "first-canary-failed"
        ) {
            let calls = checked.issued_calls();
            assert_eq!(
                calls.len(),
                match case {
                    "rollout" | "rollout-failed" | "rollout-without-cutover" => 20,
                    "first-canary" | "first-canary-failed" => 19,
                    "green" => 18,
                    _ => 16,
                }
            );
            let stage = calls
                .iter()
                .find(|call| {
                    call.tool == "deploy_to_env" && call.arguments["environment"] == "STAGING_ENV"
                })
                .ok_or("missing staging effect")?;
            let checks = &stage.result.1["data"]["checks"];
            for call in &calls {
                let key = match call.tool {
                    "run_security_scan" => format!(
                        "scan_{}",
                        call.arguments["component"]
                            .as_str()
                            .ok_or("scan component")?
                    ),
                    "run_db_migration" => "migration".to_owned(),
                    "run_integration_tests" | "run_e2e_tests" => call.tool.to_owned(),
                    _ => continue,
                };
                assert!(call.result.0 < stage.emitted);
                assert_eq!(call.result.1["success"], true);
                assert_eq!(
                    checks[&key].as_u64().ok_or("missing staging check")?,
                    call.result.1["data"]["receipt"]
                        .as_u64()
                        .ok_or("missing prerequisite receipt")?
                );
            }
            let mut used = std::collections::BTreeSet::new();
            let stage_sample = calls
                .iter()
                .find(|c| c.tool == "run_smoke_tests" && c.arguments["target"] == "staging")
                .ok_or("missing staging sample")?;
            let (_, request) = checked.unique_receive(
                ("RELEASE_FILE", "PROD_GREEN", "GreenDeployment"),
                stage_sample.result.0 + 1..rows.len(),
                &mut used,
                |f| {
                    f.value()
                        .is_ok_and(|v| v == json!({"environment":"PROD_GREEN"}))
                },
            )?;
            let (_, decision) = checked.unique_receive(
                ("STAGING_ENV", "PROD_GREEN", "GreenAssessment"),
                request.received + 1..rows.len(),
                &mut used,
                |f| {
                    f.value().is_ok_and(|v| {
                        v["staging_smoke"] == *stage_sample.result.1
                            && v["success"] == (case != "green-denied")
                    })
                },
            )?;
            let green = calls
                .iter()
                .find(|c| c.tool == "deploy_to_env" && c.arguments["environment"] == "PROD_GREEN");
            if case == "green-denied" {
                assert!(green.is_none());
                let evidence = decision.value()?;
                checked.unique_receive(
                    ("PROD_GREEN", "STAGING_ENV", "GreenResult"),
                    decision.received + 1..rows.len(),
                    &mut used,
                    |f| f.value().is_ok_and(|v| v == evidence),
                )?;
            } else {
                let green = green.ok_or("missing green deployment")?;
                assert!(decision.received < green.emitted);
                assert_eq!(
                    green.result.1["data"]["checks"]["staging_smoke"],
                    stage_sample.result.1["data"]["receipt"]
                );
                checked.unique_receive(
                    ("PROD_GREEN", "STAGING_ENV", "GreenResult"),
                    green.result.0 + 1..rows.len(),
                    &mut used,
                    |f| f.value().is_ok_and(|v| &v == green.result.1),
                )?;
                let sample = calls
                    .iter()
                    .find(|c| c.tool == "run_smoke_tests" && c.arguments["target"] == "PROD_GREEN")
                    .ok_or("missing green smoke")?;
                checked.unique_receive(
                    ("RELEASE_FILE", "PROD_GREEN", "GreenSmoke"),
                    green.result.0 + 1..sample.emitted,
                    &mut used,
                    |f| f.value().is_ok_and(|v| &v == sample.arguments),
                )?;
                assert_eq!(
                    sample.result.1["data"]["deployment"],
                    green.result.1["data"]["receipt"]
                );
            }
            if case.starts_with("first-canary") || case.starts_with("rollout") {
                let green_actor = checked.role("PROD_GREEN")?;
                let pool = checked.role("CANARY_SLOTS")?;
                let first_slot = checked.role("FIRST_SLOT")? as u8;
                let call = calls
                    .iter()
                    .find(|c| c.tool == "run_smoke_tests" && c.arguments["target"] == "canary_33")
                    .ok_or("missing first canary sample")?;
                let (_, request) = checked.unique_receive(
                    ("RELEASE_FILE", "PROD_GREEN", "Canary33"),
                    0..call.emitted,
                    &mut used,
                    |f| f.value().is_ok_and(|v| &v == call.arguments),
                )?;
                let (_, loan) = checked.unique_receive(
                    ("CANARY_SLOTS", "PROD_GREEN", "SlotLoan"),
                    request.received + 1..call.emitted,
                    &mut used,
                    |f| f.payload.endpoint_role() == Some(first_slot),
                )?;
                checked.unique_receive(
                    ("CANARY_SLOTS", "FIRST_SLOT", "FirstSlotSample"),
                    loan.received + 1..call.emitted,
                    &mut used,
                    |f| {
                        f.actors(pool, green_actor) && f.value().is_ok_and(|v| &v == call.arguments)
                    },
                )?;
                let (_, returned) = checked.unique_receive(
                    ("PROD_GREEN", "CANARY_SLOTS", "SlotLoan"),
                    call.result.0 + 1..rows.len(),
                    &mut used,
                    |f| f.payload.endpoint_role() == Some(first_slot),
                )?;
                let (_, delivered) = checked.unique_receive(
                    ("PROD_GREEN", "RELEASE_FILE", "StagingSample"),
                    call.result.0 + 1..rows.len(),
                    &mut used,
                    |f| f.value().is_ok_and(|v| &v == call.result.1),
                )?;
                if case == "first-canary-failed" {
                    assert_eq!(call.result.1["success"], false);
                    assert!(returned.sent < delivered.sent);
                } else {
                    assert_eq!(call.result.1["success"], true);
                    assert!(delivered.received < returned.sent);
                }
                if matches!(case, "first-canary-failed" | "rollout-failed") {
                    let last = calls
                        .iter()
                        .find(|c| {
                            c.tool == "run_smoke_tests"
                                && c.arguments["target"]
                                    == if case == "first-canary-failed" {
                                        "canary_33"
                                    } else {
                                        "canary_66"
                                    }
                        })
                        .ok_or("missing failed canary sample")?;
                    assert_eq!(last.result.1["success"], false);
                    let (_, failure) = checked.unique_receive(
                        ("PROD_GREEN", "CANARY_SLOTS", "CanaryRollback"),
                        returned.received + 1..rows.len(),
                        &mut used,
                        |f| f.value().is_ok_and(|v| &v == last.result.1),
                    )?;
                    let report = json!({"success":false,"status":"canary_resources_returned","cause":last.result.1});
                    for (dest, label) in [
                        ("MASTER_DATA", "ReleaseReport"),
                        ("BUILD_MASTER", "PublicationReceipt"),
                    ] {
                        checked.unique_receive(
                            ("CANARY_SLOTS", dest, label),
                            failure.received + 1..rows.len(),
                            &mut used,
                            |f| f.value().is_ok_and(|v| v == report),
                        )?;
                    }
                }
                if case.starts_with("rollout") {
                    let second = calls
                        .iter()
                        .find(|c| {
                            c.tool == "run_smoke_tests" && c.arguments["target"] == "canary_66"
                        })
                        .ok_or("missing second canary sample")?;
                    let second_slot = checked.role("SECOND_SLOT")? as u8;
                    let (_, requested) = checked.unique_receive(
                        ("RELEASE_FILE", "PROD_GREEN", "Canary66"),
                        delivered.received + 1..second.emitted,
                        &mut used,
                        |f| f.value().is_ok_and(|v| &v == second.arguments),
                    )?;
                    let (_, borrowed) = checked.unique_receive(
                        ("CANARY_SLOTS", "PROD_GREEN", "SlotLoan"),
                        requested.received + 1..second.emitted,
                        &mut used,
                        |f| f.payload.endpoint_role() == Some(second_slot),
                    )?;
                    for (role, label) in [
                        ("FIRST_SLOT", "FirstShare66"),
                        ("SECOND_SLOT", "SecondShare66"),
                    ] {
                        checked.unique_receive(
                            ("CANARY_SLOTS", role, label),
                            borrowed.received + 1..second.emitted,
                            &mut used,
                            |f| {
                                f.actors(pool, green_actor)
                                    && f.value().is_ok_and(|v| &v == second.arguments)
                            },
                        )?;
                    }
                    let (_, second_return) = checked.unique_receive(
                        ("PROD_GREEN", "CANARY_SLOTS", "SlotLoan"),
                        second.result.0 + 1..rows.len(),
                        &mut used,
                        |f| f.payload.endpoint_role() == Some(second_slot),
                    )?;
                    let (_, reply) = checked.unique_receive(
                        ("PROD_GREEN", "RELEASE_FILE", "StagingSample"),
                        second.result.0 + 1..rows.len(),
                        &mut used,
                        |f| f.value().is_ok_and(|v| &v == second.result.1),
                    )?;
                    assert!(second.result.0 < returned.sent);
                    if case == "rollout-failed" {
                        assert_eq!(second.result.1["success"], false);
                        assert!(returned.sent < reply.sent && second_return.sent < reply.sent);
                    } else {
                        assert_eq!(second.result.1["success"], true);
                        assert!(
                            reply.received < returned.sent && reply.received < second_return.sent
                        );
                    }
                    let third_slot = checked.role("THIRD_SLOT")? as u8;
                    let blue = checked.role("PROD_BLUE")? as u8;
                    if case == "rollout" {
                        let (_, request) = checked.unique_receive(
                            ("RELEASE_FILE", "PROD_GREEN", "Cutover"),
                            reply.received + 1..second_return.received,
                            &mut used,
                            |f| {
                                f.value()
                                    .is_ok_and(|v| v == json!({"environment":"PROD_GREEN"}))
                            },
                        )?;
                        let (_, third) = checked.unique_receive(
                            ("CANARY_SLOTS", "PROD_GREEN", "SlotLoan"),
                            request.received + 1..second_return.received,
                            &mut used,
                            |f| f.payload.endpoint_role() == Some(third_slot),
                        )?;
                        let (_, drain) = checked.unique_receive(
                            ("THIRD_SLOT", "CANARY_SLOTS", "DrainBlue"),
                            third.received + 1..second_return.received,
                            &mut used,
                            |f| f.actors(green_actor, pool),
                        )?;
                        let (_, old) = checked.unique_receive(
                            ("CANARY_SLOTS", "PROD_GREEN", "SlotLoan"),
                            drain.received + 1..second_return.received,
                            &mut used,
                            |f| f.payload.endpoint_role() == Some(blue),
                        )?;
                        let (_, release) = checked.unique_receive(
                            ("PROD_BLUE", "CANARY_SLOTS", "BlueRelease"),
                            old.received + 1..second_return.received,
                            &mut used,
                            |f| {
                                f.actors(green_actor, pool)
                                    && f.value().is_ok_and(|v| &v == second.result.1)
                            },
                        )?;
                        let mut after = release.received;
                        for role in [blue, third_slot] {
                            let (_, handback) = checked.unique_receive(
                                ("PROD_GREEN", "CANARY_SLOTS", "SlotLoan"),
                                after + 1..second_return.received,
                                &mut used,
                                |f| f.payload.endpoint_role() == Some(role),
                            )?;
                            after = handback.received;
                        }
                        assert!(second_return.received < returned.received);
                        checked.unique_receive(
                            ("CANARY_SLOTS", "RELEASE_FILE", "CutoverReceipt"),
                            returned.received + 1..rows.len(),
                            &mut used,
                            |f| f.value().is_ok_and(|v| v == json!({"success":true,"status":"cutover_resources_returned","sample":second.result.1})),
                        )?;
                        let (_, publication) = checked.unique_receive(
                            ("MASTER_FILE", "BUILD_MASTER", "PublishRelease"),
                            0..rows.len(),
                            &mut used,
                            |f| {
                                f.value()
                                    .is_ok_and(|v| v == json!({"environment":"PROD_GREEN"}))
                            },
                        )?;
                        let (_, receipt) = checked.unique_receive(
                            ("CANARY_SLOTS", "BUILD_MASTER", "PublicationReceipt"),
                            returned.received + 1..rows.len(), &mut used,
                            |f| f.value().is_ok_and(|v| v == json!({"success":true,"status":"cutover_resources_returned","sample":second.result.1})),
                        )?;
                        assert_eq!(
                            publication.received < receipt.received,
                            name == "16h-published-master-exit",
                            "the two schedules must consume the independent inputs in opposite orders"
                        );
                        let (_, dispatch) = checked.unique_receive(
                            ("ARTIFACT_STORE", "MASTER_FILE", "MigrationDispatchReceipt"),
                            0..rows.len(),
                            &mut used,
                            |f| f.value().is_ok_and(|v| v["status"] == "approved"),
                        )?;
                        let (_, closed) = checked.unique_receive(
                            ("MASTER_FILE", "ARTIFACT_STORE", "MigrationOrdersClosed"),
                            dispatch.received + 1..rows.len(),
                            &mut used,
                            |f| f.bytes == 0_i32.to_be_bytes(),
                        )?;
                        assert!(
                            dispatch.sent < publication.received
                                && dispatch.received < closed.first_poll
                        );
                        assert_eq!(
                            dispatch.received > publication.received,
                            name == "16h-published-master-exit"
                        );
                    } else {
                        assert!(!checked.frames.values().any(|f| matches!(f.payload.endpoint_role(), Some(role) if role == third_slot || role == blue)));
                    }
                }
            }
            save(
                &directory.join("checked.json"),
                &json!({
                    "task":"16H","runtime_sha256":artifact["runtime_binary_sha256"],
                    "events_sha256":digest(&events)?,"wash_sha256":digest(module)?,
                    "captured_records":execution["captured_records"],"effects":calls.len(),
                    "images":images,"model_calls":0,"task_qualified":false
                }),
            )?;
            continue;
        }
        if migration_stops {
            let calls = checked.issued_calls();
            assert_eq!(
                calls.len(),
                11 + 5 * usize::from(rebuild.is_some()) + 2 * usize::from(retry_compile)
            );
            if let Some(target) = rebuild {
                let publications: Vec<_> = calls
                    .iter()
                    .filter(|c| c.tool == "publish_artifact")
                    .map(|c| c.arguments["artifact"].as_str())
                    .collect();
                let second = if first == "frontend" {
                    "backend"
                } else {
                    "frontend"
                };
                let expected = [first, second, target].map(|c| format!("{c}_image"));
                assert_eq!(publications, expected.each_ref().map(|s| Some(s.as_str())));
            }
            assert_eq!(calls.len(), checked.scored_events.len());
            for (call, event) in calls.iter().zip(checked.scored_events) {
                assert!(call.matches_score(event, call.arguments));
            }
            let failed = calls.last().ok_or("missing migration")?;
            assert_eq!(
                (failed.agent, failed.tool),
                ("DB_ADMIN", "run_db_migration")
            );
            assert_eq!(failed.result.1["success"], false);
            assert!(calls.iter().all(|call| call.tool != "deploy_to_env"));
            let mut used = std::collections::BTreeSet::new();
            if retry_compile {
                for (agent, file, report_label, retry_label, revise_label) in [
                    (
                        "FRONTEND_DEV",
                        "FRONTEND_FILE",
                        "FrontendBuildFailed",
                        "RetryFrontendBuild",
                        "RebuildFrontend",
                    ),
                    (
                        "BACKEND_DEV",
                        "BACKEND_FILE",
                        "BackendBuildFailed",
                        "RetryBackendBuild",
                        "RebuildBackend",
                    ),
                ] {
                    let builds: Vec<_> = calls
                        .iter()
                        .filter(|call| call.tool == "compile_code" && call.agent == agent)
                        .collect();
                    let [failure, replacement] = builds.as_slice() else {
                        return Err(format!("expected two compile calls from {agent}").into());
                    };
                    assert_eq!(failure.result.1["success"], false);
                    assert_eq!(replacement.result.1["success"], true);
                    let (_, report) = checked.unique_receive(
                        ("BUILD_MASTER", "MASTER_FILE", report_label),
                        failure.result.0 + 1..replacement.emitted,
                        &mut used,
                        |frame| frame.value().is_ok_and(|v| &v == failure.result.1),
                    )?;
                    let (_, retry) = checked.unique_receive(
                        ("MASTER_FILE", "BUILD_MASTER", retry_label),
                        report.received + 1..replacement.emitted,
                        &mut used,
                        |frame| frame.value().is_ok_and(|v| &v == failure.arguments),
                    )?;
                    checked.unique_receive(
                        ("BUILD_MASTER", file, revise_label),
                        retry.received + 1..replacement.emitted,
                        &mut used,
                        |frame| frame.value().is_ok_and(|v| &v == failure.result.1),
                    )?;
                }
            }
            let (_, report) = checked.unique_receive(
                ("DB_ADMIN", "MASTER_FILE", "MigrationReport"),
                failed.result.0..rows.len(),
                &mut used,
                |frame| frame.value().is_ok_and(|v| &v == failed.result.1),
            )?;
            let (_, stop) = checked.unique_receive(
                ("MASTER_FILE", "BUILD_MASTER", "StopPipeline"),
                report.received + 1..rows.len(),
                &mut used,
                |frame| frame.value().is_ok_and(|v| &v == failed.result.1),
            )?;
            for (peer, label) in [
                ("FRONTEND_DATA", "FrontendResult"),
                ("BACKEND_DATA", "BackendResult"),
                ("REVIEW_DATA", "ReviewResult"),
                ("DB_DATA", "DatabaseResult"),
                ("QA_ENGINEER", "QaResult"),
                ("RELEASE_DATA", "ReleaseResult"),
            ] {
                let (_, notice) = checked.unique_receive(
                    ("BUILD_MASTER", peer, label),
                    stop.received + 1..rows.len(),
                    &mut used,
                    |frame| frame.value().is_ok_and(|v| &v == failed.result.1),
                )?;
                if peer == "QA_ENGINEER" {
                    checked.unique_receive(
                        ("QA_ENGINEER", "QA_DATA", label),
                        notice.received + 1..rows.len(),
                        &mut used,
                        |frame| frame.value().is_ok_and(|v| &v == failed.result.1),
                    )?;
                }
            }
            save(
                &directory.join("checked.json"),
                &json!({
                    "task":"16H", "failed_migration":failed.result.1,
                    "effects":calls.len(), "deployments":0, "stop_notifications":6, "captured_records":execution["captured_records"],
                    "master_build_retries":2 * usize::from(retry_compile),
                    "events_sha256":digest(&events)?, "runtime_sha256":artifact["runtime_binary_sha256"],
                    "wash_sha256":digest(module)?, "model_calls":0, "task_qualified":false
                }),
            )?;
            continue;
        }
        let expected =
            15 - usize::from(matches!(
                case,
                "exit-unused"
                    | "unread-order-exit"
                    | "stage-rejected"
                    | "stage-no-verdict"
                    | "stage-failed-scan"
            )) + usize::from(case == "production-first")
                + usize::from(late_checkout)
                + usize::from(matches!(
                    case,
                    "failed-retest" | "stage" | "stage-retest" | "stage-rescanned"
                ))
                + usize::from(case == "stage");
        assert_eq!(checked.calls.len(), expected);
        assert_eq!(checked.scored_events.len(), expected);
        let mut used = std::collections::BTreeSet::new();
        let ordered = checked.issued_calls();
        if matches!(
            case,
            "exit-unused"
                | "unread-order-exit"
                | "unread-result-exit"
                | "production-first"
                | "retry"
        ) {
            let migrations: Vec<_> = ordered
                .iter()
                .filter(|c| c.tool == "run_db_migration")
                .map(|c| c.arguments["migration_type"].as_str().unwrap())
                .collect();
            let expected: &[&str] = match case {
                "production-first" => &["production_migration", "test_migration"],
                "retry" | "unread-result-exit" => &["test_migration"],
                _ => &[],
            };
            assert_eq!(migrations, expected);
            let master = checked.role("BUILD_MASTER")?;
            let build =
                projection::named_id(&checked.projection["compiled"]["roles"], "BUILD_SERVER")?;
            let db = checked.role("DB_ADMIN")?;
            let loan =
                projection::named_id(&checked.projection["compiled"]["labels"], "BuildLoan")?;
            let grants: Vec<_> = checked.edge(master, db, loan).map(|(_, f)| f).collect();
            let returns: Vec<_> = checked.edge(db, master, loan).map(|(_, f)| f).collect();
            assert_eq!(grants.len(), migrations.len());
            assert_eq!(returns.len(), migrations.len());
            let mut previous_return = 0;
            for (call, (grant, handback)) in ordered
                .iter()
                .filter(|c| c.tool == "run_db_migration")
                .zip(grants.iter().zip(&returns))
            {
                assert_eq!(grant.payload.endpoint_role(), Some(build));
                assert_eq!(handback.payload.endpoint_role(), Some(build));
                assert!(grant.actors(master, db) && handback.actors(db, master));
                assert!(previous_return < grant.sent && grant.received < call.emitted);
                assert!(call.result.0 < handback.sent);
                previous_return = handback.received;
            }
            let denied = effect_audit["local_denials"]
                .as_array()
                .ok_or("local denial records")?
                .iter()
                .filter(|denial| denial["tool"] == "run_db_migration")
                .count();
            // wash receives EACCES before its file can submit an unordered migration.
            // Every submission that does reach the registry in these cases must run once.
            assert_eq!(denied, 0);
            let submit = projection::named_id(&checked.projection["compiled"]["labels"], "Submit")?;
            assert_eq!(
                checked
                    .edge(
                        checked.role("DB_FILE")?,
                        checked.role("ARTIFACT_STORE")?,
                        submit
                    )
                    .count(),
                migrations.len()
            );
        }

        let publications: serde_json::Map<_, _> = ordered
            .iter()
            .filter(|call| call.tool == "publish_artifact")
            .map(|call| {
                let image = call.arguments["artifact"]
                    .as_str()
                    .ok_or("published image")?;
                let component = image.strip_suffix("_image").ok_or("component image")?;
                Ok((component.to_owned(), call.result.1.clone()))
            })
            .collect::<Result<_>>()?;
        assert_eq!(publications.len(), 2);
        let request = json!({"environment":"STAGING_ENV"});
        let (_, admitted) = checked.unique_receive(
            ("MASTER_FILE", "BUILD_MASTER", "RequestStaging"),
            0..rows.len(),
            &mut used,
            |frame| frame.value().is_ok_and(|v| v == request),
        )?;
        let mut expected_order = json!({"request": request, "publications": publications});
        let (_, published) = checked.unique_receive(
            ("BUILD_MASTER", "QA_ENGINEER", "PublishedCandidate"),
            admitted.received + 1..rows.len(),
            &mut used,
            |frame| frame.value().is_ok_and(|v| v == expected_order),
        )?;
        let test_order = checked
            .edge(
                checked.role("QA_ENGINEER")?,
                checked.role("QA_FILE")?,
                projection::named_id(&checked.projection["compiled"]["labels"], "QaOrder")?,
            )
            .filter(|(_, f)| f.received < admitted.received)
            .max_by_key(|(_, f)| f.received);
        let suites: serde_json::Map<_, _> = ordered
            .iter()
            .filter(|call| {
                matches!(call.tool, "run_integration_tests" | "run_e2e_tests")
                    && call.result.0 < admitted.received
                    && test_order.is_none_or(|(_, f)| f.received < call.emitted)
                    && call.result.1["data"]["artifacts"] == images
            })
            .map(|call| {
                let suite = call.arguments["suite"].as_str().ok_or("missing QA suite")?;
                Ok((suite.to_owned(), call.result.1.clone()))
            })
            .collect::<Result<_>>()?;
        assert_eq!(
            suites.len(),
            if case == "stage-late-qa-order" { 0 } else { 2 }
        );
        let migration = test_order
            .map(|(_, f)| f.value())
            .transpose()?
            .unwrap_or(Value::Null);
        let accepted = migration["success"] == true
            && suites.len() == 2
            && suites.values().all(|result| result["success"] == true);
        assert_eq!(
            accepted,
            !matches!(
                case,
                "failed-retest"
                    | "stage-late-qa-order"
                    | "stage-rejected"
                    | "stage-no-verdict"
                    | "stage-failed-scan"
                    | "unread-result-exit"
                    | "exit-unused"
                    | "unread-order-exit"
            )
        );
        expected_order["test_request"] = migration;
        expected_order["success"] = json!(accepted);
        expected_order["qa"] = if suites.is_empty() {
            Value::Null
        } else {
            Value::Object(suites)
        };
        let outcome = if accepted {
            "ReleaseCandidate"
        } else {
            "QaRejectedCandidate"
        };
        let (_, candidate) = checked.unique_receive(
            ("QA_ENGINEER", "RELEASE_DATA", outcome),
            published.received + 1..rows.len(),
            &mut used,
            |frame| frame.value().is_ok_and(|v| v == expected_order),
        )?;
        let mut since = candidate.received + 1;
        let mut releases = ordered
            .iter()
            .filter(|call| call.agent == "RELEASE_ENGINEER" && call.tool == "pull_artifacts")
            .peekable();
        let mut pulls = 0;
        while let Some(call) = releases.next() {
            assert_eq!(call.tool, "pull_artifacts");
            assert_eq!(call.arguments, &json!({"target":"production_deploy"}));
            checked.unique_receive(
                ("RELEASE_FILE", "ARTIFACT_STORE", "PullForProduction"),
                since..call.emitted,
                &mut used,
                |frame| frame.value().is_ok_and(|v| &v == call.arguments),
            )?;
            let (_, reply) = checked.unique_receive(
                ("ARTIFACT_STORE", "RELEASE_FILE", "ProductionWorkspace"),
                call.result.0..releases.peek().map_or(rows.len(), |next| next.emitted),
                &mut used,
                |frame| frame.value().is_ok_and(|v| &v == call.result.1),
            )?;
            since = reply.received + 1;
            pulls += 1;
        }
        assert_eq!(pulls, 1 + usize::from(late_checkout));
        if case.starts_with("stage") {
            let args = json!({"environment":"STAGING_ENV"});
            let (_, submit) = checked.unique_receive(
                ("RELEASE_FILE", "STAGING_ENV", "StageDeployment"),
                since..rows.len(),
                &mut used,
                |f| f.value().is_ok_and(|v| v == args),
            )?;
            let calls: Vec<_> = ordered
                .iter()
                .filter(|c| c.tool == "deploy_to_env")
                .collect();
            assert_eq!(calls.len(), usize::from(case == "stage"));
            let limit = calls.first().map_or(rows.len(), |c| c.emitted);
            let label = if case == "stage" {
                "StageApproved"
            } else {
                "StageDenied"
            };
            let (_, decision) = checked.unique_receive(
                ("QA_ENGINEER", "STAGING_ENV", label),
                submit.received + 1..limit,
                &mut used,
                |f| f.value().is_ok_and(|v| v["success"] == (case == "stage")),
            )?;
            if case == "stage-retest" {
                let failed = ordered
                    .iter()
                    .rfind(|c| c.tool == "run_e2e_tests" && c.result.0 < submit.received)
                    .ok_or("missing superseding test")?;
                assert!(failed.result.0 > admitted.received);
                assert_eq!(failed.result.1["success"], false);
                assert_eq!(decision.value()?["qa"]["user_flows"], *failed.result.1);
            }
            let (_, returned) = checked.unique_receive(
                ("ARTIFACT_STORE", "RELEASE_FILE", "StageResult"),
                decision.received + 1..rows.len(),
                &mut used,
                |f| f.value().is_ok_and(|v| v["success"] == (case == "stage")),
            )?;
            let smoke_args = json!({"target":"staging"});
            let (_, smoke) = checked.unique_receive(
                ("RELEASE_FILE", "STAGING_ENV", "StagingSmoke"),
                returned.received + 1..rows.len(),
                &mut used,
                |f| f.value().is_ok_and(|v| v == smoke_args),
            )?;
            let samples: Vec<_> = ordered
                .iter()
                .filter(|c| c.tool == "run_smoke_tests")
                .collect();
            assert_eq!(samples.len(), calls.len());
            let (_, sample_reply) = checked.unique_receive(
                ("STAGING_ENV", "RELEASE_FILE", "StagingSample"),
                smoke.received + 1..rows.len(),
                &mut used,
                |f| f.value().is_ok_and(|v| v["success"] == (case == "stage")),
            )?;
            if let [sample] = samples.as_slice() {
                assert_eq!(sample.arguments, &smoke_args);
                assert!(smoke.received < sample.emitted && sample.result.0 < sample_reply.received);
                assert_eq!(&sample_reply.value()?, sample.result.1);
                assert_eq!(
                    sample.result.1["data"]["deployment"],
                    returned.value()?["data"]["receipt"]
                );
            } else {
                assert_eq!(
                    sample_reply.value()?["error"],
                    "no staging deployment to test"
                );
            }
            if let [issued] = calls.as_slice() {
                assert_eq!(issued.arguments, &args);
                assert!(issued.result.0 < returned.received);
                assert_eq!(&returned.value()?, issued.result.1);
                let checks = &issued.result.1["data"]["checks"];
                for c in &ordered {
                    let key = match c.tool {
                        "run_security_scan" => format!(
                            "scan_{}",
                            c.arguments["component"]
                                .as_str()
                                .ok_or("missing component")?
                        ),
                        "run_db_migration" => "migration".into(),
                        "run_integration_tests" | "run_e2e_tests"
                            if c.result.1["data"]["artifacts"] == images =>
                        {
                            c.tool.into()
                        }
                        _ => continue,
                    };
                    assert!(c.result.0 < issued.emitted);
                    assert!(checks[&key].is_u64());
                    assert_eq!(checks[&key], c.result.1["data"]["receipt"]);
                }
            }
        }
        save(
            &directory.join("checked.json"),
            &json!({"task":"16H","images":images,"developer_first":first,"effects":ordered.len(),"captured_records":execution["captured_records"],"events_sha256":digest(&events)?,"runtime_sha256":artifact["runtime_binary_sha256"],"wash_sha256":digest(module)?,"model_calls":0,"task_qualified":false}),
        )?;
    }
    Ok(())
}
