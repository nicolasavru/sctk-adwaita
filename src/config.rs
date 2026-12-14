//! System configuration.

use std::process::Command;
use std::sync::OnceLock;

/// Query system to see if dark theming should be preferred.
pub(crate) fn prefer_dark() -> bool {
    // outputs something like: `variant       variant          uint32 1`
    let stdout = Command::new("dbus-send")
        .arg("--reply-timeout=100")
        .arg("--print-reply=literal")
        .arg("--dest=org.freedesktop.portal.Desktop")
        .arg("/org/freedesktop/portal/desktop")
        .arg("org.freedesktop.portal.Settings.Read")
        .arg("string:org.freedesktop.appearance")
        .arg("string:color-scheme")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok());

    if matches!(stdout, Some(ref s) if s.is_empty()) {
        log::error!("XDG Settings Portal did not return response in time: timeout: 100ms, key: color-scheme");
    }

    matches!(stdout, Some(s) if s.trim().ends_with("uint32 1"))
}

fn query_button_layout_config() -> Option<(String, String)> {
    let config_string = Command::new("dbus-send")
        .arg("--reply-timeout=100")
        .arg("--print-reply=literal")
        .arg("--dest=org.freedesktop.portal.Desktop")
        .arg("/org/freedesktop/portal/desktop")
        .arg("org.freedesktop.portal.Settings.Read")
        .arg("string:org.gnome.desktop.wm.preferences")
        .arg("string:button-layout")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())?;

    let sides_split: Vec<_> = config_string
        // Taking last word
        .rsplit(' ')
        .next()?
        // Split by left/right side
        .split(':')
        // Only two sides
        .take(2)
        .collect();

    match sides_split.as_slice() {
        [left, right] => Some((left.to_string(), right.to_string())),
        _ => None,
    }
}

/// Query system configuration for buttons layout.
///
/// The result is cached for the lifetime of the process.
///
/// Should be updated to use standard xdg-desktop-portal specs once available
/// https://github.com/flatpak/xdg-desktop-portal/pull/996
pub(crate) fn get_button_layout_config() -> Option<(String, String)> {
    static BUTTON_LAYOUT: OnceLock<Option<(String, String)>> = OnceLock::new();
    BUTTON_LAYOUT
        .get_or_init(query_button_layout_config)
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::utils::is_stubbed_test_child;
    use crate::tests::utils::StubBinDir;

    #[test]
    fn button_layout_config_cached_across_calls() {
        if is_stubbed_test_child() {
            let expected = Some(("close".to_string(), "minimize,maximize\n".to_string()));
            for _ in 0..10 {
                assert_eq!(get_button_layout_config(), expected);
            }
            return;
        }

        let stubs = StubBinDir::new("button-layout-ok");
        stubs.write_stub(
            "dbus-send",
            "printf '   variant       variant          close:minimize,maximize\\n'",
        );
        stubs.run_test_child("config::tests::button_layout_config_cached_across_calls");
        assert_eq!(stubs.invocation_count("dbus-send"), 1);
    }

    #[test]
    fn button_layout_config_caches_failure() {
        if is_stubbed_test_child() {
            for _ in 0..10 {
                assert_eq!(get_button_layout_config(), None);
            }
            return;
        }

        let stubs = StubBinDir::new("button-layout-fail");
        stubs.write_stub("dbus-send", "exit 1");
        stubs.run_test_child("config::tests::button_layout_config_caches_failure");
        assert_eq!(stubs.invocation_count("dbus-send"), 1);
    }
}
