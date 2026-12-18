#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod loading;
mod menu;
mod menu_preview;
mod music;
mod player_menu;
mod profiles;
mod replanted_help;
mod replanted_menu;
mod replanted_options;
mod smoke;
mod title_sod;

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use bevy::{
    asset::AssetPlugin,
    camera::{RenderTarget, ScalingMode},
    prelude::*,
    render::RenderPlugin,
    ui::{IsDefaultUiCamera, UiSystems},
    window::{EnabledButtons, ExitCondition},
    winit::WinitPlugin,
};
use menu::{fit_backdrop, menu_input, spawn_menu, spawn_title, update_title_button};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, States)]
pub(crate) enum Screen {
    #[default]
    Loading,
    Title,
    Menu,
}

#[derive(Default)]
enum LaunchMode {
    #[default]
    Interactive,
    SmokeTest,
    Preview {
        screen: Screen,
        path: PathBuf,
    },
}

#[derive(Default)]
struct LaunchOptions {
    title_art: Option<PathBuf>,
    title_logo: Option<PathBuf>,
    mode: LaunchMode,
}

impl LaunchOptions {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let mut options = Self::default();

        while let Some(arg) = args.next() {
            let flag = arg.to_string_lossy();
            let mut png_path = || {
                args.next()
                    .filter(|path| !path.is_empty() && !path.as_encoded_bytes().starts_with(b"--"))
                    .map(PathBuf::from)
                    .ok_or_else(|| format!("{flag} requires a PNG path"))
            };
            let mut preview = |screen| png_path().map(|path| LaunchMode::Preview { screen, path });
            let mode = match flag.as_ref() {
                "--title-art" => {
                    options.title_art = Some(png_path()?);
                    continue;
                }
                "--title-logo" => {
                    options.title_logo = Some(png_path()?);
                    continue;
                }
                "--smoke-test" => LaunchMode::SmokeTest,
                "--loading-preview" => preview(Screen::Loading)?,
                "--title-preview" => preview(Screen::Title)?,
                "--menu-preview" => preview(Screen::Menu)?,
                _ => return Err(format!("Unknown argument: {flag}")),
            };

            match (&options.mode, &mode) {
                (LaunchMode::Interactive, _) | (LaunchMode::SmokeTest, LaunchMode::SmokeTest) => {
                    options.mode = mode
                }
                (LaunchMode::Preview { .. }, LaunchMode::Preview { .. }) => {
                    return Err("Choose one screen to capture".to_owned());
                }
                _ => return Err("Choose either --smoke-test or a screen capture".to_owned()),
            }
        }
        Ok(options)
    }
}

fn project_assets() -> PathBuf {
    // 发行包优先使用程序旁的资源，开发构建再向上查找项目目录。
    let relative = Path::new("assets");
    std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.ancestors()
                .skip(1)
                .map(|dir| dir.join(relative))
                .find(|dir| dir.join("menu").is_dir())
        })
        .unwrap_or_else(|| relative.to_path_buf())
}

const DEFAULT_WINDOW_SIZE: UVec2 = UVec2::new(1280, 720);

fn startup_error(message: &str) -> AppExit {
    eprintln!("{message}");

    // 从资源管理器直接启动时没有控制台，命令行预览和测试仍只写标准错误。
    #[cfg(windows)]
    if std::env::args_os().len() == 1 {
        use windows::{
            Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
            core::{HSTRING, w},
        };
        // 两个字符串在同步弹窗关闭前始终有效。
        unsafe {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(message),
                w!("Plants vs. Zombies: Guro"),
                MB_ICONERROR,
            );
        }
    }
    AppExit::error()
}

fn game_window() -> Window {
    Window {
        title: "Plants vs. Zombies: Guro".into(),
        resolution: DEFAULT_WINDOW_SIZE.into(),
        resizable: false,
        enabled_buttons: EnabledButtons {
            maximize: false,
            ..default()
        },
        visible: false,
        ..default()
    }
}

fn main() -> AppExit {
    let options = match LaunchOptions::parse(std::env::args_os().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            return AppExit::error();
        }
    };
    let assets_path = project_assets();
    let assets_path = std::path::absolute(&assets_path).unwrap_or(assets_path);
    let mut app = App::new();
    let profiles = match options.mode {
        LaunchMode::Interactive => match profiles::Profiles::disk() {
            Ok(profiles) => profiles,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                return AppExit::Success;
            }
            Err(error) => return startup_error(&format!("无法打开玩家存档：{error}")),
        },
        LaunchMode::SmokeTest => profiles::Profiles::memory(),
        LaunchMode::Preview { .. } => {
            let mut profiles = profiles::Profiles::memory();
            profiles.create("玩家").expect("valid preview profile");
            profiles
        }
    };
    let plugins = DefaultPlugins.set(AssetPlugin {
        file_path: assets_path.to_string_lossy().into_owned(),
        ..default()
    });

    if matches!(options.mode, LaunchMode::Preview { .. }) {
        app.add_plugins(
            plugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .disable::<WinitPlugin>()
                .disable::<bevy::audio::AudioPlugin>(),
        );
    } else {
        app.add_plugins(plugins.set(WindowPlugin {
            primary_window: Some(game_window()),
            exit_condition: ExitCondition::OnAllClosed,
            ..default()
        }))
        .add_plugins(bevy::picking::cursor::CursorIconPlugin);

        if matches!(options.mode, LaunchMode::SmokeTest) {
            app.insert_resource(bevy::audio::GlobalVolume::new(bevy::audio::Volume::Linear(
                0.,
            )));
        }
        music::install(&mut app);
    }
    replanted_options::install(&mut app, matches!(options.mode, LaunchMode::Interactive));
    app.insert_resource(profiles)
        .add_observer(player_menu::open)
        .add_observer(replanted_menu::pluck_flower)
        .insert_resource(ClearColor(Color::srgb(0.051, 0.068, 0.082)))
        .init_state::<Screen>()
        .add_systems(Startup, build_camera)
        .add_systems(OnEnter(Screen::Loading), spawn_title)
        .add_systems(OnEnter(Screen::Menu), spawn_menu)
        .add_systems(
            PostUpdate,
            (fit_backdrop, replanted_menu::fit_dialog_frames).after(UiSystems::Layout),
        )
        .add_systems(
            PostUpdate,
            (
                player_menu::update_name_input.after(bevy::text::EditableTextSystems),
                player_menu::align_name_baseline
                    .after(bevy::ui::widget::update_editable_text_layout)
                    .before(bevy::ui_widgets::ImeSystems::UpdatePosition),
            )
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(
            Update,
            (
                replanted_help::update_help.after(menu_input),
                menu_input,
                player_menu::handle.after(menu_input),
                player_menu::update_sign.after(player_menu::handle),
                (
                    replanted_menu::animate_menu,
                    replanted_menu::update_controls,
                )
                    .chain()
                    .after(player_menu::handle),
                replanted_menu::animate_flowers.after(menu_input),
                replanted_menu::animate_leaves,
            )
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(
            PostUpdate,
            replanted_menu::update_dialog_art
                .after(UiSystems::Propagate)
                .before(UiSystems::Content)
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(Update, update_title_button.run_if(in_state(Screen::Title)));
    loading::install(&mut app, assets_path, options.title_art, options.title_logo);

    match options.mode {
        LaunchMode::Interactive => {
            app.add_systems(
                PostUpdate,
                loading::show_title.run_if(in_state(Screen::Loading)),
            );
        }
        LaunchMode::SmokeTest => {
            smoke::install(&mut app);
        }
        LaunchMode::Preview { screen, path } => {
            return match menu_preview::save(&mut app, screen, &path) {
                Ok(()) => AppExit::Success,
                Err(error) => {
                    eprintln!("Could not capture the {screen:?} screen: {error}");
                    AppExit::error()
                }
            };
        }
    }
    app.run()
}

fn build_camera(mut commands: Commands, preview: Option<Res<menu_preview::PreviewTarget>>) {
    let mut camera = commands.spawn((
        Camera2d,
        IsDefaultUiCamera,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width: DEFAULT_WINDOW_SIZE.x as f32,
                min_height: DEFAULT_WINDOW_SIZE.y as f32,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));

    if let Some(preview) = preview {
        camera.insert(RenderTarget::Image(preview.image.clone().into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<LaunchOptions, String> {
        LaunchOptions::parse(args.iter().copied().map(OsString::from))
    }

    #[test]
    fn missing_png_path() {
        for flag in [
            "--title-art",
            "--title-logo",
            "--menu-preview",
            "--title-preview",
            "--loading-preview",
        ] {
            for args in [
                &[flag] as &[&str],
                &[flag, "--smoke-test"],
                &[flag, "--bad-option"],
            ] {
                assert_eq!(
                    parse(args).err(),
                    Some(format!("{flag} requires a PNG path")),
                    "{args:?}"
                );
            }
        }
    }

    #[test]
    fn conflicting_modes() {
        assert!(parse(&["--menu-preview", "menu.png", "--smoke-test"]).is_err());
        assert!(parse(&["--smoke-test", "--title-preview", "title.png"]).is_err());
        assert!(parse(&["--loading-preview", "a.png", "--title-preview", "b.png"]).is_err());
    }

    #[test]
    fn custom_preview_paths() {
        let options = parse(&[
            "--title-art",
            "背景 图.png",
            "--title-preview",
            "preview.png",
            "--title-logo",
            "./--logo.png",
        ])
        .unwrap();
        assert_eq!(options.title_art.as_deref(), Some(Path::new("背景 图.png")));
        assert_eq!(
            options.title_logo.as_deref(),
            Some(Path::new("./--logo.png"))
        );
        assert!(
            matches!(options.mode, LaunchMode::Preview { screen: Screen::Title, path } if path == Path::new("preview.png"))
        );
    }
}
