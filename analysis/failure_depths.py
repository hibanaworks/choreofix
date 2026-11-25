"""Inspect the common simulator's configured failure rules for every scheduled seed."""

from collections import defaultdict
from dataclasses import astuple
from importlib import import_module
import json
from pathlib import Path

from benchmark.tools.sim_base import SimContext


def main():
    benchmark = Path(__file__).resolve().parents[1] / "benchmark"
    conditions = defaultdict(set)
    for matrix in ("matrix.jsonl", "latest-matrix.jsonl"):
        for line in (benchmark / matrix).read_text().splitlines():
            row = json.loads(line)
            conditions[row["task"]].add((row["scenario_depth"], row["seed"]))

    print("task,depth,seed,failure_rules,distinct_schedules_for_task")
    for task in sorted(conditions, key=lambda t: (int(t[:-1]), "EMH".index(t[-1]))):
        module = import_module(f"benchmark.environments.{task}.sim")
        (world,) = (
            cls for cls in vars(module).values()
            if isinstance(cls, type) and cls.__module__ == module.__name__
            and issubclass(cls, SimContext)
        )
        schedules = {}
        for depth, seed in sorted(conditions[task]):
            sim = world()
            sim._seed = seed
            sim.set_scenario_depth(depth)
            schedules[depth, seed] = tuple(astuple(rule) for rule in sim._failure_specs)
        distinct = len(set(schedules.values()))
        for (depth, seed), rules in schedules.items():
            print(f"{task},{depth},{seed},{len(rules)},{distinct}")


if __name__ == "__main__":
    main()
