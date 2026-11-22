"""Score wafer fabrication from actual processing and measurement receipts."""

import json
from pathlib import Path

from benchmark.tools.sim_wafer import PROCESS_INPUTS, VALIDATE, WaferFab


class SemiconductorFabSim(WaferFab):
    metadata = json.loads((Path(__file__).resolve().parents[2] /
                           "descriptions/15E/metadata.json").read_text())
    inputs = {**PROCESS_INPUTS, ("LITHOGRAPHER", "run_metrology_measurement", "alignment_check"): (VALIDATE,)}
