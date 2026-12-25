use tanuki::prelude::*;
use tanuki::protocol::ComputerIsolation;
use tanuki::{protocol, stored_by_name};

#[schema]
pub enum IsolationLevel {
    Container,
    Gvisor,
    Kata,
    Nitro,
}

stored_by_name!(IsolationLevel);

impl IsolationLevel {
    pub const fn satisfies(self, wanted: ComputerIsolation) -> bool {
        match wanted {
            ComputerIsolation::Any => true,
            ComputerIsolation::Sandbox => !matches!(self, Self::Container),
            ComputerIsolation::Vm => matches!(self, Self::Kata | Self::Nitro),
        }
    }

    pub const fn describe(self) -> &'static str {
        match self {
            Self::Container => "a hardened container that shares the host's kernel",
            Self::Gvisor => "a gVisor sandbox",
            Self::Kata => "a Kata virtual machine",
            Self::Nitro => "a Nitro virtual machine",
        }
    }

    const fn known_classes(self) -> &'static [&'static str] {
        match self {
            Self::Container => &[],
            Self::Gvisor => &["gvisor", "runsc"],
            Self::Kata => &["kata", "kata-qemu", "kata-clh", "kata-fc", "kata-containers"],
            Self::Nitro => &["isolated-sandbox"],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub level: IsolationLevel,
    pub class: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preference(Vec<Choice>);

impl Default for Preference {
    fn default() -> Self {
        let levels =
            [IsolationLevel::Nitro, IsolationLevel::Kata, IsolationLevel::Gvisor, IsolationLevel::Container];
        Self(levels.map(|level| Choice { level, class: None }).into())
    }
}

impl Preference {
    pub fn parse(text: &str) -> Option<Self> {
        let choices = text.split(',').map(str::trim).map(|entry| {
            let (level, class) = match entry.split_once('=') {
                Some((level, class)) => (level.trim(), Some(class.trim().to_owned())),
                None => (entry, None),
            };
            let level = level.parse().ok()?;
            let named = class.is_some();
            (class.as_deref() != Some("") && !(named && level == IsolationLevel::Container))
                .then_some(Choice { level, class })
        });

        choices.collect::<Option<Vec<_>>>().map(Self)
    }

    pub fn available(&self, classes: &[String]) -> Vec<Choice> {
        self.0.iter().filter_map(|choice| choice.resolve(classes)).collect()
    }

    pub fn needs_classes(&self) -> bool {
        self.0.iter().any(|choice| choice.level != IsolationLevel::Container)
    }
}

impl Choice {
    fn resolve(&self, classes: &[String]) -> Option<Self> {
        if self.level == IsolationLevel::Container {
            return Some(self.clone());
        }

        let present = |class: &str| classes.iter().any(|one| one == class);
        let class = match &self.class {
            Some(class) => present(class).then(|| class.clone()),
            None => self.level.known_classes().iter().find(|class| present(class)).map(ToString::to_string),
        };

        class.map(|class| Self { level: self.level, class: Some(class) })
    }
}

pub fn choose(available: &[Choice], wanted: protocol::ComputerIsolation) -> Option<&Choice> {
    available.iter().find(|choice| choice.level.satisfies(wanted))
}

pub fn refusal(available: &[Choice], wanted: ComputerIsolation) -> String {
    let needed = match wanted {
        ComputerIsolation::Vm => "a virtual machine",
        ComputerIsolation::Sandbox => "a sandbox",
        ComputerIsolation::Any => "a computer",
    };
    let offered = available.first().map_or("no computers at all", |choice| choice.level.describe());

    format!(
        "I may only work in {needed}, but this deployment offers {offered}. An admin can add a stronger \
         runtime, or my owner can lower the isolation in my profile"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_first_level_the_cluster_offers_wins() {
        let preference = Preference::default();
        let strongest = |names: &[&str], wanted| {
            choose(&preference.available(&classes(names)), wanted).map(|choice| choice.level)
        };

        assert_eq!(strongest(&[], ComputerIsolation::Any), Some(IsolationLevel::Container));
        assert_eq!(strongest(&["runsc"], ComputerIsolation::Any), Some(IsolationLevel::Gvisor));
        assert_eq!(strongest(&["runsc", "kata-qemu"], ComputerIsolation::Any), Some(IsolationLevel::Kata));
        assert_eq!(strongest(&["isolated-sandbox"], ComputerIsolation::Vm), Some(IsolationLevel::Nitro));
        assert_eq!(strongest(&["runsc"], ComputerIsolation::Vm), None);
        assert_eq!(strongest(&[], ComputerIsolation::Sandbox), None);
    }

    #[test]
    fn a_named_class_replaces_the_known_ones() {
        let preference = Preference::parse("kata=my-vm, container").unwrap();

        let known = preference.available(&classes(&["kata"]));
        assert_eq!(known, [Choice { level: IsolationLevel::Container, class: None }]);
        let named = preference.available(&classes(&["my-vm"]));
        assert_eq!(named[0].class.as_deref(), Some("my-vm"));
        assert!(Preference::parse("docker").is_none());
    }
}
