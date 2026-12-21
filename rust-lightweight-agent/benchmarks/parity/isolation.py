"""Release environment receipt checks shared by capture and replay."""
import ipaddress
from typing import Any


def verify_isolation(receipt: dict[str, Any] | None, run_id: str) -> list[str]:
    """Validate the operator-provided isolation and shared-limit receipt."""
    if not isinstance(receipt, dict):
        return ["missing isolation receipt"]
    errors: list[str] = []
    if receipt.get("schema_version") != 1:
        errors.append("unsupported isolation receipt schema_version")
    if not isinstance(run_id, str) or not run_id.strip() or receipt.get("run_id") != run_id:
        errors.append("isolation receipt run_id mismatch")
    if receipt.get("mechanism") not in ("isolated-vm", "network-disabled-container"):
        errors.append("isolation mechanism is missing or unsupported")
    if receipt.get("external_interfaces") != []:
        errors.append("external_interfaces must be empty")
    if receipt.get("loopback_fixture_only") is not True:
        errors.append("loopback_fixture_only must be true")
    probe = receipt.get("route_probe")
    try:
        target = ipaddress.ip_address(probe.get("target")) if isinstance(probe, dict) else None
    except ValueError:
        target = None
    if (
        target is None or target.is_loopback or target.is_unspecified or target.is_multicast
        or not isinstance(probe.get("target"), str)
        or probe.get("outcome") not in ("blocked", "refused")
        or probe.get("context") != "evaluated_process"
    ):
        errors.append("route_probe must demonstrate blocked external access")
    if receipt.get("request_limit") != 12:
        errors.append("request_limit must equal 12")
    if receipt.get("tool_call_limit") != 24:
        errors.append("tool_call_limit must equal 24")
    if type(receipt.get("actual_request_count")) is not int or not 0 <= receipt["actual_request_count"] <= 12:
        errors.append("actual_request_count is outside the shared limit")
    if type(receipt.get("actual_tool_call_count")) is not int or not 0 <= receipt["actual_tool_call_count"] <= 24:
        errors.append("actual_tool_call_count is outside the shared limit")
    if receipt.get("dispatched_after_limit") is not False:
        errors.append("dispatched_after_limit must be false")
    if type(receipt.get("blocked_connection_attempts")) is not int or receipt["blocked_connection_attempts"] < 1:
        errors.append("blocked_connection_attempts must include the failed route probe")
    if type(receipt.get("successful_nonloopback_connections")) is not int or receipt["successful_nonloopback_connections"] != 0:
        errors.append("successful_nonloopback_connections must equal zero")
    if receipt.get("descendants_stopped_on_timeout") is not True:
        errors.append("descendants_stopped_on_timeout must be true")
    return errors
