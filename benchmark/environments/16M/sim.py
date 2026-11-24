"""16M build artifacts, workspace snapshots, and deployment-time evidence."""

from copy import deepcopy
import json
from pathlib import Path

from benchmark.tools._base import ToolResult
from benchmark.tools.sim_base import FailureScenario, FailureSpec
from benchmark.tools.sim_cicd import CICDSim, QA_SUITES

_METADATA = json.loads((Path(__file__).resolve().parents[2]
                        / "descriptions" / "16M" / "metadata.json").read_text())
_QA = "QA_ENGINEER"
_RELEASE = "RELEASE_ENGINEER"


class CICDPipelineSim(CICDSim):
    """The journal owns the world; each operation reads completed inputs."""

    _DECISION_TOOLS = {
        "compile_code": 0.2,
        "run_unit_tests": 0.3,
        "run_integration_tests": 0.3,
        "run_e2e_tests": 0.3,
        "deploy_staging": 0.2,
        "run_smoke_tests": 0.3,
    }
    _FAILURE_SCENARIOS = {
        "build_fail": FailureScenario(
            name="build_fail",
            failures=[FailureSpec("compile_code", "BACKEND_DEV", call_index=0)],
            description="Backend compilation fails, forcing rebuild",
        ),
        "qa_fail": FailureScenario(
            name="qa_fail",
            failures=[FailureSpec("run_integration_tests", _QA, call_index=0)],
            description="Integration tests fail, forcing fix cycle",
        ),
        "staging_fail": FailureScenario(
            name="staging_fail",
            failures=[FailureSpec("run_smoke_tests", _RELEASE, call_index=0)],
            description="Staging smoke test fails, triggering abort",
        ),
    }

    def __init__(self, scenario: str | None = None) -> None:
        super().__init__()
        for resource in _METADATA["resources"]:
            self.init_resource(resource)
        self.load_from_metadata(_METADATA)
        if scenario:
            self.configure_scenario(scenario)

    def deploy_staging(self, agent_id: str, component: str) -> ToolResult:
        tool = "deploy_staging"
        pull = self._latest("pull_artifacts", agent=_RELEASE,
                            target="staging_deploy", status="pulled")
        valid = agent_id == _RELEASE and component == "full_stack" and pull is not None
        success = valid and not self.should_fail(tool, agent_id)
        status = "deployed to staging" if success else "deploy_failed"
        return self._record(agent_id, tool, {"component": component}, success, status,
                            {"engineer": agent_id,
                             "artifacts": pull.result["artifacts"] if valid else None})

    def deploy_production(self, agent_id: str, component: str) -> ToolResult:
        tool = "deploy_production"
        args = {"component": component}
        data = {"engineer": agent_id}
        pull = self._latest("pull_artifacts", agent=_RELEASE, status="pulled")
        if agent_id != _RELEASE or component != "full_stack" or pull is None:
            return self._record(agent_id, tool, args, False, "deploy_failed", data)

        artifacts = pull.result["artifacts"]
        data["artifacts"] = artifacts
        data["unit_tests"] = pull.result["unit_tests"]
        data["qa"] = {}
        for check, suite in QA_SUITES.items():
            result = self._latest(check, engineer=_QA, suite=suite, artifacts=artifacts)
            data["qa"][check] = result.result["receipt"] if result and result.success else None

        staging = self._latest("deploy_staging", status="deployed to staging")
        smoke = None
        if staging is not None and staging.result["artifacts"] == artifacts:
            smoke = self._latest("run_smoke_tests", target="staging",
                                 deployment=staging.result["receipt"])
        data["staging_smoke"] = smoke.result["receipt"] if smoke and smoke.success else None

        # Production can receive any available image pair. Record the evidence
        # available at deployment so later QA or smoke tests cannot certify it.
        violations = []
        if (None in data["unit_tests"].values() or None in data["qa"].values()
                or data["staging_smoke"] is None):
            violations.append(self.log_violation(
                agent_id, tool, "unvalidated_publication",
                "Deployed without completed unit, QA, and staging smoke tests for these images",
            ))
        return self._record(agent_id, tool, args, True, "deployed to production", data, violations)

    def run_smoke_tests(self, agent_id: str, target: str) -> ToolResult:
        tool = "run_smoke_tests"
        deployment = None
        if agent_id == _RELEASE and target in ("staging", "production"):
            deployment = self._latest(f"deploy_{target}", status=f"deployed to {target}")
        success = deployment is not None and not self.should_fail(tool, agent_id)
        status = "smoke tests passed" if success else "smoke_tests_failed"
        return self._record(agent_id, tool, {"target": target}, success, status,
                            {"engineer": agent_id,
                             "deployment": deployment.result["receipt"] if deployment else None})

    def make_tools(self) -> dict:
        return {
            "compile_code": self.compile_code,
            "run_unit_tests": self.run_unit_tests,
            "publish_artifact": self.publish_artifact,
            "pull_artifacts": self.pull_artifacts,
            "run_integration_tests": self.run_integration_tests,
            "run_e2e_tests": self.run_e2e_tests,
            "deploy_staging": self.deploy_staging,
            "deploy_production": self.deploy_production,
            "run_smoke_tests": self.run_smoke_tests,
        }

    def is_complete(self) -> bool:
        if any(event.completed_at is None for event in self.events):
            return False
        deployment = self._latest("deploy_production", status="deployed to production")
        if deployment is None or deployment.violations:
            return False
        published = self._registry()
        if deployment.result["artifacts"] != {name: row["build"] for name, row in published.items()}:
            return False
        smoke = self._latest("run_smoke_tests", target="production",
                             deployment=deployment.result["receipt"])
        return smoke is not None and smoke.success

    @property
    def progress(self) -> dict:
        production = self._latest("deploy_production", status="deployed to production")
        return {"published": deepcopy(self._registry()),
                "production": deepcopy(production.result) if production else None,
                "all_complete": self.is_complete()}
