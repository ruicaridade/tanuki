use crate::documents::Extract;
use crate::google::presentations::{NotesPage, PageElement, Presentation, Table, Text};

pub fn read_presentation(presentation: &Presentation) -> Extract {
    let sections = presentation.slides.iter().enumerate().map(|(index, slide)| {
        let mut lines = Vec::new();
        collect_lines(&slide.page_elements, &mut lines);

        let mut section = format!("## Slide {}\n{}", index + 1, lines.join("\n"));
        let notes = speaker_notes(&slide.slide_properties.notes_page);

        if !notes.is_empty() {
            section.push_str(&format!("\n\nSpeaker notes:\n{notes}"));
        }

        section.trim().to_owned()
    });

    Extract::new("google presentation", sections.collect::<Vec<_>>().join("\n\n"))
}

fn collect_lines(elements: &[PageElement], lines: &mut Vec<String>) {
    for element in elements {
        if let Some(shape) = &element.shape {
            lines.extend(Some(read_text(&shape.text)).filter(|text| !text.is_empty()));
        } else if let Some(table) = &element.table {
            lines.extend(read_rows(table));
        } else {
            collect_lines(&element.element_group.children, lines);
        }
    }
}

fn read_rows(table: &Table) -> impl Iterator<Item = String> {
    table.table_rows.iter().map(|row| {
        let cells: Vec<String> =
            row.table_cells.iter().map(|cell| read_text(&cell.text).replace('\n', " ")).collect();
        format!("| {} |", cells.join(" | "))
    })
}

fn read_text(text: &Text) -> String {
    let text: String = text.text_elements.iter().map(|element| element.text_run.content.as_str()).collect();
    text.trim().to_owned()
}

fn speaker_notes(page: &NotesPage) -> String {
    let notes_id = &page.notes_properties.speaker_notes_object_id;
    let mut shapes = page.page_elements.iter().filter(|element| element.object_id == *notes_id);

    shapes.find_map(|element| element.shape.as_ref()).map(|shape| read_text(&shape.text)).unwrap_or_default()
}
