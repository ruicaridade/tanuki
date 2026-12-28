use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tanuki_protocol::{
    EDIT_TOOL, EditArguments, FileToolReply, LIST_TOOL, ListArguments, MOST_IMAGE_BYTES, MOST_LINES,
    MOST_MATCHED_FILES, MOST_MATCHES, MOST_OUTPUT_BYTES, MOST_TEXT_BYTES, READ_TOOL, ReadArguments,
    SEARCH_TOOL, SearchArguments, WRITE_TOOL, WriteArguments,
};
use tanuki_provider::{ToolAnnotations, ToolCall, ToolContent, ToolDefinition};

use super::tool::{Tool, ToolError, define};
use crate::computer::{Computer, ComputerError};

const KIBIBYTE: usize = 1024;
const MEBIBYTE: u64 = 1024 * 1024;

struct FileTool {
    definition: ToolDefinition,
    computer: Arc<Computer>,
}

pub fn file_tools(computer: &Arc<Computer>, has: impl Fn(&str) -> bool) -> Vec<Arc<dyn Tool>> {
    let mut definitions = Vec::new();
    if has(READ_TOOL) {
        definitions.extend([read(), list(), search()]);
    }
    if has(WRITE_TOOL) {
        definitions.push(write());
    }
    if has(EDIT_TOOL) {
        definitions.push(edit());
    }

    let tool = |definition| Arc::new(FileTool { definition, computer: computer.clone() }) as _;
    definitions.into_iter().map(tool).collect()
}

pub fn explain(error: ComputerError) -> ToolError {
    ToolError::Told(error.to_string())
}

#[async_trait]
impl Tool for FileTool {
    fn definition(&self) -> ToolDefinition {
        self.definition.clone()
    }

    async fn call(&self, call: &ToolCall) -> Result<Vec<ToolContent>, ToolError> {
        let repeatable = self.definition.annotations.read_only_hint == Some(true);
        let arguments = Value::Object(call.arguments.clone());

        match self.computer.call_tool(&self.definition.name, arguments, repeatable).await.map_err(explain)? {
            FileToolReply::Success(content) => Ok(content),
            FileToolReply::Error(error) => Err(ToolError::Reported(error.model_output)),
        }
    }
}

fn read() -> ToolDefinition {
    let (text, image) = (MOST_TEXT_BYTES / MEBIBYTE, MOST_IMAGE_BYTES / KIBIBYTE as u64);
    let output = MOST_OUTPUT_BYTES / KIBIBYTE;
    let description = format!(
        "Read a text file (up to {text} MB) or a PNG, JPEG, GIF, or WebP image (up to {image} KB). Returns at \
         most {MOST_LINES} lines or {output} KB; use `offset` (from 1) and `limit` for a range, and `rg -n` in \
         `shell` to locate lines. Prefer `read` over `cat`, `head`, or `sed`, and batch independent `read` \
         calls in one turn."
    );

    reading(define::<ReadArguments>(READ_TOOL, &description))
}

fn list() -> ToolDefinition {
    let output = MOST_OUTPUT_BYTES / KIBIBYTE;
    let description = format!(
        "List the files under a directory, sorted, one path per line below it. Skips files ignored by git, \
         target directories and, unless hidden is set or the glob names one, hidden files. With depth, \
         directories below that depth are listed once as `dir/`. At most {MOST_LINES} lines or {output} KB. \
         Use it to see what files a directory holds, not `ls` or `find` in `shell`."
    );

    reading(define::<ListArguments>(LIST_TOOL, &description))
}

fn search() -> ToolDefinition {
    let description = format!(
        "Search file contents with a regular expression (Rust regex syntax). Skips files ignored by git, \
         target directories and, unless hidden is set or the glob names one, hidden files. Returns \
         `path:line: text`, at most {MOST_MATCHES} matches; with files, only the paths of the files with a \
         match, one per line, at most {MOST_MATCHED_FILES}, and with files and an empty pattern every file. \
         Each path is one `read` takes: relative to the current directory when path is relative or not given, \
         absolute when path is absolute or starts with `~`. Use it to find code, not `grep` or `rg` in \
         `shell`, and with files and an empty pattern to list files, not `ls` or `find`."
    );

    reading(define::<SearchArguments>(SEARCH_TOOL, &description))
}

fn write() -> ToolDefinition {
    let description = "Write a file with the given content, creating parent directories. An existing file is \
                       replaced only if you read it and it has not changed since. Use it for new files and \
                       complete rewrites only; change part of a file with `edit`.";

    changing(define::<WriteArguments>(WRITE_TOOL, description), true)
}

fn edit() -> ToolDefinition {
    let description = "Replace text in one file. Copy each `old_text` exactly from `read` with enough \
                       surrounding lines to match one place, or set `replace_all` to replace every exact \
                       match. Batch all edits to one file in one call; all apply or none. The result shows \
                       the changed lines with context, so do not re-read the file after.";

    changing(define::<EditArguments>(EDIT_TOOL, description), false)
}

fn reading(definition: ToolDefinition) -> ToolDefinition {
    let annotations = ToolAnnotations {
        read_only_hint: Some(true),
        open_world_hint: Some(false),
        ..ToolAnnotations::default()
    };
    ToolDefinition { annotations, ..definition }
}

fn changing(definition: ToolDefinition, is_idempotent: bool) -> ToolDefinition {
    let annotations = ToolAnnotations {
        destructive_hint: Some(true),
        idempotent_hint: Some(is_idempotent),
        open_world_hint: Some(false),
        ..ToolAnnotations::default()
    };
    ToolDefinition { annotations, ..definition }
}
