from collections.abc import Sequence

from alembic import op

revision: str = "30f43dd7597e"
down_revision: str | None = "3d655a146d0d"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.execute(
        "UPDATE bots SET avatar = (avatar - 'face') "
        "|| jsonb_build_object('eyes', faces.eyes, 'mouth', faces.mouth) "
        "FROM "
        "(VALUES ('content', 'open', 'smile'), ('joyful', 'happy', 'grin'), ('sleepy', 'closed', 'oh'), "
        "('wink', 'wink', 'smile'), ('surprised', 'wide', 'oh'), ('smug', 'lidded', 'smirk')) "
        "AS faces(face, eyes, mouth) "
        "WHERE bots.avatar->>'face' = faces.face"
    )
    op.execute(
        "UPDATE events SET payload = jsonb_set(payload, '{avatar}', ((payload->'avatar') - 'face') "
        "|| jsonb_build_object('eyes', faces.eyes, 'mouth', faces.mouth)) "
        "FROM "
        "(VALUES ('content', 'open', 'smile'), ('joyful', 'happy', 'grin'), ('sleepy', 'closed', 'oh'), "
        "('wink', 'wink', 'smile'), ('surprised', 'wide', 'oh'), ('smug', 'lidded', 'smirk')) "
        "AS faces(face, eyes, mouth) "
        "WHERE events.type = 'bot.avatar.changed' AND events.payload->'avatar'->>'face' = faces.face"
    )


def downgrade() -> None:
    op.execute(
        "UPDATE bots SET avatar = (avatar - 'eyes' - 'mouth' - 'ears') "
        "|| jsonb_build_object('face', faces.face) "
        "FROM "
        "(VALUES ('open', 'content'), ('sparkle', 'content'), ('dots', 'content'), ('happy', 'joyful'), "
        "('closed', 'sleepy'), ('wink', 'wink'), ('wide', 'surprised'), ('lidded', 'smug')) "
        "AS faces(eyes, face) "
        "WHERE bots.avatar->>'eyes' = faces.eyes"
    )
    op.execute(
        "UPDATE events SET payload = jsonb_set(payload, '{avatar}', "
        "((payload->'avatar') - 'eyes' - 'mouth' - 'ears') || jsonb_build_object('face', faces.face)) "
        "FROM "
        "(VALUES ('open', 'content'), ('sparkle', 'content'), ('dots', 'content'), ('happy', 'joyful'), "
        "('closed', 'sleepy'), ('wink', 'wink'), ('wide', 'surprised'), ('lidded', 'smug')) "
        "AS faces(eyes, face) "
        "WHERE events.type = 'bot.avatar.changed' AND events.payload->'avatar'->>'eyes' = faces.eyes"
    )
