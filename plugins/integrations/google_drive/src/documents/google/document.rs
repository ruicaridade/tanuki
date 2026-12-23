use indexmap::IndexMap;

use crate::documents::Extract;
use crate::documents::google::changes::{describe_bullet, describe_cell, describe_paragraph, describe_text};
use crate::documents::marks::{EMPTY_CELL, join_filled, tag};
use crate::google::documents::{
    Body, Document, DocumentTab, Paragraph, ParagraphElement, Post, StructuralElement, Suggested,
    SuggestionThread, Tab, Table, TableCell,
};
use crate::schema::{GoogleDriveComment, GoogleDriveCommentKind, GoogleDriveReply};

const INLINE_OBJECT: &str = "[image]";
const EQUATION: &str = "[equation]";
const HORIZONTAL_RULE: &str = "[horizontal line]";
const PAGE_BREAK: &str = "[page break]";
const NO_CHANGE: [&str; 3] = ["UNSPECIFIED", "NO_SUGGESTION_ACTION_CHANGE", "NO_COMMENT_ACTION_CHANGE"];

pub fn read_document(document: &Document) -> Extract {
    let mut tabs = Vec::new();
    collect_tabs(&document.tabs, &mut tabs);

    let sections: Vec<String> = tabs
        .iter()
        .filter_map(|tab| {
            let text = render_tab(tab.document_tab.as_ref()?);

            if tabs.len() == 1 {
                return Some(text);
            }

            let title = tab.tab_properties.title.as_deref().filter(|title| !title.is_empty());
            Some(format!("# Tab: {}\n\n{text}", title.unwrap_or("Untitled")))
        })
        .collect();

    Extract::new("google document", sections.join("\n\n").trim())
        .with_comments(document.suggestions.iter().map(read_thread).collect())
}

fn collect_tabs<'a>(tabs: &'a [Tab], found: &mut Vec<&'a Tab>) {
    for tab in tabs {
        found.push(tab);
        collect_tabs(&tab.child_tabs, found);
    }
}

fn read_thread(thread: &SuggestionThread) -> GoogleDriveComment {
    let head = &thread.head_post;
    let status = thread.status.trim_start_matches("STATUS_").to_lowercase();
    let status = Some(status).filter(|status| !status.is_empty());
    let text = match (head.content.as_str(), thread.summary_text.as_str()) {
        ("", summary) => summary.to_owned(),
        (content, "") => content.to_owned(),
        (content, summary) => format!("{content}\n\nSuggested change: {summary}"),
    };
    let id = &thread.suggestion_id;

    GoogleDriveComment {
        author: author(head),
        created_at: head.create_time,
        location: Some(format!("suggestion=\"{id}\"")),
        resolved: status.as_deref().map(|status| matches!(status, "accepted" | "rejected")),
        status,
        replies: thread.replies.iter().filter(|reply| !reply.deleted).map(read_reply).collect(),
        ..GoogleDriveComment::new(format!("suggestion-{id}"), GoogleDriveCommentKind::Suggestion, text)
    }
}

fn read_reply(reply: &Post) -> GoogleDriveReply {
    let action = [&reply.suggestion_action, &reply.comment_action]
        .into_iter()
        .flatten()
        .find(|action| !NO_CHANGE.iter().any(|unchanged| action.ends_with(unchanged)));

    GoogleDriveReply {
        author: author(reply),
        text: reply.content.clone(),
        created_at: reply.create_time,
        action: action.map(|action| action.to_lowercase()),
    }
}

fn author(post: &Post) -> Option<String> {
    post.author.as_ref()?.display_name.clone()
}

fn render_tab(tab: &DocumentTab) -> String {
    let content = &tab.body.content;
    let mut numbers = IndexMap::new();
    collect_footnote_numbers(content, &mut numbers);

    let footnotes = tab.footnotes.iter().map(|(id, footnote)| {
        let number = numbers.get(id.as_str()).copied().unwrap_or(id);
        format!("[^{number}]: {}", render_blocks(&footnote.content).trim())
    });
    let footnotes = footnotes.collect::<Vec<_>>().join("\n");

    let sections = render_margins("Header", tab.headers.values())
        .into_iter()
        .chain([render_blocks(content)])
        .chain(render_margins("Footer", tab.footers.values()))
        .chain([footnotes]);
    join_filled(sections, "\n\n")
}

fn render_margins<'a>(label: &str, parts: impl Iterator<Item = &'a Body>) -> Vec<String> {
    let mut found = Vec::new();

    for part in parts {
        let text = render_blocks(&part.content);
        let section = format!("{label}:\n{}", text.trim());

        if !text.trim().is_empty() && !found.contains(&section) {
            found.push(section);
        }
    }

    found
}

fn collect_footnote_numbers<'a>(content: &'a [StructuralElement], numbers: &mut IndexMap<&'a str, &'a str>) {
    for element in content {
        if let Some(paragraph) = &element.paragraph {
            let references = paragraph.elements.iter().filter_map(|part| part.footnote_reference.as_ref());
            numbers.extend(references.map(|reference| (reference.footnote_id.as_str(), reference.number())));
        }

        let rows = element.table.iter().flat_map(|table| &table.table_rows);

        for cell in rows.flat_map(|row| &row.table_cells) {
            collect_footnote_numbers(&cell.content, numbers);
        }
    }
}

fn render_blocks(content: &[StructuralElement]) -> String {
    let lines = content.iter().map(|element| {
        if let Some(paragraph) = &element.paragraph {
            render_paragraph(paragraph)
        } else if let Some(table) = &element.table {
            suggested(render_table(table), &table.suggested)
        } else if let Some(contents) = &element.table_of_contents {
            render_blocks(&contents.content)
        } else {
            String::new()
        }
    });
    join_filled(lines, "\n")
}

fn render_paragraph(paragraph: &Paragraph) -> String {
    let text: String = paragraph.elements.iter().map(render_element).collect();
    let styles = paragraph.suggested_paragraph_style_changes.iter();
    let bullets = paragraph.suggested_bullet_changes.iter();
    let changes: IndexMap<&String, String> = styles
        .map(|(id, change)| (id, describe_paragraph(change)))
        .chain(bullets.map(|(id, change)| (id, describe_bullet(change))))
        .collect();
    let text = formatted(text.trim_end_matches('\n').to_owned(), changes);

    if let Some(heading) = heading(paragraph.paragraph_style.named_style_type.as_deref())
        && !text.trim().is_empty()
    {
        return format!("{heading} {text}");
    }

    match &paragraph.bullet {
        Some(bullet) => format!("{}- {text}", "  ".repeat(bullet.nesting_level)),
        None => text,
    }
}

fn heading(style: Option<&str>) -> Option<&'static str> {
    match style? {
        "TITLE" | "HEADING_1" => Some("#"),
        "HEADING_2" => Some("##"),
        "HEADING_3" => Some("###"),
        "HEADING_4" => Some("####"),
        "HEADING_5" => Some("#####"),
        "HEADING_6" => Some("######"),
        _ => None,
    }
}

fn render_element(element: &ParagraphElement) -> String {
    if let Some(run) = &element.text_run {
        let changes = run.suggested_text_style_changes.iter();
        let text = formatted(run.content.clone(), changes.map(|(id, change)| (id, describe_text(change))));
        return suggested(text, &run.suggested);
    }

    if let Some(person) = &element.person
        && let Some(properties) = &person.person_properties
    {
        let name = properties.name.clone().or_else(|| properties.email.clone());
        return suggested(name.unwrap_or_default(), &person.suggested);
    }

    if let Some(link) = &element.rich_link
        && let Some(properties) = &link.rich_link_properties
    {
        let title = properties.title.as_ref().unwrap_or(&properties.uri);
        return suggested(format!("[{title}]({})", properties.uri), &link.suggested);
    }

    if let Some(reference) = &element.footnote_reference {
        return suggested(format!("[^{}]", reference.number()), &reference.suggested);
    }

    render_placeholder(element)
}

fn render_placeholder(element: &ParagraphElement) -> String {
    let objects = [(&element.inline_object_element, INLINE_OBJECT), (&element.equation, EQUATION)];
    let breaks = [(&element.horizontal_rule, HORIZONTAL_RULE), (&element.page_break, PAGE_BREAK)];
    let object = objects.into_iter().find_map(|(object, text)| Some((object.as_ref()?, text)));
    let pending = || {
        let mut breaks = breaks.into_iter().filter_map(|(object, text)| Some((object.as_ref()?, text)));
        breaks.find(|(object, _)| object.is_pending())
    };

    object.or_else(pending).map(|(object, text)| suggested(text.to_owned(), object)).unwrap_or_default()
}

fn render_table(table: &Table) -> String {
    let rows = table.table_rows.iter().map(|row| {
        let cells: Vec<String> = row.table_cells.iter().map(render_cell).collect();
        suggested(format!("| {} |", cells.join(" | ")), &row.suggested)
    });
    rows.collect::<Vec<_>>().join("\n")
}

fn render_cell(cell: &TableCell) -> String {
    let changes = &cell.suggested_table_cell_style_changes;
    let mut text = render_blocks(&cell.content).replace('\n', " ").trim().to_owned();

    if text.is_empty() && !changes.is_empty() {
        text = EMPTY_CELL.to_owned();
    }

    let text = formatted(text, changes.iter().map(|(id, change)| (id, describe_cell(change))));
    suggested(text, &cell.suggested)
}

fn formatted<'a>(text: String, changes: impl IntoIterator<Item = (&'a String, String)>) -> String {
    if text.trim().is_empty() {
        return text;
    }

    changes.into_iter().fold(text, |text, (suggestion, change)| {
        tag("format", [("suggestion", Some(suggestion.as_str())), ("change", Some(change.as_str()))], &text)
    })
}

fn suggested(text: String, suggested: &Suggested) -> String {
    let deletions = suggested.suggested_deletion_ids.iter().map(|id| ("del", id));
    let insertions = suggested.suggested_insertion_ids.iter().map(|id| ("ins", id));

    deletions
        .chain(insertions)
        .fold(text, |text, (kind, id)| tag(kind, [("suggestion", Some(id.as_str()))], &text))
}
