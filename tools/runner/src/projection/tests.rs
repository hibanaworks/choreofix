use super::*;

use hibana::{
    Endpoint, g,
    runtime::program::{RoleProgram, project},
};

pub(super) fn program<const ROLE: u8>(program: RoleProgram<ROLE>) -> Value {
    let rows = tap::projected(&program)
        .map(|r| {
            [
                r.ts(),
                u32::from(r.id()),
                u32::from(r.causal_key()),
                r.arg0(),
                r.arg1(),
            ]
        })
        .collect::<Vec<_>>();
    json!({"role":ROLE, "rows":rows})
}

fn artifact() -> Value {
    type Loan<'r, const R: u8> = g::Msg<10, Endpoint<'r, R>>;
    let global = g::seq(
        g::send::<0, 1, g::Msg<7, u32>>(),
        g::par(g::send::<7, 0, Loan<13>>(), g::send::<8, 1, Loan<12>>()),
    );
    json!({"format_version":1, "runtime_binary_sha256":"a".repeat(64),
        "compiled":{"type":"compiled_projection","format_version":1,"task":"6E",
            "roles":{"a":0,"b":1,"c":7,"d":8,"r":13,"s":12},
            "programs":[program(project::<0>(&global)),program(project::<1>(&global)),
                program(project::<7>(&global)),program(project::<8>(&global)),
                program(project::<13>(&global)),program(project::<12>(&global))]}})
}
fn rows(artifact: &Value) -> Vec<Value> {
    vec![
        json!({"direction":"runtime","message":artifact["compiled"]}),
        json!({"direction":"runtime","message":{"type":"protocol_frame","action":"send","frame_id":8,
            "session":6,"frame_label":0,"lane":0,"source":0,"target":1,"payload":[1,2,3]}}),
    ]
}

#[test]
fn unit_frames_require_exactly_zero_bytes_on_the_compiled_edge() -> Result<()> {
    let global = g::send::<0, 1, g::Msg<7, ()>>();
    let artifact = json!({"compiled": {"type":"compiled_projection","format_version":1,"task":"6E",
        "programs":[program(project::<0>(&global)), program(project::<1>(&global))]}});
    let mut evidence = rows(&artifact);
    evidence[1]["message"]["payload"] = json!([]);
    frames(&artifact, &evidence)?;
    for invalid in [json!([1]), Value::Null] {
        evidence[1]["message"]["payload"] = invalid;
        let error = frames(&artifact, &evidence).unwrap_err().to_string();
        assert!(error.contains("unit payload"), "{error}");
    }
    Ok(())
}

#[test]
fn accepted_frame_must_match_its_compiled_header() -> Result<()> {
    let artifact = artifact();
    let original = rows(&artifact);
    let observed = frames(&artifact, &original)?;
    assert_eq!(observed.len(), 1);
    assert_eq!(
        (observed[&8].label, observed[&8].payload),
        (
            7,
            ProjectedPayload::Wire(<u32 as hibana::runtime::wire::WirePayload>::SCHEMA_ID)
        )
    );
    let mut annotated = original.clone();
    annotated[1]["message"]["delegated_role"] = json!(13);
    assert_eq!(frames(&artifact, &annotated)?, observed);
    annotated.push(annotated[1].clone());
    assert!(frames(&artifact, &annotated).is_err());
    for (field, value) in [
        ("frame_label", 65535),
        ("lane", 3),
        ("source", 7),
        ("target", 10),
    ] {
        let mut changed = original.clone();
        for row in &mut changed[1..] {
            row["message"][field] = json!(value);
        }
        assert!(frames(&artifact, &changed).is_err(), "accepted {field}");
    }
    Ok(())
}

#[test]
fn a_new_named_role_task_checks_its_published_inventory_without_another_allow_list() -> Result<()> {
    let mut image = artifact();
    for task in ["10M", "11E"] {
        image["compiled"]["task"] = json!(task);
        assert_eq!(contracts(&image["compiled"])?.len(), 3);
    }
    image["compiled"]["roles"]["extra_named_role"] = json!(42);
    assert!(contracts(&image["compiled"]).is_err());
    image["compiled"]["task"] = json!("unknown");
    assert!(contracts(&image["compiled"]).is_err());
    Ok(())
}

#[test]
fn real_source_inventory_keeps_missing_actors_visible_without_task_role_tables() -> Result<()> {
    use hibana::{Endpoint, g, runtime::program::project};
    type File<'run> = g::Msg<10, Endpoint<'run, 35>>;
    type Request = g::Msg<20, u32>;
    type Reply = g::Msg<21, u32>;
    let global = g::seq(
        g::send::<42, 14, File>(),
        g::seq(g::send::<35, 42, Request>(), g::send::<42, 35, Reply>()),
    );
    let image = json!({"type":"compiled_projection","format_version":1,"task":"9E",
    "programs":[
        {"role":42,"rows":hibana::runtime::tap::projected(&project::<42>(&global)).map(|r|[r.ts(),u32::from(r.id()),u32::from(r.causal_key()),r.arg0(),r.arg1()]).collect::<Vec<_>>()},
        {"role":14,"rows":hibana::runtime::tap::projected(&project::<14>(&global)).map(|r|[r.ts(),u32::from(r.id()),u32::from(r.causal_key()),r.arg0(),r.arg1()]).collect::<Vec<_>>()},
        {"role":35,"rows":hibana::runtime::tap::projected(&project::<35>(&global)).map(|r|[r.ts(),u32::from(r.id()),u32::from(r.causal_key()),r.arg0(),r.arg1()]).collect::<Vec<_>>()},
    ]});
    assert_eq!(contracts(&image)?.len(), 3);
    let mut incomplete = image;
    incomplete["programs"]
        .as_array_mut()
        .unwrap()
        .retain(|p| p["role"] == 14);
    assert!(contracts(&incomplete).is_err());
    Ok(())
}

#[test]
fn a_local_source_operation_needs_a_local_row_but_no_wire_frame() -> Result<()> {
    let global = g::send::<0, 0, g::Msg<1, ()>>();
    let mut compiled = json!({"type":"compiled_projection","format_version":1,"task":"6E",
        "programs":[program(project::<0>(&global))]});
    assert!(contracts(&compiled)?.is_empty());

    // This view's empty local rows agree with a binding to actor 1. Across
    // the whole export no participant actually represents the source action.
    let rows = compiled["programs"][0]["rows"].as_array_mut().unwrap();
    assert_eq!(rows.pop().unwrap()[1], tap::PROJECTED_LOCAL);
    rows[0][0] = json!(0x1_0001_u32);
    rows[1][0] = json!(0);
    rows[1][4] = json!(1);
    rows.push(json!([0, tap::PROJECTED_BINDING, 0, 1, 1]));
    let events = rows.iter().map(tap_event).collect::<Result<Vec<_>>>()?;
    let mut workspace = vec![0; Protocol::workspace_len(&events).unwrap()];
    Protocol::new(&events, &mut workspace).unwrap();
    assert!(contracts(&compiled).is_err());
    Ok(())
}

#[test]
fn an_owned_payload_preserves_the_full_occurrence_and_resource() -> Result<()> {
    let artifact = artifact();
    let mut rows = rows(&artifact);
    let mut headers = contracts(&artifact["compiled"])?;
    // Exercise both bytes of a transport occurrence independently of the global size.
    for (event, wire, owner, target, resource) in [(1, 256u16, 7, 0, 13), (2, 257, 8, 1, 12)] {
        let header = headers[&event];
        headers.insert(wire, header);
        let [hi, lo] = wire.to_be_bytes();
        let m = &mut rows[1]["message"];
        m["frame_label"] = json!(wire);
        m["lane"] = json!(header.lane);
        m["source"] = json!(owner);
        m["target"] = json!(target);
        m["payload"] = json!([resource, hi, lo]);
        let observed = transport(&artifact, &rows, &headers)?;
        assert_eq!(observed.headers[&8].payload.endpoint_role(), Some(resource));
        assert_eq!(observed.deliveries[&(6, wire)], [8]);
        for payload in [
            json!([resource, 0, lo]),
            json!([99, hi, lo]),
            json!([resource, hi, lo, 0]),
        ] {
            let mut changed = rows.clone();
            changed[1]["message"]["payload"] = payload;
            assert!(transport(&artifact, &changed, &headers).is_err());
        }
    }
    Ok(())
}

#[test]
fn all_projected_views_must_cover_the_same_global_and_its_actor_rows() -> Result<()> {
    let original = artifact()["compiled"].clone();
    assert_eq!(contracts(&original)?.len(), 3);
    let mut missing = original.clone();
    missing["programs"].as_array_mut().unwrap().pop();
    assert!(contracts(&missing).is_err());
    let mut missing_recv = original.clone();
    missing_recv["programs"][1]["rows"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(contracts(&missing_recv).is_err());
    for field in [1, 2, 3] {
        let mut wrong = original.clone();
        let alias = wrong["programs"][4]["rows"].as_array_mut().unwrap();
        alias.last_mut().unwrap()[field] = json!(0xffffffffu32);
        assert!(contracts(&wrong).is_err());
    }
    // A whole separately valid view, with the same local wire contract, still
    // cannot stand in for a view exported from a different global.
    let mut divergent = original.clone();
    let other = g::send::<0, 1, g::Msg<7, u32>>();
    divergent["programs"][0] = program(project::<0>(&other));
    assert!(contracts(&divergent).is_err());
    Ok(())
}

#[test]
fn runtime_observation_must_match_the_separately_frozen_projection() -> Result<()> {
    let artifact = artifact();
    let original = rows(&artifact);
    let mut changed = original.clone();
    changed[0]["message"]["programs"][0]["rows"][0][3] = json!(3 << 8 | 7);
    assert!(frames(&artifact, &changed).is_err());
    assert!(frames(&artifact, &original[1..]).is_err());
    let mut duplicate = original.clone();
    duplicate.insert(1, duplicate[0].clone());
    assert!(frames(&artifact, &duplicate).is_err());
    let mut late = original.clone();
    late.swap(0, 1);
    assert!(frames(&artifact, &late).is_err());
    Ok(())
}

#[test]
fn the_projection_artifact_must_match_the_saved_run_receipt() -> Result<()> {
    let directory = std::env::temp_dir().join(format!(
        "choreofix-projection-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&directory)?;
    let artifact = artifact();
    let path = directory.join("projection.json");
    fs::write(&path, serde_json::to_vec(&artifact)?)?;
    let receipt = json!({"runtime_binary_sha256":artifact["runtime_binary_sha256"],
        "compiled_projection_sha256":digest(&path)?});
    fs::write(directory.join("case.json"), serde_json::to_vec(&receipt)?)?;
    let events = directory.join("events.jsonl");
    assert_eq!(load(&events)?.0, artifact);
    let mut wrong = receipt.clone();
    wrong["runtime_binary_sha256"] = json!("b".repeat(64));
    fs::write(directory.join("case.json"), serde_json::to_vec(&wrong)?)?;
    assert!(load(&events).is_err());
    fs::remove_file(directory.join("case.json"))?;
    let versions = json!({"binaries":{"runtime":receipt["runtime_binary_sha256"]},
        "compiled_projection_sha256":receipt["compiled_projection_sha256"]});
    fs::write(
        directory.join("versions.json"),
        serde_json::to_vec(&versions)?,
    )?;
    assert_eq!(load(&events)?.0, artifact);
    let mut case = json!({"versions":versions});
    fs::write(directory.join("case.json"), serde_json::to_vec(&case)?)?;
    assert_eq!(load(&events)?.0, artifact);
    case["versions"]["binaries"]["runtime"] = json!("b".repeat(64));
    fs::write(directory.join("case.json"), serde_json::to_vec(&case)?)?;
    assert!(load(&events).is_err());
    fs::remove_file(directory.join("case.json"))?;
    fs::write(&path, b"{}")?;
    assert!(load(&events).is_err());
    fs::remove_dir_all(directory)?;
    Ok(())
}
