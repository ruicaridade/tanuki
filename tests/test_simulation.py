from typing import override
from unittest import TestCase
from uuid import uuid7

from tanuki.plugins.automation.workflows.schema import (
    AgentStep,
    ConnectionCondition,
    EventMessageCreate,
    NotificationDecision,
    NotificationExample,
    OutputStep,
    SimulationCase,
    SimulationCreate,
    SimulationResult,
    TriggerStep,
    WorkflowGraph,
)
from tanuki.plugins.automation.workflows.simulation import simulate
from tanuki.schema.subscription import SubscriptionFilter


class Simulation(TestCase):
    @override
    def setUp(self) -> None:
        self.check = AgentStep(
            kind="agent", id="check", inputs=("start",), bot_id=uuid7(), instruction="Check"
        )
        self.trigger = TriggerStep(id="start", kind="trigger")
        self.slack = OutputStep(
            kind="output",
            id="slack",
            delivery="plugin",
            plugin="slack",
            target="C12345",
            inputs=("check",),
            input_conditions={
                "check": ConnectionCondition(field="text", operator="starts_with", value="ALERT")
            },
        )
        self.private = OutputStep(
            kind="output",
            id="notify",
            delivery="notification",
            inputs=("check",),
            input_conditions={"check": ConnectionCondition(field="text", operator="equals", value="FAILED")},
        )

    def test_decision_notification(self) -> None:
        message = EventMessageCreate(
            title="Maintenance",
            text="SKIP",
            event_type="fleet.car.checked",
            filter=SubscriptionFilter(),
            decision=NotificationDecision(
                instruction="Alert for a late check.",
                examples=(
                    NotificationExample(input="due", send=True),
                    NotificationExample(input="early", send=False),
                ),
            ),
        )
        graph = message.plan(bot_id=uuid7()).graph
        (decision,) = graph.decisions
        self.assertEqual([item.expected for item in decision.examples], ["SKIP", "QUIET"])
        cases = [
            SimulationCase(name=item.input, results={decision.id: SimulationResult(text=item.expected)})
            for item in decision.examples
        ]
        output = simulate(request=SimulationCreate(graph=graph, cases=cases))
        self.assertEqual([run.outputs for run in output.runs], [["send"], []])

    def test_quiet_alert_and_failure(self) -> None:
        graph = WorkflowGraph(steps=(self.trigger, self.check, self.slack, self.private))
        report = simulate(
            request=SimulationCreate(
                graph=graph,
                cases=[
                    SimulationCase(
                        name=text, results={"check": SimulationResult(text=text)}, expected_outputs=outputs
                    )
                    for text, outputs in (("QUIET", []), ("ALERT API-42", ["slack"]), ("FAILED", ["notify"]))
                ],
            )
        )
        self.assertFalse(report.errors)
        self.assertEqual([run.outputs for run in report.runs], [[], ["slack"], ["notify"]])
        blocked = simulate(
            request=SimulationCreate(graph=graph, cases=[SimulationCase(name="offline", blocked=["check"])])
        )
        self.assertEqual(blocked.runs[0].blocked, ["check", "notify", "slack"])

    def test_bypass(self) -> None:
        route = self.check.model_copy(update={"id": "route", "inputs": ("check",)})
        unsafe = self.slack.model_copy(
            update={
                "inputs": ("check", "route"),
                "input_conditions": {
                    "route": ConnectionCondition(field="text", operator="equals", value="ALERT")
                },
            }
        )
        graph = WorkflowGraph(steps=(self.trigger, self.check, route, unsafe))
        report = simulate(
            request=SimulationCreate(
                graph=graph,
                cases=[
                    SimulationCase(
                        name="quiet", results={"route": SimulationResult(text="QUIET")}, expected_outputs=[]
                    )
                ],
            )
        )
        self.assertEqual(report.runs[0].outputs, ["slack"])
        self.assertEqual(len(report.errors), 2)

    def test_structured_result(self) -> None:
        output = self.slack.model_copy(
            update={
                "input_conditions": {
                    "check": ConnectionCondition(field="data.count", operator="greater_than", value=0)
                }
            }
        )
        graph = WorkflowGraph(steps=(self.trigger, self.check, output))
        report = simulate(request=SimulationCreate(graph=graph))
        self.assertEqual([run.outputs for run in report.runs], [[], ["slack"]])
