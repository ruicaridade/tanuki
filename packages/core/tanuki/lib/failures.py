from dataclasses import dataclass

import httpx2

from tanuki.errors.base import TanukiError

NOT_SENT = (httpx2.ConnectError, httpx2.ConnectTimeout, httpx2.PoolTimeout)
BUSY = frozenset({403, 429})
REFUSED = frozenset({400, 401, 404, 410, 413, 422})


@dataclass(frozen=True, kw_only=True)
class WriteFailures[Failure: TanukiError]:
    uncertain: type[Failure]
    unavailable: type[Failure]
    refused: type[Failure]

    def unanswered(self, error: httpx2.HTTPError) -> type[Failure]:
        return self.unavailable if isinstance(error, NOT_SENT) else self.uncertain

    def answered(self, response: httpx2.Response) -> type[Failure]:
        if response.status_code in BUSY:
            return self.unavailable

        return self.refused if response.status_code in REFUSED else self.uncertain
