pub fn split_message(text: &str, limit: usize) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text.trim();

    while !rest.is_empty() {
        let mut units = 0;
        let overflow = rest.char_indices().find(|(_, character)| {
            units += character.len_utf16();
            units > limit
        });
        let cut = overflow.map_or(rest.len(), |(end, _)| {
            let head = &rest[..end];
            head.rfind('\n').or_else(|| head.rfind(' ')).filter(|cut| *cut > 0).unwrap_or(end)
        });

        parts.push(rest[..cut].trim_end());
        rest = rest[cut..].trim_start();
    }

    parts
}
