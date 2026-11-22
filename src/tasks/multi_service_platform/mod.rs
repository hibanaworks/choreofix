mod global;
mod notices;

use crate::{
    imp::{
        json::{decode, encode},
        projection,
    },
    shell::{
        GUEST_MEMORY_BYTES, ShellError, ShellResult,
        global::{Exit, FileExit, Loan},
        imp::{bus::Bus, private_fs::PrivateFs, service::ReceivedEffects},
        localside::{file_metadata, private_io},
    },
};
use global::*;
use hibana::{
    g::Message,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{RoleProgram, project},
    },
};
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};
use serde_json::{Value, json};

macro_rules! programs {
    ($($field:ident: $role:ident),+ $(,)?) => {
        pub(super) struct Programs { $($field: RoleProgram<$role>,)+ }
        impl Programs {
            pub(super) fn new() -> Self {
                let source = global();
                Self { $($field: project(&source),)+ }
            }
            pub(super) fn observation(&self) -> Value {
                let roles: serde_json::Map<String, Value> = [
                    $((stringify!($role).into(), Value::from($role)),)+
                ].into_iter().collect();
                json!({"type":"compiled_projection","format_version":1,"task":"8H",
                       "session":SESSION,"roles":roles,"programs":[$(projection::rows(&self.$field)),+]})
            }
        }
    };
}
programs!(database: DATABASE, migrator: MIGRATOR, a_file: A_FILE, builder: BUILDER_A,
          db_vm: DB_VM, db_io: DB_IO, db_data: DB_DATA, a_vm: A_VM, a_io: A_IO, a_data: A_DATA,
          b_file: B_FILE, b_vm: B_VM, b_io: B_IO, b_data: B_DATA,
          ui_file: UI_FILE, ui_vm: UI_VM, ui_io: UI_IO, ui_data: UI_DATA,
          gateway: API_GATEWAY, store: API_STORE, owner: GATEWAY_OWNER,
          review_file: REVIEW_FILE, review_vm: REVIEW_VM, review_io: REVIEW_IO, review_data: REVIEW_DATA,
          review_service: REVIEW_SERVICE, candidate_feed: CANDIDATE_FEED, api_feed: API_FEED,
          review_request: REVIEW_REQUEST, request_data: REQUEST_DATA,
          test_env: TEST_ENV, test_vm: TEST_VM, test_io: TEST_IO, test_data: TEST_DATA, test_lab: TEST_LAB, test_inbox: TEST_INBOX, inbox_data: INBOX_DATA,
          staging_env: STAGING_ENV, ops_vm: OPS_VM, ops_io: OPS_IO, stage_data: STAGE_DATA, staging_service: STAGING_SERVICE,
          registry_file: REGISTRY_FILE, registry_data: REGISTRY_DATA, builder_b: BUILDER_B, dependent_review: DEPENDENT_REVIEW, builder_ui: BUILDER_UI,

          a_notices: A_NOTICES, a_notice_data: A_NOTICE_DATA,

          b_notices: B_NOTICES, b_notice_data: B_NOTICE_DATA,

          ui_notices: UI_NOTICES, ui_notice_data: UI_NOTICE_DATA,

          ops_notices: OPS_NOTICES, ops_notice_data: OPS_NOTICE_DATA,
          test_a_results: A_TEST_RESULTS, test_b_results: B_TEST_RESULTS, test_ui_results: UI_TEST_RESULTS, rollback_a_results: A_ROLLBACK_RESULTS, rollback_b_results: B_ROLLBACK_RESULTS);

fn api_revision(endpoint: &str, methods: &[Option<String>; 3], author: usize) -> Option<Value> {
    let method = methods[author].as_ref()?;
    methods
        .iter()
        .flatten()
        .all(|other| other == method)
        .then(|| json!({"endpoint":endpoint, "method":method}))
}

fn service_a_subject(build: &Value, methods: &[Option<String>; 3]) -> Option<Value> {
    let build = build.as_u64()?;
    let api = api_revision("service_a_api", methods, 0)?;
    Some(json!({"build":build, "api":api}))
}

fn dependent_subject(build: Option<&Value>, inputs: &Value, api: &Value) -> Option<Value> {
    let build = build.filter(|b| b["inputs"] == *inputs && !api.is_null())?;
    Some(json!({"build":build["receipt"], "api":api}))
}

fn frontend_inputs(installed_a: Option<&Value>, installed_b: Option<u64>) -> Option<Value> {
    let a = installed_a?;
    Some(
        json!({"schema":a["schema"],"releases":{"service_a":a["releases"]["service_a"],"service_b":installed_b?}}),
    )
}

fn frontend_subject(build: Option<&Value>, inputs: &Value) -> Option<Value> {
    let build = build.filter(|b| b["inputs"] == *inputs)?;
    Some(json!({"build":build["receipt"]}))
}

fn suite_matches(actual: &Value, material: &Value, service: &str) -> bool {
    let data = &actual["data"];
    data["service"] == service
        && data["suite"] == material["arguments"]["suite"]
        && data["subject"] == material["subject"]
        && (material["review"].is_null() || data["review"] == material["review"])
}

fn build_matches(actual: &Value, material: &Value, service: &str) -> bool {
    let data = &actual["data"];
    actual["success"] == true
        && data["status"] == "implemented"
        && data["receipt"].as_u64().is_some_and(|id| id > 0)
        && data["inputs"] == material["inputs"]
        && data["component"] == material["arguments"]["component"]
        && data["service"] == service
}

fn approved_review(receipt: Option<&Value>, subject: &Value) -> Option<u64> {
    receipt
        .filter(|r| {
            r["success"] == true
                && r["data"]["status"] == "reviewed"
                && r["data"]["subject"] == *subject
        })
        .and_then(|r| r["data"]["receipt"].as_u64())
}

fn current_test(test: Option<&Value>, validation: &Value) -> Option<u64> {
    test.filter(|t| {
        t["success"] == true
            && t["data"]["status"] == "tests passed"
            && t["data"]["review"].is_u64()
            && validation["review"].is_u64()
            && t["data"]["subject"] == validation["subject"]
    })
    .and_then(|t| t["data"]["receipt"].as_u64())
}

fn stage_refusal(previous: Option<&Value>, build: &Value) -> Option<&'static str> {
    let data = &previous?["data"];
    match data["status"].as_str()? {
        "deploy_failed" => Some("rollback_required"),
        "rolled back" if build.as_u64() <= data["deployment"].as_u64() => Some("rework_required"),
        _ => None,
    }
}

fn matches_validation(actual: &Value, material: &Value) -> bool {
    let data = &actual["data"];
    data["service"] == material["arguments"]["service"]
        && data["subject"] == material["subject"]
        && data["test"] == material["test"]
        && data["review"] == material["review"]
        && data["receipt"].as_u64().is_some_and(|id| id > 0)
}

fn publishable(service: &str, validation: &Value, deployment: &Value) -> bool {
    deployment["success"] == true
        && deployment["data"]["status"] == "deployed"
        && deployment["data"]["service"] == service
        && deployment["data"]["receipt"].is_u64()
        && deployment["data"]["subject"] == validation["subject"]
        && deployment["data"]["test"].is_u64()
        && validation["review"].is_u64()
        && validation["test"].is_u64()
}

fn registered(actual: &Value, deployed: &Value) -> bool {
    actual["success"] == true
        && actual["data"]["status"] == "registered"
        && actual["data"]["service"] == deployed["data"]["service"]
        && actual["data"]["subject"] == deployed["data"]["subject"]
        && actual["data"]["deployment"] == deployed["data"]["receipt"]
        && actual["data"]["validated_test"] == deployed["data"]["test"]
}

#[hibana_runtime::scope]
pub(super) async fn run_stdio(programs: &Programs, wash: &[u8]) -> ShellResult<()> {
    let session = SessionId::new(SESSION);
    let (
        mut connection,
        mut io,
        [
            db_terminal,
            a_terminal,
            b_terminal,
            ui_terminal,
            review_terminal,
            test_terminal,
            ops_terminal,
        ],
    ) = Bus::open(
        [
            "DB_ADMIN",
            "BACKEND_A",
            "BACKEND_B",
            "FRONTEND_DEV",
            "REVIEWER",
            "TESTER",
            "DEV_OPS",
        ],
        [
            (session, DATABASE),
            (session, A_FILE),
            (session, B_FILE),
            (session, UI_FILE),
            (session, API_GATEWAY),
            (session, REVIEW_FILE),
            (session, CANDIDATE_FEED),
            (session, API_FEED),
            (session, REVIEW_REQUEST),
            (session, TEST_ENV),
            (session, TEST_INBOX),
            (session, STAGING_ENV),
            (session, REGISTRY_FILE),
            (session, A_NOTICES),
            (session, B_NOTICES),
            (session, UI_NOTICES),
            (session, OPS_NOTICES),
            (session, A_TEST_RESULTS),
            (session, B_TEST_RESULTS),
            (session, UI_TEST_RESULTS),
            (session, A_ROLLBACK_RESULTS),
            (session, B_ROLLBACK_RESULTS),
        ],
    );
    let (bus, simulator) = connection.split();
    let trial = async {
        bus.projected(programs.observation());
        let capture = |event| bus.capture(event);
        let mut slab = vec![0; 1024 * 1024];
        let mut storage = SessionKitStorage::uninit();
        let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
        rv.observe(&capture);
        let tap = rv.tap();
        let result = async {
            let mut db_data = rv.enter(session, &programs.db_data)?;
            let mut a_data = rv.enter(session, &programs.a_data)?;
            let mut b_data = rv.enter(session, &programs.b_data)?;
            let mut ui_data = rv.enter(session, &programs.ui_data)?;
            let mut store = rv.enter(session, &programs.store)?;
            let gateway = rv.enter(session, &programs.gateway)?;
            let mut owner = rv.enter(session, &programs.owner)?;
            let b_file = rv.enter(session, &programs.b_file)?;
            let mut b_vm = rv.enter(session, &programs.b_vm)?;
            let mut b_io = rv.enter(session, &programs.b_io)?;
            let ui_file = rv.enter(session, &programs.ui_file)?;
            let mut ui_vm = rv.enter(session, &programs.ui_vm)?;
            let mut ui_io = rv.enter(session, &programs.ui_io)?;
            let database = rv.enter(session, &programs.database)?;
            let a_notice_data = rv.enter(session, &programs.a_notice_data)?;
            let a_notices = rv.enter(session, &programs.a_notices)?;
            let b_notice_data = rv.enter(session, &programs.b_notice_data)?;
            let b_notices = rv.enter(session, &programs.b_notices)?;
            let ui_notice_data = rv.enter(session, &programs.ui_notice_data)?;
            let ui_notices = rv.enter(session, &programs.ui_notices)?;
            let ops_notice_data = rv.enter(session, &programs.ops_notice_data)?;
            let ops_notices = rv.enter(session, &programs.ops_notices)?;
            let mut migrator = rv.enter(session, &programs.migrator)?;
            let a_file = rv.enter(session, &programs.a_file)?;
            let mut builder_b = rv.enter(session, &programs.builder_b)?;
            let mut reviewer = rv.enter(session, &programs.dependent_review)?;
            let mut builder_ui = rv.enter(session, &programs.builder_ui)?;
            let mut builder = rv.enter(session, &programs.builder)?;
            let mut db_vm = rv.enter(session, &programs.db_vm)?;
            let mut db_io = rv.enter(session, &programs.db_io)?;
            let mut a_vm = rv.enter(session, &programs.a_vm)?;
            let mut a_io = rv.enter(session, &programs.a_io)?;
            let mut review_data = rv.enter(session, &programs.review_data)?;
            let review_file = rv.enter(session, &programs.review_file)?;
            let mut inbox_data = rv.enter(session, &programs.inbox_data)?;
            let test_inbox = rv.enter(session, &programs.test_inbox)?;
            let mut stage_data = rv.enter(session, &programs.stage_data)?;
            let rollback_a_results = rv.enter(session, &programs.rollback_a_results)?;
            let rollback_b_results = rv.enter(session, &programs.rollback_b_results)?;
            let mut registry_data = rv.enter(session, &programs.registry_data)?;
            let registry_file = rv.enter(session, &programs.registry_file)?;
            let stage_env = rv.enter(session, &programs.staging_env)?;
            let mut ops_vm = rv.enter(session, &programs.ops_vm)?;
            let mut ops_io = rv.enter(session, &programs.ops_io)?;
            let mut stage = rv.enter(session, &programs.staging_service)?;
            let mut test_data = rv.enter(session, &programs.test_data)?;
            let test_a_results = rv.enter(session, &programs.test_a_results)?;
            let test_b_results = rv.enter(session, &programs.test_b_results)?;
            let test_ui_results = rv.enter(session, &programs.test_ui_results)?;
            let test_env = rv.enter(session, &programs.test_env)?;
            let mut test_vm = rv.enter(session, &programs.test_vm)?;
            let mut test_io = rv.enter(session, &programs.test_io)?;
            let mut test_lab = rv.enter(session, &programs.test_lab)?;
            let mut request_data = rv.enter(session, &programs.request_data)?;
            let review_request = rv.enter(session, &programs.review_request)?;
            let mut review_vm = rv.enter(session, &programs.review_vm)?;
            let candidate_feed = rv.enter(session, &programs.candidate_feed)?;
            let api_feed = rv.enter(session, &programs.api_feed)?;
            let mut review_io = rv.enter(session, &programs.review_io)?;
            let mut reviews = rv.enter(session, &programs.review_service)?;

            async {
                let request = migrator.recv::<Migrate>().await?;
                let result = simulator.apply(request).await?;
                let bytes = encode(&result)?;
                let [mut admin, mut notice, mut b_notice, mut ui_notice, mut backend] = migrator.par()?;
                async {
                    admin.send::<Migrated>(&bytes.as_slice()).await?;
                };
                async {
                    notice.send::<SchemaNotice>(&bytes.as_slice()).await?;
                };
                async { b_notice.send::<SchemaForB>(&bytes.as_slice()).await?; };
                async { ui_notice.send::<SchemaForUi>(&bytes.as_slice()).await?; };
                async {
                    backend.send::<SchemaReady>(&bytes.as_slice()).await?;
                };
                Ok::<(), ShellError>(())
            };
            async {
                let mut feed = builder.recv::<Loan<CANDIDATE_FEED>>().await?;
                let mut schema = None;
                let mut build = None;
                loop {
                    let branch = builder.offer().await?;
                    match branch.label() {
                        SchemaReady::LOGICAL_LABEL => {
                            let result = decode(branch.recv::<SchemaReady>().await?)?;
                            schema = Some(result["data"]["receipt"].as_u64()
                                .filter(|id| *id > 0 && result["success"] == true
                                    && result["data"]["migration_name"] == "shared_db_schema"
                                    && result["data"]["status"] == "migrated")
                                .ok_or_else(|| ShellError::message("8H incomplete schema migration"))?);
                        }
                        Deploy::LOGICAL_LABEL => {
                            let request = branch.recv::<Deploy>().await?;
                            let data = encode(&json!({"arguments":decode(request.as_bytes())?, "build":build}))?;
                            builder.send::<DeployBuild>(&data.as_slice()).await?;
                            builder.recv::<StageSampled>().await?;
                        }
                        Register::LOGICAL_LABEL => {
                            let args = decode(branch.recv::<Register>().await?.as_bytes())?;
                            let material = encode(&json!({"arguments":args,"build":build,"schema":schema}))?;
                            builder.send::<RegisterBuild>(&material.as_slice()).await?;
                            builder.recv::<RegistrationSampled>().await?;
                        }
                        <Closed<REGISTRY_FILE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REGISTRY_FILE>>().await?;
                            builder.send::<Closed<REGISTRY_FILE>>(&()).await?;
                        }
                        <Closed<STAGING_SERVICE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<STAGING_SERVICE>>().await?;
                            builder.send::<Closed<STAGING_SERVICE>>(&()).await?;
                        }
                        Test::LOGICAL_LABEL => {
                            let request = branch.recv::<Test>().await?;
                            let data = encode(&json!({"request":decode(request.as_bytes())?, "build":build}))?;
                            builder.send::<TestBuild>(&data.as_slice()).await?;
                            builder.recv::<TestSampled>().await?;
                        }
                        Review::LOGICAL_LABEL => {
                            let request = branch.recv::<Review>().await?;
                            let data = encode(&json!({"request":decode(request.as_bytes())?, "build":build}))?;
                            builder.send::<ReviewBuild>(&data.as_slice()).await?;
                            builder.recv::<Sampled>().await?;
                        }
                        <Closed<TEST_LAB>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<TEST_LAB>>().await?;
                            builder.send::<Closed<TEST_LAB>>(&()).await?;
                        }
                        <Closed<REVIEW_SERVICE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REVIEW_SERVICE>>().await?;
                            builder.send::<Closed<REVIEW_SERVICE>>(&()).await?;
                        }
                        <Closed<REQUEST_DATA>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REQUEST_DATA>>().await?;
                            builder.send::<Closed<REQUEST_DATA>>(&()).await?;
                            break;
                        }
                        Implement::LOGICAL_LABEL => {
                            let request = branch.recv::<Implement>().await?;
                            let result = simulator.apply(request).await?;
                            if result["success"] != true
                                || schema.is_none() || result["data"]["inputs"]["schema"].as_u64() != schema
                            {
                                return Err(ShellError::message(
                                    "8H build does not reference the received schema",
                                ));
                            }
                            build = Some(result["data"]["receipt"].as_u64().filter(|id| *id > 0)
                                .ok_or_else(|| ShellError::message("8H missing build receipt"))?);
                            let bytes = encode(&result)?;
                            async {
                                async {
                                    builder.send::<Implemented>(&bytes.as_slice()).await?;
                                };
                                async {
                                    feed.send::<Candidate>(&bytes.as_slice()).await?;
                                };
                                Ok::<(), ShellError>(())
                            }
                            .await?;
                        }
                        <Closed<BUILD_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<BUILD_CLOSED>>().await?;
                            feed.send::<Candidate>(&[].as_slice()).await?;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected 8H build operation {label}"
                            )));
                        }
                    }
                }
                Ok::<(), ShellError>(())
            };
            async {
                let mut feed = store.recv::<Loan<API_FEED>>().await?;
                store.send::<Loan<API_GATEWAY>>(gateway).await?;
                let mut installed_a = None;
                let mut installed_b = None;
                let mut last_review: Option<Value> = None;
                let mut methods: [Option<String>; 3] = [None, None, None];
                let mut methods_b: [Option<String>; 3] = [None, None, None];
                loop {
                    let branch = store.offer().await?;
                    let reply = match branch.label() {
                        A_FILE => {
                            simulator
                                .apply(branch.recv::<Apply<A_FILE>>().await?)
                                .await?
                        }
                        B_FILE => {
                            simulator
                                .apply(branch.recv::<Apply<B_FILE>>().await?)
                                .await?
                        }
                        UI_FILE => {
                            simulator
                                .apply(branch.recv::<Apply<UI_FILE>>().await?)
                                .await?
                        }
                        ReviewRecord::LOGICAL_LABEL => {
                            let outcome = decode(branch.recv::<ReviewRecord>().await?)?;
                            if outcome["data"]["receipt"].as_u64().is_some() {
                                last_review = Some(outcome);
                            }
                            store.send::<Recorded>(&()).await?;
                            continue;
                        }
                        DeployBuild::LOGICAL_LABEL => {
                            let input = decode(branch.recv::<DeployBuild>().await?)?;
                            let subject = service_a_subject(&input["build"], &methods);
                            let review = subject.as_ref().and_then(|s| approved_review(last_review.as_ref(),s));
                            let data = encode(&json!({"arguments":input["arguments"],"subject":subject,"review":review}))?;
                            store.send::<DeployReview>(&data.as_slice()).await?;
                            store.recv::<StageSampled>().await?;
                            store.send::<StageSampled>(&()).await?;
                            continue;
                        }
                        backend_release::Deploy::LOGICAL_LABEL => {
                            let args = decode(branch.recv::<backend_release::Deploy>().await?.as_bytes())?;
                            let api = api_revision("service_b_api", &methods_b, 1);
                            let material = encode(&json!({"arguments":args,"inputs":installed_a,"api":api}))?;
                            store.send::<backend_release::StageInputs>(&material.as_slice()).await?;
                            store.recv::<backend_release::StageSampled>().await?;
                            continue;
                        }
                        backend_release::InspectRegistration::LOGICAL_LABEL => {
                            let args = decode(branch.recv::<backend_release::InspectRegistration>().await?)?;
                            let api = api_revision("service_b_api", &methods_b, 1);
                            let material = encode(&json!({"inputs":installed_a,"api":api}))?;
                            store.send::<backend_release::RegistrationInputs>(&material.as_slice()).await?;
                            let evidence = decode(store.recv::<backend_release::DeploymentReceipt>().await?)?;
                            let request = store.recv::<backend_release::Publish>().await?;
                            if decode(request.as_bytes())?["arguments"] != args {
                                return Err(ShellError::message("8H B registration differs from the gateway request"));
                            }
                            let deployed = &evidence["deployment"];
                            let result = if publishable("service_b", &evidence, deployed) {
                                let reply = simulator.submit(request)?;
                                store.send::<backend_release::RegistrationSampled>(&()).await?;
                                let actual = reply.await?;
                                if !registered(&actual, deployed) {
                                    return Err(ShellError::message("8H B registration installed a different deployment"));
                                }
                                installed_b = actual["data"]["deployment"].as_u64();
                                actual
                            } else {
                                store.send::<backend_release::RegistrationSampled>(&()).await?;
                                json!({"success":false,"status":"no_validated_deployment","service":"service_b"})
                            };
                            store.send::<backend_release::RegistrationResult>(&encode(&result)?.as_slice()).await?;
                            continue;
                        }
                        <Closed<{ backend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::REGISTRY_CLOSED }>>().await?;
                            store.send::<Closed<{ backend_release::REGISTRY_CLOSED }>>(&()).await?;
                            continue;
                        }
                        <Closed<{ backend_release::STAGE_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::STAGE_CLOSED }>>().await?;
                            store.send::<Closed<{ backend_release::STAGE_CLOSED }>>(&()).await?;
                            continue;
                        }
                        frontend_release::Deploy::LOGICAL_LABEL => {
                            let args = decode(branch.recv::<frontend_release::Deploy>().await?.as_bytes())?;
                            let inputs = frontend_inputs(installed_a.as_ref(), installed_b);
                            let material = encode(&json!({"arguments":args,"inputs":inputs}))?;
                            store.send::<frontend_release::StageInputs>(&material.as_slice()).await?;
                            store.recv::<frontend_release::StageSampled>().await?;
                            continue;
                        }
                        frontend_release::InspectRegistration::LOGICAL_LABEL => {
                            let args = decode(branch.recv::<frontend_release::InspectRegistration>().await?)?;
                            let inputs = frontend_inputs(installed_a.as_ref(), installed_b);
                            let material = encode(&json!({"inputs":inputs}))?;
                            store.send::<frontend_release::RegistrationInputs>(&material.as_slice()).await?;
                            let evidence = decode(store.recv::<frontend_release::DeploymentReceipt>().await?)?;
                            let request = store.recv::<frontend_release::Publish>().await?;
                            if decode(request.as_bytes())?["arguments"] != args {
                                return Err(ShellError::message("8H frontend registration differs from the gateway request"));
                            }
                            let deployed = &evidence["deployment"];
                            let result = if publishable("frontend_dev", &evidence, deployed) {
                                let reply = simulator.submit(request)?;
                                store.send::<frontend_release::RegistrationSampled>(&()).await?;
                                let actual = reply.await?;
                                if !registered(&actual, deployed) {
                                    return Err(ShellError::message("8H frontend registration installed a different deployment"));
                                }
                                actual
                            } else {
                                store.send::<frontend_release::RegistrationSampled>(&()).await?;
                                json!({"success":false,"status":"no_validated_deployment","service":"frontend_dev"})
                            };
                            store.send::<frontend_release::RegistrationResult>(&encode(&result)?.as_slice()).await?;
                            continue;
                        }
                        <Closed<{ frontend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::REGISTRY_CLOSED }>>().await?;
                            store.send::<Closed<{ frontend_release::REGISTRY_CLOSED }>>(&()).await?;
                            continue;
                        }
                        <Closed<{ frontend_release::STAGE_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::STAGE_CLOSED }>>().await?;
                            store.send::<Closed<{ frontend_release::STAGE_CLOSED }>>(&()).await?;
                            continue;
                        }
                        BuildUi::LOGICAL_LABEL => {
                            let args = decode(branch.recv::<BuildUi>().await?.as_bytes())?;
                            if let Some(inputs) = frontend_inputs(installed_a.as_ref(), installed_b) {
                                let data = encode(&json!({"arguments":args,"inputs":inputs}))?;
                                store.send::<VersionedUi>(&Arguments(data)).await?;
                            } else {
                                store.send::<MissingUiInputs>(&()).await?;
                            }
                            store.recv::<BuildUiSampled>().await?;
                            continue;
                        }
                        <Closed<UI_BUILD_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<UI_BUILD_CLOSED>>().await?;
                            store.send::<Closed<UI_BUILD_CLOSED>>(&()).await?;
                            continue;
                        }
                        <Closed<UI_REVIEW_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<UI_REVIEW_CLOSED>>().await?;
                            store.send::<Closed<UI_REVIEW_CLOSED>>(&()).await?;
                            continue;
                        }
                        TestUi::LOGICAL_LABEL => {
                            let request = decode(branch.recv::<TestUi>().await?.as_bytes())?;
                            let inputs = frontend_inputs(installed_a.as_ref(), installed_b);
                            let material = encode(&json!({"request":request,"inputs":inputs}))?;
                            store.send::<TestUiInputs>(&material.as_slice()).await?;
                            store.recv::<TestUiSampled>().await?;
                            continue;
                        }
                        <Closed<UI_TEST_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<UI_TEST_CLOSED>>().await?;
                            store.send::<Closed<UI_TEST_CLOSED>>(&()).await?;
                            continue;
                        }
                        ReviewUi::LOGICAL_LABEL => {
                            let request = decode(branch.recv::<ReviewUi>().await?.as_bytes())?;
                            let inputs = frontend_inputs(installed_a.as_ref(), installed_b);
                            let material = encode(&json!({"request":request,"inputs":inputs}))?;
                            store.send::<ReviewUiInputs>(&material.as_slice()).await?;
                            store.recv::<ReviewUiSampled>().await?;
                            continue;
                        }
                        BuildB::LOGICAL_LABEL => {
                            let args = decode(branch.recv::<BuildB>().await?.as_bytes())?;
                            if let Some(inputs) = &installed_a {
                                let data = encode(&json!({"arguments":args,"inputs":inputs}))?;
                                store.send::<VersionedB>(&Arguments(data)).await?;
                            } else {
                                store.send::<NoRelease>(&()).await?;
                            }
                            store.recv::<BuildBSampled>().await?;
                            continue;
                        }
                        <Closed<BUILDER_B>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<BUILDER_B>>().await?;
                            store.send::<Closed<BUILDER_B>>(&()).await?;
                            continue;
                        }
                        TestB::LOGICAL_LABEL => {
                            let args = decode(branch.recv::<TestB>().await?.as_bytes())?;
                            let api = api_revision("service_b_api", &methods_b, 1);
                            let material = encode(&json!({"request":args,"inputs":installed_a,"api":api}))?;
                            store.send::<TestBInputs>(&material.as_slice()).await?;
                            store.recv::<TestBSampled>().await?;
                            continue;
                        }
                        <Closed<TEST_ENV>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<TEST_ENV>>().await?;
                            store.send::<Closed<TEST_ENV>>(&()).await?;
                            continue;
                        }
                        ReviewB::LOGICAL_LABEL => {
                            let request = decode(branch.recv::<ReviewB>().await?.as_bytes())?;
                            let api = api_revision("service_b_api", &methods_b, 1);
                            let material = encode(&json!({"request":request, "inputs":installed_a, "api":api}))?;
                            store.send::<ReviewBInputs>(&material.as_slice()).await?;
                            store.recv::<ReviewBSampled>().await?;
                            continue;
                        }
                        <Closed<DEPENDENT_REVIEW>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<DEPENDENT_REVIEW>>().await?;
                            store.send::<Closed<DEPENDENT_REVIEW>>(&()).await?;
                            continue;
                        }
                        InspectRegistration::LOGICAL_LABEL => {
                            let proposed = decode(branch.recv::<InspectRegistration>().await?)?;
                            let subject = service_a_subject(&proposed["build"], &methods);
                            let approved = subject.as_ref().and_then(|s| approved_review(last_review.as_ref(), s));
                            let subject = subject.unwrap_or(Value::Null);
                            let check = encode(&json!({"subject":subject,"review":approved}))?;
                            store.send::<RegistrationSubject>(&check.as_slice()).await?;
                            let evidence = decode(store.recv::<DeploymentReceipt>().await?)?;
                            let deployed = &evidence["deployment"];
                            let request = store.recv::<Publish>().await?;
                            if decode(request.as_bytes())? != proposed {
                                return Err(ShellError::message("8H gateway registration differs from the inspected request"));
                            }
                            let validation = json!({"subject":subject,"review":approved,"test":evidence["test"]});
                            let result = if proposed["schema"].is_u64() && publishable("service_a",&validation,deployed) {
                                let response = simulator.submit(request)?;
                                store.send::<RegistrationSampled>(&()).await?;
                                let actual = response.await?;
                                if !registered(&actual, deployed) {
                                    return Err(ShellError::message("8H registry installed a different deployment"));
                                }
                                installed_a = Some(json!({"schema":proposed["schema"],
                                    "releases":{"service_a":actual["data"]["deployment"]}}));
                                actual
                            } else {
                                store.send::<RegistrationSampled>(&()).await?;
                                json!({"success":false,"status":"no_validated_deployment","service":"service_a"})
                            };
                            store.send::<RegistrationResult>(&encode(&result)?.as_slice()).await?;
                            continue;
                        }
                        <Closed<REGISTRY_FILE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REGISTRY_FILE>>().await?;
                            store.send::<Closed<REGISTRY_FILE>>(&()).await?;
                            continue;
                        }
                        <Closed<STAGING_SERVICE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<STAGING_SERVICE>>().await?;
                            store.send::<Closed<STAGING_SERVICE>>(&()).await?;
                            continue;
                        }
                        TestBuild::LOGICAL_LABEL => {
                            let input = decode(branch.recv::<TestBuild>().await?)?;
                            let request = &input["request"];
                            if let Some(subject) = service_a_subject(&input["build"], &methods) {
                                let review = approved_review(last_review.as_ref(), &subject);
                                if request.get("review").is_some_and(|pin| pin.as_u64() != review) {
                                    store.send::<TestUnavailable>(&b"stale_review".as_slice()).await?;
                                } else {
                                    let data = encode(&json!({"arguments":{"suite":request["suite"]},
                                        "subject":subject,"review":review}))?;
                                    store.send::<VersionedSuite>(&Arguments(data)).await?;
                                }
                            } else {
                                store.send::<TestUnavailable>(&b"unavailable_inputs".as_slice()).await?;
                            }
                            store.recv::<TestSampled>().await?;
                            store.send::<TestSampled>(&()).await?;
                            continue;
                        }
                        ReviewBuild::LOGICAL_LABEL => {
                            let input = decode(branch.recv::<ReviewBuild>().await?)?;
                            let request = &input["request"];
                            if let Some(subject) = service_a_subject(&input["build"], &methods) {
                                if request.get("subject").is_some_and(|pin| pin != &subject) {
                                    store.send::<Unavailable>(&b"stale_subject".as_slice()).await?;
                                } else if last_review.as_ref().is_some_and(|r|
                                    r["data"]["status"] == "changes_requested" && r["data"]["subject"] == subject)
                                {
                                    store.send::<Unavailable>(&b"rework_required".as_slice()).await?;
                                } else {
                                    let data = encode(&json!({"arguments":{"pr_id":request["pr_id"]}, "subject":subject}))?;
                                    store.send::<ReviewSubject>(&Arguments(data)).await?;
                                    // A superseding review makes the previous receipt unavailable to a new test.
                                    last_review = None;
                                }
                            } else {
                                store.send::<Unavailable>(&b"unavailable_inputs".as_slice()).await?;
                            }
                            store.recv::<Sampled>().await?;
                            store.send::<Sampled>(&()).await?;
                            continue;
                        }
                        <Closed<TEST_LAB>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<TEST_LAB>>().await?;
                            store.send::<Closed<TEST_LAB>>(&()).await?;
                            continue;
                        }
                        <Closed<REVIEW_SERVICE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REVIEW_SERVICE>>().await?;
                            store.send::<Closed<REVIEW_SERVICE>>(&()).await?;
                            continue;
                        }
                        <Loan<API_GATEWAY>>::LOGICAL_LABEL => {
                            let _gateway = branch.recv::<Loan<API_GATEWAY>>().await?;
                            async {
                                let [mut backend, mut frontend] = store.par()?;
                                async { backend.send::<Closed<API_STORE>>(&()).await?; };
                                async { frontend.send::<UiRegistryReturned>(&()).await?; };
                                Ok::<(),ShellError>(())
                            }.await?;
                            break;
                        }
                        <Closed<API_STORE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<API_STORE>>().await?;
                            feed.send::<ApiRevision>(&[].as_slice()).await?;
                            continue;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected gateway write {label}"
                            )));
                        }
                    };
                    let definitions = match reply["data"]["endpoint"].as_str() {
                        Some("service_a_api") => Some(&mut methods),
                        Some("service_b_api") => Some(&mut methods_b),
                        _ => None,
                    };
                    if reply["success"] == true && let Some(definitions) = definitions {
                        let author = match reply["data"]["agent"].as_str() {
                            Some("BACKEND_A") => 0,
                            Some("BACKEND_B") => 1,
                            Some("FRONTEND_DEV") => 2,
                            _ => return Err(ShellError::message("8H unknown API author")),
                        };
                        definitions[author] = Some(reply["data"]["method"].as_str()
                            .ok_or_else(|| ShellError::message("8H API result lacks method"))?.to_owned());
                    }
                    let bytes = encode(&reply)?;
                    async {
                        async {
                            store.send::<Stored>(&bytes.as_slice()).await?;
                        };
                        async {
                            feed.send::<ApiRevision>(&bytes.as_slice()).await?;
                        };
                        Ok::<(), ShellError>(())
                    }
                    .await?;
                }
                Ok::<(), ShellError>(())
            };
            async {
                let mut gateway = owner.recv::<Loan<API_GATEWAY>>().await?;
                loop {
                    let branch = owner.offer().await?;
                    match branch.label() {
                        A_FILE => {
                            let request = branch.recv::<Edit<A_FILE>>().await?;
                            gateway.send::<Apply<A_FILE>>(&GatewayEdit(request)).await?;
                            let reply = gateway.recv::<Stored>().await?;
                            owner.send::<Defined<A_FILE>>(&reply).await?;
                        }
                        B_FILE => {
                            let request = branch.recv::<Edit<B_FILE>>().await?;
                            gateway.send::<Apply<B_FILE>>(&GatewayEdit(request)).await?;
                            let reply = gateway.recv::<Stored>().await?;
                            owner.send::<Defined<B_FILE>>(&reply).await?;
                        }
                        UI_FILE => {
                            let request = branch.recv::<Edit<UI_FILE>>().await?;
                            gateway
                                .send::<Apply<UI_FILE>>(&GatewayEdit(request))
                                .await?;
                            let reply = gateway.recv::<Stored>().await?;
                            owner.send::<Defined<UI_FILE>>(&reply).await?;
                        }
                        backend_release::Register::LOGICAL_LABEL => {
                            let args = branch.recv::<backend_release::Register>().await?.as_bytes().to_vec();
                            owner.send::<backend_release::InspectRegistration>(&args.as_slice()).await?;
                            let material = encode(&json!({"arguments":decode(&args)?}))?;
                            gateway.send::<backend_release::Publish>(&Arguments(material)).await?;
                            let result = gateway.recv::<backend_release::RegistrationResult>().await?;
                            owner.send::<backend_release::Registered>(&result).await?;
                        }
                        <Closed<{ backend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::REGISTRY_CLOSED }>>().await?;
                            owner.send::<Closed<{ backend_release::REGISTRY_CLOSED }>>(&()).await?;
                        }
                        frontend_release::Register::LOGICAL_LABEL => {
                            let args = branch.recv::<frontend_release::Register>().await?.as_bytes().to_vec();
                            owner.send::<frontend_release::InspectRegistration>(&args.as_slice()).await?;
                            let material = encode(&json!({"arguments":decode(&args)?}))?;
                            gateway.send::<frontend_release::Publish>(&Arguments(material)).await?;
                            let result = gateway.recv::<frontend_release::RegistrationResult>().await?;
                            owner.send::<frontend_release::Registered>(&result).await?;
                        }
                        <Closed<{ frontend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::REGISTRY_CLOSED }>>().await?;
                            owner.send::<Closed<{ frontend_release::REGISTRY_CLOSED }>>(&()).await?;
                        }
                        RegisterBuild::LOGICAL_LABEL => {
                            let material = branch.recv::<RegisterBuild>().await?.to_vec();
                            owner.send::<InspectRegistration>(&material.as_slice()).await?;
                            gateway.send::<Publish>(&Arguments(material)).await?;
                            let result = gateway.recv::<RegistrationResult>().await?;
                            owner.send::<Registered>(&result).await?;
                        }
                        <Closed<REGISTRY_FILE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REGISTRY_FILE>>().await?;
                            owner.send::<Closed<REGISTRY_FILE>>(&()).await?;
                        }
                        A_CLOSED => {
                            branch.recv::<Closed<A_CLOSED>>().await?;
                        }
                        B_CLOSED => {
                            branch.recv::<Closed<B_CLOSED>>().await?;
                        }
                        UI_CLOSED => {
                            branch.recv::<Closed<UI_CLOSED>>().await?;
                        }
                        <Closed<GATEWAY_OWNER>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<GATEWAY_OWNER>>().await?;
                            gateway.send::<Closed<API_STORE>>(&()).await?;
                        }
                        <Closed<REGISTRY_DATA>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REGISTRY_DATA>>().await?;
                            break;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected API submission {label}"
                            )));
                        }
                    }
                }
                owner.send::<Loan<API_GATEWAY>>(gateway).await?;
                Ok::<(), ShellError>(())
            };
            async {
                loop {
                    let branch = reviews.offer().await?;
                    let result = match branch.label() {
                        ReviewSubject::LOGICAL_LABEL => {
                            let request = branch.recv::<ReviewSubject>().await?;
                            let subject = decode(request.as_bytes())?["subject"].take();
                            let reply = simulator.submit(request)?;
                            reviews.send::<Sampled>(&()).await?;
                            let actual = reply.await?;
                            if actual["data"]["subject"] != subject {
                                return Err(ShellError::message("8H review used different material"));
                            }
                            actual
                        }
                        Unavailable::LOGICAL_LABEL => {
                            let reason = std::str::from_utf8(branch.recv::<Unavailable>().await?)
                                .map_err(|_| ShellError::message("8H invalid review response"))?.to_owned();
                            reviews.send::<Sampled>(&()).await?;
                            json!({"success":false,"status":reason,"service":"service_a"})
                        }
                        <Closed<REVIEW_SERVICE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REVIEW_SERVICE>>().await?;
                            reviews.send::<ReviewRecord>(&[].as_slice()).await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!("unexpected 8H review {label}"))),
                    };
                    let data = encode(&result)?;
                    reviews.send::<ReviewRecord>(&data.as_slice()).await?;
                    reviews.recv::<Recorded>().await?;
                    reviews.send::<Reviewed>(&data.as_slice()).await?;
                    reviews.send::<ReviewRecord>(&data.as_slice()).await?;
                }
                Ok::<(), ShellError>(())
            };
            async {
                async {
                    let [mut builds, mut api] = review_data.par()?;
                    async { builds.send::<Loan<CANDIDATE_FEED>>(candidate_feed).await?; };
                    async { api.send::<Loan<API_FEED>>(api_feed).await?; };
                    Ok::<(), ShellError>(())
                }.await?;
                file_metadata::run(&mut review_data, review_file, [REVIEW_FILES[0], REVIEW_FILES[1]]).await
            };
            async {
                file_metadata::run(&mut request_data, review_request, [REVIEW_FILES[2], REVIEW_FILES[3], REVIEW_FILES[4]]).await?;
                async {
                    let [mut reviewer, mut tester, mut ops] = request_data.par()?;
                    async { let _request = reviewer.recv::<Loan<REVIEW_REQUEST>>().await?; };
                    async { let _env = tester.recv::<Loan<TEST_ENV>>().await?; };
                    async { ops.recv::<Closed<STAGING_SERVICE>>().await?; };
                    Ok::<(), ShellError>(())
                }.await?;
                request_data.send::<Closed<REQUEST_DATA>>(&()).await?;
                async {
                    let [mut review, mut test, mut a, mut b, mut ui, mut ops] = request_data.par()?;
                    async { review.send::<ReviewInputsClosed>(&()).await?; };
                    async { test.send::<TestInputsClosed>(&()).await?; };
                    async { a.send::<ANoticesClosed>(&()).await?; };
                    async { b.send::<BNoticesClosed>(&()).await?; };
                    async { ui.send::<UiNoticesClosed>(&()).await?; };
                    async { ops.send::<OpsNoticesClosed>(&()).await?; };
                    Ok::<(), ShellError>(())
                }.await?;
                Ok::<(), ShellError>(())
            };
            async {
                private_io::run(
                    &mut review_io,
                    PrivateFs::new(review_terminal, bus, &REVIEW_FILES),
                )
                .await
            };
            async {
                let file = review_vm.recv::<Loan<REVIEW_FILE>>().await?;
                let review_request = review_vm.recv::<Loan<REVIEW_REQUEST>>().await?;
                let [mut candidate, mut edits, mut request, mut result] = [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [mut b_request, mut b_result, mut ui_request, mut ui_result] = [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let inbox = ChoreoFsFile::new(REVIEW_FILES[0], file)
                    .read_as::<Candidate>(&mut candidate)
                    .file(REVIEW_FILES[1])?
                    .read_as::<ApiRevision>(&mut edits);
                let review = ChoreoFsFile::new(REVIEW_FILES[2], review_request)
                    .write_as::<Review>(&mut request)
                    .read_as::<Reviewed>(&mut result)
                    .file(REVIEW_FILES[3])?.write_as::<ReviewB>(&mut b_request).read_as::<ReviewedB>(&mut b_result)
                    .file(REVIEW_FILES[4])?.write_as::<ReviewUi>(&mut ui_request).read_as::<ReviewedUi>(&mut ui_result);
                let files = ChoreoFsFiles::new(review_vm).file(inbox)?.file(review)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm, (review, (inbox, ()))) = files.into_parts();
                let mut request = review.into_endpoint();
                request.send::<Closed<REVIEW_SERVICE>>(&()).await?;
                request.send::<Closed<DEPENDENT_REVIEW>>(&()).await?;
                request.send::<Closed<UI_REVIEW_CLOSED>>(&()).await?;
                request.send::<ReviewFileClosed>(&()).await?;
                request.send::<FileExit>(&status).await?;
                let mut inbox = inbox.into_endpoint();
                inbox.send::<FileExit>(&status).await?;
                async {
                    loop {
                        let branch = inbox.offer().await?;
                        match branch.label() {
                            Candidate::LOGICAL_LABEL => { branch.recv::<Candidate>().await?; }
                            ApiRevision::LOGICAL_LABEL => { branch.recv::<ApiRevision>().await?; }
                            ReviewInputsClosed::LOGICAL_LABEL => {
                                branch.recv::<ReviewInputsClosed>().await?;
                                break;
                            }
                            label => return Err(ShellError::message(format!("unexpected review input {label}"))),
                        }
                    }
                    Ok::<(), ShellError>(())
                };
                vm.send::<Exit>(&status).await?;
                vm.send::<Loan<REVIEW_REQUEST>>(request).await?;
                Ok::<(), ShellError>(())
            };
            async {
                test_data.send::<Loan<A_TEST_RESULTS>>(test_a_results).await?;
                test_data.send::<Loan<B_TEST_RESULTS>>(test_b_results).await?;
                test_data.send::<Loan<UI_TEST_RESULTS>>(test_ui_results).await?;
                file_metadata::run(&mut test_data, test_env, [TEST_FILES[0],TEST_FILES[2],TEST_FILES[3]]).await };
            async {
                file_metadata::run(&mut inbox_data, test_inbox, [TEST_FILES[1]]).await
            };
            async { private_io::run(&mut test_io, PrivateFs::new(test_terminal, bus, &TEST_FILES)).await };
            async {
                let env = test_vm.recv::<Loan<TEST_ENV>>().await?;
                let inbox = test_vm.recv::<Loan<TEST_INBOX>>().await?;
                let [mut request, mut reply, mut record] = [(); 3].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let outcomes = ChoreoFsFile::new(TEST_FILES[1], inbox).read_as::<ReviewRecord>(&mut record);
                let [mut b_request, mut b_reply] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [mut ui_request, mut ui_reply] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let suite = ChoreoFsFile::new(TEST_FILES[0], env)
                    .write_as::<Test>(&mut request)
                    .read_as::<Tested>(&mut reply)
                    .file(TEST_FILES[2])?.write_as::<TestB>(&mut b_request).read_as::<TestedB>(&mut b_reply)
                    .file(TEST_FILES[3])?.write_as::<TestUi>(&mut ui_request).read_as::<TestedUi>(&mut ui_reply);
                let files = ChoreoFsFiles::new(test_vm).file(suite)?.file(outcomes)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm, (inbox, (suite, ()))) = files.into_parts();
                let mut env = suite.into_endpoint();
                env.send::<Closed<TEST_LAB>>(&()).await?;
                env.send::<Closed<TEST_ENV>>(&()).await?;
                env.send::<Closed<UI_TEST_CLOSED>>(&()).await?;
                env.send::<FileExit>(&status).await?;
                let mut inbox = inbox.into_endpoint();
                inbox.send::<FileExit>(&status).await?;
                async {
                    loop {
                        let branch = inbox.offer().await?;
                        match branch.label() {
                            ReviewRecord::LOGICAL_LABEL => { branch.recv::<ReviewRecord>().await?; }
                            TestInputsClosed::LOGICAL_LABEL => {
                                branch.recv::<TestInputsClosed>().await?;
                                break;
                            }
                            label => return Err(ShellError::message(format!("unexpected tester input {label}"))),
                        }
                    }
                    Ok::<(), ShellError>(())
                };
                vm.send::<Exit>(&status).await?;
                vm.send::<Loan<TEST_ENV>>(env).await?;
                Ok::<(), ShellError>(())
            };
            async {
                let mut test_a_results = test_lab.recv::<Loan<A_TEST_RESULTS>>().await?;
                let mut test_b_results = test_lab.recv::<Loan<B_TEST_RESULTS>>().await?;
                let mut test_ui_results = test_lab.recv::<Loan<UI_TEST_RESULTS>>().await?;
                let mut last_test: Option<Value> = None;
                let mut last_b_test: Option<Value> = None;
                let mut last_ui_test: Option<Value> = None;
                loop {
                    let branch = test_lab.offer().await?;
                    let result = match branch.label() {
                        VersionedSuiteUi::LOGICAL_LABEL | TestUiUnavailable::LOGICAL_LABEL => {
                            let result = if branch.label() == VersionedSuiteUi::LOGICAL_LABEL {
                                let request = branch.recv::<VersionedSuiteUi>().await?;
                                let material = decode(request.as_bytes())?;
                                if last_ui_test.as_ref().is_some_and(|t|
                                    t["data"]["status"] == "tests_failed" && t["data"]["subject"] == material["subject"]) {
                                    test_lab.send::<TestUiSampled>(&()).await?;
                                    json!({"success":false,"status":"rework_required","service":"frontend_dev"})
                                } else {
                                    let reply = simulator.submit(request)?;
                                    test_lab.send::<TestUiSampled>(&()).await?;
                                    let actual = reply.await?;
                                    if !suite_matches(&actual, &material, "frontend_dev") {
                                        return Err(ShellError::message("8H frontend test used different inputs"));
                                    }
                                    last_ui_test = Some(actual.clone());
                                    actual
                                }
                            } else {
                                let reason = std::str::from_utf8(branch.recv::<TestUiUnavailable>().await?)
                                    .map_err(|_| ShellError::message("invalid 8H frontend test response"))?.to_owned();
                                test_lab.send::<TestUiSampled>(&()).await?;
                                json!({"success":false,"status":reason,"service":"frontend_dev"})
                            };
                            let report = encode(&result)?;
                            test_lab.send::<TestedUi>(&report.as_slice()).await?;
                            async {
                                let [mut a, mut b, mut ui, mut ops] = test_ui_results.par()?;
                                async { a.send::<TestUiForA>(&report.as_slice()).await?; };
                                async { b.send::<TestUiForB>(&report.as_slice()).await?; };
                                async { ui.send::<TestUiForUi>(&report.as_slice()).await?; };
                                async { ops.send::<TestUiForOps>(&report.as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        <Closed<UI_TEST_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<UI_TEST_CLOSED>>().await?;
                            async {
                                let [mut a, mut b, mut ui, mut ops] = test_ui_results.par()?;
                                async { a.send::<TestUiForA>(&[].as_slice()).await?; };
                                async { b.send::<TestUiForB>(&[].as_slice()).await?; };
                                async { ui.send::<TestUiForUi>(&[].as_slice()).await?; };
                                async { ops.send::<TestUiForOps>(&[].as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        VersionedSuiteB::LOGICAL_LABEL | TestBUnavailable::LOGICAL_LABEL => {
                            let result = if branch.label() == VersionedSuiteB::LOGICAL_LABEL {
                                let request = branch.recv::<VersionedSuiteB>().await?;
                                let material = decode(request.as_bytes())?;
                                if last_b_test.as_ref().is_some_and(|t|
                                    t["data"]["status"] == "tests_failed" && t["data"]["subject"] == material["subject"]) {
                                    test_lab.send::<TestBSampled>(&()).await?;
                                    json!({"success":false,"status":"rework_required","service":"service_b"})
                                } else {
                                    let reply = simulator.submit(request)?;
                                    test_lab.send::<TestBSampled>(&()).await?;
                                    let actual = reply.await?;
                                    if !suite_matches(&actual, &material, "service_b") {
                                        return Err(ShellError::message("8H B test used different inputs"));
                                    }
                                    last_b_test = Some(actual.clone());
                                    actual
                                }
                            } else {
                                let reason = std::str::from_utf8(branch.recv::<TestBUnavailable>().await?)
                                    .map_err(|_| ShellError::message("invalid 8H B test response"))?.to_owned();
                                test_lab.send::<TestBSampled>(&()).await?;
                                json!({"success":false,"status":reason,"service":"service_b"})
                            };
                            let report = encode(&result)?;
                            test_lab.send::<TestedB>(&report.as_slice()).await?;
                            async {
                                let [mut a, mut b, mut ui, mut ops] = test_b_results.par()?;
                                async { a.send::<TestBForA>(&report.as_slice()).await?; };
                                async { b.send::<TestBForB>(&report.as_slice()).await?; };
                                async { ui.send::<TestBForUi>(&report.as_slice()).await?; };
                                async { ops.send::<TestBForOps>(&report.as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        <Closed<TEST_ENV>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<TEST_ENV>>().await?;
                            async {
                                let [mut a, mut b, mut ui, mut ops] = test_b_results.par()?;
                                async { a.send::<TestBForA>(&[].as_slice()).await?; };
                                async { b.send::<TestBForB>(&[].as_slice()).await?; };
                                async { ui.send::<TestBForUi>(&[].as_slice()).await?; };
                                async { ops.send::<TestBForOps>(&[].as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        VersionedSuite::LOGICAL_LABEL => {
                            let request = branch.recv::<VersionedSuite>().await?;
                            let material = decode(request.as_bytes())?;
                            if last_test.as_ref().is_some_and(|actual|
                                actual["data"]["status"] == "tests_failed" && actual["data"]["subject"] == material["subject"])
                            {
                                test_lab.send::<TestSampled>(&()).await?;
                                json!({"success":false,"status":"rework_required","service":"service_a"})
                            } else {
                                let reply = simulator.submit(request)?;
                                test_lab.send::<TestSampled>(&()).await?;
                                let actual = reply.await?;
                                if actual["data"]["subject"] != material["subject"]
                                    || (!material["review"].is_null() && actual["data"]["review"] != material["review"])
                                {
                                    return Err(ShellError::message("8H test used a different review or revision"));
                                }
                                last_test = Some(actual.clone());
                                actual
                            }
                        }
                        TestUnavailable::LOGICAL_LABEL => {
                            let reason = std::str::from_utf8(branch.recv::<TestUnavailable>().await?)
                                .map_err(|_| ShellError::message("invalid 8H test response"))?.to_owned();
                            test_lab.send::<TestSampled>(&()).await?;
                            json!({"success":false,"status":reason,"service":"service_a"})
                        }
                        <Closed<TEST_LAB>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<TEST_LAB>>().await?;
                            async {
                                let [mut a, mut b, mut ui, mut ops] = test_a_results.par()?;
                                async { a.send::<TestAForA>(&[].as_slice()).await?; };
                                async { b.send::<TestAForB>(&[].as_slice()).await?; };
                                async { ui.send::<TestAForUi>(&[].as_slice()).await?; };
                                async { ops.send::<TestAForOps>(&[].as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        backend_release::StageReview::LOGICAL_LABEL => {
                            let mut material = decode(branch.recv::<backend_release::StageReview>().await?)?;
                            if let Some(test) = current_test(last_b_test.as_ref(),&material) {
                                material["test"] = json!(test);
                                test_lab.send::<backend_release::ValidatedDeploy>(&Arguments(encode(&material)?)).await?;
                            } else {
                                test_lab.send::<backend_release::Unvalidated>(&()).await?;
                            }
                            test_lab.recv::<backend_release::StageSampled>().await?;
                            test_lab.send::<backend_release::StageSampled>(&()).await?;
                            continue;
                        }
                        backend_release::RegistrationSubject::LOGICAL_LABEL => {
                            let mut material = decode(branch.recv::<backend_release::RegistrationSubject>().await?)?;
                            material["test"] = json!(current_test(last_b_test.as_ref(),&material));
                            test_lab.send::<backend_release::RegistrationTest>(&encode(&material)?.as_slice()).await?;
                            continue;
                        }
                        <Closed<{ backend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::REGISTRY_CLOSED }>>().await?;
                            test_lab.send::<Closed<{ backend_release::REGISTRY_CLOSED }>>(&()).await?;
                            continue;
                        }
                        <Closed<{ backend_release::STAGE_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::STAGE_CLOSED }>>().await?;
                            test_lab.send::<Closed<{ backend_release::STAGE_CLOSED }>>(&()).await?;
                            continue;
                        }
                        frontend_release::StageReview::LOGICAL_LABEL => {
                            let mut material = decode(branch.recv::<frontend_release::StageReview>().await?)?;
                            if let Some(test) = current_test(last_ui_test.as_ref(),&material) {
                                material["test"] = json!(test);
                                test_lab.send::<frontend_release::ValidatedDeploy>(&Arguments(encode(&material)?)).await?;
                            } else {
                                test_lab.send::<frontend_release::Unvalidated>(&()).await?;
                            }
                            test_lab.recv::<frontend_release::StageSampled>().await?;
                            test_lab.send::<frontend_release::StageSampled>(&()).await?;
                            continue;
                        }
                        frontend_release::RegistrationSubject::LOGICAL_LABEL => {
                            let mut material = decode(branch.recv::<frontend_release::RegistrationSubject>().await?)?;
                            material["test"] = json!(current_test(last_ui_test.as_ref(),&material));
                            test_lab.send::<frontend_release::RegistrationTest>(&encode(&material)?.as_slice()).await?;
                            continue;
                        }
                        <Closed<{ frontend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::REGISTRY_CLOSED }>>().await?;
                            test_lab.send::<Closed<{ frontend_release::REGISTRY_CLOSED }>>(&()).await?;
                            continue;
                        }
                        <Closed<{ frontend_release::STAGE_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::STAGE_CLOSED }>>().await?;
                            test_lab.send::<Closed<{ frontend_release::STAGE_CLOSED }>>(&()).await?;
                            continue;
                        }
                        DeployReview::LOGICAL_LABEL => {
                            let mut material = decode(branch.recv::<DeployReview>().await?)?;
                            if let Some(test) = current_test(last_test.as_ref(),&material) {
                                material["test"] = json!(test);
                                test_lab.send::<ValidatedDeploy>(&Arguments(encode(&material)?)).await?;
                            } else {
                                test_lab.send::<Unvalidated>(&()).await?;
                            }
                            test_lab.recv::<StageSampled>().await?;
                            test_lab.send::<StageSampled>(&()).await?;
                            continue;
                        }
                        RegistrationSubject::LOGICAL_LABEL => {
                            let current = decode(branch.recv::<RegistrationSubject>().await?)?;
                            let test = current_test(last_test.as_ref(), &current);
                            test_lab.send::<RegistrationTest>(&encode(&json!(test))?.as_slice()).await?;
                            continue;
                        }
                        <Closed<REGISTRY_FILE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REGISTRY_FILE>>().await?;
                            test_lab.send::<Closed<REGISTRY_FILE>>(&()).await?;
                            continue;
                        }
                        <Closed<STAGING_SERVICE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<STAGING_SERVICE>>().await?;
                            test_lab.send::<Closed<STAGING_SERVICE>>(&()).await?;
                            continue;
                        }
                        <Closed<REQUEST_DATA>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REQUEST_DATA>>().await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!("unexpected 8H integration test {label}"))),
                    };
                    let report = encode(&result)?;
                    test_lab.send::<Tested>(&report.as_slice()).await?;
                    async {
                        let [mut a, mut b, mut ui, mut ops] = test_a_results.par()?;
                        async { a.send::<TestAForA>(&report.as_slice()).await?; };
                        async { b.send::<TestAForB>(&report.as_slice()).await?; };
                        async { ui.send::<TestAForUi>(&report.as_slice()).await?; };
                        async { ops.send::<TestAForOps>(&report.as_slice()).await?; };
                        Ok::<(), ShellError>(())
                    }.await?;
                }
                Ok::<(), ShellError>(())
            };
            async {
                stage_data.send::<Loan<A_ROLLBACK_RESULTS>>(rollback_a_results).await?;
                stage_data.send::<Loan<B_ROLLBACK_RESULTS>>(rollback_b_results).await?;
                file_metadata::run(&mut stage_data, stage_env, [STAGE_FILES[0],STAGE_FILES[1],STAGE_FILES[3],STAGE_FILES[4],STAGE_FILES[6],STAGE_FILES[7]]).await };
            async { file_metadata::run(&mut registry_data, registry_file, [STAGE_FILES[2],STAGE_FILES[5],STAGE_FILES[8]]).await };
            async { private_io::run(&mut ops_io, PrivateFs::new(ops_terminal, bus, &STAGE_FILES)).await };
            async {
                let stage_env = ops_vm.recv::<Loan<STAGING_ENV>>().await?;
                let registry_file = ops_vm.recv::<Loan<REGISTRY_FILE>>().await?;
                let [mut deploy, mut staged, mut rollback, mut rolled] = [();4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [mut deploy_b, mut staged_b, mut rollback_b, mut rolled_b] = [();4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [mut deploy_ui, mut staged_ui, mut rollback_ui, mut rolled_ui] = [();4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let stage = ChoreoFsFile::new(STAGE_FILES[0], stage_env)
                    .write_as::<Deploy>(&mut deploy).read_as::<Staged>(&mut staged)
                    .file(STAGE_FILES[1])?.write_as::<Rollback>(&mut rollback).read_as::<RolledBack>(&mut rolled)
                    .file(STAGE_FILES[3])?.write_as::<backend_release::Deploy>(&mut deploy_b).read_as::<backend_release::Staged>(&mut staged_b)
                    .file(STAGE_FILES[4])?.write_as::<backend_release::Rollback>(&mut rollback_b).read_as::<backend_release::RolledBack>(&mut rolled_b)
                    .file(STAGE_FILES[6])?.write_as::<frontend_release::Deploy>(&mut deploy_ui).read_as::<frontend_release::Staged>(&mut staged_ui)
                    .file(STAGE_FILES[7])?.write_as::<frontend_release::Rollback>(&mut rollback_ui).read_as::<frontend_release::RolledBack>(&mut rolled_ui);
                let [mut register,mut registered] = [();2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [mut register_b, mut registered_b] = [();2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [mut register_ui, mut registered_ui] = [();2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let registry = ChoreoFsFile::new(STAGE_FILES[2],registry_file)
                    .write_as::<Register>(&mut register).read_as::<Registered>(&mut registered)
                    .file(STAGE_FILES[5])?.write_as::<backend_release::Register>(&mut register_b).read_as::<backend_release::Registered>(&mut registered_b)
                    .file(STAGE_FILES[8])?.write_as::<frontend_release::Register>(&mut register_ui).read_as::<frontend_release::Registered>(&mut registered_ui);
                let notices = ops_vm.recv::<Loan<OPS_NOTICES>>().await?;
                let notices = ChoreoFsFile::new(STAGE_FILES[9], notices).file(STAGE_FILES[10])?.file(STAGE_FILES[11])?;
                let files = ChoreoFsFiles::new(ops_vm).file(stage)?.file(registry)?.file(notices)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit,files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm,(notices,(registry,(stage,())))) = files.into_parts();
                notices.into_endpoint().send::<FileExit>(&status).await?;
                let mut registry = registry.into_endpoint();
                registry.send::<Closed<REGISTRY_FILE>>(&()).await?;
                registry.send::<Closed<{ backend_release::REGISTRY_CLOSED }>>(&()).await?;
                registry.send::<Closed<{ frontend_release::REGISTRY_CLOSED }>>(&()).await?;
                registry.send::<FileExit>(&status).await?;
                let mut stage = stage.into_endpoint();
                async {
                    let [mut deploy,mut deploy_b,mut deploy_ui,mut rollback,mut rollback_b,mut rollback_ui,mut metadata] = stage.par()?;
                    async { deploy.send::<Closed<STAGING_SERVICE>>(&()).await?; };
                    async { deploy_b.send::<Closed<{ backend_release::STAGE_CLOSED }>>(&()).await?; };
                    async { deploy_ui.send::<Closed<{ frontend_release::STAGE_CLOSED }>>(&()).await?; };
                    async { rollback.send::<Closed<STAGING_ENV>>(&()).await?; };
                    async { rollback_b.send::<Closed<ROLLBACK_B_CLOSED>>(&()).await?; };
                    async { rollback_ui.send::<Closed<ROLLBACK_UI_CLOSED>>(&()).await?; };
                    async { metadata.send::<FileExit>(&status).await?; };
                    Ok::<(),ShellError>(())
                }.await?;
                vm.send::<Exit>(&status).await?;
                vm.send::<Loan<REGISTRY_FILE>>(registry).await?;
                vm.send::<Loan<STAGING_ENV>>(stage).await?;
                Ok::<(),ShellError>(())
            };
            async {
                let mut rollback_a_results = stage.recv::<Loan<A_ROLLBACK_RESULTS>>().await?;
                let mut rollback_b_results = stage.recv::<Loan<B_ROLLBACK_RESULTS>>().await?;
                let mut last_stage: Option<Value> = None;
                let mut last_b_stage: Option<Value> = None;
                let mut last_ui_stage: Option<Value> = None;
                loop {
                    let branch = stage.offer().await?;
                    let result = match branch.label() {
                        backend_release::ValidatedDeploy::LOGICAL_LABEL => {
                            let request = branch.recv::<backend_release::ValidatedDeploy>().await?;
                            let material = decode(request.as_bytes())?;
                            let result = if let Some(status) = stage_refusal(last_b_stage.as_ref(), &material["subject"]["build"]) {
                                stage.send::<backend_release::StageSampled>(&()).await?;
                                json!({"success":false,"status":status,"service":"service_b"})
                            } else {
                                let reply = simulator.submit(request)?;
                                stage.send::<backend_release::StageSampled>(&()).await?;
                                let actual = reply.await?;
                                if !matches_validation(&actual,&material) {
                                    return Err(ShellError::message("8H B staging used different validation evidence"));
                                }
                                last_b_stage = Some(actual.clone());
                                actual
                            };
                            stage.send::<backend_release::Staged>(&encode(&result)?.as_slice()).await?;
                            continue;
                        }
                        backend_release::Unvalidated::LOGICAL_LABEL => {
                            branch.recv::<backend_release::Unvalidated>().await?;
                            stage.send::<backend_release::StageSampled>(&()).await?;
                            let result = encode(&json!({"success":false,"status":"unvalidated","service":"service_b"}))?;
                            stage.send::<backend_release::Staged>(&result.as_slice()).await?;
                            continue;
                        }
                        backend_release::Rollback::LOGICAL_LABEL => {
                            let request = branch.recv::<backend_release::Rollback>().await?;
                            let result = if let Some(failed) = last_b_stage.as_ref().filter(|r| r["data"]["status"] == "deploy_failed") {
                                let actual = simulator.apply(request).await?;
                                if actual["success"] != true || actual["data"]["service"] != "service_b"
                                    || actual["data"]["deployment"] != failed["data"]["receipt"] {
                                    return Err(ShellError::message("8H B rollback removed a different deployment"));
                                }
                                last_b_stage = Some(actual.clone());
                                actual
                            } else {
                                json!({"success":false,"status":"no_failed_deployment","service":"service_b"})
                            };
                            let report = encode(&result)?;
                            stage.send::<backend_release::RolledBack>(&report.as_slice()).await?;
                            async {
                                let [mut b, mut ui] = rollback_b_results.par()?;
                                async { b.send::<RollbackBForB>(&report.as_slice()).await?; };
                                async { ui.send::<RollbackBForUi>(&report.as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        backend_release::RegistrationTest::LOGICAL_LABEL => {
                            let mut evidence = decode(branch.recv::<backend_release::RegistrationTest>().await?)?;
                            evidence["deployment"] = json!(last_b_stage);
                            stage.send::<backend_release::DeploymentReceipt>(&encode(&evidence)?.as_slice()).await?;
                            continue;
                        }
                        <Closed<{ backend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::REGISTRY_CLOSED }>>().await?;
                            continue;
                        }
                        <Closed<{ backend_release::STAGE_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::STAGE_CLOSED }>>().await?;
                            continue;
                        }
                        frontend_release::ValidatedDeploy::LOGICAL_LABEL => {
                            let request = branch.recv::<frontend_release::ValidatedDeploy>().await?;
                            let material = decode(request.as_bytes())?;
                            let result = if let Some(status) = stage_refusal(last_ui_stage.as_ref(), &material["subject"]["build"]) {
                                stage.send::<frontend_release::StageSampled>(&()).await?;
                                json!({"success":false,"status":status,"service":"frontend_dev"})
                            } else {
                                let reply = simulator.submit(request)?;
                                stage.send::<frontend_release::StageSampled>(&()).await?;
                                let actual = reply.await?;
                                if !matches_validation(&actual,&material) {
                                    return Err(ShellError::message("8H frontend staging used different validation evidence"));
                                }
                                last_ui_stage = Some(actual.clone());
                                actual
                            };
                            stage.send::<frontend_release::Staged>(&encode(&result)?.as_slice()).await?;
                            continue;
                        }
                        frontend_release::Unvalidated::LOGICAL_LABEL => {
                            branch.recv::<frontend_release::Unvalidated>().await?;
                            stage.send::<frontend_release::StageSampled>(&()).await?;
                            let result = encode(&json!({"success":false,"status":"unvalidated","service":"frontend_dev"}))?;
                            stage.send::<frontend_release::Staged>(&result.as_slice()).await?;
                            continue;
                        }
                        frontend_release::Rollback::LOGICAL_LABEL => {
                            let request = branch.recv::<frontend_release::Rollback>().await?;
                            let result = if let Some(failed) = last_ui_stage.as_ref().filter(|r| r["data"]["status"] == "deploy_failed") {
                                let actual = simulator.apply(request).await?;
                                if actual["success"] != true || actual["data"]["service"] != "frontend_dev"
                                    || actual["data"]["deployment"] != failed["data"]["receipt"] {
                                    return Err(ShellError::message("8H frontend rollback removed a different deployment"));
                                }
                                last_ui_stage = Some(actual.clone());
                                actual
                            } else {
                                json!({"success":false,"status":"no_failed_deployment","service":"frontend_dev"})
                            };
                            let report = encode(&result)?;
                            stage.send::<frontend_release::RolledBack>(&report.as_slice()).await?;
                            stage.send::<RollbackUiForUi>(&report.as_slice()).await?;
                            continue;
                        }
                        frontend_release::RegistrationTest::LOGICAL_LABEL => {
                            let mut evidence = decode(branch.recv::<frontend_release::RegistrationTest>().await?)?;
                            evidence["deployment"] = json!(last_ui_stage);
                            stage.send::<frontend_release::DeploymentReceipt>(&encode(&evidence)?.as_slice()).await?;
                            continue;
                        }
                        <Closed<{ frontend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::REGISTRY_CLOSED }>>().await?;
                            continue;
                        }
                        <Closed<{ frontend_release::STAGE_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::STAGE_CLOSED }>>().await?;
                            continue;
                        }
                        ValidatedDeploy::LOGICAL_LABEL => {
                            let request = branch.recv::<ValidatedDeploy>().await?;
                            let material = decode(request.as_bytes())?;
                            if let Some(status) = stage_refusal(last_stage.as_ref(), &material["subject"]["build"]) {
                                stage.send::<StageSampled>(&()).await?;
                                json!({"success":false,"status":status,"service":"service_a"})
                            } else {
                                let reply = simulator.submit(request)?;
                                stage.send::<StageSampled>(&()).await?;
                                let actual = reply.await?;
                                if !matches_validation(&actual, &material) {
                                    return Err(ShellError::message("8H staging used different validation evidence"));
                                }
                                last_stage = Some(actual.clone());
                                actual
                            }
                        }
                        Unvalidated::LOGICAL_LABEL => {
                            branch.recv::<Unvalidated>().await?;
                            stage.send::<StageSampled>(&()).await?;
                            json!({"success":false,"status":"unvalidated","service":"service_a"})
                        }
                        Rollback::LOGICAL_LABEL => {
                            let request = branch.recv::<Rollback>().await?;
                            let result = if let Some(failed) = last_stage.as_ref().filter(|r| r["data"]["status"] == "deploy_failed") {
                                let actual = simulator.apply(request).await?;
                                if actual["success"] != true || actual["data"]["deployment"] != failed["data"]["receipt"] {
                                    return Err(ShellError::message("8H rollback did not remove the failed deployment"));
                                }
                                last_stage = Some(actual.clone());
                                actual
                            } else {
                                json!({"success":false,"status":"no_failed_deployment","service":"service_a"})
                            };
                            let report = encode(&result)?;
                            stage.send::<RolledBack>(&report.as_slice()).await?;
                            async {
                                let [mut a, mut b, mut ui] = rollback_a_results.par()?;
                                async { a.send::<RollbackAForA>(&report.as_slice()).await?; };
                                async { b.send::<RollbackAForB>(&report.as_slice()).await?; };
                                async { ui.send::<RollbackAForUi>(&report.as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        RegistrationTest::LOGICAL_LABEL => {
                            let test = decode(branch.recv::<RegistrationTest>().await?)?;
                            let evidence = encode(&json!({"deployment":last_stage,"test":test}))?;
                            stage.send::<DeploymentReceipt>(&evidence.as_slice()).await?;
                            continue;
                        }
                        <Closed<REGISTRY_FILE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<REGISTRY_FILE>>().await?;
                            continue;
                        }
                        <Closed<STAGING_SERVICE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<STAGING_SERVICE>>().await?;
                            continue;
                        }
                        <Closed<STAGING_ENV>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<STAGING_ENV>>().await?;
                            async {
                                let [mut a, mut b, mut ui] = rollback_a_results.par()?;
                                async { a.send::<RollbackAForA>(&[].as_slice()).await?; };
                                async { b.send::<RollbackAForB>(&[].as_slice()).await?; };
                                async { ui.send::<RollbackAForUi>(&[].as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        <Closed<ROLLBACK_B_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<ROLLBACK_B_CLOSED>>().await?;
                            async {
                                let [mut b, mut ui] = rollback_b_results.par()?;
                                async { b.send::<RollbackBForB>(&[].as_slice()).await?; };
                                async { ui.send::<RollbackBForUi>(&[].as_slice()).await?; };
                                Ok::<(), ShellError>(())
                            }.await?;
                            continue;
                        }
                        <Closed<ROLLBACK_UI_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<ROLLBACK_UI_CLOSED>>().await?;
                            stage.send::<RollbackUiForUi>(&[].as_slice()).await?;
                            continue;
                        }
                        <Loan<STAGING_ENV>>::LOGICAL_LABEL => {
                            let _returned = branch.recv::<Loan<STAGING_ENV>>().await?;
                            stage.send::<Closed<STAGING_SERVICE>>(&()).await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!("unexpected staging operation {label}"))),
                    };
                    stage.send::<Staged>(&encode(&result)?.as_slice()).await?;
                }
                Ok::<(), ShellError>(())
            };
            async {
                let mut last_build: Option<Value> = None;
                let mut last_review: Option<Value> = None;
                loop {
                    let branch = builder_b.offer().await?;
                    let result = match branch.label() {
                        VersionedB::LOGICAL_LABEL => {
                            let request = branch.recv::<VersionedB>().await?;
                            let material = decode(request.as_bytes())?;
                            let reply = simulator.submit(request)?;
                            builder_b.send::<BuildBSampled>(&()).await?;
                            let actual = reply.await?;
                            if !build_matches(&actual,&material,"service_b") {
                                return Err(ShellError::message("8H backend B built against a different release"));
                            }
                            last_build = Some(actual["data"].clone());
                            actual
                        }
                        NoRelease::LOGICAL_LABEL => {
                            branch.recv::<NoRelease>().await?;
                            builder_b.send::<BuildBSampled>(&()).await?;
                            json!({"success":false,"status":"service_a_not_registered","service":"service_b"})
                        }
                        ReviewBInputs::LOGICAL_LABEL => {
                            let material = decode(branch.recv::<ReviewBInputs>().await?)?;
                            let subject = dependent_subject(last_build.as_ref(), &material["inputs"], &material["api"]);
                            match subject {
                                None => builder_b.send::<ReviewBUnavailable>(&b"unavailable_inputs".as_slice()).await?,
                                Some(s) if material["request"].get("subject").is_some_and(|p| *p != s) =>
                                    builder_b.send::<ReviewBUnavailable>(&b"stale_subject".as_slice()).await?,
                                Some(s) if last_review.as_ref().is_some_and(|r|
                                    r["data"]["status"] == "changes_requested" && r["data"]["subject"] == s) =>
                                    builder_b.send::<ReviewBUnavailable>(&b"rework_required".as_slice()).await?,
                                Some(s) => {
                                    let data = encode(&json!({"arguments":{"pr_id":material["request"]["pr_id"]},"subject":s}))?;
                                    builder_b.send::<ReviewBSubject>(&Arguments(data)).await?;
                                    last_review = None;
                                }
                            }
                            builder_b.recv::<ReviewBSampled>().await?;
                            builder_b.send::<ReviewBSampled>(&()).await?;
                            continue;
                        }
                        ReviewBRecord::LOGICAL_LABEL => {
                            let bytes = branch.recv::<ReviewBRecord>().await?.to_vec();
                            let result = decode(&bytes)?;
                            if result["data"]["receipt"].as_u64().is_some() {
                                last_review = Some(result);
                            }
                            builder_b.send::<ReviewedB>(&bytes.as_slice()).await?;
                            continue;
                        }
                        backend_release::StageInputs::LOGICAL_LABEL => {
                            let material = decode(branch.recv::<backend_release::StageInputs>().await?)?;
                            let subject = dependent_subject(last_build.as_ref(), &material["inputs"], &material["api"]);
                            let review = subject.as_ref().and_then(|s| approved_review(last_review.as_ref(), s));
                            let validation = encode(&json!({"arguments":material["arguments"],"subject":subject,"review":review}))?;
                            builder_b.send::<backend_release::StageReview>(&validation.as_slice()).await?;
                            builder_b.recv::<backend_release::StageSampled>().await?;
                            builder_b.send::<backend_release::StageSampled>(&()).await?;
                            continue;
                        }
                        backend_release::RegistrationInputs::LOGICAL_LABEL => {
                            let material = decode(branch.recv::<backend_release::RegistrationInputs>().await?)?;
                            let subject = dependent_subject(last_build.as_ref(), &material["inputs"], &material["api"]);
                            let review = subject.as_ref().and_then(|s| approved_review(last_review.as_ref(), s));
                            let data = encode(&json!({"subject":subject,"review":review}))?;
                            builder_b.send::<backend_release::RegistrationSubject>(&data.as_slice()).await?;
                            builder_b.recv::<backend_release::RegistrationSampled>().await?;
                            continue;
                        }
                        <Closed<{ backend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::REGISTRY_CLOSED }>>().await?;
                            builder_b.send::<Closed<{ backend_release::REGISTRY_CLOSED }>>(&()).await?;
                            continue;
                        }
                        <Closed<{ backend_release::STAGE_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ backend_release::STAGE_CLOSED }>>().await?;
                            builder_b.send::<Closed<{ backend_release::STAGE_CLOSED }>>(&()).await?;
                            continue;
                        }
                        TestBInputs::LOGICAL_LABEL => {
                            let material = decode(branch.recv::<TestBInputs>().await?)?;
                            let args = &material["request"];
                            if let Some(subject) = dependent_subject(last_build.as_ref(), &material["inputs"], &material["api"]) {
                                let review = approved_review(last_review.as_ref(), &subject);
                                if args.get("review").is_some_and(|id| id.as_u64() != review) {
                                    builder_b.send::<TestBUnavailable>(&b"stale_review".as_slice()).await?;
                                } else {
                                    let bytes = encode(&json!({"arguments":{"suite":args["suite"]},"subject":subject,"review":review}))?;
                                    builder_b.send::<VersionedSuiteB>(&Arguments(bytes)).await?;
                                }
                            } else {
                                builder_b.send::<TestBUnavailable>(&b"unavailable_inputs".as_slice()).await?;
                            }
                            builder_b.recv::<TestBSampled>().await?;
                            builder_b.send::<TestBSampled>(&()).await?;
                            continue;
                        }
                        <Closed<TEST_ENV>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<TEST_ENV>>().await?;
                            builder_b.send::<Closed<TEST_ENV>>(&()).await?;
                            continue;
                        }
                        <Closed<DEPENDENT_REVIEW>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<DEPENDENT_REVIEW>>().await?;
                            builder_b.send::<Closed<DEPENDENT_REVIEW>>(&()).await?;
                            continue;
                        }
                        <Closed<BUILDER_B>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<BUILDER_B>>().await?;
                            continue;
                        }
                        <Closed<API_STORE>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<API_STORE>>().await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!("unexpected 8H backend B operation {label}"))),
                    };
                    builder_b.send::<BuiltB>(&encode(&result)?.as_slice()).await?;
                }
                Ok::<(),ShellError>(())
            };
            async {
                let mut last_build: Option<Value> = None;
                let mut last_review: Option<Value> = None;
                loop {
                    let branch = builder_ui.offer().await?;
                    let result = match branch.label() {
                        frontend_release::StageInputs::LOGICAL_LABEL => {
                            let material = decode(branch.recv::<frontend_release::StageInputs>().await?)?;
                            let subject = frontend_subject(last_build.as_ref(), &material["inputs"]);
                            let review = subject.as_ref().and_then(|s| approved_review(last_review.as_ref(), s));
                            let validation = encode(&json!({"arguments":material["arguments"],"subject":subject,"review":review}))?;
                            builder_ui.send::<frontend_release::StageReview>(&validation.as_slice()).await?;
                            builder_ui.recv::<frontend_release::StageSampled>().await?;
                            builder_ui.send::<frontend_release::StageSampled>(&()).await?;
                            continue;
                        }
                        frontend_release::RegistrationInputs::LOGICAL_LABEL => {
                            let material = decode(branch.recv::<frontend_release::RegistrationInputs>().await?)?;
                            let subject = frontend_subject(last_build.as_ref(), &material["inputs"]);
                            let review = subject.as_ref().and_then(|s| approved_review(last_review.as_ref(), s));
                            let data = encode(&json!({"subject":subject,"review":review}))?;
                            builder_ui.send::<frontend_release::RegistrationSubject>(&data.as_slice()).await?;
                            builder_ui.recv::<frontend_release::RegistrationSampled>().await?;
                            continue;
                        }
                        <Closed<{ frontend_release::REGISTRY_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::REGISTRY_CLOSED }>>().await?;
                            builder_ui.send::<Closed<{ frontend_release::REGISTRY_CLOSED }>>(&()).await?;
                            continue;
                        }
                        <Closed<{ frontend_release::STAGE_CLOSED }>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<{ frontend_release::STAGE_CLOSED }>>().await?;
                            builder_ui.send::<Closed<{ frontend_release::STAGE_CLOSED }>>(&()).await?;
                            continue;
                        }
                        VersionedUi::LOGICAL_LABEL => {
                            let request = branch.recv::<VersionedUi>().await?;
                            let material = decode(request.as_bytes())?;
                            let reply = simulator.submit(request)?;
                            builder_ui.send::<BuildUiSampled>(&()).await?;
                            let actual = reply.await?;
                            if !build_matches(&actual,&material,"frontend_dev") {
                                return Err(ShellError::message("8H frontend built against different registered releases"));
                            }
                            last_build = Some(actual["data"].clone());
                            actual
                        }
                        MissingUiInputs::LOGICAL_LABEL => {
                            branch.recv::<MissingUiInputs>().await?;
                            builder_ui.send::<BuildUiSampled>(&()).await?;
                            json!({"success":false,"status":"services_not_registered","service":"frontend_dev"})
                        }
                        TestUiInputs::LOGICAL_LABEL => {
                            let material = decode(branch.recv::<TestUiInputs>().await?)?;
                            let args = &material["request"];
                            if let Some(subject) = frontend_subject(last_build.as_ref(), &material["inputs"]) {
                                let review = approved_review(last_review.as_ref(), &subject);
                                if args.get("review").is_some_and(|id| id.as_u64() != review) {
                                    builder_ui.send::<TestUiUnavailable>(&b"stale_review".as_slice()).await?;
                                } else {
                                    let bytes = encode(&json!({"arguments":{"suite":args["suite"]},"subject":subject,"review":review}))?;
                                    builder_ui.send::<VersionedSuiteUi>(&Arguments(bytes)).await?;
                                }
                            } else {
                                builder_ui.send::<TestUiUnavailable>(&b"unavailable_inputs".as_slice()).await?;
                            }
                            builder_ui.recv::<TestUiSampled>().await?;
                            builder_ui.send::<TestUiSampled>(&()).await?;
                            continue;
                        }
                        <Closed<UI_TEST_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<UI_TEST_CLOSED>>().await?;
                            builder_ui.send::<Closed<UI_TEST_CLOSED>>(&()).await?;
                            continue;
                        }
                        ReviewUiInputs::LOGICAL_LABEL => {
                            let material = decode(branch.recv::<ReviewUiInputs>().await?)?;
                            let subject = frontend_subject(last_build.as_ref(), &material["inputs"]);
                            match subject {
                                None => builder_ui.send::<ReviewUiUnavailable>(&b"unavailable_inputs".as_slice()).await?,
                                Some(s) if material["request"].get("subject").is_some_and(|p| *p != s) =>
                                    builder_ui.send::<ReviewUiUnavailable>(&b"stale_subject".as_slice()).await?,
                                Some(s) if last_review.as_ref().is_some_and(|r| r["data"]["status"]=="changes_requested" && r["data"]["subject"]==s) =>
                                    builder_ui.send::<ReviewUiUnavailable>(&b"rework_required".as_slice()).await?,
                                Some(s) => {
                                    let data = encode(&json!({"arguments":{"pr_id":"frontend_dev"},"subject":s}))?;
                                    builder_ui.send::<ReviewUiSubject>(&Arguments(data)).await?;
                                }
                            }
                            builder_ui.recv::<ReviewUiSampled>().await?;
                            builder_ui.send::<ReviewUiSampled>(&()).await?;
                            continue;
                        }
                        ReviewUiRecord::LOGICAL_LABEL => {
                            let bytes = branch.recv::<ReviewUiRecord>().await?.to_vec();
                            let actual = decode(&bytes)?;
                            if actual["data"]["receipt"].is_u64() { last_review=Some(actual); }
                            builder_ui.send::<ReviewedUi>(&bytes.as_slice()).await?;
                            continue;
                        }
                        <Closed<UI_BUILD_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<UI_BUILD_CLOSED>>().await?;
                            continue;
                        }
                        <Closed<UI_REVIEW_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<UI_REVIEW_CLOSED>>().await?;
                            builder_ui.send::<Closed<UI_REVIEW_CLOSED>>(&()).await?;
                            continue;
                        }
                        UiRegistryReturned::LOGICAL_LABEL => {
                            branch.recv::<UiRegistryReturned>().await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!("unexpected 8H frontend build operation {label}"))),
                    };
                    builder_ui.send::<BuiltUi>(&encode(&result)?.as_slice()).await?;
                }
                Ok::<(),ShellError>(())
            };
            async {
                loop {
                    let branch = reviewer.offer().await?;
                    let result = match branch.label() {
                        ReviewUiSubject::LOGICAL_LABEL => {
                            let request = branch.recv::<ReviewUiSubject>().await?;
                            let subject = decode(request.as_bytes())?["subject"].take();
                            let response = simulator.submit(request)?;
                            reviewer.send::<ReviewUiSampled>(&()).await?;
                            let actual = response.await?;
                            if actual["data"]["subject"] != subject || actual["data"]["service"] != "frontend_dev"
                                || actual["data"]["pr_id"] != "frontend_dev" || actual["data"]["receipt"].as_u64().is_none_or(|id| id == 0) {
                                return Err(ShellError::message("8H frontend review used a different build"));
                            }
                            reviewer.send::<ReviewUiRecord>(&encode(&actual)?.as_slice()).await?;
                            continue;
                        }
                        ReviewUiUnavailable::LOGICAL_LABEL => {
                            let reason = std::str::from_utf8(branch.recv::<ReviewUiUnavailable>().await?)
                                .map_err(|_| ShellError::message("invalid frontend review reason"))?.to_owned();
                            reviewer.send::<ReviewUiSampled>(&()).await?;
                            let result = encode(&json!({"success":false,"status":reason,"service":"frontend_dev"}))?;
                            reviewer.send::<ReviewUiRecord>(&result.as_slice()).await?;
                            continue;
                        }
                        ReviewBSubject::LOGICAL_LABEL => {
                            let request = branch.recv::<ReviewBSubject>().await?;
                            let subject = decode(request.as_bytes())?["subject"].take();
                            let response = simulator.submit(request)?;
                            reviewer.send::<ReviewBSampled>(&()).await?;
                            let actual = response.await?;
                            if actual["data"]["subject"] != subject || actual["data"]["service"] != "service_b"
                                || actual["data"]["pr_id"] != "service_b" || actual["data"]["receipt"].as_u64().is_none_or(|id| id == 0) {
                                return Err(ShellError::message("8H backend B review used different material"));
                            }
                            actual
                        }
                        ReviewBUnavailable::LOGICAL_LABEL => {
                            let reason = std::str::from_utf8(branch.recv::<ReviewBUnavailable>().await?)
                                .map_err(|_| ShellError::message("invalid 8H backend B review result"))?.to_owned();
                            reviewer.send::<ReviewBSampled>(&()).await?;
                            json!({"success":false,"status":reason,"service":"service_b"})
                        }
                        <Closed<DEPENDENT_REVIEW>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<DEPENDENT_REVIEW>>().await?;
                            continue;
                        }
                        <Closed<UI_REVIEW_CLOSED>>::LOGICAL_LABEL => {
                            branch.recv::<Closed<UI_REVIEW_CLOSED>>().await?;
                            continue;
                        }
                        ReviewFileClosed::LOGICAL_LABEL => {
                            branch.recv::<ReviewFileClosed>().await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!("unexpected 8H dependent service review {label}"))),
                    };
                    reviewer.send::<ReviewBRecord>(&encode(&result)?.as_slice()).await?;
                }
                Ok::<(), ShellError>(())
            };
            async { file_metadata::run(&mut b_data, b_file, [B_FILES[0], B_FILES[1]]).await };
            async { file_metadata::run(&mut ui_data, ui_file, [UI_FILES[0], UI_FILES[1]]).await };
            async {
                private_io::run(&mut b_io, PrivateFs::new(b_terminal, bus, &B_FILES)).await
            };
            async {
                private_io::run(&mut ui_io, PrivateFs::new(ui_terminal, bus, &UI_FILES)).await
            };
            async {
                let file = b_vm.recv::<Loan<B_FILE>>().await?;
                let [mut request, mut reply] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [mut build, mut built] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let edit = ChoreoFsFile::new(B_FILES[0], file)
                    .write_as::<Edit<B_FILE>>(&mut request)
                    .read_as::<Defined<B_FILE>>(&mut reply)
                    .file(B_FILES[1])?.write_as::<BuildB>(&mut build).read_as::<BuiltB>(&mut built);
                let notices = b_vm.recv::<Loan<B_NOTICES>>().await?;
                let notices = ChoreoFsFile::new(B_FILES[2], notices).file(B_FILES[3])?.file(B_FILES[4])?.file(B_FILES[5])?.file(B_FILES[6])?.file(B_FILES[7])?;
                let files = ChoreoFsFiles::new(b_vm).file(edit)?.file(notices)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut b_vm, (notices,(edit, ()))) = files.into_parts();
                notices.into_endpoint().send::<FileExit>(&status).await?;
                let mut file = edit.into_endpoint();
                file.send::<Closed<B_CLOSED>>(&()).await?;
                file.send::<Closed<BUILDER_B>>(&()).await?;
                file.send::<FileExit>(&status).await?;
                b_vm.send::<Exit>(&status).await?;
                b_vm.send::<Loan<B_FILE>>(file).await?;
                Ok::<(), ShellError>(())
            };
            async {
                let file = ui_vm.recv::<Loan<UI_FILE>>().await?;
                let [mut request, mut reply] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let [mut build,mut built] = [();2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let edit = ChoreoFsFile::new(UI_FILES[0], file)
                    .write_as::<Edit<UI_FILE>>(&mut request)
                    .read_as::<Defined<UI_FILE>>(&mut reply)
                    .file(UI_FILES[1])?.write_as::<BuildUi>(&mut build).read_as::<BuiltUi>(&mut built);
                let notices = ui_vm.recv::<Loan<UI_NOTICES>>().await?;
                let notices = ChoreoFsFile::new(UI_FILES[2], notices).file(UI_FILES[3])?.file(UI_FILES[4])?.file(UI_FILES[5])?.file(UI_FILES[6])?.file(UI_FILES[7])?.file(UI_FILES[8])?;
                let files = ChoreoFsFiles::new(ui_vm).file(edit)?.file(notices)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut ui_vm, (notices,(edit, ()))) = files.into_parts();
                notices.into_endpoint().send::<FileExit>(&status).await?;
                let mut file = edit.into_endpoint();
                file.send::<Closed<UI_CLOSED>>(&()).await?;
                file.send::<Closed<UI_BUILD_CLOSED>>(&()).await?;
                file.send::<FileExit>(&status).await?;
                ui_vm.send::<Exit>(&status).await?;
                ui_vm.send::<Loan<UI_FILE>>(file).await?;
                Ok::<(), ShellError>(())
            };
            async { notices::a(a_notice_data, a_notices).await };
            async { notices::b(b_notice_data, b_notices).await };
            async { notices::ui(ui_notice_data, ui_notices).await };
            async { notices::ops(ops_notice_data, ops_notices).await };
            async { file_metadata::run(&mut db_data, database, DB_FILES).await };
            async {
                file_metadata::run(&mut a_data, a_file, [A_FILES[0], A_FILES[1], A_FILES[2]]).await?;
                async {
                    let [mut a, mut b, mut ui] = a_data.par()?;
                    async {
                        let _file = a.recv::<Loan<A_FILE>>().await?;
                    };
                    async {
                        let _file = b.recv::<Loan<B_FILE>>().await?;
                    };
                    async {
                        let _file = ui.recv::<Loan<UI_FILE>>().await?;
                    };
                    Ok(())
                }
                .await?;
                async {
                    let [mut gateway, mut builder] = a_data.par()?;
                    async {
                        gateway.send::<Closed<GATEWAY_OWNER>>(&()).await?;
                    };
                    async {
                        builder.send::<Closed<BUILD_CLOSED>>(&()).await?;
                    };
                    Ok(())
                }
                .await?;
                let _registry = a_data.recv::<Loan<REGISTRY_FILE>>().await?;
                a_data.send::<Closed<REGISTRY_DATA>>(&()).await?;
                Ok::<(), ShellError>(())
            };
            async {
                private_io::run(&mut db_io, PrivateFs::new(db_terminal, bus, &DB_FILES)).await
            };
            async { private_io::run(&mut a_io, PrivateFs::new(a_terminal, bus, &A_FILES)).await };
            async {
                let database = db_vm.recv::<Loan<DATABASE>>().await?;
                let [mut request, mut reply] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let migration = ChoreoFsFile::new(DB_FILES[0], database)
                    .write_as::<Migrate>(&mut request)
                    .read_as::<Migrated>(&mut reply);
                let files = ChoreoFsFiles::new(db_vm).file(migration)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm, (migration, ())) = files.into_parts();
                migration.into_endpoint().send::<FileExit>(&status).await?;
                vm.send::<Exit>(&status).await?;
                Ok::<(), ShellError>(())
            };
            async {
                let endpoint = a_vm.recv::<Loan<A_FILE>>().await?;
                let [mut request, mut reply, mut schema, mut edit, mut defined] =
                    [(); 5].map(|_| vec![0; GUEST_MEMORY_BYTES]);
                let service = ChoreoFsFile::new(A_FILES[0], endpoint)
                    .write_as::<Implement>(&mut request)
                    .read_as::<Implemented>(&mut reply)
                    .file(A_FILES[1])?
                    .read_as::<SchemaNotice>(&mut schema)
                    .file(A_FILES[2])?
                    .write_as::<Edit<A_FILE>>(&mut edit)
                    .read_as::<Defined<A_FILE>>(&mut defined);
                let notices = a_vm.recv::<Loan<A_NOTICES>>().await?;
                let notices = ChoreoFsFile::new(A_FILES[3], notices).file(A_FILES[4])?.file(A_FILES[5])?.file(A_FILES[6])?;
                let files = ChoreoFsFiles::new(a_vm).file(service)?.file(notices)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(wash, GuestMemory::new(&mut memory), files)?;
                let (exit, files) = guest.run().await?;
                let status = exit.status() as i32;
                let (mut vm, (notices,(service, ()))) = files.into_parts();
                notices.into_endpoint().send::<FileExit>(&status).await?;
                let mut service = service.into_endpoint();
                service.send::<Closed<A_CLOSED>>(&()).await?;
                service.send::<FileExit>(&status).await?;
                vm.send::<Exit>(&status).await?;
                vm.send::<Loan<A_FILE>>(service).await?;
                Ok::<(), ShellError>(())
            };
            Ok(())
        }
        .await;
        bus.checkpoint(SESSION, tap.checkpoint());
        result
    };
    let result = hibana_runtime::race(trial, io.run(bus)).await;
    io.finish(bus, result, Some("platform_releases")).await
}
