const OPENS: &str =
    "The conversation history before this point was compacted into the following summary:\n\n<summary>\n";
const CLOSES: &str = "\n</summary>";
const READ_FILES: &str = "read-files";
const MODIFIED_FILES: &str = "modified-files";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub text: String,
    pub read_files: Vec<String>,
    pub modified_files: Vec<String>,
}

impl Summary {
    pub fn read(message: &str) -> Self {
        let body = message.strip_prefix(OPENS).and_then(|body| body.strip_suffix(CLOSES));
        let Some(body) = body else {
            return Self { text: message.to_owned(), ..Self::default() };
        };

        let (body, modified_files) = take_files(body, MODIFIED_FILES);
        let (text, read_files) = take_files(body, READ_FILES);
        Self { text: text.to_owned(), read_files, modified_files }
    }

    pub fn message(&self) -> Option<String> {
        self.with_files().map(|text| format!("{OPENS}{text}{CLOSES}"))
    }

    pub fn with_files(&self) -> Option<String> {
        let mut text = self.without_files().to_owned();

        for (tag, files) in [(READ_FILES, &self.read_files), (MODIFIED_FILES, &self.modified_files)] {
            let files: Vec<_> = files.iter().map(String::as_str).filter(|path| Self::lists(path)).collect();
            if !files.is_empty() {
                text += &format!("\n\n<{tag}>\n{}\n</{tag}>", files.join("\n"));
            }
        }

        (!text.is_empty()).then_some(text)
    }

    pub fn without_files(&self) -> &str {
        let mut text = self.text.as_str();

        loop {
            let end = text.trim_end();
            let start = [READ_FILES, MODIFIED_FILES]
                .into_iter()
                .find_map(|tag| end.strip_suffix(&format!("</{tag}>"))?.rfind(&format!("<{tag}>")));

            match start {
                Some(start) => text = end[..start].trim_end(),
                None => return text,
            }
        }
    }

    pub fn lists(path: &str) -> bool {
        !path.is_empty() && !path.contains('\n')
    }
}

fn take_files<'t>(body: &'t str, tag: &str) -> (&'t str, Vec<String>) {
    let listed = body.strip_suffix(&format!("\n</{tag}>"));

    match listed.and_then(|listed| listed.rsplit_once(&format!("\n\n<{tag}>\n"))) {
        Some((rest, files)) => (rest, files.split('\n').map(str::to_owned).collect()),
        None => (body, Vec::new()),
    }
}
