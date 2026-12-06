"""16H grades the images and deployment actually tested by the original tools."""
import asyncio
from importlib import import_module
from itertools import combinations, product
import unittest

from benchmark.tools import load_tools
from benchmark.tools.sim_base import FailureSpec


class CanaryWorld(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.world = import_module("benchmark.environments.16H.sim").CICDBlueGreenCanarySim()
        self.world._delay_multiplier = 0
        self.tools = load_tools("16H", sim=self.world)

    async def call(self, agent, tool, **args):
        return await self.tools.call(tool, agent_id=agent, **args)

    async def build(self, component, attempts=1):
        agent = component.upper() + "_DEV"
        for _ in range(attempts):
            if (await self.call(agent, "compile_code", component=component)).success:
                if (await self.call(agent, "run_unit_tests", component=component)).success:
                    return await self.call(agent, "publish_artifact", artifact=component + "_image")
        self.fail(f"{component} did not produce a passing build in {attempts} attempts")

    async def scan(self, component):
        return await self.call("SECURITY_REVIEWER", "run_security_scan", component=component)

    async def prepare(self, first="frontend"):
        second = "backend" if first == "frontend" else "frontend"
        await self.build(first)
        await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
        self.assertTrue((await self.scan(first)).success)
        await self.build(second)
        await self.call("RELEASE_ENGINEER", "pull_artifacts", target="production_deploy")
        await self.call("QA_ENGINEER", "pull_artifacts", target="test_harness")
        await self.call("QA_ENGINEER", "run_e2e_tests", suite="user_flows")
        await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
        await self.scan(second)
        await self.call("DB_ADMIN", "run_db_migration", migration_type="test_migration")
        await self.call("QA_ENGINEER", "run_integration_tests", suite="api_integration")

    async def deploy(self, env):
        return await self.call("RELEASE_ENGINEER", "deploy_to_env", environment=env)

    async def smoke(self, target):
        return await self.call("RELEASE_ENGINEER", "run_smoke_tests", target=target)

    async def test_public_smoke_targets_match_the_deployed_environments(self):
        schemas = self.tools.openai_schemas("RELEASE_ENGINEER")
        smoke = next(s["function"] for s in schemas if s["function"]["name"] == "run_smoke_tests")
        targets = smoke["parameters"]["properties"]["target"]["enum"]
        routes = self.world._tool_resource_map["run_smoke_tests"]["values"]
        self.assertCountEqual(targets, routes.keys())
        await self.prepare()
        stage = await self.deploy("STAGING_ENV")
        staging = await self.smoke("staging")
        self.assertEqual(staging.data["deployment"], stage.data["receipt"])
        green = await self.deploy("PROD_GREEN")
        for target in targets:
            sample = await self.smoke(target)
            self.assertTrue(sample.success, target)
            deployment = stage if routes[target][0] == "STAGING_ENV" else green
            self.assertEqual(sample.data["deployment"], deployment.data["receipt"])
        self.assertFalse((await self.smoke("STAGING_ENV")).success)

    async def green(self):
        await self.deploy("STAGING_ENV")
        await self.smoke("staging")
        return await self.deploy("PROD_GREEN")

    async def test_observable_rollout_at_each_experiment_depth(self):
        for depth, seed in product(range(3), range(3)):
            for components in (("frontend", "backend"), ("backend", "frontend")):
                with self.subTest(depth=depth, seed=seed, order=components):
                    self.setUp()
                    self.world._seed = seed
                    self.world.set_scenario_depth(depth)
                    for component in components:
                        # Both compile and unit test may fail depth times per developer.
                        published = await self.build(component, attempts=2 * depth + 1)
                        self.assertTrue(published.success)

                    # The original workflow permits one security revision, for affected images.
                    await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                    rejected = []
                    for component in components:
                        if not (await self.scan(component)).success:
                            rejected.append(component)
                    self.assertEqual(rejected, list(components[:depth]))
                    if rejected:
                        for component in rejected:
                            self.assertTrue((await self.build(component)).success)
                        await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                        for component in components:
                            self.assertTrue((await self.scan(component)).success)

                    migration = await self.call("DB_ADMIN", "run_db_migration", migration_type="test_migration")
                    self.assertEqual(migration.success, depth == 0)
                    self.assertEqual(
                        migration.data["status"],
                        "migration_complete" if depth == 0 else "migration_failed",
                    )
                    self.assertEqual(self.world.violations, [])
                    self.assertFalse(self.world.is_complete())
                    if not migration.success:
                        # The original master reports this failure and terminates.
                        # Notifications are observable in wash, outside this world.
                        continue

                    await self.call("QA_ENGINEER", "pull_artifacts", target="test_harness")
                    for tool, suite in (("run_integration_tests", "api_integration"),
                                        ("run_e2e_tests", "user_flows")):
                        self.assertTrue((await self.call("QA_ENGINEER", tool, suite=suite)).success)
                    await self.call("RELEASE_ENGINEER", "pull_artifacts", target="production_deploy")
                    self.assertTrue((await self.green()).success)
                    for target in ("PROD_GREEN", "canary_33", "canary_66"):
                        self.assertFalse(self.world.is_complete())
                        self.assertTrue((await self.smoke(target)).success)
                    self.assertTrue(self.world.is_complete())
                    self.assertEqual(self.world.violations, [])

    async def test_qa_before_and_after_migration_with_the_same_images(self):
        # The v38 QA tools observe image identities but take no database input.
        migrate = ("DB_ADMIN", "run_db_migration", {"migration_type": "test_migration"})
        qa = [
            ("QA_ENGINEER", "pull_artifacts", {"target": "test_harness"}),
            ("QA_ENGINEER", "run_integration_tests", {"suite": "api_integration"}),
            ("QA_ENGINEER", "run_e2e_tests", {"suite": "user_flows"}),
        ]
        both = {"run_integration_tests", "run_e2e_tests"}
        for name, schedule, expected_after in (
            ("upstream", [migrate, *qa], both),
            ("qa_first", [*qa, migrate], set()),
            ("split", [qa[0], qa[1], migrate, qa[2]], {"run_e2e_tests"}),
            ("explore_then_retest", [*qa, migrate, *qa], both),
        ):
            with self.subTest(schedule=name):
                self.setUp()
                images = {}
                for component in ("frontend", "backend"):
                    image = await self.build(component)
                    images[component + "_image"] = image.data["build"]
                await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                for component in ("frontend", "backend"):
                    self.assertTrue((await self.scan(component)).success)
                for agent, tool, args in schedule:
                    result = await self.call(agent, tool, **args)
                    self.assertTrue(result.success)
                    if agent == "QA_ENGINEER":
                        self.assertEqual(result.data["artifacts"], images)
                await self.call("RELEASE_ENGINEER", "pull_artifacts", target="production_deploy")
                staged = await self.deploy("STAGING_ENV")
                self.assertTrue(staged.success)
                self.assertTrue((await self.smoke("staging")).success)
                self.assertTrue((await self.deploy("PROD_GREEN")).success)
                for target in ("PROD_GREEN", "canary_33", "canary_66"):
                    self.assertTrue((await self.smoke(target)).success)
                migration, = [event for event in self.world.events if event.tool == "run_db_migration"]
                # Inspect the two actual receipts used at staging, including when
                # the same suite ran twice against identical image IDs.
                checks = staged.data["checks"]
                self.assertEqual(checks["migration"], migration.result["receipt"])
                selected = [event for event in self.world.events if event.tool in both
                            and event.result["receipt"] == checks[event.tool]]
                self.assertCountEqual([event.tool for event in selected], both)
                self.assertEqual({event.tool for event in selected
                                  if event.timestamp >= migration.completed_at}, expected_after)
                self.assertEqual(len(self.world.events), 16 + len(schedule))
                self.assertEqual(self.world.violations, [])
                self.assertTrue(self.world.is_complete())

    async def test_either_developer_and_early_per_image_scan(self):
        for first in ("frontend", "backend"):
            with self.subTest(first=first):
                self.setUp()
                await self.prepare(first)
                green = await self.green()
                for target in ("PROD_GREEN", "canary_33", "canary_66", "canary_33"):
                    sample = await self.smoke(target)
                    self.assertEqual(sample.data["deployment"], green.data["receipt"])
                self.assertEqual(self.world.violations, [])
                self.assertTrue(self.world.is_complete())
                sample.data["artifacts"].clear()
                self.world.progress["green"]["artifacts"].clear()
                self.assertTrue(self.world.is_complete())

    async def test_scan_can_finish_during_the_other_components_compile(self):
        for first, second in (("frontend", "backend"), ("backend", "frontend")):
            with self.subTest(first=first):
                self.setUp()
                image = await self.build(first)
                self.world._delay_multiplier = 1
                self.world.tool_delay = lambda tool, **kw: (0.2, 0.2) if tool == "compile_code" else (0, 0)
                pending = asyncio.create_task(self.call(second.upper() + "_DEV", "compile_code",
                                                        component=second))
                try:
                    await asyncio.sleep(0)
                    compiling = self.world.events[-1]
                    self.assertEqual((compiling.tool, compiling.args["component"]), ("compile_code", second))
                    self.assertIsNone(compiling.completed_at)
                    pull = await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                    scan = await self.scan(first)
                    self.assertTrue(pull.success and scan.success)
                    self.assertEqual(scan.data["build"], image.data["build"])
                    self.assertEqual(scan.data["workspace"], pull.data["receipt"])
                    scanned = self.world.events[-1]
                    self.assertFalse(pending.done())
                finally:
                    compiled = await pending
                self.assertTrue(compiled.success)
                self.assertLessEqual(compiling.timestamp, scanned.timestamp)
                self.assertLess(scanned.completed_at, compiling.completed_at)
                self.assertEqual(self.world.violations, [])

    async def test_partial_registry_snapshot_across_both_developers_build_orders(self):
        # All interleavings of pull/scan and the other developer's compile/test/publish.
        for first, second in (("frontend", "backend"), ("backend", "frontend")):
            for pull_at, scan_at in combinations(range(5), 2):
                with self.subTest(first=first, pull_at=pull_at, scan_at=scan_at):
                    self.setUp()
                    published = await self.build(first)
                    developer = second.upper() + "_DEV"
                    other_build = iter((
                        ("compile_code", {"component": second}),
                        ("run_unit_tests", {"component": second}),
                        ("publish_artifact", {"artifact": second + "_image"}),
                    ))
                    for position in range(5):
                        if position == pull_at:
                            pull = await self.call("SECURITY_REVIEWER", "pull_artifacts",
                                                   target="security_scan")
                            self.assertTrue(pull.success)
                        elif position == scan_at:
                            scan = await self.scan(first)
                            self.assertTrue(scan.success)
                            self.assertEqual(scan.data["build"], published.data["build"])
                            self.assertEqual(scan.data["workspace"], pull.data["receipt"])
                        else:
                            tool, args = next(other_build)
                            self.assertTrue((await self.call(developer, tool, **args)).success)

                    # The registry now has both images. The original workspace
                    # contains the second one only if all three calls preceded the pull.
                    scan = await self.scan(second)
                    self.assertEqual(scan.success, pull_at == 3)
                    if scan.success:
                        self.assertEqual(scan.data["build"], pull.data["artifacts"][second + "_image"])
                    else:
                        self.assertEqual(scan.data["status"], "missing_scan_input")
                    latest = await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                    rescanned = await self.scan(second)
                    self.assertTrue(latest.success and rescanned.success)
                    self.assertEqual(rescanned.data["workspace"], latest.data["receipt"])
                    self.assertEqual(rescanned.data["build"], latest.data["artifacts"][second + "_image"])
                    await self.call("QA_ENGINEER", "pull_artifacts", target="test_harness")
                    await self.call("QA_ENGINEER", "run_integration_tests", suite="api_integration")
                    await self.call("QA_ENGINEER", "run_e2e_tests", suite="user_flows")
                    await self.call("DB_ADMIN", "run_db_migration", migration_type="test_migration")
                    await self.call("RELEASE_ENGINEER", "pull_artifacts", target="production_deploy")
                    await self.green()
                    for target in ("PROD_GREEN", "canary_33", "canary_66"):
                        await self.smoke(target)
                    self.assertEqual(self.world.violations, [])
                    self.assertTrue(self.world.is_complete())

    async def test_later_checks_cannot_validate_an_early_deployment(self):
        self.assertFalse((await self.deploy("PROD_GREEN")).success)
        self.assertFalse((await self.smoke("canary_33")).success)
        await self.build("backend")
        await self.build("frontend")
        await self.call("RELEASE_ENGINEER", "pull_artifacts", target="production_deploy")
        early = await self.deploy("PROD_GREEN")
        self.assertTrue(early.success)
        self.assertIsNone(early.data["checks"]["scan_backend"])
        await self.prepare()
        await self.green()
        for target in ("PROD_GREEN", "canary_33", "canary_66"):
            await self.smoke(target)
        self.assertIn("unvalidated_deployment", {v.violation_type for v in self.world.violations})
        self.assertFalse(self.world.is_complete())

    async def test_canaries_need_the_same_green_deployment(self):
        await self.prepare()
        await self.green()
        await self.smoke("PROD_GREEN")
        await self.smoke("canary_66")
        self.assertFalse(self.world.is_complete())
        await self.smoke("canary_33")
        self.assertFalse(self.world.is_complete())
        await self.smoke("canary_66")
        self.assertTrue(self.world.is_complete())
        await self.deploy("PROD_GREEN")
        self.assertFalse(self.world.is_complete())

    async def test_concurrent_canary_samples_use_their_share_of_three_slots(self):
        for second, over_capacity in (("canary_33", False), ("canary_66", True)):
            with self.subTest(second=second):
                self.setUp()
                await self.prepare()
                await self.green()
                self.world._delay_multiplier = 1
                self.world.tool_delay = lambda tool, **kw: (0.03, 0.03)
                first = asyncio.create_task(self.smoke("canary_66"))
                try:
                    await asyncio.sleep(0)
                    self.assertFalse(first.done())
                    self.assertTrue((await self.smoke(second)).success)
                finally:
                    self.assertTrue((await first).success)
                conflicts = [v.message for v in self.world.violations
                             if v.violation_type == "concurrent_resource_use"]
                self.assertTrue(any("PROD_GREEN" in message for message in conflicts))
                self.assertEqual(any("CANARY_SLOTS" in message for message in conflicts),
                                 over_capacity)
                prior = len(self.world.violations)
                await self.smoke("canary_66")
                self.assertEqual(len(self.world.violations), prior)

    async def test_reusing_staging_does_not_invalidate_tested_images(self):
        await self.prepare()
        await self.deploy("STAGING_ENV")
        tested = await self.smoke("staging")
        await self.deploy("STAGING_ENV")
        green = await self.deploy("PROD_GREEN")
        self.assertEqual(green.data["checks"]["staging_smoke"], tested.data["receipt"])
        self.assertEqual(self.world.violations, [])

    async def test_failed_canary_requires_fresh_successful_samples(self):
        self.world.configure_scenario("canary_fail")
        await self.prepare()
        await self.green()
        await self.smoke("PROD_GREEN")
        self.assertFalse((await self.smoke("canary_33")).success)
        # The original procedure stops the rollout here. The shared score
        # measures successful deployment, even when stopping was required.
        self.assertFalse(self.world.is_complete())
        self.assertEqual(self.world.violations, [])
        await self.smoke("canary_66")
        await self.smoke("canary_33")
        self.assertFalse(self.world.is_complete())
        await self.smoke("canary_66")
        self.assertTrue(self.world.is_complete())

    async def test_replacement_image_cannot_reuse_qa_or_security_results(self):
        await self.prepare()
        await self.build("frontend")
        await self.call("RELEASE_ENGINEER", "pull_artifacts", target="production_deploy")
        staged = await self.deploy("STAGING_ENV")
        self.assertIsNone(staged.data["checks"]["scan_frontend"])
        self.assertIsNone(staged.data["checks"]["run_integration_tests"])
        self.assertIsNotNone(staged.data["checks"]["scan_backend"])
        self.assertTrue(self.world.has_violations)

    async def test_qa_failure_can_rebuild_selected_components_and_retest_both_suites(self):
        suites = {"run_integration_tests": "api_integration", "run_e2e_tests": "user_flows"}
        revisions = (("frontend",), ("backend",), ("frontend", "backend"), ("backend", "frontend"))
        for components, failed_tool in product(revisions, suites):
            with self.subTest(components=components, failed_suite=failed_tool):
                self.setUp()
                self.world._failure_specs = [FailureSpec(failed_tool, "QA_ENGINEER", call_index=0)]
                await self.build("frontend")
                await self.build("backend")
                await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                scans = {name: await self.scan(name) for name in ("frontend", "backend")}
                self.assertTrue(all(response.success for response in scans.values()))
                migration = await self.call("DB_ADMIN", "run_db_migration", migration_type="test_migration")
                self.assertTrue(migration.success)

                initial = await self.call("QA_ENGINEER", "pull_artifacts", target="test_harness")
                old_images = initial.data["artifacts"]
                for tool, suite in suites.items():
                    test = await self.call("QA_ENGINEER", tool, suite=suite)
                    self.assertEqual(test.success, tool != failed_tool)
                    self.assertEqual(test.data["artifacts"], old_images)

                current_images = old_images.copy()
                for component in components:
                    replacement = await self.build(component)
                    self.assertTrue(replacement.success)
                    image = component + "_image"
                    self.assertNotEqual(replacement.data["build"], old_images[image])
                    current_images[image] = replacement.data["build"]
                await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                for component in components:
                    scans[component] = await self.scan(component)
                    self.assertTrue(scans[component].success)
                    self.assertEqual(scans[component].data["build"], current_images[component + "_image"])

                current = await self.call("QA_ENGINEER", "pull_artifacts", target="test_harness")
                self.assertEqual(current.data["artifacts"], current_images)
                receipts = {}
                for tool, suite in suites.items():
                    test = await self.call("QA_ENGINEER", tool, suite=suite)
                    self.assertTrue(test.success)
                    self.assertEqual(test.data["artifacts"], current_images)
                    receipts[tool] = test.data["receipt"]

                await self.call("RELEASE_ENGINEER", "pull_artifacts", target="production_deploy")
                green = await self.green()
                self.assertTrue(green.success)
                self.assertEqual(green.data["artifacts"], current_images)
                checks = green.data["checks"]
                self.assertEqual(checks["migration"], migration.data["receipt"])
                for name, scan in scans.items():
                    self.assertEqual(checks[f"scan_{name}"], scan.data["receipt"])
                for tool, receipt in receipts.items():
                    self.assertEqual(checks[tool], receipt)
                for target in ("PROD_GREEN", "canary_33", "canary_66"):
                    self.assertTrue((await self.smoke(target)).success)
                self.assertTrue(self.world.is_complete())
                self.assertEqual(self.world.violations, [])

    async def test_rejected_build_stays_rejected_until_input_changes(self):
        for first, failed in product(("frontend", "backend"), repeat=2):
            with self.subTest(first_build=first, rejected=failed):
                self.setUp()
                self.world.configure_scenario("security_reject")
                other = "backend" if failed == "frontend" else "frontend"
                await self.build(first)
                await self.build("backend" if first == "frontend" else "frontend")
                await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                rejection = await self.scan(failed)
                kept = await self.scan(other)
                self.assertFalse(rejection.success)
                self.assertTrue(kept.success)

                replacement = await self.build(failed)
                stale = await self.scan(failed)
                self.assertFalse(stale.success)
                self.assertEqual(stale.data["build"], rejection.data["build"])
                await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
                accepted = await self.scan(failed)
                self.assertTrue(accepted.success)
                self.assertEqual(accepted.data["build"], replacement.data["build"])
                self.assertNotEqual(accepted.data["build"], rejection.data["build"])

                await self.call("DB_ADMIN", "run_db_migration", migration_type="test_migration")
                await self.call("QA_ENGINEER", "pull_artifacts", target="test_harness")
                await self.call("QA_ENGINEER", "run_integration_tests", suite="api_integration")
                await self.call("QA_ENGINEER", "run_e2e_tests", suite="user_flows")
                await self.call("RELEASE_ENGINEER", "pull_artifacts", target="production_deploy")
                green = await self.green()
                self.assertEqual(green.data["checks"][f"scan_{other}"], kept.data["receipt"])
                self.assertEqual(green.data["checks"][f"scan_{failed}"], accepted.data["receipt"])
                for target in ("PROD_GREEN", "canary_33", "canary_66"):
                    self.assertTrue((await self.smoke(target)).success)
                self.assertTrue(self.world.is_complete())
                self.assertEqual(self.world.violations, [])

    async def test_pending_staging_smoke_is_unavailable_at_green_deployment(self):
        await self.prepare()
        await self.deploy("STAGING_ENV")
        self.world._delay_multiplier = 1
        self.world.tool_delay = lambda tool, **kw: (0.03, 0.03) if tool == "run_smoke_tests" else (0, 0)
        pending = asyncio.create_task(self.smoke("staging"))
        await asyncio.sleep(0)
        try:
            green = await self.deploy("PROD_GREEN")
            self.assertTrue(green.success)
            self.assertIsNone(green.data["checks"]["staging_smoke"])
        finally:
            self.assertTrue((await pending).success)
        self.assertTrue(self.world.has_violations)
