"""Compare the public wafer simulators with the instruments held by each fabricator."""

import asyncio
from collections import Counter
from itertools import chain, combinations
import unittest

from benchmark.tests.test_wafer_cross_calibration import (
    ALIGNMENT, ENDPOINT, EXPOSE, FABRICATION, GROW, OPC, PATTERN, REACTIVE, STRESS,
    Fab as CalibrationFab,
)
from benchmark.tests.test_wafer_rework import FINISH, REPORTS, SCANS, VALIDATE, Fab as ReworkFab
from benchmark.tools import load_tools


def schedules(remaining, prefix=()):
    if not any(remaining):
        yield prefix
    for role, count in enumerate(remaining):
        if count:
            rest = (*remaining[:role], count - 1, *remaining[role + 1:])
            yield from schedules(rest, (*prefix, role))


def mounted_intervals(task, fabrication):
    """Predict the first refused serial call from physical holds in the original task."""
    position = {step: n for n, step in enumerate(fabrication, 1)}
    instruments = (
        ((EXPOSE, OPC), (ALIGNMENT, ALIGNMENT)),
        ((GROW, ALIGNMENT), (STRESS, STRESS)),
        ((REACTIVE, STRESS), (OPC, OPC), (PATTERN, ENDPOINT)),
    )
    conflicts = []
    for holds in instruments:
        for (a, b), (c, d) in combinations(holds, 2):
            acquire = max(position[a], position[c])
            if acquire <= min(position[b], position[d]):
                conflicts.append(acquire)
    instrument = min(conflicts, default=None)
    if task == "15H":
        third_load = max(position[EXPOSE], position[GROW], position[REACTIVE])
        first_return = min(position[ENDPOINT], position[ALIGNMENT], position[STRESS])
        if third_load < first_return and (instrument is None or third_load < instrument):
            return (third_load, "wafer_slots_exhausted"), None
    if instrument is not None:
        return (instrument, "instrument_still_loaded"), None
    # Each component of the tuple is the handoff order on one instrument.
    order = tuple(tuple(a for a, _ in sorted(holds, key=lambda h: position[h[0]]))
                  for holds in instruments)
    return None, order


class MountedInstruments(unittest.TestCase):
    def test_cross_calibration(self):
        asyncio.run(self.compare("15M", CalibrationFab, (), {
            "complete": 469, "instrument_still_loaded": 8771,
        }))

    def test_two_wafer_slots(self):
        asyncio.run(self.compare("15H", ReworkFab, SCANS, {
            "complete": 433, "instrument_still_loaded": 2087, "wafer_slots_exhausted": 6720,
        }))

    async def compare(self, task, world, scans, expected_counts):
        orders = set()
        outcomes = Counter()
        two_slot_completions = 0
        for schedule in schedules(tuple(map(len, FABRICATION))):
            sim = world()
            sim.set_scenario_depth(0)
            sim._delay_multiplier = 0
            tools = load_tools(task, sim=sim)
            streams = [iter(steps) for steps in FABRICATION]
            fabrication = tuple(next(streams[role]) for role in schedule)
            predicted, order = mounted_intervals(task, fabrication)
            calls = chain(fabrication, REPORTS, (VALIDATE,), scans, FINISH)
            peak = 0
            for index, (tool, agent, field, name) in enumerate(calls, 1):
                result = await tools.call(tool, agent_id=agent, **{field: name})
                if not result.success:
                    reason = result.data["status"]
                    self.assertEqual((index, reason), predicted, schedule)
                    self.assertTrue(sim.violations, schedule)
                    self.assertFalse(sim.is_complete(), schedule)
                    outcomes[reason] += 1
                    break
                if task == "15H":
                    peak = max(peak, len(sim._occupied_slots()))
            else:
                self.assertIsNone(predicted, schedule)
                self.assertTrue(sim.is_complete(), schedule)
                self.assertFalse(sim.violations, schedule)
                self.assertEqual(len(sim.events), 22 + len(scans))
                outcomes["complete"] += 1
                orders.add(order)
                two_slot_completions += peak == 2
        self.assertEqual(outcomes, expected_counts)
        self.assertEqual(len(orders), 9)
        if task == "15H":
            self.assertEqual(two_slot_completions, 427)
