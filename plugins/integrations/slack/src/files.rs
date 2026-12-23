use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::events::SlackAttachment;
use crate::wire::File;

pub const FILE_LIMIT: u64 = 25 * MEGABYTE;
const MEGABYTE: u64 = 1024 * KILOBYTE;
const KILOBYTE: u64 = 1024;
const DIRECTORY: &str = "attachments";
const NAME_BYTES: usize = 180;
const SUFFIX_LIMIT: usize = 16;
const HOSTED_MODES: [&str; 3] = ["hosted", "snippet", "post"];
const CHECK_FILE_INFO: &str = "check_file_info";

impl File {
    fn needs_lookup(&self) -> bool {
        self.file_access.as_deref() == Some(CHECK_FILE_INFO)
    }

    pub fn download_url(&self) -> Option<&str> {
        self.url_private_download.as_deref().or(self.url_private.as_deref())
    }

    pub fn skip_reason(&self) -> Option<String> {
        if self.mode.as_deref().is_some_and(|mode| !HOSTED_MODES.contains(&mode)) {
            return Some("Slack doesn't host this file, so it can't be downloaded".to_owned());
        }

        if self.download_url().is_none() {
            return Some("Slack didn't include a download link".to_owned());
        }

        self.size
            .is_some_and(|size| size > FILE_LIMIT)
            .then(|| format!("it's larger than the {} limit", describe_size(FILE_LIMIT)))
    }

    pub fn safe_name(&self) -> String {
        static UNSAFE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}.()+@ -]+").expect("a valid pattern"));

        let named = [&self.name, &self.title].into_iter().flatten().find(|name| !name.is_empty());
        let raw: String = named.unwrap_or(&self.id).nfc().collect();
        let cleaned = UNSAFE.replace_all(base_name(&raw), "_");
        let cleaned = cleaned.trim_matches([' ', '.', '_']);

        if cleaned.is_empty() {
            return self.id.clone();
        }

        match cleaned.rsplit_once('.') {
            Some((stem, suffix)) if suffix.chars().count() <= SUFFIX_LIMIT => {
                format!("{}.{suffix}", clip(stem, NAME_BYTES - suffix.len() - 1))
            }
            _ => clip(cleaned, NAME_BYTES).to_owned(),
        }
    }
}

pub fn read_attachments(ts: &str, files: Vec<File>) -> Vec<SlackAttachment> {
    let mut taken: HashSet<String> =
        files.iter().filter(|file| file.needs_lookup()).map(|file| file.id.clone()).collect();

    files.into_iter().map(|file| read_attachment(ts, file, &mut taken)).collect()
}

fn read_attachment(ts: &str, file: File, taken: &mut HashSet<String>) -> SlackAttachment {
    if file.needs_lookup() {
        return SlackAttachment {
            name: file.id.clone(),
            path: Some(format!("{DIRECTORY}/{ts}/{}", file.id)),
            file_id: file.id,
            mimetype: file.mimetype,
            size: file.size,
            url: None,
            skipped: None,
            lookup: true,
        };
    }

    let name = unique_name(file.safe_name(), &file.id, taken);
    let skipped = file.skip_reason();
    taken.insert(name.clone());

    SlackAttachment {
        path: skipped.is_none().then(|| format!("{DIRECTORY}/{ts}/{name}")),
        url: file.download_url().filter(|_| skipped.is_none()).map(str::to_owned),
        name,
        file_id: file.id,
        mimetype: file.mimetype,
        size: file.size,
        skipped,
        lookup: false,
    }
}

pub fn pending(files: &[SlackAttachment]) -> impl Iterator<Item = (usize, &SlackAttachment)> {
    (1..).zip(files).filter(|(_, file)| file.path.is_some())
}

pub fn describe_size(size: u64) -> String {
    let (unit, scale) = match size {
        MEGABYTE.. => ("MB", MEGABYTE),
        KILOBYTE.. => ("KB", KILOBYTE),
        _ => return format!("{size} bytes"),
    };
    let amount = format!("{:.1}", size as f64 / scale as f64);

    format!("{} {unit}", amount.trim_end_matches(".0"))
}

pub fn base_name(path: &str) -> &str {
    let path = path.trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn clip(text: &str, limit: usize) -> &str {
    &text[..text.floor_char_boundary(limit)]
}

fn unique_name(name: String, file_id: &str, taken: &HashSet<String>) -> String {
    let tags = std::iter::once(file_id.to_owned()).chain((2..).map(|attempt| format!("{file_id}-{attempt}")));
    let mut renamed = tags.map(|tag| match name.rsplit_once('.') {
        Some((stem, suffix)) if !stem.is_empty() => format!("{stem}-{tag}.{suffix}"),
        _ => format!("{name}-{tag}"),
    });

    if !taken.contains(&name) {
        return name;
    }

    renamed.find(|candidate| !taken.contains(candidate)).unwrap_or(name)
}
