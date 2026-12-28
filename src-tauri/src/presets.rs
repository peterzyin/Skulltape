//! Looks with a name: those that come with Skulltape, and the user's own, one JSON file each. People share the
//! files, so nothing in them is trusted.
use anyhow::{bail, ensure, Context, Result};
use skulltape_library::write_json;
use skulltape_types::effects::{built_in, built_in_keys, Effects, Preset, PresetKind as Kind};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Far more than a preset needs.
const MOST_BYTES: u64 = 64 * 1024;

/// The user's files of one kind.
pub struct Presets {
    dir: PathBuf,
    kind: Kind,
}

impl Presets {
    /// `dir` holds the effects, and a folder for the keys.
    pub fn new(dir: &Path, kind: Kind) -> Self {
        let dir = match kind {
            Kind::Effects => dir.into(),
            Kind::Keys => dir.join("keys"),
        };
        Self { dir, kind }
    }

    fn ours(&self) -> Vec<Preset> {
        match self.kind {
            Kind::Effects => built_in(),
            Kind::Keys => built_in_keys(),
        }
    }

    /// Ours first, then the user's by name. A file that makes no sense is left out.
    pub fn list(&self) -> Vec<Preset> {
        let mut own: Vec<Preset> = files(&self.dir).into_iter().map(|(_, p)| p).collect();
        for p in &mut own {
            p.effects = self.only_this_kind(&p.effects);
        }
        own.sort_by_key(|p| p.name.to_lowercase());
        let mut all = self.ours();
        for p in own {
            // Copied files may hold the same name twice.
            if !all.iter().any(|known| same(&known.name, &p.name)) {
                all.push(p);
            }
        }
        all
    }

    /// Replaces the user's preset of that name.
    pub fn save(&self, name: &str, effects: &Effects) -> Result<()> {
        let name = checked_name(name)?;
        ensure!(
            !self.ours().iter().any(|p| same(&p.name, &name)),
            "{name} comes with Skulltape. Choose another name."
        );
        let file = match self.find(&name) {
            Some(file) => file,
            None => unused(&self.dir, &name),
        };
        let preset = Preset {
            name,
            built_in: false,
            effects: self.only_this_kind(effects),
        };
        write_json(&file, &preset)
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        let file = self.find(name).context("this preset no longer exists")?;
        fs::remove_file(&file).with_context(|| format!("could not delete {}", file.display()))
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        let mut all = files(&self.dir).into_iter();
        all.find(|(_, p)| same(&p.name, name)).map(|(file, _)| file)
    }

    /// Copies a preset that somebody shared. One of the same name stays, and the new one gets a number.
    pub fn import(&self, from: &Path) -> Result<Preset> {
        let mut preset = read(from).context("this file is not a Skulltape preset")?;
        preset.effects = self.only_this_kind(&preset.effects);
        let taken: Vec<String> = self.list().into_iter().map(|p| p.name).collect();
        let name = preset.name.clone();
        let mut n = 2;
        while taken.iter().any(|t| same(t, &preset.name)) {
            preset.name = format!("{name} ({n})");
            n += 1;
        }
        self.save(&preset.name, &preset.effects)?;
        Ok(preset)
    }

    /// The two do not change each other, also not with a file from an older Skulltape.
    fn only_this_kind(&self, effects: &Effects) -> Effects {
        let keys = effects.checked().keys;
        match self.kind {
            Kind::Effects => Effects {
                keys: Default::default(),
                ..effects.checked()
            },
            Kind::Keys => Effects {
                keys,
                ..Effects::default()
            },
        }
    }
}

fn read(file: &Path) -> Result<Preset> {
    ensure!(fs::metadata(file)?.len() <= MOST_BYTES, "too large");
    let text = fs::read_to_string(file)?;
    let mut preset: Preset = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    preset.name = checked_name(&preset.name)?;
    preset.effects = preset.effects.checked();
    preset.built_in = false;
    Ok(preset)
}

fn files(dir: &Path) -> Vec<(PathBuf, Preset)> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut found: Vec<_> = entries
        .map(|e| e.path())
        .filter(|f| {
            f.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .filter_map(|f| match read(&f) {
            Ok(preset) => Some((f, preset)),
            Err(e) => {
                tracing::warn!("skipped the preset {}: {e:#}", f.display());
                None
            }
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn checked_name(name: &str) -> Result<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    if name.is_empty() {
        bail!("Give the preset a name.");
    }
    ensure!(name.chars().count() <= 40, "The name is too long.");
    Ok(name.into())
}

/// The name in the file counts, so the file's own name only has to be possible.
fn unused(dir: &Path, name: &str) -> PathBuf {
    let plain: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    // The ending keeps Windows' device names, such as `con`, from being used.
    let first = dir.join(format!("{plain} preset.json"));
    let more = (2..).map(|n| dir.join(format!("{plain} preset {n}.json")));
    std::iter::once(first)
        .chain(more)
        .find(|f| !f.exists())
        .expect("numbers do not run out")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_life_of_a_preset() {
        let dir = std::env::temp_dir().join(format!("skulltape-presets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let all = Presets::new(&dir, Kind::Effects);
        let ours = built_in().len();
        assert_eq!(all.list().len(), ours, "no folder yet");

        let mut look = Effects::default();
        look.zoom.on = true;
        look.zoom.amount = 9999.0;
        all.save(" My look: 1/2 ", &look).unwrap();
        look.zoom.amount = 20.0;
        all.save("my LOOK: 1/2", &look).unwrap();
        let made = all.list();
        assert_eq!(made.len(), ours + 1, "replaced");
        assert_eq!(made[ours].effects.zoom.amount, 20.0);
        assert!(all.save("clean", &look).is_err(), "one of ours");
        assert!(all.save("  ", &look).is_err());

        let shared = dir.join("shared.txt");
        fs::write(
            &shared,
            r#"{"name":"Clean","effects":{"zoom":{"amount":1e9}}}"#,
        )
        .unwrap();
        let imported = all.import(&shared).unwrap();
        assert_eq!(imported.name, "Clean (2)");
        assert_eq!(imported.effects.zoom.amount, 60.0, "limited");
        fs::write(dir.join("broken.json"), "{").unwrap();
        assert!(all.import(&dir.join("broken.json")).is_err());
        assert_eq!(all.list().len(), ours + 2);

        all.delete("CLEAN (2)").unwrap();
        assert!(all.delete("Clean").is_err(), "ours has no file");
        assert_eq!(all.list().len(), ours + 1);

        // Keys are apart: the same name, and nothing of the effects.
        let keys = Presets::new(&dir, Kind::Keys);
        look.keys.slant = 8.0;
        keys.save("My look: 1/2", &look).unwrap();
        let saved = keys.list().pop().unwrap().effects;
        assert!(saved.keys.slant == 8.0 && !saved.zoom.on);
        assert!(keys.save("Wire", &look).is_err(), "one of ours");
        assert_eq!(all.list().len(), ours + 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
