use std::collections::HashMap;

use roxmltree::Node;

use crate::documents::office::docx::quotes::Quotes;
use crate::documents::office::docx::{WORD, attribute};
use crate::documents::office::package::OfficePackage;
use crate::documents::office::xml::{joined_text, named, timestamp};
use crate::errors::FormatError;
use crate::schema::{GoogleDriveComment, GoogleDriveCommentKind, GoogleDriveReply};

const WORD_2010: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const WORD_2012: &str = "http://schemas.microsoft.com/office/word/2012/wordml";
const COMMENT_LIMIT: usize = 20_000;

struct State {
    parent: Option<String>,
    resolved: bool,
}

pub fn read_comments(
    package: &OfficePackage,
    quotes: &Quotes,
) -> Result<Vec<GoogleDriveComment>, FormatError> {
    let Some(document) = package.find_xml("word/comments.xml")? else {
        return Ok(Vec::new());
    };

    let comments: Vec<_> = named(document.root_element(), (WORD, "comment")).collect();

    if comments.len() > COMMENT_LIMIT {
        return Err(FormatError::new(format!("it has more than {COMMENT_LIMIT} comments")));
    }

    let states = read_states(package)?;
    let ids: HashMap<&str, &str> =
        comments.iter().filter_map(|comment| Some((paragraph_id(*comment)?, id(*comment)))).collect();
    let mut replies: HashMap<&str, Vec<GoogleDriveReply>> = HashMap::new();
    let mut threads = Vec::new();

    for comment in comments {
        let state = paragraph_id(comment).and_then(|paragraph| states.get(paragraph));
        let parent = state.and_then(|state| ids.get(state.parent.as_deref()?));

        match parent {
            Some(parent) => replies.entry(parent).or_default().push(read_reply(comment)),
            None => threads.push((comment, state.is_some_and(|state| state.resolved))),
        }
    }

    let threads = threads.into_iter().map(|(comment, resolved)| GoogleDriveComment {
        author: attribute(comment, "author").map(str::to_owned),
        created_at: timestamp(attribute(comment, "date")),
        quoted: quotes.get(id(comment)),
        resolved: Some(resolved),
        replies: replies.remove(id(comment)).unwrap_or_default(),
        ..GoogleDriveComment::new(
            format!("file-{}", id(comment)),
            GoogleDriveCommentKind::Comment,
            paragraph_text(comment),
        )
    });
    Ok(threads.collect())
}

fn read_states(package: &OfficePackage) -> Result<HashMap<String, State>, FormatError> {
    let Some(document) = package.find_xml("word/commentsExtended.xml")? else {
        return Ok(HashMap::new());
    };

    let states = named(document.root_element(), (WORD_2012, "commentEx")).filter_map(|state| {
        let parent = state.attribute((WORD_2012, "paraIdParent")).map(str::to_owned);
        let resolved = state.attribute((WORD_2012, "done")) == Some("1");
        Some((state.attribute((WORD_2012, "paraId"))?.to_owned(), State { parent, resolved }))
    });
    Ok(states.collect())
}

fn read_reply(comment: Node) -> GoogleDriveReply {
    GoogleDriveReply {
        author: attribute(comment, "author").map(str::to_owned),
        text: paragraph_text(comment),
        created_at: timestamp(attribute(comment, "date")),
        action: None,
    }
}

fn id<'a>(comment: Node<'a, '_>) -> &'a str {
    attribute(comment, "id").unwrap_or_default()
}

fn paragraph_id<'a>(comment: Node<'a, '_>) -> Option<&'a str> {
    named(comment, (WORD, "p")).last()?.attribute((WORD_2010, "paraId"))
}

fn paragraph_text(comment: Node) -> String {
    let paragraphs = named(comment, (WORD, "p")).map(|paragraph| joined_text(paragraph, (WORD, "t")));
    paragraphs.collect::<Vec<_>>().join("\n").trim().to_owned()
}
