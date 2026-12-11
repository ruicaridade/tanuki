from datetime import datetime
from typing import Annotated

from pydantic import ConfigDict, Field, SecretStr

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
    id: str
    name: str
    mime_type: Annotated[str, Field(alias="mimeType")]
    modified_time: Annotated[datetime | None, Field(alias="modifiedTime")] = None
    web_view_link: Annotated[str | None, Field(alias="webViewLink")] = None
    drive_id: Annotated[str | None, Field(alias="driveId")] = None
    parents: Annotated[list[str], Field(default_factory=list)]
    size: int | None = None
    shortcut_details: Annotated[GoogleApiShortcut | None, Field(alias="shortcutDetails")] = None


class GoogleApiFileList(GoogleApiSchema):
    files: Annotated[list[GoogleApiFile], Field(default_factory=list)]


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


class GoogleApiTextRun(GoogleApiSchema):
    content: str = ""
    suggested_insertion_ids: Annotated[list[str], Field(alias="suggestedInsertionIds", default_factory=list)]
    suggested_deletion_ids: Annotated[list[str], Field(alias="suggestedDeletionIds", default_factory=list)]


class GoogleApiPersonProperties(GoogleApiSchema):
    name: str | None = None
    email: str | None = None


class GoogleApiPerson(GoogleApiSchema):
    person_properties: Annotated[GoogleApiPersonProperties | None, Field(alias="personProperties")] = None


class GoogleApiRichLinkProperties(GoogleApiSchema):
    title: str | None = None
    uri: str | None = None


class GoogleApiRichLink(GoogleApiSchema):
    rich_link_properties: Annotated[GoogleApiRichLinkProperties | None, Field(alias="richLinkProperties")] = (
        None
    )


class GoogleApiFootnoteReference(GoogleApiSchema):
    footnote_id: Annotated[str, Field(alias="footnoteId")]
    footnote_number: Annotated[str | None, Field(alias="footnoteNumber")] = None


class GoogleApiParagraphElement(GoogleApiSchema):
    text_run: Annotated[GoogleApiTextRun | None, Field(alias="textRun")] = None
    person: GoogleApiPerson | None = None
    rich_link: Annotated[GoogleApiRichLink | None, Field(alias="richLink")] = None
    footnote_reference: Annotated[GoogleApiFootnoteReference | None, Field(alias="footnoteReference")] = None


class GoogleApiParagraphStyle(GoogleApiSchema):
    named_style_type: Annotated[str | None, Field(alias="namedStyleType")] = None


class GoogleApiBullet(GoogleApiSchema):
    nesting_level: Annotated[int, Field(alias="nestingLevel")] = 0


class GoogleApiParagraph(GoogleApiSchema):
    elements: Annotated[list[GoogleApiParagraphElement], Field(default_factory=list)]
    paragraph_style: Annotated[GoogleApiParagraphStyle | None, Field(alias="paragraphStyle")] = None
    bullet: GoogleApiBullet | None = None


class GoogleApiTableCell(GoogleApiSchema):
    content: Annotated[list[GoogleApiStructuralElement], Field(default_factory=list)]


class GoogleApiTableRow(GoogleApiSchema):
    table_cells: Annotated[list[GoogleApiTableCell], Field(alias="tableCells", default_factory=list)]


class GoogleApiTable(GoogleApiSchema):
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
    footnotes: Annotated[dict[str, GoogleApiFootnote], Field(default_factory=dict)]


class GoogleApiTabProperties(GoogleApiSchema):
    title: str | None = None


class GoogleApiTab(GoogleApiSchema):
    tab_properties: Annotated[GoogleApiTabProperties | None, Field(alias="tabProperties")] = None
    document_tab: Annotated[GoogleApiDocumentTab | None, Field(alias="documentTab")] = None
    child_tabs: Annotated[list[GoogleApiTab], Field(alias="childTabs", default_factory=list)]


class GoogleApiDocument(GoogleApiSchema):
    tabs: Annotated[list[GoogleApiTab], Field(default_factory=list)]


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
