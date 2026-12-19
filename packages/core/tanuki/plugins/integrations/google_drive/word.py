import re
import zipfile
from collections.abc import Iterator
from io import BytesIO
from itertools import count
from xml.dom.minidom import Document, Element, Text
from xml.etree.ElementTree import ParseError
from xml.parsers.expat import ExpatError

from defusedxml import minidom
from defusedxml.common import DefusedXmlException

from tanuki.lib.clock import utc_now
from tanuki.plugins.integrations.google_drive.errors import GoogleDriveFormatError
from tanuki.plugins.integrations.google_drive.office import OfficePackage, read_docx
from tanuki.plugins.integrations.google_drive.schema import WordEdit, WordReplacement

WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
PART = re.compile(r"word/(?:document|header[0-9]+|footer[0-9]+|footnotes|endnotes)\.xml")
XML_LIMIT = 6_000_000
REPLACEMENT_LIMIT = 200_000
PACKAGE_LIMIT = 50_000_000


def _text(run: Element) -> str:
    return "".join(
        child.data
        for node in run.getElementsByTagName("w:t")
        for child in node.childNodes
        if isinstance(child, Text)
    )


def _groups(document: Document) -> Iterator[list[Element]]:
    for paragraph in document.getElementsByTagName("w:p"):
        if paragraph.getElementsByTagName("w:fldChar") or paragraph.getElementsByTagName("w:instrText"):
            continue
        group: list[Element] = []
        for child in paragraph.childNodes:
            if not isinstance(child, Element):
                continue
            if (
                child.tagName == "w:r"
                and all(
                    node.tagName in {"w:rPr", "w:t"} for node in child.childNodes if isinstance(node, Element)
                )
                and _text(run=child)
            ):
                group.append(child)
            elif group:
                yield group
                group = []
        if group:
            yield group


def _element(document: Document, name: str) -> Element:
    return document.createElementNS(WORD, "w:" + name)


def _segment(document: Document, run: Element, value: str, deleted: bool = False) -> Element:
    copy = run.cloneNode(False)
    if not isinstance(copy, Element):
        raise GoogleDriveFormatError(reason="invalid Word run")
    for child in run.childNodes:
        if isinstance(child, Element) and child.tagName == "w:rPr":
            properties = child.cloneNode(True)
            if properties is not None:
                copy.appendChild(properties)
    node = _element(document=document, name="delText" if deleted else "t")
    node.setAttribute("xml:space", "preserve")
    node.appendChild(document.createTextNode(value))
    copy.appendChild(node)
    return copy


def _revision(document: Document, name: str, identifier: int, author: str) -> Element:
    node = _element(document=document, name=name)
    node.setAttributeNS(WORD, "w:id", str(identifier))
    node.setAttributeNS(WORD, "w:author", author)
    node.setAttributeNS(WORD, "w:date", utc_now().isoformat(timespec="seconds").replace("+00:00", "Z"))
    return node


def _rewrite(
    *,
    document: Document,
    runs: list[Element],
    changes: list[tuple[int, int, WordReplacement]],
    identifiers: Iterator[int],
    author: str,
    tracked: bool,
) -> None:
    parent = runs[0].parentNode
    if not parent:
        raise GoogleDriveFormatError(reason="invalid paragraph")
    offsets: list[tuple[int, Element, str]] = []
    offset = 0
    for run in runs:
        value = _text(run=run)
        offsets.append((offset, run, value))
        offset += len(value)

    def spans(start: int, end: int) -> Iterator[tuple[Element, str]]:
        for position, run, value in offsets:
            if position < end and position + len(value) > start:
                yield run, value[max(0, start - position) : end - position]

    def keep(start: int, end: int) -> None:
        for run, value in spans(start=start, end=end):
            parent.insertBefore(_segment(document=document, run=run, value=value), runs[0])

    cursor = 0
    for start, end, change in sorted(changes, key=lambda item: item[0]):
        if start < cursor:
            raise GoogleDriveFormatError(reason="replacement ranges overlap")
        keep(start=cursor, end=start)
        pieces = list(spans(start=start, end=end))
        if tracked:
            deletion = _revision(document=document, name="del", identifier=next(identifiers), author=author)
            for run, value in pieces:
                deletion.appendChild(_segment(document=document, run=run, value=value, deleted=True))
            parent.insertBefore(deletion, runs[0])
        if change.replace:
            replacement = _segment(document=document, run=pieces[0][0], value=change.replace)
            if tracked:
                insertion = _revision(
                    document=document, name="ins", identifier=next(identifiers), author=author
                )
                insertion.appendChild(replacement)
                replacement = insertion
            parent.insertBefore(replacement, runs[0])
        cursor = end
    keep(start=cursor, end=offset)
    for run in runs:
        parent.removeChild(run)


def _parts(archive: zipfile.ZipFile) -> dict[str, Document]:
    names = archive.namelist()
    if len(names) != len(set(names)) or any(name.startswith("_xmlsignatures/") for name in names):
        raise GoogleDriveFormatError(reason="signed files or duplicate parts cannot be edited")
    parts = [info for info in archive.infolist() if PART.fullmatch(info.filename)]
    if (
        sum(info.file_size for info in parts) > XML_LIMIT
        or sum(info.file_size for info in archive.infolist()) > PACKAGE_LIMIT
    ):
        raise GoogleDriveFormatError(reason="document too large for tracked editing")
    documents = {info.filename: minidom.parse(BytesIO(archive.read(info)), forbid_dtd=True) for info in parts}
    if "word/document.xml" not in documents or any(
        document.documentElement is None or document.documentElement.getAttribute("xmlns:w") != WORD
        for document in documents.values()
    ):
        raise GoogleDriveFormatError(reason="expected a standard Word document")
    return documents


def _apply(documents: dict[str, Document], edit: WordEdit, author: str) -> set[str]:
    highest = max(
        (
            int(value)
            for document in documents.values()
            for node in document.getElementsByTagName("*")
            if (value := node.getAttribute("w:id")).isdecimal()
        ),
        default=0,
    )
    identifiers = count(highest + 1)
    matches = [0] * len(edit.replacements)
    changed = set[str]()
    for name, document in documents.items():
        for runs in _groups(document=document):
            text = "".join(_text(run=run) for run in runs)
            changes: list[tuple[int, int, WordReplacement]] = []
            for index, change in enumerate(edit.replacements):
                for match in re.finditer(re.escape(change.find), text):
                    matches[index] += 1
                    if matches[index] > change.occurrences:
                        raise GoogleDriveFormatError(
                            reason=f"edit {index + 1} matches too often, specify more context"
                        )
                    changes.append((match.start(), match.end(), change))
            if changes:
                _rewrite(
                    document=document,
                    runs=runs,
                    changes=changes,
                    identifiers=identifiers,
                    author=author,
                    tracked=edit.tracked,
                )
                changed.add(name)
    for index, change in enumerate(edit.replacements):
        if matches[index] != change.occurrences:
            raise GoogleDriveFormatError(
                reason=f"edit {index + 1} expected {change.occurrences} matches, found {matches[index]}"
            )
    return changed


def edit_docx(data: bytes, edit: WordEdit, author: str) -> bytes:
    if (
        sum(change.occurrences * (len(change.replace) + 1) for change in edit.replacements)
        > REPLACEMENT_LIMIT
    ):
        raise GoogleDriveFormatError(reason="split the replacements into smaller batches")
    result = BytesIO()
    try:
        with OfficePackage(data=data).archive as archive:
            documents = _parts(archive=archive)
            changed = _apply(documents=documents, edit=edit, author=author)
            with zipfile.ZipFile(result, "w", compression=zipfile.ZIP_DEFLATED) as output:
                for name in archive.namelist():
                    content = (
                        documents[name].toxml(encoding="utf-8") if name in changed else archive.read(name)
                    )
                    output.writestr(name, content)
        revised = result.getvalue()
        read_docx(data=revised)
    except (zipfile.BadZipFile, ExpatError, ParseError, DefusedXmlException, ValueError) as error:
        raise GoogleDriveFormatError(reason="could not verify the edited Word file") from error
    return revised
