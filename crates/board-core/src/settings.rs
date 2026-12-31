//! Reading the board's variables, from the environment or from anything else that gives a name a
//! value.

use std::ffi::OsStr;

/// A variable that is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting<T> {
    /// The name of the variable.
    pub variable: String,
    pub value: T,
}

/// The variables that a lookup, which returns the value of a variable if it is set, knows. An
/// empty value counts as unset.
#[derive(Debug)]
pub struct Settings<L> {
    lookup: L,
}

impl<T: AsRef<OsStr>, L: Fn(&str) -> Option<T>> Settings<L> {
    pub const fn new(lookup: L) -> Self {
        Self { lookup }
    }

    /// The setting `variable`, with its name.
    pub fn get(&self, variable: &'static str) -> Option<Setting<T>> {
        let value = self.value(variable)?;
        Some(Setting {
            variable: variable.to_owned(),
            value,
        })
    }

    /// The value of the setting `variable`.
    pub fn value(&self, variable: &'static str) -> Option<T> {
        (self.lookup)(variable).filter(|value| !value.as_ref().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORT: &str = "AGENT_BOARD_PORT";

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

    #[test]
    fn a_set_variable_is_given_with_its_name() {
        let settings = settings(&[(PORT, "1")]);

        assert_eq!(
            settings.get(PORT),
            Some(Setting {
                variable: PORT.to_owned(),
                value: "1",
            })
        );
        assert_eq!(settings.value(PORT), Some("1"));
    }

    #[test]
    fn an_empty_or_absent_variable_is_unset() {
        assert_eq!(settings(&[(PORT, "")]).get(PORT), None);
        assert_eq!(settings(&[]).value(PORT), None);
    }
}
