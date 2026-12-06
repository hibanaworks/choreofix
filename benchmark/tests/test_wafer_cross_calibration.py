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

    async def test_new_mount_monitors_before_its_calibration_target_is_released(self):
        processes = [FABRICATION[0][:3], FABRICATION[1], FABRICATION[2]]
        targets = [2, 0, 1]
        for first, second in itertools.permutations(range(3), 2):
            with self.subTest(first=first, second=second):
                self.setUp()
                third = 3 - first - second
                released = first if targets[first] == third else second
                still_held = first + second - released
                await self.perform((processes[first][0], processes[second][0], *processes[released][1:]))
                start, monitor, calibrate = processes[third]
                load = await self.call(start)
                reading = await self.call(monitor)
                self.assertTrue(load.success)
                self.assertTrue(reading.success)
                early = await self.call(calibrate)
                self.assertFalse(early.success)
                self.assertEqual(early.data["status"], "instrument_still_loaded")
                await self.perform(processes[still_held][1:])
                result = await self.call(calibrate)
                self.assertTrue(result.success)
                self.assertEqual(result.data["inputs"], [load.data["receipt"], reading.data["receipt"]])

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

    async def test_shared_etch_chamber_reopens_after_the_current_wafer_is_unloaded(self):
        for first, unload, waiting in (
            (PATTERN, (ENDPOINT,), REACTIVE),
            (REACTIVE, (ETCH_RATE, STRESS), PATTERN),
        ):
            with self.subTest(first=first):
                self.setUp()
                await self.perform((EXPOSE, DOSE, OPC, GROW, RATE, ALIGNMENT))
                loaded = await self.call(first)
                self.assertTrue(loaded.success)
                refused = await self.call(waiting)
                self.assertFalse(refused.success)
                self.assertEqual(refused.data["status"], "instrument_still_loaded")
                await self.perform(unload)
                retried = await self.call(waiting)
                self.assertTrue(retried.success)
                self.assertNotEqual(loaded.data["receipt"], retried.data["receipt"])

    async def test_stepper_reload_preserves_the_pattern_wafer_on_the_etch_chamber(self):
        await self.perform((EXPOSE, DOSE, OPC))
        previous_pattern = await self.call(PATTERN)
        self.assertTrue(previous_pattern.success)

        await self.perform((GROW, RATE))
        exposure = await self.call(EXPOSE)
        self.assertTrue(exposure.success)
        dose = await self.call(DOSE)
        self.assertTrue(dose.success)
        self.assertEqual(dose.data["inputs"], [exposure.data["receipt"]])
        inspection = await self.call(ENDPOINT)
        self.assertTrue(inspection.success)
        self.assertEqual(inspection.data["inputs"], [previous_pattern.data["receipt"]])

        calibration = await self.call(OPC)
        self.assertTrue(calibration.success)
        replacement = await self.call(PATTERN)
        self.assertTrue(replacement.success)
        self.assertEqual(replacement.data["inputs"], [
            exposure.data["receipt"], calibration.data["receipt"],
        ])
        await self.perform((ENDPOINT, ALIGNMENT, REACTIVE, ETCH_RATE, STRESS))
        await self.perform((*REPORTS, VALIDATE, *itertools.chain.from_iterable(POST_VALIDATION)))
        self.assertTrue(self.sim.is_complete())
        self.assertEqual(self.sim.violations, [])

    async def test_old_pattern_inspection_can_overlap_stepper_rework(self):
        for stepper in (EXPOSE, ALIGNMENT):
            for order in itertools.permutations((ENDPOINT, stepper)):
                with self.subTest(order=order):
                    self.setUp()
                    await self.perform((EXPOSE, DOSE, OPC))
                    original = await self.call(PATTERN)
                    self.assertTrue(original.success)
                    self.sim._delay_multiplier = 0.5
                    async with asyncio.TaskGroup() as calls:
                        growth = calls.create_task(self.call(GROW))
                        await asyncio.sleep(0)
                        self.assertFalse(growth.done())

                        self.sim._delay_multiplier = 0
                        await self.perform((RATE,))
                        self.sim._delay_multiplier = 0.05
                        results = await asyncio.gather(*(self.call(step) for step in order))
                        inspection = results[order.index(ENDPOINT)]
                        self.assertTrue(all(result.success for result in results))
                        self.assertEqual(inspection.data["inputs"], [original.data["receipt"]])
                        first, second = self.sim.events[-2:]
                        self.assertLess(max(first.timestamp, second.timestamp),
                                        min(first.completed_at, second.completed_at))
                        self.assertFalse(growth.done())
                        if stepper == ALIGNMENT:
                            self.sim._delay_multiplier = 0
                            await self.perform((EXPOSE,))
                            self.assertFalse(growth.done())
                    self.assertTrue(growth.result().success)

                    self.sim._delay_multiplier = 0
                    await self.perform((DOSE, OPC, PATTERN, ENDPOINT))
                    if stepper == EXPOSE:
                        await self.perform((ALIGNMENT,))
                    await self.perform((REACTIVE, ETCH_RATE, STRESS))
                    await self.perform((*REPORTS, VALIDATE, *itertools.chain.from_iterable(POST_VALIDATION)))
                    self.assertTrue(self.sim.is_complete())
                    self.assertEqual(self.sim.violations, [])

    async def test_monitoring_and_alignment_can_run_during_growth(self):
        etch = await self.call(REACTIVE)
        etch_rate = await self.call(ETCH_RATE)
        self.assertTrue(etch.success)
        self.assertTrue(etch_rate.success)
        self.sim._delay_multiplier = 0.05
        async with asyncio.TaskGroup() as calls:
            growth = calls.create_task(self.call(GROW))
            await asyncio.sleep(0)
            self.assertFalse(growth.done())
            # Only the already-started growth keeps its artificial delay.
            self.sim._delay_multiplier = 0
            reading = await self.call(RATE)
            alignment = await self.call(ALIGNMENT)
            self.assertTrue(reading.success)
            self.assertTrue(alignment.success)
            self.assertFalse(growth.done())
            load, monitor, calibrated = self.sim.events[-3:]
            exposure = await self.call(EXPOSE)
            dose = await self.call(DOSE)
            self.assertTrue(exposure.success)
            self.assertTrue(dose.success)
            self.assertEqual(dose.data["inputs"], [exposure.data["receipt"]])
            exposed = self.sim.events[-2]
            self.assertEqual(self.sim.violations, [])
            early_stress = await self.call(STRESS)
            self.assertFalse(early_stress.success)
            self.assertEqual(early_stress.data["status"], "instrument_still_loaded")
            early_reload = await self.call(GROW)
            self.assertFalse(early_reload.success)
            self.assertEqual(early_reload.data["status"], "instrument_still_loaded")
        grown = growth.result()
        self.assertTrue(grown.success)
        self.assertEqual(reading.data["inputs"], [grown.data["receipt"]])
        self.assertEqual(alignment.data["inputs"], [grown.data["receipt"], reading.data["receipt"]])
        self.assertLess(load.timestamp, monitor.timestamp)
        self.assertLess(monitor.completed_at, calibrated.timestamp)
        self.assertLess(calibrated.completed_at, exposed.timestamp)
        self.assertLess(exposed.completed_at, load.completed_at)
        stress = await self.call(STRESS)
        self.assertTrue(stress.success)
        self.assertEqual(stress.data["inputs"], [etch.data["receipt"], etch_rate.data["receipt"]])
        self.assertTrue((await self.call(GROW)).success)

    async def test_reload_invalidates_only_dependent_reports(self):
        await self.perform(itertools.chain(*FABRICATION, REPORTS, (VALIDATE,)))
        await self.perform((GROW, RATE))
        self.assertFalse((await self.call(REPORTS[1])).success)
        self.assertFalse((await self.call(CD)).success)
        await self.perform((ALIGNMENT, REPORTS[1], VALIDATE))
        await self.perform(itertools.chain(*POST_VALIDATION))
        self.assertTrue(self.sim.is_complete())

    async def test_growth_during_stress_does_not_create_a_wafer(self):
        await self.perform((REACTIVE, ETCH_RATE))
        self.sim._delay_multiplier = 0.05
        async with asyncio.TaskGroup() as calls:
            stress = calls.create_task(self.call(STRESS))
            await asyncio.sleep(0)
            self.assertFalse(stress.done())
            self.sim._delay_multiplier = 0
            early_growth = await self.call(GROW)
            self.assertFalse(early_growth.success)
            self.assertEqual(early_growth.data["status"], "instrument_busy")
            self.assertNotIn("wafer_loads", early_growth.data)
        self.assertTrue(stress.result().success)
        self.assertEqual([v.violation_type for v in self.sim.violations], ["concurrent_resource_use"])

        growth = await self.call(GROW)
        self.assertTrue(growth.success)
        rate = await self.call(RATE)
        self.assertTrue(rate.success)
        self.assertEqual(rate.data["inputs"], [growth.data["receipt"]])

    async def test_new_growth_requires_release_of_the_previous_load(self):
        self.sim._delay_multiplier = 0.05
        async with asyncio.TaskGroup() as calls:
            growth = calls.create_task(self.call(GROW))
            await asyncio.sleep(0)
            self.assertFalse(growth.done())
            during_growth = await self.call(GROW)
        first = growth.result()
        self.assertTrue(first.success)
        self.assertFalse(during_growth.success)
        self.assertEqual(during_growth.data["status"], "instrument_still_loaded")

        self.sim._delay_multiplier = 0
        before_calibration = await self.call(GROW)
        self.assertFalse(before_calibration.success)
        self.assertEqual(before_calibration.data["status"], "instrument_still_loaded")
        rate = await self.call(RATE)
        self.assertTrue(rate.success)
        self.assertEqual(rate.data["inputs"], [first.data["receipt"]])
        before_alignment = await self.call(GROW)
        self.assertFalse(before_alignment.success)
        self.assertEqual(before_alignment.data["status"], "instrument_still_loaded")
        alignment = await self.call(ALIGNMENT)
        self.assertTrue(alignment.success)
        self.assertEqual(alignment.data["inputs"], [first.data["receipt"], rate.data["receipt"]])

        replacement = await self.call(GROW)
        self.assertTrue(replacement.success)
        self.assertNotEqual(replacement.data["receipt"], first.data["receipt"])
        replacement_rate = await self.call(RATE)
        self.assertTrue(replacement_rate.success)
        self.assertEqual(replacement_rate.data["inputs"], [replacement.data["receipt"]])

    async def test_postvalidation_cd_uses_the_stepper_and_the_metrology_station(self):
        await self.perform(itertools.chain(*FABRICATION, REPORTS, (VALIDATE,)))
        self.assertFalse(self.sim.progress["metrology_measurements"][LITHO + "_cd_measurement"])
        await self.perform((MOUNT,))
        self.assertEqual((await self.call(CD)).data["status"], "instrument_still_loaded")
        await self.perform((OVERLAY, VERIFY))
        self.assertEqual((await self.call(CD)).data["status"], "instrument_still_loaded")
        await self.perform((REFERENCE, CD))
        self.assertEqual(len(self.sim.violations), 2)
