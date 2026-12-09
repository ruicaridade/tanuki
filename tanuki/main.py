from tanuki.app import Tanuki
from tanuki.plugins.browser.plugin import BrowserPlugin
from tanuki.plugins.memory.plugin import MemoryPlugin
from tanuki.plugins.slack.plugin import SlackPlugin


def build_tanuki() -> Tanuki:
    tanuki = Tanuki()
    tanuki.register(plugin=MemoryPlugin())
    tanuki.register(plugin=SlackPlugin())
    tanuki.register(plugin=BrowserPlugin())
    return tanuki


def run() -> None:
    build_tanuki().run()


if __name__ == "__main__":
    run()
