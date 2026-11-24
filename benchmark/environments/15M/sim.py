"""Score cross-calibration against the actual wafer held in each instrument."""

import json
from pathlib import Path

from benchmark.tools.sim_wafer import CrossCalibratedFab as _CrossCalibratedFab


class CrossCalibrationFabSim(_CrossCalibratedFab):
    metadata = json.loads((Path(__file__).resolve().parents[2] /
                           "descriptions/15M/metadata.json").read_text())
