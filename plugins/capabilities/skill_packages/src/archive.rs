use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

use bytes::Bytes;
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::schema::skill::SkillName;
use tanuki::schema::text::text;
use tanuki::skills::{FILE_LIMIT, SKILL_FILE, check_path, check_sizes, describe};
use zip::ZipArchive;

use crate::errors::ImportError;

const MANIFESTS: [&str; 2] = [".claude-plugin/plugin.json", ".codex-plugin/plugin.json"];
const SKILLS_FOLDER: &str = "skills";
const MAX_ENTRIES: usize = 10_000;
const MAX_SKILLS: usize = 200;
const MAX_MANIFEST: usize = 128 * 1024;
const MAX_BYTES: usize = 25 * 1024 * 1024;

text!(pub PackageName(1..=128) matching r"^[a-zA-Z0-9_.-]+$");
text!(pub PackageVersion(1..=128) matching r"^[a-zA-Z0-9._+-]+$");

#[derive(Deserialize)]
struct Manifest {
    name: PackageName,
    version: Option<PackageVersion>,
    #[serde(default)]
    skills: SkillFolders,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SkillFolders {
    One(String),
    Many(Vec<String>),
}

impl Default for SkillFolders {
    fn default() -> Self {
        Self::Many(Vec::new())
    }
}

pub struct ImportedSkill {
    pub name: SkillName,
    pub description: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

pub struct ImportedPackage {
    pub name: String,
    pub version: Option<String>,
    pub skills: Vec<ImportedSkill>,
    pub skipped: usize,
}

pub async fn read_package(content: Bytes, directory: String) -> Result<ImportedPackage, ImportError> {
    let read = tokio::task::spawn_blocking(move || Archive::open(content)?.import(&directory));
    read.await.map_err(unreadable)?
}

#[derive(Clone, Copy)]
struct Entry {
    index: usize,
    is_link: bool,
}

struct Archive {
    zip: ZipArchive<Cursor<Bytes>>,
    entries: BTreeMap<String, Entry>,
    remaining: usize,
}

impl Archive {
    fn open(content: Bytes) -> Result<Self, ImportError> {
        let zip = ZipArchive::new(Cursor::new(content)).map_err(unreadable)?;

        if zip.len() > MAX_ENTRIES {
            return Err(ImportError::Refused("The repository has too many files."));
        }

        let invalid = ImportError::Refused("The repository has an invalid or duplicate file path.");

        if zip.has_duplicate_names() {
            return Err(invalid);
        }

        let mut entries = BTreeMap::new();
        let mut root = None;

        for index in 0..zip.len() {
            let entry = zip.by_index_data(index).map_err(unreadable)?;

            if entry.is_dir() {
                continue;
            }

            let name = entry.name().map_err(unreadable)?;
            let Some((top, path)) = name.split_once('/') else { return Err(invalid) };
            let shares_root = root.get_or_insert_with(|| top.to_owned()) == top;
            let is_plain = path.split('/').all(|part| !matches!(part, "" | "." | ".."));
            let found = Entry { index, is_link: entry.is_symlink() };

            if top.is_empty() || !shares_root || !is_plain || entries.insert(path.to_owned(), found).is_some()
            {
                return Err(invalid);
            }
        }

        Ok(Self { zip, entries, remaining: MAX_BYTES })
    }

    fn import(mut self, directory: &str) -> Result<ImportedPackage, ImportError> {
        let root = self.find_root(directory)?;
        let manifest = self.read_manifest(&root)?;
        let (folders, skipped) = self.find_skills(&manifest, &root)?;
        let mut skills = BTreeMap::new();

        for folder in folders {
            let skill = self.read_skill(&folder, &manifest)?;

            if skills.insert(skill.name.clone(), skill).is_some() {
                return Err(ImportError::Refused("Two skills in this plugin have the same name."));
            }
        }

        Ok(ImportedPackage {
            name: manifest.name.into_inner(),
            version: manifest.version.map(PackageVersion::into_inner),
            skills: skills.into_values().collect(),
            skipped,
        })
    }

    fn find_root(&self, directory: &str) -> Result<String, ImportError> {
        if !directory.is_empty() {
            return Ok(directory.to_owned());
        }

        let mut roots: BTreeSet<_> = self.entries.keys().filter_map(|path| manifest_root(path)).collect();

        match (roots.pop_first(), roots.is_empty()) {
            (Some(root), true) => Ok(root.to_owned()),
            (None | Some(""), _) => Ok(String::new()),
            (Some(_), false) => Err(ImportError::Refused(
                "Several plugins found. Specify the plugin folder within this repository.",
            )),
        }
    }

    fn read_manifest(&mut self, root: &str) -> Result<Manifest, ImportError> {
        for path in MANIFESTS {
            let entry = self.entries.get(&join(root, path)).copied();

            if let Some(entry) = entry.filter(|entry| !entry.is_link)
                && let Some(content) = self.read(entry, MAX_MANIFEST)?
            {
                return serde_json::from_slice(&content).map_err(malformed);
            }
        }

        Err(ImportError::Refused("No Claude Code or Codex plugin manifest found. Check the plugin folder."))
    }

    fn find_skills(&self, manifest: &Manifest, root: &str) -> Result<(BTreeSet<String>, usize), ImportError> {
        let locations = skill_locations(manifest)?;
        let prefix = join(root, "");
        let mut folders = BTreeSet::new();
        let mut skipped = 0;

        for (path, entry) in &self.entries {
            let Some(relative) = path.strip_prefix(&prefix) else { continue };
            let (parent, name) = split(relative);
            let is_listed = locations.contains(parent);

            if entry.is_link {
                skipped += usize::from(is_listed);
            } else if name == SKILL_FILE && (is_listed || locations.contains(split(parent).0)) {
                folders.insert(split(path).0.to_owned());
            }
        }

        if folders.is_empty() || folders.len() > MAX_SKILLS {
            return Err(ImportError::Refused(
                "A package must contain between 1 and 200 skill folders with SKILL.md.",
            ));
        }

        Ok((folders, skipped))
    }

    fn read_skill(&mut self, folder: &str, manifest: &Manifest) -> Result<ImportedSkill, ImportError> {
        let name = match split(folder).1 {
            "" => manifest.name.as_str(),
            name => name,
        };
        let name: SkillName = name.parse().map_err(malformed)?;
        let prefix = join(folder, "");
        let inside = self.entries.iter().filter(|(_, entry)| !entry.is_link).filter_map(|(path, entry)| {
            let path = path.strip_prefix(&prefix)?;
            Some((path.to_owned(), *entry))
        });
        let inside: Vec<_> = inside.collect();
        let mut files = BTreeMap::new();

        for (path, entry) in inside {
            check_path(&path).map_err(malformed)?;
            let limit = if path == SKILL_FILE { MAX_MANIFEST } else { FILE_LIMIT };
            let content = self
                .read(entry, limit.min(self.remaining))?
                .ok_or(ImportError::Refused("The plugin exceeds the skill file size limit."))?;
            self.remaining -= content.len();
            files.insert(path, content);
        }

        let sizes = files.iter().map(|(path, content)| (path.as_str(), content.len())).collect();
        check_sizes(&sizes).map_err(malformed)?;
        let description = describe(&name, &files[SKILL_FILE]).map_err(malformed)?;
        Ok(ImportedSkill { name, description, files })
    }

    fn read(&mut self, entry: Entry, limit: usize) -> Result<Option<Vec<u8>>, ImportError> {
        let file = self.zip.by_index(entry.index).map_err(unreadable)?;

        if file.size() > limit as u64 {
            return Ok(None);
        }

        let mut content = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut content).map_err(unreadable)?;
        Ok((content.len() <= limit).then_some(content))
    }
}

fn manifest_root(path: &str) -> Option<&str> {
    let root = MANIFESTS.iter().find_map(|manifest| path.strip_suffix(manifest))?;
    if root.is_empty() { Some(root) } else { root.strip_suffix('/') }
}

fn skill_locations(manifest: &Manifest) -> Result<BTreeSet<&str>, ImportError> {
    let declared = match &manifest.skills {
        SkillFolders::One(folder) => std::slice::from_ref(folder),
        SkillFolders::Many(folders) => folders,
    };
    let mut locations = BTreeSet::from([SKILLS_FOLDER]);

    for folder in declared {
        if matches!(folder.as_str(), "." | "./") {
            locations.insert("");
            continue;
        }

        let folder = folder.strip_prefix("./").unwrap_or(folder).trim_end_matches('/');
        check_path(folder).map_err(malformed)?;
        locations.insert(folder);
    }

    Ok(locations)
}

fn join(folder: &str, path: &str) -> String {
    if folder.is_empty() { path.to_owned() } else { format!("{folder}/{path}") }
}

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn malformed<E>(_: E) -> ImportError {
    ImportError::Refused(
        "Invalid plugin metadata or skill files. Check the manifest, names and SKILL.md descriptions.",
    )
}

fn unreadable<E>(_: E) -> ImportError {
    ImportError::Refused("Could not read the GitHub archive.")
}
