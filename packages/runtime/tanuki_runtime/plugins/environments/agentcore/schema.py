from tanuki_protocol.runtime import Assignment
from tanuki_protocol.turns import HarnessResult, Schema


class Invocation(Schema):
    assignment: Assignment
    sequence: int


class Outcome(Schema):
    result: HarnessResult
    sequence: int
