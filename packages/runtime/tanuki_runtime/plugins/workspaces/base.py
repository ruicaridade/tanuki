from abc import ABC, abstractmethod
from contextlib import AbstractAsyncContextManager
from typing import ClassVar, Literal

from pydantic_ai.workspaces import WorkspaceBackend

from tanuki_protocol.isolation import Placement


class WorkspacePlugin(ABC):
    kind: ClassVar[Literal["local", "code_interpreter"]]

    @property
    def offline(self) -> bool:
        return False

    def supports(self, placement: Placement) -> bool:
        return placement.workspace == self.kind and (not placement.offline or self.offline)

    @abstractmethod
    def open(self, session: str) -> AbstractAsyncContextManager[WorkspaceBackend]: ...
