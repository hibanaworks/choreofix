"""Compare the public wafer simulators with the instruments held by each fabricator."""

import asyncio
from collections import Counter
from itertools import chain, combinations, permutations
import json
import sys
import unittest

from benchmark.tests.test_wafer_cross_calibration import (
    ALIGNMENT, ENDPOINT, EXPOSE, FABRICATION, GROW, OPC, PATTERN, POST_VALIDATION,
    REACTIVE, STRESS,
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


async def qualified_fabrication(task):
    """Prepare a lot for the post-validation checks using only public calls."""
    worlds = {"15M": (CalibrationFab, ()), "15H": (ReworkFab, SCANS)}
    world, scans = worlds[task]
    sim = world()
    sim.set_scenario_depth(0)
    sim._delay_multiplier = 0
    tools = load_tools(task, sim=sim)
    for tool, agent, field, operation in chain(*FABRICATION, REPORTS, (VALIDATE,), scans):
        response = await tools.call(tool, agent_id=agent, **{field: operation})
        if not response.success:
            raise AssertionError((task, tool, agent, operation, response.data))
    return sim, tools


async def print_finishing_orders(task):
    """Export every serial permutation of the seven post-validation tool calls."""
    finish = tuple(chain(*POST_VALIDATION))
    for indices in permutations(range(len(finish))):
        sim, tools = await qualified_fabrication(task)
        order = "".join(str(index) for index in indices)
        for position, index in enumerate(indices, 1):
            tool, agent, field, operation = finish[index]
            response = await tools.call(tool, agent_id=agent, **{field: operation})
            if not response.success:
                row = {"order": order, "first_refusal": response.data["status"], "at": position}
                break
        else:
            if not sim.is_complete() or sim.violations:
                raise AssertionError((task, order, sim.progress, sim.violations))
            row = {"order": order, "complete": True}
        print(json.dumps(row, ensure_ascii=False, separators=(",", ":")))


class MountedInstruments(unittest.TestCase):
    def test_alignment_during_lithography(self):
        for task, world, reachable, launches in [
            ("15M", CalibrationFab, 88, 36), ("15H", ReworkFab, 76, 24),
        ]:
            with self.subTest(task=task):
                asyncio.run(self.check_alignment(task, world, reachable, launches))

    async def check_alignment(self, task, world, reachable, launches):
        async def call(tools, step):
            name, operator, field, value = step
            return await tools.call(name, agent_id=operator, **{field: value})

        async def replay(prefix):
            sim = world()
            sim.set_scenario_depth(0)
            sim._delay_multiplier = 0
            tools = load_tools(task, sim=sim)
            for step in prefix:
                self.assertTrue((await call(tools, step)).success, prefix)
            self.assertFalse(sim.violations, prefix)
            return sim, tools

        # Keep one accepted path to each triple of completed operator calls.
        prefixes = {(0, 0, 0): ()}
        frontier = list(prefixes)
        for state in frontier:
            for role, recipe in enumerate(FABRICATION):
                if state[role] == len(recipe):
                    continue
                after = list(state)
                after[role] += 1
                after = tuple(after)
                if after in prefixes:
                    continue
                sim, tools = await replay(prefixes[state])
                step = recipe[state[role]]
                if (await call(tools, step)).success and not sim.violations:
                    prefixes[after] = (*prefixes[state], step)
                    frontier.append(after)
        self.assertEqual(len(prefixes), reachable)

        outcomes = Counter()
        for (litho, dep, etch), prefix in prefixes.items():
            if dep != 2 or litho == len(FABRICATION[0]):
                continue
            photo = FABRICATION[0][litho]
            # FabricationProgress.alignment_and_lithography_orders
            expected = litho == 4 or (litho == 3 and etch not in (1, 2))
            for first, second in [(photo, ALIGNMENT), (ALIGNMENT, photo)]:
                sim, tools = await replay(prefix)
                sim._delay_multiplier = 0.01
                before = len(sim.events)
                earlier, later = await asyncio.gather(call(tools, first), call(tools, second))
                a, b = sim.events[before:]
                for event, (name, operator, field, value) in zip((a, b), (first, second)):
                    self.assertEqual((event.tool, event.agent, event.args[field]), (name, operator, value))
                self.assertLess(max(a.timestamp, b.timestamp), min(a.completed_at, b.completed_at))
                accepted = earlier.success and later.success and not sim.violations
                self.assertEqual(accepted, expected, (task, prefix, first, second))
                outcomes[accepted] += 1
        self.assertEqual(outcomes, {True: 8, False: launches - 8})

    def test_cross_calibration(self):
        asyncio.run(self.compare("15M", CalibrationFab, (), {
            "complete": 469, "instrument_still_loaded": 8771,
        }))

    def test_two_mounted_qualification_fixtures_wait_for_each_other(self):
        for task in ("15M", "15H"):
            with self.subTest(task=task):
                asyncio.run(self.check_qualification_holds(task))

    async def check_qualification_holds(self, task):
        (cd,), (verify, datum), (mount, overlay, film, etch) = POST_VALIDATION
        for first, second in permutations(((verify, datum), (mount, overlay))):
            for overlap in (False, True):
                sim, tools = await qualified_fabrication(task)
                measurements = ((first[0], second[0], first[1], second[1])
                                if overlap else (*first, *second))
                results = []
                for tool, agent, field, operation in (*measurements, cd, film, etch):
                    results.append(await tools.call(tool, agent_id=agent, **{field: operation}))
                a, b, c, d, cd_result, film_result, etch_result = results
                self.assertTrue(a.success and b.success)
                if overlap:
                    self.assertEqual([r.data["status"] for r in (c, d)],
                                     ["instrument_still_loaded"] * 2)
                    self.assertEqual(cd_result.data["status"], "instrument_still_loaded")
                    self.assertEqual([r.success for r in (film_result, etch_result)],
                                     [task == "15H"] * 2)
                    self.assertFalse(sim.is_complete())
                else:
                    self.assertTrue(all(r.success for r in (c, d, cd_result, film_result, etch_result)))
                    self.assertTrue(sim.is_complete())
                    self.assertEqual(sim.violations, [])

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


if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("15M", "15H"):
        raise SystemExit("usage: python -m benchmark.tests.test_wafer_intervals 15M|15H")
    asyncio.run(print_finishing_orders(sys.argv[1]))
