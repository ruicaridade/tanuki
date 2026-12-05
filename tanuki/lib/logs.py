import json
import logging
from typing import override

RECORD_ATTRIBUTES = frozenset(vars(logging.makeLogRecord({}))) | {"message", "asctime", "color_message"}
LOG_FORMAT = "%(levelname)s %(name)s: %(message)s"


class FieldFormatter(logging.Formatter):
    @override
    def format(self, record: logging.LogRecord) -> str:
        line = super().format(record)
        fields = {name: value for name, value in vars(record).items() if name not in RECORD_ATTRIBUTES}
        return f"{line} {json.dumps(fields, default=str)}" if fields else line


def configure_logging() -> None:
    handler = logging.StreamHandler()
    handler.setFormatter(FieldFormatter(fmt=LOG_FORMAT))
    logging.basicConfig(level=logging.INFO, handlers=[handler], force=True)
