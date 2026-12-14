//! System font configuration.

use std::process::Command;
use std::sync::OnceLock;

use crate::title::font_preference::FontPreference;

fn query_titlebar_font() -> Option<FontPreference> {
    // outputs something like: `'Cantarell Bold 12'`
    let stdout = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.wm.preferences", "titlebar-font"])
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())?;

    FontPreference::from_name_style_size(
        stdout
            .trim()
            .trim_end_matches('\'')
            .trim_start_matches('\''),
    )
}

/// Query system for which font to use for window titles.
///
/// The result is cached for the lifetime of the process.
pub(crate) fn titlebar_font() -> Option<FontPreference> {
    static TITLEBAR_FONT: OnceLock<Option<FontPreference>> = OnceLock::new();
    TITLEBAR_FONT.get_or_init(query_titlebar_font).clone()
}

#[cfg(all(
    not(feature = "crossfont"),
    not(feature = "cosmic-text"),
    any(feature = "skrifa", feature = "ab_glyph")
))]
pub(crate) use font_mmap::titlebar_font_mmap;

#[cfg(all(
    not(feature = "crossfont"),
    not(feature = "cosmic-text"),
    any(feature = "skrifa", feature = "ab_glyph")
))]
mod font_mmap {
    use std::fs::File;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::OnceLock;

    use crate::title::config::titlebar_font;
    use crate::title::font_preference::FontPreference;

    /// Resolve a system font file via `fc-match` without dynamically linked dependencies.
    fn font_file_matching(pref: &FontPreference) -> Option<File> {
        let mut pattern = pref.name.clone();
        if let Some(style) = &pref.style {
            pattern.push(':');
            pattern.push_str(style);
        }
        Command::new("fc-match")
            .arg("-f")
            .arg("%{file}")
            .arg(&pattern)
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .and_then(|path| File::open(path.trim()).ok())
    }

    fn mmap(file: &File) -> Option<memmap2::Mmap> {
        // SAFETY: `file` is opened read-only for an installed system font
        // resolved by `fc-match`. Package managers replace font files
        // atomically via rename rather than mutating them in place, so the
        // mapped bytes are not modified while this mapping is live.
        unsafe { memmap2::Mmap::map(file).ok() }
    }

    /// Resolve and memory-map the system titlebar font, caching the mapping
    /// for the lifetime of the process.
    pub(crate) fn titlebar_font_mmap() -> Option<Arc<memmap2::Mmap>> {
        static TITLEBAR_FONT_MMAP: OnceLock<Option<Arc<memmap2::Mmap>>> = OnceLock::new();
        TITLEBAR_FONT_MMAP
            .get_or_init(|| {
                let pref = titlebar_font().unwrap_or_default();
                font_file_matching(&pref)
                    .and_then(|file| mmap(&file))
                    .map(Arc::new)
            })
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::utils::is_stubbed_test_child;
    use crate::tests::utils::StubBinDir;

    #[test]
    fn titlebar_font_cached_across_calls() {
        if is_stubbed_test_child() {
            let expected = Some(FontPreference {
                name: "Cantarell".into(),
                style: Some("Bold".into()),
                pt_size: 12.0,
            });
            for _ in 0..10 {
                assert_eq!(titlebar_font(), expected);
            }
            return;
        }

        let stubs = StubBinDir::new("titlebar-font-ok");
        stubs.write_stub("gsettings", "printf \"'Cantarell Bold 12'\\n\"");
        stubs.run_test_child("title::config::tests::titlebar_font_cached_across_calls");
        assert_eq!(stubs.invocation_count("gsettings"), 1);
    }

    #[test]
    fn titlebar_font_caches_failure() {
        if is_stubbed_test_child() {
            for _ in 0..10 {
                assert_eq!(titlebar_font(), None);
            }
            return;
        }

        let stubs = StubBinDir::new("titlebar-font-fail");
        stubs.write_stub("gsettings", "exit 1");
        stubs.run_test_child("title::config::tests::titlebar_font_caches_failure");
        assert_eq!(stubs.invocation_count("gsettings"), 1);
    }

    #[cfg(all(
        not(feature = "crossfont"),
        not(feature = "cosmic-text"),
        any(feature = "skrifa", feature = "ab_glyph")
    ))]
    mod mmap_tests {
        #![allow(clippy::expect_used)]

        use std::path::Path;
        use std::sync::Arc;

        use crate::tests::utils::is_stubbed_test_child;
        use crate::tests::utils::shell_quote;
        use crate::tests::utils::StubBinDir;
        use crate::title::config::titlebar_font_mmap;

        #[test]
        fn titlebar_font_mmap_cached_across_calls() {
            if is_stubbed_test_child() {
                let first = titlebar_font_mmap().expect("stubbed fc-match should map font");
                for _ in 0..10 {
                    let next = titlebar_font_mmap().expect("cached font mmap should remain Some");
                    assert!(Arc::ptr_eq(&first, &next));
                }
                return;
            }

            let font_path =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("src/title/Cantarell-Regular.ttf");
            let stubs = StubBinDir::new("titlebar-font-mmap-ok");
            stubs.write_stub("gsettings", "printf \"'Cantarell Bold 12'\\n\"");
            stubs.write_stub(
                "fc-match",
                &format!(
                    "[ \"$1\" = \"-f\" ] && [ \"$2\" = \"%{{file}}\" ] && [ \"$3\" = \"Cantarell:Bold\" ] || exit 2\nprintf '%s\\n' {}",
                    shell_quote(&font_path),
                ),
            );
            stubs.run_test_child(
                "title::config::tests::mmap_tests::titlebar_font_mmap_cached_across_calls",
            );
            assert_eq!(stubs.invocation_count("gsettings"), 1);
            assert_eq!(stubs.invocation_count("fc-match"), 1);
        }

        #[test]
        fn titlebar_font_mmap_caches_failure() {
            if is_stubbed_test_child() {
                for _ in 0..10 {
                    assert!(titlebar_font_mmap().is_none());
                }
                return;
            }

            let stubs = StubBinDir::new("titlebar-font-mmap-fail");
            stubs.write_stub("gsettings", "exit 1");
            stubs.write_stub("fc-match", "exit 1");
            stubs.run_test_child(
                "title::config::tests::mmap_tests::titlebar_font_mmap_caches_failure",
            );
            assert_eq!(stubs.invocation_count("gsettings"), 1);
            assert_eq!(stubs.invocation_count("fc-match"), 1);
        }
    }
}
