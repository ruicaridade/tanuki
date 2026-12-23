use crate::documents::marks::{join_changes, number};
use crate::google::documents::{
    Dimension, OptionalColour, SuggestedBullet, SuggestedParagraphStyle, SuggestedTableCellStyle,
    SuggestedTextStyle,
};

pub fn describe_text(change: &SuggestedTextStyle) -> String {
    let style = &change.text_style;
    let state = &change.text_style_suggestion_state;
    let flags = [
        ("bold", state.bold_suggested, style.bold),
        ("italic", state.italic_suggested, style.italic),
        ("underlined", state.underline_suggested, style.underline),
        ("struck through", state.strikethrough_suggested, style.strikethrough),
        ("small caps", state.small_caps_suggested, style.small_caps),
    ];
    let mut parts: Vec<String> = flags
        .into_iter()
        .filter(|(_, suggested, _)| *suggested)
        .map(|(name, _, on)| if on { name.to_owned() } else { format!("not {name}") })
        .collect();

    if state.font_size_suggested {
        parts.push(format!("size {}", describe_dimension(&style.font_size)));
    }

    if state.weighted_font_family_suggested {
        let family = &style.weighted_font_family.font_family;
        parts.push(family.as_ref().map_or_else(|| "font".to_owned(), |family| format!("font {family}")));
    }

    if state.baseline_offset_suggested {
        let offset = style.baseline_offset.as_deref().unwrap_or("NONE").to_lowercase();
        parts.push(offset.replace("none", "normal position"));
    }

    if state.link_suggested {
        let url = &style.link.url;
        parts.push(url.as_ref().map_or_else(|| "no link".to_owned(), |url| format!("link {url}")));
    }

    if state.foreground_color_suggested {
        parts.push(format!("text colour {}", describe_colour(&style.foreground_color)));
    }

    if state.background_color_suggested {
        parts.push(format!("highlight {}", describe_colour(&style.background_color)));
    }

    join_changes(parts, "formatting")
}

pub fn describe_paragraph(change: &SuggestedParagraphStyle) -> String {
    let style = &change.paragraph_style;
    let state = &change.paragraph_style_suggestion_state;
    let mut parts = Vec::new();

    if state.named_style_type_suggested {
        let name = style.named_style_type.as_deref().unwrap_or("NORMAL_TEXT");
        parts.push(format!("style {}", name.to_lowercase()));
    }

    if state.alignment_suggested {
        let alignment = style.alignment.as_deref().unwrap_or("START");
        parts.push(format!("alignment {}", alignment.to_lowercase()));
    }

    if state.line_spacing_suggested {
        let spacing =
            style.line_spacing.map_or_else(|| "default".to_owned(), |it| format!("{}%", number(it)));
        parts.push(format!("line spacing {spacing}"));
    }

    let dimensions = [
        ("indent start", state.indent_start_suggested, &style.indent_start),
        ("indent end", state.indent_end_suggested, &style.indent_end),
        ("first line indent", state.indent_first_line_suggested, &style.indent_first_line),
        ("space above", state.space_above_suggested, &style.space_above),
        ("space below", state.space_below_suggested, &style.space_below),
    ];
    let measured = dimensions.into_iter().filter(|(_, suggested, _)| *suggested);
    parts.extend(measured.map(|(name, _, value)| format!("{name} {}", describe_dimension(value))));

    let flags = [
        ("text direction", state.direction_suggested),
        ("keep lines together", state.keep_lines_together_suggested),
        ("keep with next", state.keep_with_next_suggested),
        ("borders", state.borders.any()),
    ];
    let changed = flags.into_iter().filter(|(_, suggested)| *suggested);
    parts.extend(changed.map(|(name, _)| format!("{name} changed")));

    if state.shading_suggestion_state.background_color_suggested {
        parts.push(format!("shading {}", describe_colour(&style.shading.background_color)));
    }

    join_changes(parts, "paragraph layout")
}

pub fn describe_bullet(change: &SuggestedBullet) -> String {
    match &change.bullet {
        Some(bullet) => format!("list item at level {}", bullet.nesting_level + 1),
        None => "list item removed".to_owned(),
    }
}

pub fn describe_cell(change: &SuggestedTableCellStyle) -> String {
    let style = &change.table_cell_style;
    let state = &change.table_cell_style_suggestion_state;
    let mut parts = Vec::new();

    if state.background_color_suggested {
        parts.push(format!("cell shading {}", describe_colour(&style.background_color)));
    }

    if state.content_alignment_suggested {
        let alignment = style.content_alignment.as_deref().unwrap_or("TOP");
        parts.push(format!("cell alignment {}", alignment.to_lowercase()));
    }

    if state.borders.any() {
        parts.push("cell borders changed".to_owned());
    }

    if state.padding.any() {
        parts.push("cell padding changed".to_owned());
    }

    join_changes(parts, "cell style")
}

fn describe_dimension(dimension: &Dimension) -> String {
    match dimension.magnitude {
        Some(magnitude) => format!("{}{}", number(magnitude), dimension.unit.to_lowercase()),
        None => "default".to_owned(),
    }
}

fn describe_colour(colour: &OptionalColour) -> String {
    let Some(rgb) = &colour.color.rgb_color else {
        return "none".to_owned();
    };

    let [red, green, blue] =
        [rgb.red, rgb.green, rgb.blue].map(|channel| (channel * 255.0).round_ties_even() as u8);
    format!("#{red:02x}{green:02x}{blue:02x}")
}
