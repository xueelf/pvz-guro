use bevy::{audio::Volume, prelude::*};

#[derive(Resource)]
pub(crate) struct GameAudio {
    effects_volume: f32,
}

impl Default for GameAudio {
    fn default() -> Self {
        Self {
            effects_volume: 1.0,
        }
    }
}

impl GameAudio {
    pub(crate) fn effects_volume(&self) -> f32 {
        self.effects_volume
    }

    pub(crate) fn set_effects_volume(&mut self, value: f32) {
        if value.is_finite() {
            self.effects_volume = value.clamp(0.0, 1.0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub(crate) enum UiSound {
    UiHover,
    UiClick,
    PlainClick,
    Tap,
    SodSprout,
    SodZombie,
    Flower,
}

pub(crate) fn play_ui_sound(writer: &mut Option<MessageWriter<UiSound>>, sound: UiSound) {
    if let Some(writer) = writer {
        writer.write(sound);
    }
}

#[derive(Resource)]
#[cfg_attr(test, derive(Default))]
struct MenuAudio {
    hover: Handle<AudioSource>,
    stone_click: Handle<AudioSource>,
    button_click: Handle<AudioSource>,
    tap: Handle<AudioSource>,
    sprout: Handle<AudioSource>,
    zombie: Handle<AudioSource>,
    pluck: Handle<AudioSource>,
}

impl MenuAudio {
    fn clip(&self, sound: UiSound) -> &Handle<AudioSource> {
        match sound {
            UiSound::UiHover => &self.hover,
            UiSound::UiClick => &self.stone_click,
            UiSound::PlainClick => &self.button_click,
            UiSound::Tap => &self.tap,
            UiSound::SodSprout => &self.sprout,
            UiSound::SodZombie => &self.zombie,
            UiSound::Flower => &self.pluck,
        }
    }
}

#[derive(Component)]
struct UiSoundPlayer;

pub(crate) fn install(app: &mut App) {
    let server = app.world().resource::<AssetServer>();
    let library = MenuAudio {
        hover: server.load("audio/ui/hover.wav"),
        stone_click: server.load("audio/ui/stone-click.wav"),
        button_click: server.load("audio/ui/button-click.wav"),
        tap: server.load("audio/ui/tap.wav"),
        sprout: server.load("audio/ui/loading-sprout.wav"),
        zombie: server.load("audio/ui/loading-zombie.wav"),
        pluck: server.load("audio/ui/pluck.wav"),
    };
    app.insert_resource(library)
        .init_resource::<GameAudio>()
        .add_message::<UiSound>()
        .add_systems(Last, discard_unplayed_sounds)
        .add_systems(PostUpdate, (play_ui_sounds, set_playing_volumes).chain());
}

// 没有输出设备时 Bevy 不会创建 AudioSink，也不会自动回收一次性音效。
// 给播放系统一个完整帧接手，避免在设备恢复后补播过期的按键声。
fn discard_unplayed_sounds(
    mut commands: Commands,
    pending: Query<(Entity, Ref<UiSoundPlayer>), Without<AudioSink>>,
) {
    for (entity, sound) in &pending {
        if !sound.is_added() {
            commands.entity(entity).despawn();
        }
    }
}

fn play_ui_sounds(
    mut commands: Commands,
    mut sounds: MessageReader<UiSound>,
    library: Res<MenuAudio>,
    game_audio: Res<GameAudio>,
) {
    for &sound in sounds.read() {
        commands.spawn((
            UiSoundPlayer,
            AudioPlayer(library.clip(sound).clone()),
            PlaybackSettings {
                volume: Volume::Linear(game_audio.effects_volume()),
                ..PlaybackSettings::DESPAWN
            },
        ));
    }
}

fn set_playing_volumes(
    game_audio: Res<GameAudio>,
    master: Res<GlobalVolume>,
    mut players: Query<(&mut PlaybackSettings, Option<&mut AudioSink>), With<UiSoundPlayer>>,
) {
    if !game_audio.is_changed() && !master.is_changed() {
        return;
    }
    for (mut settings, sink) in &mut players {
        let volume = Volume::Linear(game_audio.effects_volume());
        settings.volume = volume;

        if let Some(mut sink) = sink {
            sink.set_volume(volume * master.volume);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{MenuAction, menu_input, menu_world};
    use bevy::{ecs::system::RunSystemOnce, ui::RelativeCursorPosition};

    fn audio_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .init_resource::<GlobalVolume>();
        install(&mut app);
        app
    }

    #[test]
    fn sound_bank_matches_effects() {
        let app = audio_app();
        let library = app.world().resource::<MenuAudio>();

        for (sound, path) in [
            (UiSound::UiHover, "audio/ui/hover.wav"),
            (UiSound::UiClick, "audio/ui/stone-click.wav"),
            (UiSound::PlainClick, "audio/ui/button-click.wav"),
            (UiSound::Tap, "audio/ui/tap.wav"),
            (UiSound::SodSprout, "audio/ui/loading-sprout.wav"),
            (UiSound::SodZombie, "audio/ui/loading-zombie.wav"),
            (UiSound::Flower, "audio/ui/pluck.wav"),
        ] {
            assert_eq!(
                library.clip(sound).path().unwrap().path(),
                std::path::Path::new(path)
            );
        }
    }

    #[test]
    fn unavailable_output_drops_effects() {
        let mut app = audio_app();

        for _ in 0..8 {
            app.world_mut().write_message(UiSound::UiHover);
            app.update();
        }
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&UiSoundPlayer>().iter(world).count(), 0);
    }

    #[test]
    fn menu_effects_play_once() {
        let mut app = audio_app();
        let world = app.world_mut();
        let library = world.resource::<MenuAudio>();
        let expected = [library.hover.id(), library.button_click.id()];
        world.resource_mut::<GameAudio>().set_effects_volume(0.4);
        world.write_message(UiSound::UiHover);
        world.write_message(UiSound::PlainClick);
        world.run_system_once(play_ui_sounds).unwrap();
        let mut players = world.query::<(&AudioPlayer<AudioSource>, &PlaybackSettings)>();
        let started = players
            .iter(world)
            .map(|(AudioPlayer(clip), settings)| {
                assert!(matches!(settings.mode, bevy::audio::PlaybackMode::Despawn));
                assert_eq!(settings.volume, Volume::Linear(0.4));
                clip.id()
            })
            .collect::<Vec<_>>();
        assert_eq!(started, expected);
    }

    #[test]
    fn locked_stone_click_sound() {
        let mut world = menu_world();
        world.init_resource::<Messages<UiSound>>();
        world.spawn((
            MenuAction::Locked("益智模式"),
            RelativeCursorPosition {
                cursor_over: true,
                ..default()
            },
        ));
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        world.run_system_once(menu_input).unwrap();
        assert!(world.query::<&MenuAction>().single(&world).is_ok());
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        world.run_system_once(menu_input).unwrap();
        let mut sounds = world.resource_mut::<Messages<UiSound>>();
        assert!(sounds.drain().eq([UiSound::UiClick]));
    }
}
