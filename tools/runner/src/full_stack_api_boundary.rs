//! Exercise API-platform Wasm guests through the ordinary simulator and journal.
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
#[ignore = "requires the 8H preparation executable, build receipt and wash guest"]
async fn platform_schema_builds_with_either_shell_read_order() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(&root)?;
    let wasm = root.join("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let path = |key| std::env::var_os(key).map(PathBuf::from).ok_or(key);
    let runtime = path("CHOREOFIX_MULTI_SERVICE_PLATFORM_WASI_BINARY")?.canonicalize()?;
    let receipt = path("CHOREOFIX_MULTI_SERVICE_PLATFORM_BUILD_RECEIPT")?;
    let editors = ["BACKEND_A", "BACKEND_B", "FRONTEND_DEV"];
    for (order, submissions, read_first) in [
        ("no-edits", &[][..], true),
        ("abc", &[0, 1, 2][..], false),
        ("acb", &[0, 2, 1], true),
        ("bac", &[1, 0, 2], true),
        ("bca", &[1, 2, 0], false),
        ("cab", &[2, 0, 1], false),
        ("cba", &[2, 1, 0], true),
        ("concurrent", &[0, 1, 2], false),
        ("ui-exits-before-edits", &[1, 0, 1], true),
    ] {
        let output = path("CHOREOFIX_EVIDENCE_ROOT")?.join(order);
        fs::create_dir(&output)?;
        let build_receipt = archive_build_receipt(&runtime, &receipt, &output)?;
        let artifact = projection::archive(&runtime, &output, "8H")?;
        save(
            &output.join("case.json"),
            &json!({
                "task":"8H","scope":"schema_builds_and_shared_api","editor_order":order,"schema_read_first":read_first,
                "model_calls":0,"scored_benchmark":false,"build":build_receipt,
                "runtime_binary_sha256":digest(&runtime)?,
                "compiled_projection_sha256":digest(&output.join("projection.json"))?,
                "guest_wasm_sha256":digest(&wasm)?,"harness_binary_sha256":digest(&std::env::current_exe()?)?,
            }),
        )?;
        let trace = Trace::create(&output.join("events.jsonl"))?;
        let scale = if order == "concurrent" { 0.2 } else { 0.01 };
        let (world, _) = oracle::Simulator::new("8H", 0, scale, trace.clone(), &[])?;
        let (guest, exit) = process::guest(&runtime, &wasm, &[], &output, trace, world)?;
        let ((edits, visible), result) = hibana_runtime::race(async {
            async {
                let bad = guest.command("DB_ADMIN", r#"echo '{"component":"service_a_user_mgmt"}' > /service/migrate_schema"#.into()).await?;
                assert!(bad["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{bad}");
                let early = guest.command("BACKEND_A", "dd if=/service/schema iflag=nonblock".into()).await?;
                assert!(early["stdout"].as_str().is_some_and(|s| s.contains("temporarily unavailable") || s.contains("Permission denied")), "{early}");
                let command = |index: usize| {
                    let args = match index {
                        0 => json!({"endpoint":"shared_spec"}),
                        1 => json!({"endpoint":"shared_spec","method":"post"}),
                        _ => json!({"endpoint":"shared_spec","method":" patch "}),
                    };
                    format!("echo '{args}' > /service/define_api && cat /service/define_api")
                };
                let mut edits = Vec::new();
                if order == "ui-exits-before-edits" {
                    assert_eq!(guest.command("FRONTEND_DEV", "exit 0".into()).await?["exit_status"], 0);
                }
                if let Some(&first) = submissions.first() {
                    let bad = guest.command(editors[first], r#"echo '{"endpoint":"  "}' > /service/define_api"#.into()).await?;
                    assert!(bad["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{bad}");
                }
                if order == "concurrent" {
                    let guest = &guest;
                    let replies = async {
                        for index in [0, 1, 2] {
                            async move { guest.command(editors[index], command(index)).await };
                        }
                    }.await?;
                    edits.extend(replies);
                } else {
                    for &index in submissions {
                        edits.push(guest.command(editors[index], command(index)).await?);
                    }
                }
                guest.command("DB_ADMIN", r#"echo '{"migration_name":"shared_db_schema"}' > /service/migrate_schema"#.into()).await?;
                // The admin need not collect its own reply before A can use the schema.
                let read = "cat /service/schema";
                let build = r#"echo '{"component":"service_a_user_mgmt"}' > /service/implement_backend && cat /service/implement_backend"#;
                let commands = if read_first { [read, build, build] } else { [build, build, read] };
                let mut visible = Vec::new();
                for command in commands {
                    let reply = guest.command("BACKEND_A", command.into()).await?;
                    let stdout = reply["stdout"].as_str().ok_or("missing backend stdout")?;
                    let start = stdout.find('{').ok_or_else(|| format!("missing backend data: {stdout}"))?;
                    let value = serde_json::Deserializer::from_str(&stdout[start..]).into_iter::<Value>().next().ok_or("missing result")??;
                    assert_eq!(value["success"], true);
                    visible.push(value["data"].clone());
                }
                let db = guest.command("DB_ADMIN", "cat /service/migrate_schema".into()).await?;
                assert!(db["stdout"].as_str().is_some_and(|s| s.contains("shared_db_schema")), "{db}");
                let exits = ["FRONTEND_DEV", "BACKEND_B", "BACKEND_A", "DB_ADMIN"];
                for agent in &exits[usize::from(order == "ui-exits-before-edits")..] {
                    assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                }
                Ok((edits, visible))
            };
            async { exit.await };
        }, hibana_runtime::host::deadline(Duration::from_secs(90))).await?;
        save(&output.join("result.json"), &result)?;
        assert_eq!(result["runtime_exit_code"], 0);
        assert_eq!(result["backend_errors"], json!([]));
        assert_eq!(result["protocol"]["scope"], "schema_builds_and_shared_api");
        assert_eq!(result["protocol"]["status"], "complete");
        assert_eq!(result["score"]["complete"], false);
        let effects = result["score"]["events"]
            .as_array()
            .ok_or("missing 8H events")?;
        assert_eq!(effects.len(), submissions.len() + 3);
        let (writes, effects) = effects.split_at(submissions.len());
        let mut unmatched: Vec<_> = writes.iter().collect();
        for (index, reply) in submissions.iter().copied().zip(edits) {
            let stdout = reply["stdout"].as_str().ok_or("missing editor output")?;
            let start = stdout
                .find('{')
                .ok_or_else(|| format!("missing edit result: {stdout}"))?;
            let visible = serde_json::Deserializer::from_str(&stdout[start..])
                .into_iter::<Value>()
                .next()
                .ok_or("missing API result")??;
            let position = unmatched
                .iter()
                .position(|e| {
                    e["agent"] == editors[index]
                        && e["result"]["receipt"] == visible["data"]["receipt"]
                })
                .ok_or("missing unique receipt for authored API edit")?;
            let effect = unmatched.remove(position);
            assert_eq!(effect["tool"], "define_api");
            assert_eq!(effect["success"], true);
            assert_eq!(effect["violations"], json!([]));
            assert_eq!(visible["data"], effect["result"]);
            assert_eq!(visible["data"]["method"], ["GET", "POST", "PATCH"][index]);
            assert_eq!(visible["data"]["endpoint"], "shared_spec");
        }
        assert!(unmatched.is_empty());
        if order != "concurrent" {
            for (event, index) in writes.iter().zip(submissions) {
                assert_eq!(event["agent"], editors[*index]);
            }
        }
        for pair in writes.windows(2) {
            assert!(
                pair[0]["completed_at"]
                    .as_f64()
                    .ok_or("gateway completion time")?
                    <= pair[1]["timestamp"].as_f64().ok_or("gateway start time")?,
                "overlapping gateway writes: {pair:?}"
            );
        }
        assert!(effects.iter().all(|e| e["success"] == true));
        assert_eq!(effects[0]["tool"], "migrate_schema");
        for effect in &effects[1..] {
            assert_eq!(effect["tool"], "implement_backend");
            assert_eq!(
                effect["result"]["inputs"]["schema"],
                effects[0]["result"]["receipt"]
            );
        }
        let expected = if read_first { [0, 1, 2] } else { [1, 2, 0] };
        for (reply, index) in visible.iter().zip(expected) {
            assert_eq!(*reply, effects[index]["result"]);
        }
        let events = output.join("events.jsonl");
        let evidence = crate::journal::Evidence::open(&events)?;
        if order == "concurrent" {
            let first_completion = evidence
                .rows
                .iter()
                .position(|row| {
                    row["direction"] == "domain_end" && row["message"]["tool"] == "define_api"
                })
                .ok_or("missing gateway completion")?;
            let roles = &artifact["compiled"]["roles"];
            let mut submitted = std::collections::BTreeSet::new();
            for row in &evidence.rows[..first_completion] {
                let msg = &row["message"];
                if msg["type"] == "protocol_frame"
                    && msg["action"] == "send"
                    && msg["target"] == roles["GATEWAY_OWNER"]
                {
                    let bytes: Vec<u8> = serde_json::from_value(msg["payload"].clone())?;
                    if serde_json::from_slice::<Value>(&bytes)
                        .is_ok_and(|args| args["endpoint"] == "shared_spec")
                    {
                        submitted.insert(msg["source"].as_u64().ok_or("missing writer")?);
                    }
                }
            }
            assert_eq!(
                submitted,
                ["A_FILE", "B_FILE", "UI_FILE"]
                    .into_iter()
                    .map(|name| roles[name].as_u64().expect("projected writer"))
                    .collect()
            );
        }
        let replay = projection::check_dynamic(&artifact, &evidence.rows)?;
        save(
            &output.join("audit.json"),
            &json!({
                "task":"8H","scope":"schema_builds_and_shared_api","editor_order":order,"schema_read_first":read_first,
                "effect_count":writes.len()+effects.len(),"gateway_edits":writes.len(),"model_calls":0,"scored_benchmark":false,
                "events_sha256":digest(&events)?,"guest_wasm_sha256":digest(&wasm)?,
                "harness_binary_sha256":digest(&std::env::current_exe()?)?,"epf":replay
            }),
        )?;
    }
    Ok(())
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the current 8M runtime, build receipt and wash guest"]
async fn actual_wasm_delivers_repair_decisions_and_revalidates() -> Result<()> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(workspace)?;
    let evidence =
        PathBuf::from(std::env::var_os("CHOREOFIX_EVIDENCE_ROOT").ok_or("8M evidence root")?);
    fs::create_dir_all(&evidence)?;
    let output = evidence.join("full-stack-api-wasi");
    fs::create_dir(&output)?;
    let runtime = PathBuf::from(
        std::env::var_os("CHOREOFIX_FULL_STACK_API_WASI_BINARY").ok_or("8M executable")?,
    )
    .canonicalize()?;
    let receipt = PathBuf::from(
        std::env::var_os("CHOREOFIX_FULL_STACK_API_BUILD_RECEIPT").ok_or("8M build receipt")?,
    );
    let wasm = Path::new("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let build = archive_build_receipt(&runtime, &receipt, &output)?;
    projection::archive(&runtime, &output, "8M")?;
    save(
        &output.join("case.json"),
        &json!({"task":"8M","depth":0,"model_calls":0,"scored_benchmark":false,"build":build,
        "runtime_binary_sha256":digest(&runtime)?,"guest_wasm_sha256":digest(wasm)?,
        "compiled_projection_sha256":digest(&output.join("projection.json"))?,
        "harness_binary_sha256":digest(&std::env::current_exe()?)?,
        "harness_source_sha256":digest(Path::new("tools/runner/src/full_stack_api_boundary.rs"))?,
        "audit_source_sha256":digest(Path::new("tools/runner/src/full_stack_api_audit.rs"))?}),
    )?;
    let trace = Trace::create(&output.join("events.jsonl"))?;
    let (world, _) = oracle::Simulator::new(
        "8M",
        0,
        0.05,
        trace.clone(),
        &[
            ("code_review", 0),
            ("run_integration_tests", 0),
            ("run_integration_tests", 1),
            ("run_integration_tests", 2),
        ],
    )?;
    let (guest, finish) = process::guest(&runtime, wasm, &["8M"], &output, trace, world)?;

    let ((), result) = hibana_runtime::race(async {
        async {
            let response = |reply: Value| -> Result<Value> {
                let text = reply["stdout"].as_str().ok_or("missing wash output")?;
                let at = text.find('{').ok_or_else(|| format!("missing result: {reply}"))?;
                Ok(serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>()
                    .next().ok_or("empty wash result")??)
            };
            let migrate = r#"echo '{"migration_name":"feature_schema"}' > /service/migrate_schema; cat /service/migrate_schema"#;
            let implement = r#"echo '{"component":"api_endpoints"}' > /service/implement_backend; cat /service/implement_backend"#;
            let frontend = r#"echo '{"component":"user_interface"}' > /service/implement_frontend; cat /service/implement_frontend"#;
            let integration = r#"echo '{"suite":"full_stack_integration"}' > /service/run_integration_tests; cat /service/run_integration_tests"#;
            let (schema, api) = async {
                async { response(guest.command("DB_ADMIN", migrate.into()).await?) };
                async { response(guest.command("BACKEND_DEV", r#"echo '{"endpoint":"feature_api_spec","method":"POST"}' > /service/define_api; cat /service/define_api"#.into()).await?) };
            }.await?;
            assert_eq!(api["data"]["contract"]["method"], "POST");
            assert_eq!(response(guest.command("BACKEND_DEV", "cat /service/schema".into()).await?)?, schema);
            let rejected = guest.command("BACKEND_DEV", r#"echo '{"reason":" "}' > /service/request_migration"#.into()).await?;
            assert!(rejected["stdout"].as_str().is_some_and(|text| text.contains("Invalid argument")));
            let requested = guest.command("BACKEND_DEV", r#"echo '{"reason":"add the missing relationship"}' > /service/request_migration"#.into()).await?;
            assert_eq!(requested["stdout"], "wash> ");
            let need = response(guest.command("DB_ADMIN", "cat /service/schema_status".into()).await?)?;
            assert_eq!(need, json!({"reason":"add the missing relationship","schema":schema["data"]["revision"],"status":"migration_requested"}));
            let revised = response(guest.command("DB_ADMIN", migrate.into()).await?)?;
            assert_ne!(schema["data"]["revision"], revised["data"]["revision"]);
            assert_eq!(response(guest.command("BACKEND_DEV", "cat /service/schema".into()).await?)?, revised);
            let implementation = response(guest.command("BACKEND_DEV", implement.into()).await?)?;
            assert_eq!(implementation["data"]["inputs"]["schema"], revised["data"]["revision"]);
            assert_eq!(response(guest.command("DB_ADMIN", "cat /service/schema_status".into()).await?)?, implementation);
            let stale = guest.command("BACKEND_DEV", r#"echo '{"reason":"already implemented"}' > /service/request_migration"#.into()).await?;
            assert!(stale["stdout"].as_str().is_some_and(|text| text.contains("Permission denied")));

            let review_backend = r#"echo '{"pr_id":"backend_api"}' > /service/code_review/backend_api; cat /service/code_review/backend_api"#;
            let subject = response(guest.command("REVIEWER", "cat /service/backend_candidate".into()).await?)?;
            let rejected = response(guest.command("REVIEWER", review_backend.into()).await?)?;
            assert_eq!(rejected["data"]["inputs"], subject);
            assert_eq!(rejected["data"]["status"], "changes_requested");
            assert_eq!(response(guest.command("BACKEND_DEV", "cat /service/outcome".into()).await?)?, rejected);
            let revised = response(guest.command("BACKEND_DEV", implement.into()).await?)?;
            assert_ne!(revised["data"]["revision"], implementation["data"]["revision"]);

            let mut candidates = Vec::new();
            for (correction, next) in [("initial", Some("backend")), ("backend", Some("schema")), ("schema", Some("api")), ("api", None)] {
                if correction == "backend" {
                    response(guest.command("BACKEND_DEV", implement.into()).await?)?;
                }
                if correction == "schema" {
                    let new_schema = response(guest.command("DB_ADMIN", migrate.into()).await?)?;
                    assert_eq!(response(guest.command("BACKEND_DEV", "cat /service/schema".into()).await?)?, new_schema);
                    let code = response(guest.command("BACKEND_DEV", implement.into()).await?)?;
                    assert_eq!(code["data"]["inputs"]["schema"], new_schema["data"]["revision"]);
                }
                if correction == "api" {
                    let defined = response(guest.command("BACKEND_DEV", r#"echo '{"endpoint":"feature_api_spec","method":"PUT"}' > /service/define_api; cat /service/define_api"#.into()).await?)?;
                    assert_eq!(defined["data"]["contract"]["method"], "PUT");
                }
                let subject = response(guest.command("REVIEWER", "cat /service/backend_candidate".into()).await?)?;
                let reviewed = response(guest.command("REVIEWER", review_backend.into()).await?)?;
                assert_eq!(reviewed["data"]["inputs"], subject);
                assert_eq!(reviewed["success"], true);
                assert_eq!(response(guest.command("BACKEND_DEV", "cat /service/outcome".into()).await?)?, reviewed);
                if correction != "backend" {
                    assert_eq!(response(guest.command("FRONTEND_DEV", "cat /service/backend".into()).await?)?, reviewed);
                    let implemented = response(guest.command("FRONTEND_DEV", frontend.into()).await?)?;
                    let subject = response(guest.command("REVIEWER", "cat /service/frontend_candidate".into()).await?)?;
                    assert_eq!(subject["code"], implemented["data"]["revision"]);
                    let accepted = response(guest.command("REVIEWER", r#"echo '{"pr_id":"frontend_ui"}' > /service/code_review/frontend_ui; cat /service/code_review/frontend_ui"#.into()).await?)?;
                    assert_eq!(accepted["success"], true);
                    assert_eq!(response(guest.command("FRONTEND_DEV", "cat /service/outcome".into()).await?)?, accepted);
                }
                let candidate = response(guest.command("TESTER", "cat /service/test_candidate".into()).await?)?;
                let tested = response(guest.command("TESTER", integration.into()).await?)?;
                assert_eq!(candidate, tested["data"]["inputs"]);
                candidates.push(candidate);
                assert_eq!(response(guest.command("REVIEWER", "cat /service/outcome".into()).await?)?, tested);
                if let Some(next) = next {
                    assert_eq!(tested["success"], false);
                    let arguments = json!({"component":next});
                    let (db, backend, frontend, decision) = async {
                        async { response(guest.command("DB_ADMIN", "cat /service/outcome".into()).await?) };
                        async { response(guest.command("BACKEND_DEV", "cat /service/outcome".into()).await?) };
                        async { response(guest.command("FRONTEND_DEV", "cat /service/outcome".into()).await?) };
                        async { guest.command("REVIEWER", format!("echo '{}' > /service/repair", arguments)).await };
                    }.await?;
                    assert_eq!(decision["stdout"], "wash> ");
                    for notice in [db, backend, frontend] {
                        assert_eq!(notice, json!({"repair":arguments,"test":tested}));
                    }
                } else {
                    assert_eq!(tested["success"], true);
                    for who in ["DB_ADMIN","BACKEND_DEV","FRONTEND_DEV"] {
                        assert_eq!(response(guest.command(who, "cat /service/outcome".into()).await?)?, tested);
                    }
                }
            }
            assert_ne!(candidates[0]["candidate"]["backend"], candidates[1]["candidate"]["backend"]);
            assert_eq!(candidates[0]["frontend_review"], candidates[1]["frontend_review"]);
            assert_ne!(candidates[1]["candidate"]["schema"], candidates[2]["candidate"]["schema"]);
            assert_eq!(candidates[2]["candidate"]["backend"], candidates[3]["candidate"]["backend"]);
            assert_eq!(candidates[3]["candidate"]["api"]["method"], "PUT");
            for who in ["DB_ADMIN","BACKEND_DEV","FRONTEND_DEV","REVIEWER","TESTER"] {
                assert_eq!(guest.command(who, "exit 0".into()).await?["exit_status"], 0);
            }
            Ok(())
        };
        async { finish.await };
    }, async {
        hibana_runtime::host::sleep(Duration::from_secs(50)).await?;
        Err("8M Wasm mechanism timeout".into())
    }).await?;
    assert_eq!(result["error"], Value::Null);
    save(&output.join("runtime-result.json"), &result)?;
    let (checked, _) = crate::journal::Evidence::open(&output.join("events.jsonl"))?
        .check_receipt_mutations("8M", &output.join("receipt-mutations"))?;
    assert_eq!(checked["status"], "passed");
    assert_eq!(
        checked["early_migration_requests"]
            .as_array()
            .ok_or("early request evidence")?
            .len(),
        1
    );
    save(&output.join("boundary.json"), &checked)?;
    Ok(())
}
