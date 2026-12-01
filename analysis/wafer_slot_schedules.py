"""Emit the 15M or 15H common scorer's verdict for every fabrication interleaving."""

import asyncio
from itertools import chain
import json
import sys

from benchmark.tests.test_wafer_cross_calibration import FABRICATION, Fab as CalibrationFab
from benchmark.tests.test_wafer_rework import FINISH, REPORTS, SCANS, VALIDATE, Fab as ReworkFab
from benchmark.tools import load_tools


def schedules(remaining, prefix=()):
    if not any(remaining):
        yield prefix
    for role, count in enumerate(remaining):
        if count:
            rest = (*remaining[:role], count - 1, *remaining[role + 1:])
            yield from schedules(rest, (*prefix, role))


async def main(task):
    world, scans = {
        "15M": (CalibrationFab, ()),
        "15H": (ReworkFab, SCANS),
    }[task]
    for schedule in schedules(tuple(map(len, FABRICATION))):
        sim = world()
        sim.set_scenario_depth(0)
        sim._delay_multiplier = 0
        tools = load_tools(task, sim=sim)
        streams = [iter(steps) for steps in FABRICATION]
        fabrication = (next(streams[role]) for role in schedule)
        calls = chain(fabrication, REPORTS, (VALIDATE,), scans, FINISH)
        peak = 0
        row = {"order": "".join(map(str, schedule))}
        for index, (tool, agent, field, name) in enumerate(calls, 1):
            result = await tools.call(tool, agent_id=agent, **{field: name})
            if not result.success:
                assert sim.violations and not sim.is_complete()
                row.update(first_refusal=result.data["status"], at=index)
                break
            if task == "15H":
                peak = max(peak, len(sim._occupied_slots()))
        else:
            assert sim.is_complete() and not sim.violations and len(sim.events) == 22 + len(scans)
            row["complete"] = True
        if task == "15H":
            row["peak"] = peak
        print(json.dumps(row, separators=(",", ":")))


if __name__ == "__main__":
    if sys.argv[1:] not in (["15M"], ["15H"]):
        raise SystemExit("usage: python -m analysis.wafer_slot_schedules {15M|15H}")
    asyncio.run(main(sys.argv[1]))
