use super::*;
use crate::pipeline::{
    arguments::{ARTIFACT_PUBLICATION, COMPILE},
    global::{
        BACKEND_DEV, BACKEND_FILE, Compile, Compiled, FRONTEND_DEV, FRONTEND_FILE, Publish,
        Published, ReadBuild, RegisterArtifact, RegistryIntent, RegistryLoan, publication,
    },
};

#[test]
fn only_terminal_checks_can_request_a_pipeline_stop() {
    use crate::pipeline::arguments::FAILED_CHECK;
    let migration = json!({"success":false,"tool_name":"run_db_migration",
        "data":{"receipt":7,"status":"migration_failed","migration_type":"test_migration"}});
    let smoke = json!({"success":false,"tool_name":"run_smoke_tests",
        "data":{"receipt":9,"deployment":8,"status":"smoke_failed","target":"staging"}});
    let accepts = |value: &serde_json::Value| {
        Arguments::<FAILED_CHECK>::from_bytes(&serde_json::to_vec(value).unwrap()).is_ok()
    };
    assert!(accepts(&migration));
    assert!(accepts(&smoke));
    let mut green = smoke.clone();
    green["data"]["target"] = json!("PROD_GREEN");
    assert!(accepts(&green));
    for (original, pointer, replacement) in [
        (&migration, "/success", json!(true)),
        (&migration, "/data/receipt", json!(0)),
        (
            &migration,
            "/data/migration_type",
            json!("production_migration"),
        ),
        (&migration, "/data/status", json!("invalid_request")),
        (&smoke, "/data/deployment", json!(0)),
        (&smoke, "/data/target", json!("canary_33")),
        (&smoke, "/data/target", json!("canary_66")),
        (&smoke, "/tool_name", json!("run_security_scan")),
    ] {
        let mut input = original.clone();
        *input.pointer_mut(pointer).unwrap() = replacement;
        assert!(!accepts(&input), "{input}");
    }
    assert!(!accepts(
        &json!({"success":false,"status":"rejected","review":{"reject":["frontend"]}})
    ));
}

#[test]
fn checkout_uses_the_scan_of_each_retrieved_build_including_a_rejection() {
    let previous = json!({"success":true,"data":{"build":2,"component":"frontend","receipt":7}});
    let rejected = json!({"success":false,"data":{"build":5,"component":"backend","receipt":9}});
    let scans = [(2, previous.clone()), (5, rejected.clone())].into();
    let checkout = json!({"data":{"artifacts":{"frontend_image":2,"backend_image":5}}});
    let report = release_workspace_report(checkout.clone(), &scans);
    assert_eq!(
        report,
        json!({"checkout":checkout,"scans":{"frontend":previous,"backend":rejected}})
    );
    let replacement = json!({"data":{"artifacts":{"frontend_image":12,"backend_image":5}}});
    assert_eq!(
        release_workspace_report(replacement, &scans)["scans"],
        json!({"backend":rejected})
    );
    let wrong_component = json!({"data":{"artifacts":{"frontend_image":5}}});
    assert_eq!(
        release_workspace_report(wrong_component, &scans)["scans"],
        json!({})
    );
}

#[test]
fn qa_rebuild_uses_the_received_failure_and_preserves_the_unreplaced_component() {
    let report = json!({"success":false,"tool_name":"run_integration_tests",
        "data":{"suite":"api_integration","engineer":"QA_ENGINEER","receipt":17,
                "artifacts":{"frontend_image":2,"backend_image":5},"status":"tests_failed"}});
    let mut evidence = json!({"report":report,"test_request":{
        "success":true,"tool_name":"run_db_migration",
        "data":{"receipt":14,"migration_type":"test_migration"}}});
    let mut published = json!({"frontend_image":2,"backend_image":5})
        .as_object()
        .unwrap()
        .clone();
    for image in ["frontend_image", "backend_image"] {
        assert!(qa_rebuild_matches(&report, image, &evidence, &published));
    }
    // Rebuilding both components may retain the first component's new image
    // while the second is replaced from the same actual failed QA receipt.
    published.insert("frontend_image".into(), json!(21));
    assert!(!qa_rebuild_matches(
        &report,
        "frontend_image",
        &evidence,
        &published
    ));
    assert!(qa_rebuild_matches(
        &report,
        "backend_image",
        &evidence,
        &published
    ));
    for (pointer, value) in [
        ("/data/receipt", json!(18)),
        ("/data/artifacts/backend_image", json!(6)),
        ("/data/engineer", json!("RELEASE_ENGINEER")),
        ("/data/suite", json!("user_flows")),
        ("/tool_name", json!("run_e2e_tests")),
        ("/success", json!(true)),
    ] {
        let mut changed = report.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        assert!(!qa_rebuild_matches(
            &changed,
            "backend_image",
            &evidence,
            &published
        ));
    }
    evidence["test_request"] = serde_json::Value::Null;
    assert!(!qa_rebuild_matches(
        &report,
        "backend_image",
        &evidence,
        &published
    ));
    // A passing current retest supersedes the old failure of that same suite.
    evidence["test_request"] = json!({"success":true});
    evidence["report"]["success"] = json!(true);
    evidence["report"]["data"]["receipt"] = json!(22);
    assert!(!qa_rebuild_matches(
        &report,
        "backend_image",
        &evidence,
        &published
    ));

    // The end-to-end result uses its own actual suite receipt. A successful
    // integration retest does not erase a still-current failed end-to-end run.
    let mut e2e = report.clone();
    e2e["tool_name"] = json!("run_e2e_tests");
    e2e["data"]["suite"] = json!("user_flows");
    e2e["data"]["receipt"] = json!(23);
    evidence = json!({"report":e2e,"test_request":{"success":true}});
    assert!(qa_rebuild_matches(
        &e2e,
        "backend_image",
        &evidence,
        &published
    ));
    assert!(!qa_rebuild_matches(
        &e2e,
        "frontend_image",
        &evidence,
        &published
    ));
}

// Stop the other developer immediately after accepting its compile request.
// The first image must be inspectable with the same registry right while
// the second developer still owns the build server and has sent no reply.
#[hibana_runtime::scope]
async fn inspect_first_image<
    const FIRST: u8,
    const FIRST_FILE: u8,
    const SECOND: u8,
    const SECOND_FILE: u8,
    const COMPONENT: u8,
>(
    artifact: &[u8],
    other_component: &[u8],
    inspected_component: &[u8],
) -> ShellResult<()>
where
    Arguments<FIRST, ARTIFACT_PUBLICATION>: crate::shell::imp::service::SimulatorOperation<2>
        + for<'a> hibana::runtime::wire::WirePayload<
            Decoded<'a> = hibana::runtime::wire::ReceivedPayload<
                'a,
                Arguments<FIRST, ARTIFACT_PUBLICATION>,
            >,
        >,
{
    let publish = g::seq(
        g::send::<POOL, FIRST, BuildLoan>(),
        g::seq(
            publication::<FIRST, FIRST_FILE, REGISTRY_OWNER>(),
            g::send::<FIRST, POOL, BuildLoan>(),
        ),
    );
    let compile = g::seq(
        g::send::<POOL, SECOND, BuildLoan>(),
        g::seq(
            g::send::<SECOND_FILE, BUILD_SERVER, Compile<COMPONENT>>(),
            g::seq(
                g::send::<BUILD_SERVER, SECOND_FILE, Compiled>(),
                g::send::<SECOND, POOL, BuildLoan>(),
            ),
        ),
    );
    let source = g::seq(
        g::seq(
            g::send::<MASTER_DATA, MASTER_VM, Loan<MASTER_FILE>>(),
            g::par(
                g::seq(
                    g::send::<REVIEW_DATA, REGISTRY_SERVICE, Loan<REVIEW_FILE>>(),
                    g::send::<REVIEW_DATA, REGISTRY_OWNER, Loan<REVIEW_VM>>(),
                ),
                g::par(
                    g::send::<QA_REGISTRY_DATA, REGISTRY_SERVICE, Loan<QA_REGISTRY_FILE>>(),
                    g::send::<RELEASE_DATA, REGISTRY_SERVICE, Loan<RELEASE_FILE>>(),
                ),
            ),
        ),
        g::seq(
            publish,
            g::par(
                compile,
                g::seq(
                    g::par(
                        registry_access(),
                        g::seq(
                            g::send::<STAGING_ENV, ARTIFACT_STORE, StageClosed>(),
                            g::send::<ARTIFACT_STORE, QA, StageClosed>(),
                        ),
                    ),
                    g::seq(
                        g::send::<MASTER_FILE, ARTIFACT_STORE, RegistryClosed>(),
                        g::send::<ARTIFACT_STORE, BUILD_MASTER, WorkspaceClosed>(),
                    ),
                ),
            ),
        ),
    );
    let session = SessionId::new(SESSION);
    let (bus, _, _) = Bus::open(
        [],
        [
            BUILD_SERVER,
            ARTIFACT_STORE,
            REVIEW_FILE,
            REVIEW_VM,
            QA_REGISTRY_FILE,
            RELEASE_FILE,
            MASTER_FILE,
        ]
        .map(|role| (session, role)),
    );
    let mut slab = vec![0; 128 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    let mut qa = rv.enter(session, &project::<QA>(&source))?;
    let mut stage = rv.enter(session, &project::<STAGING_ENV>(&source))?;
    let mut pool = rv.enter(session, &project::<POOL>(&source))?;
    let mut registry = rv.enter(session, &project::<REGISTRY_OWNER>(&source))?;
    let workspace = rv.enter(session, &project::<BUILD_SERVER>(&source))?;
    let store = rv.enter(session, &project::<ARTIFACT_STORE>(&source))?;
    let mut first = rv.enter(session, &project::<FIRST>(&source))?;
    let mut first_file = rv.enter(session, &project::<FIRST_FILE>(&source))?;
    let mut second = rv.enter(session, &project::<SECOND>(&source))?;
    let mut second_file = rv.enter(session, &project::<SECOND_FILE>(&source))?;
    let mut service = rv.enter(session, &project::<REGISTRY_SERVICE>(&source))?;
    let mut qa_data = rv.enter(session, &project::<QA_REGISTRY_DATA>(&source))?;
    let qa_file = rv.enter(session, &project::<QA_REGISTRY_FILE>(&source))?;
    let mut release_data = rv.enter(session, &project::<RELEASE_DATA>(&source))?;
    let release_file = rv.enter(session, &project::<RELEASE_FILE>(&source))?;
    let mut data = rv.enter(session, &project::<REVIEW_DATA>(&source))?;
    let file = rv.enter(session, &project::<REVIEW_FILE>(&source))?;
    let review_vm = rv.enter(session, &project::<REVIEW_VM>(&source))?;
    let mut build_master = rv.enter(session, &project::<BUILD_MASTER>(&source))?;
    let mut master = rv.enter(session, &project::<MASTER_VM>(&source))?;
    let mut master_data = rv.enter(session, &project::<MASTER_DATA>(&source))?;
    let master_file = rv.enter(session, &project::<MASTER_FILE>(&source))?;
    master_data.send::<Loan<MASTER_FILE>>(master_file).await?;
    let mut report_file = master.recv::<Loan<MASTER_FILE>>().await?;
    data.send::<Loan<REVIEW_FILE>>(file).await?;
    data.send::<Loan<REVIEW_VM>>(review_vm).await?;
    qa_data.send::<Loan<QA_REGISTRY_FILE>>(qa_file).await?;
    release_data
        .send::<Loan<RELEASE_FILE>>(release_file)
        .await?;
    let mut review_vm = registry.recv::<Loan<REVIEW_VM>>().await?;
    let (mut review_file, mut qa_file, mut release_file) = async {
        let [mut review, mut checkout, mut release] = service.par()?;
        async { review.recv::<Loan<REVIEW_FILE>>().await };
        async { checkout.recv::<Loan<QA_REGISTRY_FILE>>().await };
        async { release.recv::<Loan<RELEASE_FILE>>().await };
    }
    .await?;

    pool.send::<BuildLoan>(workspace).await?;
    let mut workspace = first.recv::<BuildLoan>().await?;
    first_file
        .send::<Publish<FIRST>>(&Arguments::from_bytes(artifact)?)
        .await?;
    let admitted =
        Arguments::<FIRST>::from_bytes(first.recv::<Publish<FIRST>>().await?.as_bytes())?;
    let tested = br#"{"success":true}"#;
    workspace
        .send::<RegistryAccepted<FIRST>>(&ReviewReply::from_bytes(tested)?)
        .await?;
    assert_eq!(registry.recv::<RegistryAccepted<FIRST>>().await?, tested);
    first.send::<RegistryIntent<FIRST>>(&admitted).await?;
    assert_eq!(
        registry.recv::<RegistryIntent<FIRST>>().await?.as_bytes(),
        artifact
    );
    registry.send::<RegistryLoan>(store).await?;
    let mut store = first.recv::<RegistryLoan>().await?;
    let args = Arguments::<FIRST, ARTIFACT_PUBLICATION>::from(admitted);
    let effects = crate::pipeline::tests::Calls::default();
    let (build_request, publication_request) = async {
        let [mut build, mut registry_file] = registry.par()?;
        async {
            workspace.send::<ReadBuild<FIRST>>(&args).await?;
            Ok::<_, ShellError>(ResourceReceipt::retain(
                build.recv::<ReadBuild<FIRST>>().await?,
            ))
        };
        async {
            store.send::<RegisterArtifact<FIRST>>(&args).await?;
            Ok::<_, ShellError>(ResourceReceipt::retain(
                registry_file.recv::<RegisterArtifact<FIRST>>().await?,
            ))
        };
    }
    .await?;
    assert_eq!(build_request.as_bytes(), artifact);
    assert_eq!(publication_request.as_bytes(), artifact);
    let reply = effects
        .apply_resources([build_request, publication_request])
        .await?;
    assert_eq!(reply["tool"], "publish_artifact");
    let bytes = crate::imp::json::encode(&reply)?;
    registry.send::<Published>(&bytes.as_slice()).await?;
    let published = first.recv::<Published>().await?.to_vec();
    first.send::<RegistryLoan>(store).await?;
    let store = registry.recv::<RegistryLoan>().await?;
    first.send::<Published>(&published.as_slice()).await?;
    assert_eq!(first_file.recv::<Published>().await?, bytes);
    first.send::<BuildLoan>(workspace).await?;
    let workspace = pool.recv::<BuildLoan>().await?;

    pool.send::<BuildLoan>(workspace).await?;
    let mut compiling = second.recv::<BuildLoan>().await?;
    second_file
        .send::<Compile<COMPONENT>>(&Arguments::<COMPONENT, COMPILE>::from_bytes(
            other_component,
        )?)
        .await?;
    let pending = compiling.recv::<Compile<COMPONENT>>().await?;
    assert_eq!(pending.as_bytes(), other_component);
    async {
        async { registry_store(store, &mut registry, &effects).await };
        async {
            stage.send::<StageClosed>(&0).await?;
            assert_eq!(qa.recv::<StageClosed>().await?, 0);
            Ok::<(), ShellError>(())
        };
        if FIRST == BACKEND_DEV {
            release_file.send::<ReleaseRegistryClosed>(&0).await?;
            assert!(
                report_file
                    .recv::<ReleaseWorkspaceReport>()
                    .await?
                    .is_empty()
            );
            qa_file.send::<QaRegistryClosed>(&0).await?;
            assert!(report_file.recv::<QaWorkspaceReport>().await?.is_empty());
        }
        let submission = Arguments::from_bytes(br#"{"frontend":1,"backend":2,"reject":[]}"#)?;
        if FIRST == BACKEND_DEV {
            let mut premature = core::pin::pin!(review_file.send::<SubmitSecurityVerdict>(&submission));
            let admitted = core::future::poll_fn(|cx| core::task::Poll::Ready(
                matches!(premature.as_mut().poll(cx), core::task::Poll::Ready(Ok(())))
            )).await;
            assert!(!admitted, "the reviewer has not received a security request");
        }
        let qa_checkout = if FIRST == FRONTEND_DEV {
            let request = Arguments::from_bytes(br#"{"target":"test_harness"}"#)?;
            qa_file.send::<PullForQa>(&request).await?;
            let pulled = crate::imp::json::decode(qa_file.recv::<QaRegistryResult>().await?)?;
            assert_eq!(pulled["agent"], "QA_ENGINEER");
            assert_eq!(pulled["tool"], "pull_artifacts");
            Some(pulled)
        } else {
            None
        };
        let pull = Arguments::<SECURITY_WORKSPACE>::from_bytes(br#"{"target":"security_scan"}"#)?;
        review_file.send::<Pull>(&pull).await?;
        let pulled = crate::imp::json::decode(review_file.recv::<Pulled>().await?)?;
        assert_eq!(pulled["agent"], "SECURITY_REVIEWER");
        assert_eq!(pulled["tool"], "pull_artifacts");
        assert_eq!(pulled["arguments"]["target"], "security_scan");
        review_file
            .send::<Scan>(&Arguments::from_bytes(inspected_component)?)
            .await?;
        let scanned = crate::imp::json::decode(review_file.recv::<Scanned>().await?)?;
        assert_eq!(scanned["agent"], "SECURITY_REVIEWER");
        assert_eq!(scanned["tool"], "run_security_scan");
        assert_eq!(
            scanned["arguments"],
            crate::imp::json::decode(inspected_component)?
        );
        report_file.send::<RequestSecurity>(&pull).await?;
        assert_eq!(build_master.recv::<RequestSecurity>().await?.as_bytes(), pull.as_bytes());
        let candidate = br#"{"success":true,"publications":{"frontend":{"data":{"build":1}},"backend":{"data":{"build":2}}}}"#;
        build_master.send::<ReviewCandidate>(&ReviewReply::from_bytes(candidate)?).await?;
        assert_eq!(
            crate::imp::json::decode(review_file.recv::<SecurityOrder>().await?)?,
            crate::imp::json::decode(candidate)?
        );
        review_file
            .send::<SubmitSecurityVerdict>(&submission)
            .await?;
        let invalid =
            crate::imp::json::decode(review_file.recv::<SecurityVerdictReceipt>().await?)?;
        assert_eq!(invalid["status"], "invalid_review");
        // No prior pull, scan, or unread QA checkout occupies this stream.
        assert_eq!(
            crate::imp::json::decode(report_file.recv::<RegistryReport>().await?)?,
            invalid
        );
        review_file.send::<Pull>(&pull).await?;
        let again = crate::imp::json::decode(review_file.recv::<Pulled>().await?)?;
        assert_eq!(again["arguments"], pulled["arguments"]);
        assert_eq!(
            crate::imp::json::decode(review_file.recv::<SecurityOrder>().await?)?,
            crate::imp::json::decode(candidate)?
        );
        review_file
            .send::<SubmitSecurityVerdict>(&submission)
            .await?;
        let resubmitted_report =
            crate::imp::json::decode(report_file.recv::<RegistryReport>().await?)?;
        let resubmitted =
            crate::imp::json::decode(review_file.recv::<SecurityVerdictReceipt>().await?)?;
        assert_eq!(resubmitted["status"], "invalid_review");
        assert_eq!(resubmitted_report, resubmitted);
        assert_eq!(
            crate::imp::json::decode(review_file.recv::<SecurityOrder>().await?)?,
            crate::imp::json::decode(candidate)?
        );
        if FIRST == FRONTEND_DEV {
            review_file.send::<FinishSecurityInspection>(&0).await?;
        }
        review_file.send::<WithdrawReview>(&0).await?;
        assert_eq!(
            crate::imp::json::decode(report_file.recv::<RegistryReport>().await?)?["status"],
            "review_withdrawn"
        );
        if FIRST == BACKEND_DEV {
            review_file.send::<FinishSecurityInspection>(&0).await?;
        }
        review_vm.send::<FinishSecurityReview>(&0).await?;
        assert!(report_file.recv::<RegistryReport>().await?.is_empty());
        assert_eq!(review_file.recv::<SecurityReviewFinished>().await?, 0);
        report_file.send::<SecurityOrdersClosed>(&0).await?;
        let closed = build_master.recv::<SecurityOrdersClosed>().await?;
        build_master.send::<SecurityOrdersClosed>(&closed).await?;
        if let Some(pulled) = qa_checkout {
            assert_eq!(
                crate::imp::json::decode(report_file.recv::<QaWorkspaceReport>().await?)?,
                pulled
            );
            qa_file.send::<QaRegistryClosed>(&0).await?;
            assert!(report_file.recv::<QaWorkspaceReport>().await?.is_empty());
            release_file
                .send::<PullForProduction>(&Arguments::from_bytes(
                    br#"{"target":"production_deploy"}"#,
                )?)
                .await?;
            let reply =
                crate::imp::json::decode(release_file.recv::<ProductionWorkspace>().await?)?;
            assert_eq!(reply["agent"], "RELEASE_ENGINEER");
            assert_eq!(
                crate::imp::json::decode(report_file.recv::<ReleaseWorkspaceReport>().await?)?,
                json!({"checkout":reply,"scans":{}})
            );
            release_file.send::<ReleaseRegistryClosed>(&0).await?;
            assert!(
                report_file
                    .recv::<ReleaseWorkspaceReport>()
                    .await?
                    .is_empty()
            );
        }
        report_file.send::<RegistryClosed>(&0).await?;
        assert_eq!(build_master.recv::<WorkspaceClosed>().await?, 0);
        Ok::<(), ShellError>(())
    }
    .await?;
    let compiled = effects.apply(pending).await?;
    assert_eq!(
        compiled["arguments"],
        crate::imp::json::decode(other_component)?
    );
    let reply = crate::imp::json::encode(&compiled)?;
    compiling.send::<Compiled>(&reply.as_slice()).await?;
    assert_eq!(second_file.recv::<Compiled>().await?, reply);
    second.send::<BuildLoan>(compiling).await?;
    let _workspace = pool.recv::<BuildLoan>().await?;
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn registry_inspection_can_finish_while_the_other_developer_holds_the_build_server()
-> ShellResult<()> {
    use crate::pipeline::arguments::{BACKEND_COMPONENT, FRONTEND_COMPONENT};
    hibana_runtime::race(
        async {
            inspect_first_image::<
                FRONTEND_DEV,
                FRONTEND_FILE,
                BACKEND_DEV,
                BACKEND_FILE,
                BACKEND_COMPONENT,
            >(
                br#"{"artifact":"frontend_image"}"#,
                br#"{"component":"backend"}"#,
                br#"{"component":"frontend"}"#,
            )
            .await?;
            inspect_first_image::<
                BACKEND_DEV,
                BACKEND_FILE,
                FRONTEND_DEV,
                FRONTEND_FILE,
                FRONTEND_COMPONENT,
            >(
                br#"{"artifact":"backend_image"}"#,
                br#"{"component":"frontend"}"#,
                br#"{"component":"backend"}"#,
            )
            .await
        },
        hibana_runtime::host::deadline(std::time::Duration::from_secs(5)),
    )
    .await
}

#[test]
fn hard_pipeline_projects() {
    assert_eq!(g::diagnose(&source()), None);
}
