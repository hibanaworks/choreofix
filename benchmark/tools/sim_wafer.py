"""Score wafer fabrication from actual processing and measurement receipts."""

from functools import partial

from benchmark.tools._base import ToolResult
from benchmark.tools.sim_base import SimContext
from benchmark.tools.sim_semiconductor import SemiconductorSim as _SemiconductorSim

_STEPPER = "run_stepper_exposure"
_DEP = "run_deposition"
_ETCH = "run_etch_process"
_METRO = "run_metrology_measurement"
_MONITOR = "check_monitoring"
_TOOLS = {
    _STEPPER: ("process", "stepper_processes", "stepper process complete"),
    _DEP: ("process", "depositions", "deposition complete"),
    _ETCH: ("process", "etch_processes", "etch process complete"),
    _METRO: ("measurement", "metrology_measurements", "measurement complete"),
    _MONITOR: ("check_type", "monitoring_checks", "monitoring check complete"),
}

EXPOSE = ("LITHOGRAPHER", _STEPPER, "photo_exposure")
DOSE = ("LITHOGRAPHER", _MONITOR, "exposure_dose")
PATTERN = ("LITHOGRAPHER", _ETCH, "pattern_transfer_etch")
ENDPOINT = ("LITHOGRAPHER", _MONITOR, "etch_endpoint")
GROW = ("DEPOSITOR", _DEP, "cvd_growth")
RATE = ("DEPOSITOR", _MONITOR, "deposition_rate")
REACTIVE = ("ETCHER", _ETCH, "reactive_ion_etch")
ETCH_RATE = ("ETCHER", _MONITOR, "etch_rate")
CD = ("METROLOGY_ENGINEER", _METRO, "cd_measurement")
THICKNESS = ("METROLOGY_ENGINEER", _METRO, "thickness_measurement")
PROFILE = ("METROLOGY_ENGINEER", _METRO, "profile_measurement")
VALIDATE = ("PROCESS_CONTROLLER", _MONITOR, "cross_reference")
VERIFY = ("DEPOSITOR", _METRO, "thickness_verification")
MOUNT = ("INTEGRATION_ENGINEER", _STEPPER, "overlay_alignment")
OVERLAY = ("INTEGRATION_ENGINEER", _METRO, "overlay_alignment")
INTEGRITY = ("INTEGRATION_ENGINEER", _DEP, "film_integrity_check")
UNIFORMITY = ("INTEGRATION_ENGINEER", _ETCH, "etch_uniformity_check")
_SPOT_CHECKS = {INTEGRITY, UNIFORMITY}
_FAILURES = {_ETCH: "etch_failed", _METRO: "measurement_failed", _MONITOR: "check_failed"}

# Independent wafers consume only their own material and reports.
PROCESS_INPUTS = {
    EXPOSE: (), DOSE: (), PATTERN: (EXPOSE, DOSE), ENDPOINT: (),
    GROW: (), RATE: (), REACTIVE: (), ETCH_RATE: (),
    CD: (PATTERN, ENDPOINT), THICKNESS: (GROW, RATE), PROFILE: (REACTIVE, ETCH_RATE),
    VALIDATE: (CD, THICKNESS, PROFILE), VERIFY: (VALIDATE,),
    MOUNT: (VALIDATE,), OVERLAY: (), INTEGRITY: (MOUNT, OVERLAY), UNIFORMITY: (MOUNT, OVERLAY),
}
IN_SITU = {DOSE: EXPOSE, ENDPOINT: PATTERN, RATE: GROW, ETCH_RATE: REACTIVE, OVERLAY: MOUNT}


class WaferFab(SimContext):
    in_situ = IN_SITU
    unload_after = frozenset(IN_SITU)

    def __init__(self, scenario=None):
        super().__init__()
        self._loads = frozenset(self.in_situ.values())
        for instrument in self.metadata["resources"]:
            self.init_resource(instrument)
        self.load_from_metadata(self.metadata)
        if scenario:
            self.configure_scenario(scenario)

    def make_tools(self):
        return {tool: partial(self._operate, tool) for tool in _TOOLS}

    def tool_delay(self, tool_name, **kwargs):
        return _SemiconductorSim._TOOL_DELAYS[tool_name]

    def _evidence(self):
        """Read instrument loads and the results that still describe those wafers."""
        latest_load = {}
        unloaded = set()
        results = {}
        for event in self._events:
            if not event.success:
                continue
            key = (event.agent, event.tool, event.result[_TOOLS[event.tool][0]])
            if key in self._loads:
                latest_load[key] = event
            if event.completed_at is not None:
                results[key] = event
                if key in self.unload_after:
                    unloaded.add(event.result["inputs"][0])
        versions = {key[2]: event.result["receipt"] for key, event in latest_load.items()}
        current = {key: event for key, event in results.items()
                   if versions.items() >= event.result["wafer_loads"].items()}
        return latest_load, unloaded, current

    def _material_inputs(self, key, current):
        sources = self.inputs[key]
        if any(source not in current for source in sources):
            return [], "missing_wafer_result"
        return [current[source] for source in sources], None

    def _operate(self, tool, agent_id, **args):
        field, _, status = _TOOLS[tool]
        name = args.get(field)
        key = (agent_id, tool, self._normalize(name) if isinstance(name, str) else None)
        loads, unloaded, current = self._evidence()
        inputs = []
        violations = []
        error = None
        if key not in self.inputs or set(args) != {field}:
            error = "unknown_wafer_operation"
        elif (key in _SPOT_CHECKS or key == MOUNT) and any(
            e.success and e.completed_at is None
            and (e.agent, e.tool, e.result[_TOOLS[e.tool][0]]) in _SPOT_CHECKS for e in self._events
        ):
            error = "reference_wafer_busy"
        else:
            resources = self.resource_requirements(tool, agent_id=agent_id, **args)
            for load in loads.values():
                if load.completed_at is not None and load.result["receipt"] in unloaded:
                    continue
                fixtures = self.resource_requirements(load.tool, agent_id=load.agent, **load.args)
                if any(fixture in resources for fixture in fixtures):
                    error = "instrument_still_loaded"
                    break
            # A load replaces the instrument's wafer. Keep the current contents
            # until an accepted operation on the instrument has finished.
            if not error and key in self._loads and any(
                event.success and event.completed_at is None
                and any(fixture in resources for fixture in self.resource_requirements(
                    event.tool, agent_id=event.agent, **event.args
                ))
                for event in self._events
            ):
                error = "instrument_busy"
        if not error and key in self.in_situ:
            load = loads.get(self.in_situ[key])
            if load is None or load.result["receipt"] in unloaded:
                error = "wafer_not_loaded"
            else:
                inputs.append(load)
        if not error:
            material, error = self._material_inputs(key, current)
            inputs.extend(material)
        if error:
            # The registry already records this overlap as concurrent_resource_use.
            if error != "instrument_busy":
                violations.append(self.log_violation(agent_id, tool, error, f"{error}: {name}"))
            data = {field: name, "engineer": agent_id, "status": error}
        else:
            receipt = len(self._events) + 1
            versions = {wafer: version for entry in inputs
                        for wafer, version in entry.result["wafer_loads"].items()}
            if tool in _FAILURES and self.should_fail(tool, agent_id):
                error = _FAILURES[tool]
            elif key in self._loads:
                versions[key[2]] = receipt
            data = {field: key[2], "engineer": agent_id, "status": error or status,
                    "receipt": receipt, "inputs": [e.result["receipt"] for e in inputs],
                    "wafer_loads": versions}
        self.log_event(agent_id, tool, args, error is None, data, violations)
        return ToolResult(tool_name=tool, success=error is None, data=data, message=data["status"])

    def is_complete(self):
        return self.progress["all_complete"]

    @property
    def progress(self):
        _, _, current = self._evidence()
        scores = {group: {} for _, group, _ in _TOOLS.values()}
        for key in self.inputs:
            agent, tool, name = key
            scores[_TOOLS[tool][1]][f"{agent}_{name}"] = key in current
        scores["all_complete"] = len(current) == len(self.inputs)
        return scores


_OPC = ("LITHOGRAPHER", "run_etch_process", "read_etch_profile_sensors")
_ALIGNMENT = ("DEPOSITOR", "run_stepper_exposure", "read_alignment_sensors")
_STRESS = ("ETCHER", "run_deposition", "read_film_stress_sensors")
_REFERENCE = ("DEPOSITOR", "run_stepper_exposure", "read_reference_datum")
_IN_SITU_CD = ("LITHOGRAPHER", "run_metrology_measurement", "cd_measurement")


class CrossCalibratedFab(WaferFab):
    inputs = {
        **PROCESS_INPUTS,
        _OPC: (DOSE,), _ALIGNMENT: (RATE,), _STRESS: (ETCH_RATE,),
        PATTERN: (EXPOSE, _OPC), THICKNESS: (GROW, _ALIGNMENT), PROFILE: (REACTIVE, _STRESS),
        _IN_SITU_CD: (VALIDATE,), _REFERENCE: (),
    }
    in_situ = {**IN_SITU, _OPC: EXPOSE, _ALIGNMENT: GROW, _STRESS: REACTIVE, _REFERENCE: VERIFY}
    unload_after = {_OPC, _ALIGNMENT, _STRESS, ENDPOINT, OVERLAY, _REFERENCE}
