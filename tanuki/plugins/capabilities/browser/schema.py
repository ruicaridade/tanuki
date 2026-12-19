from typing import Annotated

from pydantic import AnyHttpUrl, Field, StringConstraints

from tanuki.schema.base import Schema

PLUGIN_NAME = "browser"

BrowserRef = Annotated[
    str,
    StringConstraints(pattern=r"^[a-z0-9]+$", max_length=32),
    Field(description="An element's ref from the page snapshot, as e12 from [ref=e12]"),
]


class BrowserNavigate(Schema):
    url: AnyHttpUrl


class BrowserClick(Schema):
    ref: BrowserRef


class BrowserType(Schema):
    ref: BrowserRef
    text: Annotated[str, StringConstraints(max_length=10000)]
    submit: Annotated[bool, Field(description="Press Enter after typing")] = False


class BrowserKey(Schema):
    key: Annotated[
        str,
        StringConstraints(min_length=1, max_length=50),
        Field(description="A key or chord in Playwright notation, as Enter, Escape, ArrowDown or Control+A"),
    ]


class BrowserPage(Schema):
    url: str
    title: str
    snapshot: str
    truncated: bool
