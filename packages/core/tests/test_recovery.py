import asyncio
import sys
import tempfile
from unittest import IsolatedAsyncioTestCase

import anyio

from tests.worker import CRASH


async def worker(folder: anyio.Path, phase: str) -> int:
    process = await asyncio.create_subprocess_exec(sys.executable, "-m", "tests.worker", str(folder), phase)
    try:
        async with asyncio.timeout(45):
            return await process.wait()
    finally:
        if process.returncode is None:
            process.kill()
            await process.wait()


class RecoveryTests(IsolatedAsyncioTestCase):
    async def assert_completed(self, folder: anyio.Path) -> None:
        self.assertEqual(await (folder / "status").read_text(), "completed")
        self.assertEqual(await (folder / "models").read_text(), "request\n")
        self.assertEqual(len((await (folder / "writes").read_text()).splitlines()), 1)
        self.assertEqual(await (folder / "recorded").read_text(), "True")

    async def test_crash_during_turn_resumes_from_checkpoint(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            folder = anyio.Path(directory)
            self.assertEqual(await worker(folder=folder, phase="between"), CRASH)
            self.assertEqual(await worker(folder=folder, phase="resume"), 0)
            await self.assert_completed(folder=folder)

    async def test_crash_after_completion_replays_result(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            folder = anyio.Path(directory)
            self.assertEqual(await worker(folder=folder, phase="after"), CRASH)
            self.assertEqual(await worker(folder=folder, phase="resume"), 0)
            await self.assert_completed(folder=folder)

    async def test_interrupted_worker_resumes_from_checkpoint(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            folder = anyio.Path(directory)
            self.assertEqual(await worker(folder=folder, phase="interrupted"), 0)
            await self.assert_completed(folder=folder)

    async def test_crash_inside_write_requires_reconciliation(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            folder = anyio.Path(directory)
            self.assertEqual(await worker(folder=folder, phase="during"), CRASH)
            self.assertEqual(await worker(folder=folder, phase="resume"), 0)
            self.assertEqual(await (folder / "status").read_text(), "failed")
            self.assertEqual(len((await (folder / "writes").read_text()).splitlines()), 1)
            self.assertEqual(await (folder / "recorded").read_text(), "False")
