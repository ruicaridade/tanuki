use std::collections::HashMap;

use serde_json::{Value, json};
use tanuki_provider::ModelChoice;

const DELEGATING: &str = "ultra";

#[derive(Clone, Debug)]
pub struct Catalogue {
    pub written: String,
    pub choices: Vec<ModelChoice>,
    windows: HashMap<String, u32>,
}

impl Catalogue {
    pub fn read(listing: &[u8]) -> Option<Self> {
        let mut catalogue: Value = serde_json::from_slice(listing).ok()?;
        let mut choices = Vec::new();
        let mut windows = HashMap::new();

        for model in catalogue["models"].as_array_mut()? {
            leave_out_own_tools(model);

            let Some(id) = model["slug"].as_str() else {
                continue;
            };
            if let Some(window) = usable_window(model) {
                windows.insert(id.to_owned(), window);
            }
            if model["visibility"] == "list" {
                let choice = ModelChoice {
                    name: model["display_name"].as_str().unwrap_or(id).to_owned(),
                    summary: model["description"].as_str().unwrap_or_default().to_owned(),
                    ..id.into()
                };
                let levels = model["supported_reasoning_levels"].as_array().into_iter().flatten();
                let levels =
                    levels.filter_map(|level| level["effort"].as_str()).filter(|level| *level != DELEGATING);
                choices.push(choice.with_thinking(levels, model["default_reasoning_level"].as_str()));
            }
        }

        Some(Self { written: catalogue.to_string(), choices, windows })
    }

    pub fn window(&self, model: &str) -> Option<u32> {
        self.windows.get(model).copied()
    }
}

fn leave_out_own_tools(model: &mut Value) {
    model["tool_mode"] = "direct".into();
    model["multi_agent_version"] = Value::Null;
    model["experimental_supported_tools"] = json!([]);
    model["apply_patch_tool_type"] = Value::Null;
    model["supports_search_tool"] = false.into();
}

fn usable_window(model: &Value) -> Option<u32> {
    let window = model["context_window"].as_u64()?;
    let percent = model["effective_context_window_percent"].as_u64().unwrap_or(100).min(100);

    u32::try_from(window * percent / 100).ok()
}
