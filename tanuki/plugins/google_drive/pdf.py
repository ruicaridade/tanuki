import re
from datetime import UTC, datetime
from io import BytesIO

from pypdf import PdfReader
from pypdf.generic import ArrayObject, DictionaryObject

from tanuki.plugins.google_drive.errors import GoogleDriveFormatError
from tanuki.plugins.google_drive.schema import GoogleDriveComment, GoogleDriveCommentKind, GoogleDriveExtract

SKIPPED = frozenset({"/Link", "/Widget", "/Popup"})
PDF_DATE = re.compile(r"^D:(\d{4})(\d{2})(\d{2})(\d{2})?(\d{2})?(\d{2})?")


def read_pdf(data: bytes) -> GoogleDriveExtract:
    reader = PdfReader(BytesIO(data))

    if reader.is_encrypted and not reader.decrypt(""):
        raise GoogleDriveFormatError(reason="it's password protected")

    sections: list[str] = []
    comments: list[GoogleDriveComment] = []

    for number, page in enumerate(reader.pages, start=1):
        sections.append(f"## Page {number}\n{(page.extract_text() or '').strip()}")
        annotations = page.get("/Annots")

        if annotations is None:
            continue

        listed = annotations.get_object()

        if not isinstance(listed, ArrayObject):
            continue

        for index, reference in enumerate(listed):
            annotation = reference.get_object()

            if not isinstance(annotation, DictionaryObject):
                continue

            subtype = str(annotation.get("/Subtype", ""))

            if subtype in SKIPPED:
                continue

            contents = str(annotation.get("/Contents", "")).strip()
            comments.append(
                GoogleDriveComment(
                    id=f"annotation-{number}-{index}",
                    kind=GoogleDriveCommentKind.ANNOTATION,
                    author=str(annotation["/T"]) if "/T" in annotation else None,
                    text=f"{subtype.lstrip('/')}: {contents}" if contents else subtype.lstrip("/"),
                    created_at=_pdf_date(value=str(annotation.get("/M", ""))),
                    location=f"page {number}",
                )
            )

    return GoogleDriveExtract(format="pdf", text="\n\n".join(sections), comments=comments)


def _pdf_date(value: str) -> datetime | None:
    match = PDF_DATE.match(value)

    if match is None:
        return None

    parts = [int(part) if part else 0 for part in match.groups()]

    try:
        return datetime(
            year=parts[0],
            month=parts[1],
            day=parts[2],
            hour=parts[3],
            minute=parts[4],
            second=parts[5],
            tzinfo=UTC,
        )
    except ValueError:
        return None
