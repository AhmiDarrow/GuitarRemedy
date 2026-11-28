//! A user-facing string that stays translatable: the exact English source string the shipped
//! app passed to `tx()` (the catalog key) and its `{placeholder}` values.

/// A catalog key with its placeholder values. Built-in content (lesson titles and the like)
/// is also carried as a key, so the interface has one way to show text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub key: &'static str,
    pub vars: Vec<(&'static str, String)>,
}

impl Msg {
    pub fn new(key: &'static str) -> Self {
        Msg { key, vars: Vec::new() }
    }

    /// Adds the value of the `{name}` placeholder.
    pub fn with(mut self, name: &'static str, value: impl ToString) -> Self {
        self.vars.push((name, value.to_string()));
        self
    }

    /// The English text: what the shipped app shows in the `en` locale.
    pub fn english(&self) -> String {
        let mut out = String::with_capacity(self.key.len());
        let mut rest = self.key;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let tail = &rest[open..];
            let hit = tail.find('}').and_then(|close| {
                let value = self.vars.iter().find(|(n, _)| *n == &tail[1..close])?;
                Some((close, &value.1))
            });
            match hit {
                Some((close, value)) => {
                    out.push_str(value);
                    rest = &tail[close + 1..];
                }
                None => {
                    out.push('{');
                    rest = &tail[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }
}
