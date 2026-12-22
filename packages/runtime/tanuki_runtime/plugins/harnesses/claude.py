import asyncio
import json
from contextlib import suppress
from pathlib import Path
from typing import override

import anyio
from claude_agent_sdk import (
    AssistantMessage,
    ClaudeAgentOptions,
    ClaudeSDKClient,
    HookContext,
    HookInput,
    HookJSONOutput,
    HookMatcher,
    ResultMessage,
    ToolUseBlock,
)

from tanuki_protocol.turns import HarnessResult
from tanuki_runtime.app import Channel
from tanuki_runtime.plugins.harnesses.native import NativeHarness, Usage, result
from tanuki_runtime.skills import materialize

TOOLS = {
    "read": ["Read", "Glob", "Grep"],
    "edit": ["Edit"],
    "write": ["Write"],
    "shell": ["Bash"],
    "web_fetch": ["WebFetch"],
    "todo_write": ["TodoWrite"],
    "subagent": ["Agent"],
}


def usage_for(message: AssistantMessage | ResultMessage) -> Usage:
    usage = Usage.model_validate(message.usage or {})
    usage.input_tokens += usage.cache_read_input_tokens + usage.cache_creation_input_tokens
    return usage


class Claude(NativeHarness):
    name = "claude"

    async def options(
        self, *, channel: Channel, skills: Path, folder: Path, instructions: str, texts: list[str]
    ) -> ClaudeAgentOptions:
        job = channel.assignment

        async def steer(event: HookInput, tool_id: str | None, context: HookContext) -> HookJSONOutput:
            if event.get("agent_id") is not None:
                return {}

            updates = (await channel.send(kind="steer")).steering
            if not updates:
                return {}

            texts.extend(updates)
            additional = "New user messages for this turn, in order:\n" + json.dumps(
                updates, ensure_ascii=False
            )
            if event["hook_event_name"] == "PostToolUseFailure":
                return {
                    "hookSpecificOutput": {
                        "hookEventName": "PostToolUseFailure",
                        "additionalContext": additional,
                    }
                }
            return {"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": additional}}

        tools = [name for key in job.builtin_tools for name in TOOLS[key]]
        if job.skills:
            tools.append("Skill")
            manifest = anyio.Path(skills.parent) / ".claude-plugin"
            await manifest.mkdir()
            await (manifest / "plugin.json").write_text(json.dumps({"name": "tanuki"}))
        return ClaudeAgentOptions(
            cwd=folder,
            model=job.model,
            system_prompt=instructions,
            resume=job.state if isinstance(job.state, str) else None,
            max_turns=job.request_limit,
            tools=tools,
            allowed_tools=[*tools, "mcp__tanuki__*"] if not job.isolated else [],
            strict_mcp_config=True,
            setting_sources=[],
            permission_mode="dontAsk",
            hooks=None
            if job.isolated
            else {
                "PostToolUse": [HookMatcher(hooks=[steer])],
                "PostToolUseFailure": [HookMatcher(hooks=[steer])],
            },
            mcp_servers={}
            if job.isolated
            else {"tanuki": {"type": "http", "url": channel.mcp_url, "headers": channel.headers}},
            plugins=[{"type": "local", "path": str(skills.parent)}] if job.skills else [],
            skills=[f"tanuki:{name}" for name in sorted({path.split("/")[0] for path in job.skills})],
            output_format={"type": "json_schema", "schema": job.output_schema}
            if job.output_schema is not None
            else None,
            env={"TANUKI_WORKER_TOKEN": ""},
        )

    @override
    async def run(self, channel: Channel) -> HarnessResult:
        texts = [channel.assignment.text]
        calls = 0
        reported: set[str] = set()
        folder = await self.workspace(channel=channel)
        async with (
            materialize(job=channel.assignment) as skills,
            self.share(channel=channel, folder=folder) as instructions,
            ClaudeSDKClient(
                options=await self.options(
                    channel=channel, skills=skills, folder=folder, instructions=instructions, texts=texts
                )
            ) as client,
        ):
            try:
                await client.query(prompt=texts[0])
                async for message in client.receive_response():
                    if isinstance(message, AssistantMessage):
                        tools = sum(isinstance(block, ToolUseBlock) for block in message.content)
                        calls += tools
                        if (
                            message.usage is not None
                            and message.message_id is not None
                            and message.message_id not in reported
                        ):
                            usage = usage_for(message=message)
                            await channel.send(
                                kind="usage.updated", usage=usage.summary(requests=1, calls=tools)
                            )
                            reported.add(message.message_id)
                    if isinstance(message, ResultMessage):
                        if message.is_error:
                            if not reported and message.usage is not None:
                                usage = usage_for(message=message)
                                await channel.send(
                                    kind="usage.updated",
                                    usage=usage.summary(requests=message.num_turns, calls=calls),
                                )
                            raise RuntimeError("Claude turn failed")
                        output = (
                            json.dumps(message.structured_output)
                            if message.structured_output is not None
                            else message.result or ""
                        )
                        return result(
                            texts=texts,
                            output=output,
                            session=message.session_id,
                            requests=message.num_turns,
                            usage=usage_for(message=message),
                            calls=calls,
                        )
            except asyncio.CancelledError:
                with suppress(Exception):
                    await client.interrupt()
                raise
        raise RuntimeError("Claude disconnected before completion")
