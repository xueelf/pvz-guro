use bevy::{audio::Volume, prelude::*};

use crate::{menu::TitleEntrance, replanted_options::Settings};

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
    theme: Handle<AudioSource>,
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
struct MenuMusic;

#[derive(Component)]
struct UiSoundPlayer;

pub(crate) fn install(app: &mut App) {
    let server = app.world().resource::<AssetServer>();
    let library = MenuAudio {
        theme: server.load("menu/dining-room.ogg"),
        hover: server.load("audio/ui/hover.wav"),
        stone_click: server.load("audio/ui/stone-click.wav"),
        button_click: server.load("audio/ui/button-click.wav"),
        tap: server.load("audio/ui/tap.wav"),
        sprout: server.load("audio/ui/loading-sprout.wav"),
        zombie: server.load("audio/ui/loading-zombie.wav"),
        pluck: server.load("audio/ui/pluck.wav"),
    };
    app.insert_resource(library)
        .add_message::<UiSound>()
        .add_systems(Last, discard_unplayed_sounds)
        .add_systems(
            PostUpdate,
            (start_music, play_ui_sounds, set_playing_volumes).chain(),
        );
}

fn start_music(
    mut commands: Commands,
    title: Res<TitleEntrance>,
    library: Res<MenuAudio>,
    options: Res<Settings>,
    playing: Query<(), With<MenuMusic>>,
) {
    if title.started() && playing.is_empty() {
        commands.spawn((
            MenuMusic,
            AudioPlayer(library.theme.clone()),
            PlaybackSettings {
                volume: Volume::Linear(options.preferences.music),
                ..PlaybackSettings::LOOP
            },
        ));
    }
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
    options: Res<Settings>,
) {
    for &sound in sounds.read() {
        commands.spawn((
            UiSoundPlayer,
            AudioPlayer(library.clip(sound).clone()),
            PlaybackSettings {
                volume: Volume::Linear(options.preferences.effects),
                ..PlaybackSettings::DESPAWN
            },
        ));
    }
}

fn set_playing_volumes(
    options: Res<Settings>,
    master: Res<GlobalVolume>,
    mut players: Query<
        (
            &mut PlaybackSettings,
            Option<&mut AudioSink>,
            Has<MenuMusic>,
        ),
        Or<(With<MenuMusic>, With<UiSoundPlayer>)>,
    >,
) {
    if !options.is_changed() && !master.is_changed() {
        return;
    }
    for (mut settings, sink, is_music) in &mut players {
        let volume = Volume::Linear(if is_music {
            options.preferences.music
        } else {
            options.preferences.effects
        });
        settings.volume = volume;

        if let Some(mut sink) = sink {
            sink.set_volume(volume * master.volume);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        menu::{MenuAction, menu_input, menu_world},
        player_menu,
        profiles::Profiles,
        replanted_menu::DialogButtonHit,
    };
    use bevy::{ecs::system::RunSystemOnce, ui::RelativeCursorPosition};

    fn audio_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .init_resource::<Settings>()
            .init_resource::<TitleEntrance>()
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
        world.resource_mut::<Settings>().preferences.effects = 0.4;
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

    fn tick(world: &mut World) -> Option<Entity> {
        world.run_system_once(start_music).unwrap();
        let mut tracks = world.query_filtered::<Entity, With<MenuMusic>>();
        tracks.single(world).ok()
    }

    #[test]
    fn player_switch_keeps_music() {
        let mut world = menu_world();
        world.init_resource::<MenuAudio>();
        world.init_resource::<TitleEntrance>();
        world.init_resource::<Settings>();
        world.init_resource::<bevy::input_focus::InputFocus>();
        world.init_resource::<GlobalVolume>();
        world.init_resource::<Messages<PointerClick>>();
        let mut players = Profiles::memory();
        players.create("戴夫").unwrap();
        players.create("向日葵").unwrap();
        world.insert_resource(players);
        world.add_observer(player_menu::open);

        assert!(
            tick(&mut world).is_none(),
            "music started before the splash"
        );
        world
            .resource_mut::<TitleEntrance>()
            .advance(std::time::Duration::from_millis(10), false);
        let title = tick(&mut world).unwrap();
        assert_eq!(tick(&mut world), Some(title));
        world.trigger(player_menu::OpenPlayers);
        world.flush();
        assert!(
            world
                .query::<&player_menu::PlayerDialog>()
                .single(&world)
                .is_ok()
        );
        world.resource_mut::<Profiles>().select("戴夫").unwrap();
        assert_eq!(tick(&mut world), Some(title));
        world.resource_mut::<Settings>().preferences.music = 0.25;
        world.run_system_once(set_playing_volumes).unwrap();
        assert_eq!(
            world.get::<PlaybackSettings>(title).unwrap().volume,
            Volume::Linear(0.25)
        );
        assert_eq!(world.resource::<Settings>().preferences.effects, 1.0);
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        world.run_system_once(player_menu::handle).unwrap();
        assert!(
            world
                .query::<&player_menu::PlayerDialog>()
                .single(&world)
                .is_err()
        );
        assert_eq!(tick(&mut world), Some(title));
    }

    #[test]
    fn notice_keeps_music() {
        let mut world = menu_world();
        world.init_resource::<MenuAudio>();
        world.init_resource::<TitleEntrance>();
        world.init_resource::<Settings>();
        world.init_resource::<Messages<UiSound>>();
        world
            .resource_mut::<TitleEntrance>()
            .advance(std::time::Duration::from_millis(10), false);
        let theme = tick(&mut world).unwrap();
        let start = world
            .spawn((
                MenuAction::Start,
                RelativeCursorPosition {
                    cursor_over: true,
                    ..default()
                },
            ))
            .id();

        let click = |world: &mut World| {
            world
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Left);
            world.run_system_once(menu_input).unwrap();
            assert_eq!(tick(world), Some(theme));
            world.resource_mut::<ButtonInput<MouseButton>>().clear();
            world
                .resource_mut::<ButtonInput<MouseButton>>()
                .release(MouseButton::Left);
            world.run_system_once(menu_input).unwrap();
            world.resource_mut::<ButtonInput<MouseButton>>().clear();
            assert!(
                world
                    .resource_mut::<Messages<UiSound>>()
                    .drain()
                    .eq([UiSound::UiHover, UiSound::UiClick])
            );
            assert_eq!(tick(world), Some(theme));
            let settings = world.get::<PlaybackSettings>(theme).unwrap();
            assert!(!settings.paused);
            assert!(matches!(settings.mode, bevy::audio::PlaybackMode::Loop));
        };

        click(&mut world);
        assert!(
            world
                .query::<&Text>()
                .iter(&world)
                .any(|text| text.as_str() == "咕咕咕")
        );
        let mut actions = world.query::<&MenuAction>();
        assert!(
            actions
                .iter(&world)
                .any(|action| *action == MenuAction::Dismiss)
        );
        world
            .get_mut::<RelativeCursorPosition>(start)
            .unwrap()
            .cursor_over = false;
        world
            .query_filtered::<&mut RelativeCursorPosition, With<DialogButtonHit>>()
            .single_mut(&mut world)
            .unwrap()
            .cursor_over = true;
        click(&mut world);
        assert!(
            actions
                .iter(&world)
                .all(|action| *action == MenuAction::Start)
        );
        assert!(world.query::<&Text>().iter(&world).next().is_none());
    }
}
