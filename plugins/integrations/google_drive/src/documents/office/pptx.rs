use std::collections::HashMap;

use roxmltree::Node;

use crate::documents::Extract;
use crate::documents::office::package::OfficePackage;
use crate::documents::office::xml::{RELATIONSHIP_ID, child, joined_text, labels, named, text, timestamp};
use crate::errors::FormatError;
use crate::schema::{GoogleDriveComment, GoogleDriveCommentKind, GoogleDriveReply};

const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const SLIDES: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const MODERN_COMMENTS: &str = "http://schemas.microsoft.com/office/powerpoint/2018/8/main";
const PRESENTATION: &str = "ppt/presentation.xml";

struct Authors {
    legacy: HashMap<String, String>,
    modern: HashMap<String, String>,
}

pub fn read_pptx(data: Vec<u8>) -> Result<Extract, FormatError> {
    let package = OfficePackage::open(&data)?;
    drop(data);

    let presentation = package.xml(PRESENTATION)?;
    let relationships = package.relationships(PRESENTATION)?;
    let authors = Authors::read(&package)?;
    let mut sections = Vec::new();
    let mut comments = Vec::new();

    for (index, slide) in named(presentation.root_element(), (SLIDES, "sldId")).enumerate() {
        let Some(relationship) = slide.attribute(RELATIONSHIP_ID).and_then(|id| relationships.get(id)) else {
            continue;
        };
        let number = index + 1;
        let lines = drawing_text(package.xml(&relationship.target)?.root_element());
        let mut section = format!("## Slide {number}\n{lines}");

        for related in package.relationships(&relationship.target)?.values() {
            if related.kind.ends_with("/notesSlide") {
                let notes = speaker_notes(package.xml(&related.target)?.root_element());

                if !notes.is_empty() {
                    section.push_str(&format!("\n\nSpeaker notes:\n{notes}"));
                }
            } else if related.kind.ends_with("/comments") {
                let document = package.xml(&related.target)?;
                comments.extend(authors.read_comments(document.root_element(), &format!("slide {number}")));
            }
        }

        sections.push(section.trim().to_owned());
    }

    Ok(Extract::new("powerpoint presentation", sections.join("\n\n")).with_comments(comments))
}

impl Authors {
    fn read(package: &OfficePackage) -> Result<Self, FormatError> {
        let read = |part, name| {
            let document = package.find_xml(part)?;
            let found = document.map(|document| labels(document.root_element(), name, "id", "name"));
            Ok::<_, FormatError>(found.unwrap_or_default())
        };

        Ok(Self {
            legacy: read("ppt/commentAuthors.xml", (SLIDES, "cmAuthor"))?,
            modern: read("ppt/authors.xml", (MODERN_COMMENTS, "author"))?,
        })
    }

    fn read_comments(&self, root: Node, location: &str) -> Vec<GoogleDriveComment> {
        if root.has_tag_name((SLIDES, "cmLst")) {
            let comments = named(root, (SLIDES, "cm")).enumerate();
            return comments.map(|(index, comment)| self.read_legacy(comment, index, location)).collect();
        }

        let comments = root.children().filter(|node| node.has_tag_name((MODERN_COMMENTS, "cm")));
        comments.map(|comment| self.read_modern(comment, location)).collect()
    }

    fn read_legacy(&self, comment: Node, index: usize, location: &str) -> GoogleDriveComment {
        let id = comment.attribute("idx").map_or_else(|| index.to_string(), str::to_owned);
        let text = child(comment, (SLIDES, "text")).map(text).unwrap_or_default();

        GoogleDriveComment {
            author: comment.attribute("authorId").and_then(|id| self.legacy.get(id)).cloned(),
            created_at: timestamp(comment.attribute("dt")),
            location: Some(location.to_owned()),
            ..GoogleDriveComment::new(
                format!("file-{location}-{id}"),
                GoogleDriveCommentKind::Comment,
                text.trim().to_owned(),
            )
        }
    }

    fn read_modern(&self, comment: Node, location: &str) -> GoogleDriveComment {
        let replies = named(comment, (MODERN_COMMENTS, "reply")).map(|reply| GoogleDriveReply {
            author: self.modern_author(reply),
            text: body_text(reply),
            created_at: timestamp(reply.attribute("created")),
            action: None,
        });

        GoogleDriveComment {
            author: self.modern_author(comment),
            created_at: timestamp(comment.attribute("created")),
            location: Some(location.to_owned()),
            resolved: Some(comment.attribute("status") == Some("resolved")),
            replies: replies.collect(),
            ..GoogleDriveComment::new(
                format!("file-{}", comment.attribute("id").unwrap_or_default()),
                GoogleDriveCommentKind::Comment,
                body_text(comment),
            )
        }
    }

    fn modern_author(&self, node: Node) -> Option<String> {
        self.modern.get(node.attribute("authorId")?).cloned()
    }
}

fn body_text(node: Node) -> String {
    child(node, (MODERN_COMMENTS, "txBody")).map(drawing_text).unwrap_or_default()
}

fn drawing_text(node: Node) -> String {
    let paragraphs = named(node, (DRAWING, "p"));
    let lines = paragraphs.map(|paragraph| joined_text(paragraph, (DRAWING, "t")).trim().to_owned());
    lines.filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

fn speaker_notes(root: Node) -> String {
    let bodies = named(root, (SLIDES, "sp")).filter(|shape| {
        let placeholder = child(*shape, (SLIDES, "nvSpPr"))
            .and_then(|properties| child(properties, (SLIDES, "nvPr")))
            .and_then(|properties| child(properties, (SLIDES, "ph")));
        placeholder.is_some_and(|placeholder| placeholder.attribute("type") == Some("body"))
    });
    let notes = bodies.map(drawing_text).filter(|notes| !notes.is_empty());
    notes.collect::<Vec<_>>().join("\n")
}
