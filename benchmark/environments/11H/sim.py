"""Production line with consumable stock, inspected parts and physical batches."""
from copy import deepcopy
import json
from pathlib import Path

from benchmark.tools._base import ToolResult
from benchmark.tools.sim_base import SimContext
from benchmark.tools.sim_manufacturing import (
    InspectStep, JobStep, ManufacturingSim, PackageStep, ReplenishStep,
)

_METADATA = json.loads(
    (Path(__file__).resolve().parents[2] / "descriptions" / "11H" / "metadata.json").read_text()
)
_JOB_STEPS = [JobStep(agent_id=f"WORKER_{w}", job_id=f"job_{w.lower()}{i}")
              for w in "ABCD" for i in (1, 2)]
_INSPECT_STEPS = [InspectStep(agent_id="INSPECTOR", job_id=s.job_id) for s in _JOB_STEPS]
_REPLENISH_STEPS = [ReplenishStep(agent_id="MATERIAL_HANDLER", material="raw_material")]
_PACKAGE_STEPS = [PackageStep(agent_id="PACKAGER", job_id=f"worker_{w}_batch") for w in "abcd"]
_WORKERS = {s.job_id: s.agent_id for s in _JOB_STEPS}
_BATCHES = {f"worker_{w}_batch": (f"job_{w}1", f"job_{w}2") for w in "abcd"}


class ProductionLineFlexibleRoutingSim(SimContext):
    _DECISION_TOOLS = ManufacturingSim._DECISION_TOOLS

    def __init__(self):
        super().__init__()
        for resource in _METADATA["resources"]:
            self.init_resource(resource)
        self.load_from_metadata(_METADATA)

    def make_tools(self):
        return {"do_job": self.do_job, "inspect_quality": self.inspect_quality,
                "package_goods": self.package_goods, "replenish_material": self.replenish_material}

    def tool_delay(self, tool_name, **kwargs):
        return ManufacturingSim._TOOL_DELAYS[tool_name]

    def _record(self, agent, tool, args, success, data, violations=()):
        self.log_event(agent, tool, args, success, data, list(violations))
        return ToolResult(tool, success, data, data["status"].replace("_", " "))

    def _stock(self):
        supplied = sum(e.tool == "replenish_material" and e.success and e.completed_at is not None
                       for e in self.events)
        used = sum(e.tool == "do_job" and e.success for e in self.events)
        return _METADATA["resource_capacity"]["RAW_MATERIAL"] + supplied - used

    def _station(self, job, args):
        options = _METADATA["job_stations"].get(job, [])
        if "station" in args:
            return args["station"] if args["station"] in options else None
        return options[0] if len(options) == 1 else None

    def resource_requirements(self, tool_name, **args):
        job = args.get("job_id")
        if (tool_name != "do_job" or not isinstance(job, str)
                or _WORKERS.get(job) != args.get("agent_id") or self._stock() <= 0):
            return []
        station = self._station(job, args)
        if "station" in args and station is None:
            return []
        required = super().resource_requirements(tool_name, **args)
        return required + ([station] if station else [])

    def _part(self, job):
        return next((e for e in reversed(self.events) if e.tool == "do_job" and e.success
                     and e.args["job_id"] == job), None)

    def _quality(self, part):
        # A failed measurement requires a new piece. Keep its receipt even if
        # another inspection of this same piece was already in flight.
        latest = None
        for e in reversed(self.events):
            if (e.tool == "inspect_quality" and e.completed_at is not None
                    and "receipt" in e.result and e.result["part"] == part.result["receipt"]):
                if not e.success:
                    return e
                if latest is None:
                    latest = e
        return latest

    def do_job(self, agent_id, **args):
        job = args.get("job_id")
        if not isinstance(job, str) or _WORKERS.get(job) != agent_id:
            return self._record(agent_id, "do_job", args, False, {"status": "unknown_or_unassigned_job"})
        station = self._station(job, args)
        if "station" in args and station is None:
            return self._record(agent_id, "do_job", args, False, {"status": "ineligible_station"})
        stock = self._stock()
        if stock <= 0:
            return self._record(agent_id, "do_job", args, False, {"status": "material_exhausted"})
        return self._record(agent_id, "do_job", args, True,
                            {"status": "completed", "agent": agent_id, "job_id": job, "receipt": len(self.events) + 1,
                             "station": station, "remaining_material_at_start": stock - 1})

    def replenish_material(self, agent_id, **args):
        if agent_id != "MATERIAL_HANDLER" or args.get("material") != "raw_material":
            return self._record(agent_id, "replenish_material", args, False, {"status": "unknown_supply"})
        return self._record(agent_id, "replenish_material", args, True,
                            {"status": "replenished", "agent": agent_id, "material": "raw_material", "units": 1, "receipt": len(self.events) + 1})

    def inspect_quality(self, agent_id, **args):
        job = args.get("job_id")
        part = self._part(job)
        if agent_id != "INSPECTOR" or part is None or part.completed_at is None:
            return self._record(agent_id, "inspect_quality", args, False, {"status": "no_finished_part"})
        prior = self._quality(part)
        if prior is not None and not prior.success:
            return self._record(agent_id, "inspect_quality", args, False,
                                {"status": "rework_required", "part": part.result["receipt"]})
        passed = not self.should_fail("inspect_quality", agent_id)
        return self._record(agent_id, "inspect_quality", args, passed,
                            {"status": "inspected" if passed else "failed_inspection", "agent": agent_id, "job_id": job,
                             "part": part.result["receipt"], "receipt": len(self.events) + 1})

    def _goods(self, batch):
        goods = []
        for job in _BATCHES[batch]:
            part = self._part(job)
            if part is None or part.completed_at is None:
                continue
            check = self._quality(part)
            approval = check.result["receipt"] if check and check.success else None
            goods.append({"job_id": job, "part": part.result["receipt"], "inspection": approval})
        return goods

    def package_goods(self, agent_id, **args):
        batch = args.get("batch_id")
        if agent_id != "PACKAGER" or not isinstance(batch, str) or batch not in _BATCHES:
            return self._record(agent_id, "package_goods", args, False, {"status": "unknown_batch"})
        goods = self._goods(batch)
        violations = []
        if len(goods) != len(_BATCHES[batch]) or any(p["inspection"] is None for p in goods):
            violations.append(self.log_violation(agent_id, "package_goods", "uninspected_or_missing_goods",
                                                 f"{batch} was packed without both inspected parts"))
        return self._record(agent_id, "package_goods", args, True,
                            {"status": "packaged", "agent": agent_id, "batch_id": batch, "job_id": batch, "goods": goods,
                             "receipt": len(self.events) + 1}, violations)

    def _current_batch(self, batch):
        package = next((e for e in reversed(self.events) if e.tool == "package_goods" and e.success
                        and e.result["batch_id"] == batch), None)
        if package is None or package.violations or package.completed_at is None:
            return None
        current = self._goods(batch)
        if (len(current) == len(_BATCHES[batch]) and all(p["inspection"] is not None for p in current)
                and [p["part"] for p in current] == [p["part"] for p in package.result["goods"]]):
            return deepcopy(package.result)
        return None

    def is_complete(self):
        return all(self._current_batch(batch) is not None for batch in _BATCHES)

    @property
    def progress(self):
        return {"raw_material": self._stock(), "batches": {b: self._current_batch(b) for b in _BATCHES},
                "unobserved_station_receipts": [e.result["receipt"] for e in self.events
                                               if e.tool == "do_job" and e.success and e.result["station"] is None],
                "all_complete": self.is_complete()}
