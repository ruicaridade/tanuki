from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SKILLS = PACKAGE / "skills"
SKILL_NAMES = tuple(sorted(path.parent.name for path in SKILLS.glob("*/SKILL.md")))
