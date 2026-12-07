from typing import TYPE_CHECKING, override

from botocore.exceptions import BotoCoreError, ClientError

from tanuki.errors.skill import SkillPublishError
from tanuki.lib.skills import SKILL_FILES, SKILL_NAMES, SKILLS_DIGEST
from tanuki.proto.skill import SkillStoreProtocol

if TYPE_CHECKING:
    from types_aiobotocore_s3 import S3Client


class S3SkillStore(SkillStoreProtocol):
    def __init__(self, client: S3Client, bucket: str) -> None:
        self.client = client
        self.bucket = bucket
        self.prefix = f"skills/{SKILLS_DIGEST}"

    @override
    async def publish(self) -> None:
        try:
            for skill_file in SKILL_FILES:
                await self.client.put_object(
                    Bucket=self.bucket, Key=f"{self.prefix}/{skill_file.path}", Body=skill_file.body
                )
        except (BotoCoreError, ClientError) as error:
            raise SkillPublishError(reason=str(error)) from error

    @override
    def locations(self) -> list[str]:
        return [f"s3://{self.bucket}/{self.prefix}/{name}/" for name in SKILL_NAMES]
