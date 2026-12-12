use super::*;
use bevy::ecs::system::RunSystemOnce;
use bevy::window::VideoMode;

fn options() -> World {
    let mut world = World::new();
    world.init_resource::<ReplantedMenu>();
    world.init_resource::<ButtonInput<MouseButton>>();
    world.init_resource::<ButtonInput<KeyCode>>();
    world.init_resource::<AccumulatedMouseScroll>();
    world.init_resource::<Time<Real>>();
    world.insert_resource(MenuFont::default());
    world.insert_resource(Settings::open(false));
    world.add_observer(open);
    world.trigger(OpenOptions);
    world.flush();
    world
}

fn tick(world: &mut World) {
    world.run_system_once(update).unwrap();
    world.resource_mut::<ButtonInput<MouseButton>>().clear();
    world.resource_mut::<ButtonInput<KeyCode>>().clear();
}

fn key(world: &mut World, key: KeyCode) {
    world.resource_mut::<ButtonInput<KeyCode>>().press(key);
    tick(world);
    world.resource_mut::<ButtonInput<KeyCode>>().release(key);
}

fn hover(world: &mut World, control: Control) -> Entity {
    let root = world
        .query::<(Entity, &Control)>()
        .iter(world)
        .find_map(|(e, c)| (*c == control).then_some(e))
        .unwrap();

    for (entity, parent, mut cursor) in world
        .query::<(Entity, Option<&ChildOf>, &mut RelativeCursorPosition)>()
        .iter_mut(world)
    {
        cursor.cursor_over = entity == root || parent.is_some_and(|p| p.parent() == root);
    }
    tick(world);
    world.run_system_once(refresh).unwrap();
    root
}

fn click(world: &mut World, control: Control) {
    hover(world, control);
    left_click(world);
}

fn left_click(world: &mut World) {
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    tick(world);
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    tick(world);
}

fn monitor_with_modes(sizes: &[[u32; 2]]) -> Monitor {
    Monitor {
        name: None,
        physical_width: 1920,
        physical_height: 1080,
        physical_position: IVec2::ZERO,
        refresh_rate_millihertz: None,
        scale_factor: 1.0,
        video_modes: sizes
            .iter()
            .map(|&size| VideoMode {
                physical_size: UVec2::from_array(size),
                bit_depth: 32,
                refresh_rate_millihertz: 60_000,
            })
            .collect(),
    }
}

#[test]
fn invalid_settings_survive_window_exit() {
    let path = std::env::temp_dir().join(format!(
        "pvz-guro-options-{}-{}.ron",
        std::process::id(),
        fastrand::u64(..)
    ));
    let mut settings = Settings::open_path(path.clone());
    settings.preferences.music = 0.25;
    settings.save();
    assert_eq!(Settings::open_path(path.clone()).preferences.music, 0.25);

    let damaged = b"(music:";
    fs::write(&path, damaged).unwrap();
    let mut world = options();
    world.insert_resource(Settings::open_path(path.clone()));
    world.spawn((
        Window {
            position: WindowPosition::At(IVec2::new(50, 30)),
            ..default()
        },
        PrimaryWindow,
    ));
    world.run_system_once(save_window_position).unwrap();
    let bytes = fs::read(&path).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(bytes, damaged);
}

#[test]
fn idle_options_skip_redraw() {
    let mut world = options();
    let mut schedule = Schedule::default();
    schedule.add_systems((update, refresh).chain());
    schedule.run(&mut world);
    world.clear_trackers();
    schedule.run(&mut world);
    assert!(
        world
            .query_filtered::<Entity, Changed<OptionsOverlay>>()
            .iter(&world)
            .next()
            .is_none()
    );
    let mut changed = world.query_filtered::<Entity, Changed<ImageNode>>();
    assert!(changed.iter(&world).next().is_none());

    world.spawn((crate::game_window(), PrimaryWindow));
    click(&mut world, Control::Mode);
    click(&mut world, Control::ChooseMode(DisplayMode::Borderless));
    schedule.run(&mut world);
    world.clear_trackers();
    world
        .resource_mut::<Time<Real>>()
        .advance_by(std::time::Duration::from_millis(16));
    schedule.run(&mut world);
    assert!(changed.iter(&world).next().is_none());
    assert!(
        world
            .query_filtered::<Entity, Changed<OptionsOverlay>>()
            .iter(&world)
            .next()
            .is_none()
    );
}

#[test]
fn preview_countdown() {
    use std::time::Duration;
    let mut world = options();
    world.spawn((crate::game_window(), PrimaryWindow));
    let mut schedule = Schedule::default();
    schedule.add_systems((update, refresh).chain());
    world
        .resource_mut::<Time<Real>>()
        .advance_by(Duration::from_millis(378));
    click(&mut world, Control::Mode);
    click(&mut world, Control::ChooseMode(DisplayMode::Borderless));

    for (ms, seconds) in [(0, 15), (999, 15), (1, 14), (13_999, 1), (1, 0)] {
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(ms));
        schedule.run(&mut world);
        let label = world
            .query_filtered::<&Text, With<ConfirmCaption>>()
            .single(&world);

        if seconds == 0 {
            assert!(label.is_err());
        } else {
            assert!(
                label
                    .unwrap()
                    .as_str()
                    .contains(&format!("\n{seconds} 秒后"))
            );
        }
    }
}

#[test]
fn untouched_options_skip_save() {
    let path = std::env::temp_dir().join(format!("pvz-guro-{}.ron", fastrand::u64(..)));
    let mut world = options();
    world.insert_resource(Settings::open_path(path.clone()));
    key(&mut world, KeyCode::Escape);
    let created = path.exists();

    if created {
        fs::remove_file(path).unwrap();
    }
    assert!(!created);
}

#[test]
fn mode_switch_restores_position() {
    let mut world = options();
    world.spawn((monitor_with_modes(&[]), PrimaryMonitor));
    let id = world.spawn((crate::game_window(), PrimaryWindow)).id();
    let position = WindowPosition::At(IVec2::new(77, 88));
    world.get_mut::<Window>(id).unwrap().position = position;

    for mode in [DisplayMode::Borderless, DisplayMode::Windowed] {
        click(&mut world, Control::Mode);
        click(&mut world, Control::ChooseMode(mode));
        click(&mut world, Control::Confirm);
    }
    assert_eq!(world.get::<Window>(id).unwrap().position, position);
}

#[test]
fn windowed_list_fits_desktop() {
    let mut world = options();
    world.spawn((
        monitor_with_modes(&[[1280, 720], [3840, 2160]]),
        PrimaryMonitor,
    ));
    world.spawn((crate::game_window(), PrimaryWindow));
    click(&mut world, Control::Resolution);
    let mut rows = world.query::<&Control>();
    let mut sizes = rows.iter(&world).filter_map(|c| match c {
        Control::ChooseResolution(size) => Some(*size),
        _ => None,
    });
    assert_eq!(sizes.next(), Some([1280, 720]));
    assert_eq!(sizes.next(), None);
}

#[test]
fn first_launch_centers_window() {
    let mut world = options();
    world.resource_mut::<Settings>().preferences.display.size = Some([1440, 900]);
    world.spawn((monitor_with_modes(&[]), PrimaryMonitor));
    let id = world.spawn((crate::game_window(), PrimaryWindow)).id();
    world.run_system_once(apply_preferences).unwrap();
    let window = world.get::<Window>(id).unwrap();
    assert!(!window.visible);
    assert_eq!(window.resolution.physical_size(), UVec2::new(1440, 900));
    assert_eq!(window.position, WindowPosition::At(IVec2::new(240, 90)));
}

#[test]
fn smaller_monitor_fits_saved_window() {
    let mut world = options();
    world.resource_mut::<Settings>().preferences.display.size = Some([3840, 2160]);
    world.spawn((
        monitor_with_modes(&[[1280, 720], [1920, 1080]]),
        PrimaryMonitor,
    ));
    let id = world.spawn((crate::game_window(), PrimaryWindow)).id();
    world.run_system_once(apply_preferences).unwrap();
    let window = world.get::<Window>(id).unwrap();
    assert_eq!(window.resolution.physical_size(), UVec2::new(1280, 720));
    assert_eq!(window.position, WindowPosition::At(IVec2::new(320, 180)));
}

#[test]
fn fullscreen_preserves_position() {
    let mut world = options();
    world.spawn((monitor_with_modes(&[]), PrimaryMonitor));
    let saved = WindowPosition::At(IVec2::new(233, 157));
    let id = world.spawn((crate::game_window(), PrimaryWindow)).id();
    world.get_mut::<Window>(id).unwrap().position = saved;
    world.run_system_once(save_window_position).unwrap();
    let mut window = world.get_mut::<Window>(id).unwrap();
    window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Primary);
    window.position = WindowPosition::At(IVec2::ZERO);
    world.run_system_once(save_window_position).unwrap();
    world.run_system_once(apply_preferences).unwrap();
    assert_eq!(world.get::<Window>(id).unwrap().position, saved);
}

#[test]
fn missing_monitor_recenters_window() {
    let left = IRect::new(-1920, 0, 0, 1040);
    let size = IVec2::new(1296, 759);
    let saved = IVec2::new(-1700, 160);
    assert_eq!(initial_position(left, size, Some(saved)), saved);
    assert_eq!(
        initial_position(left, size, Some(IVec2::new(-1200, 300))),
        IVec2::new(-1296, 281)
    );
    let primary = IRect::new(0, 0, 2560, 1392);
    assert_eq!(
        initial_position(primary, size, Some(saved)),
        IVec2::new(632, 316)
    );
}

#[test]
fn resolution_list_filters_modes() {
    let monitor = monitor_with_modes(&[
        [1280, 800],
        [1024, 576],
        [1920, 1080],
        [1024, 768],
        [1280, 960],
        [1280, 720],
        [3440, 1440],
        [1280, 800],
        [1152, 720],
        [1151, 720],
        [1280, 719],
    ]);
    assert_eq!(
        resolutions(Some(&monitor), [1520, 840]),
        [
            [3440, 1440],
            [1920, 1080],
            [1280, 800],
            [1280, 720],
            [1152, 720]
        ]
    );
    assert_eq!(resolutions(None, [1280, 720]), [[1280, 720]]);
    assert!(resolutions(None, [1024, 576]).is_empty());
}

#[test]
fn scrollbar_keeps_dropdown_open() {
    let mut world = options();
    let list = world
        .run_system_once(
            |mut commands: Commands,
             panel: Single<Entity, With<OptionsPanel>>,
             mut overlay: Single<&mut OptionsOverlay>,
             menu: Res<ReplantedMenu>,
             fonts: Res<MenuFont>| {
                let entries = (80..92)
                    .map(|n| {
                        let size = [n * 16, n * 9];
                        (Control::ChooseResolution(size), resolution_label(size))
                    })
                    .collect();
                let list = spawn_list(
                    &mut commands,
                    *panel,
                    &menu,
                    &fonts,
                    Control::Resolution,
                    Control::ChooseResolution([1280, 720]),
                    entries,
                );
                overlay.list = Some(list);
                list
            },
        )
        .unwrap();
    let &DropdownViewport(viewport) = world.get::<DropdownViewport>(list).unwrap();
    let (bar, parent) = world
        .query::<(&Scrollbar, &ChildOf)>()
        .single(&world)
        .unwrap();
    assert_eq!(bar.target, viewport);
    assert_eq!(bar.orientation, ControlOrientation::Vertical);
    assert_eq!(parent.parent(), list);

    // 滚动条位于列表内，但不属于任何可选行。
    world.entity_mut(list).insert(RelativeCursorPosition {
        cursor_over: true,
        normalized: Some(Vec2::new(0.47, 0.0)),
    });
    world.insert_resource(AccumulatedMouseScroll {
        unit: MouseScrollUnit::Pixel,
        delta: Vec2::new(0.0, -64.0),
    });
    world.run_system_once(scroll_list).unwrap();
    assert_eq!(world.get::<ScrollPosition>(viewport).unwrap().y, 64.0);
    left_click(&mut world);
    assert!(world.get_entity(list).is_ok());
    click(&mut world, Control::Close);
    assert!(world.get_entity(list).is_err());
    assert!(world.query::<&OptionsOverlay>().single(&world).is_ok());
}

#[test]
fn settings_layout_is_stable() {
    let mut world = options();
    let panel = world
        .query_filtered::<&Node, With<OptionsPanel>>()
        .single(&world)
        .unwrap();
    assert_eq!(panel.width, canvas_units(423.0 * SCALE));
    assert_eq!(panel.height, canvas_units(654.0 * SCALE));
    let mut controls = world.query::<(&Control, &Node)>();
    assert_eq!(controls.iter(&world).count(), 11);

    for (control, x, y, w, h) in [
        (Control::Music, 199.0, 122.0, 135.0, 26.0),
        (Control::Effects, 199.0, 149.0, 135.0, 26.0),
        (Control::CursorSpeed, 199.0, 176.0, 135.0, 26.0),
        (Control::Resolution, 197.0, 205.0, 142.0, 34.0),
        (Control::Mode, 197.0, 237.0, 142.0, 34.0),
        (Control::Check(Toggle::Vibration), 288.0, 269.0, 32.0, 29.0),
        (Control::Check(Toggle::VSync), 288.0, 298.0, 32.0, 29.0),
        (Control::Check(Toggle::Shake), 288.0, 327.0, 32.0, 29.0),
        (
            Control::Check(Toggle::HighContrast),
            288.0,
            356.0,
            32.0,
            29.0,
        ),
        (Control::Check(Toggle::HalfSpeed), 288.0, 385.0, 32.0, 29.0),
        (Control::Close, 30.0, 537.0, 360.0, 100.0),
    ] {
        let (_, node) = controls.iter(&world).find(|(c, _)| **c == control).unwrap();
        assert_eq!(
            [node.left, node.top, node.width, node.height],
            [x, y, w, h].map(|v| canvas_units(v * SCALE))
        );
    }
}

#[test]
fn dropdown_consumes_shortcuts() {
    let mut world = options();
    click(&mut world, Control::Mode);
    key(&mut world, KeyCode::Enter);
    key(&mut world, KeyCode::Space);
    assert!(
        world
            .query::<&OptionsOverlay>()
            .single(&world)
            .unwrap()
            .list
            .is_some()
    );
    key(&mut world, KeyCode::Escape);
    assert!(
        world
            .query::<&OptionsOverlay>()
            .single(&world)
            .unwrap()
            .list
            .is_none()
    );
    key(&mut world, KeyCode::Escape);
    assert_eq!(world.query::<&OptionsOverlay>().iter(&world).count(), 0);
}

#[test]
fn shortcuts_ignore_hovered_actions() {
    for shortcut in [
        KeyCode::Enter,
        KeyCode::NumpadEnter,
        KeyCode::Space,
        KeyCode::Escape,
    ] {
        let mut world = options();
        hover(&mut world, Control::Check(Toggle::VSync));
        world.init_resource::<Messages<UiSound>>();
        key(&mut world, shortcut);
        assert_eq!(world.query::<&OptionsOverlay>().iter(&world).count(), 0);
        assert!(world.resource::<Settings>().preferences.vsync);
        assert!(
            world
                .resource_mut::<Messages<UiSound>>()
                .drain()
                .eq((shortcut != KeyCode::Escape).then_some(UiSound::UiClick))
        );
    }
}

#[test]
fn controller_reset_stops_slider_drag() {
    let mut world = options();
    let slider = hover(&mut world, Control::Music);
    let left = MouseButton::Left;
    world.entity_mut(slider).insert(RelativeCursorPosition {
        cursor_over: true,
        normalized: Some(Vec2::new(-0.5, 0.0)),
    });
    world.resource_mut::<ButtonInput<MouseButton>>().press(left);
    tick(&mut world);
    assert_eq!(world.resource::<Settings>().preferences.music, 0.0);

    world.resource_mut::<ButtonInput<MouseButton>>().reset(left);
    world
        .get_mut::<RelativeCursorPosition>(slider)
        .unwrap()
        .normalized = Some(Vec2::new(0.5, 0.0));
    tick(&mut world);
    assert_eq!(world.resource::<Settings>().preferences.music, 0.0);
    left_click(&mut world);
    assert_eq!(world.resource::<Settings>().preferences.music, 1.0);
}

#[test]
fn escape_keeps_volume_changes() {
    let mut world = options();

    for control in [Control::Music, Control::Effects] {
        let slider = hover(&mut world, control);
        world
            .get_mut::<RelativeCursorPosition>(slider)
            .unwrap()
            .normalized = Some(Vec2::new(-0.5, 0.0));
        left_click(&mut world);
    }
    key(&mut world, KeyCode::Escape);
    let p = world.resource::<Settings>().preferences;
    assert_eq!((p.music, p.effects), (0.0, 0.0));
}

#[test]
fn shadows_ignore_neighboring_rows() {
    let mut world = options();
    let mut controls = world.query::<(&Control, &Node, &Children)>();
    let mut hits = world.query_filtered::<&Node, With<DialogButtonHit>>();
    let mut previous_bottom = 0.0;

    for control in [Control::Resolution, Control::Mode]
        .into_iter()
        .chain(Toggle::ROWS.map(|(toggle, _)| Control::Check(toggle)))
    {
        let (_, art, children) = controls
            .iter(&world)
            .find(|(item, _, _)| **item == control)
            .unwrap();
        let hit = children
            .iter()
            .find_map(|id| hits.get(&world, id).ok())
            .unwrap();
        assert!(matches!(art.height, Val::Vh(h) if h > 0.));
        let (Val::Vh(y), Val::Vh(offset), Val::Vh(height)) = (art.top, hit.top, hit.height) else {
            panic!("expected canvas units");
        };
        assert!(y + offset >= previous_bottom);
        previous_bottom = y + offset + height;
    }
}

#[test]
fn display_mode_hover_tints_text() {
    let mut world = options();
    let mode = hover(&mut world, Control::Mode);
    let background = world.get::<BackgroundColor>(mode).unwrap();
    assert_eq!(background.to_srgba().alpha, 0.0);
    let (_, color) = world
        .query::<(&DropdownLabel, &TextColor)>()
        .iter(&world)
        .find(|(DropdownLabel(control), _)| *control == Control::Mode)
        .unwrap();
    assert_eq!(*color, TextColor(Color::WHITE));
}

#[test]
fn confirm_hover_keeps_shadow() {
    let mut world = options();
    world.insert_resource(State::new(Screen::Menu));
    let style = |world: &mut World| {
        let (text, shadow) = world
            .query::<(&TextColor, &TextShadow)>()
            .single(world)
            .unwrap();
        (*text, shadow.color)
    };
    let paint = crate::replanted_menu::update_dialog_art;
    world.run_system_once(paint).unwrap();
    let (normal, shadow) = style(&mut world);

    hover(&mut world, Control::Close);
    world.run_system_once(paint).unwrap();
    let (highlight, hover_shadow) = style(&mut world);
    assert_ne!(normal, highlight);
    assert_eq!(shadow, hover_shadow);
    world.clear_trackers();
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    tick(&mut world);
    world.run_system_once(refresh).unwrap();
    world.run_system_once(paint).unwrap();
    assert!(
        world
            .query_filtered::<Entity, Changed<TextShadow>>()
            .iter(&world)
            .next()
            .is_none()
    );
    let offset = world
        .query_filtered::<&UiTransform, With<TextShadow>>()
        .single(&world)
        .unwrap();
    assert_eq!(
        offset.translation,
        Val2::new(canvas_units(0.0), canvas_units(CANVAS_HEIGHT / 600.0))
    );
    let stone = world
        .query_filtered::<&UiTransform, With<StoneFace>>()
        .single(&world)
        .unwrap();
    assert_eq!(stone.translation, Val2::ZERO);
}

#[test]
fn drag_out_cancels_close() {
    let mut world = options();
    let mut images = Assets::<Image>::default();
    let normal = images.add(Image::default());
    let pressed = images.add(Image::default());
    world.resource_mut::<ReplantedMenu>().options.back = [normal.clone(), pressed.clone()];
    let button = hover(&mut world, Control::Close);
    let face = world
        .query_filtered::<Entity, With<StoneFace>>()
        .single(&world)
        .unwrap();
    assert_eq!(world.get::<ImageNode>(face).unwrap().image, normal);
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    tick(&mut world);
    world.run_system_once(refresh).unwrap();
    assert_eq!(world.get::<ImageNode>(face).unwrap().image, pressed);
    assert!(matches!(
        world.get::<DialogButtonLook>(button),
        Some(DialogButtonLook::Pressed)
    ));
    hover(&mut world, Control::Mode);
    assert_eq!(world.get::<ImageNode>(face).unwrap().image, normal);
    assert!(matches!(
        world.get::<DialogButtonLook>(button),
        Some(DialogButtonLook::Normal)
    ));
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    tick(&mut world);
    assert!(world.get_entity(button).is_ok());
    click(&mut world, Control::Close);
    assert_eq!(world.query::<&OptionsOverlay>().iter(&world).count(), 0);
}

#[test]
fn toggles_round_trip() {
    let mut world = options();
    let display = world.spawn((Window::default(), PrimaryWindow)).id();

    for (toggle, _) in Toggle::ROWS {
        let before = *toggle.setting(&mut world.resource_mut::<Settings>().preferences);
        click(&mut world, Control::Check(toggle));
        let saved = ron::ser::to_string(&world.resource::<Settings>().preferences).unwrap();
        let mut p: Preferences = ron::from_str(&saved).unwrap();
        assert_eq!(*toggle.setting(&mut p), !before);
    }
    assert_eq!(
        world.get::<Window>(display).unwrap().present_mode,
        PresentMode::AutoNoVsync
    );
}

#[test]
fn cursor_speed_preserves_volume() {
    let mut world = options();
    let slider = hover(&mut world, Control::CursorSpeed);
    world
        .get_mut::<RelativeCursorPosition>(slider)
        .unwrap()
        .normalized = Some(Vec2::new(-0.5, 0.));
    click(&mut world, Control::CursorSpeed);
    let p = world.resource::<Settings>().preferences;
    assert_eq!(p.cursor_speed, 0.);
    assert_eq!((p.music, p.effects), (1., 1.));
}

#[test]
fn display_rollback_keeps_options() {
    for timeout in [false, true] {
        let mut world = options();
        let saved = Display {
            mode: DisplayMode::Windowed,
            size: Some([3840, 2160]),
        };
        world.resource_mut::<Settings>().preferences.display = saved;
        world.spawn((monitor_with_modes(&[[1920, 1080]]), PrimaryMonitor));
        let window = world.spawn((crate::game_window(), PrimaryWindow)).id();
        world.run_system_once(apply_preferences).unwrap();
        let original = world.get::<Window>(window).unwrap();
        let size = original.physical_size();
        let position = original.position;
        click(&mut world, Control::Mode);
        click(&mut world, Control::ChooseMode(DisplayMode::Borderless));
        // 模拟系统切换无边框后发回的窗口变化。
        {
            let mut preview = world.get_mut::<Window>(window).unwrap();
            preview.position = WindowPosition::At(IVec2::ZERO);
            preview.resolution.set_physical_resolution(1920, 1080);
        }
        key(&mut world, KeyCode::Enter);
        key(&mut world, KeyCode::Space);
        assert!(matches!(
            world.get::<Window>(window).unwrap().mode,
            WindowMode::BorderlessFullscreen(_)
        ));

        if timeout {
            world
                .resource_mut::<Time<Real>>()
                .advance_by(std::time::Duration::from_secs(15));
            tick(&mut world);
        } else {
            key(&mut world, KeyCode::Escape);
        }
        assert_eq!(
            world.get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );
        assert_eq!(world.resource::<Settings>().preferences.display, saved);
        let restored = world.get::<Window>(window).unwrap();
        assert_eq!(restored.physical_size(), size);
        assert_eq!(restored.position, position);
        assert!(
            world
                .query::<&OptionsOverlay>()
                .single(&world)
                .unwrap()
                .confirmation
                .is_none()
        );
    }
}

#[test]
fn cancel_preserves_fullscreen_video_mode() {
    let mut world = options();
    let mut monitor = monitor_with_modes(&[[1920, 1080], [1920, 1080]]);
    monitor
        .video_modes
        .last_mut()
        .unwrap()
        .refresh_rate_millihertz = 144_000;
    world.spawn((monitor, PrimaryMonitor));
    world.resource_mut::<Settings>().preferences.display.mode = DisplayMode::Fullscreen;
    let mode = WindowMode::Fullscreen(MonitorSelection::Current, VideoModeSelection::Current);
    let window = world
        .spawn((
            Window {
                mode,
                resolution: UVec2::new(1920, 1080).into(),
                ..default()
            },
            PrimaryWindow,
        ))
        .id();
    click(&mut world, Control::Mode);
    click(&mut world, Control::ChooseMode(DisplayMode::Borderless));
    click(&mut world, Control::Cancel);
    assert_eq!(world.get::<Window>(window).unwrap().mode, mode);
}

#[test]
fn windowed_preview_fits_smaller_monitor() {
    let mut world = options();
    world.resource_mut::<Settings>().preferences.display = Display {
        mode: DisplayMode::Borderless,
        size: Some([3840, 2160]),
    };
    world.spawn((monitor_with_modes(&[[1920, 1080]]), PrimaryMonitor));
    let window = world.spawn((crate::game_window(), PrimaryWindow)).id();
    world.run_system_once(apply_preferences).unwrap();
    click(&mut world, Control::Mode);
    click(&mut world, Control::ChooseMode(DisplayMode::Windowed));
    assert_eq!(
        world.get::<Window>(window).unwrap().physical_size(),
        crate::DEFAULT_WINDOW_SIZE
    );
    click(&mut world, Control::Confirm);
    assert_eq!(
        world.resource::<Settings>().preferences.display.size,
        Some(crate::DEFAULT_WINDOW_SIZE.to_array())
    );
}

#[test]
fn fixed_window_allows_mode_changes() {
    let mut world = options();
    let display = world.spawn((crate::game_window(), PrimaryWindow)).id();
    world.spawn((
        monitor_with_modes(&[[1280, 720], [1280, 800]]),
        PrimaryMonitor,
    ));
    let previous = world
        .get::<Window>(display)
        .unwrap()
        .resolution
        .physical_size();
    let size = [1280, 800];

    for decision in [Control::Cancel, Control::Confirm] {
        click(&mut world, Control::Resolution);
        click(&mut world, Control::ChooseResolution(size));
        assert_eq!(
            world
                .get::<Window>(display)
                .unwrap()
                .resolution
                .physical_size()
                .to_array(),
            size
        );
        click(&mut world, decision);
        let window = world.get::<Window>(display).unwrap();
        assert!(!window.resizable && !window.enabled_buttons.maximize);
        assert!(window.enabled_buttons.minimize && window.enabled_buttons.close);
        let expected = if decision == Control::Confirm {
            size
        } else {
            previous.to_array()
        };
        assert_eq!(
            world
                .get::<Window>(display)
                .unwrap()
                .resolution
                .physical_size()
                .to_array(),
            expected
        );
        let saved = (decision == Control::Confirm).then_some(size);
        assert_eq!(world.resource::<Settings>().preferences.display.size, saved);
    }
    click(&mut world, Control::Mode);
    click(&mut world, Control::ChooseMode(DisplayMode::Borderless));
    click(&mut world, Control::Confirm);
    let resolution = hover(&mut world, Control::Resolution);
    let frame = world.get::<ImageNode>(resolution).unwrap();
    assert_eq!(frame.color.to_srgba().alpha, 0.5);
    let (_, color) = world
        .query::<(&DropdownLabel, &TextColor)>()
        .iter(&world)
        .find(|(DropdownLabel(control), _)| *control == Control::Resolution)
        .unwrap();
    assert_eq!(*color, TextColor(DROPDOWN_LABEL.with_alpha(0.5)));
    left_click(&mut world);
    assert!(
        world
            .query::<&OptionsOverlay>()
            .single(&world)
            .unwrap()
            .list
            .is_none()
    );
    assert!(matches!(
        world.get::<Window>(display).unwrap().mode,
        WindowMode::BorderlessFullscreen(_)
    ));
}
