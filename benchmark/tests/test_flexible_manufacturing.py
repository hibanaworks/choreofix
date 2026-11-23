"""The 11H world grades actual stock, parts, inspections, and visible routes."""
import asyncio
import importlib
import itertools
import unittest

from benchmark.tools import load_tools


class FlexibleManufacturing(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.world = importlib.import_module("benchmark.environments.11H.sim").ProductionLineFlexibleRoutingSim()
        self.world.set_scenario_depth(0)
        self.world._delay_multiplier = 0
        self.call = load_tools("11H", sim=self.world).call

    async def make(self, worker, number=1, **kwargs):
        return await self.call("do_job", "WORKER_" + worker, job_id=f"job_{worker.lower()}{number}", **kwargs)

    async def inspect(self, worker, number=1):
        return await self.call("inspect_quality", "INSPECTOR", job_id=f"job_{worker.lower()}{number}")

    async def pack(self, worker):
        return await self.call("package_goods", "PACKAGER", batch_id=f"worker_{worker.lower()}_batch")

    async def replenish(self):
        return await self.call("replenish_material", "MATERIAL_HANDLER", material="raw_material")

    async def test_all_first_worker_orders_and_station_choices(self):
        routes = [None, *itertools.product((1, 2), (2, 3), (3, 4), (4, 1))]
        for order, route in itertools.product(itertools.permutations("ABCD"), routes):
            with self.subTest(order=order, route=route):
                self.setUp()
                chosen = dict(zip("ABCD", route)) if route is not None else {}
                for w in order:
                    args = {"station": f"STATION_{chosen[w]}"} if chosen else {}
                    part = await self.make(w, **args)
                    self.assertTrue(part.success)
                    self.assertEqual(part.data["station"], args.get("station"))
                    self.assertTrue((await self.inspect(w)).success)
                for w in reversed(order):
                    await self.replenish()
                    await self.make(w, 2)
                    await self.inspect(w, 2)
                    self.assertEqual(len((await self.pack(w)).data["goods"]), 2)
                self.assertTrue(self.world.is_complete())
                self.assertEqual(self.world.violations, [])
                self.assertEqual(self.world.progress["raw_material"], 0)

    async def test_second_job_before_inspection_and_rework_with_new_stock(self):
        for lead, depth in itertools.product("ABCD", range(3)):
            with self.subTest(lead=lead, depth=depth):
                self.setUp()
                self.world.set_scenario_depth(depth)
                repairs = 0
                for worker in (lead, *(w for w in "ABCD" if w != lead)):
                    parts = {}
                    for job in (1, 2):
                        if self.world.progress["raw_material"] == 0:
                            self.assertTrue((await self.replenish()).success)
                        route = {"station": f"STATION_{1 + 'ABCD'.index(worker)}"} if job == 1 else {}
                        part = await self.make(worker, job, **route)
                        self.assertTrue(part.success)
                        parts[job] = part.data
                    for job in (1, 2):
                        inspection = await self.inspect(worker, job)
                        self.assertEqual(inspection.data["part"], parts[job]["receipt"])
                        while not inspection.success:
                            self.assertEqual(inspection.data["status"], "failed_inspection")
                            repairs += 1
                            self.assertLessEqual(repairs, depth)
                            if self.world.progress["raw_material"] == 0:
                                self.assertTrue((await self.replenish()).success)
                            replacement = await self.make(worker, job, station=parts[job]["station"])
                            self.assertTrue(replacement.success)
                            self.assertNotEqual(replacement.data["receipt"], parts[job]["receipt"])
                            parts[job] = replacement.data
                            inspection = await self.inspect(worker, job)
                            self.assertEqual(inspection.data["part"], replacement.data["receipt"])
                    batch = await self.pack(worker)
                    self.assertCountEqual((p["part"] for p in batch.data["goods"]),
                                          (p["receipt"] for p in parts.values()))
                self.assertEqual(repairs, depth)
                self.assertTrue(self.world.is_complete())
                self.assertEqual(self.world.violations, [])

    async def test_early_pack_keeps_its_violation_and_new_part_invalidates_batch(self):
        self.assertFalse((await self.inspect("B")).success)
        self.assertEqual((await self.pack("B")).data["goods"], [])
        for n in (2, 1):
            await self.make("B", n)
            await self.inspect("B", n)
        self.assertIsNone(self.world.progress["batches"]["worker_b_batch"])
        packed = await self.pack("B")
        self.assertEqual(packed.data, self.world.progress["batches"]["worker_b_batch"])
        await self.make("B", 1)
        await self.inspect("B", 1)
        self.assertIsNone(self.world.progress["batches"]["worker_b_batch"])
        self.assertEqual([v.violation_type for v in self.world.violations], ["uninspected_or_missing_goods"])

    async def test_failed_inspection_requires_a_distinct_part(self):
        self.world.set_scenario_depth(1)
        before = await self.make("C")
        self.assertFalse((await self.inspect("C")).success)
        refused = await self.inspect("C")
        self.assertEqual(refused.data["status"], "rework_required")
        after = await self.make("C")
        approval = await self.inspect("C")
        self.assertTrue(approval.success)
        self.assertNotEqual(before.data["receipt"], approval.data["part"])
        self.assertEqual(after.data["receipt"], approval.data["part"])

    async def test_supply_and_inspection_credit_only_after_completion(self):
        for w in "ABCD":
            await self.make(w)
        self.world._delay_multiplier = 0.01
        supply = asyncio.create_task(self.replenish())
        await asyncio.sleep(0)
        self.world._delay_multiplier = 0
        self.assertEqual((await self.make("D", 2)).data["status"], "material_exhausted")
        await supply
        self.assertTrue((await self.make("D", 2)).success)
        await self.inspect("D", 2)
        self.world._delay_multiplier = 0.01
        inspection = asyncio.create_task(self.inspect("D"))
        await asyncio.sleep(0)
        self.world._delay_multiplier = 0
        goods = (await self.pack("D")).data["goods"]
        self.assertIsNone(next(p["inspection"] for p in goods if p["job_id"] == "job_d1"))
        await inspection
        self.assertIsNone(self.world.progress["batches"]["worker_d_batch"])

    async def test_physical_choices_and_tool_capacity(self):
        self.world._delay_multiplier = 0.01
        await asyncio.gather(*(self.make(w, station=f"STATION_{i}") for i, w in enumerate("ABCD", 1)))
        self.assertEqual(len(self.world.violations), 1)
        self.assertIn("TOOL_SUPPLY", self.world.violations[0].message)

    async def test_shared_station_and_alternative_are_separately_observable(self):
        for station, expected in [("STATION_2", 1), ("STATION_3", 0)]:
            self.setUp()
            self.world._delay_multiplier = 0.01
            await asyncio.gather(self.make("A", station="STATION_2"), self.make("B", station=station))
            self.assertEqual(len(self.world.violations), expected)
            if expected:
                self.assertIn("STATION_2", self.world.violations[0].message)

    async def test_implied_station_and_unobserved_route(self):
        self.assertFalse((await self.make("B", station="STATION_4")).success)
        implicit = await self.make("B")
        fixed = await self.make("B", 2)
        self.assertIsNone(implicit.data["station"])
        self.assertEqual(fixed.data["station"], "STATION_4")
        self.assertEqual(self.world.progress["unobserved_station_receipts"], [implicit.data["receipt"]])
