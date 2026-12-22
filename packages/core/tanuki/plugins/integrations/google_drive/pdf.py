import re
from collections import defaultdict
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta, timezone
from io import BytesIO

from pypdf import PageObject, PdfReader
from pypdf.generic import ArrayObject, DictionaryObject, IndirectObject, PdfObject

from tanuki.plugins.integrations.google_drive.errors import GoogleDriveFormatError
from tanuki.plugins.integrations.google_drive.schema import (
    GoogleDriveComment,
    GoogleDriveCommentKind,
    GoogleDriveExtract,
    GoogleDriveReply,
)

SKIPPED = frozenset({"/Link", "/Widget", "/Popup"})
PDF_DATE = re.compile(r"^D:(\d{4})(\d{2})(\d{2})(\d{2})?(\d{2})?(\d{2})?(?:([+-])(\d{2})'?(\d{2})?'?)?")

PDF_LOGGER = "pypdf"


@dataclass(frozen=True)
class PdfAnnotation:
    key: tuple[int, int] | None
    parent: tuple[int, int] | None
    id: str
    page: int
    entry: DictionaryObject


def read_pdf(data: bytes) -> GoogleDriveExtract:
    reader = PdfReader(BytesIO(data))

    if reader.is_encrypted and not reader.decrypt(""):
        raise GoogleDriveFormatError(reason="it's password protected")

    sections: list[str] = []
    annotations: list[PdfAnnotation] = []

    for number, page in enumerate(reader.pages, start=1):
        sections.append(f"## Page {number}\n{(page.extract_text() or '').strip()}")
        annotations.extend(_annotations(page=page, number=number))

    return GoogleDriveExtract(
        format="pdf", text="\n\n".join(sections), comments=_threads(annotations=annotations)
    )


def _annotations(page: PageObject, number: int) -> list[PdfAnnotation]:
    listed = page.get("/Annots")

    if listed is None or not isinstance(listed.get_object(), ArrayObject):
        return []

    found: list[PdfAnnotation] = []

    for index, reference in enumerate(listed.get_object()):
        entry = reference.get_object()

        if not isinstance(entry, DictionaryObject) or str(entry.get("/Subtype", "")) in SKIPPED:
            continue

        parent = entry.raw_get("/IRT") if "/IRT" in entry else None
        found.append(
            PdfAnnotation(
                key=_key(reference=reference),
                parent=_key(reference=parent),
                id=f"annotation-{number}-{index}",
                page=number,
                entry=entry,
            )
        )

    return found


def _threads(annotations: list[PdfAnnotation]) -> list[GoogleDriveComment]:
    keyed = {annotation.key: annotation for annotation in annotations if annotation.key is not None}
    replies: dict[str, list[PdfAnnotation]] = defaultdict(list)
    roots: list[PdfAnnotation] = []

    for annotation in annotations:
        root = _root(annotation=annotation, keyed=keyed)

        if root is annotation:
            roots.append(annotation)
        else:
            replies[root.id].append(annotation)

    return [
        GoogleDriveComment(
            id=root.id,
            kind=GoogleDriveCommentKind.ANNOTATION,
            author=_author(entry=root.entry),
            text=_text(entry=root.entry),
            created_at=_pdf_date(value=str(root.entry.get("/M", ""))),
            location=f"page {root.page}",
            replies=[
                GoogleDriveReply(
                    author=_author(entry=reply.entry),
                    text=str(reply.entry.get("/Contents", "")).strip(),
                    created_at=_pdf_date(value=str(reply.entry.get("/M", ""))),
                    action=str(reply.entry["/State"]).lower() if "/State" in reply.entry else None,
                )
                for reply in replies[root.id]
            ],
        )
        for root in roots
    ]


def _root(annotation: PdfAnnotation, keyed: dict[tuple[int, int], PdfAnnotation]) -> PdfAnnotation:
    current = annotation
    seen: set[str] = {current.id}

    while current.parent is not None and current.parent in keyed and keyed[current.parent].id not in seen:
        current = keyed[current.parent]
        seen.add(current.id)

    return current


def _key(reference: PdfObject | None) -> tuple[int, int] | None:
    if isinstance(reference, IndirectObject):
        return reference.idnum, reference.generation

    return None


def _author(entry: DictionaryObject) -> str | None:
    return str(entry["/T"]) if "/T" in entry else None


def _text(entry: DictionaryObject) -> str:
    subtype = str(entry.get("/Subtype", "")).lstrip("/")
    contents = str(entry.get("/Contents", "")).strip()
    return f"{subtype}: {contents}" if contents else subtype


def _pdf_date(value: str) -> datetime | None:
    match = PDF_DATE.match(value)

    if match is None:
        return None

    year, month, day, hour, minute, second, sign, offset_hours, offset_minutes = match.groups()
    parts = [int(part) if part else 0 for part in (year, month, day, hour, minute, second)]
    offset = timedelta(hours=int(offset_hours or 0), minutes=int(offset_minutes or 0))

    try:
        zone = timezone(-offset if sign == "-" else offset)
        recorded = datetime(
            year=parts[0],
            month=parts[1],
            day=parts[2],
            hour=parts[3],
            minute=parts[4],
            second=parts[5],
            tzinfo=zone,
        )
    except ValueError:
        return None

    return recorded.astimezone(UTC)
