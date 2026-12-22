from collections.abc import Iterator
from uuid import UUID


class Participants:
    def __init__(self, *user_ids: UUID | None) -> None:
        self._user_ids: list[UUID | None] = []
        self.join(*user_ids)

    def join(self, *user_ids: UUID | None) -> None:
        for user_id in user_ids:
            if user_id not in self._user_ids:
                self._user_ids.append(user_id)

    def __iter__(self) -> Iterator[UUID | None]:
        return iter(self._user_ids)

    def __len__(self) -> int:
        return len(self._user_ids)
