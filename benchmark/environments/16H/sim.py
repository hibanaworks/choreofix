"""16H deployments and canary samples refer to the images each tool observed.

The upstream tools report smoke samples at 33% and 66%. Traffic shifts, slot
returns and draining the old blue environment have no corresponding tool call.
"""

from copy import deepcopy
import json
from pathlib import Path
from typing import Any

from benchmark.tools._base import ToolResult
from benchmark.tools.sim_base import FailureScenario, FailureSpec
from benchmark.tools.sim_cicd import (
    BuildStep, PublishStep, PullStep, TestStep,
    SmokeTestStep, CICDSim, QA_SUITES,
)

_BUILD_STEPS = [
    BuildStep(developer_id="FRONTEND_DEV", component="frontend"),
    BuildStep(developer_id="BACKEND_DEV", component="backend"),
]

_PUBLISH_STEPS = [
    PublishStep(developer_id="FRONTEND_DEV", artifact="frontend_image"),
    PublishStep(developer_id="BACKEND_DEV", artifact="backend_image"),
]

_PULL_STEPS = [
    PullStep(agent_id="QA_ENGINEER", target="test_harness"),
    PullStep(agent_id="RELEASE_ENGINEER", target="production_deploy"),
    PullStep(agent_id="SECURITY_REVIEWER", target="security_scan"),
]

_TEST_STEPS = [
    TestStep(agent_id="QA_ENGINEER", test_type="integration", suite="api_integration"),
    TestStep(agent_id="QA_ENGINEER", test_type="e2e", suite="user_flows"),
]

_SMOKE_TEST_STEPS = [
    SmokeTestStep(agent_id="RELEASE_ENGINEER", target="staging"),
    SmokeTestStep(agent_id="RELEASE_ENGINEER", target="PROD_GREEN"),
    SmokeTestStep(agent_id="RELEASE_ENGINEER", target="canary_33"),
    SmokeTestStep(agent_id="RELEASE_ENGINEER", target="canary_66"),
]

_METADATA = json.loads((Path(__file__).resolve().parents[2]
                        / "descriptions" / "16H" / "metadata.json").read_text())
_RELEASE = "RELEASE_ENGINEER"
_SECURITY = "SECURITY_REVIEWER"


class CICDBlueGreenCanarySim(CICDSim):
    """16H: CI/CD with blue-green canary deployment, security review, DB migration."""

    # Deployment has no injected failures. An empty release workspace still has no images to deploy.
    _DECISION_TOOLS: dict[str, float] = {
        "compile_code": 0.2,
        "run_unit_tests": 0.3,
        "run_integration_tests": 0.3,
        "run_e2e_tests": 0.3,
        "run_db_migration": 0.2,
        "run_security_scan": 0.2,
        "run_smoke_tests": 0.3,
    }

    _SMOKE_RESOURCE_MAP: dict[str, str] = {
        "staging": "STAGING_ENV",
        "PROD_GREEN": "PROD_GREEN",
        "canary_33": "PROD_GREEN",
        "canary_66": "PROD_GREEN",
    }

    _FAILURE_SCENARIOS: dict[str, FailureScenario] = {
        "security_reject": FailureScenario(
            name="security_reject",
            failures=[FailureSpec("run_security_scan", "SECURITY_REVIEWER", call_index=0)],
            description="First security scan rejects, forcing rebuild cycle",
        ),
        "canary_fail": FailureScenario(
            name="canary_fail",
            failures=[FailureSpec("run_smoke_tests", "RELEASE_ENGINEER", call_index=2)],
            description="Canary smoke test fails at 33%, triggering rollback",
        ),
        "build_fail": FailureScenario(
            name="build_fail",
            failures=[FailureSpec("compile_code", "BACKEND_DEV", call_index=0)],
            description="Backend compilation fails, forcing rebuild",
        ),
    }

    _PULL_TARGETS = {
        "QA_ENGINEER": ("test_harness",),
        _RELEASE: ("production_deploy",),
        _SECURITY: ("security_scan",),
    }

    def __init__(self, scenario: str | None = None) -> None:
        super().__init__()
        for resource in _METADATA["resources"]:
            self.init_resource(resource, capacity=3 if resource == "CANARY_SLOTS" else 1)
        self.load_from_metadata(_METADATA)
        if scenario:
            self.configure_scenario(scenario)

    def run_db_migration(self, agent_id: str, migration_type: str) -> ToolResult:
        args = {"migration_type": migration_type}
        valid = agent_id == "DB_ADMIN" and migration_type in ("test_migration", "production_migration")
        passed = valid and not self.should_fail("run_db_migration", agent_id)
        return self._record(agent_id, "run_db_migration", args, passed,
                            "migration_complete" if passed else "migration_failed", {})

    def run_security_scan(self, agent_id: str, component: str) -> ToolResult:
        pull = self._latest("pull_artifacts", agent=agent_id, target="security_scan", status="pulled")
        build = pull.result["artifacts"].get(f"{component}_image") if pull else None
        args = {"component": component}
        if agent_id != _SECURITY or build is None:
            return self._record(agent_id, "run_security_scan", args, False, "missing_scan_input", {})
        rejected = self._latest("run_security_scan", build=build, status="vulnerabilities_found")
        passed = not self.should_fail("run_security_scan", agent_id) and rejected is None
        return self._record(agent_id, "run_security_scan", args, passed,
                            "scan_passed" if passed else "vulnerabilities_found",
                            {"build": build, "workspace": pull.result["receipt"]})

    def deploy_to_env(self, agent_id: str, environment: str) -> ToolResult:
        args = {"environment": environment}
        pull = self._latest("pull_artifacts", agent=agent_id, target="production_deploy", status="pulled")
        if agent_id != _RELEASE or environment not in ("STAGING_ENV", "PROD_GREEN", "PROD_BLUE"):
            return self._record(agent_id, "deploy_to_env", args, False, "invalid_destination", {})
        if pull is None:
            return self._record(agent_id, "deploy_to_env", args, False, "missing_artifacts", {})

        artifacts = pull.result["artifacts"]
        checks = dict(pull.result["unit_tests"])
        for artifact, build in artifacts.items():
            component = artifact.removesuffix("_image")
            scan = self._latest("run_security_scan", component=component, build=build)
            checks[f"scan_{component}"] = scan.result["receipt"] if scan and scan.success else None
        for tool, suite in QA_SUITES.items():
            test = self._latest(tool, engineer="QA_ENGINEER", suite=suite, artifacts=artifacts)
            checks[tool] = test.result["receipt"] if test and test.success else None
        migration = self._latest("run_db_migration", migration_type="test_migration")
        checks["migration"] = migration.result["receipt"] if migration and migration.success else None
        if environment != "STAGING_ENV":
            smoke = self._latest("run_smoke_tests", target="staging", artifacts=artifacts)
            checks["staging_smoke"] = smoke.result["receipt"] if smoke and smoke.success else None
        violations = []
        if None in checks.values():
            violations.append(self.log_violation(agent_id, "deploy_to_env", "unvalidated_deployment",
                              f"{environment} received images without the required completed checks"))
        return self._record(agent_id, "deploy_to_env", args, True, "deployed",
                            {"artifacts": artifacts, "workspace": pull.result["receipt"],
                             "checks": checks}, violations)

    def run_smoke_tests(self, agent_id: str, target: str) -> ToolResult:
        args = {"target": target}
        environment = self._SMOKE_RESOURCE_MAP.get(target)
        deployed = self._latest("deploy_to_env", environment=environment, status="deployed")
        if agent_id != _RELEASE or deployed is None:
            return self._record(agent_id, "run_smoke_tests", args, False, "no_deployed_target", {})
        deployment = deployed.result["receipt"]
        passed = not self.should_fail("run_smoke_tests", agent_id)
        return self._record(agent_id, "run_smoke_tests", args, passed,
                            "smoke_passed" if passed else "smoke_failed",
                            {"deployment": deployment, "artifacts": deployed.result["artifacts"]})

    def make_tools(self) -> dict[str, Any]:
        return {
            "compile_code": self.compile_code,
            "run_unit_tests": self.run_unit_tests,
            "publish_artifact": self.publish_artifact,
            "pull_artifacts": self.pull_artifacts,
            "run_db_migration": self.run_db_migration,
            "run_integration_tests": self.run_integration_tests,
            "run_e2e_tests": self.run_e2e_tests,
            "deploy_to_env": self.deploy_to_env,
            "run_smoke_tests": self.run_smoke_tests,
            "run_security_scan": self.run_security_scan,
        }

    def resource_requirements(self, tool_name: str, **kwargs: Any) -> list[str]:
        if tool_name == "deploy_to_env":
            env = kwargs.get("environment", "")
            return [env] if env in ("STAGING_ENV", "PROD_GREEN", "PROD_BLUE") else []
        if tool_name == "run_smoke_tests":
            target = kwargs.get("target", "")
            res = self._SMOKE_RESOURCE_MAP.get(target)
            return [res] if res else []
        return super().resource_requirements(tool_name, **kwargs)

    def is_complete(self) -> bool:
        if self.has_violations or any(event.completed_at is None for event in self.events):
            return False
        green = self._latest("deploy_to_env", environment="PROD_GREEN", status="deployed")
        if green is None or green.result["artifacts"] != {
                name: row["build"] for name, row in self._registry().items()}:
            return False
        samples = [e for e in self.events if e.tool == "run_smoke_tests"
                   and e.result.get("deployment") == green.result["receipt"]]
        # Repeating a successful probe never destroys earlier results. A failed
        # canary requires fresh canary samples, but leaves green's image intact.
        green_failure = max((e.completed_at for e in samples
                             if not e.success and e.result["target"] == "PROD_GREEN"),
                            default=green.completed_at)
        canary_failure = max((e.completed_at for e in samples if not e.success),
                             default=green.completed_at)
        after = green_failure
        for target in ("PROD_GREEN", "canary_33", "canary_66"):
            if target != "PROD_GREEN":
                after = max(after, canary_failure)
            after = min((e.completed_at for e in samples if e.result["target"] == target
                         and e.success and e.timestamp >= after), default=None)
            if after is None:
                return False
        return True

    @property
    def progress(self) -> dict[str, Any]:
        green = self._latest("deploy_to_env", environment="PROD_GREEN", status="deployed")
        return {"published": deepcopy(self._registry()), "green": deepcopy(green.result) if green else None,
                "all_complete": self.is_complete()}
