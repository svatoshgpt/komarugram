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

/// The usual size with the title over it.
const WINDOW: (f32, f32) = (
    komaru_style::windowDefaultWidth,
    komaru_style::windowDefaultHeight + komaru_style::defaultWindowTitle.height,
);

/// The main window draws its own title.
#[cfg(windows)]
fn live_options(cx: &App, width: f32, height: f32) -> WindowOptions {
    let mut options = window_options(cx, width, height);
    if let Some(titlebar) = &mut options.titlebar {
        titlebar.appears_transparent = true;
    }
    options
}

/// Windows of checks stay behind the screen, only a renamed client shows its sample.
#[cfg(all(windows, debug_assertions))]
fn is_check() -> bool {
    let name = std::env::current_exe().ok().and_then(|path| path.file_stem().map(|name| name.to_owned()));
    name.is_some_and(|name| name == "komaru_desktop" || name == "komaru_check")
}

/// It was not shown yet, the system returns windows to the screen when they are.
#[cfg(all(windows, debug_assertions))]
fn show_behind(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    if !is_check() {
        return;
    }
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let own = HWND(handle.hwnd.get() as *mut _);
    unsafe {
        let style = GetWindowLongPtrW(own, GWL_EXSTYLE);
        SetWindowLongPtrW(own, GWL_EXSTYLE, style & !(WS_EX_APPWINDOW.0 as isize) | WS_EX_TOOLWINDOW.0 as isize);
        let _ = SetWindowPos(own, None, -9000, 0, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

/// The fonts that come with the client.
fn add_fonts(cx: &App) {
    #[cfg(windows)]
    if let Err(error) = live_window::original::add_fonts(cx) {
        eprintln!("Could not add the fonts: {error:#}");
    }
}

fn main() -> ExitCode {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(windows)]
    if args.len() == 2 && args[0] == "--check-update-build" {
        return if komaru_desktop::update::current_build()
            .is_some_and(|id| args[1].to_str() == Some(id.to_string().as_str()))
        {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    #[cfg(windows)]
    if let Some(flag) = args.first().and_then(|flag| flag.to_str()) {
        let text = |i: usize| args.get(i).and_then(|arg: &std::ffi::OsString| arg.to_str());
        let done = match flag {
            "--mcp" => Some(komaru_desktop::mcp::relay()),
            "--cli" => Some(komaru_desktop::mcp::command(text(1).unwrap_or("tools"), text(2))),
            _ => None,
        };
        if let Some(done) = done {
            return if done { ExitCode::SUCCESS } else { ExitCode::FAILURE };
        }
    }
    #[cfg(all(windows, debug_assertions))]
    if args.len() == 1 && args[0] == "--measure-gifs" {
        Application::new().with_assets(peer_name::Art).run(|cx| {
            let options = WindowOptions {
                show: !is_check(),
                focus: false,
                ..window_options(cx, 1050., 700.)
            };
            if let Err(error) = cx.open_window(options, |window, cx| {
                show_behind(window);
                cx.new(|cx| live_window::LiveWindow::measure_gifs(window, cx))
            }) {
                eprintln!("GIF window failed {error:#}");
                std::process::exit(1);
            }
        });
        return ExitCode::SUCCESS;
    }
    #[cfg(all(windows, debug_assertions))]
    if args.first().is_some_and(|flag| flag == "--preview") {
        Application::new().with_assets(peer_name::Art).run(|cx| {
            add_fonts(cx);
            let options = WindowOptions {
                show: !is_check(),
                focus: false,
                ..live_options(cx, WINDOW.0, WINDOW.1)
            };
            cx.open_window(options, |window, cx| {
                show_behind(window);
                cx.new(|cx| {
                    if std::env::args().any(|arg| arg == "--measure-fps") {
                        live_window::LiveWindow::measure_fps(window, cx)
                    } else {
                        live_window::LiveWindow::preview(window, cx)
                    }
                })
            })
            .expect("Could not open the preview");
        });
        return ExitCode::SUCCESS;
    }
    #[cfg(windows)]
    if args.len() == 1 && args[0] == "--check-ui" {
        Application::new().with_assets(peer_name::Art).run(|cx| {
            add_fonts(cx);
            let options = WindowOptions {
                show: false,
                focus: false,
                ..window_options(cx, WINDOW.0, WINDOW.1)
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
            let options = WindowOptions {
                show: false,
                focus: false,
                ..live_options(cx, WINDOW.0, WINDOW.1)
            };
            cx.open_window(options, |window, cx| {
                cx.new(|cx| live_window::LiveWindow::shortcut_check(window, cx))
            })
            .expect("Chat shortcuts failed");
            for picker in [true, false] {
                let options = WindowOptions {
                    show: false,
                    focus: false,
                    ..window_options(cx, 480., 640.)
                };
                cx.open_window(options, |window, cx| {
                    cx.new(|cx| live_window::LiveWindow::country_check(window, cx, picker))
                })
                .expect("Phone layout check failed");
            }
            for ready in [false, true] {
                let options = WindowOptions {
                    show: false,
                    focus: false,
                    ..window_options(cx, 480., 640.)
                };
                cx.open_window(options, |window, cx| {
                    cx.new(|cx| live_window::LiveWindow::proxy_check(window, cx, ready))
                })
                .expect("Proxy layout check failed");
            }
            for (width, profile, extras) in [
                (1100., true, false),
                (480., false, false),
                (1180., false, true),
                (480., false, true),
            ] {
                let options = WindowOptions {
                    show: false,
                    focus: false,
                    ..live_options(cx, width, 640.)
                };
                if let Err(error) = cx.open_window(options, |window, cx| {
                    cx.new(|cx| live_window::LiveWindow::layout_check(window, cx, profile, extras))
                }) {
                    eprintln!("Could not render the chat layout: {error:#}");
                    std::process::exit(1);
                }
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
    let after_update = args.first().is_some_and(|flag| flag == "-noupdate");
    let update_failed = args.first().is_some_and(|flag| flag == "--update-failed");
    if after_update || update_failed {
        args.clear();
    }
    if args.len() == 1 && args[0] == "--help" {
        println!("komaru_desktop [--live | --mcp | --cli tool [json] | --export [result.json] | --media-stats capture.csv]");
        return ExitCode::SUCCESS;
    }
    let Some(launch) = launch(args) else {
        eprintln!("komaru_desktop [--live | --mcp | --cli tool [json] | --export [result.json] | --media-stats capture.csv]");
        return ExitCode::FAILURE;
    };
    #[cfg(windows)]
    let install = live_window::Install::default();
    #[cfg(windows)]
    let handoff = install.clone();
    let application = Application::new().with_assets(peer_name::Art);
    application.run(move |cx: &mut App| {
        add_fonts(cx);
        let result = match launch {
            #[cfg(windows)]
            Launch::Live => cx
                .open_window(live_options(cx, WINDOW.0, WINDOW.1), |window, cx| {
                    cx.new(|cx| {
                        live_window::LiveWindow::new(
                            window,
                            cx,
                            handoff,
                            after_update,
                            update_failed,
                        )
                    })
                })
                .map(|_| ()),
            Launch::Chats(path) => cx
                .open_window(window_options(cx, WINDOW.0, WINDOW.1), |_, cx| {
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
        #[cfg(windows)]
        if after_update && komaru_desktop::update::confirm_startup().is_err() {
            std::process::exit(1);
        }
        cx.on_window_closed(|cx| {
            if live_window::only_notices(cx) {
                cx.quit();
            }
        })
        .detach();
    });
    #[cfg(windows)]
    if let Some(action) = install.take() {
        match action {
            live_window::Restart::Update(update) => {
                if update.restart().is_err() {
                    return ExitCode::FAILURE;
                }
            }
            live_window::Restart::Profile => {
                if std::env::current_exe()
                    .and_then(|path| std::process::Command::new(path).arg("--live").spawn())
                    .is_err()
                {
                    return ExitCode::FAILURE;
                }
            }
        }
    }
    ExitCode::SUCCESS
}
