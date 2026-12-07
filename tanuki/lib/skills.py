import hashlib
from dataclasses import dataclass
from pathlib import Path

SKILLS = Path(__file__).resolve().parents[1] / "skills"


@dataclass(frozen=True)
class SkillFile:
    skill: str
    path: str
    body: bytes


def _read_skill_files() -> tuple[SkillFile, ...]:
    return tuple(
        SkillFile(
            skill=path.relative_to(SKILLS).parts[0],
            path=path.relative_to(SKILLS).as_posix(),
            body=path.read_bytes(),
        )
        for path in sorted(SKILLS.rglob("*"))
        if path.is_file()
    )


def _digest(files: tuple[SkillFile, ...]) -> str:
    digest = hashlib.sha256()

    for skill_file in files:
        digest.update(skill_file.path.encode())
        digest.update(hashlib.sha256(skill_file.body).digest())

    return digest.hexdigest()[:16]


SKILL_FILES = _read_skill_files()
SKILL_NAMES = tuple(sorted({skill_file.skill for skill_file in SKILL_FILES}))
SKILLS_DIGEST = _digest(files=SKILL_FILES)
