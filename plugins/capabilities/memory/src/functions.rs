use std::borrow::Cow;
use std::collections::HashSet;

use memchr::memmem;
use rusqlite::functions::{Context, FunctionFlags};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Error, Result, ffi};

pub fn replace_quadratic(connection: &Connection) -> Result<()> {
    let flags =
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS;
    let longest = connection.limit(Limit::SQLITE_LIMIT_LENGTH)? as usize;

    connection.create_scalar_function("instr", 2, flags, position)?;
    connection.create_scalar_function("replace", 3, flags, move |context| replaced(context, longest))?;
    connection.create_scalar_function("trim", 2, flags, |context| trimmed(context, true, true))?;
    connection.create_scalar_function("ltrim", 2, flags, |context| trimmed(context, true, false))?;
    connection.create_scalar_function("rtrim", 2, flags, |context| trimmed(context, false, true))
}

fn position(context: &Context<'_>) -> Result<Option<i64>> {
    let (Some(text), Some(wanted)) = (text(context, 0), text(context, 1)) else {
        return Ok(None);
    };

    Ok(Some(match memmem::find(text.as_bytes(), wanted.as_bytes()) {
        Some(start) => text[..start].chars().count() as i64 + 1,
        None => 0,
    }))
}

fn replaced(context: &Context<'_>, longest: usize) -> Result<Option<String>> {
    let (Some(text), Some(old), Some(new)) = (text(context, 0), text(context, 1), text(context, 2)) else {
        return Ok(None);
    };

    if old.is_empty() {
        return Ok(Some(text.into_owned()));
    }

    let mut output = String::new();
    let mut copied = 0;

    for start in memmem::find_iter(text.as_bytes(), old.as_bytes()) {
        output.push_str(&text[copied..start]);
        output.push_str(&new);
        copied = start + old.len();

        if output.len() > longest {
            return Err(Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_TOOBIG), None));
        }
    }

    output.push_str(&text[copied..]);
    Ok(Some(output))
}

fn trimmed(context: &Context<'_>, start: bool, end: bool) -> Result<Option<String>> {
    let (Some(text), Some(unwanted)) = (text(context, 0), text(context, 1)) else {
        return Ok(None);
    };
    let unwanted: HashSet<char> = unwanted.chars().collect();
    let mut kept = text.as_ref();

    if start {
        kept = kept.trim_start_matches(|letter| unwanted.contains(&letter));
    }
    if end {
        kept = kept.trim_end_matches(|letter| unwanted.contains(&letter));
    }

    Ok(Some(kept.to_owned()))
}

fn text<'a>(context: &'a Context<'_>, argument: usize) -> Option<Cow<'a, str>> {
    match context.get_raw(argument) {
        ValueRef::Null => None,
        ValueRef::Integer(number) => Some(number.to_string().into()),
        ValueRef::Real(number) => Some(format!("{number:?}").into()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => Some(String::from_utf8_lossy(bytes)),
    }
}
