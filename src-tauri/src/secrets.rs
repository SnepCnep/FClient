//! The sign-in token, kept in Windows Credential Manager (never in a plain file).

const SERVICE: &str = "FClient";

/// One remembered sign-in per backend (a token only works on the server that made it), and a separate one per test
/// data folder (`FCLIENT_DATA_DIR`), so a development or local build never picks up, or overwrites, the real one.
fn account() -> String {
    let mut name = format!("session@{}", crate::state::api_url().trim_end_matches('/'));
    if let Some(dir) = std::env::var_os("FCLIENT_DATA_DIR").filter(|d| !d.is_empty()) {
        name.push_str(&format!(" [{}]", dir.to_string_lossy()));
    }
    name
}

fn entry() -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, &account()).ok()
}

/// (token, user id) of the remembered sign-in.
pub fn load() -> Option<(String, String)> {
    let stored = entry()?.get_password().ok()?;
    let (user, token) = stored.split_once(':')?;
    Some((token.to_string(), user.to_string()))
}

pub fn save(token: &str, user_id: &str) {
    if let Some(entry) = entry() {
        if let Err(err) = entry.set_password(&format!("{user_id}:{token}")) {
            log::error!("could not store the sign-in: {err}");
        }
    }
}

pub fn clear() {
    if let Some(entry) = entry() {
        let _ = entry.delete_credential();
    }
}
