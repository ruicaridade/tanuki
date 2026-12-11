import html
import posixpath
import re
import zipfile
from collections import defaultdict
from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from datetime import datetime
from io import BytesIO
from xml.etree.ElementTree import Element

from defusedxml import ElementTree

from tanuki.plugins.google_drive.errors import GoogleDriveFormatError
from tanuki.plugins.google_drive.render import render_grid
from tanuki.plugins.google_drive.schema import (
    GoogleDriveComment,
    GoogleDriveCommentKind,
    GoogleDriveExtract,
    GoogleDriveReply,
)

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
W14 = "{http://schemas.microsoft.com/office/word/2010/wordml}"
W15 = "{http://schemas.microsoft.com/office/word/2012/wordml}"
S = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
TC = "{http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
P = "{http://schemas.openxmlformats.org/presentationml/2006/main}"
P188 = "{http://schemas.microsoft.com/office/powerpoint/2018/8/main}"
REL = "{http://schemas.openxmlformats.org/package/2006/relationships}"
R_ID = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}id"
PART_LIMIT = 50_000_000
ARCHIVE_LIMIT = 200_000_000
HEADING = re.compile(r"^heading\s*([1-9])$", re.IGNORECASE)
CELL = re.compile(r"^([A-Z]{1,3})([0-9]{1,7})$")
CONTAINERS = frozenset({f"{W}hyperlink", f"{W}smartTag", f"{W}fldSimple", f"{W}customXml"})
INSERTIONS = frozenset({f"{W}ins", f"{W}moveTo"})
DELETIONS = frozenset({f"{W}del", f"{W}moveFrom"})
MOVES = frozenset({f"{W}moveTo", f"{W}moveFrom"})


@dataclass(frozen=True)
class Relationship:
    type: str
    target: str


class OfficePackage:
    def __init__(self, data: bytes) -> None:
        self.archive = zipfile.ZipFile(BytesIO(data))

        if sum(info.file_size for info in self.archive.infolist()) > ARCHIVE_LIMIT:
            raise GoogleDriveFormatError(reason="it unpacks to more than 200 MB")

    def xml(self, name: str) -> Element:
        found = self.optional(name=name)

        if found is None:
            raise GoogleDriveFormatError(reason=f"it has no {name}")

        return found

    def optional(self, name: str) -> Element | None:
        try:
            info = self.archive.getinfo(name)
        except KeyError:
            return None

        if info.file_size > PART_LIMIT:
            raise GoogleDriveFormatError(reason=f"{name} is larger than 50 MB")

        return ElementTree.fromstring(self.archive.read(info))

    def relationships(self, part: str) -> dict[str, Relationship]:
        directory, name = posixpath.split(part)
        root = self.optional(name=posixpath.join(directory, "_rels", f"{name}.rels"))

        if root is None:
            return {}

        found: dict[str, Relationship] = {}

        for relationship in root.iter(f"{REL}Relationship"):
            identifier = relationship.get("Id")
            target = relationship.get("Target")

            if identifier is None or target is None or relationship.get("TargetMode") == "External":
                continue

            resolved = target.lstrip("/") if target.startswith("/") else posixpath.join(directory, target)
            found[identifier] = Relationship(
                type=relationship.get("Type", ""), target=posixpath.normpath(resolved)
            )

        return found


def read_docx(data: bytes) -> GoogleDriveExtract:
    package = OfficePackage(data=data)
    document = package.xml(name="word/document.xml")
    body = document.find(f"{W}body")
    writer = DocxWriter()
    text = "\n".join(line for line in writer.blocks(parent=body) if line.strip()) if body is not None else ""

    return GoogleDriveExtract(
        format="word document",
        text=text,
        comments=_docx_comments(package=package, quoted=writer.quoted),
    )


class DocxWriter:
    def __init__(self) -> None:
        self.open: list[str] = []
        self.quoted: dict[str, list[str]] = defaultdict(list)

    def blocks(self, parent: Element) -> list[str]:
        lines: list[str] = []

        for child in parent:
            if child.tag == f"{W}p":
                lines.append(self.paragraph(paragraph=child))
            elif child.tag == f"{W}tbl":
                lines.append(self.table(table=child))
            elif child.tag == f"{W}sdt":
                content = child.find(f"{W}sdtContent")
                lines.extend(self.blocks(parent=content) if content is not None else [])
            elif child.tag == f"{W}customXml":
                lines.extend(self.blocks(parent=child))
            else:
                marker = self.inline(element=child)

                if marker:
                    lines.append(marker)

        return lines

    def paragraph(self, paragraph: Element) -> str:
        text = "".join(self.inline(element=child) for child in paragraph if child.tag != f"{W}pPr")
        properties = paragraph.find(f"{W}pPr")

        if properties is None:
            return text

        style = properties.find(f"{W}pStyle")
        heading = HEADING.match(style.get(f"{W}val", "")) if style is not None else None

        if style is not None and style.get(f"{W}val") == "Title" and text.strip():
            return f"# {text}"

        if heading is not None and text.strip():
            return f"{'#' * int(heading.group(1))} {text}"

        numbering = properties.find(f"{W}numPr")

        if numbering is not None:
            level = numbering.find(f"{W}ilvl")
            depth = int(level.get(f"{W}val", "0")) if level is not None else 0
            return f"{'  ' * depth}- {text}"

        return text

    def table(self, table: Element) -> str:
        rows: list[str] = []

        for row in table.iter(f"{W}tr"):
            cells = [
                " ".join(line for line in self.blocks(parent=cell) if line.strip()).replace("\n", " ")
                for cell in row.findall(f"{W}tc")
            ]
            rows.append("| " + " | ".join(cells) + " |")

        return "\n".join(rows)

    def inline(self, element: Element) -> str:
        tag = element.tag

        if tag == f"{W}r":
            return self.run(run=element)

        if tag in INSERTIONS or tag in DELETIONS:
            inner = "".join(self.inline(element=child) for child in element)
            return _change(kind="ins" if tag in INSERTIONS else "del", element=element, inner=inner)

        if tag in (f"{W}commentRangeStart", f"{W}commentRangeEnd"):
            return self.comment_marker(element=element)

        children: Iterable[Element] = element if tag in CONTAINERS else ()

        if tag == f"{W}sdt":
            children = element.find(f"{W}sdtContent") or ()

        return "".join(self.inline(element=child) for child in children)

    def comment_marker(self, element: Element) -> str:
        identifier = element.get(f"{W}id", "")

        if element.tag == f"{W}commentRangeStart":
            self.open.append(identifier)
            return f'<comment id="file-{identifier}">'

        if identifier in self.open:
            self.open.remove(identifier)

        return "</comment>"

    def run(self, run: Element) -> str:
        parts: list[str] = []

        for child in run:
            if child.tag in (f"{W}t", f"{W}delText"):
                parts.append(child.text or "")
            elif child.tag == f"{W}tab":
                parts.append("\t")
            elif child.tag in (f"{W}br", f"{W}cr"):
                parts.append("\n")
            elif child.tag == f"{W}noBreakHyphen":
                parts.append("-")

        text = "".join(parts)

        for identifier in self.open:
            self.quoted[identifier].append(text)

        return text


def _change(kind: str, element: Element, inner: str) -> str:
    if not inner:
        return ""

    attributes = [
        f'{name}="{html.escape(value, quote=True)}"'
        for name, value in (("author", element.get(f"{W}author")), ("date", element.get(f"{W}date")))
        if value is not None and value != ""
    ]

    if element.tag in MOVES:
        attributes.append('moved="true"')

    opening = " ".join((kind, *attributes))
    return f"<{opening}>{inner}</{kind}>"


def _docx_comments(package: OfficePackage, quoted: Mapping[str, list[str]]) -> list[GoogleDriveComment]:
    root = package.optional(name="word/comments.xml")

    if root is None:
        return []

    states: dict[str, tuple[str | None, bool]] = {}
    extended = package.optional(name="word/commentsExtended.xml")

    if extended is not None:
        for state in extended.iter(f"{W15}commentEx"):
            paragraph_id = state.get(f"{W15}paraId")

            if paragraph_id is not None:
                states[paragraph_id] = (state.get(f"{W15}paraIdParent"), state.get(f"{W15}done") == "1")

    entries: list[tuple[str, Element, str | None]] = []

    for comment in root.iter(f"{W}comment"):
        paragraphs = comment.findall(f".//{W}p")
        paragraph_id = paragraphs[-1].get(f"{W14}paraId") if paragraphs else None
        entries.append((comment.get(f"{W}id", ""), comment, paragraph_id))

    by_paragraph = {
        paragraph_id: identifier for identifier, _, paragraph_id in entries if paragraph_id is not None
    }
    replies: dict[str, list[GoogleDriveReply]] = defaultdict(list)
    tops: list[tuple[str, Element, bool]] = []

    for identifier, comment, paragraph_id in entries:
        parent, done = states.get(paragraph_id or "", (None, False))
        parent_id = by_paragraph.get(parent) if parent is not None else None

        if parent_id is not None:
            replies[parent_id].append(
                GoogleDriveReply(
                    author=comment.get(f"{W}author"),
                    text=_paragraph_text(element=comment),
                    created_at=_timestamp(value=comment.get(f"{W}date")),
                )
            )
        else:
            tops.append((identifier, comment, done))

    return [
        GoogleDriveComment(
            id=f"file-{identifier}",
            kind=GoogleDriveCommentKind.COMMENT,
            author=comment.get(f"{W}author"),
            text=_paragraph_text(element=comment),
            created_at=_timestamp(value=comment.get(f"{W}date")),
            quoted="".join(quoted.get(identifier, [])).strip() or None,
            resolved=done,
            replies=replies.get(identifier, []),
        )
        for identifier, comment, done in tops
    ]


def _paragraph_text(element: Element) -> str:
    return "\n".join(
        "".join(text.text or "" for text in paragraph.iter(f"{W}t")) for paragraph in element.iter(f"{W}p")
    ).strip()


def read_xlsx(data: bytes) -> GoogleDriveExtract:
    package = OfficePackage(data=data)
    workbook = package.xml(name="xl/workbook.xml")
    relationships = package.relationships(part="xl/workbook.xml")
    shared = _shared_strings(root=package.optional(name="xl/sharedStrings.xml"))
    persons = _names(
        elements=_iter(root=package.optional(name="xl/persons/person.xml"), tag=f"{TC}person"),
        key="id",
        value="displayName",
    )
    sections: list[str] = []
    comments: list[GoogleDriveComment] = []

    for sheet in workbook.iter(f"{S}sheet"):
        title = sheet.get("name", "")
        relationship = relationships.get(sheet.get(R_ID, ""))

        if relationship is None:
            continue

        root = package.xml(name=relationship.target)
        grid: dict[tuple[int, int], str] = {}

        for cell in root.iter(f"{S}c"):
            position = _position(reference=cell.get("r", ""))
            value = _cell_value(cell=cell, shared=shared)

            if position is not None and value:
                grid[position] = value

        sections.append(render_grid(title=title, grid=grid))
        comments.extend(
            _sheet_comments(package=package, part=relationship.target, title=title, persons=persons)
        )

    return GoogleDriveExtract(format="excel workbook", text="\n\n".join(sections), comments=comments)


def _sheet_comments(
    package: OfficePackage, part: str, title: str, persons: Mapping[str, str]
) -> list[GoogleDriveComment]:
    relationships = package.relationships(part=part).values()
    comments: list[GoogleDriveComment] = []
    threaded: set[str] = set()

    for relationship in relationships:
        if relationship.type.endswith("/threadedComment"):
            found = _threaded_comments(
                root=package.xml(name=relationship.target), title=title, persons=persons
            )
            threaded.update(comment.location or "" for comment in found)
            comments.extend(found)

    for relationship in relationships:
        if relationship.type.endswith("/comments"):
            root = package.xml(name=relationship.target)
            authors = [author.text or "" for author in root.iter(f"{S}author")]

            for index, note in enumerate(root.iter(f"{S}comment")):
                location = f"{title}!{note.get('ref', '')}"

                if location in threaded:
                    continue

                author_index = int(note.get("authorId", "-1"))
                comments.append(
                    GoogleDriveComment(
                        id=f"note-{location}-{index}",
                        kind=GoogleDriveCommentKind.NOTE,
                        author=authors[author_index] if 0 <= author_index < len(authors) else None,
                        text="".join(text.text or "" for text in note.iter(f"{S}t")).strip(),
                        created_at=None,
                        location=location,
                    )
                )

    return comments


def _threaded_comments(root: Element, title: str, persons: Mapping[str, str]) -> list[GoogleDriveComment]:
    replies: dict[str, list[GoogleDriveReply]] = defaultdict(list)
    tops: list[Element] = []

    for comment in root.iter(f"{TC}threadedComment"):
        parent = comment.get("parentId")

        if parent is not None and parent != "":
            replies[parent].append(
                GoogleDriveReply(
                    author=persons.get(comment.get("personId", "")),
                    text=_threaded_text(comment=comment),
                    created_at=_timestamp(value=comment.get("dT")),
                )
            )
        else:
            tops.append(comment)

    return [
        GoogleDriveComment(
            id=f"file-{comment.get('id', '')}",
            kind=GoogleDriveCommentKind.COMMENT,
            author=persons.get(comment.get("personId", "")),
            text=_threaded_text(comment=comment),
            created_at=_timestamp(value=comment.get("dT")),
            location=f"{title}!{comment.get('ref', '')}",
            resolved=comment.get("done") == "1",
            replies=replies.get(comment.get("id", ""), []),
        )
        for comment in tops
    ]


def _threaded_text(comment: Element) -> str:
    text = comment.find(f"{TC}text")
    return (text.text or "").strip() if text is not None else ""


def _shared_strings(root: Element | None) -> list[str]:
    if root is None:
        return []

    strings: list[str] = []

    for item in root.iter(f"{S}si"):
        plain = item.find(f"{S}t")

        if plain is not None:
            strings.append(plain.text or "")
        else:
            strings.append("".join(text.text or "" for text in item.findall(f"{S}r/{S}t")))

    return strings


def _cell_value(cell: Element, shared: list[str]) -> str:
    kind = cell.get("t")
    value = cell.find(f"{S}v")
    raw = value.text or "" if value is not None else ""

    if kind == "s":
        index = int(raw) if raw.isdigit() else -1
        return shared[index] if 0 <= index < len(shared) else ""

    if kind == "inlineStr":
        return "".join(text.text or "" for text in cell.iter(f"{S}t"))

    if kind == "b":
        return "TRUE" if raw == "1" else "FALSE"

    return raw


def _position(reference: str) -> tuple[int, int] | None:
    match = CELL.match(reference)

    if match is None:
        return None

    column = 0

    for letter in match.group(1):
        column = column * 26 + (ord(letter) - ord("A") + 1)

    return int(match.group(2)) - 1, column - 1


def read_pptx(data: bytes) -> GoogleDriveExtract:
    package = OfficePackage(data=data)
    presentation = package.xml(name="ppt/presentation.xml")
    relationships = package.relationships(part="ppt/presentation.xml")
    legacy_authors = _names(
        elements=_iter(root=package.optional(name="ppt/commentAuthors.xml"), tag=f"{P}cmAuthor"),
        key="id",
        value="name",
    )
    authors = _names(
        elements=_iter(root=package.optional(name="ppt/authors.xml"), tag=f"{P188}author"),
        key="id",
        value="name",
    )
    sections: list[str] = []
    comments: list[GoogleDriveComment] = []

    for number, slide in enumerate(presentation.iter(f"{P}sldId"), start=1):
        relationship = relationships.get(slide.get(R_ID, ""))

        if relationship is None:
            continue

        root = package.xml(name=relationship.target)
        section = f"## Slide {number}\n" + "\n".join(_drawing_lines(element=root))
        location = f"slide {number}"

        for related in package.relationships(part=relationship.target).values():
            if related.type.endswith("/notesSlide"):
                notes = _speaker_notes(root=package.xml(name=related.target))

                if notes:
                    section += f"\n\nSpeaker notes:\n{notes}"
            elif related.type.endswith("/comments"):
                comments.extend(
                    _slide_comments(
                        root=package.xml(name=related.target),
                        location=location,
                        legacy_authors=legacy_authors,
                        authors=authors,
                    )
                )

        sections.append(section.strip())

    return GoogleDriveExtract(format="powerpoint presentation", text="\n\n".join(sections), comments=comments)


def _drawing_lines(element: Element) -> list[str]:
    return [
        text for text in (_drawing_text(paragraph=paragraph) for paragraph in element.iter(f"{A}p")) if text
    ]


def _drawing_text(paragraph: Element) -> str:
    return "".join(text.text or "" for text in paragraph.iter(f"{A}t")).strip()


def _speaker_notes(root: Element) -> str:
    lines: list[str] = []

    for shape in root.iter(f"{P}sp"):
        placeholder = shape.find(f"{P}nvSpPr/{P}nvPr/{P}ph")

        if placeholder is None or placeholder.get("type") != "body":
            continue

        lines.extend(_drawing_lines(element=shape))

    return "\n".join(lines)


def _slide_comments(
    root: Element, location: str, legacy_authors: Mapping[str, str], authors: Mapping[str, str]
) -> list[GoogleDriveComment]:
    if root.tag == f"{P}cmLst":
        return [
            GoogleDriveComment(
                id=f"file-{location}-{comment.get('idx', index)}",
                kind=GoogleDriveCommentKind.COMMENT,
                author=legacy_authors.get(comment.get("authorId", "")),
                text=(comment.findtext(f"{P}text") or "").strip(),
                created_at=_timestamp(value=comment.get("dt")),
                location=location,
            )
            for index, comment in enumerate(root.iter(f"{P}cm"))
        ]

    return [
        GoogleDriveComment(
            id=f"file-{comment.get('id', '')}",
            kind=GoogleDriveCommentKind.COMMENT,
            author=authors.get(comment.get("authorId", "")),
            text=_body_text(element=comment.find(f"{P188}txBody")),
            created_at=_timestamp(value=comment.get("created")),
            location=location,
            resolved=comment.get("status") == "resolved",
            replies=[
                GoogleDriveReply(
                    author=authors.get(reply.get("authorId", "")),
                    text=_body_text(element=reply.find(f"{P188}txBody")),
                    created_at=_timestamp(value=reply.get("created")),
                )
                for reply in comment.iter(f"{P188}reply")
            ],
        )
        for comment in root.findall(f"{P188}cm")
    ]


def _body_text(element: Element | None) -> str:
    if element is None:
        return ""

    return "\n".join(_drawing_lines(element=element))


def _iter(root: Element | None, tag: str) -> Iterable[Element]:
    return root.iter(tag) if root is not None else ()


def _names(elements: Iterable[Element], key: str, value: str) -> dict[str, str]:
    return {
        identifier: name
        for element in elements
        if (identifier := element.get(key)) is not None and (name := element.get(value)) is not None
    }


def _timestamp(value: str | None) -> datetime | None:
    if value is None or value == "":
        return None

    try:
        return datetime.fromisoformat(value)
    except ValueError:
        return None
