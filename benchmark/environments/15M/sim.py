"""Score cross-calibration against the actual wafer held in each instrument."""

import json
from pathlib import Path

from benchmark.tools.sim_wafer import (
    DOSE, ENDPOINT, ETCH_RATE, EXPOSE, GROW, IN_SITU, OVERLAY, PATTERN, PROCESS_INPUTS,
    PROFILE, RATE, REACTIVE, THICKNESS, VALIDATE, VERIFY, WaferFab,
)

_OPC = ("LITHOGRAPHER", "run_etch_process", "read_etch_profile_sensors")
_ALIGNMENT = ("DEPOSITOR", "run_stepper_exposure", "read_alignment_sensors")
_STRESS = ("ETCHER", "run_deposition", "read_film_stress_sensors")
_REFERENCE = ("DEPOSITOR", "run_stepper_exposure", "read_reference_datum")
_IN_SITU_CD = ("LITHOGRAPHER", "run_metrology_measurement", "cd_measurement")


class CrossCalibrationFabSim(WaferFab):
    metadata = json.loads((Path(__file__).resolve().parents[2] /
                           "descriptions/15M/metadata.json").read_text())
    inputs = {
        **PROCESS_INPUTS,
        _OPC: (DOSE,), _ALIGNMENT: (RATE,), _STRESS: (ETCH_RATE,),
        PATTERN: (EXPOSE, _OPC), THICKNESS: (GROW, _ALIGNMENT), PROFILE: (REACTIVE, _STRESS),
        _IN_SITU_CD: (VALIDATE,), _REFERENCE: (),
    }
    in_situ = {**IN_SITU, _OPC: EXPOSE, _ALIGNMENT: GROW, _STRESS: REACTIVE, _REFERENCE: VERIFY}
    unload_after = {_OPC, _ALIGNMENT, _STRESS, ENDPOINT, OVERLAY, _REFERENCE}
