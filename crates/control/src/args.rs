//! One description of an argument gives its check here, its JSON schema for MCP and its option in the CLI.
use serde_json::{json, Map, Value};

pub struct Arg {
    pub name: &'static str,
    /// For someone who has never seen the app.
    pub what: &'static str,
    pub kind: Kind,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    /// `name=value` pairs with commas between them.
    Pairs,
    Flag,
    /// Whole number, smallest and largest.
    Whole(i64, i64),
    /// Seconds with decimals, not negative.
    Seconds,
    /// Texts in an order that counts, at least one and at most this many.
    List(usize),
}

impl Arg {
    pub const fn required(name: &'static str, kind: Kind, what: &'static str) -> Self {
        Self {
            name,
            what,
            kind,
            required: true,
        }
    }

    pub const fn optional(name: &'static str, kind: Kind, what: &'static str) -> Self {
        Self {
            name,
            what,
            kind,
            required: false,
        }
    }

    fn schema(&self) -> Value {
        let mut schema = match self.kind {
            Kind::Text | Kind::Pairs => json!({"type": "string"}),
            Kind::Flag => json!({"type": "boolean"}),
            Kind::Whole(min, max) => json!({"type": "integer", "minimum": min, "maximum": max}),
            Kind::Seconds => json!({"type": "number", "minimum": 0}),
            Kind::List(most) => {
                json!({"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": most})
            }
        };
        schema["description"] = self.what.into();
        schema
    }

    fn check(&self, value: &Value) -> Result<(), String> {
        let name = self.name;
        match self.kind {
            Kind::Text | Kind::Pairs => match value.as_str() {
                Some(s)
                    if s.chars().count() <= if self.kind == Kind::Text { 200 } else { 4000 } =>
                {
                    Ok(())
                }
                Some(_) => Err(format!("`{name}` is too long.")),
                None => Err(format!("`{name}` must be text.")),
            },
            Kind::Flag if !value.is_boolean() => Err(format!("`{name}` must be true or false.")),
            Kind::Flag => Ok(()),
            Kind::Whole(min, max) => match whole(value) {
                Some(n) if (min..=max).contains(&n) => Ok(()),
                _ => Err(format!(
                    "`{name}` must be a whole number from {min} to {max}."
                )),
            },
            Kind::Seconds => match value.as_f64() {
                // No recording is longer than a day, and every such number fits in milliseconds.
                Some(s) if (0.0..=86_400.0).contains(&s) => Ok(()),
                _ => Err(format!("`{name}` must be a number of seconds, 0 or more.")),
            },
            Kind::List(most) => match value.as_array() {
                Some(all) if !(1..=most).contains(&all.len()) => {
                    Err(format!("`{name}` must have 1 to {most} entries."))
                }
                Some(all)
                    if all
                        .iter()
                        .all(|v| v.as_str().is_some_and(|s| s.len() <= 200)) =>
                {
                    Ok(())
                }
                _ => Err(format!("`{name}` must be a list of texts.")),
            },
        }
    }
}

/// Some JSON writers turn 2 into 2.0.
fn whole(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|f| f.fract() == 0.0 && f.abs() < 1e9)
            .map(|f| f as i64)
    })
}

/// The `inputSchema` of an MCP tool.
pub fn schema(args: &[Arg]) -> Value {
    let properties: Map<String, Value> = args
        .iter()
        .map(|a| (a.name.to_owned(), a.schema()))
        .collect();
    let required: Vec<&str> = args.iter().filter(|a| a.required).map(|a| a.name).collect();
    let mut schema =
        json!({"type": "object", "properties": properties, "additionalProperties": false});
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

/// Arguments that fit their description.
#[derive(Debug)]
pub struct Args(Map<String, Value>);

impl Args {
    pub fn check(described: &[Arg], mut given: Map<String, Value>) -> Result<Self, String> {
        // Models often send null for an argument they do not use.
        given.retain(|_, v| !v.is_null());
        for (name, value) in &given {
            let Some(arg) = described.iter().find(|a| a.name == name) else {
                let known: Vec<_> = described.iter().map(|a| format!("`{}`", a.name)).collect();
                let known = if known.is_empty() {
                    "none".into()
                } else {
                    known.join(", ")
                };
                let name: String = name.chars().take(40).collect();
                return Err(format!(
                    "There is no argument `{name}` here. Possible: {known}."
                ));
            };
            arg.check(value)?;
        }
        match described
            .iter()
            .find(|a| a.required && !given.contains_key(a.name))
        {
            Some(missing) => Err(format!("`{}` is missing: {}", missing.name, missing.what)),
            None => Ok(Self(given)),
        }
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.0.get(name)?.as_str()
    }

    /// Empty if it was not given.
    pub fn list(&self, name: &str) -> Vec<&str> {
        let all = self.0.get(name).and_then(Value::as_array);
        all.into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        self.0.get(name)?.as_bool()
    }

    pub fn whole(&self, name: &str) -> Option<i64> {
        whole(self.0.get(name)?)
    }

    /// Outside, times are seconds; inside, milliseconds.
    pub fn ms(&self, name: &str) -> Option<u64> {
        Some((self.0.get(name)?.as_f64()? * 1000.0).round() as u64)
    }

    pub fn any(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.0.contains_key(*n))
    }
}
