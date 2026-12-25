use serde_json::{Value, json};
use tanuki_protocol::BrowserInput;

const ALT: u8 = 1;
const CONTROL: u8 = 2;
const SHIFT: u8 = 8;

pub struct Key {
    name: String,
    code: String,
    number: u32,
    text: Option<String>,
    modifiers: u8,
}

impl Key {
    pub fn parse(wanted: &str) -> Option<Self> {
        let mut parts: Vec<_> = wanted.split('+').collect();
        let name = parts.pop().filter(|name| !name.is_empty())?;
        let mut modifiers = 0;

        for part in parts {
            modifiers |= match part.to_ascii_lowercase().as_str() {
                "control" | "ctrl" => CONTROL,
                "alt" => ALT,
                "shift" => SHIFT,
                _ => return None,
            };
        }

        Self::named(name, modifiers)
    }

    pub fn pressed(input: &BrowserInput) -> Option<Self> {
        let BrowserInput::Key { key, control, alt, shift } = input else { return None };
        let held = [(*control, CONTROL), (*alt, ALT), (*shift, SHIFT)];
        let modifiers = held.iter().filter(|(held, _)| *held).map(|(_, bit)| bit).sum();
        Self::named(key, modifiers)
    }

    pub fn letter(letter: char) -> Self {
        let upper = letter.to_ascii_uppercase();
        let (code, number) = match upper {
            '\n' => return Self::special("Enter", 13, Some("\r"), 0),
            '\t' => return Self::special("Tab", 9, None, 0),
            'A'..='Z' => (format!("Key{upper}"), upper as u32),
            '0'..='9' => (format!("Digit{upper}"), upper as u32),
            ' ' => ("Space".to_owned(), 32),
            _ => (String::new(), 0),
        };

        Self {
            name: letter.to_string(),
            code,
            number,
            text: Some(letter.to_string()),
            modifiers: if letter.is_uppercase() { SHIFT } else { 0 },
        }
    }

    fn named(name: &str, modifiers: u8) -> Option<Self> {
        let mut letters = name.chars();

        if let (Some(letter), None) = (letters.next(), letters.next()) {
            let key = Self::letter(letter);
            let text = key.text.filter(|_| modifiers & (CONTROL | ALT) == 0);
            return Some(Self { text, modifiers: key.modifiers | modifiers, ..key });
        }

        let (number, text) = match name {
            "Enter" => (13, Some("\r")),
            "Tab" => (9, None),
            "Backspace" => (8, None),
            "Delete" => (46, None),
            "Escape" => (27, None),
            "Space" => (32, Some(" ")),
            "ArrowLeft" => (37, None),
            "ArrowUp" => (38, None),
            "ArrowRight" => (39, None),
            "ArrowDown" => (40, None),
            "Home" => (36, None),
            "End" => (35, None),
            "PageUp" => (33, None),
            "PageDown" => (34, None),
            _ => return None,
        };
        Some(Self::special(name, number, text, modifiers))
    }

    fn special(name: &str, number: u32, text: Option<&str>, modifiers: u8) -> Self {
        Self {
            name: if name == "Space" { " ".to_owned() } else { name.to_owned() },
            code: name.to_owned(),
            number,
            text: text.map(str::to_owned),
            modifiers,
        }
    }

    pub fn events(&self) -> [Value; 2] {
        let event = |kind: &str| {
            json!({
                "type": kind,
                "key": self.name,
                "code": self.code,
                "windowsVirtualKeyCode": self.number,
                "modifiers": self.modifiers,
            })
        };

        let mut down = event(if self.text.is_some() { "keyDown" } else { "rawKeyDown" });
        if let Some(text) = &self.text {
            down["text"] = text.as_str().into();
        }
        [down, event("keyUp")]
    }
}
