use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::errors::FormatError;

const DEPTH_LIMIT: usize = 256;
const ATTRIBUTE_LIMIT: usize = 256;
const SCOPE_LIMIT: usize = 256;
const DECLARATION_LIMIT: usize = 100_000;

pub fn check_shape(name: &str, source: &str) -> Result<(), FormatError> {
    let mut reader = Reader::from_str(source);
    let mut scopes = vec![0];
    let mut declarations = 0;

    loop {
        let event = reader.read_event()?;

        if let Event::Start(tag) | Event::Empty(tag) = &event {
            let declared = count_declarations(name, tag)?;
            let scope = scopes.last().map_or(declared, |outer| outer + declared);
            declarations += declared;

            if scope > SCOPE_LIMIT || declarations > DECLARATION_LIMIT {
                return Err(FormatError::new(format!("{name} declares too many namespaces")));
            }

            scopes.push(scope);
        }

        if scopes.len() > DEPTH_LIMIT {
            return Err(FormatError::new(format!("{name} nests its content too deeply")));
        }

        match event {
            Event::Empty(_) | Event::End(_) => {
                scopes.pop();
            }
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

fn count_declarations(name: &str, tag: &BytesStart) -> Result<usize, FormatError> {
    let mut attributes = tag.attributes();
    let mut declared = 0;

    for (index, attribute) in attributes.with_checks(false).enumerate() {
        if index == ATTRIBUTE_LIMIT {
            return Err(FormatError::new(format!("{name} has an element with too many attributes")));
        }

        declared += usize::from(attribute?.key.as_namespace_binding().is_some());
    }

    Ok(declared)
}
