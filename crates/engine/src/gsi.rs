//! CS2 Game State Integration: the config file that turns it on, and the local server it talks to.
use crate::run::Msg;
use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use skulltape_types::now_ms;
use std::{
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::{mpsc::Sender, Arc},
    thread,
};
use tiny_http::{Request, Response};
use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};

pub const CFG_NAME: &str = "gamestate_integration_skulltape.cfg";
/// Real updates are a few kB. A demo with everyone's data stays far below this.
const MAX_BODY: u64 = 1 << 20;

/// Stops listening when dropped.
pub struct Server {
    http: Arc<tiny_http::Server>,
    pub port: u16,
}

impl Server {
    pub fn start(port: u16, tx: Sender<Msg>) -> Result<Self> {
        let http = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| anyhow!("{e}"))?;
        let port = http.server_addr().to_ip().context("no port")?.port();
        let http = Arc::new(http);
        let requests = http.clone();
        thread::spawn(move || {
            for request in requests.incoming_requests() {
                let tx = tx.clone();
                // Its own thread, so that a client that never finishes its request blocks nobody.
                // CS2 waits for each answer, so its updates stay in order.
                thread::spawn(move || answer(request, &tx));
            }
        });
        Ok(Self { http, port })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.http.unblock();
    }
}

fn answer(mut request: Request, tx: &Sender<Msg>) {
    let at = now_ms();
    let mut body = vec![];
    let read = request
        .as_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut body);
    let code = if body.len() as u64 > MAX_BODY {
        413
    } else {
        match serde_json::from_slice::<Value>(&body) {
            Ok(v) if read.is_ok() && v.is_object() => {
                let _ = tx.send(Msg::Gsi(at, v));
                200
            }
            _ => 400,
        }
    };
    let _ = request.respond(Response::empty(code));
}

pub struct Installed {
    pub token: String,
    /// CS2 reads the file only when it starts.
    pub written: bool,
}

/// Writes the config file if it is missing or different. Keeps its token.
pub fn install(dir: &Path, port: u16) -> Result<Installed> {
    let file = dir.join(CFG_NAME);
    let old = fs::read_to_string(&file).unwrap_or_default();
    let token = token_in(&old).unwrap_or_else(new_token);
    let text = cfg_text(port, &token);
    let written = text != old;
    if written {
        fs::write(&file, text).with_context(|| format!("could not write {}", file.display()))?;
    }
    Ok(Installed { token, written })
}

/// `allplayers_id` is only sent to spectators and in demos, which is how the tracker knows them.
fn cfg_text(port: u16, token: &str) -> String {
    format!(
        r#""skulltape"
{{
    "uri" "http://127.0.0.1:{port}/"
    "timeout" "5.0"
    "buffer" "0.0"
    "throttle" "0.1"
    "heartbeat" "5.0"
    "auth" {{ "token" "{token}" }}
    "data"
    {{
        "provider" "1"
        "map" "1"
        "round" "1"
        "player_id" "1"
        "player_state" "1"
        "player_weapons" "1"
        "player_match_stats" "1"
        "allplayers_id" "1"
    }}
}}
"#
    )
}

fn token_in(cfg: &str) -> Option<String> {
    let token = cfg.split("\"token\" \"").nth(1)?.split('"').next()?;
    (token.len() == 32 && token.chars().all(|c| c.is_ascii_hexdigit())).then(|| token.into())
}

fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let random = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", random(), random())
}

/// Deletes the config file again, and nothing else. `cs2_folder` is the `game/csgo` folder.
pub fn remove_cs2_config(cs2_folder: &Path) -> Result<()> {
    let file = cs2_folder.join("cfg").join(CFG_NAME);
    match fs::remove_file(&file) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(e).with_context(|| format!("could not delete {}", file.display()))
        }
        _ => Ok(()),
    }
}

/// CS2's `game/csgo` folder. `None` if Steam or CS2 is not installed.
pub fn find_cs2() -> Option<PathBuf> {
    steam_folders().find_map(|steam| find_cs2_in(&steam))
}

/// Where Steam may be, best first.
pub fn steam_folders() -> impl Iterator<Item = PathBuf> {
    // Steam writes the first one when it runs, its installer the second.
    [
        (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
    ]
    .into_iter()
    .filter_map(|(root, key, value)| registry_text(root, key, value))
    .map(PathBuf::from)
}

/// Looks in every library of this Steam, on whatever drive it is.
fn find_cs2_in(steam: &Path) -> Option<PathBuf> {
    let list = fs::read(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    [steam.to_path_buf()]
        .into_iter()
        .chain(libraries(&String::from_utf8_lossy(&list)))
        .find_map(|library| {
            let apps = library.join("steamapps");
            let csgo = apps.join("common/Counter-Strike Global Offensive/game/csgo");
            // Uninstalling CS2 can leave its folder, but not its manifest.
            let found = apps.join("appmanifest_730.acf").is_file() && csgo.is_dir();
            // The registry has forward slashes; this is shown to the user.
            found.then(|| csgo.components().collect())
        })
}

fn libraries(vdf: &str) -> Vec<PathBuf> {
    let path = |line: &str| {
        let mut words = line.split('"').skip(1).step_by(2);
        (words.next()? == "path").then(|| words.next().map(|p| p.replace(r"\\", r"\").into()))?
    };
    vdf.lines().filter_map(path).collect()
}

/// The `game/csgo` folder of `game/bin/win64/cs2.exe`.
pub fn cs2_folder_of(exe: &Path) -> Option<PathBuf> {
    Some(exe.ancestors().nth(3)?.join("csgo")).filter(|d| d.is_dir())
}

fn registry_text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(key), wide(value));
    let mut text = [0u16; 1024];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: both names end in zero, and `bytes` is the size of the buffer.
    let error = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let end = text.iter().position(|c| *c == 0)?;
    (error == 0).then(|| String::from_utf16_lossy(&text[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("skulltape-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A Steam with one extra library on "another drive".
    fn steam(dir: &Path) -> (PathBuf, PathBuf) {
        let (steam, other) = (dir.join("My Steam"), dir.join("Spiele ü"));
        for library in [&steam, &other] {
            fs::create_dir_all(library.join("steamapps/common")).unwrap();
        }
        let escaped = |p: &Path| p.to_str().unwrap().replace('\\', r"\\");
        let vdf = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"label\"\t\t\"\"\n\t\t\"apps\"\n\t\t{{\n\
             \t\t\t\"228980\"\t\t\"730\"\n\t\t}}\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            escaped(&steam),
            escaped(&other)
        );
        fs::write(steam.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        (steam, other)
    }

    fn install_cs2(library: &Path) -> PathBuf {
        let csgo = library.join("steamapps/common/Counter-Strike Global Offensive/game/csgo");
        fs::create_dir_all(csgo.join("cfg")).unwrap();
        fs::write(library.join("steamapps/appmanifest_730.acf"), "").unwrap();
        csgo
    }

    #[test]
    fn finds_cs2_in_any_library() {
        let dir = temp("steam");
        assert_eq!(find_cs2_in(&dir.join("no steam")), None);
        let (steam, other) = steam(&dir);
        assert_eq!(find_cs2_in(&steam), None, "Steam without CS2");
        let csgo = install_cs2(&other);
        assert_eq!(find_cs2_in(&steam), Some(csgo));
        fs::remove_file(other.join("steamapps/appmanifest_730.acf")).unwrap();
        assert_eq!(find_cs2_in(&steam), None, "only leftovers");
        let csgo = install_cs2(&steam);
        fs::write(steam.join("steamapps/libraryfolders.vdf"), "junk").unwrap();
        assert_eq!(
            find_cs2_in(&steam),
            Some(csgo.clone()),
            "beside Steam itself"
        );
        assert_eq!(
            cs2_folder_of(&csgo.join("../bin/win64/cs2.exe")).map(|d| d.is_dir()),
            Some(true)
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn removes_only_its_own_config() {
        let dir = temp("remove");
        let cfg = dir.join("cfg");
        fs::create_dir_all(&cfg).unwrap();
        fs::write(cfg.join("autoexec.cfg"), "x").unwrap();
        install(&cfg, 3527).unwrap();
        remove_cs2_config(&dir).unwrap();
        remove_cs2_config(&dir).unwrap(); // nothing left to do
        remove_cs2_config(&dir.join("gone")).unwrap();
        let left: Vec<_> = fs::read_dir(&cfg)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["autoexec.cfg"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn writes_the_config_only_when_it_differs() {
        let dir = temp("cfg");
        let first = install(&dir, 3527).unwrap();
        let again = install(&dir, 3527).unwrap();
        let moved = install(&dir, 4000).unwrap();
        assert_eq!(
            (first.written, again.written, moved.written),
            (true, false, true)
        );
        assert!(first.token == again.token && first.token == moved.token);
        fs::write(dir.join(CFG_NAME), "junk").unwrap();
        assert!(install(&dir, 4000).unwrap().written);
        fs::remove_dir_all(dir).unwrap();
    }
}
