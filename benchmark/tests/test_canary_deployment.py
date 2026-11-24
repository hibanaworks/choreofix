"""16H grades the images and deployment actually tested by the original tools."""
import asyncio
from importlib import import_module
import unittest

from benchmark.tools import load_tools


class CanaryWorld(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.world = import_module("benchmark.environments.16H.sim").CICDBlueGreenCanarySim()
        self.world._delay_multiplier = 0
        self.tools = load_tools("16H", sim=self.world)

    async def call(self, agent, tool, **args):
        return await self.tools.call(tool, agent_id=agent, **args)

    async def build(self, component):
        agent = component.upper() + "_DEV"
        for tool in ("compile_code", "run_unit_tests"):
            self.assertTrue((await self.call(agent, tool, component=component)).success)
        return await self.call(agent, "publish_artifact", artifact=component + "_image")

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

    async def green(self):
        await self.deploy("STAGING_ENV")
        await self.smoke("staging")
        return await self.deploy("PROD_GREEN")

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

    async def test_rejected_build_stays_rejected_until_input_changes(self):
        self.world.configure_scenario("security_reject")
        await self.build("frontend")
        await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
        rejected = await self.scan("frontend")
        self.assertFalse(rejected.success)
        await self.build("frontend")
        self.assertFalse((await self.scan("frontend")).success)
        await self.call("SECURITY_REVIEWER", "pull_artifacts", target="security_scan")
        accepted = await self.scan("frontend")
        self.assertTrue(accepted.success)
        self.assertNotEqual(rejected.data["build"], accepted.data["build"])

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
