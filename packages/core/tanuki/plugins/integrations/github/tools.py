from typing import ClassVar

from tanuki.plugins.integrations.github.proto import GithubWriteProtocol
from tanuki.plugins.integrations.github.schema import PLUGIN_NAME, GithubCommitChanges, GithubCommitOid
from tanuki.tools.base import Tool, tool


class GithubTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: GithubWriteProtocol) -> None:
        self.service = service

    @tool("Call GitHub createCommitOnBranch with additions, deletions and the expected head SHA.")
    async def github_create_commit_on_branch(self, changes: GithubCommitChanges) -> GithubCommitOid:
        return await self.service.commit(changes=changes)
