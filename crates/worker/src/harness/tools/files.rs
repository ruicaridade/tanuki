use std::sync::Arc;

use rig_agent::tool::ToolSet;
use rig_core::tool::{DynamicTool, ToolExecutionError, ToolResult};
use rig_tools::workspace::{Local, Root};
use rig_tools::{Edit, List, Read, Search, Seen, Write};
use tanuki_protocol::COMPUTER_HOME;

use crate::computer::{Computer, ComputerError};

const REPEATABLE: [&str; 3] = ["read", "list", "search"];

pub fn file_tools(computer: &Arc<Computer>, has: impl Fn(&str) -> bool) -> ToolSet {
    let root = Root { workspace: Arc::new(Local), base: Some(COMPUTER_HOME.into()), confine: false };
    let seen = Seen::default();
    let mut described = ToolSet::default();

    if has("read") {
        described.add_tool(Read { root: root.clone(), seen: seen.clone() });
        described.add_tool(List { root: root.clone() });
        described.add_tool(Search { root: root.clone() });
    }
    if has("write") {
        described.add_tool(Write { root: root.clone(), seen: seen.clone() });
    }
    if has("edit") {
        described.add_tool(Edit { root, seen });
    }

    let mut tools = ToolSet::default();
    for definition in described.tool_definitions() {
        let (computer, name) = (computer.clone(), definition.name.clone());
        let forward = move |arguments| {
            let (computer, name) = (computer.clone(), name.clone());

            Box::pin(async move {
                let name = name.as_str();
                let result: ToolResult =
                    computer.call_tool(name, arguments, REPEATABLE.contains(&name)).await.map_err(explain)?;
                result.into_result()
            }) as _
        };

        let tool = DynamicTool::new(
            definition.name.clone(),
            definition.description.clone(),
            definition.parameters.clone(),
            forward,
        );
        tools.add_dynamic_tool(tool.with_annotations(definition.annotations.clone()));
    }

    tools
}

pub fn explain(error: ComputerError) -> ToolExecutionError {
    ToolExecutionError::other(error.to_string())
}
