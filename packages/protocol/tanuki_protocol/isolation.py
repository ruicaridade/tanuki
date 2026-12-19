from typing import Literal

from pydantic import Field, model_validator

from tanuki_protocol.turns import Schema


class IsolationPolicy(Schema):
    harness: Literal["any", "isolated"] = "any"
    workspace: Literal["any", "isolated"] = "any"
    network: Literal["any", "offline"] = "any"
    filesystem: Literal["any", "ephemeral"] = "any"
    timeout_seconds: int | None = Field(default=None, gt=0)


class Placement(Schema):
    environment: Literal["local", "agentcore"] = "local"
    workspace: Literal["local", "code_interpreter"] = "local"
    offline: bool = False

    @model_validator(mode="after")
    def validate_network(self) -> Placement:
        if self.offline and self.workspace != "code_interpreter":
            raise ValueError("Offline commands require Code Interpreter")
        return self

    def satisfies(self, policy: IsolationPolicy) -> bool:
        return (
            (policy.harness == "any" or self.environment == "agentcore")
            and (policy.workspace == "any" or self.workspace == "code_interpreter")
            and (policy.network == "any" or self.offline)
            and (policy.filesystem == "any" or self.workspace == "code_interpreter")
        )


class WorkflowCommand(Schema):
    command: list[str]
    timeout: int = Field(ge=1, le=600)
    offline: bool


class WorkflowOutput(Schema):
    exit_code: int
    stdout: str
    stderr: str
