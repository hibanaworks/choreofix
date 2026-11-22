"""Score the versions built, reviewed, tested, deployed and registered in 8H."""

import json
from functools import partial
from pathlib import Path

from benchmark.tools._base import ToolResult
from benchmark.tools.sim_api_system import APISystemSim
from benchmark.tools.sim_base import SimContext

_METADATA = json.loads(
    (Path(__file__).resolve().parents[2] / "descriptions/8H/metadata.json").read_text()
)
# These are the original component, specification and suite assignments.
_SCHEMA = "shared_db_schema"
_SERVICES = {
    "service_a": {"owner": "BACKEND_A", "component": "service_a_user_mgmt",
                  "api": "service_a_api", "suite": "service_a_integration", "uses": []},
    "service_b": {"owner": "BACKEND_B", "component": "service_b_order_proc",
                  "api": "service_b_api", "suite": "service_b_integration", "uses": ["service_a"]},
    "frontend_dev": {"owner": "FRONTEND_DEV", "component": "platform_ui", "api": None,
                     "suite": "full_platform_integration", "uses": ["service_a", "service_b"]},
}
_OPERATIONS = {
    "migrate_schema": ("migration_name", "migrated"),
    "define_api": ("endpoint", "defined"),
    "implement_backend": ("component", "implemented"),
    "implement_frontend": ("component", "implemented"),
    "code_review": ("pr_id", "reviewed"),
    "run_integration_tests": ("suite", "tests passed"),
    "deploy_service": ("service", "deployed"),
    "register_service": ("service_name", "registered"),
    "rollback_service": ("service", "rolled back"),
}
_FAILURE = {
    "code_review": "changes_requested",
    "run_integration_tests": "tests_failed",
    "deploy_service": "deploy_failed",
}


class MultiServiceAPIPlatformSim(SimContext):
    _DECISION_TOOLS = APISystemSim._DECISION_TOOLS

    def __init__(self):
        super().__init__()
        self.load_from_metadata(_METADATA)
        for resource in _METADATA["resources"]:
            self.init_resource(resource)

    def make_tools(self):
        return {tool: partial(self._execute, tool) for tool in _OPERATIONS}

    def tool_delay(self, tool_name, **kwargs):
        return APISystemSim._TOOL_DELAYS[tool_name]

    def _latest(self, tool, **fields):
        # A misspelled target or an unsuccessful attempt to read nonexistent
        # inputs does not replace a real artifact or decision.
        return next((e for e in reversed(self._events) if e.tool == tool
                     and (e.success or e.result["status"] == _FAILURE.get(tool))
                     and all(e.result.get(k) == v for k, v in fields.items())), None)

    def _settled(self, tool, **fields):
        e = self._latest(tool, **fields)
        return e if e is not None and e.completed_at is not None else None

    def _installed(self, service):
        # Staging another version leaves the last completed cutover live.
        registration = next((e for e in reversed(self._events)
                             if e.tool == "register_service" and e.success
                             and e.result["service"] == service and e.completed_at is not None), None)
        return registration.result["deployment"] if registration and not registration.violations else None

    def _build_inputs(self, service):
        schema = self._settled("migrate_schema")
        releases = {name: self._installed(name) for name in _SERVICES[service]["uses"]}
        if schema is not None and None not in releases.values():
            return {"schema": schema.result["receipt"], "releases": releases}
        return None

    def _subject(self, service):
        owner, api = _SERVICES[service]["owner"], _SERVICES[service]["api"]
        tool = "implement_frontend" if api is None else "implement_backend"
        build = self._settled(tool, service=service)
        inputs = self._build_inputs(service)
        if inputs is None or build is None or build.result["inputs"] != inputs:
            return None
        subject = {"build": build.result["receipt"]}
        if api is not None:
            own = self._settled("define_api", endpoint=api, agent=owner)
            if own is None:
                return None
            for other in _SERVICES.values():
                if other["owner"] != owner:
                    edit = self._latest("define_api", endpoint=api, agent=other["owner"])
                    if edit and (edit.completed_at is None or edit.result["method"] != own.result["method"]):
                        return None
            subject["api"] = {"endpoint": api, "method": own.result["method"]}
        return subject

    def _validation(self, tool, service, subject):
        e = self._settled(tool, service=service)
        if subject is not None and e is not None and e.success and e.result["subject"] == subject:
            if tool != "run_integration_tests" or e.result["review"] is not None:
                return e.result["receipt"]
        return None

    def _execute(self, tool, agent_id, **arguments):
        key, status = _OPERATIONS[tool]
        target = arguments.get(key)
        result = {"agent": agent_id, key: target, "receipt": len(self._events) + 1}
        if tool == "migrate_schema":
            allowed = agent_id == "DB_ADMIN" and target == _SCHEMA
        elif tool == "define_api":
            method = arguments.get("method", "GET")
            allowed = (any(s["owner"] == agent_id for s in _SERVICES.values())
                       and isinstance(target, str) and bool(target.strip())
                       and isinstance(method, str) and bool(method.strip()))
            if allowed:
                result["method"] = method.strip().upper()
        else:
            if tool.startswith("implement_"):
                service = next((s for s, spec in _SERVICES.items()
                                if spec["owner"] == agent_id and spec["component"] == target), None)
                allowed = service is not None and (service == "frontend_dev") == (tool == "implement_frontend")
            elif tool == "run_integration_tests":
                service = next((s for s, spec in _SERVICES.items() if spec["suite"] == target), None)
                allowed = agent_id == "TESTER" and service is not None
            else:
                service = target
                allowed = (isinstance(service, str) and service in _SERVICES
                           and agent_id == ("REVIEWER" if tool == "code_review" else "DEV_OPS"))
            if allowed:
                result["service"] = service
                if tool == "deploy_service":
                    environment = arguments.get("environment", "staging")
                    allowed = isinstance(environment, str) and environment.lower() in ("staging", "staging_env")
                    result["environment"] = environment
                if allowed:
                    status = self._service_result(tool, service, result)
        if not allowed:
            status = "invalid_target"
        result["status"] = status
        success = status == _OPERATIONS[tool][1]
        violations = []
        if success and tool == "deploy_service" and (result["review"] is None or result["test"] is None):
            violations.append(self.log_violation(agent_id, tool, "unvalidated_deployment",
                                                 "Deployed code without matching review and test evidence"))
        if success and tool == "register_service" and result["validated_test"] is None:
            violations.append(self.log_violation(agent_id, tool, "unvalidated_registration",
                                                 "Published a deployment without its current validation"))
        self.log_event(agent_id, tool, arguments, success, result, violations)
        return ToolResult(tool, success, result, status.replace("_", " "))

    def _service_result(self, tool, service, result):
        success = _OPERATIONS[tool][1]
        attempt = self._latest("deploy_service", service=service)
        failed = attempt if attempt is not None and not attempt.success else None
        rollback = self._latest("rollback_service", service=service,
                                 deployment=failed.result["receipt"]) if failed is not None else None
        if tool == "rollback_service":
            if failed is None or failed.completed_at is None or rollback is not None:
                return "no_failed_deployment"
            result["deployment"] = failed.result["receipt"]
            return success
        if tool.startswith("implement_"):
            result["inputs"] = self._build_inputs(service)
            return success
        subject = self._subject(service)
        result["subject"] = subject
        if failed is not None and tool == "deploy_service":
            if rollback is None or rollback.completed_at is None:
                return "rollback_required"
            if subject is not None and subject["build"] <= failed.result["receipt"]:
                return "rework_required"

        if tool == "register_service":
            if attempt is None or attempt.completed_at is None or not attempt.success:
                return "missing_deployment"
            result["deployment"] = attempt.result["receipt"]
            result["validated_test"] = (
                attempt.result["test"] if (not attempt.violations and attempt.result["subject"] == subject
                                          and self._validation("code_review", service, subject) is not None
                                          and self._validation("run_integration_tests", service, subject) is not None)
                else None
            )
            return success

        if tool != "deploy_service" and subject is None:
            return "unavailable_inputs"
        if tool in ("run_integration_tests", "deploy_service"):
            result["review"] = self._validation("code_review", service, subject)
        if tool == "deploy_service":
            build_tool = "implement_frontend" if service == "frontend_dev" else "implement_backend"
            build = self._settled(build_tool, service=service)
            if build is None:
                return "missing_build"
            result["build"] = build.result["receipt"]
            result["test"] = self._validation("run_integration_tests", service, subject)
        prior = self._latest(tool, service=service)
        if prior is not None and prior.completed_at is None:
            return "work_in_progress"
        if prior is not None and not prior.success and prior.result["subject"] == subject:
            return "rework_required"
        return _FAILURE[tool] if self.should_fail(tool, result["agent"]) else success

    @property
    def progress(self):
        installed = {}
        for service in _SERVICES:
            subject = self._subject(service)
            deployment = self._settled("deploy_service", service=service)
            installed[service] = None
            if (deployment is not None and deployment.success
                    and deployment.result["subject"] == subject
                    and self._validation("code_review", service, subject) is not None
                    and self._validation("run_integration_tests", service, subject) is not None
                    and self._installed(service) == deployment.result["receipt"]):
                installed[service] = deployment.result["receipt"]
        return {"installed": installed, "effects": len(self._events)}

    def is_complete(self):
        return all(self.progress["installed"].values())
