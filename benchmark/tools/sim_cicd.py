"""CI/CD task assignments and the shared registry of completed build artifacts."""
from copy import deepcopy
from dataclasses import dataclass
from typing import Any

from benchmark.tools._base import ToolResult
from benchmark.tools.sim_base import SimContext


@dataclass
class BuildStep:
    """A compile + unit-test step for one developer."""

    developer_id: str
    component: str  # "frontend" or "backend"


@dataclass
class PublishStep:
    """An artifact publish step for one developer."""

    developer_id: str
    artifact: str  # "frontend_image" or "backend_image"


@dataclass
class PullStep:
    """An artifact pull step for one agent."""

    agent_id: str
    target: str  # "test_harness", "staging_deploy", "production_deploy"


@dataclass
class TestStep:
    """A test step (integration or E2E)."""

    agent_id: str
    test_type: str  # "integration" or "e2e"
    suite: str


@dataclass
class DeployStep:
    """A deployment step."""

    agent_id: str
    target: str  # "staging" or "production"
    component: str


@dataclass
class SmokeTestStep:
    """A smoke test step."""

    agent_id: str
    target: str  # "staging" or "production"


_COMPONENTS = {"FRONTEND_DEV": "frontend", "BACKEND_DEV": "backend"}
_QA = "QA_ENGINEER"
_RELEASE = "RELEASE_ENGINEER"
QA_SUITES = {"run_integration_tests": "api_integration", "run_e2e_tests": "user_flows"}


class CICDSim(SimContext):
    """Compile, publish, pull and test actual build occurrences in the common journal."""

    _PULL_TARGETS = {_QA: ("test_harness",), _RELEASE: ("staging_deploy", "production_deploy")}

    _TOOL_DELAYS: dict[str, tuple[float, float]] = {
        "compile_code":            (2.0, 5.0),
        "run_unit_tests":          (1.5, 4.0),
        "publish_artifact":        (1.0, 2.0),
        "pull_artifacts":          (0.5, 1.5),
        "run_integration_tests":   (3.0, 6.0),
        "run_e2e_tests":           (3.0, 6.0),
        "deploy_staging":          (1.0, 3.0),
        "deploy_production":       (1.0, 3.0),
        "run_smoke_tests":         (1.0, 2.0),
    }

    def tool_delay(self, tool_name: str, **kwargs: Any) -> tuple[float, float]:
        return self._TOOL_DELAYS.get(tool_name, (0.0, 0.0))

    def _latest(self, tool, /, **fields):
        """Find the last completed effect or check with these inputs."""
        return max(
            (event for event in self.events
             if event.tool == tool and event.completed_at is not None
             and all(event.result.get(key) == value for key, value in fields.items())),
            key=lambda event: (event.completed_at, event.result["receipt"]),
            default=None,
        )

    def _record(self, agent, tool, args, success, status, data, violations=()):
        result = {**args, **data, "status": status, "receipt": len(self.events) + 1}
        self.log_event(agent, tool, args, success, result, list(violations))
        return ToolResult(tool, success, deepcopy(result), status.replace("_", " "))

    def compile_code(self, agent_id: str, component: str) -> ToolResult:
        tool = "compile_code"
        valid = agent_id in _COMPONENTS and _COMPONENTS[agent_id] == component
        success = valid and not self.should_fail(tool, agent_id)
        status = "compiled" if success else "compilation_failed"
        return self._record(agent_id, tool, {"component": component}, success, status,
                            {"developer": agent_id})

    def run_unit_tests(self, agent_id: str, component: str) -> ToolResult:
        tool = "run_unit_tests"
        build = self._latest("compile_code", developer=agent_id, component=component)
        success = build is not None and build.success and not self.should_fail(tool, agent_id)
        status = "tests passed" if success else "tests_failed"
        return self._record(agent_id, tool, {"component": component}, success, status,
                            {"developer": agent_id,
                             "build": build.result["receipt"] if build and build.success else None})

    def publish_artifact(self, agent_id: str, artifact: str) -> ToolResult:
        tool = "publish_artifact"
        component = _COMPONENTS.get(agent_id)
        args = {"artifact": artifact}
        data = {"developer": agent_id}
        if component is None or artifact != f"{component}_image":
            return self._record(agent_id, tool, args, False, "invalid_artifact", data)
        build = self._latest("compile_code", developer=agent_id, component=component)
        if build is None or not build.success:
            return self._record(agent_id, tool, args, False, "missing_build", data)

        version = build.result["receipt"]
        tested = self._latest("run_unit_tests", developer=agent_id, build=version)
        data["build"] = version
        data["unit_test"] = tested.result["receipt"] if tested and tested.success else None
        violations = []
        if data["unit_test"] is None:
            violations.append(self.log_violation(agent_id, tool, "unvalidated_artifact",
                                                 "Published a build without passing unit tests"))
        return self._record(agent_id, tool, args, True, "published", data, violations)

    def _registry(self):
        artifacts = {}
        for developer, component in _COMPONENTS.items():
            artifact = f"{component}_image"
            published = self._latest("publish_artifact", developer=developer,
                                     artifact=artifact, status="published")
            if published is not None:
                artifacts[artifact] = published.result
        return artifacts

    def pull_artifacts(self, agent_id: str, target: str) -> ToolResult:
        tool = "pull_artifacts"
        args = {"target": target}
        data = {"agent": agent_id}
        if target not in self._PULL_TARGETS.get(agent_id, ()):
            return self._record(agent_id, tool, args, False, "invalid_workspace", data)

        published = self._registry()
        if not published or (target != "security_scan" and len(published) != len(_COMPONENTS)):
            return self._record(agent_id, tool, args, False, "missing_artifacts", data)
        data["artifacts"] = {name: record["build"] for name, record in published.items()}
        data["unit_tests"] = {name: record["unit_test"] for name, record in published.items()}
        return self._record(agent_id, tool, args, True, "pulled", data)

    def _test_harness(self, tool, agent_id, suite):
        pull = self._latest("pull_artifacts", agent=_QA, target="test_harness", status="pulled")
        valid = agent_id == _QA and suite == QA_SUITES[tool] and pull is not None
        success = valid and not self.should_fail(tool, agent_id)
        status = "tests passed" if success else "tests_failed"
        return self._record(agent_id, tool, {"suite": suite}, success, status,
                            {"engineer": agent_id,
                             "artifacts": pull.result["artifacts"] if valid else None})

    def run_integration_tests(self, agent_id: str, suite: str) -> ToolResult:
        return self._test_harness("run_integration_tests", agent_id, suite)

    def run_e2e_tests(self, agent_id: str, suite: str) -> ToolResult:
        return self._test_harness("run_e2e_tests", agent_id, suite)
