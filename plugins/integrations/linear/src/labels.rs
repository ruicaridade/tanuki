use crate::client::Answer;
use crate::errors::LinearError;
use crate::wire::{Label, Team};

pub fn closest(team: &Team, labels: &[Label], name: &str) -> Answer<String> {
    let lineage = team.lineage();
    let distance = |label: &Label| match &label.team {
        Some(owner) => lineage.iter().position(|id| *id == owner.id),
        None => Some(lineage.len()),
    };
    let ranked: Vec<_> = labels
        .iter()
        .filter_map(|label| {
            let grouped = label.parent.is_some() && label.qualified_name() == name;
            let rank = (!grouped, distance(label)?);
            (grouped || label.name == name).then_some((rank, label))
        })
        .collect();
    let best = ranked.iter().map(|(rank, _)| *rank).min();
    let found: Vec<_> =
        ranked.iter().filter(|(rank, _)| Some(*rank) == best).map(|(_, label)| label).collect();

    match found[..] {
        [] => Err(LinearError::not_found(format!("label in team {}", team.key), name)),
        [label] => Ok(label.id.clone()),
        _ => {
            let mut choices: Vec<_> = found.iter().map(|label| label.qualified_name()).collect();
            choices.sort();
            Err(LinearError::AmbiguousLabel { name: name.to_owned(), choices })
        }
    }
}
