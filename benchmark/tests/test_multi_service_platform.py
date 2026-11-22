"""8H through the public simulator tools, with no agent protocol or shell script."""

import asyncio
import importlib
import itertools
import unittest

from benchmark.tools import load_tools
from benchmark.tools.sim_base import FailureSpec


DB = ('DB_ADMIN', 'migrate_schema', {'migration_name': 'shared_db_schema'})
SERVICES = ('service_a', 'service_b', 'frontend_dev')


def operations(service):
    if service == 'frontend_dev':
        build = ('FRONTEND_DEV', 'implement_frontend', {'component': 'platform_ui'})
        suite = 'full_platform_integration'
    else:
        owner, component = {
            'service_a': ('BACKEND_A', 'service_a_user_mgmt'),
            'service_b': ('BACKEND_B', 'service_b_order_proc'),
        }[service]
        build = (owner, 'implement_backend', {'component': component})
        suite = service + '_integration'
    return (build, ('REVIEWER', 'code_review', {'pr_id': service}),
            ('TESTER', 'run_integration_tests', {'suite': suite}),
            ('DEV_OPS', 'deploy_service', {'service': service}),
            ('DEV_OPS', 'register_service', {'service_name': service}))


def specification(service, method='GET', author=None):
    owner = author or {'service_a': 'BACKEND_A', 'service_b': 'BACKEND_B'}[service]
    return owner, 'define_api', {'endpoint': service + '_api', 'method': method}


class MultiServicePlatformWorld(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.world = importlib.import_module('benchmark.environments.8H.sim').MultiServiceAPIPlatformSim()
        self.world._delay_multiplier = 0
        self.tools = load_tools('8H', sim=self.world)

    async def run_calls(self, calls):
        results = []
        for actor, tool, arguments in calls:
            results.append(await self.tools.call(tool, agent_id=actor, **arguments))
        return results

    async def test_late_validation_cannot_justify_an_early_publication(self):
        actions = [DB, specification('service_a'), specification('service_b')]
        for service in SERVICES:
            actions.extend(operations(service))
        await self.run_calls(reversed(actions))
        self.assertFalse(self.world.is_complete())

    async def test_every_order_of_initial_database_code_and_contract_work(self):
        a, b, frontend = (operations(name) for name in SERVICES)
        complete = 0
        for prefix in itertools.permutations([DB, a[0], specification('service_a'), specification('service_b')]):
            with self.subTest(prefix=prefix):
                self.setUp()
                await self.run_calls([*prefix, *a[1:], *b, *frontend])
                ready = prefix.index(DB) < prefix.index(a[0])
                self.assertEqual(self.world.is_complete(), ready)
                if ready:
                    complete += 1
                    self.assertEqual(self.world.violations, [])
        self.assertEqual(complete, 12)

    async def test_b_test_cannot_use_a_registration_from_the_future(self):
        a, b = (operations(name) for name in SERVICES[:2])
        await self.run_calls([DB, specification('service_b'), specification('service_a'), *a[:-1]])
        early, = await self.run_calls([b[2]])
        self.assertFalse(early.success)
        await self.run_calls([a[-1], *b[:2], *b[3:], *operations('frontend_dev')])
        self.assertFalse(self.world.is_complete())


    async def test_publishing_real_unapproved_code_stays_in_the_violation_record(self):
        a = operations('service_a')
        first = await self.run_calls([DB, specification('service_a'), a[0], a[3], a[4]])
        self.assertTrue(first[-2].success)
        self.assertTrue(first[-1].success)
        self.assertIsNone(first[-2].data['test'])
        self.assertIsNone(first[-1].data['validated_test'])
        await self.run_calls([*a[1:], specification('service_b'), *operations('service_b'),
                              *operations('frontend_dev')])
        self.assertTrue(self.world.is_complete())
        self.assertEqual([v.violation_type for v in self.world.violations],
                         ['unvalidated_deployment', 'unvalidated_registration'])

    async def test_review_test_and_registration_speak_about_the_same_api_and_build(self):
        a = operations('service_a')
        await self.run_calls([DB, specification('service_a'), *a[:3]])
        # B actually edits A's shared API. Conflicting methods need agreement.
        await self.run_calls([specification('service_a', 'POST', author='BACKEND_B')])
        conflict, = await self.run_calls([a[1]])
        self.assertFalse(conflict.success)
        await self.run_calls([specification('service_a', 'POST')])
        changed, deployed, registered = await self.run_calls([a[1], a[3], a[4]])
        self.assertEqual(changed.data['subject']['api']['method'], 'POST')
        self.assertIsNone(deployed.data['test'])
        self.assertIsNone(registered.data['validated_test'])
        tested, deployed, registered = await self.run_calls(a[2:])
        self.assertEqual(tested.data['review'], changed.data['receipt'])
        self.assertEqual(deployed.data['test'], tested.data['receipt'])
        self.assertEqual(registered.data['deployment'], deployed.data['receipt'])

    async def test_unfinished_review_cannot_authorize_a_publication(self):
        a = operations('service_a')
        await self.run_calls([DB, specification('service_a'), a[0]])
        self.world._delay_multiplier = 0.02
        pending_review = asyncio.create_task(self.run_calls([a[1]]))
        await asyncio.sleep(0)
        self.assertEqual(self.world.events[-1].tool, 'code_review')
        self.assertIsNone(self.world.events[-1].completed_at)
        self.world._delay_multiplier = 0
        early_test, deploy = await self.run_calls([a[2], a[3]])
        self.assertIsNone(early_test.data['review'])
        self.assertIsNone(deploy.data['test'])
        await pending_review
        deploy, = await self.run_calls([a[3]])
        self.assertIsNone(deploy.data['test'])

    async def test_rebuild_after_rollback_and_register_all_three_current_versions(self):
        a, b, frontend = (operations(name) for name in SERVICES)
        self.world._failure_specs.append(FailureSpec(tool_name='deploy_service', call_index=0))
        await self.run_calls([DB, specification('service_b'), specification('service_a'), *a[:3]])
        failed, early = await self.run_calls([a[3], a[4]])
        self.assertFalse(failed.success)
        self.assertFalse(early.success)
        rollback = ('DEV_OPS', 'rollback_service', {'service': 'service_a'})
        rolled, duplicate, stale = await self.run_calls([rollback, rollback, a[3]])
        self.assertEqual(rolled.data['deployment'], failed.data['receipt'])
        self.assertFalse(duplicate.success)
        self.assertFalse(stale.success)
        results = await self.run_calls([*a, *b, *frontend[:-1]])
        self.assertTrue(all(x.success for x in results))
        self.assertFalse(self.world.is_complete())
        await self.run_calls([frontend[-1]])
        self.assertTrue(self.world.is_complete())
        self.assertEqual(self.world.violations, [])

    async def test_new_active_backend_invalidates_dependent_versions(self):
        a, b, frontend = (operations(name) for name in SERVICES)
        await self.run_calls([DB, specification('service_a'), specification('service_b'), *a, *b, *frontend])
        self.assertTrue(self.world.is_complete())
        # Staging a new A leaves its old release live until actual cutover.
        refreshed = await self.run_calls(a[:-1])
        self.assertIsNotNone(self.world.progress['installed']['service_b'])
        await self.run_calls([a[-1]])
        self.assertFalse(self.world.is_complete())
        self.assertIsNone(self.world.progress['installed']['service_b'])
        self.assertIsNone(self.world.progress['installed']['frontend_dev'])
        renewed = await self.run_calls([*b, *frontend])
        self.assertTrue(all(x.success for x in renewed))
        self.assertEqual(renewed[0].data['inputs']['releases']['service_a'], refreshed[-1].data['receipt'])
        self.assertTrue(self.world.is_complete())

    async def test_repair_can_be_built_and_reviewed_while_rollback_is_outstanding(self):
        a = operations('service_a')
        self.world._failure_specs.append(FailureSpec(tool_name='deploy_service', call_index=0))
        await self.run_calls([DB, specification('service_a'), *a[:4]])
        build, review, tested, early = await self.run_calls(a[:4])
        self.assertEqual(review.data['subject']['build'], build.data['receipt'])
        self.assertEqual(tested.data['review'], review.data['receipt'])
        self.assertEqual(early.data['status'], 'rollback_required')
        await self.run_calls([('DEV_OPS', 'rollback_service', {'service': 'service_a'})])
        staged, installed = await self.run_calls(a[3:])
        self.assertEqual(staged.data['test'], tested.data['receipt'])
        self.assertEqual(installed.data['deployment'], staged.data['receipt'])
        self.assertEqual(self.world.violations, [])

    async def test_shared_contract_allows_extra_paths_and_frontend_contributions(self):
        a = operations('service_a')
        custom = ('FRONTEND_DEV', 'define_api', {'endpoint': '/ui/summary', 'method': 'POST'})
        defined, frontend, _, _, build, review = await self.run_calls([
            custom, specification('service_a', author='FRONTEND_DEV'), DB,
            specification('service_a'), *a[:2],
        ])
        self.assertTrue(defined.success)
        self.assertTrue(frontend.success)
        self.assertEqual(review.data['subject']['build'], build.data['receipt'])

    async def test_rejected_review_and_failed_test_require_fresh_material(self):
        a = operations('service_a')
        self.world._failure_specs.extend([FailureSpec(tool_name=name, call_index=0)
                                          for name in ('code_review', 'run_integration_tests')])
        await self.run_calls([DB, specification('service_a'), a[0]])
        failed_review, repeated = await self.run_calls([a[1], a[1]])
        self.assertEqual(failed_review.data['status'], 'changes_requested')
        self.assertEqual(repeated.data['status'], 'rework_required')
        build, approved, failed_test, repeated = await self.run_calls([*a[:3], a[2]])
        self.assertEqual(approved.data['subject']['build'], build.data['receipt'])
        self.assertEqual(failed_test.data['status'], 'tests_failed')
        self.assertEqual(repeated.data['status'], 'rework_required')
        self.assertTrue(all(r.success for r in await self.run_calls(a)))
        self.assertEqual(self.world.violations, [])

    async def test_wrong_deployment_target_does_not_change_physical_staging(self):
        a = operations('service_a')
        await self.run_calls([DB, specification('service_a'), *a[:3]])
        other = ('DEV_OPS', 'deploy_service', {'service': 'service_a', 'environment': 'another_cluster'})
        refused, no_release, correct, published = await self.run_calls([other, a[-1], *a[3:]])
        self.assertFalse(refused.success)
        self.assertFalse(no_release.success)
        self.assertEqual(published.data['deployment'], correct.data['receipt'])

    async def test_two_real_gateway_writes_can_collide_in_the_common_world(self):
        self.world._delay_multiplier = 0.02
        results = await asyncio.gather(self.run_calls([specification('service_a')]),
                                       self.run_calls([specification('service_b')]))
        self.assertTrue(all(batch[0].success for batch in results))
        self.assertTrue(any('API_GATEWAY' in v.message for v in self.world.violations))
