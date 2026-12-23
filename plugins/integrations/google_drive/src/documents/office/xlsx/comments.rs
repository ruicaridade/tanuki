use std::collections::{HashMap, HashSet};

use roxmltree::Node;

use crate::documents::office::package::OfficePackage;
use crate::documents::office::xlsx::SHEETS;
use crate::documents::office::xml::{child, joined_text, label, named, text, timestamp};
use crate::errors::FormatError;
use crate::schema::{GoogleDriveComment, GoogleDriveCommentKind, GoogleDriveReply};

pub const THREADED_COMMENTS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";

pub fn read_comments(
    package: &OfficePackage,
    sheet: &str,
    title: &str,
    persons: &HashMap<String, String>,
) -> Result<Vec<GoogleDriveComment>, FormatError> {
    let relationships = package.relationships(sheet)?;
    let related = |kind| relationships.values().filter(move |related| related.kind.ends_with(kind));
    let mut comments = Vec::new();

    for relationship in related("/threadedComment") {
        let document = package.xml(&relationship.target)?;
        comments.extend(read_threads(document.root_element(), title, persons));
    }

    let threaded: HashSet<String> =
        comments.iter().filter_map(|comment: &GoogleDriveComment| comment.location.clone()).collect();

    for relationship in related("/comments") {
        let document = package.xml(&relationship.target)?;
        let notes = read_notes(document.root_element(), title);
        comments.extend(notes.filter(|note| note.location.as_ref().is_none_or(|it| !threaded.contains(it))));
    }

    Ok(comments)
}

fn read_threads(root: Node, title: &str, persons: &HashMap<String, String>) -> Vec<GoogleDriveComment> {
    let mut replies: HashMap<&str, Vec<GoogleDriveReply>> = HashMap::new();
    let mut threads = Vec::new();

    for comment in named(root, (THREADED_COMMENTS, "threadedComment")) {
        let author = comment.attribute("personId").and_then(|person| persons.get(person)).cloned();
        let text =
            child(comment, (THREADED_COMMENTS, "text")).map(text).unwrap_or_default().trim().to_owned();
        let created_at = timestamp(comment.attribute("dT"));

        if let Some(parent) = comment.attribute("parentId").filter(|parent| !parent.is_empty()) {
            let reply = GoogleDriveReply { author, text, created_at, action: None };
            replies.entry(parent).or_default().push(reply);
            continue;
        }

        let id = comment.attribute("id").unwrap_or_default();
        let thread = GoogleDriveComment {
            author,
            created_at,
            location: Some(location(title, comment)),
            resolved: Some(comment.attribute("done") == Some("1")),
            ..GoogleDriveComment::new(format!("file-{id}"), GoogleDriveCommentKind::Comment, text)
        };
        threads.push((id, thread));
    }

    let threads = threads
        .into_iter()
        .map(|(id, thread)| GoogleDriveComment { replies: replies.remove(id).unwrap_or_default(), ..thread });
    threads.collect()
}

fn read_notes(root: Node, title: &str) -> impl Iterator<Item = GoogleDriveComment> {
    let authors: Vec<String> = named(root, (SHEETS, "author")).map(|author| label(&text(author))).collect();

    named(root, (SHEETS, "comment")).enumerate().map(move |(index, note)| {
        let location = location(title, note);
        let author = note.attribute("authorId").and_then(|author| authors.get(author.parse::<usize>().ok()?));
        let text = joined_text(note, (SHEETS, "t")).trim().to_owned();

        GoogleDriveComment {
            author: author.cloned(),
            location: Some(location.clone()),
            ..GoogleDriveComment::new(format!("note-{location}-{index}"), GoogleDriveCommentKind::Note, text)
        }
    })
}

fn location(title: &str, comment: Node) -> String {
    format!("{title}!{}", comment.attribute("ref").unwrap_or_default())
}
