//! The OS keyring (macOS Keychain, Secret Service, Windows Credential
//! Manager), one entry per secret. What to do when it fails is `secrets.rs`'s
//! business: never a file in clear text.

use crate::engine::config::current_home;

/// The service this app's entries are under: each `Home` has its own.
fn service() -> &'static str {
    current_home().name()
}

/// The entry for an account's app password or API token.
pub(crate) fn password_key(username: &str, server: &str) -> String {
    format!("{username}@{server}")
}

/// The entry for an OAuth account's refresh token.
pub(crate) fn refresh_key(account_id: &str) -> String {
    format!("oauth-refresh:{account_id}")
}

/// Whether the keyring can be read: a lookup of an entry nobody makes
/// answers "none" if it can, an error if it can't (no Secret Service).
pub(crate) fn works() -> bool {
    find("keyring-check").is_ok()
}

/// Whether this host surely has no keyring: Linux with no Secret Service on
/// its session bus, or no session bus. Any other failure (locked, a timeout,
/// a bus or service that didn't start) may pass, and macOS and Windows always
/// have one.
#[cfg(not(target_os = "linux"))]
pub(crate) fn missing() -> bool {
    false
}

#[cfg(target_os = "linux")]
pub(crate) fn missing() -> bool {
    let looked = keyring::Entry::new(service(), "keyring-check").and_then(|e| e.get_password());
    let Err(keyring::Error::PlatformFailure(e)) = looked else {
        return false;
    };
    let name = e
        .source()
        .and_then(|e| e.downcast_ref::<dbus::Error>())
        .and_then(dbus::Error::name);
    name.is_some_and(no_such_service)
        || !names_a_session_bus(|name| std::env::var_os(name), |path| path.exists())
}

/// Whether the D-Bus error `name` is the bus saying nobody offers the
/// service, nor can be started to.
#[cfg(any(target_os = "linux", test))]
fn no_such_service(name: &str) -> bool {
    [
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "org.freedesktop.DBus.Error.NameHasNoOwner",
        "org.freedesktop.DBus.Error.Spawn.ServiceNotFound",
    ]
    .contains(&name)
}

/// Whether anything says where a session bus is, up or not: its address, or
/// its usual socket.
#[cfg(any(target_os = "linux", test))]
fn names_a_session_bus(
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
    exists: impl Fn(&std::path::Path) -> bool,
) -> bool {
    match env("DBUS_SESSION_BUS_ADDRESS").filter(|a| !a.is_empty()) {
        Some(address) => address != "disabled:",
        None => env("XDG_RUNTIME_DIR")
            .is_some_and(|dir| exists(&std::path::Path::new(&dir).join("bus"))),
    }
}

fn entry(service: &str, key: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(service, key).map_err(|e| {
        log::error!("keyring Entry::new failed for key={key:?}: {e}");
        format!("keyring error: {e}")
    })
}

/// The secret, or `None` if the keyring has none. `Err` only if the keyring
/// can't be read.
pub(crate) fn find(key: &str) -> Result<Option<String>, String> {
    find_in(service(), key)
}

/// `find`, under a service that may be another app's (`config::adopt`).
pub(crate) fn find_in(service: &str, key: &str) -> Result<Option<String>, String> {
    log::debug!("keyring GET: service={service:?} key={key:?}");
    match entry(service, key)?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => {
            log::warn!("keyring get failed for key={key:?}: {e}");
            Err(format!("keyring get: {e}"))
        }
    }
}

pub(crate) fn set(key: &str, secret: &str) -> Result<(), String> {
    let service = service();
    log::debug!("keyring SET: service={service:?} key={key:?}");
    entry(service, key)?.set_password(secret).map_err(|e| {
        log::error!("keyring set failed for key={key:?}: {e}");
        format!("keyring set: {e}")
    })
}

/// Delete the entry; one that isn't there is already deleted.
pub(crate) fn delete(key: &str) -> Result<(), String> {
    delete_in(service(), key)
}

/// `delete`, under a service that may be another app's (`config::adopt`).
pub(crate) fn delete_in(service: &str, key: &str) -> Result<(), String> {
    log::debug!("keyring DELETE: service={service:?} key={key:?}");
    match entry(service, key)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => {
            log::warn!("keyring delete failed for key={key:?}: {e}");
            Err(format!("keyring delete: {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_bus_saying_so_makes_the_service_absent() {
        for error in ["ServiceUnknown", "Spawn.ServiceNotFound"] {
            assert!(no_such_service(&format!(
                "org.freedesktop.DBus.Error.{error}"
            )));
        }
        for error in [
            "Timeout",
            "NoReply",
            "Disconnected",
            "NoServer",
            "FileNotFound",
            "NotSupported",
            "Spawn.ExecFailed",
        ] {
            assert!(!no_such_service(&format!(
                "org.freedesktop.DBus.Error.{error}"
            )));
        }
    }

    #[test]
    fn a_bus_that_is_named_but_doesnt_answer_isnt_absent() {
        let named = |address: Option<&str>, runtime: Option<&str>, socket: bool| {
            names_a_session_bus(
                |name| match name {
                    "DBUS_SESSION_BUS_ADDRESS" => address.map(Into::into),
                    _ => runtime.map(Into::into),
                },
                |path| socket && path.ends_with("bus"),
            )
        };
        assert!(named(Some("unix:path=/gone"), None, false));
        assert!(named(None, Some("/run/user/1"), true));
        assert!(!named(None, Some("/run/user/1"), false));
        assert!(!named(None, None, false));
        assert!(!named(Some("disabled:"), Some("/run/user/1"), true));
    }
}
