import asyncio
import sys
from collections.abc import AsyncIterator
from pathlib import Path
from typing import override

from pydantic import ValidationError

from tanuki.plugins.capabilities.memory.proto import SnapshotReaderProtocol
from tanuki.plugins.capabilities.memory.snapshot import (
    SNAPSHOT_BYTES,
    MemoryQuery,
    MemoryResult,
    MessageRow,
    ReactionRow,
)

WORKER = Path(__file__).with_name("snapshot.py")
TIMEOUT = 12


class SnapshotReader(SnapshotReaderProtocol):
    def __init__(self, concurrency: int = 2) -> None:
        self.slots = asyncio.Semaphore(concurrency)

    @override
    async def read(
        self, *, query: MemoryQuery, records: AsyncIterator[MessageRow | ReactionRow]
    ) -> MemoryResult:
        async with self.slots:
            process = await asyncio.create_subprocess_exec(
                sys.executable,
                "-I",
                "-B",
                str(WORKER),
                env={},
                stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.DEVNULL,
            )
            try:
                async with asyncio.timeout(TIMEOUT):
                    return await self._execute(process=process, query=query, records=records)
            except TimeoutError:
                return MemoryResult(error="Query timed out. Narrow the conversation or date range.")
            except BrokenPipeError, ConnectionResetError, ValidationError:
                return MemoryResult(error="Could not read this snapshot. Try a smaller query.")
            finally:
                if process.returncode is None:
                    process.kill()
                await process.wait()

    async def _execute(
        self,
        *,
        process: asyncio.subprocess.Process,
        query: MemoryQuery,
        records: AsyncIterator[MessageRow | ReactionRow],
    ) -> MemoryResult:
        writer = process.stdin
        if writer is None or process.stdout is None:
            return MemoryResult(error="Memory reader unavailable.")

        writer.write(query.model_dump_json().encode() + b"\n")
        size = 0
        async for record in records:
            line = record.model_dump_json().encode() + b"\n"
            size += len(line)
            if size > SNAPSHOT_BYTES:
                return MemoryResult(error="History too large. Set conversation_id, since or before.")
            writer.write(line)
            await writer.drain()

        writer.close()
        output = await process.stdout.read()
        await process.wait()
        return MemoryResult.model_validate_json(output)
