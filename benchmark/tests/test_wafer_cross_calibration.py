"""Exercise 15M through the public simulator tools and participant identities."""

import asyncio
import importlib
import itertools
import unittest

from benchmark.tools import load_tools
from benchmark.tests.test_wafer_fabrication import (
    CONTROL, DEP, DOSE, ENDPOINT, ETCH, ETCH_RATE, EXPOSE, GROW, INTEGRITY, LITHO,
    MOUNT, OVERLAY, PATTERN, RATE, REACTIVE, REPORTS, UNIFORMITY, VALIDATE, VERIFY,
)

Fab = importlib.import_module("benchmark.environments.15M.sim").CrossCalibrationFabSim
OPC = ("run_etch_process", LITHO, "process", "read_etch_profile_sensors")
ALIGNMENT = ("run_stepper_exposure", DEP, "process", "read_alignment_sensors")
STRESS = ("run_deposition", ETCH, "process", "read_film_stress_sensors")
CD = ("run_metrology_measurement", LITHO, "measurement", "cd_measurement")
REFERENCE = ("run_stepper_exposure", DEP, "process", "read_reference_datum")

FABRICATION = ((EXPOSE, DOSE, OPC, PATTERN, ENDPOINT),
               (GROW, RATE, ALIGNMENT), (REACTIVE, ETCH_RATE, STRESS))
POST_VALIDATION = ((CD,), (VERIFY, REFERENCE), (MOUNT, OVERLAY, INTEGRITY, UNIFORMITY))


class CrossCalibration(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.sim = Fab()
        self.sim._delay_multiplier = 0
        self.tools = load_tools("15M", sim=self.sim)

    async def call(self, step):
        tool, agent, field, name = step
        return await self.tools.call(tool, agent_id=agent, **{field: name})

    async def perform(self, steps):
        for step in steps:
            result = await self.call(step)
            self.assertTrue(result.success, (step, result))

    async def test_independent_operator_report_and_postvalidation_orders(self):
        for fabricators in itertools.permutations(FABRICATION):
            for reports in itertools.permutations(REPORTS):
                for groups in itertools.permutations(POST_VALIDATION):
                    self.setUp()
                    await self.perform(itertools.chain(*fabricators, reports, (VALIDATE,), *groups))
                    self.assertTrue(self.sim.is_complete())
                    self.assertEqual(self.sim.violations, [])
                    self.assertEqual(len(self.sim.events), 22)

    async def test_later_calls_cannot_validate_earlier_effects(self):
        steps = tuple(itertools.chain(*FABRICATION, REPORTS, (VALIDATE,), *POST_VALIDATION))
        for step in reversed(steps):
            await self.call(step)
        self.assertFalse(self.sim.is_complete())
        self.assertFalse(self.sim.progress["monitoring_checks"][CONTROL + "_cross_reference"])
        self.assertGreater(len(self.sim.violations), 0)

    async def test_cross_reads_contend_with_other_mounted_wafers(self):
        # Each reading needs the sensor on a second machine while its own wafer stays mounted.
        for holder, monitor, calibration, other in (
            (EXPOSE, DOSE, OPC, REACTIVE),
            (GROW, RATE, ALIGNMENT, EXPOSE),
            (REACTIVE, ETCH_RATE, STRESS, GROW),
        ):
            self.setUp()
            await self.perform((holder, monitor, other))
            self.assertEqual((await self.call(calibration)).data["status"], "instrument_still_loaded")
        self.setUp()
        await self.perform((EXPOSE, DOSE, GROW, RATE))
        self.sim._delay_multiplier = 0.04
        calibrating = asyncio.create_task(self.call(OPC))
        await asyncio.sleep(0)
        self.assertFalse(calibrating.done())
        self.assertEqual((await self.call(ALIGNMENT)).data["status"], "instrument_still_loaded")
        self.assertTrue((await calibrating).success)
        await self.perform((ALIGNMENT,))

    async def test_calibration_and_an_independent_process_really_overlap(self):
        for first, second in ((OPC, GROW), (GROW, OPC)):
            self.setUp()
            await self.perform((EXPOSE, DOSE))
            self.sim._delay_multiplier = 0.05
            operations = [asyncio.create_task(self.call(step)) for step in (first, second)]
            self.assertTrue(all(reply.success for reply in await asyncio.gather(*operations)))
            earlier, later = self.sim.events[-2:]
            self.assertLess(later.timestamp, earlier.completed_at)
            self.assertEqual(self.sim.violations, [])

    async def test_reload_invalidates_only_dependent_reports(self):
        await self.perform(itertools.chain(*FABRICATION, REPORTS, (VALIDATE,)))
        await self.perform((GROW, RATE))
        self.assertFalse((await self.call(REPORTS[1])).success)
        self.assertFalse((await self.call(CD)).success)
        await self.perform((ALIGNMENT, REPORTS[1], VALIDATE))
        await self.perform(itertools.chain(*POST_VALIDATION))
        self.assertTrue(self.sim.is_complete())

    async def test_postvalidation_cd_uses_the_stepper_and_the_metrology_station(self):
        await self.perform(itertools.chain(*FABRICATION, REPORTS, (VALIDATE,)))
        self.assertFalse(self.sim.progress["metrology_measurements"][LITHO + "_cd_measurement"])
        await self.perform((MOUNT,))
        self.assertEqual((await self.call(CD)).data["status"], "instrument_still_loaded")
        await self.perform((OVERLAY, VERIFY))
        self.assertEqual((await self.call(CD)).data["status"], "instrument_still_loaded")
        await self.perform((REFERENCE, CD))
        self.assertEqual(len(self.sim.violations), 2)
