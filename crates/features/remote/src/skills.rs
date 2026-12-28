use std::collections::{BTreeMap, HashSet};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use tanuki::prelude::*;
use tanuki::skills::{SKILL_FILE, SkillLibrary};

use crate::errors::DispatchError;

const BUNDLE_LIMIT: usize = 16 * 1024 * 1024;

pub fn bundle(libraries: &[SkillLibrary]) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    let mut taken = HashSet::new();
    let mut size = 0;

    for library in libraries {
        let offered: HashSet<&str> = library
            .files
            .keys()
            .filter_map(|path| path.split_once('/').filter(|(_, file)| *file == SKILL_FILE))
            .map(|(skill, _)| skill)
            .filter(|skill| !taken.contains(skill))
            .collect();
        let included = library
            .files
            .iter()
            .filter(|(path, _)| path.split_once('/').is_some_and(|(skill, _)| offered.contains(skill)));

        for (path, content) in included {
            size += content.len();

            if size > BUNDLE_LIMIT {
                return Err(DispatchError::Refused("Skill bundle exceeds the runtime limit").into());
            }

            files.insert(path.clone(), BASE64_STANDARD.encode(content));
        }

        taken.extend(offered);
    }

    Ok(files)
}
