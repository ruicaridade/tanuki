use tanuki::prelude::*;
use tanuki::regex::{Captures, Regex};
use tanuki::schema::permission::PermissionGroup;

use crate::hosted::manifest::{GroupManifest, OpenPermission};

struct Rule {
    pattern: Regex,
    except: Option<Regex>,
    declared: OpenPermission,
}

pub struct OpenPermissions(Vec<Rule>);

impl OpenPermissions {
    pub fn new(declared: &[OpenPermission]) -> Result<Self, String> {
        let whole =
            |pattern: &str| Regex::new(&format!("^(?:{pattern})$")).map_err(|error| error.to_string());
        let rules = declared.iter().map(|declared| {
            Ok(Rule {
                pattern: whole(&declared.pattern)?,
                except: declared.except.as_deref().map(whole).transpose()?,
                declared: declared.clone(),
            })
        });
        rules.collect::<Result<_, String>>().map(Self)
    }

    pub fn find(&self, name: &str) -> Option<ToolPermission> {
        let excluded = |rule: &Rule| rule.except.as_ref().is_some_and(|except| except.is_match(name));
        let mut fitting = self.0.iter().filter(|rule| !excluded(rule));
        let (rule, found) = fitting.find_map(|rule| Some((rule, rule.pattern.captures(name)?)))?;
        let OpenPermission { description, external_write, read_only, group, .. } = &rule.declared;
        let permission = ToolPermission {
            name: name.parse().ok()?,
            external_write: *external_write && !read_only,
            read_only: *read_only,
            ..ToolPermission::new(name, fill(&rule.pattern, &found, description))
        };

        match group {
            Some(GroupManifest { name, at_most }) => {
                let name = fill(&rule.pattern, &found, name).parse().ok()?;
                Some(ToolPermission {
                    group: Some(PermissionGroup { name, at_most: *at_most }),
                    ..permission
                })
            }
            None => Some(permission),
        }
    }
}

fn fill(pattern: &Regex, found: &Captures<'_>, text: &str) -> String {
    pattern.capture_names().flatten().fold(text.to_owned(), |text, name| {
        let value = found.name(name).map(|value| value.as_str()).unwrap_or_default();
        text.replace(&format!("{{{name}}}"), value)
    })
}
