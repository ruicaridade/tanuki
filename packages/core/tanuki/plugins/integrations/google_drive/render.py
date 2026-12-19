import csv
import io
from collections.abc import Iterable, Mapping, Sequence

from tanuki.plugins.integrations.google_drive.api import (
    GoogleApiBody,
    GoogleApiDimension,
    GoogleApiDocument,
    GoogleApiDocumentTab,
    GoogleApiFootnote,
    GoogleApiOptionalColor,
    GoogleApiPageElement,
    GoogleApiParagraph,
    GoogleApiParagraphElement,
    GoogleApiPost,
    GoogleApiPresentation,
    GoogleApiSlideProperties,
    GoogleApiSlidesText,
    GoogleApiSpreadsheet,
    GoogleApiStructuralElement,
    GoogleApiSuggested,
    GoogleApiSuggestedBullet,
    GoogleApiSuggestedParagraphStyle,
    GoogleApiSuggestedTableCellStyle,
    GoogleApiSuggestedTextStyle,
    GoogleApiSuggestionThread,
    GoogleApiTab,
    GoogleApiTable,
    GoogleApiTableCell,
)
from tanuki.plugins.integrations.google_drive.schema import (
    GoogleDriveComment,
    GoogleDriveCommentKind,
    GoogleDriveExtract,
    GoogleDriveReply,
)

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
RESOLVED_SUGGESTIONS = frozenset({"accepted", "rejected"})
EMPTY_CELL = "(empty cell)"
INLINE_OBJECT = "[image]"
EQUATION = "[equation]"
HORIZONTAL_RULE = "[horizontal line]"
PAGE_BREAK = "[page break]"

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

    return GoogleDriveExtract(
        format="google document",
        text="\n\n".join(sections).strip(),
        comments=[_suggestion_thread(thread=thread) for thread in document.suggestions],
    )


def _suggestion_thread(thread: GoogleApiSuggestionThread) -> GoogleDriveComment:
    head = thread.head_post
    status = (thread.status or "").removeprefix("STATUS_").lower() or None
    content = head.content if head is not None else None
    return GoogleDriveComment(
        id=f"suggestion-{thread.suggestion_id}",
        kind=GoogleDriveCommentKind.SUGGESTION,
        author=_post_author(post=head),
        text=_suggestion_text(content=content, summary=thread.summary_text),
        created_at=head.create_time if head is not None else None,
        location=f'suggestion="{thread.suggestion_id}"',
        resolved=status in RESOLVED_SUGGESTIONS if status is not None else None,
        status=status,
        replies=[
            GoogleDriveReply(
                author=_post_author(post=reply),
                text=reply.content or "",
                created_at=reply.create_time,
                action=_post_action(post=reply),
            )
            for reply in thread.replies
            if not reply.deleted
        ],
    )


def _suggestion_text(content: str | None, summary: str | None) -> str:
    if content is None or content == "":
        return summary or ""

    if summary is None or summary == "":
        return content

    return f"{content}\n\nSuggested change: {summary}"


def _post_author(post: GoogleApiPost | None) -> str | None:
    if post is None or post.author is None:
        return None

    return post.author.display_name


def _post_action(post: GoogleApiPost) -> str | None:
    for action in (post.suggestion_action, post.comment_action):
        if action is not None and not action.endswith(
            ("UNSPECIFIED", "NO_SUGGESTION_ACTION_CHANGE", "NO_COMMENT_ACTION_CHANGE")
        ):
            return action.lower()

    return None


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
    headers = _margins(label="Header", parts=tab.headers.values())
    footers = _margins(label="Footer", parts=tab.footers.values())
    footnotes = [
        f"[^{number}]: {_blocks(elements=footnote.content).strip()}"
        for number, footnote in _numbered(footnotes=tab.footnotes, elements=content)
    ]
    sections = [*headers, _blocks(elements=content), *footers]

    if footnotes:
        sections.append("\n".join(footnotes))

    return "\n\n".join(section for section in sections if section.strip())


def _margins(label: str, parts: Iterable[GoogleApiBody]) -> list[str]:
    found: list[str] = []

    for part in parts:
        text = _blocks(elements=part.content).strip()

        if text and f"{label}:\n{text}" not in found:
            found.append(f"{label}:\n{text}")

    return found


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
            lines.append(_suggested(text=_table(table=element.table), suggested=element.table))
        elif element.table_of_contents is not None:
            lines.append(_blocks(elements=element.table_of_contents.content))

    return "\n".join(line for line in lines if line.strip())


def _paragraph(paragraph: GoogleApiParagraph) -> str:
    text = "".join(_element(element=element) for element in paragraph.elements).rstrip("\n")
    changes = {
        **{
            suggestion: _paragraph_change(change=change)
            for suggestion, change in paragraph.suggested_paragraph_style_changes.items()
        },
        **{
            suggestion: _bullet_change(change=change)
            for suggestion, change in paragraph.suggested_bullet_changes.items()
        },
    }
    text = _formatted(text=text, changes=changes)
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
        text = _formatted(
            text=run.content,
            changes={
                suggestion: _text_change(change=change)
                for suggestion, change in run.suggested_text_style_changes.items()
            },
        )
        return _suggested(text=text, suggested=run)

    if element.person is not None and element.person.person_properties is not None:
        person = element.person.person_properties
        return _suggested(text=person.name or person.email or "", suggested=element.person)

    if element.rich_link is not None and element.rich_link.rich_link_properties is not None:
        link = element.rich_link.rich_link_properties
        return _suggested(text=f"[{link.title or link.uri}]({link.uri})", suggested=element.rich_link)

    if element.footnote_reference is not None:
        reference = element.footnote_reference
        return _suggested(
            text=f"[^{reference.footnote_number or reference.footnote_id}]", suggested=reference
        )

    return _placeholder(element=element)


def _placeholder(element: GoogleApiParagraphElement) -> str:
    if element.inline_object_element is not None:
        return _suggested(text=INLINE_OBJECT, suggested=element.inline_object_element)

    if element.equation is not None:
        return _suggested(text=EQUATION, suggested=element.equation)

    for breaking, placeholder in (
        (element.horizontal_rule, HORIZONTAL_RULE),
        (element.page_break, PAGE_BREAK),
    ):
        if breaking is not None and (breaking.suggested_insertion_ids or breaking.suggested_deletion_ids):
            return _suggested(text=placeholder, suggested=breaking)

    return ""


def _suggested(text: str, suggested: GoogleApiSuggested) -> str:
    for suggestion in suggested.suggested_deletion_ids:
        text = f'<del suggestion="{suggestion}">{text}</del>'

    for suggestion in suggested.suggested_insertion_ids:
        text = f'<ins suggestion="{suggestion}">{text}</ins>'

    return text


def _formatted(text: str, changes: Mapping[str, str]) -> str:
    if not text.strip():
        return text

    for suggestion, change in changes.items():
        text = f'<format suggestion="{suggestion}" change="{change}">{text}</format>'

    return text


def _text_change(change: GoogleApiSuggestedTextStyle) -> str:
    style = change.text_style
    state = change.state
    flags = {
        "bold": (state.bold, style.bold),
        "italic": (state.italic, style.italic),
        "underlined": (state.underline, style.underline),
        "struck through": (state.strikethrough, style.strikethrough),
        "small caps": (state.small_caps, style.small_caps),
    }
    parts = [
        name if value is True else f"not {name}" for name, (suggested, value) in flags.items() if suggested
    ]

    if state.font_size:
        parts.append(f"size {_dimension(dimension=style.font_size)}")

    if state.weighted_font_family:
        family = style.weighted_font_family.font_family if style.weighted_font_family is not None else None
        parts.append("font" if family is None else f"font {family}")

    if state.baseline_offset:
        parts.append((style.baseline_offset or "NONE").lower().replace("none", "normal position"))

    if state.link:
        url = style.link.url if style.link is not None else None
        parts.append("no link" if url is None else f"link {url}")

    if state.foreground_color:
        parts.append(f"text colour {_colour(colour=style.foreground_color)}")

    if state.background_color:
        parts.append(f"highlight {_colour(colour=style.background_color)}")

    return _attribute(value=", ".join(parts) or "formatting")


def _paragraph_change(change: GoogleApiSuggestedParagraphStyle) -> str:
    style = change.paragraph_style
    parts: list[str] = []

    if change.state.named_style_type:
        parts.append(f"style {(style.named_style_type or 'NORMAL_TEXT').lower()}")

    if change.state.alignment:
        parts.append(f"alignment {(style.alignment or 'START').lower()}")

    if change.state.line_spacing:
        spacing = "default" if style.line_spacing is None else f"{style.line_spacing:g}%"
        parts.append(f"line spacing {spacing}")

    dimensions = {
        "indent start": (change.state.indent_start, style.indent_start),
        "indent end": (change.state.indent_end, style.indent_end),
        "first line indent": (change.state.indent_first_line, style.indent_first_line),
        "space above": (change.state.space_above, style.space_above),
        "space below": (change.state.space_below, style.space_below),
    }
    parts.extend(
        f"{name} {_dimension(dimension=value)}"
        for name, (suggested, value) in dimensions.items()
        if suggested
    )
    flags = {
        "text direction": change.state.direction,
        "keep lines together": change.state.keep_lines_together,
        "keep with next": change.state.keep_with_next,
        "borders": change.state.borders,
    }
    parts.extend(f"{name} changed" for name, suggested in flags.items() if suggested)

    if change.state.shading.background_color:
        shading = style.shading.background_color if style.shading is not None else None
        parts.append(f"shading {_colour(colour=shading)}")
    return _attribute(value=", ".join(parts) or "paragraph layout")


def _dimension(dimension: GoogleApiDimension | None) -> str:
    if dimension is None or dimension.magnitude is None:
        return "default"

    return f"{dimension.magnitude:g}{(dimension.unit or '').lower()}"


def _colour(colour: GoogleApiOptionalColor | None) -> str:
    rgb = colour.color.rgb_color if colour is not None and colour.color is not None else None

    if rgb is None:
        return "none"

    channels = (round(channel * 255) for channel in (rgb.red, rgb.green, rgb.blue))
    return "#" + "".join(f"{channel:02x}" for channel in channels)


def _bullet_change(change: GoogleApiSuggestedBullet) -> str:
    if change.bullet is None:
        return "list item removed"

    return f"list item at level {change.bullet.nesting_level + 1}"


def _attribute(value: str) -> str:
    return value.replace("&", "&amp;").replace('"', "&quot;").replace("<", "&lt;")


def _cell(cell: GoogleApiTableCell) -> str:
    text = _blocks(elements=cell.content).replace("\n", " ").strip()
    changes = {
        suggestion: _cell_change(change=change)
        for suggestion, change in cell.suggested_table_cell_style_changes.items()
    }

    if changes and not text:
        text = EMPTY_CELL

    return _suggested(text=_formatted(text=text, changes=changes), suggested=cell)


def _cell_change(change: GoogleApiSuggestedTableCellStyle) -> str:
    style = change.table_cell_style
    parts: list[str] = []

    if change.state.background_color:
        parts.append(f"cell shading {_colour(colour=style.background_color)}")

    if change.state.content_alignment:
        parts.append(f"cell alignment {(style.content_alignment or 'TOP').lower()}")

    if change.state.borders:
        parts.append("cell borders changed")

    if change.state.padding:
        parts.append("cell padding changed")

    return _attribute(value=", ".join(parts) or "cell style")


def _table(table: GoogleApiTable) -> str:
    rows = [
        _suggested(
            text="| " + " | ".join(_cell(cell=cell) for cell in row.table_cells) + " |",
            suggested=row,
        )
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
