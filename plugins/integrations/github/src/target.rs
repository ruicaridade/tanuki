use crate::schema::RepositoryName;

pub struct IssueReference<'a> {
    pub owner: &'a str,
    pub repository: RepositoryName,
    pub number: u64,
}

impl<'a> IssueReference<'a> {
    pub fn parse(target: &'a str, web_url: &str) -> Option<Self> {
        let path = target.strip_prefix(web_url).and_then(|path| path.strip_prefix('/'));
        let (owner, repository, number) = match path {
            Some(path) => Self::from_link(path)?,
            None => Self::from_shorthand(target)?,
        };

        if owner.is_empty() || !number.starts_with(|digit| matches!(digit, '1'..='9')) {
            return None;
        }

        Some(Self { owner, repository: repository.parse().ok()?, number: number.parse().ok()? })
    }

    fn from_link(path: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
        let path = path.split(['?', '#']).next()?;
        let path = path.strip_suffix('/').unwrap_or(path);

        match path.split('/').collect::<Vec<_>>()[..] {
            [owner, repository, "issues" | "pull", number] => Some((owner, repository, number)),
            _ => None,
        }
    }

    fn from_shorthand(target: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
        let (path, number) = target.split_once('#')?;
        let (owner, repository) = path.split_once('/')?;
        (!repository.contains('/')).then_some((owner, repository, number))
    }
}
