//! Connect a file request and its material at the receiving service to the same
//! simulator effect and file reply. EPF supplies the committed occurrences.
use crate::{
    evidence::Result,
    journal::{Journal, ScoreMatches, one},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

type Edge<'a> = (&'a str, &'a str, u8);

pub(crate) fn check(journal: &Journal, scores: &mut ScoreMatches) -> Result<Value> {
    let calls = journal.issued_calls();
    let mut effects = Vec::new();
    let mut refusals = Vec::new();
    let mut receipts = BTreeSet::new();
    let frames = |(sender, receiver, label): Edge| -> Result<Vec<_>> {
        Ok(journal
            .edge(journal.role(sender)?, journal.role(receiver)?, label)
            .collect())
    };
    let mut check = |agent: &str,
                     tool: &str,
                     service: Option<&str>,
                     request: Edge,
                     material: Option<Edge>,
                     reply: Edge,
                     deployment: Option<Edge>|
     -> Result<()> {
        let mut requests = frames(request)?;
        let mut replies = frames(reply)?;
        requests.sort_by_key(|(_, f)| f.received);
        replies.sort_by_key(|(_, f)| f.first_poll);
        if requests.len() != replies.len() {
            return Err(format!("{agent} {tool} file request/reply count differs").into());
        }
        let materials = material.map(frames).transpose()?.unwrap_or_default();
        let deployments = deployment.map(frames).transpose()?.unwrap_or_default();
        let mut seen = BTreeSet::new();
        for ((&request_id, input), (&reply_id, output)) in requests.into_iter().zip(replies) {
            let args = input.value()?;
            let result = output.value()?;
            let interval = input.received..output.first_poll;
            if interval.is_empty() {
                return Err(format!("{tool} reply precedes its request").into());
            }
            let received =
                |list: &[(&u64, &crate::journal::Frame)]| -> Result<Option<(u64, usize, Value)>> {
                    let mut it = list.iter().filter(|(_, f)| interval.contains(&f.received));
                    let value = it
                        .next()
                        .map(|(id, f)| -> Result<_> { Ok((**id, f.received, f.value()?)) })
                        .transpose()?;
                    if it.next().is_some() {
                        return Err(
                            format!("multiple {tool} resource receipts for one request").into()
                        );
                    }
                    Ok(value)
                };
            let delivered = received(&materials)?;
            let staged = received(&deployments)?;
            for (id, _, _) in delivered.iter().chain(staged.iter()) {
                if !seen.insert(*id) {
                    return Err(format!("reused {tool} receipt {id}").into());
                }
            }
            let mut submitted = args.clone();
            let pin = match tool {
                "code_review" => Some("subject"),
                "run_integration_tests" => Some("review"),
                _ => None,
            };
            let pinned =
                pin.and_then(|key| submitted.as_object_mut()?.remove(key).map(|v| (key, v)));
            if let Some((_, _, bytes)) = &delivered {
                let arguments = bytes.get("arguments").unwrap_or(bytes);
                if arguments != &submitted {
                    return Err(
                        format!("{tool} resource arguments differ from the shell request").into(),
                    );
                }
            }
            let data = &result["data"];
            if data.is_null() {
                let status = result["status"].as_str().ok_or("missing local refusal")?;
                let permitted = match tool {
                    "implement_backend" => {
                        service == Some("service_b") && status == "service_a_not_registered"
                    }
                    "implement_frontend" => status == "services_not_registered",
                    "code_review" => matches!(
                        status,
                        "unavailable_inputs" | "rework_required" | "stale_subject"
                    ),
                    "run_integration_tests" => matches!(
                        status,
                        "unavailable_inputs" | "rework_required" | "stale_review"
                    ),
                    "deploy_service" => matches!(
                        status,
                        "unvalidated" | "rework_required" | "rollback_required"
                    ),
                    "register_service" => status == "no_validated_deployment",
                    "rollback_service" => status == "no_failed_deployment",
                    _ => false,
                };
                if !permitted
                    || result != json!({"success":false,"service":service,"status":status})
                {
                    return Err(format!("unexpected {tool} refusal: {result}").into());
                }
                refusals.push(json!({"agent":agent,"tool":tool,"request":request_id,"reply":reply_id,"reason":status}));
                continue;
            }
            let receipt = data["receipt"].as_u64().ok_or("missing effect receipt")?;
            if !receipts.insert(receipt)
                || service.is_some_and(|name| data["service"] != name)
                || pinned.is_some_and(|(key, v)| data.get(key) != Some(&v))
            {
                return Err(format!("{tool} receipt, service or requested version differs").into());
            }
            let call = one(calls.iter().copied().filter(|c| {
                c.agent == agent
                    && c.tool == tool
                    && c.arguments == &submitted
                    && c.result.1 == &result
                    && interval.contains(&c.emitted)
                    && c.result.0 < output.first_poll
            }))?;
            let mut material_id = request_id;
            if material.is_some() {
                let (id, at, body) = delivered.ok_or("missing resource receipt for effect")?;
                if at >= call.emitted {
                    return Err(format!("{tool} effect precedes its resource receipt").into());
                }
                let fields: &[&str] = match tool {
                    "implement_backend" | "implement_frontend" => &["inputs"],
                    "code_review" => &["subject"],
                    "run_integration_tests" => &["subject", "review"],
                    "deploy_service" => &["subject", "review", "test"],
                    _ => &[],
                };
                if fields
                    .iter()
                    .any(|&key| body.get(key).is_none() || body.get(key) != data.get(key))
                {
                    return Err(format!("{tool} observed material differs from its effect").into());
                }
                material_id = id;
            }
            if deployment.is_some() {
                let (_, at, evidence) = staged.ok_or("registration without a staging receipt")?;
                let deployed = &evidence["deployment"];
                if at >= call.emitted
                    || deployed["success"] != true
                    || deployed["data"]["service"] != data["service"]
                    || deployed["data"]["receipt"] != data["deployment"]
                    || deployed["data"]["subject"] != data["subject"]
                    || deployed["data"]["test"] != data["validated_test"]
                    || !calls.iter().any(|c| {
                        c.tool == "deploy_service" && c.result.1 == deployed && c.result.0 < at
                    })
                {
                    return Err("registration differs from the observed deployment".into());
                }
            }
            let score = scores.take_unique(call.emitted, &submitted)?;
            effects.push(
                json!({"agent":agent,"tool":tool,"receipt":receipt,"file_request":request_id,
                "resource_request":material_id,"file_reply":reply_id,"score_event":score}),
            );
        }
        if seen.len() != materials.len() + deployments.len() {
            return Err(format!("extra {tool} resource receipt").into());
        }
        Ok(())
    };
    check(
        "DB_ADMIN",
        "migrate_schema",
        None,
        ("DATABASE", "MIGRATOR", 1),
        None,
        ("MIGRATOR", "DATABASE", 2),
        None,
    )?;
    for (service, agent, file, builder, build, review, test, deploy, rollback, register) in [
        (
            "service_a",
            "BACKEND_A",
            "A_FILE",
            "BUILDER_A",
            4,
            50,
            56,
            64,
            71,
            73,
        ),
        (
            "service_b",
            "BACKEND_B",
            "B_FILE",
            "BUILDER_B",
            83,
            88,
            95,
            101,
            108,
            110,
        ),
        (
            "frontend_dev",
            "FRONTEND_DEV",
            "UI_FILE",
            "BUILDER_UI",
            122,
            127,
            138,
            145,
            152,
            154,
        ),
    ] {
        let editor: u8 = journal.role(file)?.try_into()?;
        check(
            agent,
            "define_api",
            None,
            (file, "GATEWAY_OWNER", editor),
            Some(("API_GATEWAY", "API_STORE", editor)),
            ("GATEWAY_OWNER", file, editor),
            None,
        )?;
        let first = service == "service_a";
        let build_tool = if service == "frontend_dev" {
            "implement_frontend"
        } else {
            "implement_backend"
        };
        let gather = if first { builder } else { "API_STORE" };
        check(
            agent,
            build_tool,
            Some(service),
            (file, gather, build),
            (!first).then_some(("API_STORE", builder, build + 1)),
            ("REVIEW_DATA", file, if first { 5 } else { build + 4 }),
            None,
        )?;
        let publisher = if first { "API_STORE" } else { builder };
        let reviewer = if first {
            "REVIEW_SERVICE"
        } else {
            "DEPENDENT_REVIEW"
        };
        check(
            "REVIEWER",
            "code_review",
            Some(service),
            ("REVIEW_REQUEST", gather, review),
            Some((publisher, reviewer, review + 2)),
            (
                if first { reviewer } else { builder },
                "REVIEW_REQUEST",
                review + 5,
            ),
            None,
        )?;
        check(
            "TESTER",
            "run_integration_tests",
            Some(service),
            ("TEST_ENV", gather, test),
            Some((publisher, "TEST_LAB", if first { 59 } else { test + 2 })),
            ("TEST_LAB", "TEST_ENV", if first { 62 } else { test + 5 }),
            None,
        )?;
        check(
            "DEV_OPS",
            "deploy_service",
            Some(service),
            ("STAGING_ENV", gather, deploy),
            Some(("TEST_LAB", "STAGING_SERVICE", deploy + 3)),
            ("STAGING_SERVICE", "STAGING_ENV", deploy + 6),
            None,
        )?;
        check(
            "DEV_OPS",
            "rollback_service",
            Some(service),
            ("STAGING_ENV", "STAGING_SERVICE", rollback),
            None,
            ("STAGING_SERVICE", "STAGING_ENV", rollback + 1),
            None,
        )?;
        check(
            "DEV_OPS",
            "register_service",
            Some(service),
            (
                "REGISTRY_FILE",
                if first { builder } else { "GATEWAY_OWNER" },
                register,
            ),
            Some((
                "API_GATEWAY",
                "API_STORE",
                if first { 75 } else { register + 6 },
            )),
            (
                "GATEWAY_OWNER",
                "REGISTRY_FILE",
                if first { 81 } else { register + 9 },
            ),
            Some(("STAGING_SERVICE", "API_STORE", register + 5)),
        )?;
    }
    for participant in ["DB", "A", "B", "UI", "REVIEW", "TEST", "OPS"] {
        journal.exit(
            journal.role(&format!("{participant}_VM"))?,
            journal.role(&format!("{participant}_IO"))?,
            240,
        )?;
    }
    let overlap = journal.benchmark_resource_use(&journal.benchmark_metadata()?)?;
    Ok(json!({"effects":effects,"refusals":refusals,"physical_overlap_pairs":overlap.pairs}))
}
