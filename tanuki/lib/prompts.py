from pathlib import Path

from jinja2 import Environment, FileSystemLoader, StrictUndefined, Template, select_autoescape

PROMPTS = Path(__file__).resolve().parents[1] / "prompts"

environment = Environment(
    loader=FileSystemLoader(PROMPTS),
    undefined=StrictUndefined,
    autoescape=select_autoescape(default=False),
    trim_blocks=True,
    lstrip_blocks=True,
)

BOT_TEMPLATE = environment.get_template("bot.md.j2")
SLACK_MESSAGE_TEMPLATE = environment.get_template("slack_message.md.j2")
SLACK_CONTEXT_TEMPLATE = environment.get_template("slack_context.md.j2")


def render(template: Template, **context: object) -> str:
    return template.render(**context).strip()


BUILDER_SOUL = render(template=environment.get_template("builder.md.j2"))
