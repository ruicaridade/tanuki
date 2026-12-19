import logging
import re
from typing import override

SECRET_QUERY = re.compile(r"((?:code|state)=)[^&\s]+")
ACCESS_ARGUMENTS = 5


class SecretQueryFilter(logging.Filter):
    @override
    def filter(self, record: logging.LogRecord) -> bool:
        if isinstance(record.args, tuple) and len(record.args) == ACCESS_ARGUMENTS:
            client, method, path, version, status = record.args
            record.args = (client, method, SECRET_QUERY.sub(r"\1[redacted]", str(path)), version, status)

        return True
