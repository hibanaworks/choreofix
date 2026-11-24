use super::*;
use crate::pipeline::{
    arguments::{ARTIFACT_PUBLICATION, COMPILE},
    global::{
        BACKEND_DEV, BACKEND_FILE, Compile, Compiled, FRONTEND_DEV, FRONTEND_FILE, Publish,
        Published, ReadBuild, RegisterArtifact, RegistryIntent, publication,
    },
};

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
            publication::<FIRST, FIRST_FILE>(),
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
            g::send::<REVIEW_DATA, REGISTRY_OWNER, Loan<REVIEW_FILE>>(),
        ),
        g::seq(publish, g::par(compile, registry_inspection())),
    );
    let session = SessionId::new(SESSION);
    let (bus, _, _) = Bus::open(
        [],
        [BUILD_SERVER, ARTIFACT_STORE, REVIEW_FILE, MASTER_FILE].map(|role| (session, role)),
    );
    let mut slab = vec![0; 128 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    let mut pool = rv.enter(session, &project::<POOL>(&source))?;
    let mut registry = rv.enter(session, &project::<REGISTRY_OWNER>(&source))?;
    let workspace = rv.enter(session, &project::<BUILD_SERVER>(&source))?;
    let store = rv.enter(session, &project::<ARTIFACT_STORE>(&source))?;
    let mut first = rv.enter(session, &project::<FIRST>(&source))?;
    let mut first_file = rv.enter(session, &project::<FIRST_FILE>(&source))?;
    let mut second = rv.enter(session, &project::<SECOND>(&source))?;
    let mut second_file = rv.enter(session, &project::<SECOND_FILE>(&source))?;
    let security = rv.enter(session, &project::<SECURITY>(&source))?;
    let mut data = rv.enter(session, &project::<REVIEW_DATA>(&source))?;
    let file = rv.enter(session, &project::<REVIEW_FILE>(&source))?;
    let mut master = rv.enter(session, &project::<MASTER_VM>(&source))?;
    let mut master_data = rv.enter(session, &project::<MASTER_DATA>(&source))?;
    let master_file = rv.enter(session, &project::<MASTER_FILE>(&source))?;
    master_data.send::<Loan<MASTER_FILE>>(master_file).await?;
    let mut report_file = master.recv::<Loan<MASTER_FILE>>().await?;
    data.send::<Loan<REVIEW_FILE>>(file).await?;
    let mut review_file = registry.recv::<Loan<REVIEW_FILE>>().await?;

    pool.send::<BuildLoan>(workspace).await?;
    let mut workspace = first.recv::<BuildLoan>().await?;
    first_file
        .send::<Publish<FIRST>>(&Arguments::from_bytes(artifact)?)
        .await?;
    let admitted =
        Arguments::<FIRST>::from_bytes(first.recv::<Publish<FIRST>>().await?.as_bytes())?;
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
        .apply_pair(build_request, publication_request)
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
        async { security_reviewer(security, &effects).await };
        async {
            let mut store = store;
            loop {
                let next = registry.offer().await?;
                if next.label() == <Exit as g::Message>::LOGICAL_LABEL {
                    assert_eq!(next.recv::<Exit>().await?, 0);
                    break;
                }
                next.send::<RegistryLoan>(store).await?;
                store = registry.recv::<RegistryLoan>().await?;
            }
            Ok::<(), ShellError>(())
        };
        let pull = Arguments::<SECURITY_WORKSPACE>::from_bytes(br#"{"target":"security_scan"}"#)?;
        review_file.send::<Pull>(&pull).await?;
        let pulled = crate::imp::json::decode(review_file.recv::<Pulled>().await?)?;
        assert_eq!(
            crate::imp::json::decode(report_file.recv::<RegistryReport>().await?)?,
            pulled
        );
        assert_eq!(pulled["agent"], "SECURITY_REVIEWER");
        assert_eq!(pulled["tool"], "pull_artifacts");
        assert_eq!(pulled["arguments"]["target"], "security_scan");
        review_file
            .send::<Scan>(&Arguments::from_bytes(inspected_component)?)
            .await?;
        let scanned = crate::imp::json::decode(review_file.recv::<Scanned>().await?)?;
        assert_eq!(
            crate::imp::json::decode(report_file.recv::<RegistryReport>().await?)?,
            scanned
        );
        assert_eq!(scanned["agent"], "SECURITY_REVIEWER");
        assert_eq!(scanned["tool"], "run_security_scan");
        assert_eq!(
            scanned["arguments"],
            crate::imp::json::decode(inspected_component)?
        );
        review_file.send::<Exit>(&0).await?;
        assert!(report_file.recv::<RegistryReport>().await?.is_empty());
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
