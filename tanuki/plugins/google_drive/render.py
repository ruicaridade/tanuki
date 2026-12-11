import csv
import io
from collections.abc import Mapping, Sequence

from tanuki.plugins.google_drive.api import (
    GoogleApiDocument,
    GoogleApiDocumentTab,
    GoogleApiFootnote,
    GoogleApiPageElement,
    GoogleApiParagraph,
    GoogleApiParagraphElement,
    GoogleApiPresentation,
    GoogleApiSlideProperties,
    GoogleApiSlidesText,
    GoogleApiSpreadsheet,
    GoogleApiStructuralElement,
    GoogleApiTab,
    GoogleApiTable,
)
from tanuki.plugins.google_drive.schema import GoogleDriveComment, GoogleDriveCommentKind, GoogleDriveExtract

HEADINGS = {
    "TITLE": "#",
    "HEADING_1": "#",
    "HEADING_2": "##",
    "HEADING_3": "###",
    "HEADING_4": "####",
    "HEADING_5": "#####",
    "HEADING_6": "######",
}
ALPHABET = 26

type Grid = Mapping[tuple[int, int], str]


def column_name(index: int) -> str:
    name = ""
    number = index + 1

    while number > 0:
        number, remainder = divmod(number - 1, ALPHABET)
        name = chr(ord("A") + remainder) + name

    return name


def cell_name(row: int, column: int) -> str:
    return f"{column_name(index=column)}{row + 1}"


def render_grid(title: str, grid: Grid) -> str:
    if not grid:
        return f"## Sheet: {title}\n(empty)"

    rows = sorted({row for row, _ in grid})
    width = max(column for _, column in grid) + 1
    buffer = io.StringIO()
    writer = csv.writer(buffer, lineterminator="\n")
    writer.writerow(["", *(column_name(index=column) for column in range(width))])

    for row in rows:
        values = [grid.get((row, column), "") for column in range(width)]

        while values and values[-1] == "":
            values.pop()

        writer.writerow([str(row + 1), *values])

    return f"## Sheet: {title}\n{buffer.getvalue().rstrip()}"


def render_document(document: GoogleApiDocument) -> GoogleDriveExtract:
    sections: list[str] = []
    tabs = list(_tabs(tabs=document.tabs))

    for tab in tabs:
        if tab.document_tab is None:
            continue

        text = _document_tab(tab=tab.document_tab)

        if len(tabs) > 1:
            title = tab.tab_properties.title if tab.tab_properties is not None else None
            text = f"# Tab: {title or 'Untitled'}\n\n{text}"

        sections.append(text)

    return GoogleDriveExtract(format="google document", text="\n\n".join(sections).strip())


def render_spreadsheet(spreadsheet: GoogleApiSpreadsheet) -> GoogleDriveExtract:
    sections: list[str] = []
    comments: list[GoogleDriveComment] = []

    for sheet in spreadsheet.sheets:
        title = sheet.properties.title if sheet.properties is not None else ""
        grid: dict[tuple[int, int], str] = {}

        for data in sheet.data:
            for row_offset, row in enumerate(data.row_data):
                for column_offset, cell in enumerate(row.values):
                    row_index = data.start_row + row_offset
                    column_index = data.start_column + column_offset

                    if cell.formatted_value is not None and cell.formatted_value != "":
                        grid[(row_index, column_index)] = cell.formatted_value

                    if cell.note is not None and cell.note != "":
                        location = f"{title}!{cell_name(row=row_index, column=column_index)}"
                        comments.append(
                            GoogleDriveComment(
                                id=f"note-{location}",
                                kind=GoogleDriveCommentKind.NOTE,
                                author=None,
                                text=cell.note,
                                created_at=None,
                                location=location,
                            )
                        )

        sections.append(render_grid(title=title, grid=grid))

    return GoogleDriveExtract(format="google spreadsheet", text="\n\n".join(sections), comments=comments)


def render_presentation(presentation: GoogleApiPresentation) -> GoogleDriveExtract:
    sections: list[str] = []

    for number, slide in enumerate(presentation.slides, start=1):
        lines = [line for element in slide.page_elements for line in _page_element(element=element)]
        notes = _speaker_notes(slide_properties=slide.slide_properties)
        section = f"## Slide {number}\n" + "\n".join(lines)

        if notes:
            section += f"\n\nSpeaker notes:\n{notes}"

        sections.append(section.strip())

    return GoogleDriveExtract(format="google presentation", text="\n\n".join(sections))


def _tabs(tabs: Sequence[GoogleApiTab]) -> Sequence[GoogleApiTab]:
    found: list[GoogleApiTab] = []

    for tab in tabs:
        found.append(tab)
        found.extend(_tabs(tabs=tab.child_tabs))

    return found


def _document_tab(tab: GoogleApiDocumentTab) -> str:
    content = tab.body.content if tab.body is not None else []
    text = _blocks(elements=content)
    footnotes = [
        f"[^{number}]: {_blocks(elements=footnote.content).strip()}"
        for number, footnote in _numbered(footnotes=tab.footnotes, elements=content)
    ]

    if footnotes:
        text += "\n\n" + "\n".join(footnotes)

    return text


def _numbered(
    footnotes: Mapping[str, GoogleApiFootnote], elements: Sequence[GoogleApiStructuralElement]
) -> list[tuple[str, GoogleApiFootnote]]:
    numbers = {
        element.footnote_reference.footnote_id: element.footnote_reference.footnote_number
        or element.footnote_reference.footnote_id
        for paragraph in _paragraphs(elements=elements)
        for element in paragraph.elements
        if element.footnote_reference is not None
    }
    return [(numbers.get(footnote_id, footnote_id), footnote) for footnote_id, footnote in footnotes.items()]


def _paragraphs(elements: Sequence[GoogleApiStructuralElement]) -> list[GoogleApiParagraph]:
    found: list[GoogleApiParagraph] = []

    for element in elements:
        if element.paragraph is not None:
            found.append(element.paragraph)
        elif element.table is not None:
            for row in element.table.table_rows:
                for cell in row.table_cells:
                    found.extend(_paragraphs(elements=cell.content))

    return found


def _blocks(elements: Sequence[GoogleApiStructuralElement]) -> str:
    lines: list[str] = []

    for element in elements:
        if element.paragraph is not None:
            lines.append(_paragraph(paragraph=element.paragraph))
        elif element.table is not None:
            lines.append(_table(table=element.table))
        elif element.table_of_contents is not None:
            lines.append(_blocks(elements=element.table_of_contents.content))

    return "\n".join(line for line in lines if line.strip())


def _paragraph(paragraph: GoogleApiParagraph) -> str:
    text = "".join(_element(element=element) for element in paragraph.elements).rstrip("\n")
    style = paragraph.paragraph_style.named_style_type if paragraph.paragraph_style is not None else None
    heading = HEADINGS.get(style or "")

    if heading is not None and text.strip():
        return f"{heading} {text}"

    if paragraph.bullet is not None:
        return f"{'  ' * paragraph.bullet.nesting_level}- {text}"

    return text


def _element(element: GoogleApiParagraphElement) -> str:
    if element.text_run is not None:
        run = element.text_run
        text = run.content

        for suggestion in run.suggested_deletion_ids:
            text = f'<del suggestion="{suggestion}">{text}</del>'

        for suggestion in run.suggested_insertion_ids:
            text = f'<ins suggestion="{suggestion}">{text}</ins>'

        return text

    if element.person is not None and element.person.person_properties is not None:
        person = element.person.person_properties
        return person.name or person.email or ""

    if element.rich_link is not None and element.rich_link.rich_link_properties is not None:
        link = element.rich_link.rich_link_properties
        return f"[{link.title or link.uri}]({link.uri})"

    if element.footnote_reference is not None:
        return f"[^{element.footnote_reference.footnote_number or element.footnote_reference.footnote_id}]"

    return ""


def _table(table: GoogleApiTable) -> str:
    rows = [
        "| "
        + " | ".join(_blocks(elements=cell.content).replace("\n", " ").strip() for cell in row.table_cells)
        + " |"
        for row in table.table_rows
    ]
    return "\n".join(rows)


def _page_element(element: GoogleApiPageElement) -> list[str]:
    if element.shape is not None and element.shape.text is not None:
        text = _slides_text(text=element.shape.text)
        return [text] if text else []

    if element.table is not None:
        return [
            "| "
            + " | ".join(
                _slides_text(text=cell.text).replace("\n", " ") if cell.text is not None else ""
                for cell in row.table_cells
            )
            + " |"
            for row in element.table.table_rows
        ]

    if element.element_group is not None:
        return [line for child in element.element_group.children for line in _page_element(element=child)]

    return []


def _slides_text(text: GoogleApiSlidesText) -> str:
    return "".join(
        element.text_run.content for element in text.text_elements if element.text_run is not None
    ).strip()


def _speaker_notes(slide_properties: GoogleApiSlideProperties | None) -> str:
    if slide_properties is None or slide_properties.notes_page is None:
        return ""

    page = slide_properties.notes_page
    notes_id = page.notes_properties.speaker_notes_object_id if page.notes_properties is not None else None

    for element in page.page_elements:
        if element.object_id == notes_id and element.shape is not None and element.shape.text is not None:
            return _slides_text(text=element.shape.text)

    return ""
