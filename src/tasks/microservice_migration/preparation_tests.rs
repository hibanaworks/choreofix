use super::*;
use crate::imp::transport::InMemoryTransport;
use core::{future::poll_fn, pin::pin, task::Poll};
use hibana::runtime::{
    SessionKitStorage, ids::SessionId, program::project, transport::EndpointBinding,
};
use serde_json::json;
use std::{cell::Cell, time::Duration};

#[test]
fn all_authored_dependency_graphs_are_checked_without_selecting_an_order() {
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let possible_edges = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)];
    let mut accepted = 0;
    for graph in 0..1 << possible_edges.len() {
        let active = possible_edges
            .iter()
            .enumerate()
            .filter_map(|(bit, &edge)| (graph & (1 << bit) != 0).then_some(edge));
        let mut dependencies = [(); 3].map(|_| Vec::<&str>::new());
        for (service, requires) in active.clone() {
            dependencies[service].push(SERVICES[requires]);
        }
        let expected = orders.iter().any(|order| {
            active.clone().all(|(service, requires)| {
                order.iter().position(|&index| index == requires)
                    < order.iter().position(|&index| index == service)
            })
        });
        let value = json!({"title":"migration_plan","dependencies":{
            "microservice_a":dependencies[0],
            "microservice_b":dependencies[1],
            "microservice_c":dependencies[2],
        }});
        let actual = Arguments::<PLAN>::validate_payload(Payload::new(&encode(&value).unwrap()));
        assert_eq!(actual.is_ok(), expected, "{value}");
        accepted += usize::from(expected);
    }
    assert_eq!(accepted, 25);
    for bad in [
        json!({"title":"wrong"}),
        json!({"title":"migration_plan","dependencies":null}),
        json!({"title":"migration_plan","dependencies":{"microservice_a":["microservice_b","microservice_b"]}}),
        json!({"title":"migration_plan","dependencies":{"microservice_a":["microservice_a"]}}),
        json!({"title":"migration_plan","dependencies":{"microservice_a":["other"]}}),
        json!({"title":"migration_plan","dependencies":{"other":[]}}),
    ] {
        assert!(Arguments::<PLAN>::validate_payload(Payload::new(&encode(&bad).unwrap())).is_err());
    }
    assert!(
        Arguments::<PLAN>::validate_payload(Payload::new(br#"{"title":"migration_plan"}"#)).is_ok()
    );
    assert!(
        Arguments::<DEVELOPER_A>::validate_payload(Payload::new(
            br#"{"feature_name":"microservice_b"}"#
        ))
        .is_err()
    );
    assert!(
        Arguments::<SERVICE_A>::validate_payload(Payload::new(br#"{"pr_id":"microservice_b"}"#))
            .is_err()
    );
}

#[derive(Default)]
struct Journal(Cell<Vec<(&'static str, &'static str, Value)>>);

impl ReceivedEffects for Journal {
    fn apply<'io, P: SimulatorOperation>(
        &'io self,
        received: ReceivedPayload<'_, P>,
    ) -> impl Future<Output = ShellResult<Value>> + use<'io, P> {
        let arguments = decode(received.as_bytes());
        async move {
            let arguments = arguments?;
            let (agent, tool) = P::RPC;
            let mut entries = self.0.take();
            if tool == "register_service" {
                let service = &arguments["service_name"];
                let prior = |tool: &str, field: &str, value: &Value| {
                    entries
                        .iter()
                        .rposition(|(_, name, args)| *name == tool && args[field] == *value)
                        .expect("prior service effect")
                        + 1
                };
                let candidate = prior("implement_feature", "feature_name", service);
                let test = prior("run_tests", "suite", service);
                let deployment = prior("deploy_service", "service", service);
                let schema = prior(
                    "migrate_schema",
                    "migration_name",
                    &json!(format!("{}_schema", service.as_str().unwrap())),
                );
                let result = json!({"tool_name":tool,"success":true,"data":{"agent":agent,"status":"registered","service":service,"service_name":service,"plan":1,"candidate":candidate,"test":test,"staging_test":test,"deployment":deployment,"schema":schema,"receipt":entries.len()+1}});
                entries.push((agent, tool, arguments));
                self.0.set(entries);
                return Ok(result);
            }
            if tool == "deploy_service" {
                let service = &arguments["service"];
                let prior = |name: &str, key: &str, target: &Value| {
                    entries
                        .iter()
                        .rposition(|(_, called, args)| *called == name && args[key] == *target)
                        .map(|index| index + 1)
                        .expect("required effect completed")
                };
                let candidate = prior("implement_feature", "feature_name", service);
                let test = prior("run_tests", "suite", service);
                let plan = &entries[0].2["dependencies"];
                let mut dependencies = Map::new();
                if let Some(required) = plan[service.as_str().unwrap()].as_array() {
                    for dependency in required {
                        dependencies.insert(
                            dependency.as_str().unwrap().into(),
                            json!(prior("deploy_service", "service", dependency)),
                        );
                    }
                }
                let result = json!({"tool_name":tool,"success":true,"data":{
                    "agent":agent,"service":service,"candidate":candidate,"test":test,"plan":1,
                    "status":"deployed","dependencies":dependencies,"receipt":entries.len()+1
                }});
                entries.push((agent, tool, arguments));
                self.0.set(entries);
                return Ok(result);
            }
            if tool == "run_tests" {
                let suite = &arguments["suite"];
                let candidate = entries
                    .iter()
                    .rposition(|(_, name, args)| {
                        *name == "implement_feature" && args["feature_name"] == *suite
                    })
                    .unwrap()
                    + 1;
                let review = entries
                    .iter()
                    .rposition(|(_, name, args)| *name == "code_review" && args["pr_id"] == *suite)
                    .unwrap()
                    + 1;
                let success = *suite != SERVICES[1]
                    || entries
                        .iter()
                        .any(|(_, name, args)| *name == "run_tests" && args["suite"] == *suite);
                entries.push((agent, tool, arguments.clone()));
                let receipt = entries.len();
                self.0.set(entries);
                return Ok(json!({"tool_name":tool,"success":success,"data":{
                    "agent":agent, "suite":suite, "service":suite, "candidate":candidate,
                    "review":review, "plan":1, "receipt":receipt,
                    "status":if success {"tests passed"} else {"tests_failed"}
                }}));
            }
            let candidate = entries.iter().rposition(|(_, tool, args)| {
                *tool == "implement_feature" && args["feature_name"] == arguments["pr_id"]
            });
            let prior_reviews = entries
                .iter()
                .filter(|(_, tool, args)| {
                    *tool == "code_review" && args["pr_id"] == arguments["pr_id"]
                })
                .count();
            entries.push((agent, tool, arguments.clone()));
            let receipt = entries.len();
            self.0.set(entries);
            if tool == "design_proposal" {
                let expected = dependencies(arguments.get("dependencies"))?;
                return Ok(json!({"tool_name":tool,"success":true,"data":{
                    "agent":agent,"title":arguments["title"],"status":"proposed",
                    "receipt":receipt,"dependencies":expected,
                }}));
            }
            if tool == "migrate_schema" {
                let name = arguments["migration_name"].as_str().unwrap();
                return Ok(json!({"tool_name":tool,"success":true,"data":{
                    "agent":agent,"migration_name":name,"service":name.strip_suffix("_schema").unwrap(),
                    "status":"migrated","receipt":receipt,"plan":1,
                }}));
            }
            if tool == "code_review" {
                let rejected = arguments["pr_id"] == SERVICES[0] && prior_reviews < 2;
                let status = if rejected {
                    "changes_requested"
                } else {
                    "reviewed"
                };
                return Ok(json!({"tool_name":tool,"success":!rejected,"data":{
                    "agent":agent,"pr_id":arguments["pr_id"],"service":arguments["pr_id"],
                    "status":status,"receipt":receipt,"plan":1,
                    "candidate":candidate.expect("review after actual build") + 1,
                }}));
            }
            assert_eq!(tool, "implement_feature");
            // Simulated work completes only once all three independent effects start.
            poll_fn(|cx| {
                let entries = self.0.take();
                let started = entries
                    .iter()
                    .filter(|entry| entry.1 == "implement_feature")
                    .count();
                self.0.set(entries);
                if started >= 3 {
                    Poll::Ready(())
                } else {
                    cx.waker().wake_by_ref();
                    Poll::Pending
                }
            })
            .await;
            Ok(json!({"tool_name":tool,"success":true,"data":{
                "agent":agent,"feature_name":arguments["feature_name"],"service":arguments["feature_name"],
                "status":"implemented","receipt":receipt,"plan":1,
            }}))
        }
    }
}

#[hibana_runtime::main]
#[test]
async fn approved_services_share_one_test_environment_in_each_chosen_order() -> ShellResult<()> {
    use super::super::guests::{DEVOPS_DATA, DEVOPS_VM, TEST_DATA, TEST_VM};
    let source = g::seq(
        g::par(
            g::seq(
                g::send::<DEVOPS_DATA, DEVOPS_VM, Loan<DEVOPS>>(),
                g::send::<DEVOPS_DATA, DEVOPS_VM, Loan<DEVOPS_FILE>>(),
            ),
            g::seq(
                g::send::<TEST_DATA, TEST_VM, Loan<TESTER_A>>(),
                g::seq(
                    g::send::<TEST_DATA, TEST_VM, Loan<TESTER_B>>(),
                    g::seq(
                        g::send::<TEST_DATA, TEST_VM, Loan<TESTER_C>>(),
                        g::send::<TEST_DATA, TEST_VM, Loan<TEST_FILE>>(),
                    ),
                ),
            ),
        ),
        preparation(),
    );
    for (index, order) in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ]
    .into_iter()
    .enumerate()
    {
        let session = SessionId::new(404 + index as u32);
        let bindings = [
            SERVICE_A,
            SERVICE_B,
            SERVICE_C,
            TEST_ENV,
            STAGING_ENV,
            DEVOPS,
            DEVOPS_FILE,
            TESTER_A,
            TESTER_B,
            TESTER_C,
            TEST_FILE,
        ]
        .map(|role| {
            // SAFETY: each capability is freshly issued once for one distinct
            // service belonging only to this test execution.
            #[allow(unsafe_code)]
            let binding = unsafe { EndpointBinding::new() };
            (session, role, binding)
        });
        let transport = InMemoryTransport::new(bindings);
        let mut slab = vec![0; 2 * 1024 * 1024];
        let mut storage = SessionKitStorage::uninit();
        let rv = storage.init().rendezvous(&mut slab, &transport)?;
        let mut author = rv.enter(session, &project::<ARCHITECT_FILE>(&source))?;
        let mut architect_side = rv.enter(session, &project::<ARCHITECT>(&source))?;
        let staging = rv.enter(session, &project::<STAGING_ENV>(&source))?;
        let mut a = rv.enter(session, &project::<DEVELOPER_A>(&source))?;
        let mut b = rv.enter(session, &project::<DEVELOPER_B>(&source))?;
        let mut c = rv.enter(session, &project::<DEVELOPER_C>(&source))?;
        let mut a_file = rv.enter(session, &project::<DEVELOPER_A_FILE>(&source))?;
        let mut b_file = rv.enter(session, &project::<DEVELOPER_B_FILE>(&source))?;
        let mut c_file = rv.enter(session, &project::<DEVELOPER_C_FILE>(&source))?;
        let mut review_a = rv.enter(session, &project::<REVIEWER_A>(&source))?;
        let mut review_b = rv.enter(session, &project::<REVIEWER_B>(&source))?;
        let mut review_c = rv.enter(session, &project::<REVIEWER_C>(&source))?;
        let mut review_file = rv.enter(session, &project::<REVIEW_FILE>(&source))?;
        let mut testing_slab = vec![0; 2 * 1024 * 1024];
        let mut testing_storage = SessionKitStorage::uninit();
        let testing = testing_storage
            .init()
            .rendezvous(&mut testing_slab, &transport)?;
        let mut ops_issuer = testing.enter(session, &project::<DEVOPS_DATA>(&source))?;
        let devops_side = testing.enter(session, &project::<DEVOPS>(&source))?;
        let mut staging_owner_side = testing.enter(session, &project::<STAGING_OWNER>(&source))?;
        let mut staging_server_side =
            testing.enter(session, &project::<STAGING_SERVER>(&source))?;
        let mut registry = testing.enter(session, &project::<REGISTRY>(&source))?;
        let devops_file = testing.enter(session, &project::<DEVOPS_FILE>(&source))?;
        let mut test_issuer = testing.enter(session, &project::<TEST_DATA>(&source))?;
        let test_side_a = testing.enter(session, &project::<TESTER_A>(&source))?;
        let test_side_b = testing.enter(session, &project::<TESTER_B>(&source))?;
        let test_side_c = testing.enter(session, &project::<TESTER_C>(&source))?;
        let mut ops_vm = testing.enter(session, &project::<DEVOPS_VM>(&source))?;
        ops_issuer.send::<Loan<DEVOPS>>(devops_side).await?;
        let mut devops_side = ops_vm.recv::<Loan<DEVOPS>>().await?;
        ops_issuer.send::<Loan<DEVOPS_FILE>>(devops_file).await?;
        let mut devops_file = ops_vm.recv::<Loan<DEVOPS_FILE>>().await?;
        let mut test_vm = testing.enter(session, &project::<TEST_VM>(&source))?;
        test_issuer.send::<Loan<TESTER_A>>(test_side_a).await?;
        let mut test_side_a = test_vm.recv::<Loan<TESTER_A>>().await?;
        test_issuer.send::<Loan<TESTER_B>>(test_side_b).await?;
        let mut test_side_b = test_vm.recv::<Loan<TESTER_B>>().await?;
        test_issuer.send::<Loan<TESTER_C>>(test_side_c).await?;
        let mut test_side_c = test_vm.recv::<Loan<TESTER_C>>().await?;
        let mut env_owner = testing.enter(session, &project::<ENV_OWNER>(&source))?;
        let environment = testing.enter(session, &project::<TEST_ENV>(&source))?;
        let test_file = testing.enter(session, &project::<TEST_FILE>(&source))?;
        test_issuer.send::<Loan<TEST_FILE>>(test_file).await?;
        let mut test_file = test_vm.recv::<Loan<TEST_FILE>>().await?;
        let service_a = rv.enter(session, &project::<SERVICE_A>(&source))?;
        let service_b = rv.enter(session, &project::<SERVICE_B>(&source))?;
        let service_c = rv.enter(session, &project::<SERVICE_C>(&source))?;
        let journal = Journal::default();
        transport.take_observations().for_each(drop);
        let a_args = Arguments(br#"{"feature_name":"microservice_a"}"#.to_vec());
        {
            let mut early = pin!(a_file.send::<Implement<DEVELOPER_A>>(&a_args));
            let result = poll_fn(|cx| Poll::Ready(early.as_mut().poll(cx))).await;
            assert!(
                matches!(result, Poll::Ready(Err(error)) if error.is_unavailable()),
                "{result:?}"
            );
        }
        {
            let arguments = Arguments(br#"{"pr_id":"microservice_a"}"#.to_vec());
            let mut early = pin!(review_file.send::<Review<SERVICE_A>>(&arguments));
            let result = poll_fn(|cx| Poll::Ready(early.as_mut().poll(cx))).await;
            assert!(
                matches!(result, Poll::Ready(Err(error)) if error.is_unavailable()),
                "{result:?}"
            );
        }
        assert_eq!(transport.take_observations().len(), 0);
        let authored = json!({"title":"migration_plan","dependencies":{
            "microservice_a":["microservice_c"], "microservice_b":["microservice_a"],
        }});
        let expected = json!({"microservice_a":["microservice_c"],"microservice_b":["microservice_a"],"microservice_c":[]});
        let check_review = |receipt: Value, service: &str| -> ShellResult<()> {
            assert_eq!(receipt["data"]["service"], service);
            assert_eq!(receipt["data"]["status"], "reviewed");
            let review = usize::try_from(receipt["data"]["receipt"].as_u64().unwrap()).unwrap() - 1;
            let implementation =
                usize::try_from(receipt["data"]["candidate"].as_u64().unwrap()).unwrap() - 1;
            let entries = journal.0.take();
            assert_eq!(entries[review].1, "code_review");
            assert_eq!(entries[review].2["pr_id"], service);
            assert_eq!(
                entries[..review]
                    .iter()
                    .rposition(|(_, tool, args)| *tool == "implement_feature"
                        && args["feature_name"] == service),
                Some(implementation)
            );
            journal.0.set(entries);
            Ok(())
        };
        hibana_runtime::race(
        async {
            async { architect(&mut architect_side, staging, &journal).await };
            let [ad, bd, cd] = devops_side.par()?;
            async { devops_service::<DEVELOPER_A, REVIEWER_A, TESTER_A, SERVICE_A, DEPLOY_A, ROLLBACK_A>(ad).await };
            async { devops_service::<DEVELOPER_B, REVIEWER_B, TESTER_B, SERVICE_B, DEPLOY_B, ROLLBACK_B>(bd).await };
            async { devops_service::<DEVELOPER_C, REVIEWER_C, TESTER_C, SERVICE_C, DEPLOY_C, ROLLBACK_C>(cd).await };
            async { staging_owner(&mut staging_owner_side).await };
            async { staging_server(&mut staging_server_side, &journal).await };
            async {
                let [a_schema, a_stage, b_schema, b_stage, c_schema, c_stage] = registry.par()?;
                async { register_service::<SERVICE_A, SCHEMA_A, DEPLOY_A, REGISTER_A>(a_schema, a_stage, &journal).await };
                async { register_service::<SERVICE_B, SCHEMA_B, DEPLOY_B, REGISTER_B>(b_schema, b_stage, &journal).await };
                async { register_service::<SERVICE_C, SCHEMA_C, DEPLOY_C, REGISTER_C>(c_schema, c_stage, &journal).await };
                Ok::<(), ShellError>(())
            };
            async {
                let plan = decode(devops_file.recv::<Proposed<DEVOPS_FILE>>().await?)?;
                for index in order {
                    let args=encode(&json!({"migration_name":format!("{}_schema", SERVICES[index])}))?;
                    let reply = match index {
                        0 => {devops_file.send::<Migrate<SCHEMA_A>>(&Arguments(args)).await?;
                              decode(devops_file.recv::<Migrated<SCHEMA_A>>().await?)?}
                        1 => {devops_file.send::<Migrate<SCHEMA_B>>(&Arguments(args)).await?;
                              decode(devops_file.recv::<Migrated<SCHEMA_B>>().await?)?}
                        2 => {devops_file.send::<Migrate<SCHEMA_C>>(&Arguments(args)).await?;
                              decode(devops_file.recv::<Migrated<SCHEMA_C>>().await?)?}
                        _ => unreachable!(),
                    };
                    assert_eq!(reply["data"]["service"],SERVICES[index]);
                    assert_eq!(reply["data"]["plan"],plan["data"]["receipt"]);
                }
                for index in order {
                    let receipt = match index {
                        0 => decode(devops_file.recv::<Tested<TESTER_A>>().await?)?,
                        1 => {
                            let failed = decode(devops_file.recv::<Tested<TESTER_B>>().await?)?;
                            assert_eq!(failed["success"], false);
                            assert_eq!(failed["data"]["service"], SERVICES[1]);
                            let repaired = decode(devops_file.recv::<Tested<TESTER_B>>().await?)?;
                            assert_ne!(repaired["data"]["candidate"], failed["data"]["candidate"]);
                            repaired
                        }
                        2 => decode(devops_file.recv::<Tested<TESTER_C>>().await?)?,
                        _ => unreachable!(),
                    };
                    assert_eq!(receipt["success"], true);
                    assert_eq!(receipt["data"]["suite"], SERVICES[index]);
                    assert_eq!(receipt["data"]["plan"], plan["data"]["receipt"]);
                }
                let a = Arguments(encode(&json!({"service":SERVICES[0],"environment":"staging"}))?);
                let b = Arguments(encode(&json!({"service":SERVICES[1],"environment":"staging"}))?);
                let c = Arguments(encode(&json!({"service":SERVICES[2],"environment":"staging"}))?);
                devops_file.send::<Deploy<DEPLOY_A>>(&a).await?;
                let blocked = decode(devops_file.recv::<Deployment<DEPLOY_A>>().await?)?;
                assert_eq!(blocked["status"], "dependency_pending");
                assert_eq!(blocked["service"], SERVICES[2]);
                devops_file.send::<Deploy<DEPLOY_C>>(&c).await?;
                let c = decode(devops_file.recv::<Deployment<DEPLOY_C>>().await?)?;
                devops_file.send::<Deploy<DEPLOY_A>>(&a).await?;
                let a = decode(devops_file.recv::<Deployment<DEPLOY_A>>().await?)?;
                assert_eq!(a["data"]["dependencies"][SERVICES[2]], c["data"]["receipt"]);
                devops_file.send::<Deploy<DEPLOY_B>>(&b).await?;
                let b = decode(devops_file.recv::<Deployment<DEPLOY_B>>().await?)?;
                assert_eq!(b["data"]["dependencies"][SERVICES[0]], a["data"]["receipt"]);
                for index in order {
                    let args = encode(&json!({"service_name":SERVICES[index]}))?;
                    let registered = match index {
                        0 => {devops_file.send::<Register<REGISTER_A>>(&Arguments(args)).await?; decode(devops_file.recv::<Registered<REGISTER_A>>().await?)?}
                        1 => {devops_file.send::<Register<REGISTER_B>>(&Arguments(args)).await?; decode(devops_file.recv::<Registered<REGISTER_B>>().await?)?}
                        2 => {devops_file.send::<Register<REGISTER_C>>(&Arguments(args)).await?; decode(devops_file.recv::<Registered<REGISTER_C>>().await?)?}
                        _ => unreachable!(),
                    };
                    assert_eq!(registered["data"]["service"],SERVICES[index]);
                }
                devops_file.send::<Exit>(&0).await?;
                Ok(())
            };
            async { developer(&mut a, service_a, &journal).await };
            async { developer(&mut b, service_b, &journal).await };
            async { developer(&mut c, service_c, &journal).await };
            async { reviewer::<REVIEWER_A, DEVELOPER_A, SERVICE_A>(&mut review_a, &journal).await };
            async { reviewer::<REVIEWER_B, DEVELOPER_B, SERVICE_B>(&mut review_b, &journal).await };
            async { reviewer::<REVIEWER_C, DEVELOPER_C, SERVICE_C>(&mut review_c, &journal).await };
            async {
                let report =
                    tester::<TESTER_A, SERVICE_A>(&mut test_side_a, &journal).await?;
                assert_eq!(report["success"], true);
            };
            async {
                let report =
                    tester::<TESTER_B, SERVICE_B>(&mut test_side_b, &journal).await?;
                assert_eq!(report["success"], true);
            };
            async {
                let report =
                    tester::<TESTER_C, SERVICE_C>(&mut test_side_c, &journal).await?;
                assert_eq!(report["success"], true);
            };
            async {
                let _environment = test_environment(&mut env_owner, environment).await?;
            };
            async {
                author
                    .send::<Propose>(&Arguments(encode(&authored)?))
                    .await?;
                let result = decode(author.recv::<Proposed<ARCHITECT_FILE>>().await?)?;
                same(&result["data"]["dependencies"], &expected)
            };
            async {
                let plan = decode(a_file.recv::<Proposed<DEVELOPER_A>>().await?)?;
                same(&plan["data"]["dependencies"], &expected)?;
                for (attempt, accepted) in [false, false, true].into_iter().enumerate() {
                    a_file.send::<Implement<DEVELOPER_A>>(&a_args).await?;
                    let built = decode(a_file.recv::<Implemented>().await?)?;
                    assert_eq!(built["data"]["service"], SERVICES[0]);
                    same(&built["data"]["plan"], &plan["data"]["receipt"])?;
                    let reviewed = decode(a_file.recv::<Reviewed<DEVELOPER_A>>().await?)?;
                    assert_eq!(reviewed["success"], accepted);
                    same(&reviewed["data"]["candidate"], &built["data"]["receipt"])?;
                    // Leave A rejected until C's real Endpoint has reached the tester
                    // and delivered C's approval. A join across services would stall.
                    if attempt == 0 {
                        check_review(
                            decode(test_file.recv::<TestCandidate<SERVICE_C>>().await?)?,
                            SERVICES[2],
                        )?;
                        if order[0] != 2 { continue; }
                        // C finishes testing while A's next implementation is still withheld.
                        test_file
                            .send::<RunTests<TESTER_C>>(&Arguments(encode(
                                &json!({"suite":SERVICES[2]}),
                            )?))
                            .await?;
                        transport.take_observations().for_each(drop);
                        {
                            let other = Arguments(encode(&json!({"suite":SERVICES[1]}))?);
                            let mut overlapping = pin!(test_file.send::<RunTests<TESTER_B>>(&other));
                            let second = poll_fn(|cx| Poll::Ready(overlapping.as_mut().poll(cx))).await;
                            assert!(matches!(second, Poll::Ready(Err(error)) if error.is_unavailable()), "{second:?}");
                            assert_eq!(transport.take_observations().len(), 0);
                        }
                        let report = decode(test_file.recv::<Tested<TESTER_C>>().await?)?;
                        assert_eq!(report["data"]["suite"], SERVICES[2]);
                        assert_eq!(report["success"], true);
                    }
                }
                for &service in &order[usize::from(order[0] == 2)..] {
                    match service {
                        0 => check_review(decode(test_file.recv::<TestCandidate<SERVICE_A>>().await?)?, SERVICES[0])?,
                        1 => check_review(decode(test_file.recv::<TestCandidate<SERVICE_B>>().await?)?, SERVICES[1])?,
                        2 => (),
                        _ => unreachable!(),
                    }
                    let bytes = encode(&json!({"suite": SERVICES[service]}))?;
                    let report = match service {
                        0 => {
                            test_file.send::<RunTests<TESTER_A>>(&Arguments(bytes)).await?;
                            decode(test_file.recv::<Tested<TESTER_A>>().await?)?
                        }
                        1 => {
                            test_file.send::<RunTests<TESTER_B>>(&Arguments(bytes)).await?;
                            decode(test_file.recv::<Tested<TESTER_B>>().await?)?
                        }
                        2 => {
                            test_file.send::<RunTests<TESTER_C>>(&Arguments(bytes)).await?;
                            decode(test_file.recv::<Tested<TESTER_C>>().await?)?
                        }
                        _ => unreachable!(),
                    };
                    assert_eq!(report["data"]["suite"], SERVICES[service]);
                    assert_eq!(report["success"], service != 1);
                    if service == 1 {
                        let args = Arguments(encode(&json!({"suite": SERVICES[1]}))?);
                        let mut stale = pin!(test_file.send::<RunTests<TESTER_B>>(&args));
                        let outcome = poll_fn(|cx| Poll::Ready(stale.as_mut().poll(cx))).await;
                        assert!(!matches!(outcome, Poll::Ready(Ok(_))), "accepted the failed candidate again before repair");
                    }
                }
                let approval = decode(test_file.recv::<TestCandidate<SERVICE_B>>().await?)?;
                check_review(approval.clone(), SERVICES[1])?;
                let args = Arguments(encode(&json!({"suite": SERVICES[1]}))?);
                test_file.send::<RunTests<TESTER_B>>(&args).await?;
                let retested = decode(test_file.recv::<Tested<TESTER_B>>().await?)?;
                assert_eq!(retested["success"], true);
                same(&retested["data"]["review"], &approval["data"]["receipt"])?;
                transport.take_observations().for_each(drop);
                {
                    let mut duplicate = pin!(test_file.send::<RunTests<TESTER_B>>(&args));
                    let outcome = poll_fn(|cx| Poll::Ready(duplicate.as_mut().poll(cx))).await;
                    assert!(matches!(outcome, Poll::Ready(Err(error)) if error.is_unavailable()), "{outcome:?}");
                }
                assert_eq!(transport.take_observations().len(), 0);
                for stage in [
                    decode(test_file.recv::<StageReport<TESTER_A>>().await?)?,
                    decode(test_file.recv::<StageReport<TESTER_B>>().await?)?,
                    decode(test_file.recv::<StageReport<TESTER_C>>().await?)?,
                ] {
                    assert_eq!(stage["data"]["status"], "deployed");
                }
                test_file.send::<Exit>(&0).await?;
                let tested = decode(a_file.recv::<TestReport>().await?)?;
                let staged = decode(a_file.recv::<StageReport<DEVELOPER_A>>().await?)?;
                assert_eq!(staged["data"]["test"], tested["data"]["receipt"]);
                assert_eq!(tested["data"]["service"], SERVICES[0]);
                assert_eq!(tested["success"], true);
                Ok(())
            };
            async {
                let plan = decode(b_file.recv::<Proposed<DEVELOPER_B>>().await?)?;
                same(&plan["data"]["dependencies"], &expected)?;
                b_file
                    .send::<Implement<DEVELOPER_B>>(&Arguments(
                        br#"{"feature_name":"microservice_b"}"#.to_vec(),
                    ))
                    .await?;
                let built = decode(b_file.recv::<Implemented>().await?)?;
                assert_eq!(built["data"]["service"], SERVICES[1]);
                same(&built["data"]["plan"], &plan["data"]["receipt"])?;
                let reviewed = decode(b_file.recv::<Reviewed<DEVELOPER_B>>().await?)?;
                assert_eq!(reviewed["success"], true);
                same(&reviewed["data"]["candidate"], &built["data"]["receipt"])?;
                let failed = decode(b_file.recv::<TestReport>().await?)?;
                assert_eq!(failed["success"], false);
                same(&failed["data"]["review"], &reviewed["data"]["receipt"])?;
                same(&failed["data"]["candidate"], &built["data"]["receipt"])?;
                b_file.send::<Implement<DEVELOPER_B>>(&Arguments(encode(&json!({"feature_name": SERVICES[1]}))?)).await?;
                let repaired = decode(b_file.recv::<Implemented>().await?)?;
                assert_eq!(repaired["data"]["service"], SERVICES[1]);
                assert_ne!(repaired["data"]["receipt"], failed["data"]["candidate"]);
                same(&repaired["data"]["plan"], &failed["data"]["plan"])?;
                let reviewed = decode(b_file.recv::<Reviewed<DEVELOPER_B>>().await?)?;
                let tested = decode(b_file.recv::<TestReport>().await?)?;
                let staged = decode(b_file.recv::<StageReport<DEVELOPER_B>>().await?)?;
                assert_eq!(staged["data"]["test"], tested["data"]["receipt"]);
                same(&tested["data"]["review"], &reviewed["data"]["receipt"])?;
                same(&tested["data"]["candidate"], &repaired["data"]["receipt"])?;
                assert_eq!(tested["success"], true);
                check_review(reviewed, SERVICES[1])
            };
            async {
                let plan = decode(c_file.recv::<Proposed<DEVELOPER_C>>().await?)?;
                same(&plan["data"]["dependencies"], &expected)?;
                c_file
                    .send::<Implement<DEVELOPER_C>>(&Arguments(
                        br#"{"feature_name":"microservice_c"}"#.to_vec(),
                    ))
                    .await?;
                let built = decode(c_file.recv::<Implemented>().await?)?;
                assert_eq!(built["data"]["service"], SERVICES[2]);
                same(&built["data"]["plan"], &plan["data"]["receipt"])?;
                let reviewed = decode(c_file.recv::<Reviewed<DEVELOPER_C>>().await?)?;
                assert_eq!(reviewed["success"], true);
                same(&reviewed["data"]["candidate"], &built["data"]["receipt"])?;
                let tested = decode(c_file.recv::<TestReport>().await?)?;
                let staged = decode(c_file.recv::<StageReport<DEVELOPER_C>>().await?)?;
                assert_eq!(staged["data"]["test"], tested["data"]["receipt"]);
                assert_eq!(tested["success"], true);
                same(&tested["data"]["candidate"], &built["data"]["receipt"])
            };
            async {
                async {
                    let [mut a, mut b, mut c] = review_file.par()?;
                    async {
                        for accepted in [false, false, true] {
                            let candidate = decode(a.recv::<Candidate<SERVICE_A>>().await?)?;
                            a.send::<Review<SERVICE_A>>(&Arguments(
                                br#"{"pr_id":"microservice_a"}"#.to_vec(),
                            ))
                            .await?;
                            let review = decode(a.recv::<Reviewed<DEVELOPER_A>>().await?)?;
                            assert_eq!(review["success"], accepted);
                            same(&review["data"]["candidate"], &candidate["data"]["receipt"])?;
                        }
                        let tested = decode(a.recv::<Candidate<SERVICE_A>>().await?)?;
                        assert_eq!(tested["data"]["status"], "tests passed");
                        let staged = decode(a.recv::<StageReport<REVIEWER_A>>().await?)?;
                        assert_eq!(staged["data"]["test"], tested["data"]["receipt"]);
                        Ok(())
                    };
                    async {
                        let candidate = decode(b.recv::<Candidate<SERVICE_B>>().await?)?;
                        b.send::<Review<SERVICE_B>>(&Arguments(
                            br#"{"pr_id":"microservice_b"}"#.to_vec(),
                        ))
                        .await?;
                        let review = decode(b.recv::<Reviewed<DEVELOPER_B>>().await?)?;
                        assert_eq!(review["success"], true);
                        same(&review["data"]["candidate"], &candidate["data"]["receipt"])?;
                        let repaired = decode(b.recv::<Candidate<SERVICE_B>>().await?)?;
                        assert_eq!(repaired["data"]["service"], SERVICES[1]);
                        assert_eq!(repaired["data"]["agent"], "DEVELOPER_B");
                        b.send::<Review<SERVICE_B>>(&Arguments(encode(&json!({"pr_id":SERVICES[1]}))?)).await?;
                        let reviewed = decode(b.recv::<Reviewed<DEVELOPER_B>>().await?)?;
                        assert_eq!(reviewed["data"]["candidate"], repaired["data"]["receipt"]);
                        check_review(reviewed, SERVICES[1])?;

                        let tested = decode(b.recv::<Candidate<SERVICE_B>>().await?)?;
                        assert_eq!(tested["data"]["status"], "tests passed");
                        let staged = decode(b.recv::<StageReport<REVIEWER_B>>().await?)?;
                        assert_eq!(staged["data"]["test"], tested["data"]["receipt"]);
                        Ok::<(), ShellError>(())
                    };
                    async {
                        let candidate = decode(c.recv::<Candidate<SERVICE_C>>().await?)?;
                        c.send::<Review<SERVICE_C>>(&Arguments(
                            br#"{"pr_id":"microservice_c"}"#.to_vec(),
                        ))
                        .await?;
                        let review = decode(c.recv::<Reviewed<DEVELOPER_C>>().await?)?;
                        assert_eq!(review["success"], true);
                        same(&review["data"]["candidate"], &candidate["data"]["receipt"])?;
                        let tested = decode(c.recv::<Candidate<SERVICE_C>>().await?)?;
                        assert_eq!(tested["data"]["status"], "tests passed");
                        let staged = decode(c.recv::<StageReport<REVIEWER_C>>().await?)?;
                        assert_eq!(staged["data"]["test"], tested["data"]["receipt"]);
                        Ok::<(), ShellError>(())
                    };
                    Ok::<(), ShellError>(())
                }.await?;
                Ok(())
            };
            Ok::<(), ShellError>(())
        },
        hibana_runtime::host::deadline(Duration::from_secs(3)),
    )
    .await?;
        transport.take_observations().for_each(drop);
        let mut replay = pin!(a_file.send::<Implement<DEVELOPER_A>>(&a_args));
        let result = poll_fn(|cx| Poll::Ready(replay.as_mut().poll(cx))).await;
        assert!(
            matches!(result, Poll::Ready(Err(error)) if error.is_unavailable()),
            "an approved service must not acquire a new build: {result:?}"
        );
        assert_eq!(transport.take_observations().len(), 0);
        let b_args = Arguments(br#"{"feature_name":"microservice_b"}"#.to_vec());
        let mut replay = pin!(b_file.send::<Implement<DEVELOPER_B>>(&b_args));
        let result = poll_fn(|cx| Poll::Ready(replay.as_mut().poll(cx))).await;
        assert!(
            matches!(result, Poll::Ready(Err(error)) if error.is_unavailable()),
            "the developer cannot edit the newly approved repair: {result:?}"
        );
        assert_eq!(transport.take_observations().len(), 0);
        let mut calls = journal
            .0
            .into_inner()
            .into_iter()
            .map(|(agent, tool, _)| (agent, tool))
            .collect::<Vec<_>>();
        assert_eq!(calls.remove(0), ("ARCHITECT", "design_proposal"));

        calls.sort_unstable();
        assert_eq!(
            calls,
            [
                ("DEVELOPER_A", "implement_feature"),
                ("DEVELOPER_A", "implement_feature"),
                ("DEVELOPER_A", "implement_feature"),
                ("DEVELOPER_B", "implement_feature"),
                ("DEVELOPER_B", "implement_feature"),
                ("DEVELOPER_C", "implement_feature"),
                ("DEVOPS", "deploy_service"),
                ("DEVOPS", "deploy_service"),
                ("DEVOPS", "deploy_service"),
                ("DEVOPS", "migrate_schema"),
                ("DEVOPS", "migrate_schema"),
                ("DEVOPS", "migrate_schema"),
                ("DEVOPS", "register_service"),
                ("DEVOPS", "register_service"),
                ("DEVOPS", "register_service"),
                ("REVIEWER", "code_review"),
                ("REVIEWER", "code_review"),
                ("REVIEWER", "code_review"),
                ("REVIEWER", "code_review"),
                ("REVIEWER", "code_review"),
                ("REVIEWER", "code_review"),
                ("TESTER", "run_tests"),
                ("TESTER", "run_tests"),
                ("TESTER", "run_tests"),
                ("TESTER", "run_tests"),
            ]
        );
    }
    Ok(())
}
