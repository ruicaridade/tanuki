import base64
import hashlib
from datetime import timedelta

from cryptography.fernet import Fernet, InvalidToken
from pydantic import SecretStr

from tanuki.errors.secret import SecretKeyMissingError, SecretUnreadableError


class SecretSeal:
    def __init__(self, key: SecretStr | None) -> None:
        self.fernet = None if key is None else Fernet(key=_derive_key(key=key))

    def available(self) -> bool:
        return self.fernet is not None

    def seal(self, value: str) -> str:
        return self._require().encrypt(data=value.encode()).decode()

    def open(self, sealed: str, max_age: timedelta | None = None) -> str:
        fernet = self._require()
        ttl = None if max_age is None else int(max_age.total_seconds())

        try:
            return fernet.decrypt(token=sealed, ttl=ttl).decode()
        except InvalidToken as error:
            raise SecretUnreadableError from error

    def _require(self) -> Fernet:
        if self.fernet is None:
            raise SecretKeyMissingError

        return self.fernet


def _derive_key(key: SecretStr) -> bytes:
    digest = hashlib.sha256(key.get_secret_value().encode()).digest()
    return base64.urlsafe_b64encode(digest)
