from collections.abc import Mapping
from typing import TypeGuard

from pydantic import JsonValue

from tanuki.plugins.automation.workflows.schema import ConnectedStep, ConnectionCondition, WorkflowGraph
from tanuki.schema.workflow import WorkflowInput, WorkflowResult


def _field(result: WorkflowResult, path: str) -> JsonValue:
    if path == "text":
        return result.text

    value = result.data
    for part in path.split(".")[1:]:
        if isinstance(value, dict):
            value = value.get(part)
        elif isinstance(value, list) and part.isdecimal() and int(part) < len(value):
            value = value[int(part)]
        else:
            return None
    return value


def _numeric(value: JsonValue) -> TypeGuard[int | float]:
    return type(value) in (int, float)


def _number(operator: str, actual: int | float, expected: int | float) -> bool:
    if operator == "greater_than":
        return actual > expected
    if operator == "less_than":
        return actual < expected
    if operator == "at_least":
        return actual >= expected
    if operator == "at_most":
        return actual <= expected
    return actual == expected if operator == "equals" else actual != expected


def _compare(condition: ConnectionCondition, result: WorkflowResult) -> bool:
    if condition.field is None:
        return False

    actual = _field(result=result, path=condition.field)
    expected = condition.value
    operator = condition.operator
    if operator == "missing":
        return actual is None
    if operator == "exists":
        return actual is not None
    if type(actual) is bool and type(expected) is bool:
        return actual == expected if operator == "equals" else actual != expected
    if _numeric(value=actual) and _numeric(value=expected):
        return _number(operator=operator, actual=actual, expected=expected)
    return _text(operator=operator, actual=actual, expected=expected)


def _text(operator: str, actual: JsonValue, expected: JsonValue) -> bool:
    if not isinstance(actual, str) or not isinstance(expected, str):
        return False
    if operator == "contains":
        return expected in actual
    if operator == "starts_with":
        return actual.startswith(expected)
    return actual == expected if operator == "equals" else actual != expected


def matches(
    *, graph: WorkflowGraph, source: str, condition: ConnectionCondition, result: WorkflowResult
) -> bool:
    if condition.operator != "otherwise":
        return _compare(condition=condition, result=result)

    return not any(
        _compare(condition=sibling, result=result)
        for child in graph.children(step_id=source)
        if (sibling := child.input_conditions.get(source)) and sibling.operator != "otherwise"
    )


def inputs(
    *, graph: WorkflowGraph, step: ConnectedStep, results: Mapping[str, WorkflowResult]
) -> tuple[WorkflowInput, ...]:
    return tuple(
        WorkflowInput(step_id=source, result=results[source])
        for source in step.inputs
        if source in results
        and (
            source not in step.input_conditions
            or matches(
                graph=graph,
                source=source,
                condition=step.input_conditions[source],
                result=results[source],
            )
        )
    )
