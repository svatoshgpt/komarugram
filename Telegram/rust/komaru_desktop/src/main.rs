#![cfg_attr(all(windows, feature = "portable"), windows_subsystem = "windows")]

mod chat_window;
mod diagnostics;
#[cfg(windows)]
mod live_window;
mod peer_name;

use chat_window::ChatWindow;
use diagnostics::MediaDiagnostics;
use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use std::path::PathBuf;
use std::process::ExitCode;

enum Launch {
    #[cfg(windows)]
    Live,
    Chats(Option<PathBuf>),
    Diagnostics(PathBuf),
}

fn launch(args: Vec<std::ffi::OsString>) -> Option<Launch> {
    match args.as_slice() {
        [] => Some(
            std::env::var_os("KOMARU_MEDIA_STATS")
                .map(|path| Launch::Diagnostics(path.into()))
                .unwrap_or_else(|| {
                    #[cfg(windows)]
                    {
                        Launch::Live
                    }
                    #[cfg(not(windows))]
                    {
                        Launch::Chats(None)
                    }
                }),
        ),
        #[cfg(windows)]
        [flag] if flag == "--live" => Some(Launch::Live),
        [flag] if flag == "--export" => Some(Launch::Chats(None)),
        [flag, path] if flag == "--export" => Some(Launch::Chats(Some(path.into()))),
        [flag, path] if flag == "--media-stats" => Some(Launch::Diagnostics(path.into())),
        [path] if path != "--export" && path != "--media-stats" => {
            let path = PathBuf::from(path);
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
            {
                Some(Launch::Diagnostics(path))
            } else {
                Some(Launch::Chats(Some(path)))
            }
        }
        _ => None,
    }
}

fn window_options(cx: &App, width: f32, height: f32) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("KomaruGram".into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    }
}

fn main() -> ExitCode {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(windows)]
    if args.len() == 1 && args[0] == "--check-ui" {
        Application::new().with_assets(peer_name::Art).run(|cx| {
            let options = WindowOptions {
                show: false,
                focus: false,
                ..window_options(cx, 950.0, 670.0)
            };
            if let Err(error) =
                cx.open_window(options, |_, cx| cx.new(|cx| ChatWindow::new(None, cx)))
            {
                eprintln!("Could not open KomaruGram: {error:#}");
                std::process::exit(1);
            }
            let options = WindowOptions {
                show: false,
                focus: false,
                ..window_options(cx, 480.0, 320.0)
            };
            let sample =
                cx.open_window(options, |_, cx| cx.new(|_| peer_name::NameCheck::default()));
            if !sample
                .and_then(|window| window.read(cx).map(|view| view.passed()))
                .unwrap_or(false)
            {
                eprintln!("Peer name layout check failed");
                std::process::exit(1);
            }
            cx.quit();
        });
        return ExitCode::SUCCESS;
    }
    #[cfg(all(windows, feature = "portable"))]
    if args.len() == 1 && args[0] == "--check-tdlib" {
        return match komaru_desktop::telegram::verify_login() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    if args.first().is_some_and(|flag| flag == "-noupdate") {
        args.clear();
    }
    if args.len() == 1 && args[0] == "--help" {
        println!("komaru_desktop [--live | --export [result.json] | --media-stats capture.csv]");
        return ExitCode::SUCCESS;
    }
    let Some(launch) = launch(args) else {
        eprintln!("komaru_desktop [--live | --export [result.json] | --media-stats capture.csv]");
        return ExitCode::FAILURE;
    };
    let application = Application::new().with_assets(peer_name::Art);
    application.run(move |cx: &mut App| {
        let result = match launch {
            #[cfg(windows)]
            Launch::Live => cx
                .open_window(window_options(cx, 950.0, 670.0), |window, cx| {
                    cx.new(|cx| live_window::LiveWindow::new(window, cx))
                })
                .map(|_| ()),
            Launch::Chats(path) => cx
                .open_window(window_options(cx, 950.0, 670.0), |_, cx| {
                    cx.new(|cx| ChatWindow::new(path, cx))
                })
                .map(|_| ()),
            Launch::Diagnostics(path) => cx
                .open_window(window_options(cx, 620.0, 555.0), |_, cx| {
                    cx.new(|cx| MediaDiagnostics::new(path, cx))
                })
                .map(|_| ()),
        };
        if let Err(error) = result {
            eprintln!("Could not open KomaruGram: {error}");
            std::process::exit(1);
        }
        cx.activate(true);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
    });
    ExitCode::SUCCESS
}
