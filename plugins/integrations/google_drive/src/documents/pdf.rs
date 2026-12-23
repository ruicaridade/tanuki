use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use pdf_oxide::PdfDocument;
use pdf_oxide::object::{Object, ObjectRef};
use pdf_oxide::optional_content::decode_pdf_text_string;
use regex::Regex;

use crate::documents::Extract;
use crate::documents::budget::Budget;
use crate::errors::FormatError;
use crate::schema::{GoogleDriveComment, GoogleDriveCommentKind, GoogleDriveReply};

const TEXT_LIMIT: usize = 50_000_000;
const THREAD_DEPTH: usize = 1000;

static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^D:(?<year>\d{4})(?<month>\d{2})(?<day>\d{2})(?<hour>\d{2})?(?<minute>\d{2})?(?<second>\d{2})?(?:(?<sign>[+-])(?<hours>\d{2})'?(?<minutes>\d{2})?'?)?",
    )
    .expect("the date pattern is valid")
});

struct Annotation {
    key: Option<ObjectRef>,
    parent: Option<ObjectRef>,
    id: String,
    page: usize,
    entry: HashMap<String, Object>,
}

pub fn read_pdf(data: Vec<u8>) -> Result<Extract, FormatError> {
    let document = PdfDocument::from_bytes(data)?;

    if document.is_encrypted() && !document.authenticate(b"")? {
        return Err(FormatError::new("it's password protected"));
    }

    let budget = Budget::new(TEXT_LIMIT, "it holds more than 50 MB of text");
    let mut sections = Vec::new();
    let mut annotations = Vec::new();

    for index in 0..document.page_count()? {
        let number = index + 1;
        let text = document.extract_text(index)?;

        budget.spend(text.len())?;
        sections.push(format!("## Page {number}\n{}", text.trim()));
        annotations.extend(read_annotations(&document, index)?);
    }

    Ok(Extract::new("pdf", sections.join("\n\n")).with_comments(read_threads(&annotations)))
}

fn read_annotations(document: &PdfDocument, index: usize) -> Result<Vec<Annotation>, FormatError> {
    let page = document.get_page(index)?;

    let Some(listed) = page.as_dict().and_then(|page| page.get("Annots")) else {
        return Ok(Vec::new());
    };

    let listed = document.resolve_object(listed)?;
    let mut found = Vec::new();

    for (position, reference) in listed.as_array().into_iter().flatten().enumerate() {
        let Object::Dictionary(entry) = document.resolve_object(reference)? else {
            continue;
        };

        if matches!(entry.get("Subtype").and_then(Object::as_name), Some("Link" | "Widget" | "Popup")) {
            continue;
        }

        let page = index + 1;
        found.push(Annotation {
            key: reference.as_reference(),
            parent: entry.get("IRT").and_then(Object::as_reference),
            id: format!("annotation-{page}-{position}"),
            page,
            entry: resolve_entry(document, entry)?,
        });
    }

    Ok(found)
}

fn resolve_entry(
    document: &PdfDocument,
    mut entry: HashMap<String, Object>,
) -> Result<HashMap<String, Object>, FormatError> {
    let mut resolved = HashMap::new();

    for key in ["Subtype", "T", "Contents", "M", "State"] {
        if let Some(value) = entry.remove(key) {
            resolved.insert(key.to_owned(), document.resolve_object(&value)?);
        }
    }

    Ok(resolved)
}

fn read_threads(annotations: &[Annotation]) -> Vec<GoogleDriveComment> {
    let keyed: HashMap<ObjectRef, &Annotation> =
        annotations.iter().filter_map(|annotation| Some((annotation.key?, annotation))).collect();
    let mut replies: HashMap<&str, Vec<GoogleDriveReply>> = HashMap::new();
    let mut roots = Vec::new();

    for annotation in annotations {
        match annotation.root(&keyed) {
            Some(root) => replies.entry(&root.id).or_default().push(annotation.as_reply()),
            None => roots.push(annotation),
        }
    }

    let threads = roots.into_iter().map(|root| GoogleDriveComment {
        author: root.text("T"),
        created_at: root.modified_at(),
        location: Some(format!("page {}", root.page)),
        replies: replies.remove(root.id.as_str()).unwrap_or_default(),
        ..GoogleDriveComment::new(root.id.clone(), GoogleDriveCommentKind::Annotation, root.describe())
    });
    threads.collect()
}

impl Annotation {
    fn root<'a>(&self, keyed: &HashMap<ObjectRef, &'a Self>) -> Option<&'a Self> {
        let mut root = *keyed.get(&self.parent?)?;

        for _ in 0..THREAD_DEPTH {
            match root.parent.and_then(|parent| keyed.get(&parent)) {
                Some(parent) => root = parent,
                None => return Some(root),
            }
        }

        None
    }

    fn text(&self, key: &str) -> Option<String> {
        match self.entry.get(key)? {
            Object::String(value) => Some(decode_pdf_text_string(value)),
            Object::Name(value) => Some(value.clone()),
            _ => None,
        }
    }

    fn contents(&self) -> String {
        self.text("Contents").unwrap_or_default().trim().to_owned()
    }

    fn describe(&self) -> String {
        let kind = self.text("Subtype").unwrap_or_default();

        match self.contents().as_str() {
            "" => kind,
            contents => format!("{kind}: {contents}"),
        }
    }

    fn modified_at(&self) -> Option<DateTime<Utc>> {
        parse_date(&self.text("M")?)
    }

    fn as_reply(&self) -> GoogleDriveReply {
        GoogleDriveReply {
            author: self.text("T"),
            text: self.contents(),
            created_at: self.modified_at(),
            action: self.text("State").map(|state| state.to_lowercase()),
        }
    }
}

fn parse_date(value: &str) -> Option<DateTime<Utc>> {
    let found = DATE.captures(value)?;
    let part = |name| found.name(name).and_then(|part| part.as_str().parse::<u32>().ok()).unwrap_or(0);

    let date = NaiveDate::from_ymd_opt(i32::try_from(part("year")).ok()?, part("month"), part("day"))?;
    let time = date.and_hms_opt(part("hour"), part("minute"), part("second"))?;
    let ahead = i32::try_from(part("hours") * 3600 + part("minutes") * 60).ok()?;
    let is_behind = found.name("sign").is_some_and(|sign| sign.as_str() == "-");
    let offset = if is_behind { -ahead } else { ahead };

    Some(time.and_local_timezone(FixedOffset::east_opt(offset)?).single()?.to_utc())
}
