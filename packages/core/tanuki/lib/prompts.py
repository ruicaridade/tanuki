from pathlib import Path
from typing import Any

from jinja2 import Environment, FileSystemLoader, StrictUndefined, Template, select_autoescape

PROMPTS = Path(__file__).resolve().parents[1] / "prompts"


def template_environment(directory: Path) -> Environment:
    return Environment(
        loader=FileSystemLoader(directory),
        undefined=StrictUndefined,
        autoescape=select_autoescape(default=False),
        trim_blocks=True,
        lstrip_blocks=True,
    )


def render(template: Template, **context: Any) -> str:
    return template.render(**context).strip()


environment = template_environment(directory=PROMPTS)
BOT_TEMPLATE = environment.get_template("bot.md.j2")
TURN_CONTEXT_TEMPLATE = environment.get_template("turn_context.md.j2")
GEPPETTO_TEMPLATE = environment.get_template("geppetto.md.j2")
