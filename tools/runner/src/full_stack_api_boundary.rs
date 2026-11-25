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

fn file_records(reply: &Value) -> Result<Vec<Value>> {
    let output = reply["stdout"]
        .as_str()
        .ok_or("shell terminal output")?
        .strip_suffix("wash> ")
        .ok_or("unterminated file read")?;
    output
        .lines()
        .map(|line| Ok(serde_json::from_str(line)?))
        .collect()
}

fn review_sources_closed(rows: &[Value]) -> bool {
    ["service_a", "service_b", "frontend_dev"]
        .iter()
        .all(|service| {
            rows.iter()
                .filter(|row| row["status"] == "reviews_closed" && row["service"] == *service)
                .count()
                == 1
        })
}

async fn read_publication(
    guest: &process::Guest,
    reader: &str,
    file: &str,
    expected: &Value,
) -> Result<Value> {
    loop {
        let rows = file_records(&guest.command(reader, format!("cat {file}")).await?)?;
        let mut matching = rows.into_iter().filter(|row| row == expected);
        if let Some(value) = matching.next() {
            assert!(
                matching.next().is_none(),
                "duplicate receipt in {file}: {value}"
            );
            return Ok(value);
        }
        hibana_runtime::host::sleep(Duration::from_millis(10)).await?;
    }
}

async fn read_closed_publications(
    guest: &process::Guest,
    file: &str,
    seals: &[Value],
) -> Result<Vec<Value>> {
    loop {
        let rows = file_records(&guest.command("REVIEWER", format!("cat {file}")).await?)?;
        if seals.iter().all(|end| rows.contains(end)) {
            for end in seals {
                assert_eq!(rows.iter().filter(|row| *row == end).count(), 1, "{end}");
            }
            return Ok(rows);
        }
        hibana_runtime::host::sleep(Duration::from_millis(10)).await?;
    }
}

#[hibana_runtime::main]
#[test]
#[ignore = "requires the 8H preparation executable, build receipt and wash guest"]
async fn platform_reviewer_reads_builds_and_api_edits_in_either_order() -> Result<()> {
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
        ("candidate-closes-before-other-editors", &[][..], true),
        ("no-edits", &[][..], true),
        ("abc", &[0, 1, 2][..], false),
        ("acb", &[0, 2, 1], true),
        ("bac", &[1, 0, 2], true),
        ("bca", &[1, 2, 0], false),
        ("cab", &[2, 0, 1], false),
        ("cba", &[2, 1, 0], true),
        ("concurrent", &[0, 1, 2], false),
        ("ui-exits-before-edits", &[1, 0, 1], true),
        ("edit-between-builds", &[0, 1, 0], true),
    ] {
        let output = path("CHOREOFIX_EVIDENCE_ROOT")?.join(order);
        fs::create_dir(&output)?;
        let build_receipt = archive_build_receipt(&runtime, &receipt, &output)?;
        let artifact = projection::archive(&runtime, &output, "8H")?;
        save(
            &output.join("case.json"),
            &json!({
                "task":"8H","scope":"review_inputs","editor_order":order,"schema_read_first":read_first,
                "model_calls":0,"scored_benchmark":false,"build":build_receipt,
                "runtime_binary_sha256":digest(&runtime)?,
                "compiled_projection_sha256":digest(&output.join("projection.json"))?,
                "guest_wasm_sha256":digest(&wasm)?,"harness_binary_sha256":digest(&std::env::current_exe()?)?,
            }),
        )?;
        let trace = Trace::create(&output.join("events.jsonl"))?;
        let scale = if order == "concurrent" { 0.2 } else { 0.01 };
        let (world, _) = oracle::Simulator::new("8H", 0, scale, trace.clone(), &[])?;
        let (guest, exit) = process::guest((&runtime, &output), &wasm, &[], &output, trace, world)?;
        let (((edits, visible), submissions_seen), result) = hibana_runtime::race(async {
            async {
        for file in ["/service/candidates", "/service/api_edits"] {
            assert!(
                file_records(&guest.command("REVIEWER", format!("cat {file}")).await?)?.is_empty()
            );
        }
                async {
            async {
                let bad = guest.command("DB_ADMIN", r#"echo '{"component":"service_a_user_mgmt"}' > /service/migrate_schema"#.into()).await?;
                assert!(bad["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{bad}");
                let early = guest.command("BACKEND_A", "dd if=/service/schema iflag=nonblock".into()).await?;
                assert!(early["stdout"].as_str().is_some_and(|s| s.contains("temporarily unavailable") || s.contains("Permission denied")), "{early}");
                let command = |index: usize, submission: usize| {
                    let args = if order == "edit-between-builds" {
                        json!({"endpoint":"service_a_api", "method": if submission == 0 { "GET" } else { "POST" }})
                    } else {
                        match index {
                            0 => json!({"endpoint":"shared_spec"}),
                            1 => json!({"endpoint":"shared_spec","method":"post"}),
                            _ => json!({"endpoint":"shared_spec","method":" patch "}),
                        }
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
                            async move { guest.command(editors[index], command(index, index)).await };
                        }
                    }.await?;
                    edits.extend(replies);
                } else {
                    for (step, &index) in submissions.iter().enumerate() {
                        if order == "edit-between-builds" && step > 0 { break; }
                        edits.push(guest.command(editors[index], command(index, step)).await?);
                    }
                }
                guest.command("DB_ADMIN", r#"echo '{"migration_name":"shared_db_schema"}' > /service/migrate_schema"#.into()).await?;
                // The admin need not collect its own reply before A can use the schema.
                let read = "cat /service/schema";
                let build = r#"echo '{"component":"service_a_user_mgmt"}' > /service/implement_backend && cat /service/implement_backend"#;
                let commands = if read_first { [read, build, build] } else { [build, build, read] };
                let mut visible = Vec::new();
                for (step, shell) in commands.into_iter().enumerate() {
                    let reply = guest.command("BACKEND_A", shell.into()).await?;
                    let value = process::response(&reply)?;
                    assert_eq!(value["success"], true);
                    visible.push(value["data"].clone());
                    if order == "edit-between-builds" && step == 1 {
                        for (step, &index) in submissions.iter().enumerate().skip(1) {
                            edits.push(guest.command(editors[index], command(index, step)).await?);
                        }
                    }
                }
                let db = guest.command("DB_ADMIN", "cat /service/migrate_schema".into()).await?;
                assert!(db["stdout"].as_str().is_some_and(|s| s.contains("shared_db_schema")), "{db}");
                let exits: &[&str] = match order {
                    "candidate-closes-before-other-editors" => &["BACKEND_A", "DB_ADMIN"],
                    "ui-exits-before-edits" => &["BACKEND_B", "BACKEND_A", "DB_ADMIN"],
                    _ => &["FRONTEND_DEV", "BACKEND_B", "BACKEND_A", "DB_ADMIN"],
                };
                for agent in exits {
                    assert_eq!(guest.command(agent, "exit 0".into()).await?["exit_status"], 0);
                }
                Ok((edits, visible))
            };
            async {
                let candidate_file = "/service/candidates";
                let edits_file = "/service/api_edits";
                let keys = if read_first && order != "candidate-closes-before-other-editors" {
                    [edits_file, candidate_file]
                } else {
                    [candidate_file, edits_file]
                };
                let mut submissions_seen = Vec::new();
                for file in keys {
                    let seals = if file == edits_file {
                        vec![json!({"status":"edits_closed"})]
                    } else {
                        ["service_a","service_b","frontend_dev"].map(|service| json!({"service":service,"status":"builds_closed"})).to_vec()
                    };
                    if order == "candidate-closes-before-other-editors" && file == candidate_file {
                        let before = read_closed_publications(&guest, file, &seals[..1]).await?;
                        assert!(seals[1..].iter().all(|end| !before.contains(end)));
                        assert_eq!(before.iter().filter(|row| row["success"] == true).count(), 2);
                        assert_eq!(file_records(&guest.command("REVIEWER", format!("cat {file}")).await?)?, before);
                        for editor in ["BACKEND_B", "FRONTEND_DEV"] {
                            assert_eq!(guest.command(editor, "exit 0".into()).await?["exit_status"], 0);
                        }
                    }
                    let rows = read_closed_publications(&guest, file, &seals).await?;
                    assert_eq!(file_records(&guest.command("REVIEWER", format!("cat {file}")).await?)?, rows);
                    for row in rows.into_iter().filter(|row| !seals.contains(row)) {
                        assert_eq!(row["success"], true);
                        submissions_seen.push((file, row["data"].clone()));
                    }
                }
                assert_eq!(guest.command("REVIEWER", "exit 0".into()).await?["exit_status"], 0);
                let records = loop {
                    let reply = guest.command("TESTER", "cat /service/reviews".into()).await?;
                    let rows = file_records(&reply)?;
                    if review_sources_closed(&rows) { break rows; }
                };
                assert_eq!(records.len(), 3, "closing without reviews published a review result");
                assert_eq!(guest.command("TESTER", "exit 0".into()).await?["exit_status"], 0);
                if order == "no-edits" {
                    for service in ["frontend_dev", "service_b", "service_a"] {
                        let eof = guest.command("DEV_OPS", format!("cat /service/test_result/{service} && echo end")).await?;
                        assert_eq!(eof["stdout"].as_str().map(str::trim), Some("end\nwash>"), "{eof}");
                    }
                }
                assert_eq!(guest.command("DEV_OPS", "exit 0".into()).await?["exit_status"], 0);
                Ok(submissions_seen)
            };
                }.await
            };
            async { exit.await };
        }, hibana_runtime::host::deadline(Duration::from_secs(90))).await?;
        save(&output.join("result.json"), &result)?;
        assert_eq!(result["runtime_exit_code"], 0);
        assert_eq!(result["backend_errors"], json!([]));
        assert_eq!(result["protocol"]["scope"], "platform_releases");
        assert_eq!(result["protocol"]["status"], "complete");
        assert_eq!(result["score"]["complete"], false);
        let effects = result["score"]["events"]
            .as_array()
            .ok_or("missing 8H events")?;
        assert_eq!(effects.len(), submissions.len() + 3);
        let (writes, effects): (Vec<_>, Vec<_>) =
            effects.iter().partition(|e| e["tool"] == "define_api");
        if order == "edit-between-builds" {
            let first_build = effects[1]["result"]["receipt"]
                .as_u64()
                .expect("first build receipt");
            let second_build = effects[2]["result"]["receipt"]
                .as_u64()
                .expect("second build receipt");
            assert!(writes[0]["result"]["receipt"].as_u64().unwrap() < first_build);
            assert!(writes[1..].iter().all(|e| {
                (first_build + 1..second_build).contains(&e["result"]["receipt"].as_u64().unwrap())
            }));
        }
        let mut unmatched: Vec<_> = writes.iter().collect();
        for (step, (index, reply)) in submissions.iter().copied().zip(edits).enumerate() {
            let visible = process::response(&reply)?;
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
            let (endpoint, method) = if order == "edit-between-builds" {
                ("service_a_api", if step == 0 { "GET" } else { "POST" })
            } else {
                ("shared_spec", ["GET", "POST", "PATCH"][index])
            };
            assert_eq!(visible["data"]["method"], method);
            assert_eq!(visible["data"]["endpoint"], endpoint);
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
        for (path, expected) in [
            ("/service/api_edits", writes.as_slice()),
            ("/service/candidates", &effects[1..]),
        ] {
            let actual: Vec<_> = submissions_seen
                .iter()
                .filter(|(p, _)| *p == path)
                .map(|(_, v)| v)
                .collect();
            let expected: Vec<_> = expected.iter().map(|event| &event["result"]).collect();
            assert_eq!(actual, expected, "reviewer read {path}");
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
                "task":"8H","scope":"review_inputs","editor_order":order,"schema_read_first":read_first,
                "effect_count":writes.len()+effects.len(),"gateway_edits":writes.len(),"reviewer_deliveries":submissions_seen,"model_calls":0,"scored_benchmark":false,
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
    let (guest, finish) =
        process::guest((&runtime, &output), wasm, &["8M"], &output, trace, world)?;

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

#[hibana_runtime::main]
#[test]
#[ignore = "requires the 8H executable, its source receipt and wash"]
async fn platform_reviews_the_observed_service_a_revision() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    std::env::set_current_dir(&root)?;
    let wasm = root.join("vendor/hibana-wash/target/wasm32-wasip1/release/hibana-wash.wasm");
    let runtime = PathBuf::from(std::env::var(
        "CHOREOFIX_MULTI_SERVICE_PLATFORM_WASI_BINARY",
    )?);
    let receipt = PathBuf::from(std::env::var(
        "CHOREOFIX_MULTI_SERVICE_PLATFORM_BUILD_RECEIPT",
    )?);
    for case in [
        "dependent-review-rework",
        "register-before-edit",
        "review-while-editing",
        "review-rejected",
        "edit-during-test",
        "repair-failed-test",
        "rollback-before-repair",
        "rollback-after-repair",
        "edit-during-staging",
    ] {
        let reject_first = case == "review-rejected";
        let fail_test = case == "repair-failed-test";
        let fail_stage = case.starts_with("rollback-");
        let edit_in_stage = case == "edit-during-staging";
        let reject_b = case == "dependent-review-rework";
        let register_get = reject_b || case == "register-before-edit";
        let output = PathBuf::from(std::env::var("CHOREOFIX_EVIDENCE_ROOT")?).join(case);
        fs::create_dir(&output)?;
        let build = archive_build_receipt(&runtime, &receipt, &output)?;
        let artifact = projection::archive(&runtime, &output, "8H")?;
        let delays = json!({
            "code_review":[35.,35.],"run_integration_tests":[35.,35.],"migrate_schema":[1.,1.],
            "implement_backend":[1.,1.],"define_api":[1.,1.],"deploy_service":[35.,35.],"rollback_service":[1.,1.],
            "register_service":[1.,1.],"implement_frontend":[1.,1.]
        });
        let trial = json!({"task":"8H","case":case,"fail_first_test":fail_test,"fail_first_stage":fail_stage,"reject_first":reject_first,"reject_first_b_review":reject_b,"reject_first_frontend_review":case=="register-before-edit","fail_first_frontend_test":case=="register-before-edit","fail_first_frontend_deployment":case=="register-before-edit","delay_scale":0.02,"delays":delays,
            "model_calls":0,"scored_benchmark":false,
            "runtime_binary_sha256":digest(&runtime)?,"build":build,
            "guest_wasm_sha256":digest(&wasm)?,"compiled_projection_sha256":digest(&output.join("projection.json"))?,
            "harness_binary_sha256":digest(&std::env::current_exe()?)?});
        save(&output.join("case.json"), &trial)?;
        let trace = Trace::create(&output.join("events.jsonl"))?;
        let failures = if reject_b {
            &[
                ("code_review", 1),
                ("run_integration_tests", 1),
                ("deploy_service", 1),
            ][..]
        } else if case == "register-before-edit" {
            &[
                ("code_review", 2),
                ("run_integration_tests", 3),
                ("deploy_service", 4),
            ][..]
        } else if reject_first {
            &[("code_review", 0)][..]
        } else if fail_test {
            &[("run_integration_tests", 0)][..]
        } else if fail_stage {
            &[("deploy_service", 0)][..]
        } else {
            &[][..]
        };
        let (world, _) = oracle::Simulator::new("8H", 0, 0.02, trace.clone(), failures)?;
        // This scripted case holds the first review open long enough to exercise a genuine overlapping edit.
        world.set_test_delays(delays).await?;
        let (guest, exits) = process::guest(
            (&runtime, &output),
            &wasm,
            &[],
            &output,
            trace,
            world.clone(),
        )?;
        let ((first, second, conflict, stale, tested, deployments, rolled_back, registered, dependent_builds, b_reviews, b_tests, b_stages, b_registrations, b_rollback, ui_builds, ui_reviews, ui_tests, ui_stages, ui_rollback, ui_registration), result) = hibana_runtime::race(async {
            async {
                let path = "/service/code_review/service_a";
                let review = |args: &Value| format!("echo '{args}' > {path} && cat {path}");
                let review_b = |args: &Value| format!("echo '{args}' > /service/code_review/service_b && cat /service/code_review/service_b");
                let b_edit = |method: &str| format!(r#"echo '{{"endpoint":"service_b_api","method":"{method}"}}' > /service/define_api && cat /service/define_api"#);
                let b_pr = json!({"pr_id":"service_b"});
                let mut b_reviews = Vec::new();
                let mut b_tests = Vec::new();
                let mut b_stages = Vec::new();
                let mut b_registrations = Vec::new();
                let mut b_rollback = None;
                let mut ui_builds = Vec::new();
                let mut ui_reviews = Vec::new();
                let mut ui_tests = Vec::new();
                let mut ui_stages = Vec::new();
                let mut ui_rollback = None;
                let mut ui_registration = None;
                let deploy_ui = r#"echo '{"service":"frontend_dev","environment":"STAGING_ENV"}' > /service/deploy_service/frontend_dev && cat /service/deploy_service/frontend_dev"#;
                let rollback_ui = r#"echo '{"service":"frontend_dev"}' > /service/rollback_service/frontend_dev && cat /service/rollback_service/frontend_dev"#;
                let register_ui = r#"echo '{"service_name":"frontend_dev"}' > /service/register_service/frontend_dev && cat /service/register_service/frontend_dev"#;
                let ui_suite = json!({"suite":"full_platform_integration"});
                let test_ui = |args:&Value| format!("echo '{args}' > /service/run_integration_tests/frontend_dev && cat /service/run_integration_tests/frontend_dev");
                let ui_build = r#"echo '{"component":"platform_ui"}' > /service/implement_frontend && cat /service/implement_frontend"#;
                let ui_pr = json!({"pr_id":"frontend_dev"});
                let ui_review = |args:&Value|format!("echo '{args}' > /service/code_review/frontend_dev && cat /service/code_review/frontend_dev");
                let deploy_b = r#"echo '{"service":"service_b","environment":"STAGING_ENV"}' > /service/deploy_service/service_b && cat /service/deploy_service/service_b"#;
                let rollback_b = r#"echo '{"service":"service_b"}' > /service/rollback_service/service_b && cat /service/rollback_service/service_b"#;
                let register_b = r#"echo '{"service_name":"service_b"}' > /service/register_service/service_b && cat /service/register_service/service_b"#;
                if register_get {
                    let wrong_target=guest.command("DEV_OPS",r#"echo '{"service":"service_b"}' > /service/deploy_service/frontend_dev"#.into()).await?;
                    assert!(wrong_target["stdout"].as_str().is_some_and(|s|s.contains("Invalid argument")));
                    assert_eq!(process::response(&guest.command("DEV_OPS",deploy_ui.into()).await?)?["status"],"unvalidated");
                    assert_eq!(process::response(&guest.command("DEV_OPS",register_ui.into()).await?)?["status"],"no_validated_deployment");
                    let wrong_suite=guest.command("TESTER",r#"echo '{"suite":"service_b_integration"}' > /service/run_integration_tests/frontend_dev"#.into()).await?;
                    assert!(wrong_suite["stdout"].as_str().is_some_and(|out|out.contains("Invalid argument")));
                    assert_eq!(process::response(&guest.command("TESTER",test_ui(&ui_suite)).await?)?["status"],"unavailable_inputs");
                    let wrong = guest.command("FRONTEND_DEV", r#"echo '{"component":"service_b_order_proc"}' > /service/implement_frontend"#.into()).await?;
                    assert!(wrong["stdout"].as_str().is_some_and(|s|s.contains("Invalid argument")));
                    assert_eq!(process::response(&guest.command("FRONTEND_DEV",ui_build.into()).await?)?["status"],"services_not_registered");
                    let wrong = guest.command("DEV_OPS",r#"echo '{"service_name":"service_a"}' > /service/register_service/service_b"#.into()).await?;
                    assert!(wrong["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")));
                    assert_eq!(process::response(&guest.command("DEV_OPS",deploy_b.into()).await?)?["status"], "unvalidated");
                    assert_eq!(process::response(&guest.command("DEV_OPS",rollback_b.into()).await?)?["status"], "no_failed_deployment");
                    assert_eq!(process::response(&guest.command("DEV_OPS",register_b.into()).await?)?["status"], "no_validated_deployment");
                }
                let b_suite = json!({"suite":"service_b_integration"});
                let test_b = |args: &Value| format!("echo '{args}' > /service/run_integration_tests/service_b && cat /service/run_integration_tests/service_b");
                let wrong_suite = guest.command("TESTER",test_b(&json!({"suite":"service_a_integration"}))).await?;
                assert!(wrong_suite["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")));
                let early_b_test = process::response(&guest.command("TESTER",test_b(&b_suite)).await?)?;
                assert_eq!(early_b_test["status"], "unavailable_inputs");
                if reject_b {
                    for reader in ["DEV_OPS", "FRONTEND_DEV", "BACKEND_B", "BACKEND_A"] {
                        let notice = guest.command(reader, "cat /service/test_result/service_b && echo end".into()).await?;
                        assert_eq!(notice["stdout"].as_str().map(str::trim), Some("end\nwash>"), "{notice}");
                    }
                }
                let current = json!({"pr_id":"service_a"});
                let suite = json!({"suite":"service_a_integration"});
                let deploy = r#"echo '{"service":"service_a","environment":"STAGING_ENV"}' > /service/deploy_service/service_a && cat /service/deploy_service/service_a"#;
                let rollback = r#"echo '{"service":"service_a"}' > /service/rollback_service/service_a && cat /service/rollback_service/service_a"#;
                let register = r#"echo '{"service_name":"service_a"}' > /service/register_service/service_a && cat /service/register_service/service_a"#;
                let build_b = r#"echo '{"component":"service_b_order_proc"}' > /service/implement_backend && cat /service/implement_backend"#;
                let mut dependent_builds = Vec::new();
                let invalid_b = guest.command("BACKEND_B", r#"echo '{"component":"service_a_user_mgmt"}' > /service/implement_backend"#.into()).await?;
                assert!(invalid_b["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")));
                let early_b = process::response(&guest.command("BACKEND_B",build_b.into()).await?)?;
                assert_eq!(early_b["status"], "service_a_not_registered");
                let wrong = guest.command("DEV_OPS",r#"echo '{"service_name":"service_b"}' > /service/register_service/service_a"#.into()).await?;
                assert!(wrong["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")));
                assert_eq!(process::response(&guest.command("DEV_OPS",register.into()).await?)?["status"],"no_validated_deployment");
                let mut deployments = Vec::new();
                let mut registrations = Vec::new();
                let mut rolled_back = None;
                let invalid = guest.command("DEV_OPS",r#"echo '{"service":"service_a","environment":"production"}' > /service/deploy_service/service_a"#.into()).await?;
                assert!(invalid["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")));
                assert_eq!(process::response(&guest.command("DEV_OPS", deploy.into()).await?)?["status"],"unvalidated");
                assert_eq!(process::response(&guest.command("DEV_OPS", rollback.into()).await?)?["status"],"no_failed_deployment");
                let verdict_file = "cat /service/reviews";
                let mut delivered_a = 0;
                let mut next_a = |reply: &Value| -> Result<Value> {
                    let reviews = file_records(reply)?;
                    let next = reviews.into_iter().filter(|row| {
                        row["data"]["service"] == "service_a" || row["service"] == "service_a"
                    }).nth(delivered_a).ok_or("missing delivered review of service A")?;
                    delivered_a += 1;
                    Ok(next)
                };
                let run = |args: &Value| format!("echo '{args}' > /service/run_integration_tests/service_a && cat /service/run_integration_tests/service_a");
                let bad_suite = guest.command("TESTER", run(&json!({"suite":"wrong"}))).await?;
                assert!(bad_suite["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")));
                let early_test = process::response(&guest.command("TESTER", run(&suite)).await?)?;
                assert_eq!(early_test["status"], "unavailable_inputs");
                let mut tested = Vec::new();
                let bad = guest.command("REVIEWER", review(&json!({"pr_id":"service_b"}))).await?;
                assert!(bad["stdout"].as_str().is_some_and(|s| s.contains("Invalid argument")), "{bad}");
                assert!(file_records(&guest.command("TESTER", verdict_file.into()).await?)?.is_empty());
                let wrong_target = guest.command("REVIEWER",review_b(&current)).await?;
                assert!(wrong_target["stdout"].as_str().is_some_and(|s|s.contains("Invalid argument")));
                let early_b_review = process::response(&guest.command("REVIEWER",review_b(&b_pr)).await?)?;
                assert_eq!(early_b_review["status"],"unavailable_inputs");
                for (author, service) in [("BACKEND_A","service_a"),("BACKEND_B","service_b"),("FRONTEND_DEV","frontend_dev")] {
                    let read = guest.command(author, format!("cat /service/review_result/{service}")).await?;
                    assert!(file_records(&read)?.is_empty(), "{read}");
                }
                assert_eq!(file_records(&guest.command("TESTER", verdict_file.into()).await?)?, [early_b_review]);
                if register_get {
                    let ui = process::response(&guest.command("REVIEWER",ui_review(&ui_pr)).await?)?;
                    assert_eq!(ui["status"], "unavailable_inputs");
                    assert_eq!(file_records(&guest.command("TESTER", verdict_file.into()).await?)?.last(), Some(&ui));
                }
                let early = process::response(&guest.command("REVIEWER", review(&current)).await?)?;
                assert_eq!(early["status"], "unavailable_inputs", "{early}");
                assert_eq!(next_a(&guest.command("TESTER", verdict_file.into()).await?)?, early);
                assert!(world.observed_events().await?.is_empty());
                let migration = process::response(&guest.command("DB_ADMIN", r#"echo '{"migration_name":"shared_db_schema"}' > /service/migrate_schema && cat /service/migrate_schema"#.into()).await?)?;
                if register_get {
                    for reader in ["FRONTEND_DEV", "BACKEND_B"] {
                        let notice = guest.command(reader, "cat /service/schema".into()).await?;
                        assert_eq!(process::response(&notice)?, migration);
                    }
                }
                let build = r#"echo '{"component":"service_a_user_mgmt"}' > /service/implement_backend && cat /service/implement_backend"#;
                let edit = |method| format!(r#"echo '{{"endpoint":"service_a_api","method":"{method}"}}' > /service/define_api && cat /service/define_api"#);
                let original = process::response(&guest.command("BACKEND_A", build.into()).await?)?;
                let candidate = read_publication(&guest, "REVIEWER", "/service/candidates", &original).await?;
                assert_eq!(candidate, original);
                let no_api = process::response(&guest.command("REVIEWER", review(&current)).await?)?;
                assert_eq!(no_api["status"], "unavailable_inputs");
                assert_eq!(next_a(&guest.command("TESTER", verdict_file.into()).await?)?, no_api);
                let get = process::response(&guest.command("BACKEND_A", edit("GET")).await?)?;
                let actual = read_publication(&guest, "REVIEWER", "/service/api_edits", &get).await?;
                assert_eq!(actual, get);
                if register_get {
                    let definition = process::response(&guest.command("BACKEND_B",b_edit("PUT")).await?)?;
                    let observed = read_publication(&guest, "REVIEWER", "/service/api_edits", &definition).await?;
                    assert_eq!(observed,definition);
                }
                let selected = json!({"pr_id":"service_a","subject":{"build":candidate["data"]["receipt"],
                    "api":{"endpoint":actual["data"]["endpoint"],"method":actual["data"]["method"]}}});
                if reject_first {
                    let preliminary = process::response(&guest.command("TESTER",run(&suite)).await?)?;
                    assert_eq!(preliminary["success"], true);
                    assert_eq!(preliminary["data"]["subject"], selected["subject"]);
                    assert_eq!(preliminary["data"].get("review"), Some(&Value::Null));
                    tested.push(preliminary);
                    assert_eq!(process::response(&guest.command("DEV_OPS", deploy.into()).await?)?["status"],"unvalidated");
                }
                let first = if reject_first {
                    let first = process::response(&guest.command("REVIEWER", review(&selected)).await?)?;
                    assert_eq!(first["data"]["status"], "changes_requested", "{first}");
                    read_publication(&guest, "BACKEND_A", "/service/review_result/service_a", &first).await?;
                    let repeated = process::response(&guest.command("REVIEWER",review(&selected)).await?)?;
                    assert_eq!(repeated["status"], "rework_required");
                    guest.command("BACKEND_B", edit("POST")).await?;
                    first
                } else if case == "review-while-editing" {
                    let (reviewed, exploratory, _) = async {
                        async { guest.command("REVIEWER", review(&selected)).await };
                        async {
                            loop {
                                if world.observed_events().await?.iter().any(|e| e["tool"] == "code_review") { break; }
                                hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
                            }
                            guest.command("TESTER", run(&suite)).await
                        };
                        async {
                            loop {
                                if world.observed_events().await?.iter().any(|e| e["tool"] == "run_integration_tests") { break; }
                                hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
                            }
                            guest.command("BACKEND_B", edit("POST")).await
                        };
                    }.await?;
                    let exploratory = process::response(&exploratory)?;
                    assert_eq!(exploratory["success"], true);
                    assert_eq!(exploratory["data"]["subject"], selected["subject"]);
                    assert_eq!(exploratory["data"].get("review"), Some(&Value::Null));
                    tested.push(exploratory);
                    process::response(&reviewed)?
                } else {
                    process::response(&guest.command("REVIEWER", review(&selected)).await?)?
                };
                let seen = next_a(&guest.command("TESTER", verdict_file.into()).await?)?;
                assert_eq!(seen, first);
                if reject_first {
                    let repeated = next_a(&guest.command("TESTER", verdict_file.into()).await?)?;
                    assert_eq!(repeated["status"], "rework_required");
                }
                if case == "edit-during-test" || fail_test {
                    let pinned = json!({"suite":"service_a_integration","review":seen["data"]["receipt"]});
                    let checked = if fail_test {
                        let checked = process::response(&guest.command("TESTER",run(&pinned)).await?)?;
                        let repeated = process::response(&guest.command("TESTER",run(&pinned)).await?)?;
                        assert_eq!(repeated["status"], "rework_required");
                        guest.command("BACKEND_B", edit("POST")).await?;
                        checked
                    } else {
                        let (checked, _) = async {
                            async { guest.command("TESTER",run(&pinned)).await };
                            async {
                                loop {
                                    if world.observed_events().await?.iter().any(|e| e["tool"] == "run_integration_tests") { break; }
                                    hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
                                }
                                guest.command("BACKEND_B",edit("POST")).await
                            };
                        }.await?;
                        process::response(&checked)?
                    };
                    assert_eq!(checked["success"], !fail_test);
                    assert_eq!(checked["data"]["review"], seen["data"]["receipt"]);
                    assert_eq!(checked["data"]["subject"], seen["data"]["subject"]);
                    tested.push(checked);
                }
                if fail_stage || edit_in_stage || register_get {
                    let checked = process::response(&guest.command("TESTER", run(&suite)).await?)?;
                    assert_eq!(checked["data"]["review"], first["data"]["receipt"]);
                    let staged = if edit_in_stage {
                        let (staged, _) = async {
                            async { guest.command("DEV_OPS",deploy.into()).await };
                            async {
                                loop {
                                    if world.observed_events().await?.iter().any(|e| e["tool"]=="deploy_service") { break; }
                                    hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
                                }
                                guest.command("BACKEND_B",edit("POST")).await
                            };
                        }.await?;
                        process::response(&staged)?
                    } else if register_get {
                        let staged = process::response(&guest.command("DEV_OPS", deploy.into()).await?)?;
                        let too_soon = process::response(&guest.command("BACKEND_B",build_b.into()).await?)?;
                        assert_eq!(too_soon["status"], "service_a_not_registered");
                        let installed = process::response(&guest.command("DEV_OPS", register.into()).await?)?;
                        assert_eq!(installed["success"], true);
                        assert_eq!(installed["data"]["deployment"],staged["data"]["receipt"]);
                        assert_eq!(installed["data"]["validated_test"],checked["data"]["receipt"]);
                        assert_eq!(installed["data"]["subject"],selected["subject"]);
                        let built = process::response(&guest.command("BACKEND_B",build_b.into()).await?)?;
                    read_publication(&guest, "REVIEWER", "/service/candidates", &built).await?;
                        assert_eq!(built["data"]["inputs"],json!({"schema":original["data"]["inputs"]["schema"],
                            "releases":{"service_a":installed["data"]["deployment"]}}));
                        let target = json!({"pr_id":"service_b","subject":{"build":built["data"]["receipt"],
                            "api":{"endpoint":"service_b_api","method":"PUT"}}});
                        if reject_b {
                            let denied = process::response(&guest.command("REVIEWER", review_b(&target)).await?)?;
                            assert_eq!(denied["data"]["status"],"changes_requested");
                            read_publication(&guest, "BACKEND_B", "/service/review_result/service_b", &denied).await?;
                            assert_eq!(denied["data"]["subject"],target["subject"]);
                            assert!(file_records(&guest.command("TESTER", verdict_file.into()).await?)?.contains(&denied));
                            b_reviews.push(denied);
                            let failed = process::response(&guest.command("TESTER",test_b(&b_suite)).await?)?;
                            for reader in ["FRONTEND_DEV", "BACKEND_A", "DEV_OPS", "BACKEND_B"] {
                                let notice = guest.command(reader, "cat /service/test_result/service_b".into()).await?;
                                assert_eq!(process::response(&notice)?, failed);
                            }
                            assert_eq!(failed["data"]["subject"], target["subject"]);
                            assert_eq!(failed["data"]["status"],"tests_failed");
                            assert!(failed["data"]["review"].is_null());
                            b_tests.push(failed);
                            assert_eq!(process::response(&guest.command("TESTER",test_b(&b_suite)).await?)?["status"], "rework_required");
                            let unchanged = process::response(&guest.command("REVIEWER",review_b(&target)).await?)?;
                            assert_eq!(unchanged["status"],"rework_required");
                            let repair = process::response(&guest.command("BACKEND_B",b_edit("PATCH")).await?)?;
                            read_publication(&guest, "REVIEWER", "/service/api_edits", &repair).await?;
                            let repaired = process::response(&guest.command("REVIEWER",review_b(&b_pr)).await?)?;
                            assert_eq!(repaired["success"],true);
                            assert_eq!(repaired["data"]["subject"]["api"]["method"],"PATCH");
                            b_reviews.push(repaired);
                        } else {
                            let (accepted, exploratory, edited) = async {
                                async { guest.command("REVIEWER",review_b(&target)).await };
                                async {
                                    loop {
                                        if world.observed_events().await?.iter().any(|e| e["tool"]=="code_review" && e["args"]["pr_id"]=="service_b") {break;}
                                        hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
                                    }
                                    guest.command("TESTER",test_b(&b_suite)).await
                                };
                                async {
                                    loop {
                                        if world.observed_events().await?.iter().any(|e| e["args"]["suite"]=="service_b_integration") {break;}
                                        hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
                                    }
                                    guest.command("FRONTEND_DEV",b_edit("DELETE")).await
                                };
                            }.await?;
                            let exploratory = process::response(&exploratory)?;
                            assert!(exploratory["data"]["review"].is_null());
                            assert_eq!(exploratory["data"]["subject"],target["subject"]);
                            assert_eq!(exploratory["success"],true);
                            b_tests.push(exploratory);
                            let accepted = process::response(&accepted)?;
                            assert_eq!(accepted["success"],true);
                            assert_eq!(accepted["data"]["subject"],target["subject"]);
                            assert!(file_records(&guest.command("TESTER", verdict_file.into()).await?)?.contains(&accepted));
                            b_reviews.push(accepted);
                            read_publication(&guest, "REVIEWER", "/service/api_edits", &process::response(&edited)?).await?;
                            let conflicting = process::response(&guest.command("REVIEWER",review_b(&b_pr)).await?)?;
                            assert_eq!(conflicting["status"],"unavailable_inputs");
                            let repair = process::response(&guest.command("FRONTEND_DEV",b_edit("PUT")).await?)?;
                            read_publication(&guest, "REVIEWER", "/service/api_edits", &repair).await?;
                        }
                        assert_eq!(process::response(&guest.command("DEV_OPS",deploy_b.into()).await?)?["status"], "unvalidated");
                        let approved = &b_reviews.last().unwrap()["data"];
                        let checked = process::response(&guest.command("TESTER",test_b(&json!({"suite":"service_b_integration","review":approved["receipt"]}))).await?)?;
                        assert_eq!(checked["success"],true);
                        assert_eq!(checked["data"]["subject"], approved["subject"]);
                        assert_eq!(checked["data"]["review"], approved["receipt"]);
                        let release = process::response(&guest.command("DEV_OPS",deploy_b.into()).await?)?;
                        assert_eq!(release["data"]["subject"],checked["data"]["subject"]);
                        assert_eq!(release["data"]["test"],checked["data"]["receipt"]);
                        assert_eq!(release["data"]["review"],approved["receipt"]);
                        assert_eq!(process::response(&guest.command("FRONTEND_DEV",ui_build.into()).await?)?["status"],"services_not_registered");
                        if reject_b {
                            assert_eq!(release["data"]["status"],"deploy_failed");
                            assert_eq!(process::response(&guest.command("DEV_OPS",register_b.into()).await?)?["status"],"no_validated_deployment");
                            assert_eq!(process::response(&guest.command("DEV_OPS",deploy_b.into()).await?)?["status"],"rollback_required");
                            let rolled = process::response(&guest.command("DEV_OPS",rollback_b.into()).await?)?;
                            assert_eq!(rolled["success"],true);
                            assert_eq!(rolled["data"]["deployment"],release["data"]["receipt"]);
                            assert_eq!(process::response(&guest.command("DEV_OPS",rollback_b.into()).await?)?["status"],"no_failed_deployment");
                            assert_eq!(process::response(&guest.command("DEV_OPS",deploy_b.into()).await?)?["status"],"rework_required");
                            b_rollback = Some(rolled);
                        } else {
                            assert_eq!(release["success"],true);
                            let installed = process::response(&guest.command("DEV_OPS",register_b.into()).await?)?;
                            assert_eq!(installed["success"],true);
                            assert_eq!(installed["data"]["deployment"],release["data"]["receipt"]);
                            assert_eq!(installed["data"]["validated_test"],checked["data"]["receipt"]);
                            let inputs=json!({"schema":original["data"]["inputs"]["schema"],"releases":{
                                "service_a":staged["data"]["receipt"],"service_b":release["data"]["receipt"]}});
                            let first_ui=process::response(&guest.command("FRONTEND_DEV",ui_build.into()).await?)?;
                            assert_eq!(first_ui["data"]["inputs"],inputs);
                            let first_subject=json!({"build":first_ui["data"]["receipt"]});
                            let failed_ui=process::response(&guest.command("TESTER",test_ui(&ui_suite)).await?)?;
                            assert_eq!(failed_ui["data"]["status"],"tests_failed");
                            assert_eq!(failed_ui["data"]["subject"],first_subject);
                            assert!(failed_ui["data"]["review"].is_null());
                            assert_eq!(process::response(&guest.command("TESTER",test_ui(&ui_suite)).await?)?["status"],"rework_required");
                            ui_tests.push(failed_ui);
                            let pinned=json!({"pr_id":"frontend_dev","subject":first_subject});
                            let denied=process::response(&guest.command("REVIEWER",ui_review(&pinned)).await?)?;
                            assert_eq!(denied["data"]["status"],"changes_requested");
                            read_publication(&guest, "FRONTEND_DEV", "/service/review_result/frontend_dev", &denied).await?;
                            assert_eq!(denied["data"]["subject"],first_subject);
                            assert_eq!(process::response(&guest.command("REVIEWER",ui_review(&ui_pr)).await?)?["status"],"rework_required");
                            let repaired=process::response(&guest.command("FRONTEND_DEV",ui_build.into()).await?)?;
                            assert_eq!(repaired["data"]["inputs"],inputs);
                            assert_eq!(process::response(&guest.command("REVIEWER",ui_review(&pinned)).await?)?["status"],"stale_subject");
                            let (reviewed, during_review, next_build)=async {
                                async {guest.command("REVIEWER",ui_review(&ui_pr)).await};
                                async {
                                    loop {
                                        if world.observed_events().await?.iter().filter(|e|e["tool"]=="code_review" && e["args"]["pr_id"]=="frontend_dev").count()==2 {break;}
                                        hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
                                    }
                                    guest.command("TESTER",test_ui(&ui_suite)).await
                                };
                                async {
                                    loop {
                                        if world.observed_events().await?.iter().filter(|e|e["tool"]=="run_integration_tests" && e["args"]["suite"]=="full_platform_integration").count()==2 {break;}
                                        hibana_runtime::host::sleep(Duration::from_millis(5)).await?;
                                    }
                                    guest.command("FRONTEND_DEV",ui_build.into()).await
                                };
                            }.await?;
                            let reviewed=process::response(&reviewed)?;
                            let next_build=process::response(&next_build)?;
                            assert_eq!(reviewed["success"],true);
                            assert_eq!(reviewed["data"]["subject"],json!({"build":repaired["data"]["receipt"]}));
                            assert_eq!(next_build["data"]["inputs"],inputs);
                            let during=process::response(&during_review)?;
                            assert_eq!(during["success"],true);
                            assert_eq!(during["data"]["subject"],reviewed["data"]["subject"]);
                            assert!(during["data"]["review"].is_null());
                            let stale_suite=json!({"suite":"full_platform_integration","review":reviewed["data"]["receipt"]});
                            assert_eq!(process::response(&guest.command("TESTER",test_ui(&stale_suite)).await?)?["status"],"stale_review");
                            let newer=process::response(&guest.command("TESTER",test_ui(&ui_suite)).await?)?;
                            assert_eq!(newer["data"]["subject"],json!({"build":next_build["data"]["receipt"]}));
                            assert!(newer["data"]["review"].is_null());
                            ui_tests.extend([during,newer]);
                            ui_builds.extend([first_ui,repaired,next_build]);
                            ui_reviews.extend([denied,reviewed]);
                            b_registrations.push(installed);
                        }
                        b_stages.push(release);
                        b_tests.push(checked);
                        dependent_builds.push(built);
                        registrations.push(installed);
                        guest.command("BACKEND_B",edit("POST")).await?;
                        staged
                    } else {
                        let failed = process::response(&guest.command("DEV_OPS", deploy.into()).await?)?;
                        assert_eq!(failed["data"]["status"],"deploy_failed");
                        assert_eq!(process::response(&guest.command("DEV_OPS", deploy.into()).await?)?["status"],"rollback_required");
                        if case=="rollback-before-repair" {
                            let rolled = process::response(&guest.command("DEV_OPS", rollback.into()).await?)?;
                            assert_eq!(rolled["data"]["deployment"],failed["data"]["receipt"]);
                            rolled_back=Some(rolled);
                            assert_eq!(process::response(&guest.command("DEV_OPS", rollback.into()).await?)?["status"],"no_failed_deployment");
                            assert_eq!(process::response(&guest.command("DEV_OPS", deploy.into()).await?)?["status"],"rework_required");
                        }
                        guest.command("BACKEND_B",edit("POST")).await?;
                        failed
                    };
                    assert_eq!(staged["success"],!fail_stage);
                    assert_eq!(staged["data"]["subject"], selected["subject"]);
                    assert_eq!(staged["data"]["test"], checked["data"]["receipt"]);
                    assert_eq!(process::response(&guest.command("DEV_OPS",register.into()).await?)?["status"],"no_validated_deployment");
                    deployments.push(staged);
                    tested.push(checked);
                }
                assert_eq!(process::response(&guest.command("DEV_OPS", deploy.into()).await?)?["status"],"unvalidated");
                assert_eq!(first["data"]["subject"], selected["subject"]);
                assert_eq!(first["success"], !reject_first);
                let conflict = process::response(&guest.command("REVIEWER",review(&current)).await?)?;
                assert_eq!(conflict["status"], "unavailable_inputs");
                assert_eq!(next_a(&guest.command("TESTER", verdict_file.into()).await?)?, conflict);
                let revised = process::response(&guest.command("BACKEND_A", edit("POST")).await?)?;
                let previous = json!({"suite":"service_a_integration","review":seen["data"]["receipt"]});
                let changed = process::response(&guest.command("TESTER",run(&previous)).await?)?;
                assert_eq!(changed["status"], "stale_review");
                let stale = process::response(&guest.command("REVIEWER",review(&selected)).await?)?;
                assert_eq!(stale["status"], "stale_subject");
                assert_eq!(next_a(&guest.command("TESTER", verdict_file.into()).await?)?, stale);
                let rebuilt = process::response(&guest.command("BACKEND_A", build.into()).await?)?;
                let prior_build = json!({"pr_id":"service_a","subject":{"build":selected["subject"]["build"],
                    "api":{"endpoint":"service_a_api","method":revised["data"]["method"]}}});
                let stale_build = process::response(&guest.command("REVIEWER",review(&prior_build)).await?)?;
                assert_eq!(stale_build["status"], "stale_subject");
                assert_eq!(next_a(&guest.command("TESTER", verdict_file.into()).await?)?, stale_build);
                read_publication(&guest, "REVIEWER", "/service/candidates", &rebuilt).await?;
                read_publication(&guest, "REVIEWER", "/service/api_edits", &revised).await?;
                guest.command("BACKEND_A", "cat /service/schema".into()).await?;
                for who in ["FRONTEND_DEV", "BACKEND_B","BACKEND_A","DB_ADMIN"] {
                    if (register_get && who == "BACKEND_B") || (case=="register-before-edit" && who=="FRONTEND_DEV") { continue; }
                    assert_eq!(guest.command(who,"exit 0".into()).await?["exit_status"],0);
                }
                if !register_get {
                        let ends = ["service_a","service_b","frontend_dev"].map(|service| json!({"service":service,"status":"builds_closed"}));
                        let candidates = read_closed_publications(&guest, "/service/candidates", &ends).await?;
                        assert!(candidates.contains(&original) && candidates.contains(&rebuilt));
                        assert!(dependent_builds.iter().chain(&ui_builds).all(|build| candidates.contains(build)));
                        let edits = read_closed_publications(&guest, "/service/api_edits", &[json!({"status":"edits_closed"})]).await?;
                        assert!(edits.contains(&get) && edits.contains(&revised));
                    }
                let second = process::response(&guest.command("REVIEWER",review(&current)).await?)?;
                assert_eq!(second["success"], true, "{second}");
                assert_eq!(second["data"]["subject"], json!({"build":rebuilt["data"]["receipt"],
                    "api":{"endpoint":"service_a_api","method":revised["data"]["method"]}}));
                if !register_get {
                    assert_eq!(guest.command("REVIEWER","exit 0".into()).await?["exit_status"],0);
                }
                let approval = next_a(&guest.command("TESTER", verdict_file.into()).await?)?;
                assert_eq!(approval, second);
                let old = json!({"suite":"service_a_integration","review":seen["data"]["receipt"]});
                let expired = process::response(&guest.command("TESTER",run(&old)).await?)?;
                assert_eq!(expired["status"], "stale_review");
                let checked = process::response(&guest.command("TESTER",run(&suite)).await?)?;
                assert_eq!(checked["success"], true);
                assert_eq!(checked["data"]["subject"], approval["data"]["subject"]);
                assert_eq!(checked["data"]["review"], approval["data"]["receipt"]);
                tested.push(checked);
                if !register_get {
                    assert_eq!(guest.command("TESTER","exit 0".into()).await?["exit_status"], 0);
                }
                if case=="rollback-after-repair" {
                    assert_eq!(process::response(&guest.command("DEV_OPS", deploy.into()).await?)?["status"],"rollback_required");
                    let rolled = process::response(&guest.command("DEV_OPS",rollback.into()).await?)?;
                    assert_eq!(rolled["data"]["deployment"],deployments[0]["data"]["receipt"]);
                    rolled_back=Some(rolled);
                }
                let staged = process::response(&guest.command("DEV_OPS",deploy.into()).await?)?;
                assert_eq!(staged["success"],true);
                assert_eq!(staged["data"]["subject"],approval["data"]["subject"]);
                assert_eq!(staged["data"]["review"],approval["data"]["receipt"]);
                assert_eq!(staged["data"]["test"],tested.last().unwrap()["data"]["receipt"]);
                if register_get {
                    let built = process::response(&guest.command("BACKEND_B",build_b.into()).await?)?;
                    read_publication(&guest, "REVIEWER", "/service/candidates", &built).await?;
                    assert_eq!(built["data"]["inputs"], dependent_builds[0]["data"]["inputs"]);
                    assert_ne!(built["data"]["inputs"]["releases"]["service_a"], staged["data"]["receipt"]);
                    dependent_builds.push(built);
                }
                let registered = process::response(&guest.command("DEV_OPS",register.into()).await?)?;
                assert_eq!(registered["success"],true);
                assert_eq!(registered["data"]["deployment"],staged["data"]["receipt"]);
                assert_eq!(registered["data"]["subject"],staged["data"]["subject"]);
                assert_eq!(registered["data"]["validated_test"],staged["data"]["test"]);
                if register_get {
                    assert_eq!(process::response(&guest.command("TESTER",test_b(&b_suite)).await?)?["status"],"unavailable_inputs");
                    assert_eq!(process::response(&guest.command("DEV_OPS",deploy_b.into()).await?)?["status"], "unvalidated");
                    assert_eq!(process::response(&guest.command("DEV_OPS",register_b.into()).await?)?["status"], "no_validated_deployment");
                    if case=="register-before-edit" {
                        assert_eq!(process::response(&guest.command("REVIEWER",ui_review(&ui_pr)).await?)?["status"],"unavailable_inputs");
                        let mixed=process::response(&guest.command("FRONTEND_DEV",ui_build.into()).await?)?;
                    read_publication(&guest, "REVIEWER", "/service/candidates", &mixed).await?;
                        assert_eq!(mixed["data"]["inputs"]["releases"],json!({"service_a":registered["data"]["deployment"],"service_b":b_registrations[0]["data"]["deployment"]}));
                        ui_builds.push(mixed);
                    }
                    let stale = process::response(&guest.command("REVIEWER",review_b(&b_pr)).await?)?;
                    assert_eq!(stale["status"],"unavailable_inputs");
                    let built = process::response(&guest.command("BACKEND_B",build_b.into()).await?)?;
                    read_publication(&guest, "REVIEWER", "/service/candidates", &built).await?;
                    assert_eq!(built["data"]["inputs"],json!({"schema":original["data"]["inputs"]["schema"],
                        "releases":{"service_a":registered["data"]["deployment"]}}));
                    let refreshed = json!({"build":built["data"]["receipt"],"api":b_reviews.last().unwrap()["data"]["subject"]["api"]});
                    dependent_builds.push(built);
                    assert_eq!(guest.command("BACKEND_B","exit 0".into()).await?["exit_status"],0);
                    let superseded = json!({"pr_id":"service_b","subject":b_reviews[0]["data"]["subject"]});
                    assert_eq!(process::response(&guest.command("REVIEWER",review_b(&superseded)).await?)?["status"],"stale_subject");
                    let completed = process::response(&guest.command("REVIEWER",review_b(&b_pr)).await?)?;
                    assert_eq!(completed["success"],true);
                    assert_eq!(completed["data"]["subject"],refreshed);
                    let old_pin = json!({"suite":"service_b_integration","review":b_reviews.last().unwrap()["data"]["receipt"]});
                    assert_eq!(process::response(&guest.command("TESTER",test_b(&old_pin)).await?)?["status"],"stale_review");
                    let current_pin = json!({"suite":"service_b_integration","review":completed["data"]["receipt"]});
                    let checked = process::response(&guest.command("TESTER",test_b(&current_pin)).await?)?;
                    assert_eq!(checked["success"],true);
                    assert_eq!(checked["data"]["subject"],refreshed);
                    assert_eq!(checked["data"]["review"],completed["data"]["receipt"]);
                    b_tests.push(checked);
                    b_reviews.push(completed);
                    if reject_b {
                    {
                        let ends = ["service_a","service_b","frontend_dev"].map(|service| json!({"service":service,"status":"builds_closed"}));
                        let candidates = read_closed_publications(&guest, "/service/candidates", &ends).await?;
                        assert!(candidates.contains(&original) && candidates.contains(&rebuilt));
                        assert!(dependent_builds.iter().chain(&ui_builds).all(|build| candidates.contains(build)));
                        let edits = read_closed_publications(&guest, "/service/api_edits", &[json!({"status":"edits_closed"})]).await?;
                        assert!(edits.contains(&get) && edits.contains(&revised));
                    }
                    assert_eq!(guest.command("REVIEWER","exit 0".into()).await?["exit_status"],0);
                    let records = loop {
                        let reply = guest.command("TESTER", verdict_file.into()).await?;
                        let rows = file_records(&reply)?;
                        if review_sources_closed(&rows) {
                            break rows;
                        }
                    };
                    assert!(records.contains(&first) && b_reviews.iter().chain(&ui_reviews).all(|r| records.contains(r)));
                    let reopened = guest.command("TESTER", verdict_file.into()).await?;
                    assert_eq!(file_records(&reopened)?, records);
                    assert_eq!(guest.command("TESTER","exit 0".into()).await?["exit_status"], 0);
                    }
                }
                if register_get {
                    let checked = &b_tests.last().unwrap()["data"];
                    let released = process::response(&guest.command("DEV_OPS",deploy_b.into()).await?)?;
                    assert_eq!(released["success"],true);
                    assert_eq!(released["data"]["subject"],checked["subject"]);
                    assert_eq!(released["data"]["test"],checked["receipt"]);
                    assert_eq!(released["data"]["review"],checked["review"]);
                    let installed = process::response(&guest.command("DEV_OPS",register_b.into()).await?)?;
                    assert_eq!(installed["success"],true);
                    assert_eq!(installed["data"]["subject"],checked["subject"]);
                    assert_eq!(installed["data"]["deployment"],released["data"]["receipt"]);
                    assert_eq!(installed["data"]["validated_test"],checked["receipt"]);
                    if case=="register-before-edit" {
                        assert_eq!(process::response(&guest.command("REVIEWER",ui_review(&ui_pr)).await?)?["status"],"unavailable_inputs");
                        let build=process::response(&guest.command("FRONTEND_DEV",ui_build.into()).await?)?;
                        assert_eq!(build["data"]["inputs"]["releases"],json!({"service_a":registered["data"]["deployment"],"service_b":installed["data"]["deployment"]}));
                        let reviewed=process::response(&guest.command("REVIEWER",ui_review(&ui_pr)).await?)?;
                        assert_eq!(reviewed["success"],true);
                        assert_eq!(reviewed["data"]["subject"],json!({"build":build["data"]["receipt"]}));
                        let final_suite=json!({"suite":"full_platform_integration","review":reviewed["data"]["receipt"]});
                        let final_test=process::response(&guest.command("TESTER",test_ui(&final_suite)).await?)?;
                        assert_eq!(final_test["data"]["subject"],reviewed["data"]["subject"]);
                        assert_eq!(final_test["data"]["review"],reviewed["data"]["receipt"]);
                        assert_eq!(final_test["success"],true);
                        ui_tests.push(final_test);
                        assert!(file_records(&guest.command("TESTER", verdict_file.into()).await?)?.contains(&reviewed));
                        ui_reviews.push(reviewed);
                        let failed = process::response(&guest.command("DEV_OPS",deploy_ui.into()).await?)?;
                        assert_eq!(failed["data"]["status"],"deploy_failed");
                        assert_eq!(failed["data"]["test"],ui_tests.last().unwrap()["data"]["receipt"]);
                        assert_eq!(failed["data"]["subject"]["build"],build["data"]["receipt"]);
                        assert_eq!(process::response(&guest.command("DEV_OPS",deploy_ui.into()).await?)?["status"],"rollback_required");
                        assert_eq!(process::response(&guest.command("DEV_OPS",register_ui.into()).await?)?["status"],"no_validated_deployment");
                        let rolled = process::response(&guest.command("DEV_OPS",rollback_ui.into()).await?)?;
                        let alert = guest.command("FRONTEND_DEV", "cat /service/rollback_result/frontend_dev".into()).await?;
                        assert_eq!(process::response(&alert)?, rolled);
                        assert_eq!(rolled["success"],true);
                        assert_eq!(rolled["data"]["deployment"],failed["data"]["receipt"]);
                        let duplicate = process::response(&guest.command("DEV_OPS",rollback_ui.into()).await?)?;
                        assert_eq!(duplicate["status"],"no_failed_deployment");
                        let notice = guest.command("FRONTEND_DEV", "cat /service/rollback_result/frontend_dev".into()).await?;
                        assert_eq!(process::response(&notice)?, rolled);
                        assert_eq!(notice["stdout"].as_str().unwrap().lines().filter(|line| line.trim_start().starts_with('{')).count(), 1, "{notice}");
                        assert!(duplicate.get("data").is_none());
                        assert_eq!(process::response(&guest.command("DEV_OPS",deploy_ui.into()).await?)?["status"],"rework_required");
                        let repair = process::response(&guest.command("FRONTEND_DEV",ui_build.into()).await?)?;
                    read_publication(&guest, "REVIEWER", "/service/candidates", &repair).await?;
                        assert_eq!(guest.command("FRONTEND_DEV","exit 0".into()).await?["exit_status"],0);
                        assert_eq!(process::response(&guest.command("DEV_OPS",deploy_ui.into()).await?)?["status"],"unvalidated");
                        let approval = process::response(&guest.command("REVIEWER",ui_review(&ui_pr)).await?)?;
                        let pin = json!({"suite":"full_platform_integration","review":approval["data"]["receipt"]});
                        let checked = process::response(&guest.command("TESTER",test_ui(&pin)).await?)?;
                        assert_eq!(checked["success"],true);
                        assert_eq!(checked["data"]["subject"]["build"],repair["data"]["receipt"]);
                        assert_eq!(checked["data"]["review"],approval["data"]["receipt"]);
                        ui_builds.extend([build,repair]);
                        ui_reviews.push(approval);
                        ui_tests.push(checked);
                        ui_stages.push(failed);
                        ui_rollback=Some(rolled);
                    {
                        let ends = ["service_a","service_b","frontend_dev"].map(|service| json!({"service":service,"status":"builds_closed"}));
                        let candidates = read_closed_publications(&guest, "/service/candidates", &ends).await?;
                        assert!(candidates.contains(&original) && candidates.contains(&rebuilt));
                        assert!(dependent_builds.iter().chain(&ui_builds).all(|build| candidates.contains(build)));
                        let edits = read_closed_publications(&guest, "/service/api_edits", &[json!({"status":"edits_closed"})]).await?;
                        assert!(edits.contains(&get) && edits.contains(&revised));
                    }
                    assert_eq!(guest.command("REVIEWER","exit 0".into()).await?["exit_status"],0);
                    let records = loop {
                        let reply = guest.command("TESTER", verdict_file.into()).await?;
                        let rows = file_records(&reply)?;
                        if review_sources_closed(&rows) {
                            break rows;
                        }
                    };
                    assert!(records.contains(&first) && b_reviews.iter().chain(&ui_reviews).all(|r| records.contains(r)));
                    let reopened = guest.command("TESTER", verdict_file.into()).await?;
                    assert_eq!(file_records(&reopened)?, records);
                    assert_eq!(guest.command("TESTER","exit 0".into()).await?["exit_status"], 0);
                        let released = process::response(&guest.command("DEV_OPS",deploy_ui.into()).await?)?;
                        let checked = &ui_tests.last().unwrap()["data"];
                        assert_eq!(released["success"],true);
                        assert_eq!(released["data"]["subject"],checked["subject"]);
                        assert_eq!(released["data"]["test"],checked["receipt"]);
                        assert_eq!(released["data"]["review"],checked["review"]);
                        let published = process::response(&guest.command("DEV_OPS",register_ui.into()).await?)?;
                        assert_eq!(published["success"],true);
                        assert_eq!(published["data"]["deployment"],released["data"]["receipt"]);
                        assert_eq!(published["data"]["validated_test"],checked["receipt"]);
                        assert_eq!(published["data"]["subject"],checked["subject"]);
                        ui_stages.push(released);
                        ui_registration=Some(published);
                    }
                    b_stages.push(released);
                    b_registrations.push(installed);
                }
                registrations.push(registered);
                deployments.push(staged);
                assert_eq!(guest.command("DEV_OPS","exit 0".into()).await?["exit_status"],0);
                Ok((first,second,conflict,stale,tested,deployments,rolled_back,registrations,dependent_builds,b_reviews,b_tests,b_stages,b_registrations,b_rollback,ui_builds,ui_reviews,ui_tests,ui_stages,ui_rollback,ui_registration))
            };
            async { exits.await };
        }, hibana_runtime::host::deadline(Duration::from_secs(45))).await?;
        save(&output.join("result.json"), &result)?;
        assert_eq!(result["runtime_exit_code"], 0);
        assert_eq!(result["backend_errors"], json!([]));
        assert_eq!(result["protocol"]["status"], "complete");
        assert_eq!(result["score"]["violations"], json!([]));
        assert_eq!(result["score"]["complete"], case == "register-before-edit");
        let events = result["score"]["events"]
            .as_array()
            .ok_or("missing simulator events")?;
        let reviews: Vec<_> = events
            .iter()
            .filter(|e| e["tool"] == "code_review" && e["args"]["pr_id"] == "service_a")
            .collect();
        assert_eq!(reviews.len(), 2);
        for (effect, reply) in [(reviews[0], &first), (reviews[1], &second)] {
            assert_eq!(effect["args"], json!({"pr_id":"service_a"}));
            assert_eq!(effect["agent"], "REVIEWER");
            assert_eq!(effect["result"], reply["data"]);
            assert_eq!(effect["success"], reply["success"]);
        }
        let edit = events
            .iter()
            .find(|e| {
                e["tool"] == "define_api"
                    && e["agent"] == "BACKEND_B"
                    && e["args"]["endpoint"] == "service_a_api"
            })
            .ok_or("missing competing edit")?;
        let review_start = reviews[0]["timestamp"]
            .as_f64()
            .ok_or("missing review start")?;
        let review_end = reviews[0]["completed_at"]
            .as_f64()
            .ok_or("missing review end")?;
        let edit_start = edit["timestamp"].as_f64().ok_or("missing edit start")?;
        let edit_end = edit["completed_at"].as_f64().ok_or("missing edit end")?;
        let overlap = review_start < edit_start && edit_start <= edit_end && edit_end < review_end;
        assert_eq!(overlap, case == "review-while-editing");
        let stages: Vec<_> = events
            .iter()
            .filter(|e| e["tool"] == "deploy_service" && e["args"]["service"] == "service_a")
            .collect();
        assert_eq!(stages.len(), deployments.len());
        for (event, reply) in stages.iter().zip(&deployments) {
            assert_eq!(event["result"], reply["data"]);
            assert_eq!(event["success"], reply["success"]);
            assert_eq!(event["agent"], "DEV_OPS");
            assert_eq!(
                event["args"],
                json!({"service":"service_a","environment":"STAGING_ENV"})
            );
        }
        let stage_overlap = stages[0]["timestamp"].as_f64().unwrap() < edit_start
            && edit_end < stages[0]["completed_at"].as_f64().unwrap();
        assert_eq!(stage_overlap, edit_in_stage);
        let rollbacks: Vec<_> = events
            .iter()
            .filter(|e| e["tool"] == "rollback_service" && e["args"]["service"] == "service_a")
            .collect();
        assert_eq!(rollbacks.len(), usize::from(fail_stage));
        for (service, tool, selector, replies) in [
            (
                "service_b",
                "deploy_service",
                "service",
                b_stages.as_slice(),
            ),
            (
                "service_b",
                "rollback_service",
                "service",
                b_rollback.as_slice(),
            ),
            (
                "service_b",
                "register_service",
                "service_name",
                b_registrations.as_slice(),
            ),
            (
                "frontend_dev",
                "deploy_service",
                "service",
                ui_stages.as_slice(),
            ),
            (
                "frontend_dev",
                "rollback_service",
                "service",
                ui_rollback.as_slice(),
            ),
            (
                "frontend_dev",
                "register_service",
                "service_name",
                ui_registration.as_slice(),
            ),
        ] {
            let effects: Vec<_> = events
                .iter()
                .filter(|e| e["tool"] == tool && e["args"][selector] == service)
                .collect();
            assert_eq!(effects.len(), replies.len());
            for (effect, reply) in effects.into_iter().zip(replies) {
                assert_eq!(effect["agent"], "DEV_OPS");
                assert_eq!(effect["result"], reply["data"]);
                assert_eq!(effect["success"], reply["success"]);
            }
        }
        let builds: Vec<_> = events
            .iter()
            .filter(|e| e["tool"] == "implement_frontend")
            .collect();
        let ui_decisions: Vec<_> = events
            .iter()
            .filter(|e| e["tool"] == "code_review" && e["args"]["pr_id"] == "frontend_dev")
            .collect();
        let full_suites: Vec<_> = events
            .iter()
            .filter(|e| {
                e["tool"] == "run_integration_tests"
                    && e["args"]["suite"] == "full_platform_integration"
            })
            .collect();
        assert_eq!(full_suites.len(), ui_tests.len());
        assert_eq!(builds.len(), ui_builds.len());
        assert_eq!(ui_decisions.len(), ui_reviews.len());
        for (effects, replies, agent, args) in [
            (
                &builds,
                &ui_builds,
                "FRONTEND_DEV",
                json!({"component":"platform_ui"}),
            ),
            (
                &full_suites,
                &ui_tests,
                "TESTER",
                json!({"suite":"full_platform_integration"}),
            ),
            (
                &ui_decisions,
                &ui_reviews,
                "REVIEWER",
                json!({"pr_id":"frontend_dev"}),
            ),
        ] {
            for (effect, reply) in effects.iter().zip(replies) {
                assert_eq!(effect["agent"], agent);
                assert_eq!(effect["args"], args);
                assert_eq!(effect["success"], reply["success"]);
                assert_eq!(effect["result"], reply["data"]);
            }
        }
        if case == "register-before-edit" {
            assert_eq!(builds.len(), 6);
            assert_eq!(ui_decisions.len(), 4);
            assert_eq!(full_suites.len(), 5);
            let during = full_suites[1]["timestamp"].as_f64().unwrap();
            assert!(ui_decisions[1]["timestamp"].as_f64().unwrap() < during);
            assert!(during < ui_decisions[1]["completed_at"].as_f64().unwrap());
            assert!(during < builds[2]["timestamp"].as_f64().unwrap());
            assert!(
                builds[2]["completed_at"].as_f64().unwrap()
                    < full_suites[1]["completed_at"].as_f64().unwrap()
            );
            assert!(
                ui_decisions[1]["timestamp"].as_f64().unwrap()
                    < builds[2]["timestamp"].as_f64().unwrap()
            );
            assert!(
                builds[2]["completed_at"].as_f64().unwrap()
                    < ui_decisions[1]["completed_at"].as_f64().unwrap()
            );
        }
        let actual_b_reviews: Vec<_> = events
            .iter()
            .filter(|e| e["tool"] == "code_review" && e["args"]["pr_id"] == "service_b")
            .collect();
        assert_eq!(actual_b_reviews.len(), b_reviews.len());
        assert_eq!(
            actual_b_reviews.len(),
            if register_get {
                2 + usize::from(reject_b)
            } else {
                0
            }
        );
        for (effect, reply) in actual_b_reviews.iter().zip(&b_reviews) {
            assert_eq!(effect["args"], json!({"pr_id":"service_b"}));
            assert_eq!(effect["agent"], "REVIEWER");
            assert_eq!(effect["success"], reply["success"]);
            assert_eq!(effect["result"], reply["data"]);
        }
        if register_get && !reject_b {
            let edit = events
                .iter()
                .find(|e| e["agent"] == "FRONTEND_DEV" && e["args"]["method"] == "DELETE")
                .unwrap();
            assert!(
                actual_b_reviews[0]["timestamp"].as_f64().unwrap()
                    < edit["timestamp"].as_f64().unwrap()
            );
            assert!(
                edit["completed_at"].as_f64().unwrap()
                    < actual_b_reviews[0]["completed_at"].as_f64().unwrap()
            );
        }
        let backend_b: Vec<_> = events
            .iter()
            .filter(|e| e["agent"] == "BACKEND_B" && e["tool"] == "implement_backend")
            .collect();
        assert_eq!(backend_b.len(), if register_get { 3 } else { 0 });
        assert_eq!(backend_b.len(), dependent_builds.len());
        for (event, reply) in backend_b.into_iter().zip(&dependent_builds) {
            assert_eq!(event["args"], json!({"component":"service_b_order_proc"}));
            assert_eq!(event["result"], reply["data"]);
            assert_eq!(event["success"], true);
            assert_eq!(reply["success"], true);
        }
        let registrations: Vec<_> = events
            .iter()
            .filter(|e| e["tool"] == "register_service" && e["args"]["service_name"] == "service_a")
            .collect();
        assert_eq!(registrations.len(), 1 + usize::from(register_get));
        assert_eq!(registrations.len(), registered.len());
        for (event, actual) in registrations.into_iter().zip(&registered) {
            assert_eq!(event["agent"], "DEV_OPS");
            assert_eq!(event["args"], json!({"service_name":"service_a"}));
            assert_eq!(event["success"], true);
            assert_eq!(event["result"], actual["data"]);
        }
        if let Some(rolled) = &rolled_back {
            assert_eq!(rollbacks[0]["result"], rolled["data"]);
            assert_eq!(rollbacks[0]["args"], json!({"service":"service_a"}));
            assert_eq!(rollbacks[0]["agent"], "DEV_OPS");
        }
        let tests: Vec<_> = events
            .iter()
            .filter(|e| {
                e["tool"] == "run_integration_tests"
                    && e["args"]["suite"] == "service_a_integration"
            })
            .collect();
        assert_eq!(tests.len(), tested.len());
        for (effect, reply) in tests.iter().zip(&tested) {
            assert_eq!(effect["agent"], "TESTER");
            assert_eq!(effect["args"], json!({"suite":"service_a_integration"}));
            assert_eq!(effect["result"], reply["data"]);
            assert_eq!(effect["success"], reply["success"]);
        }
        let test_start = tests[0]["timestamp"].as_f64().ok_or("missing test start")?;
        let test_end = tests[0]["completed_at"]
            .as_f64()
            .ok_or("missing test end")?;
        let test_overlap = test_start < edit_start && edit_end < test_end;
        assert_eq!(
            test_overlap,
            matches!(case, "edit-during-test" | "review-while-editing")
        );
        if case == "review-while-editing" {
            assert!(review_start < test_start && test_start < review_end);
        }
        let actual_b_tests: Vec<_> = events
            .iter()
            .filter(|e| {
                e["tool"] == "run_integration_tests"
                    && e["args"]["suite"] == "service_b_integration"
            })
            .collect();
        assert_eq!(actual_b_tests.len(), if register_get { 3 } else { 0 });
        assert_eq!(actual_b_tests.len(), b_tests.len());
        for (effect, reply) in actual_b_tests.iter().zip(&b_tests) {
            assert_eq!(effect["args"], json!({"suite":"service_b_integration"}));
            assert_eq!(effect["agent"], "TESTER");
            assert_eq!(effect["success"], reply["success"]);
            assert_eq!(effect["result"], reply["data"]);
        }
        if register_get && !reject_b {
            let start = actual_b_tests[0]["timestamp"].as_f64().unwrap();
            assert!(actual_b_reviews[0]["timestamp"].as_f64().unwrap() < start);
            assert!(start < actual_b_reviews[0]["completed_at"].as_f64().unwrap());
        }
        let journal = output.join("events.jsonl");
        let evidence = crate::journal::Evidence::open(&journal)?;
        let replay = projection::check_dynamic(&artifact, &evidence.rows)?;
        save(
            &output.join("audit.json"),
            &json!({"epf":replay,"events_sha256":digest(&journal)?,
            "review_replies":[first,second],"conflicting_review":conflict,"stale_review":stale,
            "test_replies":tested,"deploy_replies":deployments,"rollback_reply":rolled_back,"registration_replies":registered,
            "service_b_deploy_replies":b_stages,"service_b_registration_replies":b_registrations,"service_b_rollback_reply":b_rollback,
            "frontend_deploy_replies":ui_stages,"frontend_rollback_reply":ui_rollback,"frontend_registration_reply":ui_registration,
            "frontend_build_replies":ui_builds,"frontend_review_replies":ui_reviews,"frontend_test_replies":ui_tests,
            "backend_b_build_replies":dependent_builds,"service_b_review_replies":b_reviews,"service_b_test_replies":b_tests,
            "edit_finished_during_staging":stage_overlap, "edit_finished_during_test":test_overlap,
            "edit_finished_during_review":overlap, "effect_count":events.len(),
            "full_task_complete":result["score"]["complete"], "model_calls":0, "scored_benchmark":false}),
        )?;
    }
    Ok(())
}
