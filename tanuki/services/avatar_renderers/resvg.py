import asyncio
import sys
from typing import override

from tanuki.errors.avatar import AvatarRenderError
from tanuki.lib.avatars import compose_avatar
from tanuki.proto.avatar import AvatarRenderProtocol
from tanuki.schema.avatar import BotAvatar

RASTERIZER = "tanuki.lib.rasterize"
RENDER_TIMEOUT = 30


class ResvgAvatarRenderer(AvatarRenderProtocol):
    @override
    async def render(self, avatar: BotAvatar, size: int) -> bytes:
        svg = compose_avatar(avatar=avatar)
        process = await asyncio.create_subprocess_exec(
            sys.executable,
            "-m",
            RASTERIZER,
            str(size),
            stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
        )

        try:
            output, errors = await asyncio.wait_for(
                process.communicate(input=svg.encode()), timeout=RENDER_TIMEOUT
            )
        except TimeoutError as error:
            process.kill()
            await process.wait()
            raise AvatarRenderError(reason="the renderer timed out") from error

        if process.returncode != 0:
            raise AvatarRenderError(
                reason=errors.decode(errors="replace").strip() or f"exit {process.returncode}"
            )

        return output
