use tanuki_adapter::protocol::{IsolationLevel, IsolationOffer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    Container,
    Gvisor,
    Kata,
    Nitro,
}

impl Runtime {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "container" => Some(Self::Container),
            "gvisor" => Some(Self::Gvisor),
            "kata" => Some(Self::Kata),
            "nitro" => Some(Self::Nitro),
            _ => None,
        }
    }

    pub const fn offer(self) -> (IsolationLevel, &'static str) {
        match self {
            Self::Container => (IsolationLevel::Container, "Container"),
            Self::Gvisor => (IsolationLevel::Sandbox, "gVisor"),
            Self::Kata => (IsolationLevel::Vm, "Kata"),
            Self::Nitro => (IsolationLevel::Vm, "Nitro"),
        }
    }

    pub const fn check(self) -> Option<&'static str> {
        match self {
            Self::Nitro => Some(include_str!("nitro_check.sh")),
            Self::Container | Self::Gvisor | Self::Kata => None,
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
    pub runtime: Runtime,
    pub class: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preference(Vec<Choice>);

impl Default for Preference {
    fn default() -> Self {
        let runtimes = [Runtime::Nitro, Runtime::Kata, Runtime::Gvisor, Runtime::Container];
        Self(runtimes.map(|runtime| Choice { runtime, class: None }).into())
    }
}

impl Preference {
    pub fn parse(text: &str) -> Option<Self> {
        let choices = text.split(',').map(str::trim).map(|entry| {
            let (runtime, class) = match entry.split_once('=') {
                Some((runtime, class)) => (runtime.trim(), Some(class.trim().to_owned())),
                None => (entry, None),
            };
            let runtime = Runtime::parse(runtime)?;
            let named = class.is_some();
            (class.as_deref() != Some("") && !(named && runtime == Runtime::Container))
                .then_some(Choice { runtime, class })
        });

        choices.collect::<Option<Vec<_>>>().map(Self)
    }

    pub fn available(&self, classes: &[String]) -> Vec<Choice> {
        self.0.iter().filter_map(|choice| choice.resolve(classes)).collect()
    }

    pub fn needs_classes(&self) -> bool {
        self.0.iter().any(|choice| choice.runtime != Runtime::Container)
    }
}

impl Choice {
    pub fn level(&self) -> IsolationLevel {
        self.runtime.offer().0
    }

    pub fn offer(&self) -> IsolationOffer {
        let (level, name) = self.runtime.offer();
        IsolationOffer { level, name: name.to_owned() }
    }

    fn resolve(&self, classes: &[String]) -> Option<Self> {
        if self.runtime == Runtime::Container {
            return Some(self.clone());
        }

        let present = |class: &str| classes.iter().any(|one| one == class);
        let class = match &self.class {
            Some(class) => present(class).then(|| class.clone()),
            None => self.runtime.known_classes().iter().find(|class| present(class)).map(ToString::to_string),
        };

        class.map(|class| Self { runtime: self.runtime, class: Some(class) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_strongest_runtime_of_the_cluster_comes_first() {
        let strongest = |names: &[&str]| Preference::default().available(&classes(names))[0].runtime;

        assert_eq!(strongest(&[]), Runtime::Container);
        assert_eq!(strongest(&["runsc"]), Runtime::Gvisor);
        assert_eq!(strongest(&["runsc", "kata-qemu"]), Runtime::Kata);
        assert_eq!(strongest(&["isolated-sandbox", "kata"]), Runtime::Nitro);
    }

    #[test]
    fn a_named_class_replaces_the_known_ones() {
        let preference = Preference::parse("kata=my-vm, container").unwrap();

        let known = preference.available(&classes(&["kata"]));
        assert_eq!(known, [Choice { runtime: Runtime::Container, class: None }]);
        let named = preference.available(&classes(&["my-vm"]));
        assert_eq!(named[0].class.as_deref(), Some("my-vm"));
        assert!(Preference::parse("docker").is_none());
    }
}
