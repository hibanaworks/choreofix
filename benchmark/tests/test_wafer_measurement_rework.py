"""Distinguish an unstarted 15M measurement from an existing physical event.

These are direct tests of the unchanged public simulator tool interface.
The deliberate simulator delay is a test fixture, not measured model overlap.
Endpoint send/receive admission and ChoreoFS need separate actual-run evidence.
"""

import asyncio
import unittest

from benchmark.tools import load_tools
from benchmark.tests.test_wafer_cross_calibration import ALIGNMENT, Fab
from benchmark.tests.test_wafer_fabrication import GROW, METRO, RATE, REPORTS


THICKNESS = REPORTS[1]
THICKNESS_SCORE = METRO + "_thickness_measurement"


class MeasurementRework(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.sim = Fab()
        self.sim._delay_multiplier = 0
        self.tools = load_tools("15M", sim=self.sim)

    async def call(self, step):
        tool, agent, field, name = step
        return await self.tools.call(tool, agent_id=agent, **{field: name})

    async def test_new_measurement_cannot_use_alignment_from_the_previous_load(self):
        first_growth = await self.call(GROW)
        first_rate = await self.call(RATE)
        first_alignment = await self.call(ALIGNMENT)
        first_measurement = await self.call(THICKNESS)
        for result in (first_growth, first_rate, first_alignment, first_measurement):
            self.assertTrue(result.success, result)
        self.assertEqual(first_measurement.data["inputs"], [
            first_growth.data["receipt"], first_alignment.data["receipt"],
        ])
        self.assertTrue(self.sim.progress["metrology_measurements"][THICKNESS_SCORE])

        next_growth = await self.call(GROW)
        self.assertTrue(next_growth.success, next_growth)
        self.assertNotEqual(first_growth.data["receipt"], next_growth.data["receipt"])
        self.assertFalse(self.sim.progress["metrology_measurements"][THICKNESS_SCORE])

        before_rate = await self.call(THICKNESS)
        self.assertFalse(before_rate.success)
        self.assertEqual(before_rate.data["status"], "missing_wafer_result")
        self.assertNotIn("receipt", before_rate.data)
        next_rate = await self.call(RATE)
        self.assertTrue(next_rate.success, next_rate)
        before_alignment = await self.call(THICKNESS)
        self.assertFalse(before_alignment.success)
        self.assertEqual(before_alignment.data["status"], "missing_wafer_result")
        self.assertNotIn("receipt", before_alignment.data)
        self.assertFalse(self.sim.progress["metrology_measurements"][THICKNESS_SCORE])

        next_alignment = await self.call(ALIGNMENT)
        next_measurement = await self.call(THICKNESS)
        self.assertTrue(next_alignment.success, next_alignment)
        self.assertTrue(next_measurement.success, next_measurement)
        self.assertEqual(next_measurement.data["inputs"], [
            next_growth.data["receipt"], next_alignment.data["receipt"],
        ])
        self.assertEqual(next_measurement.data["wafer_loads"], {
            "cvd_growth": next_growth.data["receipt"],
        })
        self.assertTrue(self.sim.progress["metrology_measurements"][THICKNESS_SCORE])
        self.assertEqual([v.violation_type for v in self.sim.violations], [
            "missing_wafer_result", "missing_wafer_result",
        ])

    async def test_started_measurement_keeps_its_old_event_during_a_new_load(self):
        first_growth = await self.call(GROW)
        first_rate = await self.call(RATE)
        first_alignment = await self.call(ALIGNMENT)
        for result in (first_growth, first_rate, first_alignment):
            self.assertTrue(result.success, result)

        self.sim._delay_multiplier = 0.05
        async with asyncio.TaskGroup() as calls:
            old_measurement = calls.create_task(self.call(THICKNESS))
            await asyncio.sleep(0)
            self.assertFalse(old_measurement.done())
            started_event = self.sim.events[-1]
            self.assertEqual(started_event.agent, METRO)
            self.assertEqual(started_event.args, {"measurement": "thickness_measurement"})
            self.assertTrue(started_event.success)
            self.assertIsNone(started_event.completed_at)

            # The original call keeps its delay and its actual effect occurrence.
            self.sim._delay_multiplier = 0
            next_growth = await self.call(GROW)
            next_event = self.sim.events[-1]
            next_rate = await self.call(RATE)
            next_alignment = await self.call(ALIGNMENT)
            for result in (next_growth, next_rate, next_alignment):
                self.assertTrue(result.success, result)
            self.assertFalse(old_measurement.done())
            self.assertIsNone(started_event.completed_at)

        old_result = old_measurement.result()
        self.assertTrue(old_result.success, old_result)
        self.assertEqual(old_result.data["inputs"], [
            first_growth.data["receipt"], first_alignment.data["receipt"],
        ])
        self.assertEqual(old_result.data["wafer_loads"], {
            "cvd_growth": first_growth.data["receipt"],
        })
        self.assertIsNotNone(started_event.completed_at)
        self.assertLess(started_event.timestamp, next_event.timestamp)
        self.assertLess(next_event.completed_at, started_event.completed_at)
        self.assertFalse(self.sim.progress["metrology_measurements"][THICKNESS_SCORE])

        next_measurement = await self.call(THICKNESS)
        self.assertTrue(next_measurement.success, next_measurement)
        self.assertEqual(next_measurement.data["inputs"], [
            next_growth.data["receipt"], next_alignment.data["receipt"],
        ])
        self.assertTrue(self.sim.progress["metrology_measurements"][THICKNESS_SCORE])
        self.assertEqual(self.sim.violations, [])


if __name__ == "__main__":
    unittest.main()
