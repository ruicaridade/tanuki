use tanuki::protocol::{ComputerIsolation, IsolationLevel, IsolationOffer};

pub fn choose(offers: &[IsolationOffer], wanted: ComputerIsolation) -> Option<&IsolationOffer> {
    offers.iter().find(|offer| offer.level.satisfies(wanted))
}

pub fn refusal(offers: &[IsolationOffer], wanted: ComputerIsolation) -> String {
    let needed = match wanted {
        ComputerIsolation::Vm => "a virtual machine",
        ComputerIsolation::Sandbox => "a sandbox",
        ComputerIsolation::Any => "a computer",
    };
    let offered = match offers.first().map(|offer| offer.level) {
        Some(IsolationLevel::Container) => "hardened containers that share the host's kernel",
        Some(IsolationLevel::Sandbox) => "sandboxes",
        Some(IsolationLevel::Vm) => "virtual machines",
        None => "no computers at all",
    };

    format!(
        "I may only work in {needed}, but this deployment offers {offered}. An admin can add a stronger \
         runtime, or my owner can lower the isolation in my profile"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_never_gets_less_than_it_needs() {
        let offers = |levels: &[IsolationLevel]| -> Vec<IsolationOffer> {
            levels.iter().map(|level| IsolationOffer { level: *level, name: "test".to_owned() }).collect()
        };
        let chosen =
            |levels: &[IsolationLevel], wanted| choose(&offers(levels), wanted).map(|offer| offer.level);
        let (container, sandbox, vm) =
            (IsolationLevel::Container, IsolationLevel::Sandbox, IsolationLevel::Vm);

        assert_eq!(chosen(&[sandbox, container], ComputerIsolation::Any), Some(sandbox));
        assert_eq!(chosen(&[sandbox, vm], ComputerIsolation::Vm), Some(vm));
        assert_eq!(chosen(&[sandbox, container], ComputerIsolation::Vm), None);
        assert_eq!(chosen(&[container], ComputerIsolation::Sandbox), None);
    }
}
