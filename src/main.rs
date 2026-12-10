use bevy::{prelude::*, window::EnabledButtons};

fn game_window() -> Window {
    Window {
        title: "Plants vs. Zombies: Guro".into(),
        resolution: (1280, 720).into(),
        resizable: false,
        enabled_buttons: EnabledButtons {
            maximize: false,
            ..default()
        },
        ..default()
    }
}

fn main() -> AppExit {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(game_window()),
            ..default()
        }))
        .run()
}
