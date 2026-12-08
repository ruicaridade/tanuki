import hashlib

PUBLIC_MEMORY_ACTOR = "public"
PRIVATE_MEMORY_PREFIX = "private"
MEMORY_ACTOR_LIMIT = 100


def private_memory_actor(*parts: str) -> str:
    actor = "-".join((PRIVATE_MEMORY_PREFIX, *parts))

    if len(actor) <= MEMORY_ACTOR_LIMIT:
        return actor

    return f"{PRIVATE_MEMORY_PREFIX}-{hashlib.sha256(actor.encode()).hexdigest()}"


def visible_memory_actors(memory_actor_id: str) -> list[str]:
    if memory_actor_id == PUBLIC_MEMORY_ACTOR:
        return [PUBLIC_MEMORY_ACTOR]

    return [PUBLIC_MEMORY_ACTOR, memory_actor_id]
