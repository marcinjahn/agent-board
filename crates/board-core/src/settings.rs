//! Reading the board's variables, from the environment or from anything else that gives a name a
//! value.

use std::cell::RefCell;
use std::ffi::OsStr;

use crate::forwarding;

/// A variable that is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting<T> {
    /// The name it was found under.
    pub variable: String,
    pub value: T,
}

/// A variable that was read under its old name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldNameUsed {
    pub old: String,
    pub new: &'static str,
}

/// The variables that a lookup, which returns the value of a variable if it is set, knows. An
/// empty value counts as unset. A variable that is not set is looked for under its old name.
#[derive(Debug)]
pub struct Settings<L> {
    lookup: L,
    old_names_used: RefCell<Vec<OldNameUsed>>,
}

impl<T: AsRef<OsStr>, L: Fn(&str) -> Option<T>> Settings<L> {
    pub fn new(lookup: L) -> Self {
        Self {
            lookup,
            old_names_used: RefCell::default(),
        }
    }

    /// The setting `variable`, with the name it was found under.
    pub fn get(&self, variable: &'static str) -> Option<Setting<T>> {
        self.set(variable.to_owned()).or_else(|| {
            let setting = self.set(forwarding::old_variable(variable)?)?;
            self.note(OldNameUsed {
                old: setting.variable.clone(),
                new: variable,
            });
            Some(setting)
        })
    }

    /// The value of the setting `variable`.
    pub fn value(&self, variable: &'static str) -> Option<T> {
        self.get(variable).map(|setting| setting.value)
    }

    /// The old names that gave a value so far, each once, in the order they were first read.
    pub fn old_names_used(&self) -> Vec<OldNameUsed> {
        self.old_names_used.borrow().clone()
    }

    fn set(&self, variable: String) -> Option<Setting<T>> {
        let value = (self.lookup)(&variable).filter(|value| !value.as_ref().is_empty())?;
        Some(Setting { variable, value })
    }

    fn note(&self, used: OldNameUsed) {
        let mut old_names_used = self.old_names_used.borrow_mut();
        if !old_names_used.contains(&used) {
            old_names_used.push(used);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORT: &str = "AGENT_BOARD_PORT";
    const OLD_PORT: &str = "SESSION_BOARD_PORT";

    fn settings(
        variables: &[(&'static str, &'static str)],
    ) -> Settings<impl Fn(&str) -> Option<&'static str>> {
        Settings::new(|name| {
            variables
                .iter()
                .find(|(variable, _)| *variable == name)
                .map(|&(_, value)| value)
        })
    }

    fn setting(variable: &str, value: &'static str) -> Setting<&'static str> {
        Setting {
            variable: variable.to_owned(),
            value,
        }
    }

    #[test]
    fn the_new_name_wins_over_the_old_one_which_is_not_reported() {
        let settings = settings(&[(OLD_PORT, "1"), (PORT, "2")]);

        assert_eq!(settings.get(PORT), Some(setting(PORT, "2")));
        assert_eq!(settings.old_names_used(), []);
    }

    #[test]
    fn the_old_name_alone_is_used_and_reported_once() {
        let settings = settings(&[(OLD_PORT, "1")]);

        assert_eq!(settings.get(PORT), Some(setting(OLD_PORT, "1")));
        assert_eq!(settings.value(PORT), Some("1"));
        assert_eq!(
            settings.old_names_used(),
            [OldNameUsed {
                old: OLD_PORT.to_owned(),
                new: PORT,
            }]
        );
    }

    #[test]
    fn an_empty_new_setting_falls_through_to_the_old_one() {
        let settings = settings(&[(PORT, ""), (OLD_PORT, "1")]);

        assert_eq!(settings.get(PORT), Some(setting(OLD_PORT, "1")));
    }

    #[test]
    fn a_setting_empty_under_both_names_is_unset_and_not_reported() {
        let settings = settings(&[(PORT, ""), (OLD_PORT, "")]);

        assert_eq!(settings.get(PORT), None);
        assert_eq!(settings.old_names_used(), []);
    }

    #[test]
    fn a_variable_that_is_not_the_boards_is_read_under_its_own_name() {
        let settings = settings(&[("PATH", "/usr/bin")]);

        assert_eq!(settings.value("PATH"), Some("/usr/bin"));
        assert_eq!(settings.value("XDG_RUNTIME_DIR"), None);
    }
}
