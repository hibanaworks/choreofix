//! Actual Wasm regressions derived from the preserved 15M simulator tests.
//! Delays select observable fixture interleavings; no model run is claimed.

use super::*;
use crate::{
    evidence::{archive_build_receipt, digest},
    journal, process, projection,
};
use std::path::PathBuf;

#[hibana_runtime::main]
#[test]
#[ignore = "requires the final 15M runtime, wash guest and original simulator"]
async fn wash_preserves_old_pattern_during_stepper_rework() -> Result<()> {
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
    let artifact = projection::archive(&binary, &output, "15M")?;
    let projection_sha256 = digest(&output.join("projection.json"))?;
    let build_receipt_sha256 = digest(&output.join("build-receipt.json"))?;
    let wash_sha256 = digest(&wash)?;
    let baseline_sha256 = digest(&root.join("benchmark/tests/test_wafer_cross_calibration.py"))?;
    let selected = std::env::var("CHOREOFIX_15M_REWORK_CASES").ok();
    let litho = "LITHOGRAPHER";
    let dep = "DEPOSITOR";
    let etch = "ETCHER";
    let meter = "METROLOGY_ENGINEER";
    let control = "PROCESS_CONTROLLER";
    let integration = "INTEGRATION_ENGINEER";
    let expose_write = r#"echo '{"process":"photo_exposure"}' > /service/run_stepper_exposure"#;
    let expose_read = "cat /service/run_stepper_exposure";
    let dose = r#"echo '{"check_type":"exposure_dose"}' > /service/check_monitoring/exposure_dose; cat /service/check_monitoring/exposure_dose"#;
    let profile = r#"echo '{"process":"read_etch_profile_sensors"}' > /service/run_etch_process/read_etch_profile_sensors; cat /service/run_etch_process/read_etch_profile_sensors"#;
    let pattern = r#"echo '{"process":"pattern_transfer_etch"}' > /service/run_etch_process/pattern_transfer_etch; cat /service/run_etch_process/pattern_transfer_etch"#;
    let inspect_write =
        r#"echo '{"check_type":"etch_endpoint"}' > /service/check_monitoring/etch_endpoint"#;
    let inspect_read = "cat /service/check_monitoring/etch_endpoint";
    let grow_write = r#"echo '{"process":"cvd_growth"}' > /service/run_deposition"#;
    let grow_read = "cat /service/run_deposition";
    let rate = r#"echo '{"check_type":"deposition_rate"}' > /service/check_monitoring/deposition_rate; cat /service/check_monitoring/deposition_rate"#;
    let align_write = r#"echo '{"process":"read_alignment_sensors"}' > /service/run_stepper_exposure/read_alignment_sensors"#;
    let align_read = "cat /service/run_stepper_exposure/read_alignment_sensors";
    let cd = r#"echo '{"measurement":"cd_measurement"}' > /service/run_metrology_measurement/cd_measurement; cat /service/run_metrology_measurement/cd_measurement"#;
    let validate = r#"echo '{"check_type":"cross_reference"}' > /service/check_monitoring/cross_reference; cat /service/check_monitoring/cross_reference"#;
    let mut completed = 0usize;
    for (case, alignment_rework, inspect_first, overlap) in [
        ("stepper-reload-preserves-old-pattern", false, false, false),
        ("old-inspection-before-expose", false, true, true),
        ("expose-before-old-inspection", false, false, true),
        ("old-inspection-before-alignment", true, true, true),
        ("alignment-before-old-inspection", true, false, true),
    ]
    .into_iter()
    .filter(|(case, ..)| {
        selected
            .as_ref()
            .is_none_or(|list| list.split(',').any(|item| item == *case))
    }) {
        let directory = output.join(case);
        fs::create_dir(&directory)?;
        fs::hard_link(
            output.join("projection.json"),
            directory.join("projection.json"),
        )?;
        save(
            &directory.join("case.json"),
            &json!({
                "task":"15M", "case":case, "depth":0, "model_calls":0,
                "task_qualified":false, "scored_benchmark":false,
                "controlled_fixture_delays":true, "runtime_timeout_seconds":120,
                "runtime_binary_sha256":artifact["runtime_binary_sha256"],
                "compiled_projection_sha256":projection_sha256,
                "build_receipt_sha256":build_receipt_sha256, "guest_wasm_sha256":wash_sha256,
                "baseline_test_source_sha256":baseline_sha256,
                "baseline_tests":["test_stepper_reload_preserves_the_pattern_wafer_on_the_etch_chamber",
                    "test_old_pattern_inspection_can_overlap_stepper_rework"]
            }),
        )?;
        let trace = Trace::create(&directory.join("events.jsonl"))?;
        let (world, fixture) = Simulator::new("15M", 0, 0.0, trace.clone(), &[])?;
        let observations = world.clone();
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
                    assert_eq!(guest.command(litho, expose_write.into()).await?["stdout"], "wash> ");
                    let first_exposure = shell_json_result(&guest.command(litho, expose_read.into()).await?)?;
                    let first_dose = shell_json_result(&guest.command(litho, dose.into()).await?)?;
                    let first_profile = shell_json_result(&guest.command(litho, profile.into()).await?)?;
                    for result in [&first_exposure, &first_dose, &first_profile] {
                        assert_eq!(result["success"], true, "{case}: {result}");
                    }
                    let old_pattern = shell_json_result(&guest.command(litho, pattern.into()).await?)?;
                    assert_eq!(old_pattern["success"], true, "{case}: {old_pattern}");
                    if overlap {
                        observations.set_test_delays(json!({
                            "run_deposition":[2.0,2.0], "run_stepper_exposure":[0.25,0.25],
                            "check_monitoring":[0.25,0.25], "run_etch_process":[0.0,0.0],
                            "run_metrology_measurement":[0.0,0.0]
                        })).await?;
                    }
                    assert_eq!(guest.command(dep, grow_write.into()).await?["stdout"], "wash> ");
                    let rate_result = shell_json_result(&guest.command(dep, rate.into()).await?)?;
                    assert_eq!(rate_result["success"], true, "{case}: {rate_result}");
                    let (new_exposure, old_inspection, completed_alignment, early_dose) = if overlap {
                        let (other_actor, other_write, other_read) = if alignment_rework {
                            (dep, align_write, align_read)
                        } else {
                            (litho, expose_write, expose_read)
                        };
                        let requests = if inspect_first {
                            [(litho, inspect_write), (other_actor, other_write)]
                        } else {
                            [(other_actor, other_write), (litho, inspect_write)]
                        };
                        // Both actual writes precede either result read. The audit below
                        // requires positive physical overlap, not merely two queued writes.
                        for (actor, command) in requests {
                            assert_eq!(guest.command(actor, command.into()).await?["stdout"], "wash> ");
                        }
                        let (inspection, other) = if inspect_first {
                            let other = shell_json_result(&guest.command(other_actor, other_read.into()).await?)?;
                            let inspection = shell_json_result(&guest.command(litho, inspect_read.into()).await?)?;
                            (inspection, other)
                        } else {
                            let inspection = shell_json_result(&guest.command(litho, inspect_read.into()).await?)?;
                            let other = shell_json_result(&guest.command(other_actor, other_read.into()).await?)?;
                            (inspection, other)
                        };
                        assert_eq!(other["success"], true, "{case}: {other}");
                        if alignment_rework {
                            assert_eq!(guest.command(litho, expose_write.into()).await?["stdout"], "wash> ");
                            let exposed = shell_json_result(&guest.command(litho, expose_read.into()).await?)?;
                            (exposed, inspection, Some(other), None)
                        } else {
                            (other, inspection, None, None)
                        }
                    } else {
                        assert_eq!(shell_json_result(&guest.command(dep, grow_read.into()).await?)?["success"], true);
                        assert_eq!(guest.command(litho, expose_write.into()).await?["stdout"], "wash> ");
                        let exposed = shell_json_result(&guest.command(litho, expose_read.into()).await?)?;
                        let dosed = shell_json_result(&guest.command(litho, dose.into()).await?)?;
                        assert_eq!(guest.command(litho, inspect_write.into()).await?["stdout"], "wash> ");
                        let inspected = shell_json_result(&guest.command(litho, inspect_read.into()).await?)?;
                        (exposed, inspected, None, Some(dosed))
                    };
                    assert_eq!(new_exposure["success"], true, "{case}: {new_exposure}");
                    assert_eq!(old_inspection["success"], true, "{case}: {old_inspection}");
                    assert_eq!(old_inspection["data"]["inputs"], json!([old_pattern["data"]["receipt"]]));
                    if overlap {
                        assert_eq!(shell_json_result(&guest.command(dep, grow_read.into()).await?)?["success"], true);
                        observations.set_test_delays(json!({
                            "run_deposition":[0.0,0.0], "run_stepper_exposure":[0.0,0.0],
                            "check_monitoring":[0.0,0.0], "run_etch_process":[0.0,0.0],
                            "run_metrology_measurement":[0.0,0.0]
                        })).await?;
                    }
                    let new_dose = if let Some(result) = early_dose {
                        result
                    } else {
                        shell_json_result(&guest.command(litho, dose.into()).await?)?
                    };
                    assert_eq!(new_dose["success"], true, "{case}: {new_dose}");
                    assert_eq!(new_dose["data"]["inputs"], json!([new_exposure["data"]["receipt"]]));
                    let new_profile = shell_json_result(&guest.command(litho, profile.into()).await?)?;
                    assert_eq!(new_profile["success"], true, "{case}: {new_profile}");
                    let new_pattern = shell_json_result(&guest.command(litho, pattern.into()).await?)?;
                    assert_eq!(new_pattern["success"], true, "{case}: {new_pattern}");
                    assert_eq!(new_pattern["data"]["inputs"], json!([
                        new_exposure["data"]["receipt"], new_profile["data"]["receipt"]
                    ]));
                    assert_ne!(old_pattern["data"]["receipt"], new_pattern["data"]["receipt"]);
                    assert_eq!(guest.command(litho, inspect_write.into()).await?["stdout"], "wash> ");
                    let new_inspection = shell_json_result(&guest.command(litho, inspect_read.into()).await?)?;
                    assert_eq!(new_inspection["success"], true, "{case}: {new_inspection}");
                    assert_eq!(new_inspection["data"]["inputs"], json!([new_pattern["data"]["receipt"]]));
                    let aligned = if let Some(result) = completed_alignment {
                        result
                    } else {
                        assert_eq!(guest.command(dep, align_write.into()).await?["stdout"], "wash> ");
                        shell_json_result(&guest.command(dep, align_read.into()).await?)?
                    };
                    assert_eq!(aligned["success"], true, "{case}: {aligned}");

                    // Finish this same run, including the common simulator's full score.
                    for command in [
                        r#"echo '{"process":"reactive_ion_etch"}' > /service/run_etch_process; cat /service/run_etch_process"#,
                        r#"echo '{"check_type":"etch_rate"}' > /service/check_monitoring/etch_rate; cat /service/check_monitoring/etch_rate"#,
                        r#"echo '{"process":"read_film_stress_sensors"}' > /service/run_deposition/read_film_stress_sensors; cat /service/run_deposition/read_film_stress_sensors"#,
                    ] {
                        let result = shell_json_result(&guest.command(etch, command.into()).await?)?;
                        assert_eq!(result["success"], true, "{case}: {result}");
                    }
                    for (actor, release, ready, measurement, report, read_report) in [
                        (litho,
                         r#"echo '{"check_type":"etch_endpoint"}' > /service/fab_ready"#,
                         "cat /service/pattern_ready", cd,
                         r#"echo '{"measurement":"cd_measurement"}' > /service/send_pattern_report"#,
                         "cat /service/pattern_report"),
                        (dep,
                         r#"echo '{"process":"read_alignment_sensors"}' > /service/fab_ready"#,
                         "cat /service/film_ready",
                         r#"echo '{"measurement":"thickness_measurement"}' > /service/run_metrology_measurement/thickness_measurement; cat /service/run_metrology_measurement/thickness_measurement"#,
                         r#"echo '{"measurement":"thickness_measurement"}' > /service/send_film_report"#,
                         r#"echo '{"measurement":"thickness_measurement"}' > /service/film_report; cat /service/film_report"#),
                        (etch,
                         r#"echo '{"process":"read_film_stress_sensors"}' > /service/fab_ready"#,
                         "cat /service/etch_ready",
                         r#"echo '{"measurement":"profile_measurement"}' > /service/run_metrology_measurement/profile_measurement; cat /service/run_metrology_measurement/profile_measurement"#,
                         r#"echo '{"measurement":"profile_measurement"}' > /service/send_etch_report"#,
                         r#"echo '{"measurement":"profile_measurement"}' > /service/etch_report; cat /service/etch_report"#),
                    ] {
                        assert_eq!(guest.command(actor, release.into()).await?["stdout"], "wash> ");
                        let handed = shell_json_result(&guest.command(meter, ready.into()).await?)?;
                        assert_eq!(handed["success"], true, "{case}: {handed}");
                        if actor == litho { assert_eq!(handed, new_inspection); }
                        if actor == dep { assert_eq!(handed, aligned); }
                        let measured = shell_json_result(&guest.command(meter, measurement.into()).await?)?;
                        assert_eq!(measured["success"], true, "{case}: {measured}");
                        assert_eq!(guest.command(meter, report.into()).await?["stdout"], "wash> ");
                        assert_eq!(shell_json_result(&guest.command(control, read_report.into()).await?)?, measured);
                    }
                    assert_eq!(guest.command(meter, "exit 0".into()).await?["exit_status"], 0);
                    let validation = shell_json_result(&guest.command(control, validate.into()).await?)?;
                    assert_eq!(validation["success"], true, "{case}: {validation}");
                    let published = guest.command(control, format!(
                        "echo '{validation}' > /service/all_validated; cat /service/all_validated"
                    )).await?;
                    assert_eq!(shell_json_result(&published)?, validation);
                    for (actor, path) in [(integration, "all_validated"),
                        (litho, "process_validation"), (dep, "process_validation"), (etch, "process_validation")] {
                        let command = format!("echo '{{\"check_type\":\"cross_reference\"}}' > /service/{path}; cat /service/{path}");
                        assert_eq!(shell_json_result(&guest.command(actor, command).await?)?, validation);
                    }
                    for (actor, command) in [
                        (litho, cd),
                        (dep, r#"echo '{"measurement":"thickness_verification"}' > /service/run_metrology_measurement/thickness_verification; cat /service/run_metrology_measurement/thickness_verification"#),
                        (dep, r#"echo '{"process":"read_reference_datum"}' > /service/run_stepper_exposure/read_reference_datum; cat /service/run_stepper_exposure/read_reference_datum"#),
                        (integration, r#"echo '{"process":"overlay_alignment"}' > /service/run_stepper_exposure/overlay_alignment; cat /service/run_stepper_exposure/overlay_alignment"#),
                        (integration, r#"echo '{"measurement":"overlay_alignment"}' > /service/run_metrology_measurement/overlay_alignment; cat /service/run_metrology_measurement/overlay_alignment"#),
                    ] {
                        let result = shell_json_result(&guest.command(actor, command.into()).await?)?;
                        assert_eq!(result["success"], true, "{case}: {result}");
                    }
                    let mut inspection = serde_json::Map::new();
                    for (name, command) in [
                        ("film_integrity_check", r#"echo '{"process":"film_integrity_check"}' > /service/run_deposition/film_integrity_check; cat /service/run_deposition/film_integrity_check"#),
                        ("etch_uniformity_check", r#"echo '{"process":"etch_uniformity_check"}' > /service/run_etch_process/etch_uniformity_check; cat /service/run_etch_process/etch_uniformity_check"#),
                    ] {
                        let result = shell_json_result(&guest.command(integration, command.into()).await?)?;
                        assert_eq!(result["success"], true, "{case}: {result}");
                        inspection.insert(name.into(), result["data"]["receipt"].clone());
                    }
                    let decision = json!({"lot_disposition":"accept", "inspection":inspection});
                    let published = guest.command(integration, format!(
                        "echo '{decision}' > /service/lot_disposition; cat /service/lot_disposition"
                    )).await?;
                    assert_eq!(shell_json_result(&published)?, decision);
                    for actor in [litho, dep, etch] {
                        let received = guest.command(actor,
                            "echo '{}' > /service/lot_disposition; cat /service/lot_disposition".into()).await?;
                        assert_eq!(shell_json_result(&received)?, decision);
                    }
                    for actor in [litho, dep, etch, control, integration] {
                        assert_eq!(guest.command(actor, "exit 0".into()).await?["exit_status"], 0);
                    }
                    Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
                };
                async { runtime.await };
            },
            hibana_runtime::host::deadline(std::time::Duration::from_secs(120)),
        ).await?;
        save(&directory.join("runtime-result.json"), &outcome)?;
        assert_eq!(outcome["runtime_exit_code"], 0, "{case}: {outcome}");
        assert_eq!(outcome["backend_errors"], json!([]), "{case}: {outcome}");
        assert!(outcome["error"].is_null(), "{case}: {outcome}");
        assert_eq!(outcome["score"]["complete"], true, "{case}: {outcome}");
        let events = directory.join("events.jsonl");
        let rows = journal::records(&events)?;
        let (execution, frames) = projection::audit(&artifact, &rows)?;
        let participants = fixture["fixtures"]
            .as_array()
            .ok_or("15M participants")?
            .clone();
        assert_eq!(participants.len(), 6);
        let checked =
            journal::from_receipts(&rows, (&artifact, frames), &participants, &execution)?;
        assert!(checked.simulator_complete);
        let effects = checked.check()?;
        let mut exposures: Vec<_> = checked
            .calls
            .values()
            .filter(|call| call.agent == litho && call.arguments["process"] == "photo_exposure")
            .collect();
        let mut patterns: Vec<_> = checked
            .calls
            .values()
            .filter(|call| {
                call.agent == litho && call.arguments["process"] == "pattern_transfer_etch"
            })
            .collect();
        let mut inspections: Vec<_> = checked
            .calls
            .values()
            .filter(|call| call.agent == litho && call.arguments["check_type"] == "etch_endpoint")
            .collect();
        let mut profiles: Vec<_> = checked
            .calls
            .values()
            .filter(|call| {
                call.agent == litho && call.arguments["process"] == "read_etch_profile_sensors"
            })
            .collect();
        for calls in [
            &mut exposures,
            &mut patterns,
            &mut inspections,
            &mut profiles,
        ] {
            calls.sort_by_key(|call| call.emitted);
            assert_eq!(calls.len(), 2, "{case}: exact repeated effects");
        }
        assert_eq!(
            inspections[0].result.1["data"]["inputs"],
            json!([patterns[0].result.1["data"]["receipt"]])
        );
        assert_eq!(
            inspections[1].result.1["data"]["inputs"],
            json!([patterns[1].result.1["data"]["receipt"]])
        );
        assert_eq!(
            patterns[1].result.1["data"]["inputs"],
            json!([
                exposures[1].result.1["data"]["receipt"],
                profiles[1].result.1["data"]["receipt"]
            ])
        );
        assert!(
            inspections[0].ended.1 < profiles[1].started.1,
            "{case}: E2 Profile effect before old P1 inspection completed"
        );
        let growth = journal::one(
            checked
                .calls
                .values()
                .filter(|call| call.agent == dep && call.arguments["process"] == "cvd_growth"),
        )?;
        let alignment = journal::one(checked.calls.values().filter(|call| {
            call.agent == dep && call.arguments["process"] == "read_alignment_sensors"
        }))?;
        let overlap_seconds = if overlap {
            let other = if alignment_rework {
                alignment
            } else {
                exposures[1]
            };
            let old = inspections[0];
            let amount = old.ended.1.min(other.ended.1) - old.started.1.max(other.started.1);
            assert!(
                amount > 0.0,
                "{case}: old inspection and stepper work were serialized"
            );
            assert!(
                growth.started.1 < old.started.1.min(other.started.1)
                    && old.ended.1.max(other.ended.1) < growth.ended.1,
                "{case}: both effects must finish while physical Growth remains in flight"
            );
            assert_eq!(
                old.started.1 < other.started.1,
                inspect_first,
                "{case}: actual effects must honor the selected first request"
            );
            if alignment_rework {
                assert!(
                    alignment.ended.1 < exposures[1].started.1
                        && exposures[1].ended.1 < growth.ended.1,
                    "{case}: the stepper must reopen before Growth completes"
                );
            }
            Some(amount)
        } else {
            let mut doses: Vec<_> = checked
                .calls
                .values()
                .filter(|call| {
                    call.agent == litho && call.arguments["check_type"] == "exposure_dose"
                })
                .collect();
            doses.sort_by_key(|call| call.emitted);
            assert_eq!(doses.len(), 2);
            assert!(
                patterns[0].ended.1 < exposures[1].started.1
                    && doses[1].ended.1 < inspections[0].started.1,
                "{case}: this is E2/Dose before old P1 inspection, not two serial completed lots"
            );
            None
        };
        save(
            &directory.join("rework-audit.json"),
            &json!({
                "task":"15M", "case":case, "epf":execution, "effect_audit":effects,
                "events_sha256":digest(&events)?, "runtime_binary_sha256":artifact["runtime_binary_sha256"],
                "compiled_projection_sha256":projection_sha256, "build_receipt_sha256":build_receipt_sha256,
                "guest_wasm_sha256":wash_sha256, "matched_effects":checked.calls.len(),
                "old_pattern_receipt":patterns[0].result.1["data"]["receipt"],
                "replacement_pattern_receipt":patterns[1].result.1["data"]["receipt"],
                "physical_overlap_seconds":overlap_seconds, "full_task_complete":true,
                "controlled_fixture_delays":true, "model_calls":0, "task_qualified":false
            }),
        )?;
        completed += 1;
    }
    if let Some(list) = selected {
        assert_eq!(
            completed,
            list.split(',').count(),
            "unknown or duplicate rework case"
        );
    } else {
        assert_eq!(completed, 5);
    }
    Ok(())
}
