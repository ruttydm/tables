//! Reads a command's words into what it was given, and says what is wrong when it can't.

use std::collections::BTreeMap;

pub struct Flag {
    pub name: &'static str,
    /// What its value is called in help, empty for a switch.
    pub value: &'static str,
    pub about: &'static str,
}

pub const fn flag(name: &'static str, value: &'static str, about: &'static str) -> Flag {
    Flag { name, value, about }
}

pub struct Command {
    pub name: &'static str,
    /// The words after it, for help.
    pub takes: &'static str,
    pub about: &'static str,
    pub flags: &'static [&'static Flag],
    pub examples: &'static [&'static str],
    pub run: fn(&Args) -> super::Done,
}

#[derive(Debug, Default)]
pub struct Args {
    pub words: Vec<String>,
    given: BTreeMap<&'static str, Vec<String>>,
}

impl Args {
    pub fn read(command: &Command, args: &[String]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            if arg == "--" {
                out.words.extend(rest.by_ref().cloned());
                break;
            }
            let short = match arg.as_str() {
                "-o" => Some("out"),
                "-n" => Some("limit"),
                "-w" => Some("where"),
                "-h" => Some("help"),
                _ => None,
            };
            let long = short.map(|s| (s, None)).or_else(|| {
                let a = arg.strip_prefix("--")?;
                Some(a.split_once('=').map_or((a, None), |(n, v)| (n, Some(v))))
            });
            let Some((name, joined)) = long else {
                // `-5` and `-1.5%` are values, not options.
                if arg.len() > 1
                    && arg.starts_with('-')
                    && !arg[1..].starts_with(|c: char| c.is_ascii_digit() || c == '.')
                {
                    return Err(format!("There is no option {arg}."));
                }
                out.words.push(arg.clone());
                continue;
            };
            let Some(f) = command.flags.iter().find(|f| f.name == name) else {
                let alike = |f: &&&Flag| {
                    f.name
                        .bytes()
                        .zip(name.bytes())
                        .take_while(|(a, b)| a == b)
                        .count()
                };
                let near = command
                    .flags
                    .iter()
                    .max_by_key(alike)
                    .filter(|f| alike(f) > 1);
                let hint = near.map_or(String::new(), |f| format!(" Did you mean --{}?", f.name));
                return Err(format!(
                    "`tables {}` has no option --{name}.{hint}",
                    command.name
                ));
            };
            let value = match (f.value.is_empty(), joined) {
                (true, None) => String::new(),
                (true, Some(_)) => return Err(format!("--{name} takes no value.")),
                (false, Some(v)) => v.to_string(),
                (false, None) => rest
                    .next()
                    .cloned()
                    .ok_or_else(|| format!("--{name} needs a value: {}.", f.value))?,
            };
            out.given.entry(f.name).or_default().push(value);
        }
        Ok(out)
    }

    pub fn has(&self, name: &str) -> bool {
        self.given.contains_key(name)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.given.get(name)?.last().map(String::as_str)
    }

    pub fn all(&self, name: &str) -> &[String] {
        self.given.get(name).map_or(&[], Vec::as_slice)
    }

    /// A list given as `--cols a,b` or by repeating the option.
    pub fn list(&self, name: &str) -> Vec<String> {
        self.all(name)
            .iter()
            .flat_map(|v| v.split(','))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect()
    }

    pub fn number(&self, name: &str) -> Result<Option<usize>, String> {
        self.get(name)
            .map(|v| {
                v.parse()
                    .map_err(|_| format!("--{name} needs a whole number, not {v:?}."))
            })
            .transpose()
    }
}
