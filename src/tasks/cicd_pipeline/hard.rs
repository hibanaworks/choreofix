//! The registry checks the reviewed images before releasing a migration to the database resources.
use super::global::{RegistryAccepted, RegistryIntent, RegistryLoan, RegistryRejected};
use super::{
    arguments::{
        Arguments, BACKEND_COMPONENT, FRONTEND_COMPONENT, MIGRATION, PRODUCTION_WORKSPACE,
        SECURITY_COMPONENT, SECURITY_WORKSPACE, STAGING_ENVIRONMENT,
    },
    files,
    global::{
        ARTIFACT_STORE, BACKEND_DATA, BACKEND_DEV, BACKEND_FILE, BACKEND_IO, BACKEND_VM,
        BUILD_MASTER, BUILD_SERVER, BeginBackend, BeginFrontend, BuildReport, ChooseBackend,
        ChooseFrontend, Compile, Compiled, E2e, E2eTested, FRONTEND_DATA, FRONTEND_DEV,
        FRONTEND_FILE, FRONTEND_IO, FRONTEND_VM, Integrated, Integration, MASTER_DATA, MASTER_FILE,
        MASTER_IO, MASTER_VM, Publish, Published, PullForQa, QA, QA_DATA, QA_FILE, QA_IO, QA_VM,
        QaReport, REGISTRY_OWNER, RELEASE_DATA, RELEASE_FILE, RELEASE_IO, RELEASE_VM, ReadBuild,
        RegisterArtifact, Revise, TEST_ENV, UnitTest, UnitTested, WorkspaceAvailable,
        WorkspaceLoan,
    },
};
use crate::{
    imp::projection::rows,
    shell::{
        GUEST_MEMORY_BYTES, ShellError, ShellResult,
        global::{Exit, FileExit, Loan, file_metadata, private_io},
        imp::{
            bus::Bus,
            file_data::FileData,
            private_fs::PrivateFs,
            review_reply::ReviewReply,
            service::{ReceivedEffects, ResourceEffects, ResourceReceipt},
        },
        localside,
    },
};
use hibana::g::Message;
use hibana::{
    g,
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
    },
};
use hibana_wasip1_runtime::{ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage};
use hibana_wasip1_runtime::{
    choreofs::{ChoreoFsObject, ChoreoFsRequest},
    protocol,
};
use serde_json::json;

const DB: u8 = 33;
const POOL: u8 = 34;
const STAGING_ENV: u8 = 35;
const FILE: u8 = 36;
const DATA: u8 = 37;
const VM: u8 = 38;
const TERMINAL: u8 = 39;
const REGISTRY_SERVICE: u8 = 40;
const REVIEW_FILE: u8 = 41;
const REVIEW_DATA: u8 = 42;
const REVIEW_VM: u8 = 43;
const REVIEW_TERMINAL: u8 = 44;
const TEST_OWNER: u8 = 45;
const QA_REGISTRY_FILE: u8 = 46;
const QA_REGISTRY_DATA: u8 = 47;
const PROD_GREEN: u8 = 48;
const TRAFFIC_POOL: u8 = 49;
const FIRST_SLOT: u8 = 50;
const SECOND_SLOT: u8 = 51;
const THIRD_SLOT: u8 = 52;
const PROD_BLUE: u8 = 53;
const SESSION: u32 = 163;

type Submit = g::Msg<110, Arguments<MIGRATION>>;
type UseBuild = g::Msg<111, Arguments<MIGRATION>>;
type UseStaging = g::Msg<112, Arguments<MIGRATION>>;
type ResultBytes<'a> = g::Msg<113, &'a [u8]>;
type BuildLoan<'a> = g::Msg<114, hibana::Endpoint<'a, BUILD_SERVER>>;
pub(super) type FrontendWorkspace<'a> = g::Msg<196, hibana::Endpoint<'a, BUILD_SERVER>>;
pub(super) type BackendWorkspace<'a> = g::Msg<197, hibana::Endpoint<'a, BUILD_SERVER>>;
pub(super) type FrontendRebuildWorkspace<'a> = g::Msg<205, hibana::Endpoint<'a, BUILD_SERVER>>;
pub(super) type BackendRebuildWorkspace<'a> = g::Msg<206, hibana::Endpoint<'a, BUILD_SERVER>>;
type StagingLoan<'a> = g::Msg<115, hibana::Endpoint<'a, STAGING_ENV>>;
type Pull = g::Msg<116, Arguments<SECURITY_WORKSPACE>>;
type Scan = g::Msg<117, Arguments<SECURITY_COMPONENT>>;
type Pulled<'a> = g::Msg<118, &'a [u8]>;
type Scanned<'a> = g::Msg<119, &'a [u8]>;
type SubmitSecurityVerdict = g::Msg<170, Arguments<{ super::arguments::REVIEW_RECEIPTS }>>;
type SecurityVerdictReceipt<'a> = g::Msg<171, &'a [u8]>;
type RequestSecurity = g::Msg<215, Arguments<SECURITY_WORKSPACE>>;
type ReviewCandidate<'a> = g::Msg<216, ReviewReply<'a, true>>;
type SecurityOrder<'a> = g::Msg<217, ReviewReply<'a, true>>;
type SecurityOrdersClosed = g::Msg<218, i32>;
type WithdrawReview = g::Msg<219, i32>;
type FrontendBuildFailed<'a> = g::Msg<220, ReviewReply<'a, false>>;
type BackendBuildFailed<'a> = g::Msg<221, ReviewReply<'a, false>>;
type RetryFrontendBuild = g::Msg<222, Arguments<FRONTEND_COMPONENT>>;
type RetryBackendBuild = g::Msg<223, Arguments<BACKEND_COMPONENT>>;
type FinishSecurityReview = g::Msg<224, i32>;
type FinishSecurityInspection = g::Msg<225, i32>;
type SecurityReviewFinished = g::Msg<226, i32>;
type RegistryReport<'a> = g::Msg<120, &'a [u8]>;
type MigrationReport<'a> = g::Msg<121, &'a [u8]>;
type MigrationFileClosed = g::Msg<181, i32>;
type MigrationApproved = g::Msg<182, Arguments<MIGRATION>>;
type MigrationDeferred<'a> = g::Msg<183, ReviewReply<'a, false>>;
type RequestMigration<'a> = g::Msg<184, ReviewReply<'a, true>>;
type MigrationOrder<'a> = g::Msg<185, ReviewReply<'a, true>>;
type MigrationDispatchReceipt<'a> = g::Msg<186, &'a [u8]>;
type MigrationOrdersClosed = g::Msg<187, i32>;
type StopMigrationOrders = g::Msg<188, i32>;
type MigrationReaderStopped = g::Msg<189, i32>;
type RequestFrontendRebuild<'a> = g::Msg<198, ReviewReply<'a, false>>;
type RequestBackendRebuild<'a> = g::Msg<199, ReviewReply<'a, false>>;
type FrontendDispatched<'a> = g::Msg<200, ReviewReply<'a, true>>;
type BackendDispatched<'a> = g::Msg<202, ReviewReply<'a, true>>;
type FrontendRefused<'a> = g::Msg<203, ReviewReply<'a, false>>;
type BackendRefused<'a> = g::Msg<204, ReviewReply<'a, false>>;
type FrontendDispatchReceipt<'a> = g::Msg<207, &'a [u8]>;
type BackendDispatchReceipt<'a> = g::Msg<208, &'a [u8]>;
type ReportsClosed = g::Msg<209, i32>;
type RegistryClosed = g::Msg<210, i32>;
type WorkspaceClosed = g::Msg<201, i32>;
type FrontendRevisionsClosed = g::Msg<194, i32>;
type BackendRevisionsClosed = g::Msg<195, i32>;

type QaRegistryResult<'a> = g::Msg<122, &'a [u8]>;
type QaRegistryClosed = g::Msg<123, i32>;
type QaWorkspaceReport<'a> = g::Msg<124, &'a [u8]>;
// Rebuild admission asks the QA owner for its actual current suite receipt.
// This exchange uses the registry only inside its existing access stream;
// exploratory QA remains independent of the initial registry loan.
type FrontendQaEvidence<'a> = g::Msg<227, &'a [u8]>;
type FrontendQaEvidenceRequest<'a> = g::Msg<228, &'a [u8]>;
type BackendQaEvidence<'a> = g::Msg<229, &'a [u8]>;
type BackendQaEvidenceRequest<'a> = g::Msg<230, &'a [u8]>;

type PullForProduction = g::Msg<125, Arguments<PRODUCTION_WORKSPACE>>;
type ProductionWorkspace<'a> = g::Msg<126, &'a [u8]>;
type ReleaseWorkspaceReport<'a> = g::Msg<128, &'a [u8]>;
type ReleaseRegistryClosed = g::Msg<127, i32>;
type RequestQa<'a> = g::Msg<211, ReviewReply<'a, true>>;
type QaOrder<'a> = g::Msg<212, ReviewReply<'a, true>>;
type QaDispatchReceipt<'a> = g::Msg<213, &'a [u8]>;
type QaOrdersClosed = g::Msg<214, i32>;
type RequestStaging = g::Msg<129, Arguments<STAGING_ENVIRONMENT>>;
type ReleaseCandidate<'a> = g::Msg<130, ReviewReply<'a, true>>;
type QaRejectedCandidate<'a> = g::Msg<145, ReviewReply<'a, false>>;
type PublishedCandidate<'a> = g::Msg<144, &'a [u8]>;

type StageDeployment = g::Msg<146, Arguments<STAGING_ENVIRONMENT, { super::arguments::STAGE }>>;
type StageImages = g::Msg<147, ()>;
type StageWorkspace<'a> = g::Msg<148, &'a [u8]>;
type StageApproved<'a> = g::Msg<149, ReviewReply<'a, true>>;
type StageDenied<'a> = g::Msg<150, ReviewReply<'a, false>>;
type StageResult<'a> = g::Msg<151, &'a [u8]>;
type StageClosed = g::Msg<152, i32>;
type MigrationEffect<'a> = g::Msg<153, &'a [u8]>;
type StagingSmoke = g::Msg<154, Arguments<{ super::arguments::STAGING }>>;
type StagingSample<'a> = g::Msg<155, &'a [u8]>;

type GreenDeployment =
    g::Msg<156, Arguments<{ super::arguments::GREEN_ENVIRONMENT }, { super::arguments::DEPLOY }>>;
type GreenChecks = g::Msg<157, ()>;
type GreenAssessment<'a> = g::Msg<158, &'a [u8]>;
type GreenResult<'a> = g::Msg<159, &'a [u8]>;
type GreenClosed = g::Msg<160, i32>;
type GreenSmoke = g::Msg<161, Arguments<{ super::arguments::GREEN_TARGET }>>;

type Canary33 = g::Msg<162, Arguments<{ super::arguments::CANARY_33 }>>;
type FirstSlotRequest = g::Msg<163, Arguments<{ super::arguments::CANARY_33 }>>;
type FirstSlotSample = g::Msg<164, Arguments<{ super::arguments::CANARY_33 }>>;
type Canary66 = g::Msg<166, Arguments<{ super::arguments::CANARY_66 }>>;
type SecondSlotRequest = g::Msg<167, Arguments<{ super::arguments::CANARY_66 }>>;
type FirstShare66 = g::Msg<168, Arguments<{ super::arguments::CANARY_66 }>>;
type SecondShare66 = g::Msg<169, Arguments<{ super::arguments::CANARY_66 }>>;
type TrafficClosed = g::Msg<165, ()>;
type CanaryRollback<'a> = g::Msg<180, ReviewReply<'a, false>>;
type Cutover = g::Msg<172, Arguments<{ super::arguments::GREEN_ENVIRONMENT }>>;
type ThirdSlotRequest = g::Msg<173, ()>;
type DrainBlue = g::Msg<174, ()>;
type BlueRelease<'a> = g::Msg<175, ReviewReply<'a, true>>;
type CutoverReceipt<'a> = g::Msg<176, ReviewReply<'a, true>>;
type ReleaseReport<'a> = g::Msg<177, &'a [u8]>;

type PublicationReceipt<'a> = g::Msg<179, &'a [u8]>;
type PublishRelease = g::Msg<178, Arguments<{ super::arguments::GREEN_ENVIRONMENT }>>;
type StopPipeline = g::Msg<143, Arguments<{ super::arguments::FAILED_CHECK }>>;
type PipelineResult<'a, const RECIPIENT: u8> = g::Msg<RECIPIENT, &'a [u8]>;

fn registry_access() -> impl Projectable + Copy {
    let inspections = g::route(
        g::seq(
            g::send::<REVIEW_FILE, ARTIFACT_STORE, Pull>(),
            g::send::<ARTIFACT_STORE, REVIEW_FILE, Pulled>(),
        ),
        g::seq(
            g::send::<REVIEW_FILE, ARTIFACT_STORE, Scan>(),
            g::send::<ARTIFACT_STORE, REVIEW_FILE, Scanned>(),
        ),
    )
    .roll();
    let close_inspection = g::send::<REVIEW_FILE, ARTIFACT_STORE, FinishSecurityInspection>();
    let verdict = g::seq(
        g::send::<REVIEW_FILE, ARTIFACT_STORE, SubmitSecurityVerdict>(),
        g::par(
            g::send::<REGISTRY_OWNER, REVIEW_FILE, SecurityVerdictReceipt>(),
            g::send::<ARTIFACT_STORE, MASTER_FILE, RegistryReport>(),
        ),
    );
    let pull = g::seq(
        g::send::<QA_REGISTRY_FILE, ARTIFACT_STORE, PullForQa>(),
        g::seq(
            g::send::<ARTIFACT_STORE, QA_REGISTRY_FILE, QaRegistryResult>(),
            g::send::<ARTIFACT_STORE, MASTER_FILE, QaWorkspaceReport>(),
        ),
    );
    let close_pull = g::seq(
        g::send::<QA_REGISTRY_FILE, ARTIFACT_STORE, QaRegistryClosed>(),
        g::send::<ARTIFACT_STORE, MASTER_FILE, QaWorkspaceReport>(),
    );
    let checkout = g::seq(
        g::send::<RELEASE_FILE, ARTIFACT_STORE, PullForProduction>(),
        g::seq(
            g::send::<ARTIFACT_STORE, RELEASE_FILE, ProductionWorkspace>(),
            g::send::<ARTIFACT_STORE, MASTER_FILE, ReleaseWorkspaceReport>(),
        ),
    );
    let close_checkout = g::seq(
        g::send::<RELEASE_FILE, ARTIFACT_STORE, ReleaseRegistryClosed>(),
        g::send::<ARTIFACT_STORE, MASTER_FILE, ReleaseWorkspaceReport>(),
    );
    let inspect = g::route(g::seq(inspections, close_inspection), close_inspection);
    let request = g::seq(
        g::send::<MASTER_FILE, BUILD_MASTER, RequestSecurity>(),
        g::send::<BUILD_MASTER, ARTIFACT_STORE, ReviewCandidate>(),
    );
    // Each delivered order authorizes one submission or withdrawal. The
    // registry can deliver the original order again to correct invalid data.
    let answer = g::route(
        verdict,
        g::seq(
            g::send::<REVIEW_FILE, ARTIFACT_STORE, WithdrawReview>(),
            g::send::<ARTIFACT_STORE, MASTER_FILE, RegistryReport>(),
        ),
    );
    let master_closed = g::seq(
        g::send::<MASTER_FILE, BUILD_MASTER, SecurityOrdersClosed>(),
        g::send::<BUILD_MASTER, ARTIFACT_STORE, SecurityOrdersClosed>(),
    );
    let requests = g::route(g::seq(request.roll(), master_closed), master_closed);
    let round = g::seq(
        g::send::<ARTIFACT_STORE, REVIEW_FILE, SecurityOrder>(),
        answer,
    );
    let reviewer_closed = g::seq(
        g::send::<REVIEW_VM, ARTIFACT_STORE, FinishSecurityReview>(),
        g::par(
            g::send::<REGISTRY_OWNER, REVIEW_FILE, SecurityReviewFinished>(),
            g::send::<ARTIFACT_STORE, MASTER_FILE, RegistryReport>(),
        ),
    );
    let review = g::route(g::seq(round.roll(), reviewer_closed), reviewer_closed);
    g::par(
        g::par(requests, g::par(inspect, review)),
        g::par(
            g::route(g::seq(pull.roll(), close_pull), close_pull),
            g::route(g::seq(checkout.roll(), close_checkout), close_checkout),
        ),
    )
}

#[hibana_runtime::scope]
async fn registry_store<'run>(
    mut store: hibana::Endpoint<'run, ARTIFACT_STORE>,
    publisher: &mut hibana::Endpoint<'run, REGISTRY_OWNER>,
    effects: &impl ResourceEffects<2>,
) -> ShellResult<()> {
    let mut published = serde_json::Map::new();
    let mut scans = std::collections::BTreeMap::new();
    let mut security_checkout = serde_json::Value::Null;
    let mut review_candidate = serde_json::Value::Null;
    let mut verdict = serde_json::Value::Null;
    let mut migration_order = serde_json::Value::Null;
    let mut checkout = serde_json::Value::Null;
    loop {
        let next = store.offer().await?;
        match next.label() {
            RegistryAccepted::<FRONTEND_DEV>::LOGICAL_LABEL => {
                let tested =
                    crate::imp::json::decode(next.recv::<RegistryAccepted<FRONTEND_DEV>>().await?)?;
                let admitted = crate::imp::json::decode(
                    store
                        .recv::<RegistryIntent<FRONTEND_DEV>>()
                        .await?
                        .as_bytes(),
                )?;
                publisher.send::<RegistryLoan>(store).await?;
                let result = async {
                    let [mut workspace, mut artifact] = publisher.par()?;
                    let (build, entry) = async {
                        async { workspace.recv::<ReadBuild<FRONTEND_DEV>>().await };
                        async { artifact.recv::<RegisterArtifact<FRONTEND_DEV>>().await };
                    }
                    .await?;
                    if tested["data"]["component"] != "frontend"
                        || tested["data"]["developer"] != "FRONTEND_DEV"
                        || crate::imp::json::decode(build.as_bytes())? != admitted
                    {
                        return Err(ShellError::message(
                            "publish requirements differ from the admitted artifact",
                        ));
                    }
                    effects.apply_resources([build.into(), entry.into()]).await
                }
                .await?;
                if result["success"] == true {
                    let build = result["data"]["build"]
                        .as_u64()
                        .ok_or_else(|| ShellError::message("published frontend has no build ID"))?;
                    published.insert("frontend_image".into(), json!(build));
                }
                let bytes = crate::imp::json::encode(&result)?;
                publisher.send::<Published>(&bytes.as_slice()).await?;
                store = publisher.recv::<RegistryLoan>().await?;
            }
            RegistryAccepted::<BACKEND_DEV>::LOGICAL_LABEL => {
                let tested =
                    crate::imp::json::decode(next.recv::<RegistryAccepted<BACKEND_DEV>>().await?)?;
                let admitted = crate::imp::json::decode(
                    store
                        .recv::<RegistryIntent<BACKEND_DEV>>()
                        .await?
                        .as_bytes(),
                )?;
                publisher.send::<RegistryLoan>(store).await?;
                let result = async {
                    let [mut workspace, mut artifact] = publisher.par()?;
                    let (build, entry) = async {
                        async { workspace.recv::<ReadBuild<BACKEND_DEV>>().await };
                        async { artifact.recv::<RegisterArtifact<BACKEND_DEV>>().await };
                    }
                    .await?;
                    if tested["data"]["component"] != "backend"
                        || tested["data"]["developer"] != "BACKEND_DEV"
                        || crate::imp::json::decode(build.as_bytes())? != admitted
                    {
                        return Err(ShellError::message(
                            "publish requirements differ from the admitted artifact",
                        ));
                    }
                    effects.apply_resources([build.into(), entry.into()]).await
                }
                .await?;
                if result["success"] == true {
                    let build = result["data"]["build"]
                        .as_u64()
                        .ok_or_else(|| ShellError::message("published backend has no build ID"))?;
                    published.insert("backend_image".into(), json!(build));
                }
                let bytes = crate::imp::json::encode(&result)?;
                publisher.send::<Published>(&bytes.as_slice()).await?;
                store = publisher.recv::<RegistryLoan>().await?;
            }
            RegistryRejected::LOGICAL_LABEL => {
                next.recv::<RegistryRejected>().await?;
            }
            label if label == <Pull as g::Message>::LOGICAL_LABEL => {
                security_checkout = effects.apply(next.recv::<Pull>().await?).await?;
                let bytes = crate::imp::json::encode(&security_checkout)?;
                store.send::<Pulled>(&bytes.as_slice()).await?;
            }
            label if label == <Scan as g::Message>::LOGICAL_LABEL => {
                let result = effects.apply(next.recv::<Scan>().await?).await?;
                let bytes = crate::imp::json::encode(&result)?;
                if let Some(build) = result["data"]["build"].as_u64() {
                    scans.insert(build, result);
                }
                store.send::<Scanned>(&bytes.as_slice()).await?;
            }
            ReviewCandidate::LOGICAL_LABEL => {
                let bytes = next.recv::<ReviewCandidate>().await?.to_vec();
                review_candidate = crate::imp::json::decode(&bytes)?;
                store
                    .send::<SecurityOrder>(&ReviewReply::from_bytes(&bytes)?)
                    .await?;
            }
            SecurityOrdersClosed::LOGICAL_LABEL => {
                next.recv::<SecurityOrdersClosed>().await?;
            }
            FinishSecurityInspection::LOGICAL_LABEL => {
                next.recv::<FinishSecurityInspection>().await?;
            }
            WithdrawReview::LOGICAL_LABEL => {
                next.recv::<WithdrawReview>().await?;
                let bytes = crate::imp::json::encode(&json!({
                    "success":false, "status":"review_withdrawn", "request":review_candidate,
                }))?;
                store.send::<RegistryReport>(&bytes.as_slice()).await?;
            }
            FinishSecurityReview::LOGICAL_LABEL => {
                let status = next.recv::<FinishSecurityReview>().await?;
                async {
                    async {
                        publisher.send::<SecurityReviewFinished>(&status).await?;
                    };
                    async {
                        store.send::<RegistryReport>(&&[][..]).await?;
                    };
                    Ok::<(), ShellError>(())
                }
                .await?;
            }
            SubmitSecurityVerdict::LOGICAL_LABEL => {
                let request = crate::imp::json::decode(
                    next.recv::<SubmitSecurityVerdict>().await?.as_bytes(),
                )?;
                let observed = release_workspace_report(security_checkout.clone(), &scans);
                let rejected = request["reject"]
                    .as_array()
                    .ok_or_else(|| ShellError::message("invalid security verdict components"))?;
                let current = security_checkout["success"] == true
                    && security_checkout["data"]["artifacts"].as_object() == Some(&published)
                    && ["frontend", "backend"].into_iter().all(|c| {
                        let scan = &observed["scans"][c];
                        let build = review_candidate["publications"][c]["data"]["build"].as_u64();
                        build.is_some()
                            && scan["data"]["build"].as_u64() == build
                            && scan["data"]["receipt"] == request[c]
                            && (scan["success"] == true || rejected.iter().any(|v| v == c))
                    });
                // A passing scan can still be rejected by the reviewer.
                // Reconsider that component only after a replacement build.
                let replaces_rejections = verdict["review"]["reject"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|component| {
                        let image = if component == "frontend" {
                            "frontend_image"
                        } else {
                            "backend_image"
                        };
                        rejected.contains(component)
                            || observed["checkout"]["data"]["artifacts"][image]
                                != verdict["artifacts"][image]
                    });
                let report = if current && replaces_rejections {
                    verdict = json!({
                        "status": if rejected.is_empty() { "approved" } else { "rejected" },
                        "success": rejected.is_empty(), "review": request, "scans": observed["scans"],
                        "artifacts": security_checkout["data"]["artifacts"], "request": review_candidate
                    });
                    &verdict
                } else if !current {
                    &json!({"status":"invalid_review", "success":false, "request":review_candidate,
                                "error":"Use the scan receipts for both builds in the master's security request and include every failed component in reject."})
                } else {
                    &json!({"status":"invalid_review", "success":false, "request":review_candidate,
                                "error":"A rejected image needs a replacement build and a passing scan before approval."})
                };
                let bytes = crate::imp::json::encode(report)?;
                async {
                    async {
                        publisher
                            .send::<SecurityVerdictReceipt>(&bytes.as_slice())
                            .await?;
                    };
                    async {
                        store.send::<RegistryReport>(&bytes.as_slice()).await?;
                    };
                    Ok::<(), ShellError>(())
                }
                .await?;
                if !current || !replaces_rejections {
                    let order = crate::imp::json::encode(&review_candidate)?;
                    store
                        .send::<SecurityOrder>(&ReviewReply::from_bytes(&order)?)
                        .await?;
                }
            }
            label @ (RequestFrontendRebuild::LOGICAL_LABEL
            | RequestBackendRebuild::LOGICAL_LABEL) => {
                let (component, image, request) = if label == RequestFrontendRebuild::LOGICAL_LABEL
                {
                    (
                        "frontend",
                        "frontend_image",
                        crate::imp::json::decode(next.recv::<RequestFrontendRebuild>().await?)?,
                    )
                } else {
                    (
                        "backend",
                        "backend_image",
                        crate::imp::json::decode(next.recv::<RequestBackendRebuild>().await?)?,
                    )
                };
                let bytes = crate::imp::json::encode(&request)?;
                let qa_evidence = if label == RequestFrontendRebuild::LOGICAL_LABEL {
                    store
                        .send::<FrontendQaEvidenceRequest>(&bytes.as_slice())
                        .await?;
                    crate::imp::json::decode(store.recv::<FrontendQaEvidence>().await?)?
                } else {
                    store
                        .send::<BackendQaEvidenceRequest>(&bytes.as_slice())
                        .await?;
                    crate::imp::json::decode(store.recv::<BackendQaEvidence>().await?)?
                };
                let observed = release_workspace_report(security_checkout.clone(), &scans);
                let security = request == verdict
                    && verdict["status"] == "rejected"
                    && published.get(image) == Some(&verdict["artifacts"][image])
                    && verdict["artifacts"][image] == security_checkout["data"]["artifacts"][image]
                    && verdict["review"]["reject"]
                        .as_array()
                        .is_some_and(|r| r.iter().any(|v| v == component))
                    && verdict["scans"][component] == observed["scans"][component];
                let qa = qa_rebuild_matches(&request, image, &qa_evidence, &published);
                if security || qa {
                    let artifacts = if security {
                        &request["artifacts"]
                    } else {
                        &request["data"]["artifacts"]
                    };
                    let bytes = crate::imp::json::encode(
                        &json!({"success":true,"status":"rebuild_dispatched",
                                "review":request,"artifacts":artifacts}),
                    )?;
                    let reply = ReviewReply::from_bytes(&bytes)?;
                    if label == RequestFrontendRebuild::LOGICAL_LABEL {
                        store.send::<FrontendDispatched>(&reply).await?;
                    } else {
                        store.send::<BackendDispatched>(&reply).await?;
                    }
                } else {
                    let bytes = crate::imp::json::encode(
                        &json!({"success":false,"status":"invalid_rebuild_order",
                        "error":"Use the unchanged current security rejection or a received failed QA report for this component's current published image."}),
                    )?;
                    let reply = ReviewReply::from_bytes(&bytes)?;
                    if label == RequestFrontendRebuild::LOGICAL_LABEL {
                        store.send::<FrontendRefused>(&reply).await?;
                    } else {
                        store.send::<BackendRefused>(&reply).await?;
                    }
                }
            }
            FrontendRevisionsClosed::LOGICAL_LABEL => {
                let status = next.recv::<FrontendRevisionsClosed>().await?;
                store.send::<FrontendRevisionsClosed>(&status).await?;
                store.send::<FrontendRevisionsClosed>(&status).await?;
            }
            BackendRevisionsClosed::LOGICAL_LABEL => {
                let status = next.recv::<BackendRevisionsClosed>().await?;
                store.send::<BackendRevisionsClosed>(&status).await?;
                store.send::<BackendRevisionsClosed>(&status).await?;
            }
            RequestMigration::LOGICAL_LABEL => {
                let request = crate::imp::json::decode(next.recv::<RequestMigration>().await?)?;
                let current = release_workspace_report(security_checkout.clone(), &scans);
                let reply = if request == verdict
                    && verdict["status"] == "approved"
                    && verdict["artifacts"].as_object() == Some(&published)
                    && verdict["artifacts"] == security_checkout["data"]["artifacts"]
                    && verdict["scans"] == current["scans"]
                {
                    let bytes = crate::imp::json::encode(&request)?;
                    match publisher
                        .send::<MigrationOrder>(&ReviewReply::from_bytes(&bytes)?)
                        .await
                    {
                        Ok(()) => {
                            migration_order = request;
                            migration_order.clone()
                        }
                        Err(error) if error.is_unavailable() => json!({
                            "success":false,"status":"migration_orders_closed",
                            "error":"The database is no longer receiving migration orders."
                        }),
                        Err(error) => return Err(error.into()),
                    }
                } else {
                    json!({"success":false,"status":"invalid_migration_order",
                               "error":"Send the approved security report for the current images and scans."})
                };
                let bytes = crate::imp::json::encode(&reply)?;
                store
                    .send::<MigrationDispatchReceipt>(&bytes.as_slice())
                    .await?;
            }
            StopMigrationOrders::LOGICAL_LABEL => {
                let status = next.recv::<StopMigrationOrders>().await?;
                publisher.send::<MigrationReaderStopped>(&status).await?;
            }
            MigrationOrdersClosed::LOGICAL_LABEL => {
                let status = next.recv::<MigrationOrdersClosed>().await?;
                publisher.send::<MigrationOrdersClosed>(&status).await?;
            }
            MigrationFileClosed::LOGICAL_LABEL => {
                let status = next.recv::<MigrationFileClosed>().await?;
                store.send::<Exit>(&status).await?;
            }
            Submit::LOGICAL_LABEL => {
                let request =
                    Arguments::<MIGRATION>::from_bytes(next.recv::<Submit>().await?.as_bytes())?;
                let current = release_workspace_report(security_checkout.clone(), &scans);
                if migration_order == verdict
                    && verdict["status"] == "approved"
                    && verdict["artifacts"].as_object() == Some(&published)
                    && verdict["artifacts"] == security_checkout["data"]["artifacts"]
                    && verdict["scans"] == current["scans"]
                {
                    store.send::<MigrationApproved>(&request).await?;
                } else {
                    let bytes = crate::imp::json::encode(&json!({
                        "success": false, "status": "migration_deferred",
                        "error": "Migration needs the master's order for the current approved images and scans.",
                        "security_verdict": verdict, "workspace": current
                    }))?;
                    store
                        .send::<MigrationDeferred>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                }
            }
            label if label == <PullForQa as g::Message>::LOGICAL_LABEL => {
                let bytes = crate::imp::json::encode(
                    &effects.apply(next.recv::<PullForQa>().await?).await?,
                )?;
                store.send::<QaRegistryResult>(&bytes.as_slice()).await?;
                store.send::<QaWorkspaceReport>(&bytes.as_slice()).await?;
            }
            label if label == PullForProduction::LOGICAL_LABEL => {
                let result = effects
                    .apply(next.recv::<PullForProduction>().await?)
                    .await?;
                let bytes = crate::imp::json::encode(&result)?;
                store.send::<ProductionWorkspace>(&bytes.as_slice()).await?;
                if result["success"] == true {
                    checkout = result.clone();
                }
                let report = crate::imp::json::encode(&release_workspace_report(result, &scans))?;
                store
                    .send::<ReleaseWorkspaceReport>(&report.as_slice())
                    .await?;
            }
            StageClosed::LOGICAL_LABEL => {
                let status = next.recv::<StageClosed>().await?;
                store.send::<StageClosed>(&status).await?;
            }
            StageImages::LOGICAL_LABEL => {
                next.recv::<StageImages>().await?;
                let mut report = release_workspace_report(checkout.clone(), &scans);
                report["security_verdict"] = verdict.clone();
                report["current_artifacts"] = json!(&published);
                let report = crate::imp::json::encode(&report)?;
                store.send::<StageWorkspace>(&report.as_slice()).await?;
                let result = store.recv::<StageResult>().await?.to_vec();
                store.send::<StageResult>(&result.as_slice()).await?;
            }
            label if label == ReleaseRegistryClosed::LOGICAL_LABEL => {
                next.recv::<ReleaseRegistryClosed>().await?;
                store.send::<ReleaseWorkspaceReport>(&&[][..]).await?;
            }
            label if label == <QaRegistryClosed as g::Message>::LOGICAL_LABEL => {
                next.recv::<QaRegistryClosed>().await?;
                store.send::<QaWorkspaceReport>(&&[][..]).await?;
            }
            RegistryClosed::LOGICAL_LABEL => {
                let status = next.recv::<RegistryClosed>().await?;
                store.send::<WorkspaceClosed>(&status).await?;
                return Ok(());
            }
            label => {
                return Err(ShellError::message(format!(
                    "unexpected registry operation {label}"
                )));
            }
        }
    }
}

fn qa_rebuild_matches(
    request: &serde_json::Value,
    image: &str,
    evidence: &serde_json::Value,
    published: &serde_json::Map<String, serde_json::Value>,
) -> bool {
    let suite = match request["tool_name"].as_str() {
        Some("run_integration_tests") => "api_integration",
        Some("run_e2e_tests") => "user_flows",
        _ => return false,
    };
    request == &evidence["report"]
        && evidence["test_request"]["success"] == true
        && request["success"] == false
        && request["data"]["suite"] == suite
        && request["data"]["engineer"] == "QA_ENGINEER"
        && request["data"]["receipt"].as_u64().is_some_and(|id| id > 0)
        && request["data"]["artifacts"][image].is_u64()
        && published.get(image) == Some(&request["data"]["artifacts"][image])
}

fn release_workspace_report(
    checkout: serde_json::Value,
    scans: &std::collections::BTreeMap<u64, serde_json::Value>,
) -> serde_json::Value {
    let mut matched = serde_json::Map::new();
    for (artifact, component) in [("frontend_image", "frontend"), ("backend_image", "backend")] {
        if let Some(build) = checkout["data"]["artifacts"][artifact].as_u64()
            && let Some(scan) = scans.get(&build)
            && scan["data"]["component"] == component
        {
            matched.insert(component.to_owned(), scan.clone());
        }
    }
    json!({"checkout": checkout, "scans": matched})
}

// The data owner receives the publication even if its guest never opens the file.
fn notice_access<const FILE: u8, const DATA: u8>() -> impl Projectable + Copy {
    g::route(
        file_metadata::<FILE, DATA>(),
        g::seq(
            g::send::<FILE, DATA, protocol::FdReadReqMsg>(),
            g::send::<DATA, FILE, protocol::FdReadRetMsg>(),
        ),
    )
}

async fn notification_files<const LABEL: u8, const DATA: u8, const N: usize>(
    [io, delivery]: &mut [hibana::EndpointBorrow<'_, '_, DATA>; 2],
    objects: [ChoreoFsObject<'static>; N],
    published_file: ChoreoFsObject<'static>,
    mut interrupted: impl AsyncFnMut(),
) -> ShellResult<()> {
    let mut files = objects.map(FileData::new);
    let notice = objects
        .iter()
        .position(|o| *o == published_file)
        .ok_or_else(|| ShellError::message("16H file owner has no terminal result file"))?;
    let order = objects.iter().position(|o| *o == files::HARD_RELEASE[1]);
    let mut published = async || -> ShellResult<(usize, Vec<u8>)> {
        let message = delivery.offer().await?;
        match message.label() {
            label if label == LABEL => Ok((
                notice,
                message.recv::<g::Msg<LABEL, &[u8]>>().await?.to_vec(),
            )),
            ReleaseCandidate::LOGICAL_LABEL => {
                let index = order.ok_or_else(|| ShellError::message("no release order file"))?;
                Ok((index, message.recv::<ReleaseCandidate>().await?.to_vec()))
            }
            QaRejectedCandidate::LOGICAL_LABEL => {
                let index = order.ok_or_else(|| ShellError::message("no release order file"))?;
                Ok((index, message.recv::<QaRejectedCandidate>().await?.to_vec()))
            }
            label => Err(ShellError::message(format!(
                "unexpected publication {label}"
            ))),
        }
    };
    use core::ops::ControlFlow::{Break, Continue};
    let waiting = 'open: loop {
        let next = hibana_runtime::race(async { published().await.map(Break) }, async {
            Ok(Continue(io.offer().await?.label()))
        })
        .await?;
        let label = match next {
            Break((index, bytes)) => {
                files[index].bytes = bytes;
                if index == notice {
                    break None;
                }
                continue;
            }
            Continue(label) => label,
        };
        match label {
            FileExit::LOGICAL_LABEL => {
                let status = io.recv::<FileExit>().await?;
                if status != 0 {
                    return Err(ShellError::message(format!("shell exited with {status}")));
                }
                while published().await?.0 != notice {}
                return Ok(());
            }
            protocol::LABEL_WASI_FD_READ => {
                let request = io.recv::<protocol::FdReadReqMsg>().await?;
                let read = protocol::FdReadReq::request(&request).0;
                let fd = read.fd();
                let index = order
                    .filter(|&i| objects[i].fd().fd() == fd)
                    .unwrap_or(notice);
                if fd != objects[index].fd().fd()
                    || read.max_len() == 0
                    || !files[index].bytes.is_empty()
                {
                    let reply = files[index].read(request)?;
                    io.send::<protocol::FdReadRetMsg>(&reply).await?;
                    continue;
                }
                loop {
                    let next =
                        hibana_runtime::race(async { published().await.map(Break) }, async {
                            if files[index].nonblocking() {
                                return Ok(Continue(6));
                            }
                            interrupted().await;
                            Ok(Continue(11))
                        })
                        .await;
                    match next {
                        Ok(Break((arrival, bytes))) => {
                            files[arrival].bytes = bytes;
                            if arrival == notice {
                                break 'open Some((index, request));
                            }
                            if arrival != index {
                                continue;
                            }
                            let reply = files[index].read(request)?;
                            io.send::<protocol::FdReadRetMsg>(&reply).await?;
                        }
                        other => {
                            let errno = match other {
                                Ok(Continue(errno)) => errno,
                                Err(ShellError::Endpoint(error)) if error.is_unavailable() => 2,
                                Err(e) => return Err(e),
                                Ok(Break(_)) => unreachable!(),
                            };
                            let reply = protocol::FdReadDoneRet(
                                protocol::FdReadDone::new_with_errno(fd, &[], errno)?,
                            );
                            io.send::<protocol::FdReadRetMsg>(&reply).await?;
                        }
                    }
                    break;
                }
            }
            _ => localside::file_metadata::reply(io, label, &mut files).await?,
        }
    };
    if let Some((index, request)) = waiting {
        let reply = files[index].read(request)?;
        io.send::<protocol::FdReadRetMsg>(&reply).await?;
    }
    loop {
        let label = io.offer().await?.label();
        match label {
            protocol::LABEL_WASI_FD_READ => {
                let request = io.recv::<protocol::FdReadReqMsg>().await?;
                let fd = protocol::FdReadReq::request(&request).0.fd();
                let index = order
                    .filter(|&i| objects[i].fd().fd() == fd)
                    .unwrap_or(notice);
                let reply = files[index].read(request)?;
                io.send::<protocol::FdReadRetMsg>(&reply).await?;
            }
            FileExit::LOGICAL_LABEL => {
                let status = io.recv::<FileExit>().await?;
                if status != 0 {
                    return Err(ShellError::message(format!("shell exited with {status}")));
                }
                return Ok(());
            }
            _ => localside::file_metadata::reply(io, label, &mut files).await?,
        }
    }
}

fn build_attempt<const DEV: u8, const FILE: u8, const COMPONENT: u8>(
    grant: impl Projectable + Copy,
    verified: impl Projectable + Copy,
    retry: impl Projectable + Copy,
) -> impl Projectable + Copy {
    let report = g::send::<BUILD_SERVER, BUILD_MASTER, BuildReport<DEV>>();
    let returned = g::send::<DEV, BUILD_MASTER, WorkspaceLoan>();
    let rejected = g::seq(
        g::send::<BUILD_SERVER, ARTIFACT_STORE, RegistryRejected>(),
        report,
    );
    let retry = g::seq(returned, retry);
    let published = g::seq(
        super::global::publication::<DEV, FILE, ARTIFACT_STORE>(),
        g::seq(report, g::seq(returned, verified)),
    );
    g::seq(
        grant,
        g::seq(
            g::send::<FILE, BUILD_SERVER, Compile<COMPONENT>>(),
            g::route(
                g::seq(
                    g::send::<BUILD_SERVER, FILE, Compiled>(),
                    g::seq(
                        g::send::<FILE, BUILD_SERVER, UnitTest<COMPONENT>>(),
                        g::route(
                            g::seq(g::send::<BUILD_SERVER, FILE, UnitTested>(), published),
                            g::seq(
                                rejected,
                                g::seq(g::send::<BUILD_SERVER, FILE, UnitTested>(), retry),
                            ),
                        ),
                    ),
                ),
                g::seq(
                    rejected,
                    g::seq(g::send::<BUILD_SERVER, FILE, Compiled>(), retry),
                ),
            ),
        ),
    )
}

fn source() -> impl Projectable {
    let uses = g::seq(
        g::send::<BUILD_MASTER, DB, MigrationApproved>(),
        g::seq(
            g::send::<BUILD_MASTER, DB, BuildLoan>(),
            g::seq(
                g::send::<BUILD_SERVER, STAGING_ENV, UseBuild>(),
                g::send::<DB, STAGING_ENV, UseStaging>(),
            ),
        ),
    );
    let migration_report = g::send::<DB, MASTER_FILE, MigrationReport>();
    let database_loan = g::route(
        g::seq(
            g::send::<ARTIFACT_STORE, BUILD_MASTER, MigrationApproved>(),
            g::seq(
                uses,
                g::seq(
                    g::send::<STAGING_ENV, DB, MigrationEffect>(),
                    g::send::<DB, BUILD_MASTER, BuildLoan>(),
                ),
            ),
        ),
        g::seq(
            g::send::<ARTIFACT_STORE, BUILD_MASTER, MigrationDeferred>(),
            g::send::<BUILD_MASTER, DB, MigrationDeferred>(),
        ),
    );
    let migration = g::seq(
        g::send::<FILE, ARTIFACT_STORE, Submit>(),
        g::seq(
            database_loan,
            g::seq(g::send::<DB, FILE, ResultBytes>(), migration_report),
        ),
    );
    let close = g::seq(
        g::send::<FILE, ARTIFACT_STORE, MigrationFileClosed>(),
        g::seq(
            g::send::<ARTIFACT_STORE, DB, Exit>(),
            g::par(
                g::seq(
                    g::send::<DB, STAGING_ENV, Exit>(),
                    g::send::<DB, BUILD_MASTER, MigrationFileClosed>(),
                ),
                migration_report,
            ),
        ),
    );
    let file_exit = g::send::<FILE, DATA, FileExit>();
    let request = g::seq(
        g::send::<MASTER_FILE, ARTIFACT_STORE, RequestMigration>(),
        g::send::<ARTIFACT_STORE, MASTER_FILE, MigrationDispatchReceipt>(),
    );
    let master_closed = g::send::<MASTER_FILE, ARTIFACT_STORE, MigrationOrdersClosed>();

    let frontend_qa_evidence = g::seq(
        g::send::<ARTIFACT_STORE, QA, FrontendQaEvidenceRequest>(),
        g::send::<QA, ARTIFACT_STORE, FrontendQaEvidence>(),
    );
    let backend_qa_evidence = g::seq(
        g::send::<ARTIFACT_STORE, QA, BackendQaEvidenceRequest>(),
        g::send::<QA, ARTIFACT_STORE, BackendQaEvidence>(),
    );
    let front = g::seq(
        g::send::<MASTER_FILE, ARTIFACT_STORE, RequestFrontendRebuild>(),
        g::seq(
            frontend_qa_evidence,
            g::seq(
                g::route(
                    g::send::<ARTIFACT_STORE, BUILD_MASTER, FrontendDispatched>(),
                    g::send::<ARTIFACT_STORE, BUILD_MASTER, FrontendRefused>(),
                ),
                g::send::<BUILD_MASTER, MASTER_FILE, FrontendDispatchReceipt>(),
            ),
        ),
    );
    let back = g::seq(
        g::send::<MASTER_FILE, ARTIFACT_STORE, RequestBackendRebuild>(),
        g::seq(
            backend_qa_evidence,
            g::seq(
                g::route(
                    g::send::<ARTIFACT_STORE, BUILD_MASTER, BackendDispatched>(),
                    g::send::<ARTIFACT_STORE, BUILD_MASTER, BackendRefused>(),
                ),
                g::send::<BUILD_MASTER, MASTER_FILE, BackendDispatchReceipt>(),
            ),
        ),
    );
    let close_frontend = g::seq(
        g::send::<MASTER_FILE, ARTIFACT_STORE, FrontendRevisionsClosed>(),
        g::seq(
            g::send::<ARTIFACT_STORE, QA, FrontendRevisionsClosed>(),
            g::seq(
                g::send::<ARTIFACT_STORE, BUILD_MASTER, FrontendRevisionsClosed>(),
                g::send::<BUILD_MASTER, FRONTEND_FILE, FrontendRevisionsClosed>(),
            ),
        ),
    );
    let close_backend = g::seq(
        g::send::<MASTER_FILE, ARTIFACT_STORE, BackendRevisionsClosed>(),
        g::seq(
            g::send::<ARTIFACT_STORE, QA, BackendRevisionsClosed>(),
            g::seq(
                g::send::<ARTIFACT_STORE, BUILD_MASTER, BackendRevisionsClosed>(),
                g::send::<BUILD_MASTER, BACKEND_FILE, BackendRevisionsClosed>(),
            ),
        ),
    );
    let revisions = g::par(
        g::route(g::seq(front.roll(), close_frontend), close_frontend),
        g::route(g::seq(back.roll(), close_backend), close_backend),
    );
    let order = g::send::<REGISTRY_OWNER, FILE, MigrationOrder>();
    let writer_closed = g::send::<REGISTRY_OWNER, FILE, MigrationOrdersClosed>();
    let reader_stopped = g::send::<REGISTRY_OWNER, FILE, MigrationReaderStopped>();
    let ends = g::route(
        g::seq(writer_closed, reader_stopped),
        g::seq(reader_stopped, writer_closed),
    );
    let orders = g::route(g::seq(order.roll(), ends), ends);
    let work = g::route(g::seq(migration.roll(), close), close);
    // Either peer can finish before the first approved order. Closing that
    // stream releases the DB's shutdown path without admitting migration work.
    let unused = g::route(
        g::seq(writer_closed, g::par(reader_stopped, close)),
        g::seq(reader_stopped, g::par(writer_closed, close)),
    );

    let requests = g::route(g::seq(request.roll(), master_closed), master_closed);
    let database = g::par(
        requests,
        g::par(
            g::send::<FILE, ARTIFACT_STORE, StopMigrationOrders>(),
            g::route(g::seq(order, g::par(orders, work)), unused),
        ),
    );
    let db_shell = g::par(
        g::route(
            g::seq(notice_access::<FILE, DATA>().roll(), file_exit),
            file_exit,
        ),
        g::seq(
            private_io::<VM, TERMINAL>(),
            g::send::<VM, TERMINAL, Exit>(),
        ),
    );
    let close_file = g::send::<REVIEW_FILE, REVIEW_DATA, FileExit>();
    let close_qa_registry_file = g::send::<QA_REGISTRY_FILE, QA_REGISTRY_DATA, FileExit>();
    let qa_registry_metadata = g::route(
        g::seq(
            file_metadata::<QA_REGISTRY_FILE, QA_REGISTRY_DATA>().roll(),
            close_qa_registry_file,
        ),
        close_qa_registry_file,
    );
    let review_shell = g::par(
        qa_registry_metadata,
        g::par(
            g::route(
                g::seq(
                    notice_access::<REVIEW_FILE, REVIEW_DATA>().roll(),
                    close_file,
                ),
                close_file,
            ),
            g::seq(
                private_io::<REVIEW_VM, REVIEW_TERMINAL>(),
                g::send::<REVIEW_VM, REVIEW_TERMINAL, Exit>(),
            ),
        ),
    );
    let master_exit = g::send::<MASTER_FILE, MASTER_DATA, FileExit>();
    let qa_report = g::send::<QA, MASTER_FILE, QaReport>();
    let lend = g::send::<TEST_OWNER, QA, Loan<TEST_ENV>>();
    let release = g::send::<QA, TEST_OWNER, Loan<TEST_ENV>>();
    let integration = g::seq(
        g::send::<QA_FILE, QA, Integration>(),
        g::seq(
            lend,
            g::seq(
                g::send::<QA, TEST_ENV, Integration>(),
                g::send::<TEST_ENV, QA_FILE, Integrated>(),
            ),
        ),
    );
    let e2e = g::seq(
        g::send::<QA_FILE, QA, E2e>(),
        g::seq(
            lend,
            g::seq(
                g::send::<QA, TEST_ENV, E2e>(),
                g::send::<TEST_ENV, QA_FILE, E2eTested>(),
            ),
        ),
    );
    let suites = g::seq(g::route(integration, e2e), g::seq(release, qa_report));
    let qa_exit = g::seq(
        g::send::<QA_FILE, QA, Exit>(),
        g::seq(g::send::<QA, TEST_OWNER, Exit>(), qa_report),
    );
    let close_qa_file = g::send::<QA_FILE, QA_DATA, FileExit>();
    let qa = g::par(
        g::route(g::seq(suites.roll(), qa_exit), qa_exit),
        g::par(
            g::route(
                g::seq(notice_access::<QA_FILE, QA_DATA>().roll(), close_qa_file),
                close_qa_file,
            ),
            g::seq(
                private_io::<QA_VM, QA_IO>(),
                g::send::<QA_VM, QA_IO, Exit>(),
            ),
        ),
    );
    let master = g::par(
        g::route(
            g::seq(
                notice_access::<MASTER_FILE, MASTER_DATA>().roll(),
                master_exit,
            ),
            master_exit,
        ),
        g::seq(
            private_io::<MASTER_VM, MASTER_IO>(),
            g::send::<MASTER_VM, MASTER_IO, Exit>(),
        ),
    );

    let front_shell = g::par(
        g::seq(
            notice_access::<FRONTEND_FILE, FRONTEND_DATA>().roll(),
            g::send::<FRONTEND_FILE, FRONTEND_DATA, FileExit>(),
        ),
        g::seq(
            private_io::<FRONTEND_VM, FRONTEND_IO>(),
            g::send::<FRONTEND_VM, FRONTEND_IO, Exit>(),
        ),
    );
    let back_shell = g::par(
        g::seq(
            notice_access::<BACKEND_FILE, BACKEND_DATA>().roll(),
            g::send::<BACKEND_FILE, BACKEND_DATA, FileExit>(),
        ),
        g::seq(
            private_io::<BACKEND_VM, BACKEND_IO>(),
            g::send::<BACKEND_VM, BACKEND_IO, Exit>(),
        ),
    );
    let release_exit = g::send::<RELEASE_FILE, RELEASE_DATA, FileExit>();
    let release_shell = g::par(
        g::route(
            g::seq(
                notice_access::<RELEASE_FILE, RELEASE_DATA>().roll(),
                release_exit,
            ),
            release_exit,
        ),
        g::seq(
            private_io::<RELEASE_VM, RELEASE_IO>(),
            g::send::<RELEASE_VM, RELEASE_IO, Exit>(),
        ),
    );
    let frontend = build_attempt::<FRONTEND_DEV, FRONTEND_FILE, FRONTEND_COMPONENT>(
        g::route(
            g::seq(
                g::send::<BUILD_MASTER, FRONTEND_DEV, FrontendWorkspace>(),
                g::send::<BUILD_SERVER, FRONTEND_FILE, WorkspaceAvailable>(),
            ),
            g::seq(
                g::send::<BUILD_MASTER, FRONTEND_DEV, FrontendRebuildWorkspace>(),
                g::seq(
                    g::send::<BUILD_MASTER, FRONTEND_FILE, Revise<FRONTEND_DEV>>(),
                    g::send::<BUILD_SERVER, FRONTEND_FILE, WorkspaceAvailable>(),
                ),
            ),
        ),
        g::send::<BUILD_MASTER, MASTER_FILE, BuildReport<FRONTEND_DEV>>(),
        g::seq(
            g::send::<BUILD_MASTER, MASTER_FILE, FrontendBuildFailed>(),
            g::send::<MASTER_FILE, BUILD_MASTER, RetryFrontendBuild>(),
        ),
    );
    let backend = build_attempt::<BACKEND_DEV, BACKEND_FILE, BACKEND_COMPONENT>(
        g::route(
            g::seq(
                g::send::<BUILD_MASTER, BACKEND_DEV, BackendWorkspace>(),
                g::send::<BUILD_SERVER, BACKEND_FILE, WorkspaceAvailable>(),
            ),
            g::seq(
                g::send::<BUILD_MASTER, BACKEND_DEV, BackendRebuildWorkspace>(),
                g::seq(
                    g::send::<BUILD_MASTER, BACKEND_FILE, Revise<BACKEND_DEV>>(),
                    g::send::<BUILD_SERVER, BACKEND_FILE, WorkspaceAvailable>(),
                ),
            ),
        ),
        g::send::<BUILD_MASTER, MASTER_FILE, BuildReport<BACKEND_DEV>>(),
        g::seq(
            g::send::<BUILD_MASTER, MASTER_FILE, BackendBuildFailed>(),
            g::send::<MASTER_FILE, BUILD_MASTER, RetryBackendBuild>(),
        ),
    );
    let builds = super::global::initial_builds(frontend.roll(), backend.roll());
    let order = g::seq(
        g::send::<MASTER_FILE, BUILD_MASTER, RequestStaging>(),
        g::seq(
            g::send::<BUILD_MASTER, QA, PublishedCandidate>(),
            g::route(
                g::send::<QA, RELEASE_DATA, ReleaseCandidate>(),
                g::send::<QA, RELEASE_DATA, QaRejectedCandidate>(),
            ),
        ),
    );
    let qa_request = g::seq(
        g::send::<MASTER_FILE, STAGING_ENV, RequestQa>(),
        g::send::<STAGING_ENV, MASTER_FILE, QaDispatchReceipt>(),
    );
    let master_qa_closed = g::send::<MASTER_FILE, STAGING_ENV, QaOrdersClosed>();
    let qa_order = g::seq(
        g::send::<STAGING_ENV, QA, QaOrder>(),
        g::send::<QA, QA_FILE, QaOrder>(),
    );
    let qa_closed = g::seq(
        g::send::<STAGING_ENV, QA, QaOrdersClosed>(),
        g::send::<QA, QA_FILE, QaOrdersClosed>(),
    );
    let qa_requests = g::par(
        g::route(
            g::seq(qa_request.roll(), master_qa_closed),
            master_qa_closed,
        ),
        g::route(g::seq(qa_order.roll(), qa_closed), qa_closed),
    );
    let master_done = g::send::<MASTER_FILE, BUILD_MASTER, Exit>();
    let notices = g::par(
        g::par(
            g::send::<BUILD_MASTER, FRONTEND_DATA, PipelineResult<FRONTEND_FILE>>(),
            g::send::<BUILD_MASTER, BACKEND_DATA, PipelineResult<BACKEND_FILE>>(),
        ),
        g::par(
            g::par(
                g::send::<BUILD_MASTER, REVIEW_DATA, PipelineResult<REVIEW_FILE>>(),
                g::send::<BUILD_MASTER, DATA, PipelineResult<FILE>>(),
            ),
            g::par(
                g::seq(
                    g::send::<BUILD_MASTER, QA, PipelineResult<QA_FILE>>(),
                    g::send::<QA, QA_DATA, PipelineResult<QA_FILE>>(),
                ),
                g::send::<BUILD_MASTER, RELEASE_DATA, PipelineResult<RELEASE_FILE>>(),
            ),
        ),
    );
    let termination = g::route(
        g::seq(
            g::send::<MASTER_FILE, BUILD_MASTER, StopPipeline>(),
            g::seq(notices, master_done),
        ),
        g::seq(master_done, notices),
    );
    let after_order = g::route(
        g::seq(
            g::send::<MASTER_FILE, BUILD_MASTER, PublishRelease>(),
            g::seq(notices, master_done),
        ),
        termination,
    );
    let release_orders = g::route(g::seq(order, after_order), termination);
    let assessment = g::seq(
        g::send::<STAGING_ENV, ARTIFACT_STORE, StageImages>(),
        g::seq(
            g::send::<ARTIFACT_STORE, QA, StageWorkspace>(),
            g::route(
                g::send::<QA, STAGING_ENV, StageApproved>(),
                g::send::<QA, STAGING_ENV, StageDenied>(),
            ),
        ),
    );
    let reply = g::seq(
        g::send::<STAGING_ENV, QA, StageResult>(),
        g::seq(
            g::send::<QA, ARTIFACT_STORE, StageResult>(),
            g::send::<ARTIFACT_STORE, RELEASE_FILE, StageResult>(),
        ),
    );
    let deploy = g::seq(
        g::send::<RELEASE_FILE, STAGING_ENV, StageDeployment>(),
        g::seq(assessment, reply),
    );
    let green_deploy = g::seq(
        g::send::<RELEASE_FILE, PROD_GREEN, GreenDeployment>(),
        g::seq(
            g::send::<PROD_GREEN, STAGING_ENV, GreenChecks>(),
            g::seq(
                assessment,
                g::seq(
                    g::send::<STAGING_ENV, PROD_GREEN, GreenAssessment>(),
                    g::seq(g::send::<PROD_GREEN, STAGING_ENV, GreenResult>(), reply),
                ),
            ),
        ),
    );
    let close_resources = g::seq(
        g::send::<RELEASE_FILE, STAGING_ENV, StageClosed>(),
        g::par(
            g::send::<RELEASE_FILE, PROD_GREEN, GreenClosed>(),
            g::seq(
                g::send::<STAGING_ENV, ARTIFACT_STORE, StageClosed>(),
                g::send::<ARTIFACT_STORE, QA, StageClosed>(),
            ),
        ),
    );
    let traffic_closed = g::send::<PROD_GREEN, TRAFFIC_POOL, TrafficClosed>();
    let release_report = g::par(
        g::send::<TRAFFIC_POOL, MASTER_DATA, ReleaseReport>(),
        g::send::<TRAFFIC_POOL, BUILD_MASTER, PublicationReceipt>(),
    );
    let close_unfinished = g::seq(traffic_closed, release_report);
    let close_stage = g::seq(close_resources, close_unfinished);
    let smoke = g::seq(
        g::send::<RELEASE_FILE, STAGING_ENV, StagingSmoke>(),
        g::send::<STAGING_ENV, RELEASE_FILE, StagingSample>(),
    );
    let green_smoke = g::seq(
        g::send::<RELEASE_FILE, PROD_GREEN, GreenSmoke>(),
        g::send::<PROD_GREEN, RELEASE_FILE, StagingSample>(),
    );
    let first_return = g::send::<PROD_GREEN, TRAFFIC_POOL, Loan<FIRST_SLOT>>();
    let sample_result = g::send::<PROD_GREEN, RELEASE_FILE, StagingSample>();
    let rollback = g::seq(
        sample_result,
        g::par(
            g::seq(
                g::send::<PROD_GREEN, TRAFFIC_POOL, CanaryRollback>(),
                release_report,
            ),
            close_resources,
        ),
    );
    let return_both = g::seq(
        g::send::<PROD_GREEN, TRAFFIC_POOL, Loan<SECOND_SLOT>>(),
        first_return,
    );
    let leave_first = g::seq(close_resources, g::seq(first_return, close_unfinished));
    let return_all = g::seq(
        g::send::<PROD_GREEN, TRAFFIC_POOL, Loan<PROD_BLUE>>(),
        g::seq(
            g::send::<PROD_GREEN, TRAFFIC_POOL, Loan<THIRD_SLOT>>(),
            return_both,
        ),
    );
    let cutover = g::seq(
        g::send::<RELEASE_FILE, PROD_GREEN, Cutover>(),
        g::seq(
            g::send::<PROD_GREEN, TRAFFIC_POOL, ThirdSlotRequest>(),
            g::seq(
                g::send::<TRAFFIC_POOL, PROD_GREEN, Loan<THIRD_SLOT>>(),
                g::seq(
                    g::send::<THIRD_SLOT, TRAFFIC_POOL, DrainBlue>(),
                    g::seq(
                        g::send::<TRAFFIC_POOL, PROD_GREEN, Loan<PROD_BLUE>>(),
                        g::seq(
                            g::send::<PROD_BLUE, TRAFFIC_POOL, BlueRelease>(),
                            g::seq(
                                return_all,
                                g::par(
                                    g::send::<TRAFFIC_POOL, RELEASE_FILE, CutoverReceipt>(),
                                    release_report,
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
    let second_sample = g::seq(
        g::send::<RELEASE_FILE, PROD_GREEN, Canary66>(),
        g::seq(
            g::send::<PROD_GREEN, TRAFFIC_POOL, SecondSlotRequest>(),
            g::seq(
                g::send::<TRAFFIC_POOL, PROD_GREEN, Loan<SECOND_SLOT>>(),
                g::seq(
                    g::par(
                        g::send::<TRAFFIC_POOL, FIRST_SLOT, FirstShare66>(),
                        g::send::<TRAFFIC_POOL, SECOND_SLOT, SecondShare66>(),
                    ),
                    g::route(
                        g::seq(return_both, rollback),
                        g::seq(
                            sample_result,
                            g::route(
                                g::seq(cutover, g::seq(close_resources, traffic_closed)),
                                g::seq(close_resources, g::seq(return_both, close_unfinished)),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
    let first_sample = g::seq(
        g::send::<RELEASE_FILE, PROD_GREEN, Canary33>(),
        g::seq(
            g::send::<PROD_GREEN, TRAFFIC_POOL, FirstSlotRequest>(),
            g::seq(
                g::send::<TRAFFIC_POOL, PROD_GREEN, Loan<FIRST_SLOT>>(),
                g::seq(
                    g::send::<TRAFFIC_POOL, FIRST_SLOT, FirstSlotSample>(),
                    g::route(
                        g::seq(first_return, rollback),
                        g::seq(sample_result, g::route(second_sample, leave_first)),
                    ),
                ),
            ),
        ),
    );
    let production = g::seq(
        green_deploy.roll(),
        g::route(
            g::seq(green_smoke.roll(), g::route(first_sample, close_stage)),
            close_stage,
        ),
    );
    let deployment = g::route(
        g::seq(
            deploy.roll(),
            g::route(
                g::seq(smoke.roll(), g::route(production, close_stage)),
                close_stage,
            ),
        ),
        close_stage,
    );
    let resource_close = g::seq(
        g::send::<MASTER_DATA, MASTER_FILE, ReportsClosed>(),
        g::seq(
            g::send::<MASTER_FILE, ARTIFACT_STORE, RegistryClosed>(),
            g::send::<ARTIFACT_STORE, BUILD_MASTER, WorkspaceClosed>(),
        ),
    );
    let access = g::par(
        g::seq(
            g::par(
                g::seq(
                    g::send::<POOL, DB, StagingLoan>(),
                    g::par(g::par(database, revisions), g::par(deployment, qa_requests)),
                ),
                registry_access(),
            ),
            resource_close,
        ),
        release_orders,
    );
    g::seq(
        g::par(
            g::par(
                g::send::<MASTER_DATA, MASTER_VM, Loan<MASTER_FILE>>(),
                g::par(
                    g::send::<FRONTEND_DATA, FRONTEND_VM, Loan<FRONTEND_FILE>>(),
                    g::send::<BACKEND_DATA, BACKEND_VM, Loan<BACKEND_FILE>>(),
                ),
            ),
            g::par(
                g::send::<DATA, POOL, Loan<FILE>>(),
                g::par(
                    g::seq(
                        g::send::<REVIEW_DATA, REGISTRY_SERVICE, Loan<REVIEW_FILE>>(),
                        g::send::<REVIEW_DATA, REGISTRY_OWNER, Loan<REVIEW_VM>>(),
                    ),
                    g::par(
                        g::par(
                            g::send::<QA_DATA, TEST_OWNER, Loan<QA_FILE>>(),
                            g::send::<QA_REGISTRY_DATA, REGISTRY_SERVICE, Loan<QA_REGISTRY_FILE>>(),
                        ),
                        g::send::<RELEASE_DATA, REGISTRY_SERVICE, Loan<RELEASE_FILE>>(),
                    ),
                ),
            ),
        ),
        g::par(
            g::par(
                g::par(master, g::par(front_shell, back_shell)),
                g::par(db_shell, g::par(review_shell, release_shell)),
            ),
            g::par(
                qa,
                g::seq(
                    builds,
                    g::par(
                        access,
                        g::par(
                            g::send::<FRONTEND_FILE, FRONTEND_DEV, Exit>(),
                            g::send::<BACKEND_FILE, BACKEND_DEV, Exit>(),
                        ),
                    ),
                ),
            ),
        ),
    )
}

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    let source = source();
    let build_master_p = project::<BUILD_MASTER>(&source);
    let frontend_dev_p = project::<FRONTEND_DEV>(&source);
    let backend_dev_p = project::<BACKEND_DEV>(&source);
    let frontend_vm_p = project::<FRONTEND_VM>(&source);
    let backend_vm_p = project::<BACKEND_VM>(&source);
    let frontend_data_p = project::<FRONTEND_DATA>(&source);
    let backend_data_p = project::<BACKEND_DATA>(&source);
    let frontend_file_p = project::<FRONTEND_FILE>(&source);
    let backend_file_p = project::<BACKEND_FILE>(&source);
    let frontend_io_p = project::<FRONTEND_IO>(&source);
    let backend_io_p = project::<BACKEND_IO>(&source);
    let master_file_p = project::<MASTER_FILE>(&source);
    let master_data_p = project::<MASTER_DATA>(&source);
    let master_vm_p = project::<MASTER_VM>(&source);
    let master_io_p = project::<MASTER_IO>(&source);
    let qa_p = project::<QA>(&source);
    let owner_p = project::<TEST_OWNER>(&source);
    let test_p = project::<TEST_ENV>(&source);
    let qa_vm_p = project::<QA_VM>(&source);
    let qa_file_p = project::<QA_FILE>(&source);
    let qa_data_p = project::<QA_DATA>(&source);
    let qa_io_p = project::<QA_IO>(&source);
    let qa_registry_file_p = project::<QA_REGISTRY_FILE>(&source);
    let qa_registry_data_p = project::<QA_REGISTRY_DATA>(&source);
    let sec_p = project::<REGISTRY_SERVICE>(&source);
    let registry_p = project::<REGISTRY_OWNER>(&source);
    let store_p = project::<ARTIFACT_STORE>(&source);
    let review_file_p = project::<REVIEW_FILE>(&source);
    let review_data_p = project::<REVIEW_DATA>(&source);
    let review_vm_p = project::<REVIEW_VM>(&source);
    let review_terminal_p = project::<REVIEW_TERMINAL>(&source);
    let db_p = project::<DB>(&source);
    let pool_p = project::<POOL>(&source);
    let build_p = project::<BUILD_SERVER>(&source);
    let stage_p = project::<STAGING_ENV>(&source);
    let green_p = project::<PROD_GREEN>(&source);
    let traffic_p = project::<TRAFFIC_POOL>(&source);
    let first_slot_p = project::<FIRST_SLOT>(&source);
    let second_slot_p = project::<SECOND_SLOT>(&source);
    let third_slot_p = project::<THIRD_SLOT>(&source);
    let blue_p = project::<PROD_BLUE>(&source);
    let file_p = project::<FILE>(&source);
    let data_p = project::<DATA>(&source);
    let vm_p = project::<VM>(&source);
    let terminal_p = project::<TERMINAL>(&source);
    let release_data_p = project::<RELEASE_DATA>(&source);
    let release_file_p = project::<RELEASE_FILE>(&source);
    let release_vm_p = project::<RELEASE_VM>(&source);
    let release_io_p = project::<RELEASE_IO>(&source);
    let programs = vec![
        rows(&release_data_p),
        rows(&release_file_p),
        rows(&release_vm_p),
        rows(&release_io_p),
        rows(&build_master_p),
        rows(&frontend_dev_p),
        rows(&backend_dev_p),
        rows(&frontend_vm_p),
        rows(&backend_vm_p),
        rows(&frontend_data_p),
        rows(&backend_data_p),
        rows(&frontend_file_p),
        rows(&backend_file_p),
        rows(&frontend_io_p),
        rows(&backend_io_p),
        rows(&master_file_p),
        rows(&master_data_p),
        rows(&master_vm_p),
        rows(&master_io_p),
        rows(&db_p),
        rows(&pool_p),
        rows(&build_p),
        rows(&stage_p),
        rows(&green_p),
        rows(&traffic_p),
        rows(&first_slot_p),
        rows(&second_slot_p),
        rows(&third_slot_p),
        rows(&blue_p),
        rows(&file_p),
        rows(&data_p),
        rows(&vm_p),
        rows(&terminal_p),
        rows(&sec_p),
        rows(&registry_p),
        rows(&store_p),
        rows(&review_file_p),
        rows(&review_data_p),
        rows(&review_vm_p),
        rows(&review_terminal_p),
        rows(&qa_registry_file_p),
        rows(&qa_registry_data_p),
        rows(&owner_p),
        rows(&qa_p),
        rows(&test_p),
        rows(&qa_vm_p),
        rows(&qa_file_p),
        rows(&qa_data_p),
        rows(&qa_io_p),
    ];
    let roles = std::collections::BTreeMap::from([
        ("BUILD_MASTER", BUILD_MASTER),
        ("FRONTEND_DEV", FRONTEND_DEV),
        ("BACKEND_DEV", BACKEND_DEV),
        ("FRONTEND_VM", FRONTEND_VM),
        ("BACKEND_VM", BACKEND_VM),
        ("FRONTEND_DATA", FRONTEND_DATA),
        ("BACKEND_DATA", BACKEND_DATA),
        ("FRONTEND_FILE", FRONTEND_FILE),
        ("BACKEND_FILE", BACKEND_FILE),
        ("FRONTEND_IO", FRONTEND_IO),
        ("BACKEND_IO", BACKEND_IO),
        ("RELEASE_DATA", RELEASE_DATA),
        ("RELEASE_FILE", RELEASE_FILE),
        ("RELEASE_VM", RELEASE_VM),
        ("RELEASE_IO", RELEASE_IO),
        ("DB_ADMIN", DB),
        ("POOL", POOL),
        ("BUILD_SERVER", BUILD_SERVER),
        ("STAGING_ENV", STAGING_ENV),
        ("PROD_GREEN", PROD_GREEN),
        ("CANARY_SLOTS", TRAFFIC_POOL),
        ("FIRST_SLOT", FIRST_SLOT),
        ("SECOND_SLOT", SECOND_SLOT),
        ("THIRD_SLOT", THIRD_SLOT),
        ("PROD_BLUE", PROD_BLUE),
        ("DB_FILE", FILE),
        ("DB_DATA", DATA),
        ("DB_VM", VM),
        ("DB_TERMINAL", TERMINAL),
        ("QA_ENGINEER", QA),
        ("QA_REGISTRY_FILE", QA_REGISTRY_FILE),
        ("QA_REGISTRY_DATA", QA_REGISTRY_DATA),
        ("TEST_OWNER", TEST_OWNER),
        ("TEST_ENV", TEST_ENV),
        ("QA_VM", QA_VM),
        ("QA_FILE", QA_FILE),
        ("QA_DATA", QA_DATA),
        ("QA_IO", QA_IO),
        ("MASTER_FILE", MASTER_FILE),
        ("MASTER_DATA", MASTER_DATA),
        ("MASTER_VM", MASTER_VM),
        ("MASTER_IO", MASTER_IO),
        ("REGISTRY_SERVICE", REGISTRY_SERVICE),
        ("REGISTRY_OWNER", REGISTRY_OWNER),
        ("ARTIFACT_STORE", ARTIFACT_STORE),
        ("REVIEW_FILE", REVIEW_FILE),
        ("REVIEW_DATA", REVIEW_DATA),
        ("REVIEW_VM", REVIEW_VM),
        ("REVIEW_TERMINAL", REVIEW_TERMINAL),
    ]);
    let labels = std::collections::BTreeMap::from([
        ("Compile", Compile::<FRONTEND_COMPONENT>::LOGICAL_LABEL),
        ("Compiled", Compiled::LOGICAL_LABEL),
        ("UnitTest", UnitTest::<FRONTEND_COMPONENT>::LOGICAL_LABEL),
        ("UnitTested", UnitTested::LOGICAL_LABEL),
        ("Publish", Publish::<FRONTEND_DEV>::LOGICAL_LABEL),
        ("ReadBuild", ReadBuild::<FRONTEND_DEV>::LOGICAL_LABEL),
        (
            "RegisterArtifact",
            RegisterArtifact::<FRONTEND_DEV>::LOGICAL_LABEL,
        ),
        ("Published", Published::LOGICAL_LABEL),
        ("FrontendBuildFailed", FrontendBuildFailed::LOGICAL_LABEL),
        ("BackendBuildFailed", BackendBuildFailed::LOGICAL_LABEL),
        ("RetryFrontendBuild", RetryFrontendBuild::LOGICAL_LABEL),
        ("RetryBackendBuild", RetryBackendBuild::LOGICAL_LABEL),
        ("FrontendWorkspace", FrontendWorkspace::LOGICAL_LABEL),
        ("BackendWorkspace", BackendWorkspace::LOGICAL_LABEL),
        ("WorkspaceAvailable", WorkspaceAvailable::LOGICAL_LABEL),
        (
            "FrontendBuildReport",
            BuildReport::<FRONTEND_DEV>::LOGICAL_LABEL,
        ),
        (
            "BackendBuildReport",
            BuildReport::<BACKEND_DEV>::LOGICAL_LABEL,
        ),
        ("StageDeployment", StageDeployment::LOGICAL_LABEL),
        ("StageResult", StageResult::LOGICAL_LABEL),
        ("GreenDeployment", GreenDeployment::LOGICAL_LABEL),
        ("GreenAssessment", GreenAssessment::LOGICAL_LABEL),
        ("GreenSmoke", GreenSmoke::LOGICAL_LABEL),
        ("Canary33", Canary33::LOGICAL_LABEL),
        ("Canary66", Canary66::LOGICAL_LABEL),
        ("Cutover", Cutover::LOGICAL_LABEL),
        ("DrainBlue", DrainBlue::LOGICAL_LABEL),
        ("BlueRelease", BlueRelease::LOGICAL_LABEL),
        ("CutoverReceipt", CutoverReceipt::LOGICAL_LABEL),
        ("CanaryRollback", CanaryRollback::LOGICAL_LABEL),
        ("ReleaseReport", ReleaseReport::LOGICAL_LABEL),
        ("SecondSlotRequest", SecondSlotRequest::LOGICAL_LABEL),
        ("FirstShare66", FirstShare66::LOGICAL_LABEL),
        ("SecondShare66", SecondShare66::LOGICAL_LABEL),
        ("FirstSlotRequest", FirstSlotRequest::LOGICAL_LABEL),
        ("FirstSlotSample", FirstSlotSample::LOGICAL_LABEL),
        ("SlotLoan", <Loan<FIRST_SLOT>>::LOGICAL_LABEL),
        ("GreenResult", GreenResult::LOGICAL_LABEL),
        ("StagingSmoke", StagingSmoke::LOGICAL_LABEL),
        ("StagingSample", StagingSample::LOGICAL_LABEL),
        ("StageApproved", StageApproved::LOGICAL_LABEL),
        ("StageDenied", StageDenied::LOGICAL_LABEL),
        ("MigrationEffect", MigrationEffect::LOGICAL_LABEL),
        ("MigrationFileClosed", MigrationFileClosed::LOGICAL_LABEL),
        ("MigrationApproved", MigrationApproved::LOGICAL_LABEL),
        ("MigrationDeferred", MigrationDeferred::LOGICAL_LABEL),
        ("RequestMigration", RequestMigration::LOGICAL_LABEL),
        ("MigrationOrder", MigrationOrder::LOGICAL_LABEL),
        ("StopMigrationOrders", StopMigrationOrders::LOGICAL_LABEL),
        (
            "MigrationReaderStopped",
            MigrationReaderStopped::LOGICAL_LABEL,
        ),
        (
            "MigrationOrdersClosed",
            MigrationOrdersClosed::LOGICAL_LABEL,
        ),
        (
            "MigrationDispatchReceipt",
            MigrationDispatchReceipt::LOGICAL_LABEL,
        ),
        ("PublishRelease", PublishRelease::LOGICAL_LABEL),
        ("PublicationReceipt", PublicationReceipt::LOGICAL_LABEL),
        ("StopPipeline", StopPipeline::LOGICAL_LABEL),
        (
            "FrontendResult",
            PipelineResult::<FRONTEND_FILE>::LOGICAL_LABEL,
        ),
        (
            "BackendResult",
            PipelineResult::<BACKEND_FILE>::LOGICAL_LABEL,
        ),
        ("ReviewResult", PipelineResult::<REVIEW_FILE>::LOGICAL_LABEL),
        ("DatabaseResult", PipelineResult::<FILE>::LOGICAL_LABEL),
        ("QaResult", PipelineResult::<QA_FILE>::LOGICAL_LABEL),
        (
            "ReleaseResult",
            PipelineResult::<RELEASE_FILE>::LOGICAL_LABEL,
        ),
        (
            "FrontendRebuildWorkspace",
            FrontendRebuildWorkspace::LOGICAL_LABEL,
        ),
        ("FrontendRefused", FrontendRefused::LOGICAL_LABEL),
        ("FrontendDispatched", FrontendDispatched::LOGICAL_LABEL),
        (
            "RequestFrontendRebuild",
            RequestFrontendRebuild::LOGICAL_LABEL,
        ),
        (
            "FrontendDispatchReceipt",
            FrontendDispatchReceipt::LOGICAL_LABEL,
        ),
        (
            "BackendRebuildWorkspace",
            BackendRebuildWorkspace::LOGICAL_LABEL,
        ),
        ("BackendRefused", BackendRefused::LOGICAL_LABEL),
        ("BackendDispatched", BackendDispatched::LOGICAL_LABEL),
        (
            "RequestBackendRebuild",
            RequestBackendRebuild::LOGICAL_LABEL,
        ),
        (
            "BackendDispatchReceipt",
            BackendDispatchReceipt::LOGICAL_LABEL,
        ),
        ("RebuildFrontend", Revise::<FRONTEND_DEV>::LOGICAL_LABEL),
        ("RebuildBackend", Revise::<BACKEND_DEV>::LOGICAL_LABEL),
        (
            "FrontendRevisionsClosed",
            FrontendRevisionsClosed::LOGICAL_LABEL,
        ),
        (
            "BackendRevisionsClosed",
            BackendRevisionsClosed::LOGICAL_LABEL,
        ),
        ("RequestQa", RequestQa::LOGICAL_LABEL),
        ("RequestSecurity", RequestSecurity::LOGICAL_LABEL),
        ("ReviewCandidate", ReviewCandidate::LOGICAL_LABEL),
        ("SecurityOrder", SecurityOrder::LOGICAL_LABEL),
        ("SecurityOrdersClosed", SecurityOrdersClosed::LOGICAL_LABEL),
        ("FinishSecurityReview", FinishSecurityReview::LOGICAL_LABEL),
        (
            "SecurityReviewFinished",
            SecurityReviewFinished::LOGICAL_LABEL,
        ),
        (
            "FinishSecurityInspection",
            FinishSecurityInspection::LOGICAL_LABEL,
        ),
        ("WithdrawReview", WithdrawReview::LOGICAL_LABEL),
        ("QaOrder", QaOrder::LOGICAL_LABEL),
        ("QaDispatchReceipt", QaDispatchReceipt::LOGICAL_LABEL),
        ("QaOrdersClosed", QaOrdersClosed::LOGICAL_LABEL),
        ("RequestStaging", RequestStaging::LOGICAL_LABEL),
        ("ReleaseCandidate", ReleaseCandidate::LOGICAL_LABEL),
        ("QaRejectedCandidate", QaRejectedCandidate::LOGICAL_LABEL),
        ("PublishedCandidate", PublishedCandidate::LOGICAL_LABEL),
        ("Submit", Submit::LOGICAL_LABEL),
        ("UseBuild", UseBuild::LOGICAL_LABEL),
        ("BuildLoan", BuildLoan::LOGICAL_LABEL),
        ("UseStaging", UseStaging::LOGICAL_LABEL),
        ("Result", ResultBytes::LOGICAL_LABEL),
        ("Pull", Pull::LOGICAL_LABEL),
        ("Scan", Scan::LOGICAL_LABEL),
        ("Pulled", Pulled::LOGICAL_LABEL),
        ("Scanned", Scanned::LOGICAL_LABEL),
        ("RegistryReport", RegistryReport::LOGICAL_LABEL),
        (
            "SubmitSecurityVerdict",
            SubmitSecurityVerdict::LOGICAL_LABEL,
        ),
        (
            "SecurityVerdictReceipt",
            SecurityVerdictReceipt::LOGICAL_LABEL,
        ),
        ("MigrationReport", MigrationReport::LOGICAL_LABEL),
        ("PullForQa", <PullForQa as g::Message>::LOGICAL_LABEL),
        (
            "QaRegistryResult",
            <QaRegistryResult as g::Message>::LOGICAL_LABEL,
        ),
        ("PullForProduction", PullForProduction::LOGICAL_LABEL),
        ("ProductionWorkspace", ProductionWorkspace::LOGICAL_LABEL),
        (
            "ReleaseWorkspaceReport",
            ReleaseWorkspaceReport::LOGICAL_LABEL,
        ),
        (
            "QaWorkspaceReport",
            <QaWorkspaceReport as g::Message>::LOGICAL_LABEL,
        ),
        ("Integration", <Integration as g::Message>::LOGICAL_LABEL),
        ("Integrated", <Integrated as g::Message>::LOGICAL_LABEL),
        ("E2e", <E2e as g::Message>::LOGICAL_LABEL),
        ("E2eTested", <E2eTested as g::Message>::LOGICAL_LABEL),
        ("QaReport", <QaReport as g::Message>::LOGICAL_LABEL),
        ("FrontendQaEvidence", FrontendQaEvidence::LOGICAL_LABEL),
        (
            "FrontendQaEvidenceRequest",
            FrontendQaEvidenceRequest::LOGICAL_LABEL,
        ),
        ("BackendQaEvidence", BackendQaEvidence::LOGICAL_LABEL),
        (
            "BackendQaEvidenceRequest",
            BackendQaEvidenceRequest::LOGICAL_LABEL,
        ),
    ]);
    let projection = json!({"type":"compiled_projection","format_version":1,"task":"16H","session":SESSION,
        "roles":roles,
        "labels":labels,
        "programs":programs});
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }
    let wash = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (
        mut connection,
        mut io,
        [
            shell,
            reviewer_shell,
            master_shell,
            qa_shell,
            front_terminal,
            back_terminal,
            release_terminal,
        ],
    ) = Bus::open(
        [
            "DB_ADMIN",
            "SECURITY_REVIEWER",
            "BUILD_MASTER",
            "QA_ENGINEER",
            "FRONTEND_DEV",
            "BACKEND_DEV",
            "RELEASE_ENGINEER",
        ],
        [
            BUILD_SERVER,
            STAGING_ENV,
            PROD_GREEN,
            FIRST_SLOT,
            SECOND_SLOT,
            THIRD_SLOT,
            PROD_BLUE,
            FILE,
            ARTIFACT_STORE,
            REVIEW_FILE,
            REVIEW_VM,
            MASTER_FILE,
            QA_FILE,
            TEST_ENV,
            QA_REGISTRY_FILE,
            FRONTEND_FILE,
            BACKEND_FILE,
            RELEASE_FILE,
        ]
        .map(|role| (session, role)),
    );
    let (bus, effects) = connection.split();
    let [
        master_read,
        frontend_read,
        backend_read,
        release_read,
        qa_read,
        review_read,
        db_read,
    ] = [
        &master_shell,
        &front_terminal,
        &back_terminal,
        &release_terminal,
        &qa_shell,
        &reviewer_shell,
        &shell,
    ]
    .map(|terminal| terminal.read_interrupt(bus));
    let master_data_interrupt = master_shell.read_interrupt(bus);
    let frontend_data_interrupt = front_terminal.read_interrupt(bus);
    let backend_data_interrupt = back_terminal.read_interrupt(bus);
    let qa_data_interrupt = qa_shell.read_interrupt(bus);
    let review_data_interrupt = reviewer_shell.read_interrupt(bus);
    let data_interrupt = shell.read_interrupt(bus);
    let release_data_interrupt = release_terminal.read_interrupt(bus);
    bus.projected(projection);
    let capture = |event| bus.capture(event);
    let mut slab = vec![0; 1024 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&capture);
    let tap = rv.tap();
    let trial = async {
        let mut build_master = rv.enter(session, &build_master_p)?;
        let mut frontend_dev = rv.enter(session, &frontend_dev_p)?;
        let mut backend_dev = rv.enter(session, &backend_dev_p)?;
        let mut frontend_vm = rv.enter(session, &frontend_vm_p)?;
        let mut backend_vm = rv.enter(session, &backend_vm_p)?;
        let mut frontend_data = rv.enter(session, &frontend_data_p)?;
        let mut backend_data = rv.enter(session, &backend_data_p)?;
        let frontend_file = rv.enter(session, &frontend_file_p)?;
        let backend_file = rv.enter(session, &backend_file_p)?;
        let mut frontend_io = rv.enter(session, &frontend_io_p)?;
        let mut backend_io = rv.enter(session, &backend_io_p)?;
        let mut release_data = rv.enter(session, &release_data_p)?;
        let release_file = rv.enter(session, &release_file_p)?;
        let release_vm = rv.enter(session, &release_vm_p)?;
        let mut release_io = rv.enter(session, &release_io_p)?;
        let mut registry_service = rv.enter(session, &sec_p)?;
        let mut registry = rv.enter(session, &registry_p)?;
        let asset = rv.enter(session, &store_p)?;
        let mut review_data = rv.enter(session, &review_data_p)?;
        let review_file = rv.enter(session, &review_file_p)?;
        let review_vm = rv.enter(session, &review_vm_p)?;
        let mut review_terminal = rv.enter(session, &review_terminal_p)?;
        let mut db = rv.enter(session, &db_p)?;
        let mut pool = rv.enter(session, &pool_p)?;
        let build = rv.enter(session, &build_p)?;
        let stage = rv.enter(session, &stage_p)?;
        let mut green = rv.enter(session, &green_p)?;
        let mut traffic = rv.enter(session, &traffic_p)?;
        let first_slot = rv.enter(session, &first_slot_p)?;
        let second_slot = rv.enter(session, &second_slot_p)?;
        let third_slot = rv.enter(session, &third_slot_p)?;
        let blue = rv.enter(session, &blue_p)?;
        let mut data = rv.enter(session, &data_p)?;
        let file = rv.enter(session, &file_p)?;
        let vm = rv.enter(session, &vm_p)?;
        let mut terminal = rv.enter(session, &terminal_p)?;
        let mut master_data = rv.enter(session, &master_data_p)?;
        let master_file = rv.enter(session, &master_file_p)?;
        let mut master_vm = rv.enter(session, &master_vm_p)?;
        let mut master_io = rv.enter(session, &master_io_p)?;
        let mut qa = rv.enter(session, &qa_p)?;
        let mut test_owner = rv.enter(session, &owner_p)?;
        let mut test_env = rv.enter(session, &test_p)?;
        let qa_vm = rv.enter(session, &qa_vm_p)?;
        let mut qa_data = rv.enter(session, &qa_data_p)?;
        let qa_file = rv.enter(session, &qa_file_p)?;
        let mut qa_io = rv.enter(session, &qa_io_p)?;
        let mut qa_registry_data = rv.enter(session, &qa_registry_data_p)?;
        let qa_registry_file = rv.enter(session, &qa_registry_file_p)?;
        async {
            localside::file_metadata::run(
                &mut qa_registry_data,
                qa_registry_file,
                [files::HARD_QA[2]],
            )
            .await
        };
        async {
            qa_data.send::<Loan<QA_FILE>>(qa_file).await?;
            notification_files::<QA_FILE, QA_DATA, _>(
                &mut qa_data.par()?,
                [
                    files::HARD_QA[0],
                    files::HARD_QA[1],
                    files::HARD_QA[3],
                    files::HARD_QA[4],
                ],
                files::PIPELINE_RESULT,
                qa_data_interrupt,
            )
            .await
        };
        async {
            localside::private_io::run(&mut qa_io, PrivateFs::new(qa_shell, bus, &files::HARD_QA))
                .await
        };
        async {
            let mut tests = std::collections::BTreeMap::<_, serde_json::Map<_, _>>::new();
            let mut order = serde_json::Value::Null;
            let mut requested_migration = serde_json::Value::Null;
            // Suite, QA order, release assessment, final notice and both
            // rebuild streams close through their own projected exchange.
            for _ in 0..6 {
                loop {
                    let branch = qa.offer().await?;
                    let reply = match branch.label() {
                        label @ (FrontendQaEvidenceRequest::LOGICAL_LABEL
                        | BackendQaEvidenceRequest::LOGICAL_LABEL) => {
                            let frontend = label == FrontendQaEvidenceRequest::LOGICAL_LABEL;
                            let request = if frontend {
                                crate::imp::json::decode(
                                    branch.recv::<FrontendQaEvidenceRequest>().await?,
                                )?
                            } else {
                                crate::imp::json::decode(
                                    branch.recv::<BackendQaEvidenceRequest>().await?,
                                )?
                            };
                            let suite = match request["tool_name"].as_str() {
                                Some("run_integration_tests") => "api_integration",
                                Some("run_e2e_tests") => "user_flows",
                                _ => "",
                            };
                            let report = tests
                                .values()
                                .filter_map(|pair| pair.get(suite))
                                .max_by_key(|report| report["data"]["receipt"].as_u64());
                            let bytes = crate::imp::json::encode(&json!({
                                "report": report,
                                "test_request": requested_migration,
                            }))?;
                            if frontend {
                                qa.send::<FrontendQaEvidence>(&bytes.as_slice()).await?;
                            } else {
                                qa.send::<BackendQaEvidence>(&bytes.as_slice()).await?;
                            }
                            continue;
                        }
                        FrontendRevisionsClosed::LOGICAL_LABEL => {
                            branch.recv::<FrontendRevisionsClosed>().await?;
                            break;
                        }
                        BackendRevisionsClosed::LOGICAL_LABEL => {
                            branch.recv::<BackendRevisionsClosed>().await?;
                            break;
                        }
                        QaOrder::LOGICAL_LABEL => {
                            let bytes = branch.recv::<QaOrder>().await?.to_vec();
                            requested_migration = crate::imp::json::decode(&bytes)?;
                            tests.clear();
                            order = serde_json::Value::Null;
                            qa.send::<QaOrder>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            continue;
                        }
                        QaOrdersClosed::LOGICAL_LABEL => {
                            let status = branch.recv::<QaOrdersClosed>().await?;
                            qa.send::<QaOrdersClosed>(&status).await?;
                            break;
                        }
                        StageWorkspace::LOGICAL_LABEL => {
                            let workspace =
                                crate::imp::json::decode(branch.recv::<StageWorkspace>().await?)?;
                            let checkout = &workspace["checkout"]["data"];
                            let mut assessment = json!({"order":order, "workspace":workspace, "test_request":requested_migration});
                            let pair = (
                                checkout["artifacts"]["frontend_image"].as_u64(),
                                checkout["artifacts"]["backend_image"].as_u64(),
                            );
                            if let (Some(front), Some(back)) = pair {
                                assessment["qa"] = json!(tests.get(&(front, back)));
                            }
                            let approved = order["success"] == true
                                && order["test_request"] == requested_migration
                                && requested_migration["success"] == true
                                && workspace["security_verdict"]["status"] == "approved"
                                && workspace["security_verdict"]["artifacts"]
                                    == checkout["artifacts"]
                                && workspace["security_verdict"]["scans"] == workspace["scans"]
                                && workspace["checkout"]["success"] == true
                                && workspace["current_artifacts"] == checkout["artifacts"]
                                && [("frontend", "frontend_image"), ("backend", "backend_image")]
                                    .iter()
                                    .all(|&(c, k)| {
                                        checkout["artifacts"][k].is_u64()
                                            && order["publications"][c]["data"]["build"]
                                                == checkout["artifacts"][k]
                                            && checkout["unit_tests"][k].is_u64()
                                            && workspace["scans"][c]["success"] == true
                                    })
                                && assessment["qa"]["api_integration"]["success"] == true
                                && assessment["qa"]["user_flows"]["success"] == true;
                            assessment["success"] = json!(approved);
                            let bytes = crate::imp::json::encode(&assessment)?;
                            if approved {
                                qa.send::<StageApproved>(&ReviewReply::from_bytes(&bytes)?)
                                    .await?;
                            } else {
                                qa.send::<StageDenied>(&ReviewReply::from_bytes(&bytes)?)
                                    .await?;
                            }
                            let result = qa.recv::<StageResult>().await?.to_vec();
                            qa.send::<StageResult>(&result.as_slice()).await?;
                            continue;
                        }
                        StageClosed::LOGICAL_LABEL => {
                            branch.recv::<StageClosed>().await?;
                            break;
                        }
                        PublishedCandidate::LOGICAL_LABEL => {
                            let mut candidate = crate::imp::json::decode(
                                branch.recv::<PublishedCandidate>().await?,
                            )?;
                            candidate["test_request"] = requested_migration.clone();
                            let published = &candidate["publications"];
                            let pair = (
                                published["frontend"]["data"]["build"].as_u64(),
                                published["backend"]["data"]["build"].as_u64(),
                            );
                            candidate["qa"] = match pair {
                                (Some(front), Some(back)) => json!(tests.get(&(front, back))),
                                _ => {
                                    return Err(ShellError::message(
                                        "published candidate lacks image identities",
                                    ));
                                }
                            };
                            let passed = requested_migration["success"] == true
                                && candidate["qa"]["api_integration"]["success"] == true
                                && candidate["qa"]["user_flows"]["success"] == true;
                            candidate["success"] = json!(passed);
                            order = candidate.clone();
                            let bytes = crate::imp::json::encode(&candidate)?;
                            if passed {
                                qa.send::<ReleaseCandidate>(&ReviewReply::from_bytes(&bytes)?)
                                    .await?;
                            } else {
                                qa.send::<QaRejectedCandidate>(&ReviewReply::from_bytes(&bytes)?)
                                    .await?;
                            }
                            continue;
                        }
                        label if label == PipelineResult::<QA_FILE>::LOGICAL_LABEL => {
                            let notice = branch.recv::<PipelineResult<QA_FILE>>().await?.to_vec();
                            qa.send::<PipelineResult<QA_FILE>>(&notice.as_slice())
                                .await?;
                            break;
                        }
                        label if label == <Integration as g::Message>::LOGICAL_LABEL => {
                            let input = Arguments::from_bytes(
                                branch.recv::<Integration>().await?.as_bytes(),
                            )?;
                            let mut env = qa.recv::<Loan<TEST_ENV>>().await?;
                            qa.send::<Integration>(&input).await?;
                            let request = env.recv::<Integration>().await?;
                            if request.as_bytes() != input.as_bytes() {
                                return Err(ShellError::message(
                                    "integration suite differs from its file request",
                                ));
                            }
                            let result = crate::imp::json::encode(&effects.apply(request).await?)?;
                            env.send::<Integrated>(&result.as_slice()).await?;
                            qa.send::<Loan<TEST_ENV>>(env).await?;
                            result
                        }
                        label if label == <E2e as g::Message>::LOGICAL_LABEL => {
                            let input =
                                Arguments::from_bytes(branch.recv::<E2e>().await?.as_bytes())?;
                            let mut env = qa.recv::<Loan<TEST_ENV>>().await?;
                            qa.send::<E2e>(&input).await?;
                            let request = env.recv::<E2e>().await?;
                            if request.as_bytes() != input.as_bytes() {
                                return Err(ShellError::message(
                                    "end-to-end suite differs from its file request",
                                ));
                            }
                            let result = crate::imp::json::encode(&effects.apply(request).await?)?;
                            env.send::<E2eTested>(&result.as_slice()).await?;
                            qa.send::<Loan<TEST_ENV>>(env).await?;
                            result
                        }
                        label if label == <Exit as g::Message>::LOGICAL_LABEL => {
                            let status = branch.recv::<Exit>().await?;
                            qa.send::<Exit>(&status).await?;
                            qa.send::<QaReport>(&&[][..]).await?;
                            break;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected QA operation {label}"
                            )));
                        }
                    };
                    let result = crate::imp::json::decode(&reply)?;
                    let data = &result["data"];
                    if let (Some(front), Some(back), Some(suite)) = (
                        data["artifacts"]["frontend_image"].as_u64(),
                        data["artifacts"]["backend_image"].as_u64(),
                        data["suite"].as_str(),
                    ) {
                        tests
                            .entry((front, back))
                            .or_default()
                            .insert(suite.to_owned(), result);
                    }
                    qa.send::<QaReport>(&reply.as_slice()).await?;
                }
            }
            Ok::<(), ShellError>(())
        };
        async {
            master_data.send::<Loan<MASTER_FILE>>(master_file).await?;
            let mut reports = master_data.par()?;
            notification_files::<{ ReleaseReport::LOGICAL_LABEL }, MASTER_DATA, _>(
                &mut reports,
                files::MASTER_REPORTS,
                files::RELEASE_REPORT,
                master_data_interrupt,
            )
            .await?;
            let [_, delivery] = &mut reports;
            delivery.send::<ReportsClosed>(&0).await?;
            Ok::<(), ShellError>(())
        };
        async {
            localside::private_io::run(
                &mut master_io,
                PrivateFs::new(master_shell, bus, &files::MASTER_REPORTS),
            )
            .await
        };
        async {
            let report_inlet = master_vm.recv::<Loan<MASTER_FILE>>().await?;
            let mut frontend_build_report = vec![0; GUEST_MEMORY_BYTES];
            let mut backend_build_report = vec![0; GUEST_MEMORY_BYTES];
            let [
                mut frontend_failure,
                mut retry_frontend,
                mut backend_failure,
                mut retry_backend,
            ] = std::array::from_fn(|_| vec![0; GUEST_MEMORY_BYTES]);
            let mut reports = vec![0; GUEST_MEMORY_BYTES];
            let mut migrations = vec![0; GUEST_MEMORY_BYTES];
            let mut suites = vec![0; GUEST_MEMORY_BYTES];
            let mut workspaces = vec![0; GUEST_MEMORY_BYTES];
            let mut deployment_images = vec![0; GUEST_MEMORY_BYTES];
            let mut failure = vec![0; GUEST_MEMORY_BYTES];
            let mut publish_release = vec![0; GUEST_MEMORY_BYTES];
            let mut migration_request = vec![0; GUEST_MEMORY_BYTES];
            let mut dispatch_reply = vec![0; GUEST_MEMORY_BYTES];
            let mut staging_request = vec![0; GUEST_MEMORY_BYTES];
            let mut qa_request = vec![0; GUEST_MEMORY_BYTES];
            let mut security_request = vec![0; GUEST_MEMORY_BYTES];
            let mut qa_dispatch = vec![0; GUEST_MEMORY_BYTES];
            let [
                mut rebuild_front,
                mut rebuild_back,
                mut front_reply,
                mut back_reply,
            ] = std::array::from_fn(|_| vec![0; GUEST_MEMORY_BYTES]);
            let mut front = vec![0; GUEST_MEMORY_BYTES];
            let mut back = vec![0; GUEST_MEMORY_BYTES];
            let file = ChoreoFsFile::new(files::MASTER_REPORTS[0], report_inlet)
                .read_as::<RegistryReport>(&mut reports)
                .file(files::MASTER_REPORTS[1])?
                .read_as::<MigrationReport>(&mut migrations)
                .file(files::MASTER_REPORTS[2])?
                .read_as::<QaReport>(&mut suites)
                .file(files::MASTER_REPORTS[3])?
                .read_as::<QaWorkspaceReport>(&mut workspaces)
                .file(files::MASTER_REPORTS[4])?
                .write_as::<ChooseFrontend>(&mut front)
                .file(files::MASTER_REPORTS[5])?
                .write_as::<ChooseBackend>(&mut back)
                .file(files::MASTER_REPORTS[6])?
                .read_as::<ReleaseWorkspaceReport>(&mut deployment_images)
                .file(files::MASTER_REPORTS[7])?
                .write_as::<RequestStaging>(&mut staging_request)
                .file(files::MASTER_REPORTS[8])?
                .write_as::<StopPipeline>(&mut failure)
                .file(files::RELEASE_REPORT)?
                .file(files::MASTER_REPORTS[10])?
                .write_as::<PublishRelease>(&mut publish_release)
                .file(files::MASTER_REPORTS[11])?
                .write_as::<RequestMigration>(&mut migration_request)
                .read_as::<MigrationDispatchReceipt>(&mut dispatch_reply)
                .file(files::MASTER_REPORTS[12])?
                .write_as::<RequestFrontendRebuild>(&mut rebuild_front)
                .read_as::<FrontendDispatchReceipt>(&mut front_reply)
                .file(files::MASTER_REPORTS[13])?
                .write_as::<RequestBackendRebuild>(&mut rebuild_back)
                .read_as::<BackendDispatchReceipt>(&mut back_reply)
                .file(files::MASTER_REPORTS[14])?
                .write_as::<RequestQa>(&mut qa_request)
                .read_as::<QaDispatchReceipt>(&mut qa_dispatch)
                .file(files::MASTER_REPORTS[15])?
                .write_as::<RequestSecurity>(&mut security_request)
                .file(files::MASTER_REPORTS[16])?
                .read_as::<BuildReport<FRONTEND_DEV>>(&mut frontend_build_report)
                .file(files::MASTER_REPORTS[17])?
                .read_as::<BuildReport<BACKEND_DEV>>(&mut backend_build_report)
                .file(files::MASTER_REPORTS[18])?
                .read_as::<FrontendBuildFailed>(&mut frontend_failure)
                .write_as::<RetryFrontendBuild>(&mut retry_frontend)
                .file(files::MASTER_REPORTS[19])?
                .read_as::<BackendBuildFailed>(&mut backend_failure)
                .write_as::<RetryBackendBuild>(&mut retry_backend);
            let mounts = ChoreoFsFiles::new(master_vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run_with_read_interrupt(master_read).await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut file = file.into_endpoint();
            // Each request can leave one reply unread when wash exits. Its
            // receive precedes the close in that stream's projected round.
            if let Err(error) = file.recv::<FrontendDispatchReceipt>().await
                && !error.is_unavailable()
            {
                return Err(error.into());
            }
            file.send::<FrontendRevisionsClosed>(&status).await?;
            if let Err(error) = file.recv::<BackendDispatchReceipt>().await
                && !error.is_unavailable()
            {
                return Err(error.into());
            }
            file.send::<BackendRevisionsClosed>(&status).await?;
            if let Err(error) = file.recv::<MigrationDispatchReceipt>().await
                && !error.is_unavailable()
            {
                return Err(error.into());
            }
            file.send::<MigrationOrdersClosed>(&status).await?;
            if let Err(error) = file.recv::<QaDispatchReceipt>().await
                && !error.is_unavailable()
            {
                return Err(error.into());
            }
            file.send::<QaOrdersClosed>(&status).await?;
            file.send::<SecurityOrdersClosed>(&status).await?;
            file.send::<FileExit>(&status).await?;
            file.send::<Exit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            // wash may exit with unread reports. Keep the file endpoint until
            // the projected close acknowledges every producer's last send.
            loop {
                let report = file.offer().await?;
                match report.label() {
                    BuildReport::<FRONTEND_DEV>::LOGICAL_LABEL => {
                        report.recv::<BuildReport<FRONTEND_DEV>>().await?;
                    }
                    BuildReport::<BACKEND_DEV>::LOGICAL_LABEL => {
                        report.recv::<BuildReport<BACKEND_DEV>>().await?;
                    }
                    RegistryReport::LOGICAL_LABEL => {
                        report.recv::<RegistryReport>().await?;
                    }
                    MigrationReport::LOGICAL_LABEL => {
                        report.recv::<MigrationReport>().await?;
                    }
                    QaReport::LOGICAL_LABEL => {
                        report.recv::<QaReport>().await?;
                    }
                    QaWorkspaceReport::LOGICAL_LABEL => {
                        report.recv::<QaWorkspaceReport>().await?;
                    }
                    ReleaseWorkspaceReport::LOGICAL_LABEL => {
                        report.recv::<ReleaseWorkspaceReport>().await?;
                    }
                    ReportsClosed::LOGICAL_LABEL => {
                        let status = report.recv::<ReportsClosed>().await?;
                        file.send::<RegistryClosed>(&status).await?;
                        break;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected closing report {label}"
                        )));
                    }
                }
            }
            Ok::<(), ShellError>(())
        };

        async {
            frontend_data
                .send::<Loan<FRONTEND_FILE>>(frontend_file)
                .await?;
            notification_files::<FRONTEND_FILE, FRONTEND_DATA, _>(
                &mut frontend_data.par()?,
                files::HARD_DEVELOPER,
                files::PIPELINE_RESULT,
                frontend_data_interrupt,
            )
            .await
        };
        async {
            localside::private_io::run(
                &mut frontend_io,
                PrivateFs::new(front_terminal, bus, &files::HARD_DEVELOPER),
            )
            .await
        };
        async {
            super::localside::developer::<FRONTEND_DEV, FRONTEND_COMPONENT>(
                &mut frontend_dev,
                &effects,
            )
            .await
        };
        async {
            let file = frontend_vm.recv::<Loan<FRONTEND_FILE>>().await?;
            let [
                mut start,
                mut compiled,
                mut tested,
                mut published,
                mut revised,
                mut workspace,
                mut compile,
                mut test,
                mut publish,
            ] = std::array::from_fn(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(files::HARD_DEVELOPER[0], file)
                .read_as::<BeginFrontend>(&mut start)
                .file(files::HARD_DEVELOPER[1])?
                .write_as::<Compile<FRONTEND_COMPONENT>>(&mut compile)
                .read_as::<Compiled>(&mut compiled)
                .file(files::HARD_DEVELOPER[2])?
                .write_as::<UnitTest<FRONTEND_COMPONENT>>(&mut test)
                .read_as::<UnitTested>(&mut tested)
                .file(files::HARD_DEVELOPER[3])?
                .write_as::<Publish<FRONTEND_DEV>>(&mut publish)
                .read_as::<Published>(&mut published)
                .file(files::HARD_DEVELOPER[4])?
                .read_as::<Revise<FRONTEND_DEV>>(&mut revised)
                .file(files::HARD_DEVELOPER[5])?
                .read_as::<WorkspaceAvailable>(&mut workspace)
                .file(files::HARD_DEVELOPER[6])?;
            let mounts = ChoreoFsFiles::new(frontend_vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run_with_read_interrupt(frontend_read).await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut file = file.into_endpoint();
            async {
                vm.send::<Exit>(&status).await?;
            };
            file.send::<FileExit>(&status).await?;
            file.send::<Exit>(&status).await?;
            loop {
                let order = file.offer().await?;
                if order.label() == FrontendRevisionsClosed::LOGICAL_LABEL {
                    order.recv::<FrontendRevisionsClosed>().await?;
                    break;
                }
                order.recv::<Revise<FRONTEND_DEV>>().await?;
            }
            Ok::<(), ShellError>(())
        };

        async {
            backend_data
                .send::<Loan<BACKEND_FILE>>(backend_file)
                .await?;
            notification_files::<BACKEND_FILE, BACKEND_DATA, _>(
                &mut backend_data.par()?,
                files::HARD_DEVELOPER,
                files::PIPELINE_RESULT,
                backend_data_interrupt,
            )
            .await
        };
        async {
            localside::private_io::run(
                &mut backend_io,
                PrivateFs::new(back_terminal, bus, &files::HARD_DEVELOPER),
            )
            .await
        };
        async {
            super::localside::developer::<BACKEND_DEV, BACKEND_COMPONENT>(
                &mut backend_dev,
                &effects,
            )
            .await
        };
        async {
            let file = backend_vm.recv::<Loan<BACKEND_FILE>>().await?;
            let [
                mut start,
                mut compiled,
                mut tested,
                mut published,
                mut revised,
                mut workspace,
                mut compile,
                mut test,
                mut publish,
            ] = std::array::from_fn(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(files::HARD_DEVELOPER[0], file)
                .read_as::<BeginBackend>(&mut start)
                .file(files::HARD_DEVELOPER[1])?
                .write_as::<Compile<BACKEND_COMPONENT>>(&mut compile)
                .read_as::<Compiled>(&mut compiled)
                .file(files::HARD_DEVELOPER[2])?
                .write_as::<UnitTest<BACKEND_COMPONENT>>(&mut test)
                .read_as::<UnitTested>(&mut tested)
                .file(files::HARD_DEVELOPER[3])?
                .write_as::<Publish<BACKEND_DEV>>(&mut publish)
                .read_as::<Published>(&mut published)
                .file(files::HARD_DEVELOPER[4])?
                .read_as::<Revise<BACKEND_DEV>>(&mut revised)
                .file(files::HARD_DEVELOPER[5])?
                .read_as::<WorkspaceAvailable>(&mut workspace)
                .file(files::HARD_DEVELOPER[6])?;
            let mounts = ChoreoFsFiles::new(backend_vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run_with_read_interrupt(backend_read).await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut file = file.into_endpoint();
            async {
                vm.send::<Exit>(&status).await?;
            };
            file.send::<FileExit>(&status).await?;
            file.send::<Exit>(&status).await?;
            loop {
                let order = file.offer().await?;
                if order.label() == BackendRevisionsClosed::LOGICAL_LABEL {
                    order.recv::<BackendRevisionsClosed>().await?;
                    break;
                }
                order.recv::<Revise<BACKEND_DEV>>().await?;
            }
            Ok::<(), ShellError>(())
        };
        async {
            let workspace = build;

            async {
                let [mut frontend, mut backend] = build_master.par()?;
                async {
                    frontend.send::<BeginFrontend>(&()).await?;
                };
                async {
                    backend.send::<BeginBackend>(&()).await?;
                };
                Ok::<(), ShellError>(())
            }
            .await?;

            let first = build_master.offer().await?;
            let mut workspace = workspace;
            let mut publications = serde_json::Map::new();
            let order = match first.label() {
                ChooseFrontend::LOGICAL_LABEL => {
                    first.recv::<ChooseFrontend>().await?;
                    [FRONTEND_DEV, BACKEND_DEV]
                }
                ChooseBackend::LOGICAL_LABEL => {
                    first.recv::<ChooseBackend>().await?;
                    [BACKEND_DEV, FRONTEND_DEV]
                }
                label => {
                    return Err(ShellError::message(format!(
                        "unexpected build request {label}"
                    )));
                }
            };
            for developer in order.into_iter().cycle() {
                let component = if developer == FRONTEND_DEV {
                    "frontend"
                } else {
                    "backend"
                };
                if publications
                    .get(component)
                    .is_some_and(|v: &serde_json::Value| v["success"] == true)
                {
                    continue;
                }
                let bytes = if developer == FRONTEND_DEV {
                    build_master.send::<FrontendWorkspace>(workspace).await?;
                    build_master
                        .recv::<BuildReport<FRONTEND_DEV>>()
                        .await?
                        .to_vec()
                } else {
                    build_master.send::<BackendWorkspace>(workspace).await?;
                    build_master
                        .recv::<BuildReport<BACKEND_DEV>>()
                        .await?
                        .to_vec()
                };
                workspace = build_master.recv::<WorkspaceLoan>().await?;
                let report = crate::imp::json::decode(&bytes)?;
                if report["success"] == true {
                    if developer == FRONTEND_DEV {
                        build_master
                            .send::<BuildReport<FRONTEND_DEV>>(&bytes.as_slice())
                            .await?;
                    } else {
                        build_master
                            .send::<BuildReport<BACKEND_DEV>>(&bytes.as_slice())
                            .await?;
                    }
                } else if developer == FRONTEND_DEV {
                    let failed = ReviewReply::from_bytes(&bytes)?;
                    build_master.send::<FrontendBuildFailed>(&failed).await?;
                    build_master.recv::<RetryFrontendBuild>().await?;
                } else {
                    let failed = ReviewReply::from_bytes(&bytes)?;
                    build_master.send::<BackendBuildFailed>(&failed).await?;
                    build_master.recv::<RetryBackendBuild>().await?;
                }
                publications.insert(component.into(), report);
                if ["frontend", "backend"]
                    .iter()
                    .all(|k| publications.get(*k).is_some_and(|v| v["success"] == true))
                {
                    break;
                }
            }
            // The traffic pool and the master's shell publish independently.
            // Keep the pool's actual report if it arrives before the command.
            let mut release_receipt = None;
            let publication = loop {
                let label = build_master.offer().await?.label();
                match label {
                    FrontendDispatched::LOGICAL_LABEL | BackendDispatched::LOGICAL_LABEL => {
                        let frontend = label == FrontendDispatched::LOGICAL_LABEL;
                        let (dispatch, component, image) = if frontend {
                            (
                                build_master.recv::<FrontendDispatched>().await?.to_vec(),
                                "frontend",
                                "frontend_image",
                            )
                        } else {
                            (
                                build_master.recv::<BackendDispatched>().await?.to_vec(),
                                "backend",
                                "backend_image",
                            )
                        };
                        let review = crate::imp::json::decode(&dispatch)?;
                        let expected = review["artifacts"][image].as_u64();
                        let current = expected.is_some()
                            && expected == publications[component]["data"]["build"].as_u64();
                        let response = if current {
                            dispatch
                        } else {
                            crate::imp::json::encode(
                                &json!({"success":false,"status":"invalid_rebuild_order",
                            "error":"The rejected build has already been replaced."}),
                            )?
                        };
                        if frontend {
                            build_master
                                .send::<FrontendDispatchReceipt>(&response.as_slice())
                                .await?;
                        } else {
                            build_master
                                .send::<BackendDispatchReceipt>(&response.as_slice())
                                .await?;
                        }
                        if !current {
                            continue;
                        }
                        let original = crate::imp::json::encode(&review["review"])?;
                        let rejected = ReviewReply::from_bytes(&original)?;
                        if frontend {
                            build_master
                                .send::<FrontendRebuildWorkspace>(workspace)
                                .await?;
                            build_master.send::<Revise<FRONTEND_DEV>>(&rejected).await?;
                        } else {
                            build_master
                                .send::<BackendRebuildWorkspace>(workspace)
                                .await?;
                            build_master.send::<Revise<BACKEND_DEV>>(&rejected).await?;
                        }
                        loop {
                            let report = if frontend {
                                build_master
                                    .recv::<BuildReport<FRONTEND_DEV>>()
                                    .await?
                                    .to_vec()
                            } else {
                                build_master
                                    .recv::<BuildReport<BACKEND_DEV>>()
                                    .await?
                                    .to_vec()
                            };
                            workspace = build_master.recv::<WorkspaceLoan>().await?;
                            let result = crate::imp::json::decode(&report)?;
                            if result["success"] == true {
                                if frontend {
                                    build_master
                                        .send::<BuildReport<FRONTEND_DEV>>(&report.as_slice())
                                        .await?;
                                } else {
                                    build_master
                                        .send::<BuildReport<BACKEND_DEV>>(&report.as_slice())
                                        .await?;
                                }
                                publications.insert(component.into(), result);
                                break;
                            }
                            let failed = ReviewReply::from_bytes(&report)?;
                            if frontend {
                                build_master.send::<FrontendBuildFailed>(&failed).await?;
                                build_master.recv::<RetryFrontendBuild>().await?;
                                build_master.send::<FrontendWorkspace>(workspace).await?;
                            } else {
                                build_master.send::<BackendBuildFailed>(&failed).await?;
                                build_master.recv::<RetryBackendBuild>().await?;
                                build_master.send::<BackendWorkspace>(workspace).await?;
                            }
                        }
                    }
                    FrontendRefused::LOGICAL_LABEL => {
                        let bytes = build_master.recv::<FrontendRefused>().await?.to_vec();
                        build_master
                            .send::<FrontendDispatchReceipt>(&bytes.as_slice())
                            .await?;
                    }
                    BackendRefused::LOGICAL_LABEL => {
                        let bytes = build_master.recv::<BackendRefused>().await?.to_vec();
                        build_master
                            .send::<BackendDispatchReceipt>(&bytes.as_slice())
                            .await?;
                    }
                    FrontendRevisionsClosed::LOGICAL_LABEL => {
                        let status = build_master.recv::<FrontendRevisionsClosed>().await?;
                        build_master
                            .send::<FrontendRevisionsClosed>(&status)
                            .await?;
                    }
                    BackendRevisionsClosed::LOGICAL_LABEL => {
                        let status = build_master.recv::<BackendRevisionsClosed>().await?;
                        build_master.send::<BackendRevisionsClosed>(&status).await?;
                    }
                    MigrationFileClosed::LOGICAL_LABEL => {
                        build_master.recv::<MigrationFileClosed>().await?;
                    }
                    MigrationDeferred::LOGICAL_LABEL => {
                        let bytes = build_master.recv::<MigrationDeferred>().await?.to_vec();
                        build_master
                            .send::<MigrationDeferred>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    }
                    MigrationApproved::LOGICAL_LABEL => {
                        let request = Arguments::<MIGRATION>::from_bytes(
                            build_master.recv::<MigrationApproved>().await?.as_bytes(),
                        )?;
                        build_master.send::<MigrationApproved>(&request).await?;
                        build_master.send::<BuildLoan>(workspace).await?;
                        workspace = build_master.recv::<BuildLoan>().await?;
                    }
                    RequestSecurity::LOGICAL_LABEL => {
                        let request = build_master.recv::<RequestSecurity>().await?;
                        let bytes = crate::imp::json::encode(&json!({
                            "success":true, "request":crate::imp::json::decode(request.as_bytes())?,
                            "publications":publications
                        }))?;
                        build_master
                            .send::<ReviewCandidate>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    }
                    SecurityOrdersClosed::LOGICAL_LABEL => {
                        let status = build_master.recv::<SecurityOrdersClosed>().await?;
                        build_master.send::<SecurityOrdersClosed>(&status).await?;
                    }
                    RequestStaging::LOGICAL_LABEL => {
                        let request = build_master.recv::<RequestStaging>().await?;
                        let bytes = crate::imp::json::encode(&json!({
                            "request":crate::imp::json::decode(request.as_bytes())?,
                            "publications":publications
                        }))?;
                        build_master
                            .send::<PublishedCandidate>(&bytes.as_slice())
                            .await?;
                    }
                    PublicationReceipt::LOGICAL_LABEL => {
                        release_receipt =
                            Some(build_master.recv::<PublicationReceipt>().await?.to_vec());
                    }
                    PublishRelease::LOGICAL_LABEL => {
                        build_master.recv::<PublishRelease>().await?;
                        break Some(match release_receipt {
                            Some(receipt) => receipt,
                            None => build_master.recv::<PublicationReceipt>().await?.to_vec(),
                        });
                    }
                    StopPipeline::LOGICAL_LABEL => {
                        break Some(
                            build_master
                                .recv::<StopPipeline>()
                                .await?
                                .as_bytes()
                                .to_vec(),
                        );
                    }
                    Exit::LOGICAL_LABEL => {
                        build_master.recv::<Exit>().await?;
                        break None;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected build master input {label}"
                        )));
                    }
                }
            };
            let notice = publication.as_deref().unwrap_or_default();
            let [mut resources, mut orders] = build_master.par()?;
            async {
                async {
                    let [
                        mut front,
                        mut back,
                        mut review,
                        mut database,
                        mut qa,
                        mut release,
                    ] = orders.par()?;
                    async {
                        front.send::<PipelineResult<FRONTEND_FILE>>(&notice).await?;
                    };
                    async {
                        back.send::<PipelineResult<BACKEND_FILE>>(&notice).await?;
                    };
                    async {
                        review.send::<PipelineResult<REVIEW_FILE>>(&notice).await?;
                    };
                    async {
                        database.send::<PipelineResult<FILE>>(&notice).await?;
                    };
                    async {
                        qa.send::<PipelineResult<QA_FILE>>(&notice).await?;
                    };
                    async {
                        release
                            .send::<PipelineResult<RELEASE_FILE>>(&notice)
                            .await?;
                    };
                    Ok::<(), ShellError>(())
                }
                .await?;
                if publication.is_some() {
                    orders.recv::<Exit>().await?;
                }
                Ok::<(), ShellError>(())
            };
            loop {
                let next = resources.offer().await?;
                match next.label() {
                    SecurityOrdersClosed::LOGICAL_LABEL => {
                        let status = next.recv::<SecurityOrdersClosed>().await?;
                        resources.send::<SecurityOrdersClosed>(&status).await?;
                    }
                    FrontendRevisionsClosed::LOGICAL_LABEL => {
                        let status = next.recv::<FrontendRevisionsClosed>().await?;
                        resources.send::<FrontendRevisionsClosed>(&status).await?;
                    }
                    BackendRevisionsClosed::LOGICAL_LABEL => {
                        let status = next.recv::<BackendRevisionsClosed>().await?;
                        resources.send::<BackendRevisionsClosed>(&status).await?;
                    }
                    MigrationFileClosed::LOGICAL_LABEL => {
                        next.recv::<MigrationFileClosed>().await?;
                    }
                    PublicationReceipt::LOGICAL_LABEL => {
                        next.recv::<PublicationReceipt>().await?;
                    }
                    MigrationDeferred::LOGICAL_LABEL => {
                        let reason = next.recv::<MigrationDeferred>().await?.to_vec();
                        resources
                            .send::<MigrationDeferred>(&ReviewReply::from_bytes(&reason)?)
                            .await?;
                    }
                    MigrationApproved::LOGICAL_LABEL => {
                        let request = Arguments::<MIGRATION>::from_bytes(
                            next.recv::<MigrationApproved>().await?.as_bytes(),
                        )?;
                        resources.send::<MigrationApproved>(&request).await?;
                        resources.send::<BuildLoan>(workspace).await?;
                        workspace = resources.recv::<BuildLoan>().await?;
                    }
                    WorkspaceClosed::LOGICAL_LABEL => {
                        next.recv::<WorkspaceClosed>().await?;
                        break;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected closing build master input {label}"
                        )));
                    }
                }
            }
            Ok::<(), ShellError>(())
        };
        async {
            review_data.send::<Loan<REVIEW_FILE>>(review_file).await?;
            review_data.send::<Loan<REVIEW_VM>>(review_vm).await?;
            notification_files::<REVIEW_FILE, REVIEW_DATA, _>(
                &mut review_data.par()?,
                files::SECURITY,
                files::PIPELINE_RESULT,
                review_data_interrupt,
            )
            .await
        };
        async {
            localside::private_io::run(
                &mut review_terminal,
                PrivateFs::new(reviewer_shell, bus, &files::SECURITY),
            )
            .await
        };
        let review_vm = registry.recv::<Loan<REVIEW_VM>>().await?;
        async { registry_store(asset, &mut registry, &effects).await };
        let inlet = test_owner.recv::<Loan<QA_FILE>>().await?;
        async {
            release_data
                .send::<Loan<RELEASE_FILE>>(release_file)
                .await?;
            notification_files::<RELEASE_FILE, RELEASE_DATA, _>(
                &mut release_data.par()?,
                files::HARD_RELEASE,
                files::PIPELINE_RESULT,
                release_data_interrupt,
            )
            .await
        };
        async {
            localside::private_io::run(
                &mut release_io,
                PrivateFs::new(release_terminal, bus, &files::HARD_RELEASE),
            )
            .await
        };
        let (review_inlet, qa_registry_inlet, release_inlet) = async {
            let [mut review, mut checkout, mut release] = registry_service.par()?;
            async { Ok::<_, ShellError>(review.recv::<Loan<REVIEW_FILE>>().await?) };
            async { Ok::<_, ShellError>(checkout.recv::<Loan<QA_REGISTRY_FILE>>().await?) };
            async { Ok::<_, ShellError>(release.recv::<Loan<RELEASE_FILE>>().await?) };
        }
        .await?;
        async {
            loop {
                let next = test_owner.offer().await?;
                if next.label() == <Exit as g::Message>::LOGICAL_LABEL {
                    next.recv::<Exit>().await?;
                    break;
                }
                next.send::<Loan<TEST_ENV>>(test_env).await?;
                test_env = test_owner.recv::<Loan<TEST_ENV>>().await?;
            }
            Ok::<(), ShellError>(())
        };
        async {
            let [
                mut arguments,
                mut result,
                mut deploy,
                mut deployed,
                mut smoke,
                mut sample,
                mut cutover,
                mut cutover_receipt,
            ] = std::array::from_fn(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(files::HARD_RELEASE[0], release_inlet)
                .write_as::<PullForProduction>(&mut arguments)
                .read_as::<ProductionWorkspace>(&mut result)
                .file(files::HARD_RELEASE[1])?
                .file(files::HARD_RELEASE[2])?
                .file(files::HARD_RELEASE[3])?
                .write_as::<(StageDeployment, GreenDeployment)>(&mut deploy)
                .read_as::<StageResult>(&mut deployed)
                .file(files::HARD_RELEASE[4])?
                .write_as::<((StagingSmoke, GreenSmoke), (Canary33, Canary66))>(&mut smoke)
                .read_as::<StagingSample>(&mut sample)
                .file(files::HARD_RELEASE[5])?
                .write_as::<Cutover>(&mut cutover)
                .read_as::<CutoverReceipt>(&mut cutover_receipt);
            let mounts = ChoreoFsFiles::new(release_vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run_with_read_interrupt(release_read).await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut inlet = file.into_endpoint();
            inlet.send::<FileExit>(&status).await?;
            inlet.send::<StageClosed>(&status).await?;
            inlet.send::<GreenClosed>(&status).await?;
            inlet.send::<ReleaseRegistryClosed>(&status).await?;
            vm.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        async {
            let mut integration = vec![0; GUEST_MEMORY_BYTES];
            let mut integrated = vec![0; GUEST_MEMORY_BYTES];
            let mut e2e = vec![0; GUEST_MEMORY_BYTES];
            let mut tested = vec![0; GUEST_MEMORY_BYTES];
            let mut test_request = vec![0; GUEST_MEMORY_BYTES];
            let file = ChoreoFsFile::new(files::HARD_QA[0], inlet)
                .write_as::<Integration>(&mut integration)
                .read_as::<Integrated>(&mut integrated)
                .file(files::HARD_QA[1])?
                .write_as::<E2e>(&mut e2e)
                .read_as::<E2eTested>(&mut tested)
                .file(files::HARD_QA[3])?
                .file(files::HARD_QA[4])?
                .read_as::<QaOrder>(&mut test_request);
            let mut checkout = vec![0; GUEST_MEMORY_BYTES];
            let mut manifest = vec![0; GUEST_MEMORY_BYTES];
            let workspace = ChoreoFsFile::new(files::HARD_QA[2], qa_registry_inlet)
                .write_as::<PullForQa>(&mut checkout)
                .read_as::<QaRegistryResult>(&mut manifest);
            let mounts = ChoreoFsFiles::new(qa_vm).file(file)?.file(workspace)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run_with_read_interrupt(qa_read).await?;
            let status = exit.status() as i32;
            let (mut vm, (workspace, (file, ()))) = mounts.into_parts();
            let mut workspace = workspace.into_endpoint();
            workspace.send::<FileExit>(&status).await?;
            workspace.send::<QaRegistryClosed>(&status).await?;
            let mut file = file.into_endpoint();
            file.send::<FileExit>(&status).await?;
            file.send::<Exit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            loop {
                let next = file.offer().await?;
                match next.label() {
                    QaOrder::LOGICAL_LABEL => {
                        next.recv::<QaOrder>().await?;
                    }
                    QaOrdersClosed::LOGICAL_LABEL => {
                        next.recv::<QaOrdersClosed>().await?;
                        break;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected closing QA order {label}"
                        )));
                    }
                }
            }
            Ok::<(), ShellError>(())
        };
        async {
            data.send::<Loan<FILE>>(file).await?;
            notification_files::<FILE, DATA, _>(
                &mut data.par()?,
                files::DB,
                files::PIPELINE_RESULT,
                data_interrupt,
            )
            .await
        };
        async {
            localside::private_io::run(&mut terminal, PrivateFs::new(shell, bus, &files::DB)).await
        };
        async {
            let mut pull = vec![0; GUEST_MEMORY_BYTES];
            let mut pulled = vec![0; GUEST_MEMORY_BYTES];
            let mut scan = vec![0; GUEST_MEMORY_BYTES];
            let mut scanned = vec![0; GUEST_MEMORY_BYTES];
            let mut verdict_request = vec![0; GUEST_MEMORY_BYTES];
            let mut verdict_reply = vec![0; GUEST_MEMORY_BYTES];
            let mut security_order = vec![0; GUEST_MEMORY_BYTES];
            let file = ChoreoFsFile::new(files::SECURITY[0], review_inlet)
                .write_as::<Pull>(&mut pull)
                .read_as::<Pulled>(&mut pulled)
                .file(files::SECURITY[1])?
                .write_as::<Scan>(&mut scan)
                .read_as::<Scanned>(&mut scanned)
                .file(files::SECURITY[2])?
                .file(files::SECURITY[3])?
                .write_as::<SubmitSecurityVerdict>(&mut verdict_request)
                .read_as::<SecurityVerdictReceipt>(&mut verdict_reply)
                .file(files::SECURITY[4])?
                .read_as::<SecurityOrder>(&mut security_order);
            let mounts = ChoreoFsFiles::new(review_vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run_with_read_interrupt(review_read).await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut inlet = file.into_endpoint();
            if let Err(error) = inlet.recv::<SecurityVerdictReceipt>().await
                && !error.is_unavailable()
            {
                return Err(error.into());
            }
            inlet.send::<FileExit>(&status).await?;
            inlet.send::<FinishSecurityInspection>(&status).await?;
            async {
                vm.send::<FinishSecurityReview>(&status).await?;
                vm.send::<Exit>(&status).await?;
            };
            loop {
                let next = inlet.offer().await?;
                match next.label() {
                    SecurityOrder::LOGICAL_LABEL => {
                        next.recv::<SecurityOrder>().await?;
                        inlet.send::<WithdrawReview>(&status).await?;
                    }
                    WithdrawReview::LOGICAL_LABEL => {
                        next.send::<WithdrawReview>(&status).await?;
                    }
                    SecurityReviewFinished::LOGICAL_LABEL => {
                        next.recv::<SecurityReviewFinished>().await?;
                        break;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected closing security review {label}"
                        )));
                    }
                }
            }
            Ok::<(), ShellError>(())
        };
        let inlet = pool.recv::<Loan<FILE>>().await?;
        async {
            let mut request = vec![0; GUEST_MEMORY_BYTES];
            let mut result = vec![0; GUEST_MEMORY_BYTES];
            let mut order = vec![0; GUEST_MEMORY_BYTES];
            let file = ChoreoFsFile::new(files::DB[0], inlet)
                .write_as::<Submit>(&mut request)
                .read_as::<ResultBytes>(&mut result)
                .file(files::DB[1])?
                .file(files::DB[2])?
                .read_as::<MigrationOrder>(&mut order);
            let mounts = ChoreoFsFiles::new(vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&wash, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run_with_read_interrupt(db_read).await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut inlet = file.into_endpoint();
            inlet.send::<StopMigrationOrders>(&status).await?;
            inlet.send::<FileExit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            loop {
                let order = inlet.offer().await?;
                match order.label() {
                    MigrationOrder::LOGICAL_LABEL => {
                        order.recv::<MigrationOrder>().await?;
                    }
                    MigrationOrdersClosed::LOGICAL_LABEL => {
                        order.recv::<MigrationOrdersClosed>().await?;
                        inlet.recv::<MigrationReaderStopped>().await?;
                        inlet.send::<MigrationFileClosed>(&status).await?;
                        break;
                    }
                    MigrationReaderStopped::LOGICAL_LABEL => {
                        order.recv::<MigrationReaderStopped>().await?;
                        inlet.send::<MigrationFileClosed>(&status).await?;
                        inlet.recv::<MigrationOrdersClosed>().await?;
                        break;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected migration order after DB guest exit {label}"
                        )));
                    }
                }
            }
            Ok::<(), ShellError>(())
        };
        async {
            pool.send::<StagingLoan>(stage).await?;
            Ok::<(), ShellError>(())
        };
        let mut stage = db.recv::<StagingLoan>().await?;
        async {
            loop {
                let next = db.offer().await?;
                if next.label() == Exit::LOGICAL_LABEL {
                    let status = next.recv::<Exit>().await?;
                    db.send::<MigrationReport>(&&[][..]).await?;
                    db.send::<Exit>(&status).await?;
                    db.send::<MigrationFileClosed>(&status).await?;
                    break;
                }
                if next.label() == MigrationDeferred::LOGICAL_LABEL {
                    let bytes = next.recv::<MigrationDeferred>().await?.to_vec();
                    db.send::<ResultBytes>(&bytes.as_slice()).await?;
                    db.send::<MigrationReport>(&bytes.as_slice()).await?;
                    continue;
                }
                let arguments = Arguments::<MIGRATION>::from_bytes(
                    next.recv::<MigrationApproved>().await?.as_bytes(),
                )?;
                let mut build = db.recv::<BuildLoan>().await?;
                build.send::<UseBuild>(&arguments).await?;
                db.send::<UseStaging>(&arguments).await?;
                let bytes = db.recv::<MigrationEffect>().await?.to_vec();
                db.send::<BuildLoan>(build).await?;
                db.send::<ResultBytes>(&bytes.as_slice()).await?;
                db.send::<MigrationReport>(&bytes.as_slice()).await?;
            }
            Ok::<(), ShellError>(())
        };
        async {
            let next = traffic.offer().await?;
            let end = match next.label() {
                FirstSlotRequest::LOGICAL_LABEL => {
                    let args =
                        Arguments::from_bytes(next.recv::<FirstSlotRequest>().await?.as_bytes())?;
                    traffic.send::<Loan<FIRST_SLOT>>(first_slot).await?;
                    traffic.send::<FirstSlotSample>(&args).await?;
                    let next = traffic.offer().await?;
                    match next.label() {
                        SecondSlotRequest::LOGICAL_LABEL => {
                            let args = Arguments::from_bytes(
                                next.recv::<SecondSlotRequest>().await?.as_bytes(),
                            )?;
                            traffic.send::<Loan<SECOND_SLOT>>(second_slot).await?;
                            async {
                                let [mut a, mut b] = traffic.par()?;
                                async {
                                    a.send::<FirstShare66>(&args).await?;
                                };
                                async {
                                    b.send::<SecondShare66>(&args).await?;
                                };
                                Ok::<(), ShellError>(())
                            }
                            .await?;
                            let next = traffic.offer().await?;
                            if next.label() == ThirdSlotRequest::LOGICAL_LABEL {
                                next.recv::<ThirdSlotRequest>().await?;
                                traffic.send::<Loan<THIRD_SLOT>>(third_slot).await?;
                                traffic.recv::<DrainBlue>().await?;
                                traffic.send::<Loan<PROD_BLUE>>(blue).await?;
                                let sample =
                                    crate::imp::json::decode(traffic.recv::<BlueRelease>().await?)?;
                                let _blue = traffic.recv::<Loan<PROD_BLUE>>().await?;
                                let _third = traffic.recv::<Loan<THIRD_SLOT>>().await?;
                                let _second = traffic.recv::<Loan<SECOND_SLOT>>().await?;
                                let _first = traffic.recv::<Loan<FIRST_SLOT>>().await?;
                                let report = crate::imp::json::encode(&json!({
                                    "success": true, "status": "cutover_resources_returned", "sample": sample
                                }))?;
                                async {
                                    let [mut release, mut master_file, mut master] =
                                        traffic.par()?;
                                    let receipt = ReviewReply::from_bytes(&report)?;
                                    async {
                                        release.send::<CutoverReceipt>(&receipt).await?;
                                    };
                                    async {
                                        master_file
                                            .send::<ReleaseReport>(&report.as_slice())
                                            .await?;
                                    };
                                    async {
                                        master
                                            .send::<PublicationReceipt>(&report.as_slice())
                                            .await?;
                                    };
                                    Ok::<(), ShellError>(())
                                }
                                .await?;
                                traffic.recv::<TrafficClosed>().await?;
                                return Ok::<(), ShellError>(());
                            } else {
                                let _second = next.recv::<Loan<SECOND_SLOT>>().await?;
                                let _first = traffic.recv::<Loan<FIRST_SLOT>>().await?;
                            }
                        }
                        label if label == <Loan<FIRST_SLOT>>::LOGICAL_LABEL => {
                            let _first = next.recv::<Loan<FIRST_SLOT>>().await?;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected slot request {label}"
                            )));
                        }
                    }
                    traffic.offer().await?
                }
                TrafficClosed::LOGICAL_LABEL => next,
                label => {
                    return Err(ShellError::message(format!(
                        "unexpected traffic pool operation {label}"
                    )));
                }
            };
            let report = match end.label() {
                CanaryRollback::LOGICAL_LABEL => {
                    let cause = crate::imp::json::decode(end.recv::<CanaryRollback>().await?)?;
                    crate::imp::json::encode(&json!({
                        "success": false, "status": "canary_resources_returned", "cause": cause
                    }))?
                }
                TrafficClosed::LOGICAL_LABEL => {
                    end.recv::<TrafficClosed>().await?;
                    Vec::new()
                }
                label => {
                    return Err(ShellError::message(format!(
                        "unexpected traffic outcome {label}"
                    )));
                }
            };
            let [mut master_file, mut master] = traffic.par()?;
            async {
                master_file
                    .send::<ReleaseReport>(&report.as_slice())
                    .await?;
            };
            async {
                master
                    .send::<PublicationReceipt>(&report.as_slice())
                    .await?;
            };
            Ok::<(), ShellError>(())
        };
        async {
            let mut green_sample = serde_json::Value::Null;
            let mut green_deployment = serde_json::Value::Null;
            loop {
                let next = green.offer().await?;
                match next.label() {
                    GreenDeployment::LOGICAL_LABEL => {
                        let deploy = effects.apply(next.recv::<GreenDeployment>().await?);
                        green.send::<GreenChecks>(&()).await?;
                        let checks =
                            crate::imp::json::decode(green.recv::<GreenAssessment>().await?)?;
                        let result = if checks["success"] == true {
                            let result = deploy.await?;
                            if result["success"] == true {
                                green_deployment = result.clone();
                            }
                            result
                        } else {
                            checks
                        };
                        let bytes = crate::imp::json::encode(&result)?;
                        green.send::<GreenResult>(&bytes.as_slice()).await?;
                    }
                    GreenSmoke::LOGICAL_LABEL => {
                        let request = next.recv::<GreenSmoke>().await?;
                        let result =
                            if let Some(receipt) = green_deployment["data"]["receipt"].as_u64() {
                                let sample = effects.apply(request).await?;
                                if sample["data"]["deployment"].as_u64() != Some(receipt)
                                    || sample["data"]["artifacts"]
                                        != green_deployment["data"]["artifacts"]
                                {
                                    return Err(ShellError::message(
                                        "green smoke result differs from its deployment",
                                    ));
                                }
                                sample
                            } else {
                                json!({"success":false, "error":"no green deployment to test"})
                            };
                        green_sample = result;
                        let bytes = crate::imp::json::encode(&green_sample)?;
                        green.send::<StagingSample>(&bytes.as_slice()).await?;
                    }
                    Canary33::LOGICAL_LABEL => {
                        let admitted = ResourceReceipt::retain(next.recv::<Canary33>().await?);
                        let args = Arguments::from_bytes(admitted.as_bytes())?;
                        green.send::<FirstSlotRequest>(&args).await?;
                        let mut slot = green.recv::<Loan<FIRST_SLOT>>().await?;
                        let request = slot.recv::<FirstSlotSample>().await?;
                        let result = if green_sample["success"] == true
                            && green_sample["data"]["deployment"]
                                == green_deployment["data"]["receipt"]
                        {
                            let sample =
                                effects.apply_resources([admitted, request.into()]).await?;
                            if sample["data"]["deployment"] != green_deployment["data"]["receipt"]
                                || sample["data"]["artifacts"]
                                    != green_deployment["data"]["artifacts"]
                            {
                                return Err(ShellError::message(
                                    "canary sample refers to another deployment",
                                ));
                            }
                            sample
                        } else {
                            json!({"success":false,"error":"current green deployment has no passing smoke sample"})
                        };
                        let bytes = crate::imp::json::encode(&result)?;
                        if result["success"] == true {
                            green.send::<StagingSample>(&bytes.as_slice()).await?;
                            let next = green.offer().await?;
                            match next.label() {
                                GreenClosed::LOGICAL_LABEL => {
                                    next.recv::<GreenClosed>().await?;
                                    green.send::<Loan<FIRST_SLOT>>(slot).await?;
                                }
                                Canary66::LOGICAL_LABEL => {
                                    let admitted =
                                        ResourceReceipt::retain(next.recv::<Canary66>().await?);
                                    let args = Arguments::from_bytes(admitted.as_bytes())?;
                                    green.send::<SecondSlotRequest>(&args).await?;
                                    let mut second = green.recv::<Loan<SECOND_SLOT>>().await?;
                                    let (first_request, second_request) = async {
                                        async { slot.recv::<FirstShare66>().await };
                                        async { second.recv::<SecondShare66>().await };
                                    }
                                    .await?;
                                    let sample = effects
                                        .apply_resources([
                                            admitted,
                                            first_request.into(),
                                            second_request.into(),
                                        ])
                                        .await?;
                                    if sample["data"]["deployment"] != result["data"]["deployment"]
                                        || sample["data"]["artifacts"]
                                            != result["data"]["artifacts"]
                                    {
                                        return Err(ShellError::message(
                                            "canary samples refer to different deployments",
                                        ));
                                    }
                                    let bytes = crate::imp::json::encode(&sample)?;
                                    if sample["success"] == true {
                                        green.send::<StagingSample>(&bytes.as_slice()).await?;
                                        let next = green.offer().await?;
                                        if next.label() == Cutover::LOGICAL_LABEL {
                                            next.recv::<Cutover>().await?;
                                            green.send::<ThirdSlotRequest>(&()).await?;
                                            let mut third =
                                                green.recv::<Loan<THIRD_SLOT>>().await?;
                                            third.send::<DrainBlue>(&()).await?;
                                            let mut blue = green.recv::<Loan<PROD_BLUE>>().await?;
                                            blue.send::<BlueRelease>(&ReviewReply::from_bytes(
                                                &bytes,
                                            )?)
                                            .await?;
                                            green.send::<Loan<PROD_BLUE>>(blue).await?;
                                            green.send::<Loan<THIRD_SLOT>>(third).await?;
                                            green.send::<Loan<SECOND_SLOT>>(second).await?;
                                            green.send::<Loan<FIRST_SLOT>>(slot).await?;
                                            green.recv::<GreenClosed>().await?;
                                        } else {
                                            next.recv::<GreenClosed>().await?;
                                            green.send::<Loan<SECOND_SLOT>>(second).await?;
                                            green.send::<Loan<FIRST_SLOT>>(slot).await?;
                                        }
                                    } else {
                                        green.send::<Loan<SECOND_SLOT>>(second).await?;
                                        green.send::<Loan<FIRST_SLOT>>(slot).await?;
                                        green.send::<StagingSample>(&bytes.as_slice()).await?;
                                        green
                                            .send::<CanaryRollback>(&ReviewReply::from_bytes(
                                                &bytes,
                                            )?)
                                            .await?;
                                        green.recv::<GreenClosed>().await?;
                                        return Ok::<(), ShellError>(());
                                    }
                                }
                                label => {
                                    return Err(ShellError::message(format!(
                                        "unexpected rollout operation {label}"
                                    )));
                                }
                            }
                        } else {
                            green.send::<Loan<FIRST_SLOT>>(slot).await?;
                            green.send::<StagingSample>(&bytes.as_slice()).await?;
                            green
                                .send::<CanaryRollback>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            green.recv::<GreenClosed>().await?;
                            return Ok::<(), ShellError>(());
                        }
                        break;
                    }
                    GreenClosed::LOGICAL_LABEL => {
                        next.recv::<GreenClosed>().await?;
                        break;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected green operation {label}"
                        )));
                    }
                }
            }
            green.send::<TrafficClosed>(&()).await?;
            Ok::<(), ShellError>(())
        };
        async {
            let mut migration = serde_json::Value::Null;
            let mut staging_sample = serde_json::Value::Null;
            let mut deployed_receipt = None;
            for _ in 0..3 {
                loop {
                    let next = stage.offer().await?;
                    match next.label() {
                        UseBuild::LOGICAL_LABEL => {
                            let build = ResourceReceipt::retain(next.recv::<UseBuild>().await?);
                            let args = crate::imp::json::decode(build.as_bytes())?;
                            let staging = stage.recv::<UseStaging>().await?;
                            let result = effects.apply_resources([build, staging.into()]).await?;
                            let bytes = crate::imp::json::encode(&result)?;
                            if args["migration_type"] == "test_migration" {
                                migration = result;
                            }
                            stage.send::<MigrationEffect>(&bytes.as_slice()).await?;
                        }
                        RequestQa::LOGICAL_LABEL => {
                            let bytes = next.recv::<RequestQa>().await?.to_vec();
                            let request = crate::imp::json::decode(&bytes)?;
                            if migration["success"] == true && request == migration {
                                stage
                                    .send::<QaOrder>(&ReviewReply::from_bytes(&bytes)?)
                                    .await?;
                                stage.send::<QaDispatchReceipt>(&bytes.as_slice()).await?;
                            } else {
                                let refused = crate::imp::json::encode(
                                    &json!({"success":false,"error":"test request requires the current successful test migration"}),
                                )?;
                                stage.send::<QaDispatchReceipt>(&refused.as_slice()).await?;
                            }
                        }
                        QaOrdersClosed::LOGICAL_LABEL => {
                            let status = next.recv::<QaOrdersClosed>().await?;
                            stage.send::<QaOrdersClosed>(&status).await?;
                            break;
                        }
                        StageDeployment::LOGICAL_LABEL => {
                            let deployment = effects.apply(next.recv::<StageDeployment>().await?);
                            stage.send::<StageImages>(&()).await?;
                            let verdict = stage.offer().await?;
                            let result = if verdict.label() == StageApproved::LOGICAL_LABEL {
                                let assessment = crate::imp::json::decode(
                                    verdict.recv::<StageApproved>().await?,
                                )?;
                                if migration["success"] == true
                                    && assessment["test_request"] == migration
                                {
                                    let result = deployment.await?;
                                    if result["success"] == true {
                                        deployed_receipt =
                                            Some(result["data"]["receipt"].as_u64().ok_or_else(
                                                || {
                                                    ShellError::message(
                                                        "missing staging deployment receipt",
                                                    )
                                                },
                                            )?);
                                    }
                                    result
                                } else {
                                    json!({"success":false, "error":"test migration has not passed","migration":migration})
                                }
                            } else {
                                let reasons =
                                    crate::imp::json::decode(verdict.recv::<StageDenied>().await?)?;
                                json!({"success":false,"error":"release candidate has not passed its checks","assessment":reasons})
                            };
                            let bytes = crate::imp::json::encode(&result)?;
                            stage.send::<StageResult>(&bytes.as_slice()).await?;
                        }
                        GreenChecks::LOGICAL_LABEL => {
                            next.recv::<GreenChecks>().await?;
                            stage.send::<StageImages>(&()).await?;
                            let verdict = stage.offer().await?;
                            let assessment = if verdict.label() == StageApproved::LOGICAL_LABEL {
                                crate::imp::json::decode(verdict.recv::<StageApproved>().await?)?
                            } else {
                                crate::imp::json::decode(verdict.recv::<StageDenied>().await?)?
                            };
                            let ready = assessment["success"] == true
                                && migration["success"] == true
                                && assessment["test_request"] == migration
                                && staging_sample["success"] == true
                                && deployed_receipt.is_some()
                                && staging_sample["data"]["deployment"].as_u64()
                                    == deployed_receipt
                                && staging_sample["data"]["artifacts"]
                                    == assessment["workspace"]["checkout"]["data"]["artifacts"];
                            let checks = json!({"success":ready,"assessment":assessment,"migration":migration,"staging_smoke":staging_sample});
                            let bytes = crate::imp::json::encode(&checks)?;
                            stage.send::<GreenAssessment>(&bytes.as_slice()).await?;
                            let result = stage.recv::<GreenResult>().await?.to_vec();
                            stage.send::<StageResult>(&result.as_slice()).await?;
                        }
                        StagingSmoke::LOGICAL_LABEL => {
                            let request = next.recv::<StagingSmoke>().await?;
                            let result = if let Some(receipt) = deployed_receipt {
                                let sample = effects.apply(request).await?;
                                if sample["data"]["deployment"].as_u64() != Some(receipt) {
                                    return Err(ShellError::message(
                                        "smoke result refers to another staging deployment",
                                    ));
                                }
                                sample
                            } else {
                                json!({"success":false,"error":"no staging deployment to test"})
                            };
                            let bytes = crate::imp::json::encode(&result)?;
                            staging_sample = result;
                            stage.send::<StagingSample>(&bytes.as_slice()).await?;
                        }
                        StageClosed::LOGICAL_LABEL => {
                            let status = next.recv::<StageClosed>().await?;
                            stage.send::<StageClosed>(&status).await?;
                            break;
                        }
                        Exit::LOGICAL_LABEL => {
                            next.recv::<Exit>().await?;
                            break;
                        }
                        label => {
                            return Err(ShellError::message(format!(
                                "unexpected staging operation {label}"
                            )));
                        }
                    }
                }
            }
            Ok::<(), ShellError>(())
        };
        Ok::<(), ShellError>(())
    };
    let result = hibana_runtime::race(trial, io.run(bus)).await;
    bus.checkpoint(SESSION, tap.checkpoint());
    io.finish(bus, result, Some("16H pipeline")).await
}

#[cfg(test)]
mod tests;
