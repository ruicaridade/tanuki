from tanuki.app import Tanuki
from tanuki.plugins.bedrock.choices import MODELS
from tanuki.plugins.bedrock.plugin import BedrockPlugin
from tanuki.plugins.browser.plugin import BrowserPlugin
from tanuki.plugins.code_interpreter.plugin import CodeInterpreterPlugin
from tanuki.plugins.memory.plugin import MemoryPlugin
from tanuki.plugins.slack.plugin import SlackPlugin


def build_tanuki() -> Tanuki:
    tanuki = Tanuki()
    tanuki.register(plugin=BedrockPlugin(models=MODELS))
    tanuki.register(plugin=CodeInterpreterPlugin())
    tanuki.register(plugin=MemoryPlugin())
    tanuki.register(plugin=SlackPlugin())
    tanuki.register(plugin=BrowserPlugin())
    return tanuki


def run() -> None:
    build_tanuki().run()


if __name__ == "__main__":
    run()
