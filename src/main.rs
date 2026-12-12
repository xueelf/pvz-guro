mod loading;
mod menu;
mod music;
mod player_menu;
mod profiles;
mod replanted_help;
mod replanted_menu;
mod replanted_options;
mod title_sod;

use std::path::{Path, PathBuf};

use bevy::{
    asset::AssetPlugin,
    camera::ScalingMode,
    prelude::*,
    ui::{IsDefaultUiCamera, UiSystems},
    window::EnabledButtons,
};
use menu::{fit_backdrop, menu_input, spawn_menu, spawn_title, update_title_button};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, States)]
pub(crate) enum Screen {
    #[default]
    Loading,
    Title,
    Menu,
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
    let assets_path = project_assets();
    let assets_path = std::path::absolute(&assets_path).unwrap_or(assets_path);
    let mut app = App::new();
    let profiles = match profiles::Profiles::disk() {
        Ok(profiles) => profiles,
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
            return AppExit::Success;
        }
        Err(error) => {
            eprintln!("无法打开玩家存档：{error}");
            return AppExit::error();
        }
    };
    let plugins = DefaultPlugins
        .set(AssetPlugin {
            file_path: assets_path.to_string_lossy().into_owned(),
            ..default()
        })
        .set(WindowPlugin {
            primary_window: Some(game_window()),
            ..default()
        });
    app.add_plugins(plugins)
        .add_plugins(bevy::picking::cursor::CursorIconPlugin);
    music::install(&mut app);
    replanted_options::install(&mut app, true);
    app.insert_resource(profiles)
        .add_observer(player_menu::open)
        .add_observer(replanted_menu::pluck_flower)
        .insert_resource(ClearColor(Color::srgb(0.051, 0.068, 0.082)))
        .init_state::<Screen>()
        .add_systems(Startup, build_camera)
        .add_systems(OnEnter(Screen::Loading), spawn_title)
        .add_systems(OnEnter(Screen::Menu), spawn_menu)
        .add_systems(PostUpdate, fit_backdrop.after(bevy::ui::UiSystems::Layout))
        .add_systems(
            PostUpdate,
            player_menu::update_name_input
                .after(bevy::text::EditableTextSystems)
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(
            PostUpdate,
            player_menu::align_name_baseline
                .after(bevy::ui::widget::update_editable_text_layout)
                .before(bevy::ui_widgets::ImeSystems::UpdatePosition)
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(Update, menu_input.run_if(in_state(Screen::Menu)))
        .add_systems(
            Update,
            (
                player_menu::handle.after(menu_input),
                player_menu::update_sign.after(player_menu::handle),
            )
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(
            Update,
            (
                replanted_menu::animate_menu,
                replanted_menu::update_controls,
            )
                .chain()
                .after(player_menu::handle)
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(
            PostUpdate,
            replanted_menu::fit_dialog_frames.after(UiSystems::Layout),
        )
        .add_systems(
            PostUpdate,
            replanted_menu::update_dialog_art
                .after(UiSystems::Propagate)
                .before(UiSystems::Content)
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(
            Update,
            (
                replanted_menu::animate_flowers.after(menu_input),
                replanted_menu::animate_leaves,
            )
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(
            Update,
            replanted_help::update_help
                .after(menu_input)
                .run_if(in_state(Screen::Menu)),
        )
        .add_systems(Update, update_title_button.run_if(in_state(Screen::Title)));
    loading::install(&mut app, assets_path, None, None);
    app.add_systems(
        PostUpdate,
        loading::show_title.run_if(in_state(Screen::Loading)),
    );
    app.run()
}

fn build_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        IsDefaultUiCamera,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width: 1280.0,
                min_height: 720.0,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
}
