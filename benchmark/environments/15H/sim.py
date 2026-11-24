"""Grade the wafers, reports and contamination readings that existed at each operation."""

import json
from pathlib import Path

from benchmark.tools.sim_base import FailureScenario, FailureSpec
from benchmark.tools.sim_wafer import (
    CD, ENDPOINT, EXPOSE, GROW, INTEGRITY, MOUNT, OVERLAY, PROFILE, REACTIVE,
    THICKNESS, UNIFORMITY, VALIDATE, VERIFY, CrossCalibratedFab as _CrossCalibratedFab,
)

_INTEGRATOR = "INTEGRATION_ENGINEER"
_SCANS = tuple((_INTEGRATOR, tool, "contamination_scan") for tool in
               ("run_stepper_exposure", "run_deposition", "run_etch_process"))
_HALT = (("PROCESS_CONTROLLER", "check_monitoring", "yield_investigation"),
         ("PROCESS_CONTROLLER", "run_metrology_measurement", "yield_halt_measurement"))
_REPORT_ROOT = {CD: EXPOSE, THICKNESS: GROW, PROFILE: REACTIVE}
_SLOT_RELEASE = {ENDPOINT: EXPOSE,
                 ("DEPOSITOR", "run_stepper_exposure", "read_alignment_sensors"): GROW,
                 ("ETCHER", "run_deposition", "read_film_stress_sensors"): REACTIVE}
_POST = {*_SCANS, MOUNT, OVERLAY, INTEGRITY, UNIFORMITY, VERIFY,
         ("DEPOSITOR", "run_stepper_exposure", "read_reference_datum"),
         ("LITHOGRAPHER", "run_metrology_measurement", "cd_measurement")}


def _operation(event):
    data = event.result
    return event.agent, event.tool, data.get("process", data.get("measurement", data.get("check_type")))


class SemiconductorFabReworkSim(_CrossCalibratedFab):
    metadata = json.loads((Path(__file__).resolve().parents[2] /
                           "descriptions/15H/metadata.json").read_text())
    inputs = {
        **_CrossCalibratedFab.inputs,
        **{scan: (VALIDATE,) for scan in _SCANS},
        **{op: tuple(_REPORT_ROOT) for op in _HALT},
        MOUNT: _SCANS, INTEGRITY: _SCANS, UNIFORMITY: _SCANS,
    }
    _DECISION_TOOLS = {"run_metrology_measurement": 0.3, "run_etch_process": 0.3,
                       "check_monitoring": 0.2}

    _FAILURE_SCENARIOS: dict[str, FailureScenario] = {
        "metro_fail": FailureScenario(
            name="metro_fail",
            failures=[FailureSpec("run_metrology_measurement", "METROLOGY_ENGINEER", call_index=0)],
            description="First metrology measurement fails, triggering rework",
        ),
        "etch_fail": FailureScenario(
            name="etch_fail",
            failures=[FailureSpec("run_etch_process", "ETCHER", call_index=0)],
            description="First etch process fails, triggering rework",
        ),
        "yield_halt": FailureScenario(
            name="yield_halt",
            failures=[FailureSpec("check_monitoring", "PROCESS_CONTROLLER", call_index=0)],
            description="Cross-reference check fails, triggering yield halt investigation",
        ),
    }

    def resource_requirements(self, tool_name, **kwargs):
        operation = self._get_param(kwargs, "process", "measurement", "check_type")
        key = (kwargs.get("agent_id"), tool_name,
               self._normalize(operation) if isinstance(operation, str) else None)
        if key in _SCANS:
            return ["DEP_CHAMBER", "ETCH_CHAMBER", "STEPPER"]
        if key in _HALT:
            return ["MONITOR", "METROLOGY_STATION"]
        if key == ("LITHOGRAPHER", "run_metrology_measurement", "cd_measurement"):
            return ["STEPPER", "METROLOGY_STATION"]
        # A fabrication slot stays occupied between its load and final in-situ reading.
        return [instrument for instrument in super().resource_requirements(tool_name, **kwargs)
                if instrument != "WAFER_SLOTS"]

    def _occupied_slots(self):
        wafers = set()
        for event in self._events:
            if not event.success:
                continue
            key = _operation(event)
            if key in _REPORT_ROOT.values():
                wafers.add(event.result["receipt"])
            elif key in _SLOT_RELEASE and event.completed_at is not None:
                root = _SLOT_RELEASE[key]
                processed = self._events[event.result["inputs"][0] - 1]
                if processed.completed_at is not None:
                    wafers.discard(event.result["wafer_loads"][root[2]])
        return wafers

    def _halt_evidence(self):
        """A failed cross-reference or a voluntary investigation opens a new inspection."""
        origin = None
        readings = {}
        for event in self._events:
            if "receipt" not in event.result:
                continue
            key = _operation(event)
            if key == VALIDATE and not event.success:
                origin, readings = event, {}
            elif key in _HALT:
                if origin is None or _operation(origin) == VALIDATE or len(readings) == len(_HALT):
                    origin, readings = event, {}
                if event.success and event.completed_at is not None:
                    readings[key] = event
        return origin, readings

    def _evidence(self):
        loads, unloaded, current = super()._evidence()
        rejected = set()
        failed_reference = 0
        for event in self._events:
            if event.success or "receipt" not in event.result:
                continue
            operation = _operation(event)
            if operation == VALIDATE:
                failed_reference = event.result["receipt"]
            root = _REPORT_ROOT.get(operation)
            if root is not None:
                rejected.add(event.result["wafer_loads"][root[2]])
        origin, _ = self._halt_evidence()
        for key, result in tuple(current.items()):
            receipt = result.result["receipt"]
            if (rejected.intersection(result.result["wafer_loads"].values())
                    or (key == VALIDATE and receipt < failed_reference)
                    or (origin and key in (_POST | set(_HALT)) and receipt < origin.result["receipt"])):
                del current[key]
        return loads, unloaded, current

    def _material_inputs(self, key, current):
        origin, readings = self._halt_evidence()
        if origin and len(readings) < len(_HALT) and key not in _HALT:
            # A failed cross-reference requests investigation. Its instruments may still
            # hold a wafer. Only the final reading of an existing load can release it.
            if _operation(origin) != VALIDATE or key not in self.unload_after:
                return [], "yield_halt"
        if key in _REPORT_ROOT.values():
            occupied = self._occupied_slots()
            if len(occupied) >= self._resource_capacity["WAFER_SLOTS"]:
                return [], "wafer_slots_exhausted"
        sources = self.inputs[key]
        if VALIDATE in sources and origin and all(k in readings and current.get(k) is readings[k]
                                                  for k in _HALT):
            # Both actual investigation readings can establish clearance for this lot.
            sources = tuple(s for s in sources if s != VALIDATE) + _HALT
        if any(s not in current for s in sources):
            return [], "missing_wafer_result"
        inputs = [current[s] for s in sources]
        if key in _HALT and origin and len(readings) < len(_HALT):
            if origin.completed_at is None:
                return [], "investigation_pending"
            for event in (origin, *readings.values()):
                if event not in inputs:
                    inputs.append(event)
        return inputs, None

    @property
    def progress(self):
        scores = super().progress
        _, _, current = self._evidence()
        origin, readings = self._halt_evidence()
        required = set(self.inputs).difference(_HALT)
        if origin and all(k in readings and current.get(k) is readings[k] for k in _HALT):
            required.discard(VALIDATE)
        scores["all_complete"] = (required.issubset(current) and not self._occupied_slots()
                                  and (origin is None or len(readings) == len(_HALT)))
        return scores
