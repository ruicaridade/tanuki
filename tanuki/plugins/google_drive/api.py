from datetime import datetime
from typing import Annotated

from pydantic import AliasChoices, ConfigDict, Field, SecretStr

from tanuki.schema.base import Schema


class GoogleApiSchema(Schema):
    model_config = ConfigDict(frozen=True, extra="ignore", populate_by_name=True)


class GoogleApiToken(GoogleApiSchema):
    access_token: SecretStr
    expires_in: int


class GoogleApiTokenError(GoogleApiSchema):
    error: str | None = None
    error_description: str | None = None


class GoogleApiErrorDetail(GoogleApiSchema):
    message: str | None = None


class GoogleApiError(GoogleApiSchema):
    error: GoogleApiErrorDetail | None = None


class GoogleApiShortcut(GoogleApiSchema):
    target_id: Annotated[str, Field(alias="targetId")]


class GoogleApiFile(GoogleApiSchema):
    version: str | None = None
    trashed: bool = False
    id: str
    name: str
    mime_type: Annotated[str, Field(alias="mimeType")]
    created_time: Annotated[datetime | None, Field(alias="createdTime")] = None
    modified_time: Annotated[datetime | None, Field(alias="modifiedTime")] = None
    web_view_link: Annotated[str | None, Field(alias="webViewLink")] = None
    drive_id: Annotated[str | None, Field(alias="driveId")] = None
    parents: Annotated[list[str], Field(default_factory=list)]
    size: int | None = None
    shortcut_details: Annotated[GoogleApiShortcut | None, Field(alias="shortcutDetails")] = None


class GoogleApiFileList(GoogleApiSchema):
    files: Annotated[list[GoogleApiFile], Field(default_factory=list)]
    next_page_token: Annotated[str | None, Field(alias="nextPageToken")] = None
    incomplete_search: Annotated[bool, Field(alias="incompleteSearch")] = False


class GoogleApiDrive(GoogleApiSchema):
    id: str
    name: str


class GoogleApiDriveList(GoogleApiSchema):
    drives: Annotated[list[GoogleApiDrive], Field(default_factory=list)]
    next_page_token: Annotated[str | None, Field(alias="nextPageToken")] = None


class GoogleApiFileCreate(GoogleApiSchema):
    name: str
    mime_type: Annotated[str | None, Field(alias="mimeType")] = None
    parents: list[str]


class GoogleApiFileRevise(GoogleApiSchema):
    name: str | None = None


class GoogleApiComment(GoogleApiSchema):
    id: str


class GoogleApiCommentCreate(GoogleApiSchema):
    content: str


class GoogleApiUser(GoogleApiSchema):
    display_name: Annotated[str | None, Field(alias="displayName")] = None


class GoogleApiQuote(GoogleApiSchema):
    value: str | None = None


class GoogleApiReply(GoogleApiSchema):
    author: GoogleApiUser | None = None
    content: str | None = None
    created_time: Annotated[datetime | None, Field(alias="createdTime")] = None
    action: str | None = None
    deleted: bool = False


class GoogleApiCommentDetail(GoogleApiSchema):
    id: str
    author: GoogleApiUser | None = None
    content: str | None = None
    created_time: Annotated[datetime | None, Field(alias="createdTime")] = None
    resolved: bool = False
    deleted: bool = False
    quoted_file_content: Annotated[GoogleApiQuote | None, Field(alias="quotedFileContent")] = None
    replies: Annotated[list[GoogleApiReply], Field(default_factory=list)]


class GoogleApiCommentList(GoogleApiSchema):
    comments: Annotated[list[GoogleApiCommentDetail], Field(default_factory=list)]
    next_page_token: Annotated[str | None, Field(alias="nextPageToken")] = None


class GoogleApiBullet(GoogleApiSchema):
    nesting_level: Annotated[int, Field(alias="nestingLevel")] = 0


class GoogleApiDimension(GoogleApiSchema):
    magnitude: float | None = None
    unit: str | None = None


class GoogleApiParagraphStyle(GoogleApiSchema):
    named_style_type: Annotated[str | None, Field(alias="namedStyleType")] = None
    alignment: str | None = None
    line_spacing: Annotated[float | None, Field(alias="lineSpacing")] = None
    indent_start: Annotated[GoogleApiDimension | None, Field(alias="indentStart")] = None
    indent_end: Annotated[GoogleApiDimension | None, Field(alias="indentEnd")] = None
    indent_first_line: Annotated[GoogleApiDimension | None, Field(alias="indentFirstLine")] = None
    space_above: Annotated[GoogleApiDimension | None, Field(alias="spaceAbove")] = None
    space_below: Annotated[GoogleApiDimension | None, Field(alias="spaceBelow")] = None
    shading: GoogleApiShading | None = None


class GoogleApiRgbColor(GoogleApiSchema):
    red: float = 0
    green: float = 0
    blue: float = 0


class GoogleApiColor(GoogleApiSchema):
    rgb_color: Annotated[GoogleApiRgbColor | None, Field(alias="rgbColor")] = None


class GoogleApiOptionalColor(GoogleApiSchema):
    color: GoogleApiColor | None = None


class GoogleApiLink(GoogleApiSchema):
    url: str | None = None


class GoogleApiFontFamily(GoogleApiSchema):
    font_family: Annotated[str | None, Field(alias="fontFamily")] = None


class GoogleApiTextStyle(GoogleApiSchema):
    bold: bool | None = None
    italic: bool | None = None
    underline: bool | None = None
    strikethrough: bool | None = None
    small_caps: Annotated[bool | None, Field(alias="smallCaps")] = None
    baseline_offset: Annotated[str | None, Field(alias="baselineOffset")] = None
    font_size: Annotated[GoogleApiDimension | None, Field(alias="fontSize")] = None
    weighted_font_family: Annotated[GoogleApiFontFamily | None, Field(alias="weightedFontFamily")] = None
    link: GoogleApiLink | None = None
    foreground_color: Annotated[GoogleApiOptionalColor | None, Field(alias="foregroundColor")] = None
    background_color: Annotated[GoogleApiOptionalColor | None, Field(alias="backgroundColor")] = None


class GoogleApiShading(GoogleApiSchema):
    background_color: Annotated[GoogleApiOptionalColor | None, Field(alias="backgroundColor")] = None


class GoogleApiShadingState(GoogleApiSchema):
    background_color: Annotated[bool, Field(alias="backgroundColorSuggested")] = False


class GoogleApiTextStyleState(GoogleApiSchema):
    bold: Annotated[bool, Field(alias="boldSuggested")] = False
    italic: Annotated[bool, Field(alias="italicSuggested")] = False
    underline: Annotated[bool, Field(alias="underlineSuggested")] = False
    strikethrough: Annotated[bool, Field(alias="strikethroughSuggested")] = False
    small_caps: Annotated[bool, Field(alias="smallCapsSuggested")] = False
    baseline_offset: Annotated[bool, Field(alias="baselineOffsetSuggested")] = False
    font_size: Annotated[bool, Field(alias="fontSizeSuggested")] = False
    weighted_font_family: Annotated[bool, Field(alias="weightedFontFamilySuggested")] = False
    link: Annotated[bool, Field(alias="linkSuggested")] = False
    foreground_color: Annotated[bool, Field(alias="foregroundColorSuggested")] = False
    background_color: Annotated[bool, Field(alias="backgroundColorSuggested")] = False


class GoogleApiSuggestedTextStyle(GoogleApiSchema):
    text_style: Annotated[GoogleApiTextStyle, Field(alias="textStyle", default_factory=GoogleApiTextStyle)]
    state: Annotated[
        GoogleApiTextStyleState,
        Field(alias="textStyleSuggestionState", default_factory=GoogleApiTextStyleState),
    ]


class GoogleApiParagraphStyleState(GoogleApiSchema):
    named_style_type: Annotated[bool, Field(alias="namedStyleTypeSuggested")] = False
    alignment: Annotated[bool, Field(alias="alignmentSuggested")] = False
    line_spacing: Annotated[bool, Field(alias="lineSpacingSuggested")] = False
    indent_start: Annotated[bool, Field(alias="indentStartSuggested")] = False
    indent_end: Annotated[bool, Field(alias="indentEndSuggested")] = False
    indent_first_line: Annotated[bool, Field(alias="indentFirstLineSuggested")] = False
    space_above: Annotated[bool, Field(alias="spaceAboveSuggested")] = False
    space_below: Annotated[bool, Field(alias="spaceBelowSuggested")] = False
    direction: Annotated[bool, Field(alias="directionSuggested")] = False
    keep_lines_together: Annotated[bool, Field(alias="keepLinesTogetherSuggested")] = False
    keep_with_next: Annotated[bool, Field(alias="keepWithNextSuggested")] = False
    shading: Annotated[
        GoogleApiShadingState, Field(alias="shadingSuggestionState", default_factory=GoogleApiShadingState)
    ]
    borders: Annotated[
        bool,
        Field(
            validation_alias=AliasChoices(
                "borderTopSuggested", "borderBottomSuggested", "borderLeftSuggested", "borderRightSuggested"
            )
        ),
    ] = False


class GoogleApiSuggestedParagraphStyle(GoogleApiSchema):
    paragraph_style: Annotated[
        GoogleApiParagraphStyle, Field(alias="paragraphStyle", default_factory=GoogleApiParagraphStyle)
    ]
    state: Annotated[
        GoogleApiParagraphStyleState,
        Field(alias="paragraphStyleSuggestionState", default_factory=GoogleApiParagraphStyleState),
    ]


class GoogleApiSuggestedBullet(GoogleApiSchema):
    bullet: GoogleApiBullet | None = None


class GoogleApiSuggested(GoogleApiSchema):
    suggested_insertion_ids: Annotated[list[str], Field(alias="suggestedInsertionIds", default_factory=list)]
    suggested_deletion_ids: Annotated[list[str], Field(alias="suggestedDeletionIds", default_factory=list)]


class GoogleApiTextRun(GoogleApiSuggested):
    content: str = ""
    suggested_text_style_changes: Annotated[
        dict[str, GoogleApiSuggestedTextStyle], Field(alias="suggestedTextStyleChanges", default_factory=dict)
    ]


class GoogleApiPersonProperties(GoogleApiSchema):
    name: str | None = None
    email: str | None = None


class GoogleApiPerson(GoogleApiSuggested):
    person_properties: Annotated[GoogleApiPersonProperties | None, Field(alias="personProperties")] = None


class GoogleApiRichLinkProperties(GoogleApiSchema):
    title: str | None = None
    uri: str | None = None


class GoogleApiRichLink(GoogleApiSuggested):
    rich_link_properties: Annotated[GoogleApiRichLinkProperties | None, Field(alias="richLinkProperties")] = (
        None
    )


class GoogleApiFootnoteReference(GoogleApiSuggested):
    footnote_id: Annotated[str, Field(alias="footnoteId")]
    footnote_number: Annotated[str | None, Field(alias="footnoteNumber")] = None


class GoogleApiInlineObjectElement(GoogleApiSuggested):
    inline_object_id: Annotated[str | None, Field(alias="inlineObjectId")] = None


class GoogleApiParagraphElement(GoogleApiSchema):
    text_run: Annotated[GoogleApiTextRun | None, Field(alias="textRun")] = None
    inline_object_element: Annotated[
        GoogleApiInlineObjectElement | None, Field(alias="inlineObjectElement")
    ] = None
    equation: GoogleApiSuggested | None = None
    horizontal_rule: Annotated[GoogleApiSuggested | None, Field(alias="horizontalRule")] = None
    page_break: Annotated[GoogleApiSuggested | None, Field(alias="pageBreak")] = None
    person: GoogleApiPerson | None = None
    rich_link: Annotated[GoogleApiRichLink | None, Field(alias="richLink")] = None
    footnote_reference: Annotated[GoogleApiFootnoteReference | None, Field(alias="footnoteReference")] = None


class GoogleApiParagraph(GoogleApiSchema):
    elements: Annotated[list[GoogleApiParagraphElement], Field(default_factory=list)]
    paragraph_style: Annotated[GoogleApiParagraphStyle | None, Field(alias="paragraphStyle")] = None
    bullet: GoogleApiBullet | None = None
    suggested_paragraph_style_changes: Annotated[
        dict[str, GoogleApiSuggestedParagraphStyle],
        Field(alias="suggestedParagraphStyleChanges", default_factory=dict),
    ]
    suggested_bullet_changes: Annotated[
        dict[str, GoogleApiSuggestedBullet], Field(alias="suggestedBulletChanges", default_factory=dict)
    ]


class GoogleApiTableCellStyle(GoogleApiSchema):
    background_color: Annotated[GoogleApiOptionalColor | None, Field(alias="backgroundColor")] = None
    content_alignment: Annotated[str | None, Field(alias="contentAlignment")] = None


class GoogleApiTableCellStyleState(GoogleApiSchema):
    background_color: Annotated[bool, Field(alias="backgroundColorSuggested")] = False
    content_alignment: Annotated[bool, Field(alias="contentAlignmentSuggested")] = False
    borders: Annotated[
        bool,
        Field(
            validation_alias=AliasChoices(
                "borderTopSuggested", "borderBottomSuggested", "borderLeftSuggested", "borderRightSuggested"
            )
        ),
    ] = False
    padding: Annotated[
        bool,
        Field(
            validation_alias=AliasChoices(
                "paddingTopSuggested",
                "paddingBottomSuggested",
                "paddingLeftSuggested",
                "paddingRightSuggested",
            )
        ),
    ] = False


class GoogleApiSuggestedTableCellStyle(GoogleApiSchema):
    table_cell_style: Annotated[
        GoogleApiTableCellStyle, Field(alias="tableCellStyle", default_factory=GoogleApiTableCellStyle)
    ]
    state: Annotated[
        GoogleApiTableCellStyleState,
        Field(alias="tableCellStyleSuggestionState", default_factory=GoogleApiTableCellStyleState),
    ]


class GoogleApiTableCell(GoogleApiSuggested):
    content: Annotated[list[GoogleApiStructuralElement], Field(default_factory=list)]
    suggested_table_cell_style_changes: Annotated[
        dict[str, GoogleApiSuggestedTableCellStyle],
        Field(alias="suggestedTableCellStyleChanges", default_factory=dict),
    ]


class GoogleApiTableRow(GoogleApiSuggested):
    table_cells: Annotated[list[GoogleApiTableCell], Field(alias="tableCells", default_factory=list)]


class GoogleApiTable(GoogleApiSuggested):
    table_rows: Annotated[list[GoogleApiTableRow], Field(alias="tableRows", default_factory=list)]


class GoogleApiTableOfContents(GoogleApiSchema):
    content: Annotated[list[GoogleApiStructuralElement], Field(default_factory=list)]


class GoogleApiStructuralElement(GoogleApiSchema):
    paragraph: GoogleApiParagraph | None = None
    table: GoogleApiTable | None = None
    table_of_contents: Annotated[GoogleApiTableOfContents | None, Field(alias="tableOfContents")] = None


class GoogleApiBody(GoogleApiSchema):
    content: Annotated[list[GoogleApiStructuralElement], Field(default_factory=list)]


class GoogleApiFootnote(GoogleApiSchema):
    content: Annotated[list[GoogleApiStructuralElement], Field(default_factory=list)]


class GoogleApiDocumentTab(GoogleApiSchema):
    body: GoogleApiBody | None = None
    headers: Annotated[dict[str, GoogleApiBody], Field(default_factory=dict)]
    footers: Annotated[dict[str, GoogleApiBody], Field(default_factory=dict)]
    footnotes: Annotated[dict[str, GoogleApiFootnote], Field(default_factory=dict)]


class GoogleApiTabProperties(GoogleApiSchema):
    title: str | None = None


class GoogleApiTab(GoogleApiSchema):
    tab_properties: Annotated[GoogleApiTabProperties | None, Field(alias="tabProperties")] = None
    document_tab: Annotated[GoogleApiDocumentTab | None, Field(alias="documentTab")] = None
    child_tabs: Annotated[list[GoogleApiTab], Field(alias="childTabs", default_factory=list)]


class GoogleApiPost(GoogleApiSchema):
    content: str | None = None
    author: GoogleApiUser | None = None
    create_time: Annotated[datetime | None, Field(alias="createTime")] = None
    deleted: bool = False
    suggestion_action: Annotated[str | None, Field(alias="suggestionAction")] = None
    comment_action: Annotated[str | None, Field(alias="commentAction")] = None


class GoogleApiSuggestionThread(GoogleApiSchema):
    suggestion_id: Annotated[str, Field(alias="suggestionId")]
    head_post: Annotated[GoogleApiPost | None, Field(alias="headPost")] = None
    replies: Annotated[list[GoogleApiPost], Field(default_factory=list)]
    status: str | None = None
    summary_text: Annotated[str | None, Field(alias="summaryText")] = None


class GoogleApiDocument(GoogleApiSchema):
    tabs: Annotated[list[GoogleApiTab], Field(default_factory=list)]
    suggestions: Annotated[list[GoogleApiSuggestionThread], Field(default_factory=list)]


class GoogleApiCellData(GoogleApiSchema):
    formatted_value: Annotated[str | None, Field(alias="formattedValue")] = None
    note: str | None = None


class GoogleApiRowData(GoogleApiSchema):
    values: Annotated[list[GoogleApiCellData], Field(default_factory=list)]


class GoogleApiGridData(GoogleApiSchema):
    start_row: Annotated[int, Field(alias="startRow")] = 0
    start_column: Annotated[int, Field(alias="startColumn")] = 0
    row_data: Annotated[list[GoogleApiRowData], Field(alias="rowData", default_factory=list)]


class GoogleApiSheetProperties(GoogleApiSchema):
    title: str = ""


class GoogleApiSheet(GoogleApiSchema):
    properties: GoogleApiSheetProperties | None = None
    data: Annotated[list[GoogleApiGridData], Field(default_factory=list)]


class GoogleApiSpreadsheet(GoogleApiSchema):
    sheets: Annotated[list[GoogleApiSheet], Field(default_factory=list)]


class GoogleApiSlidesTextRun(GoogleApiSchema):
    content: str = ""


class GoogleApiSlidesTextElement(GoogleApiSchema):
    text_run: Annotated[GoogleApiSlidesTextRun | None, Field(alias="textRun")] = None


class GoogleApiSlidesText(GoogleApiSchema):
    text_elements: Annotated[
        list[GoogleApiSlidesTextElement], Field(alias="textElements", default_factory=list)
    ]


class GoogleApiShape(GoogleApiSchema):
    text: GoogleApiSlidesText | None = None


class GoogleApiSlidesTableCell(GoogleApiSchema):
    text: GoogleApiSlidesText | None = None


class GoogleApiSlidesTableRow(GoogleApiSchema):
    table_cells: Annotated[list[GoogleApiSlidesTableCell], Field(alias="tableCells", default_factory=list)]


class GoogleApiSlidesTable(GoogleApiSchema):
    table_rows: Annotated[list[GoogleApiSlidesTableRow], Field(alias="tableRows", default_factory=list)]


class GoogleApiElementGroup(GoogleApiSchema):
    children: Annotated[list[GoogleApiPageElement], Field(default_factory=list)]


class GoogleApiPageElement(GoogleApiSchema):
    object_id: Annotated[str | None, Field(alias="objectId")] = None
    shape: GoogleApiShape | None = None
    table: GoogleApiSlidesTable | None = None
    element_group: Annotated[GoogleApiElementGroup | None, Field(alias="elementGroup")] = None


class GoogleApiNotesProperties(GoogleApiSchema):
    speaker_notes_object_id: Annotated[str | None, Field(alias="speakerNotesObjectId")] = None


class GoogleApiNotesPage(GoogleApiSchema):
    page_elements: Annotated[list[GoogleApiPageElement], Field(alias="pageElements", default_factory=list)]
    notes_properties: Annotated[GoogleApiNotesProperties | None, Field(alias="notesProperties")] = None


class GoogleApiSlideProperties(GoogleApiSchema):
    notes_page: Annotated[GoogleApiNotesPage | None, Field(alias="notesPage")] = None


class GoogleApiSlide(GoogleApiSchema):
    page_elements: Annotated[list[GoogleApiPageElement], Field(alias="pageElements", default_factory=list)]
    slide_properties: Annotated[GoogleApiSlideProperties | None, Field(alias="slideProperties")] = None


class GoogleApiPresentation(GoogleApiSchema):
    slides: Annotated[list[GoogleApiSlide], Field(default_factory=list)]
