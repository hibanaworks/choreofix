"""Exercise 15H through the five original tools under the common scorer."""

import asyncio
import importlib
import itertools
import unittest

from benchmark.tests.test_wafer_cross_calibration import FABRICATION, POST_VALIDATION
from benchmark.tests.test_wafer_fabrication import REPORTS, VALIDATE
from benchmark.tools import load_tools
from benchmark.tools.sim_base import FailureSpec

Fab = importlib.import_module("benchmark.environments.15H.sim").SemiconductorFabReworkSim
SCANS = tuple((tool, "INTEGRATION_ENGINEER", "process", "contamination_scan") for tool in
              ("run_stepper_exposure", "run_deposition", "run_etch_process"))
INVESTIGATION = (("check_monitoring", "PROCESS_CONTROLLER", "check_type", "yield_investigation"),
                 ("run_metrology_measurement", "PROCESS_CONTROLLER", "measurement", "yield_halt_measurement"))
FINISH = tuple(itertools.chain.from_iterable(POST_VALIDATION))


class WaferRework(unittest.IsolatedAsyncioTestCase):
    def start(self, scenario=None):
        self.sim = Fab(scenario)
        self.sim._delay_multiplier = 0
        if scenario is None:
            self.sim.set_scenario_depth(0)
        self.tools = load_tools("15H", sim=self.sim)

    async def call(self, step):
        tool, role, field, name = step
        return await self.tools.call(tool, agent_id=role, **{field: name})

    async def perform(self, *steps):
        results = []
        for step in steps:
            result = await self.call(step)
            self.assertTrue(result.success, (step, result.data))
            results.append(result.data["receipt"])
        return results

    async def test_lot_scan_keeps_independent_orders_and_names_all_three_readings(self):
        for fabrication, reports, scans in itertools.product(itertools.permutations(FABRICATION),
                itertools.permutations(REPORTS), itertools.permutations(SCANS)):
            self.start()
            await self.perform(*itertools.chain(*fabrication), *reports, VALIDATE)
            readings = await self.perform(*scans)
            await self.perform(*FINISH)
            mount = next(e for e in self.sim.events if e.result.get("process") == "overlay_alignment")
            self.assertCountEqual(mount.result["inputs"], readings)
            self.assertTrue(self.sim.is_complete())
            self.assertEqual(self.sim.violations, [])

    async def test_reports_scans_and_qualification_cannot_be_retroactive(self):
        fabrication = tuple(itertools.chain(*FABRICATION))
        for steps in ((*SCANS, *fabrication, *REPORTS, VALIDATE, *FINISH),
                      (*fabrication, VALIDATE, *REPORTS, *SCANS, *FINISH),
                      (*fabrication, *REPORTS, VALIDATE, *FINISH, *SCANS),
                      (*fabrication, *REPORTS, VALIDATE, *SCANS[:2], *FINISH)):
            self.start()
            for step in steps:
                await self.call(step)
            self.assertFalse(self.sim.is_complete())
            self.assertTrue(self.sim.violations)

    async def test_first_report_can_finish_before_another_wafer_starts(self):
        for order in itertools.permutations(range(3)):
            self.start()
            reports = []
            for i in order:
                await self.perform(*FABRICATION[i])
                receipt, = await self.perform(REPORTS[i])
                reports.append(receipt)
            await self.perform(VALIDATE)
            self.assertCountEqual(self.sim.events[-1].result["inputs"], reports)
            await self.perform(*SCANS, *FINISH)
            self.assertTrue(self.sim.is_complete())
            self.assertEqual(self.sim.violations, [])

    async def test_failed_measurement_requires_reworking_only_its_wafer(self):
        for i, report in enumerate(REPORTS):
            self.start("metro_fail")
            await self.perform(*itertools.chain(*FABRICATION))
            failure = await self.call(report)
            self.assertFalse(failure.success)
            self.assertEqual(failure.data["status"], "measurement_failed")
            await self.perform(*(other for other in REPORTS if other != report))
            self.assertEqual((await self.call(report)).data["status"], "missing_wafer_result")
            self.assertFalse((await self.call(VALIDATE)).success)
            await self.perform(*FABRICATION[i])
            fresh = await self.call(report)
            self.assertTrue(fresh.success)
            self.assertNotEqual(failure.data["wafer_loads"], fresh.data["wafer_loads"])
            await self.perform(VALIDATE, *SCANS, *FINISH)
            self.assertTrue(self.sim.is_complete())

    async def test_halt_reads_clear_the_same_lot_in_either_order(self):
        for order in itertools.permutations(INVESTIGATION):
            for mandatory in (False, True):
                self.start("yield_halt" if mandatory else None)
                await self.perform(*itertools.chain(*FABRICATION), *REPORTS)
                cross = await self.call(VALIDATE)
                self.assertEqual(cross.success, not mandatory)
                if mandatory:
                    self.assertFalse((await self.call(VALIDATE)).success)
                first, = await self.perform(order[0])
                self.assertFalse((await self.call(FABRICATION[1][0])).success)
                self.assertFalse((await self.call(SCANS[0])).success)
                self.assertFalse(self.sim.is_complete())
                second, = await self.perform(order[1])
                self.assertIn(first, self.sim.events[-1].result["inputs"])
                await self.perform(*SCANS)
                self.assertCountEqual(self.sim.events[-1].result["inputs"], [first, second])
                await self.perform(*FINISH)
                self.assertTrue(self.sim.is_complete())
                self.assertEqual(self.sim.progress["monitoring_checks"]["PROCESS_CONTROLLER_cross_reference"],
                                 not mandatory)

    async def test_two_wafer_slots_last_until_processing_a_wafer_finishes(self):
        self.start()
        lithography, film, etch = FABRICATION
        await self.perform(*lithography[:3], *film[:2])
        self.assertEqual((await self.call(etch[0])).data["status"], "wafer_slots_exhausted")
        await self.perform(film[-1], *etch, *lithography[3:], *REPORTS, VALIDATE, *SCANS, *FINISH)
        self.assertTrue(self.sim.is_complete())

    async def test_an_in_situ_read_cannot_release_an_unfinished_etch(self):
        self.start()
        lithography, film, etch = FABRICATION
        await self.perform(*lithography[:3], *film[:2])
        self.sim._delay_multiplier = .08
        transfer = asyncio.create_task(self.call(lithography[3]))
        await asyncio.sleep(0)
        self.sim._delay_multiplier = 0
        await self.perform(lithography[4])
        self.assertFalse(transfer.done())
        self.assertEqual(len(self.sim._occupied_slots()), 2)
        self.assertTrue((await transfer).success)
        await self.perform(etch[0])

    async def test_later_failed_validation_reopens_an_already_scored_lot(self):
        self.start()
        await self.perform(*itertools.chain(*FABRICATION), *REPORTS, VALIDATE, *SCANS, *FINISH)
        self.assertTrue(self.sim.is_complete())
        self.sim._failure_specs.append(FailureSpec(tool_name=VALIDATE[0], agent_id=VALIDATE[1], call_index=1))
        self.assertFalse((await self.call(VALIDATE)).success)
        self.assertFalse(self.sim.is_complete())
        self.assertFalse(self.sim.progress["monitoring_checks"]["PROCESS_CONTROLLER_cross_reference"])
        await self.perform(*INVESTIGATION)
        self.assertFalse(self.sim.is_complete())
        await self.perform(*SCANS, *FINISH)
        self.assertTrue(self.sim.is_complete())

    async def test_mounted_wafer_can_leave_before_investigation_takes_the_station(self):
        for order in itertools.permutations(INVESTIGATION):
            self.start()
            mount, datum = POST_VALIDATION[1]
            await self.perform(*itertools.chain(*FABRICATION), *REPORTS, VALIDATE, mount)
            self.sim._failure_specs.append(FailureSpec(VALIDATE[0], VALIDATE[1], call_index=1))
            failed = await self.call(VALIDATE)
            self.assertFalse(failed.success)
            self.assertEqual((await self.call(order[0])).data["status"], "instrument_still_loaded")
            self.assertFalse((await self.call(SCANS[0])).success)
            await self.perform(datum)
            await self.perform(order[0])
            self.assertIn(failed.data["receipt"], self.sim.events[-1].result["inputs"])
            self.assertFalse((await self.call(mount)).success)
            await self.perform(order[1], *SCANS, *FINISH)
            self.assertTrue(self.sim.is_complete())

    async def test_scan_holds_all_three_chambers_for_the_duration_of_the_call(self):
        self.start()
        await self.perform(*itertools.chain(*FABRICATION), *REPORTS, VALIDATE)
        self.sim._delay_multiplier = .04
        reading = asyncio.create_task(self.call((*SCANS[0][:3], "Contamination Scan")))
        await asyncio.sleep(0)
        self.assertFalse(reading.done())
        growth = await self.call(FABRICATION[1][0])
        self.assertFalse(growth.success)
        self.assertEqual(growth.data["status"], "instrument_busy")
        self.assertNotIn("wafer_loads", growth.data)
        self.assertTrue((await reading).success)
        self.assertTrue(any(v.violation_type == "concurrent_resource_use" and "DEP_CHAMBER" in v.message
                            for v in self.sim.violations))
        await self.perform(*FABRICATION[1], REPORTS[1], VALIDATE, *SCANS[1:])
        self.assertFalse((await self.call(POST_VALIDATION[2][0])).success)
        await self.perform(SCANS[0], *FINISH)
        self.assertTrue(self.sim.is_complete())
