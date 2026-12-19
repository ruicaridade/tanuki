import html
import posixpath
import re
import zipfile
from collections import defaultdict
from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from datetime import datetime
from io import BytesIO
from itertools import groupby
from xml.etree.ElementTree import Element

from defusedxml import ElementTree

from tanuki.plugins.integrations.google_drive.errors import GoogleDriveFormatError
from tanuki.plugins.integrations.google_drive.render import render_grid
from tanuki.plugins.integrations.google_drive.schema import (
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
COMMENT_MARKERS = frozenset({f"{W}commentRangeStart", f"{W}commentRangeEnd"})
NOTE_SEPARATORS = frozenset({"separator", "continuationSeparator", "continuationNotice"})
CELL_CHANGES = {
    f"{W}cellIns": ("ins", None),
    f"{W}cellDel": ("del", None),
    f"{W}cellMerge": ("format", "cell merge"),
    f"{W}tcPrChange": ("format", "cell properties"),
}
ROW_CHANGES = {
    **dict.fromkeys(INSERTIONS, ("ins", None)),
    **dict.fromkeys(DELETIONS, ("del", None)),
    f"{W}trPrChange": ("format", "row properties"),
}
EMPTY_CELL = "(empty cell)"
SECTION = "(section layout)"
OFF_VALUES = frozenset({"0", "false", "off"})
TOGGLES = frozenset({"b", "i", "strike", "dstrike", "caps", "smallCaps", "vanish", "keepNext", "keepLines"})
PROPERTY_LABELS = {
    "b": "bold",
    "i": "italic",
    "strike": "struck through",
    "dstrike": "double struck through",
    "caps": "all caps",
    "smallCaps": "small caps",
    "vanish": "hidden",
    "u": "underline",
    "color": "colour",
    "highlight": "highlight",
    "rFonts": "font",
    "sz": "size",
    "vertAlign": "position",
    "rStyle": "character style",
    "pStyle": "style",
    "jc": "alignment",
    "ind": "indent",
    "spacing": "spacing",
    "numPr": "list numbering",
    "keepNext": "keep with next",
    "keepLines": "keep lines together",
    "pageBreakBefore": "page break before",
    "shd": "shading",
    "pBdr": "borders",
    "tabs": "tab stops",
    "outlineLvl": "outline level",
    "pgSz": "page size",
    "pgMar": "margins",
    "cols": "columns",
    "type": "section start",
    "pgNumType": "page numbering",
    "titlePg": "different first page",
}
RUN_IGNORED = frozenset({f"{W}{tag}" for tag in ("rPrChange", "bCs", "iCs", "szCs", "lang", "ins", "del")})
PARAGRAPH_IGNORED = frozenset({f"{W}{tag}" for tag in ("rPr", "pPrChange", "sectPr")})
SECTION_IGNORED = frozenset({f"{W}{tag}" for tag in ("sectPrChange", "headerReference", "footerReference")})
TWIPS = 20
LINE_UNITS = 240
STRICT_NAMESPACES = {
    "http://purl.oclc.org/ooxml/wordprocessingml/main": W[1:-1],
    "http://purl.oclc.org/ooxml/spreadsheetml/main": S[1:-1],
    "http://purl.oclc.org/ooxml/presentationml/main": P[1:-1],
    "http://purl.oclc.org/ooxml/drawingml/main": A[1:-1],
    "http://purl.oclc.org/ooxml/officeDocument/relationships": R_ID[1 : R_ID.index("}")],
}
MC = "{http://schemas.openxmlformats.org/markup-compatibility/2006}"
DRAWINGS = frozenset({f"{W}drawing", f"{W}pict", f"{MC}AlternateContent"})
REVISIONS = frozenset(
    {
        f"{S}{tag}"
        for tag in ("rcc", "rrc", "rm", "ris", "rsnm", "rfmt", "rdn", "rcmt", "rcv", "rqt", "rcft", "raf")
    }
)
ROW_ACTIONS = {
    "insertRow": ("ins", "row"),
    "deleteRow": ("del", "row"),
    "insertCol": ("ins", "column"),
    "deleteCol": ("del", "column"),
}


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

        return _transitional(root=ElementTree.fromstring(self.archive.read(info)))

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
    margins: dict[str, list[str]] = {"Header": [], "Footer": []}

    for relationship in package.relationships(part="word/document.xml").values():
        label = "Header" if relationship.type.endswith("/header") else None
        label = "Footer" if relationship.type.endswith("/footer") else label

        if label is not None:
            text = writer.text(parent=package.xml(name=relationship.target))

            if text and f"{label}:\n{text}" not in margins[label]:
                margins[label].append(f"{label}:\n{text}")

    sections = [
        *margins["Header"],
        writer.text(parent=body) if body is not None else "",
        *margins["Footer"],
        _docx_notes(package=package, writer=writer, name="footnotes", prefix=""),
        _docx_notes(package=package, writer=writer, name="endnotes", prefix="e"),
    ]
    text = "\n\n".join(section for section in sections if section)

    return GoogleDriveExtract(
        format="word document",
        text=text,
        comments=_docx_comments(package=package, quoted=writer.quoted),
    )


def _docx_notes(package: OfficePackage, writer: DocxWriter, name: str, prefix: str) -> str:
    root = package.optional(name=f"word/{name}.xml")

    if root is None:
        return ""

    tag = name[:-1]
    notes = [
        f"[^{prefix}{note.get(f'{W}id', '')}]: {writer.text(parent=note)}"
        for note in root.iter(f"{W}{tag}")
        if note.get(f"{W}type") not in NOTE_SEPARATORS
    ]
    return "\n".join(notes)


class DocxWriter:
    def __init__(self) -> None:
        self.open: list[str] = []
        self.quoted: dict[str, list[str]] = defaultdict(list)

    def text(self, parent: Element) -> str:
        return "\n".join(line for line in self.blocks(parent=parent) if line.strip()).strip()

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
            elif child.tag == f"{W}sectPr":
                lines.append(_section(properties=child))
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

        change = properties.find(f"{W}pPrChange")

        if change is not None:
            described = _property_changes(
                before=change.find(f"{W}pPr"), after=properties, ignored=PARAGRAPH_IGNORED
            )
            text = _change(kind="format", element=change, inner=text, change=described)

        section = properties.find(f"{W}sectPr")

        if section is not None:
            text += _section(properties=section)

        for mark in properties.findall(f"{W}rPr/*"):
            if mark.tag in INSERTIONS or mark.tag in DELETIONS:
                text += _change(kind="ins" if mark.tag in INSERTIONS else "del", element=mark, inner="¶")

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

        for row in _wrapped(parent=table, tag=f"{W}tr"):
            line = (
                "| " + " | ".join(self.cell(cell=cell) for cell in _wrapped(parent=row, tag=f"{W}tc")) + " |"
            )
            rows.append(_changes(marks=row.findall(f"{W}trPr/*"), changes=ROW_CHANGES, inner=line))

        text = "\n".join(rows)
        grid = table.find(f"{W}tblGrid/{W}tblGridChange")

        if grid is not None:
            before = _column_widths(grid=grid.find(f"{W}tblGrid"))
            after = _column_widths(grid=table.find(f"{W}tblGrid"))
            text = _change(
                kind="format", element=grid, inner=text, change=f"column widths {after} (was {before})"
            )

        change = table.find(f"{W}tblPr/{W}tblPrChange")

        if change is None:
            return text

        before = _table_style(properties=change.find(f"{W}tblPr"))
        after = _table_style(properties=table.find(f"{W}tblPr"))
        described = f"table style {before} to {after}" if before != after else "table properties"
        return _change(kind="format", element=change, inner=text, change=described)

    def textboxes(self, element: Element) -> str:
        if element.tag == f"{MC}AlternateContent":
            branches = [*element.findall(f"{MC}Choice"), *element.findall(f"{MC}Fallback")]
            found = next((boxes for branch in branches if (boxes := _outermost(element=branch))), [])
        else:
            found = _outermost(element=element)

        return "".join(f"\n<textbox>\n{self.text(parent=box)}\n</textbox>\n" for box in found)

    def cell(self, cell: Element) -> str:
        text = " ".join(line for line in self.blocks(parent=cell) if line.strip()).replace("\n", " ")
        marks = cell.findall(f"{W}tcPr/*")

        if not text and any(mark.tag in CELL_CHANGES for mark in marks):
            text = EMPTY_CELL

        return _changes(marks=marks, changes=CELL_CHANGES, inner=text)

    def inline(self, element: Element) -> str:
        tag = element.tag

        if tag == f"{W}r":
            return self.run(run=element)

        if tag in INSERTIONS or tag in DELETIONS:
            kind = "ins" if tag in INSERTIONS else "del"
            parts: list[str] = []

            for markers, children in groupby(element, key=lambda child: child.tag in COMMENT_MARKERS):
                inner = "".join(self.inline(element=child) for child in children)
                parts.append(inner if markers else _change(kind=kind, element=element, inner=inner))

            return "".join(parts)

        if tag in COMMENT_MARKERS:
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
            elif child.tag == f"{W}footnoteReference":
                parts.append(f"[^{child.get(f'{W}id', '')}]")
            elif child.tag == f"{W}endnoteReference":
                parts.append(f"[^e{child.get(f'{W}id', '')}]")
            elif child.tag in DRAWINGS:
                parts.append(self.textboxes(element=child))

        text = "".join(parts)

        for identifier in self.open:
            self.quoted[identifier].append(text)

        properties = run.find(f"{W}rPr")
        change = properties.find(f"{W}rPrChange") if properties is not None else None

        if change is None:
            return text

        described = _property_changes(before=change.find(f"{W}rPr"), after=properties, ignored=RUN_IGNORED)
        return _change(kind="format", element=change, inner=text, change=described)


def _changes(marks: Iterable[Element], changes: Mapping[str, tuple[str, str | None]], inner: str) -> str:
    for mark in marks:
        if mark.tag in changes:
            kind, change = changes[mark.tag]
            inner = _change(kind=kind, element=mark, inner=inner, change=change)

    return inner


def _change(kind: str, element: Element, inner: str, change: str | None = None) -> str:
    return _mark(
        kind=kind,
        author=element.get(f"{W}author"),
        date=element.get(f"{W}date"),
        inner=inner,
        moved=element.tag in MOVES,
        change=change,
    )


def _mark(
    *,
    kind: str,
    author: str | None,
    date: str | None,
    inner: str,
    moved: bool = False,
    change: str | None = None,
) -> str:
    if not inner:
        return ""

    attributes = [
        f'{name}="{html.escape(value, quote=True)}"'
        for name, value in (("author", author), ("date", date), ("change", change))
        if value is not None and value != ""
    ]

    if moved:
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

    titles = {sheet.get("sheetId", ""): sheet.get("name", "") for sheet in workbook.iter(f"{S}sheet")}
    revisions = [
        line
        for revision in relationships.values()
        if revision.type.endswith("/revisionHeaders")
        for line in _revisions(package=package, part=revision.target, titles=titles, shared=shared)
    ]

    if revisions:
        sections.append("## Tracked changes\n" + "\n".join(revisions))

    return GoogleDriveExtract(format="excel workbook", text="\n\n".join(sections), comments=comments)


def _revisions(package: OfficePackage, part: str, titles: Mapping[str, str], shared: list[str]) -> list[str]:
    headers = package.xml(name=part)
    logs = package.relationships(part=part)
    lines: list[str] = []

    for header in headers.iter(f"{S}header"):
        log = logs.get(header.get(R_ID, ""))

        if log is None:
            continue

        author, date = header.get("userName"), header.get("dateTime")

        for revision in package.xml(name=log.target):
            lines.extend(
                _revision_lines(revision=revision, titles=titles, shared=shared, author=author, date=date)
            )

    return lines


def _revision_lines(
    *,
    revision: Element,
    titles: Mapping[str, str],
    shared: list[str],
    author: str | None,
    date: str | None,
    depth: int = 0,
) -> list[str]:
    line = _revision(revision=revision, titles=titles, shared=shared, author=author, date=date)
    nested = [
        found
        for child in revision
        if child.tag in REVISIONS
        for found in _revision_lines(
            revision=child, titles=titles, shared=shared, author=author, date=date, depth=depth + 1
        )
    ]
    return [f"{'  ' * depth}- {line}", *nested] if line else nested


def _revision(
    revision: Element, titles: Mapping[str, str], shared: list[str], author: str | None, date: str | None
) -> str:
    sheet = titles.get(revision.get("sId", ""), f"sheet {revision.get('sId', '')}")
    tag = revision.tag.removeprefix(S)

    if tag == "rcc":
        old, new = revision.find(f"{S}oc"), revision.find(f"{S}nc")
        cell = new if new is not None else old
        reference = cell.get("r", "") if cell is not None else ""
        before = _revised_value(cell=old, shared=shared)
        after = _revised_value(cell=new, shared=shared)
        removed = _mark(kind="del", author=author, date=date, inner=before)
        added = _mark(kind="ins", author=author, date=date, inner=after)
        return f"{sheet}!{reference}: {removed}{added}"

    if tag == "rsnm":
        removed = _mark(kind="del", author=author, date=date, inner=revision.get("oldName", ""))
        added = _mark(kind="ins", author=author, date=date, inner=revision.get("newName", ""))
        return f"sheet renamed {removed}{added}"

    if tag == "rdn":
        removed = _mark(
            kind="del", author=author, date=date, inner=_formula(element=revision.find(f"{S}oldFormula"))
        )
        added = _mark(
            kind="ins", author=author, date=date, inner=_formula(element=revision.find(f"{S}formula"))
        )
        return f"name {revision.get('name', '')}: {removed}{added}"

    if tag == "rcmt":
        sheet = titles.get(revision.get("sheetId", ""), f"sheet {revision.get('sheetId', '')}")
        kind = "del" if revision.get("action") == "delete" else "ins"
        inner = f"comment by {revision.get('author', 'someone')}"
        return (
            f"{sheet}!{revision.get('cell', '')}: {_mark(kind=kind, author=author, date=date, inner=inner)}"
        )

    change = _structure_change(revision=revision, tag=tag)

    if change is None:
        unknown = f"a change Tanuki can't show ({tag})"
        return f"{sheet}: {unknown}" if revision.get("sId") is not None else unknown

    kind, inner, scoped = change
    line = _mark(kind=kind, author=author, date=date, inner=inner, moved=tag == "rm")
    return f"{sheet}: {line}" if scoped else line


def _structure_change(revision: Element, tag: str) -> tuple[str, str, bool] | None:
    if tag == "rrc" and revision.get("action") in ROW_ACTIONS:
        kind, noun = ROW_ACTIONS[revision.get("action", "")]
        return kind, f"{noun} {revision.get('ref', '')}", True

    if tag == "ris":
        return "ins", f"sheet {revision.get('name', '')}", False

    if tag == "rm":
        return "ins", f"{revision.get('source', '')} to {revision.get('destination', '')}", True

    if tag == "rfmt":
        return "format", revision.get("sqref", ""), True

    return None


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


def _revised_value(cell: Element | None, shared: list[str]) -> str:
    if cell is None:
        return ""

    value = _cell_value(cell=cell, shared=shared)
    formula = _formula(element=cell.find(f"{S}f"))

    if not formula:
        return value

    return f"{formula} (shows {value})" if value else formula


def _formula(element: Element | None) -> str:
    text = element.text if element is not None else None

    if text is None or text == "":
        return ""

    return f"={text.removeprefix('=')}"


def _column_widths(grid: Element | None) -> str:
    widths = [column.get(f"{W}w", "") for column in grid.findall(f"{W}gridCol")] if grid is not None else []
    return ", ".join(_measure(name="", value=width, rule=None).strip() for width in widths) or "none"


def _table_style(properties: Element | None) -> str:
    style = properties.find(f"{W}tblStyle") if properties is not None else None
    return style.get(f"{W}val", "none") if style is not None else "none"


def _wrapped(parent: Element, tag: str) -> list[Element]:
    found: list[Element] = []

    for child in parent:
        if child.tag == tag:
            found.append(child)
        elif child.tag == f"{W}sdt":
            content = child.find(f"{W}sdtContent")
            found.extend(_wrapped(parent=content, tag=tag) if content is not None else [])
        elif child.tag == f"{W}customXml":
            found.extend(_wrapped(parent=child, tag=tag))

    return found


def _section(properties: Element) -> str:
    change = properties.find(f"{W}sectPrChange")

    if change is None:
        return ""

    described = _property_changes(before=change.find(f"{W}sectPr"), after=properties, ignored=SECTION_IGNORED)
    return _change(kind="format", element=change, inner=SECTION, change=described)


def _property_changes(before: Element | None, after: Element | None, ignored: frozenset[str]) -> str:
    old = _properties(element=before, ignored=ignored)
    new = _properties(element=after, ignored=ignored)
    tags = [*new, *(tag for tag in old if tag not in new)]
    parts = [
        _compare_property(tag=tag, before=before, after=after) for tag in tags if old.get(tag) != new.get(tag)
    ]
    return ", ".join(parts) or "formatting"


def _compare_property(tag: str, before: Element | None, after: Element | None) -> str:
    previous = before.find(tag) if before is not None else None
    current = after.find(tag) if after is not None else None
    described = _describe_property(tag=tag, element=current)

    if previous is None:
        return described

    return f"{described} (was {_describe_property(tag=tag, element=previous)})"


def _properties(element: Element | None, ignored: frozenset[str]) -> dict[str, str]:
    if element is None:
        return {}

    return {child.tag: _signature(element=child) for child in element if child.tag not in ignored}


def _signature(element: Element) -> str:
    attributes = ",".join(f"{name}={value}" for name, value in sorted(element.attrib.items()))
    children = ";".join(_signature(element=child) for child in element)
    return f"{element.tag}[{attributes}]({children})"


def _describe_property(tag: str, element: Element | None) -> str:
    name = tag.removeprefix(W)
    label = PROPERTY_LABELS.get(name, name)

    if element is None:
        return f"no {label}"

    value = element.get(f"{W}val")

    if name in TOGGLES:
        return f"not {label}" if value in OFF_VALUES else label

    if name == "sz" and value is not None and value.isdigit():
        return f"{label} {int(value) / 2:g}pt"

    if name == "rFonts":
        return f"{label} {element.get(f'{W}ascii') or element.get(f'{W}hAnsi') or 'changed'}"

    if value is not None:
        return f"{label} {value}"

    rule = element.get(f"{W}lineRule")
    measures = [
        _measure(name=key.removeprefix(W), value=amount, rule=rule) for key, amount in element.attrib.items()
    ]
    return f"{label} {', '.join(measures)}" if measures else f"{label} changed"


def _measure(name: str, value: str, rule: str | None) -> str:
    if not value.lstrip("-").isdigit():
        return f"{name} {value}"

    if name == "line" and rule in (None, "auto"):
        return f"{name} {int(value) / LINE_UNITS:g} lines"

    return f"{name} {int(value) / TWIPS:g}pt"


def _outermost(element: Element) -> list[Element]:
    found: list[Element] = []

    for child in element:
        if child.tag == f"{W}txbxContent":
            found.append(child)
        else:
            found.extend(_outermost(element=child))

    return found


def _transitional(root: Element) -> Element:
    for element in root.iter():
        element.tag = _transitional_name(name=element.tag)

        for name in [name for name in element.attrib if name.startswith("{")]:
            renamed = _transitional_name(name=name)

            if renamed != name:
                element.attrib[renamed] = element.attrib.pop(name)

    return root


def _transitional_name(name: str) -> str:
    if not name.startswith("{"):
        return name

    namespace, _, local = name[1:].partition("}")
    return f"{{{STRICT_NAMESPACES.get(namespace, namespace)}}}{local}"


def _cell_value(cell: Element, shared: list[str]) -> str:
    kind = cell.get("t")
    value = cell.find(f"{S}v")
    raw = value.text or "" if value is not None else ""

    if kind == "s":
        index = int(raw) if raw.isdigit() else -1
        return shared[index] if 0 <= index < len(shared) else ""

    if kind == "inlineStr":
        return "".join(text.text or "" for text in cell.iter(f"{S}t"))

    if value is None:
        return _formula(element=cell.find(f"{S}f"))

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
