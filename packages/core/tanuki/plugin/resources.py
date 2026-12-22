from collections.abc import Awaitable, Callable
from functools import cache
from typing import TYPE_CHECKING, Any

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.state import CurrentTanuki

if TYPE_CHECKING:
    from tanuki.lib.context import TanukiContext


class Resources:
    def __init__(self) -> None:
        self.started: dict[type, Any] = {}

    def add[Resource](self, resource: Resource) -> None:
        kind = type(resource)
        if kind in self.started:
            raise PluginRegistrationError(f"two plugins started a {kind.__name__}")

        self.started[kind] = resource

    def get[Kind](self, kind: type[Kind]) -> Kind:
        found = self.started.get(kind)
        if not isinstance(found, kind):
            raise PluginRegistrationError(f"no plugin has started a {kind.__name__}")

        return found


@cache
def resource[Kind](kind: type[Kind]) -> Callable[[TanukiContext], Awaitable[Kind]]:
    async def provide(tanuki: CurrentTanuki) -> Kind:
        return tanuki.resources.get(kind=kind)

    return provide
