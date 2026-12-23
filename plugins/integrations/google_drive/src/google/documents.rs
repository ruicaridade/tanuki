use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use serde::Deserialize;
use tanuki::prelude::*;

use crate::errors::GoogleError;
use crate::google::Google;
use crate::google::client::TRANSFER_TIMEOUT;
use crate::google::comments::Author;

#[derive(Clone, Copy)]
pub enum DocumentView {
    Threads,
    Suggestions,
    Preview,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Document {
    pub tabs: Vec<Tab>,
    pub suggestions: Vec<SuggestionThread>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Tab {
    pub tab_properties: TabProperties,
    pub document_tab: Option<DocumentTab>,
    pub child_tabs: Vec<Tab>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct TabProperties {
    pub title: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct DocumentTab {
    pub body: Body,
    pub headers: IndexMap<String, Body>,
    pub footers: IndexMap<String, Body>,
    pub footnotes: IndexMap<String, Body>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Body {
    pub content: Vec<StructuralElement>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StructuralElement {
    pub paragraph: Option<Paragraph>,
    pub table: Option<Table>,
    pub table_of_contents: Option<Body>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Suggested {
    pub suggested_insertion_ids: Vec<String>,
    pub suggested_deletion_ids: Vec<String>,
}

impl Suggested {
    pub fn is_pending(&self) -> bool {
        !self.suggested_insertion_ids.is_empty() || !self.suggested_deletion_ids.is_empty()
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Paragraph {
    pub elements: Vec<ParagraphElement>,
    pub paragraph_style: ParagraphStyle,
    pub bullet: Option<Bullet>,
    pub suggested_paragraph_style_changes: IndexMap<String, SuggestedParagraphStyle>,
    pub suggested_bullet_changes: IndexMap<String, SuggestedBullet>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Bullet {
    pub nesting_level: usize,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SuggestedBullet {
    pub bullet: Option<Bullet>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ParagraphElement {
    pub text_run: Option<TextRun>,
    pub inline_object_element: Option<Suggested>,
    pub equation: Option<Suggested>,
    pub horizontal_rule: Option<Suggested>,
    pub page_break: Option<Suggested>,
    pub person: Option<Person>,
    pub rich_link: Option<RichLink>,
    pub footnote_reference: Option<FootnoteReference>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextRun {
    pub content: String,
    pub suggested_text_style_changes: IndexMap<String, SuggestedTextStyle>,
    #[serde(flatten)]
    pub suggested: Suggested,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Person {
    pub person_properties: Option<PersonProperties>,
    #[serde(flatten)]
    pub suggested: Suggested,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PersonProperties {
    pub name: Option<String>,
    pub email: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RichLink {
    pub rich_link_properties: Option<RichLinkProperties>,
    #[serde(flatten)]
    pub suggested: Suggested,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct RichLinkProperties {
    pub title: Option<String>,
    pub uri: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FootnoteReference {
    pub footnote_id: String,
    pub footnote_number: Option<String>,
    #[serde(flatten)]
    pub suggested: Suggested,
}

impl FootnoteReference {
    pub fn number(&self) -> &str {
        self.footnote_number.as_deref().filter(|number| !number.is_empty()).unwrap_or(&self.footnote_id)
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Table {
    pub table_rows: Vec<TableRow>,
    #[serde(flatten)]
    pub suggested: Suggested,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableRow {
    pub table_cells: Vec<TableCell>,
    #[serde(flatten)]
    pub suggested: Suggested,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableCell {
    pub content: Vec<StructuralElement>,
    pub suggested_table_cell_style_changes: IndexMap<String, SuggestedTableCellStyle>,
    #[serde(flatten)]
    pub suggested: Suggested,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Dimension {
    pub magnitude: Option<f64>,
    pub unit: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct OptionalColour {
    pub color: Colour,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Colour {
    pub rgb_color: Option<Rgb>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Rgb {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub small_caps: bool,
    pub baseline_offset: Option<String>,
    pub font_size: Dimension,
    pub weighted_font_family: FontFamily,
    pub link: Link,
    pub foreground_color: OptionalColour,
    pub background_color: OptionalColour,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FontFamily {
    pub font_family: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Link {
    pub url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SuggestedTextStyle {
    pub text_style: TextStyle,
    pub text_style_suggestion_state: TextStyleState,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextStyleState {
    pub bold_suggested: bool,
    pub italic_suggested: bool,
    pub underline_suggested: bool,
    pub strikethrough_suggested: bool,
    pub small_caps_suggested: bool,
    pub baseline_offset_suggested: bool,
    pub font_size_suggested: bool,
    pub weighted_font_family_suggested: bool,
    pub link_suggested: bool,
    pub foreground_color_suggested: bool,
    pub background_color_suggested: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ParagraphStyle {
    pub named_style_type: Option<String>,
    pub alignment: Option<String>,
    pub line_spacing: Option<f64>,
    pub indent_start: Dimension,
    pub indent_end: Dimension,
    pub indent_first_line: Dimension,
    pub space_above: Dimension,
    pub space_below: Dimension,
    pub shading: Shading,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Shading {
    pub background_color: OptionalColour,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SuggestedParagraphStyle {
    pub paragraph_style: ParagraphStyle,
    pub paragraph_style_suggestion_state: ParagraphStyleState,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ParagraphStyleState {
    pub named_style_type_suggested: bool,
    pub alignment_suggested: bool,
    pub line_spacing_suggested: bool,
    pub indent_start_suggested: bool,
    pub indent_end_suggested: bool,
    pub indent_first_line_suggested: bool,
    pub space_above_suggested: bool,
    pub space_below_suggested: bool,
    pub direction_suggested: bool,
    pub keep_lines_together_suggested: bool,
    pub keep_with_next_suggested: bool,
    pub shading_suggestion_state: ShadingState,
    #[serde(flatten)]
    pub borders: BorderState,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShadingState {
    pub background_color_suggested: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BorderState {
    border_top_suggested: bool,
    border_bottom_suggested: bool,
    border_left_suggested: bool,
    border_right_suggested: bool,
}

impl BorderState {
    pub fn any(&self) -> bool {
        self.border_top_suggested
            || self.border_bottom_suggested
            || self.border_left_suggested
            || self.border_right_suggested
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableCellStyle {
    pub background_color: OptionalColour,
    pub content_alignment: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SuggestedTableCellStyle {
    pub table_cell_style: TableCellStyle,
    pub table_cell_style_suggestion_state: TableCellStyleState,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableCellStyleState {
    pub background_color_suggested: bool,
    pub content_alignment_suggested: bool,
    #[serde(flatten)]
    pub borders: BorderState,
    #[serde(flatten)]
    pub padding: PaddingState,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PaddingState {
    padding_top_suggested: bool,
    padding_bottom_suggested: bool,
    padding_left_suggested: bool,
    padding_right_suggested: bool,
}

impl PaddingState {
    pub fn any(&self) -> bool {
        self.padding_top_suggested
            || self.padding_bottom_suggested
            || self.padding_left_suggested
            || self.padding_right_suggested
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SuggestionThread {
    pub suggestion_id: String,
    pub head_post: Post,
    pub replies: Vec<Post>,
    pub status: String,
    pub summary_text: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Post {
    pub content: String,
    pub author: Option<Author>,
    pub create_time: Option<DateTime<Utc>>,
    pub deleted: bool,
    pub suggestion_action: Option<String>,
    pub comment_action: Option<String>,
}

impl Google {
    pub async fn get_document(&self, file_id: &str, view: DocumentView) -> Result<Document, GoogleError> {
        let mode = match view {
            DocumentView::Threads | DocumentView::Suggestions => "SUGGESTIONS_INLINE",
            DocumentView::Preview => "PREVIEW_WITHOUT_SUGGESTIONS",
        };
        let threads = match view {
            DocumentView::Threads => {
                [("fields", "tabs,suggestions"), ("commentsViewMode", "COMMENTS_VIEW_MODE_INCLUDED")]
                    .as_slice()
            }
            DocumentView::Suggestions | DocumentView::Preview => &[("fields", "tabs")],
        };

        let request = self
            .get(format!("{}/v1/documents/{file_id}", self.endpoints.documents))
            .query(&[("includeTabsContent", "true"), ("suggestionsViewMode", mode)])
            .query(threads);
        self.fetch(request.timeout(TRANSFER_TIMEOUT)).await
    }
}
