use std::path::{Component, Path, PathBuf};
use std::{fs, path};

const MOST_LINKS: usize = 40;
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

#[derive(Clone)]
pub struct Home(pub PathBuf);

impl Home {
    pub fn join(&self, path: &str) -> PathBuf {
        let path = Path::new(path);
        self.0.join(path.strip_prefix("~").unwrap_or(path))
    }

    pub fn resolve(&self, path: &str) -> PathBuf {
        real_path(&self.join(path))
    }
}

pub fn is_image(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension
        .is_some_and(|extension| IMAGE_EXTENSIONS.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

pub fn readable(path: &Path) -> PathBuf {
    if path.starts_with("~") { Path::new(".").join(path) } else { path.to_path_buf() }
}

pub fn real_path(path: &Path) -> PathBuf {
    let path = path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut next = path.clone();

    for _ in 0..=MOST_LINKS {
        match follow(&next) {
            Ok(real) => return real,
            Err(link) => next = link,
        }
    }

    path
}

fn follow(path: &Path) -> Result<PathBuf, PathBuf> {
    let start = path
        .ancestors()
        .find_map(|ancestor| Some((fs::canonicalize(ancestor).ok()?, path.strip_prefix(ancestor).ok()?)));
    let (mut real, rest) = start.unwrap_or((PathBuf::new(), path));
    let mut rest = rest.components();

    while let Some(component) = rest.next() {
        match component {
            Component::ParentDir => {
                real.pop();
            }
            Component::CurDir => {}
            other => {
                real.push(other);

                if let Ok(link) = fs::read_link(&real) {
                    real.pop();
                    return Err(real.join(link).join(rest.as_path()));
                }
            }
        }
    }

    Ok(real)
}
