mod accounts;
mod common;
mod instance;
mod play;
mod settings;
mod shell;
mod widgets;

use std::process::ExitCode;

use gpui::{App, Bounds, Window, WindowBounds, WindowOptions, px, size};
use riven_format::{Appearance, ThemeMode};

use common::state::AppState;

/// Whether a lone argument is something for the launcher to open rather than a CLI command.
pub fn opens(arg: &str) -> bool {
    common::links::Open::parse(arg).is_some()
}

pub fn run(arg: Option<String>) -> ExitCode {
    let open = arg.as_deref().and_then(common::links::Open::parse);
    let (tx, rx) = std::sync::mpsc::channel();
    match common::links::claim(open.as_ref()) {
        common::links::Claim::Forwarded => return ExitCode::SUCCESS,
        common::links::Claim::Primary(listener) => common::links::serve(listener, tx.clone()),
        common::links::Claim::Alone => {}
    }
    if let Some(open) = open {
        let _ = tx.send(open);
    }
    let app = moonglass::application().with_assets(common::assets::Assets);
    app.on_open_urls(move |urls| {
        for open in urls.iter().filter_map(|u| common::links::Open::parse(u)) {
            let _ = tx.send(open);
        }
    });
    app.run(move |cx| {
        moonglass::init(cx);
        instance::logs::init(cx);
        shell::app::init(cx);
        let state = AppState::init(cx);
        play::PlayState::init(cx);
        common::discord::init(cx);
        let settings = state.read(cx).settings.clone();
        set_language(settings.language.as_deref(), cx);
        apply_theme(&settings.appearance, None, cx);
        if settings.reduce_motion {
            cx.set_reduce_motion(true);
        }
        open_main_window(cx);
        cx.activate(true);
        common::links::listen(rx, cx);
        common::links::register();
    });
    ExitCode::SUCCESS
}

fn open_main_window(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(960.), px(600.))),
        app_id: Some("riven".into()),
        ..moonglass::chrome::window_options()
    };
    let opened = moonglass::open_window(options, cx, |window, cx| {
        window.set_window_title("Riven Launcher");
        shell::app::RivenApp::view(window, cx)
    });
    cx.spawn(async move |cx| match opened.await {
        Ok((handle, _)) => cx.update(|cx| {
            AppState::global(cx).update(cx, |s, _| s.main_window = Some(handle));
        }),
        Err(e) => {
            tracing::error!("cannot open the main window: {e}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// Picks the UI language: the saved one, else the system's when we have it, else English.
pub fn set_language(saved: Option<&str>, cx: &mut App) {
    let system = sys_locale::get_locale().unwrap_or_default();
    let lang = match saved.unwrap_or(&system) {
        l if l.starts_with("ru") => "ru-RU",
        _ => "en-US",
    };
    rust_i18n::set_locale(lang);
    let mut labels = moonglass::Labels::default();
    labels.clear = rust_i18n::t!("common.clear").into();
    labels.copy = rust_i18n::t!("editor.copy").into();
    labels.close = rust_i18n::t!("common.close").into();
    labels.minimize = rust_i18n::t!("common.minimize").into();
    labels.maximize = rust_i18n::t!("common.maximize").into();
    labels.restore = rust_i18n::t!("common.restore").into();
    moonglass::set_labels(labels, cx);
}

/// Switches to the theme the settings pick for the current light or dark mode.
pub fn apply_theme(appearance: &Appearance, window: Option<&mut Window>, cx: &mut App) {
    let mode = match appearance.mode {
        ThemeMode::System => moonglass::ThemeMode::System,
        ThemeMode::Light => moonglass::ThemeMode::Light,
        ThemeMode::Dark => moonglass::ThemeMode::Dark,
    };
    moonglass::theme::apply(mode, &appearance.dark, &appearance.light, window, cx);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    fn keys(locale: &str) -> BTreeSet<String> {
        crate::_rust_i18n_backend()
            .messages_for_locale(locale)
            .unwrap_or_else(|| panic!("no locale {locale}"))
            .into_iter()
            .map(|(k, _)| k.into_owned())
            .filter(|k| k != "_version")
            .collect()
    }

    fn sources(dir: &Path, out: &mut String) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push_str(&std::fs::read_to_string(&path).unwrap());
            }
        }
    }

    /// The literal keys of translation calls; `format!` ends in the same three characters.
    fn used_keys(src: &str) -> BTreeSet<&str> {
        src.match_indices("t\x21(")
            .filter(|(i, _)| {
                !src[..*i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
            .filter_map(|(i, m)| src[i + m.len()..].trim_start().strip_prefix('"'))
            .filter_map(|rest| rest.split_once('"').map(|(key, _)| key))
            .collect()
    }

    #[test]
    fn locales_match_the_code() {
        let en = keys("en-US");
        let ru = keys("ru-RU");
        assert_eq!(
            en.symmetric_difference(&ru).collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "en-US and ru-RU have different keys"
        );

        let mut src = String::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut src);
        let missing: Vec<_> = used_keys(&src)
            .into_iter()
            .filter(|k| !en.contains(*k))
            .collect();
        assert!(
            missing.is_empty(),
            "keys missing from the locales: {missing:?}"
        );
        // Looked up by a name from elsewhere, never by a literal: a BX Team answer's code, a Modrinth category.
        let dynamic = ["errors.", "categories.", "category_headers."];
        let unused: Vec<_> = en
            .iter()
            .filter(|k| {
                !dynamic.iter().any(|p| k.starts_with(p)) && !src.contains(&format!("\"{k}\""))
            })
            .collect();
        assert!(unused.is_empty(), "keys no code uses: {unused:?}");
    }
}
