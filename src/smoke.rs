use crate::{
    Screen,
    menu::{self, MenuAction, MenuCursor, menu_input, update_title_button},
    player_menu, profiles, replanted_help, replanted_menu, replanted_options, title_sod,
};
use bevy::{
    prelude::*,
    text::{EditableText, TextLayoutInfo},
    time::TimeUpdateStrategy,
    ui::{RelativeCursorPosition, UiGlobalTransform, UiSystems},
    window::PrimaryWindow,
};
use std::time::Duration;

#[derive(Default, Resource)]
struct SmokeTest {
    stage: SmokeStage,
    updates: u32,
    player_cursor: Option<Vec2>,
    original_cursor: Option<Vec2>,
    name_glyph_y: Option<f32>,
}

#[derive(Default)]
enum SmokeStage {
    #[default]
    Title,
    TitleHover,
    TitleHovered,
    TitlePressed,
    TitleCrossed,
    TitleBackgroundPressed,
    TitleStart,
    TitleStartPressed,
    TitleReleased,
    Players {
        step: usize,
        pressed: bool,
    },
    Locked {
        index: usize,
        step: u8,
    },
    Menu,
    StartPressed,
    Notice,
    NoticePressed,
    BackToMenu,
    HelpPressed,
    HelpOpened,
    HelpClosed,
    AfterHelp,
    FlowerPressed,
    FlowerReleased,
    OptionsPressed,
    OptionsOpened,
    OptionsClosed,
    QuitPressed,
    CancelQuit,
    ReopenQuit,
    ReopenQuitPressed,
    ConfirmQuit,
    Quit,
}

pub(crate) fn install(app: &mut App) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        160,
    )))
    .init_resource::<MenuCursor>()
    .init_resource::<SmokeTest>()
    .add_systems(PreUpdate, smoke_cursor.before(UiSystems::Focus))
    .add_systems(
        PostUpdate,
        // 模拟点击只在 Bevy 内生效，避免 Winit 移动桌面鼠标指针。
        |test: Res<SmokeTest>, mut window: Single<&mut Window, With<PrimaryWindow>>| {
            window.set_physical_cursor_position(test.original_cursor.map(|p| p.as_dvec2()));
        },
    )
    .add_systems(
        Update,
        smoke_menu
            .before(update_title_button)
            .before(menu_input)
            .before(replanted_help::update_help)
            .run_if(in_state(Screen::Title).or_else(in_state(Screen::Menu))),
    )
    .add_systems(
        Update,
        smoke_players
            .after(smoke_menu)
            .before(menu_input)
            .run_if(in_state(Screen::Menu)),
    );
}

fn smoke_menu(
    mut test: ResMut<SmokeTest>,
    progress: Res<title_sod::TitleProgress>,
    screen: Res<State<Screen>>,
    entrance: Query<&replanted_menu::EntranceMotion>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    buttons: Query<&MenuAction>,
    title_caption: Query<&TextColor, With<menu::MenuLabel>>,
    help: Query<(), With<replanted_help::HelpOverlay>>,
    settings: Query<(), With<replanted_options::OptionsOverlay>>,
    mut exit: MessageWriter<AppExit>,
) {
    let quit_open = || {
        buttons
            .iter()
            .any(|action| *action == MenuAction::ConfirmExit)
    };

    match test.stage {
        SmokeStage::Title => {
            if progress.fraction() >= 1.0 {
                test.stage = SmokeStage::TitleHover;
            }
        }
        SmokeStage::TitleHover => {
            test.stage = SmokeStage::TitleHovered;
        }
        SmokeStage::TitleHovered => {
            assert_eq!(
                *title_caption.single().unwrap(),
                TextColor(Color::srgb_u8(250, 90, 15))
            );
            test.stage = SmokeStage::TitlePressed;
            mouse.press(MouseButton::Left);
        }
        SmokeStage::TitlePressed => {
            test.stage = SmokeStage::TitleCrossed;
            mouse.release(MouseButton::Left);
        }
        SmokeStage::TitleCrossed => {
            assert_eq!(
                *screen.get(),
                Screen::Title,
                "dragging off cancels the click"
            );
            assert_eq!(
                *title_caption.single().unwrap(),
                TextColor(Color::srgb_u8(218, 184, 33))
            );
            test.stage = SmokeStage::TitleBackgroundPressed;
            mouse.press(MouseButton::Left);
        }
        SmokeStage::TitleBackgroundPressed => {
            assert_eq!(*screen.get(), Screen::Title);
            mouse.release(MouseButton::Left);
            test.stage = SmokeStage::TitleStart;
        }
        SmokeStage::TitleStart => {
            assert_eq!(*screen.get(), Screen::Title);
            mouse.press(MouseButton::Left);
            test.stage = SmokeStage::TitleStartPressed;
        }
        SmokeStage::TitleStartPressed => {
            assert_eq!(*screen.get(), Screen::Title);
            mouse.release(MouseButton::Left);
            test.stage = SmokeStage::TitleReleased;
        }
        SmokeStage::TitleReleased => {
            assert_eq!(*screen.get(), Screen::Menu);

            if entrance.iter().any(|motion| motion.opening()) {
                return;
            }
            test.stage = SmokeStage::Players {
                step: 0,
                pressed: false,
            };
        }
        SmokeStage::Players { .. } => {}
        SmokeStage::Locked { index, step } => {
            let open = buttons.iter().any(|action| *action == MenuAction::Dismiss);
            assert_eq!(
                open,
                matches!(step, 2 | 3),
                "locked mode {index} step {step}"
            );

            match step {
                0 | 2 => mouse.press(MouseButton::Left),
                1 | 3 => mouse.release(MouseButton::Left),
                _ => {}
            }
            test.stage = if step < 4 {
                SmokeStage::Locked {
                    index,
                    step: step + 1,
                }
            } else if index < 2 {
                SmokeStage::Locked {
                    index: index + 1,
                    step: 0,
                }
            } else {
                println!("All three locked mode notices opened and closed.");
                SmokeStage::Menu
            }
        }
        SmokeStage::Menu => {
            test.stage = SmokeStage::StartPressed;
            mouse.press(MouseButton::Left);
        }
        SmokeStage::StartPressed => {
            test.stage = SmokeStage::Notice;
            mouse.release(MouseButton::Left);
        }
        SmokeStage::Notice => {
            assert_eq!(*screen.get(), Screen::Menu);
            assert_eq!(
                buttons
                    .iter()
                    .filter(|action| **action == MenuAction::Dismiss)
                    .count(),
                1
            );
            test.stage = SmokeStage::NoticePressed;
            mouse.press(MouseButton::Left);
        }
        SmokeStage::NoticePressed => {
            test.stage = SmokeStage::BackToMenu;
            mouse.release(MouseButton::Left);
        }
        SmokeStage::BackToMenu => {
            assert_eq!(*screen.get(), Screen::Menu);
            assert!(!buttons.iter().any(|action| *action == MenuAction::Dismiss));
            println!("Adventure notice passed: open, confirm and stay in the lobby.");
            test.stage = SmokeStage::HelpPressed;
            test.updates = 0;
            mouse.press(MouseButton::Left);
        }
        SmokeStage::HelpPressed => {
            test.stage = SmokeStage::HelpOpened;
            mouse.release(MouseButton::Left);
        }
        SmokeStage::HelpOpened => {
            assert!(!help.is_empty(), "help panel did not open");
            test.stage = SmokeStage::HelpClosed;
            mouse.press(MouseButton::Left);
            keys.press(KeyCode::Escape);
        }
        SmokeStage::HelpClosed => {
            assert!(help.is_empty(), "Escape did not close help");
            keys.release(KeyCode::Escape);
            mouse.release(MouseButton::Left);
            test.stage = SmokeStage::AfterHelp;
        }
        SmokeStage::AfterHelp => {
            assert!(!quit_open(), "closing help clicked through to the lobby");
            test.stage = SmokeStage::FlowerPressed;
            mouse.press(MouseButton::Left);
        }
        SmokeStage::FlowerPressed => {
            test.stage = SmokeStage::FlowerReleased;
            mouse.release(MouseButton::Left);
        }
        SmokeStage::FlowerReleased => {
            assert!(!quit_open(), "flower click opened quit");
            assert!(!buttons.iter().any(|action| matches!(
                action,
                MenuAction::Flower(replanted_menu::FlowerSlot::Right)
            )));
            println!("Help and flower clicks did not reach the exit button.");
            test.stage = SmokeStage::OptionsPressed;
            mouse.press(MouseButton::Left);
        }
        SmokeStage::OptionsPressed => {
            test.stage = SmokeStage::OptionsOpened;
            mouse.release(MouseButton::Left);
        }
        SmokeStage::OptionsOpened => {
            assert!(!settings.is_empty(), "settings did not open");
            keys.press(KeyCode::Escape);
            test.stage = SmokeStage::OptionsClosed;
        }
        SmokeStage::OptionsClosed => {
            assert!(settings.is_empty(), "Escape did not close settings");
            keys.release(KeyCode::Escape);
            test.stage = SmokeStage::QuitPressed;
            mouse.press(MouseButton::Left);
        }
        SmokeStage::QuitPressed => {
            test.stage = SmokeStage::CancelQuit;
            mouse.release(MouseButton::Left);
        }
        SmokeStage::CancelQuit => {
            assert!(quit_open(), "quit confirmation did not open");
            keys.press(KeyCode::Escape);
            test.stage = SmokeStage::ReopenQuit;
        }
        SmokeStage::ReopenQuit => {
            assert!(!quit_open(), "Escape did not close quit confirmation");
            keys.release(KeyCode::Escape);
            mouse.press(MouseButton::Left);
            test.stage = SmokeStage::ReopenQuitPressed;
        }
        SmokeStage::ReopenQuitPressed => {
            assert!(!quit_open(), "quit opened before release");
            mouse.release(MouseButton::Left);
            test.stage = SmokeStage::ConfirmQuit;
        }
        SmokeStage::ConfirmQuit => {
            assert!(quit_open(), "quit confirmation did not reopen");
            keys.press(KeyCode::Enter);
            test.stage = SmokeStage::Quit;
            println!("Quit dialog passed: open, cancel, reopen and confirm.");
        }
        _ => {
            test.updates += 1;

            if test.updates > 30 {
                eprintln!("The startup or main menu did not process its input");
                exit.write(AppExit::error());
            }
        }
    }
}

fn smoke_cursor(mut test: ResMut<SmokeTest>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    // 按 1280×720 界面上的坐标点击，让 Bevy 执行实际的命中检测。
    let scale = window.resolution.physical_size().as_vec2() / Vec2::new(1280., 720.);
    let point = |x, y| Some(Vec2::new(x, y) * scale);
    let position = match test.stage {
        SmokeStage::TitleHover
        | SmokeStage::TitleHovered
        | SmokeStage::TitleStart
        | SmokeStage::TitleStartPressed => point(640., 670.),
        SmokeStage::TitlePressed
        | SmokeStage::TitleCrossed
        | SmokeStage::TitleBackgroundPressed => point(640., 360.),
        SmokeStage::Locked { index, step } if step < 2 => {
            let (x, y) = [(973., 280.), (956., 378.), (956., 467.)][index];
            point(x, y)
        }
        SmokeStage::Locked { .. } | SmokeStage::Notice | SmokeStage::NoticePressed => {
            point(640., 451.)
        }
        SmokeStage::Menu | SmokeStage::StartPressed => point(979., 155.),
        SmokeStage::BackToMenu | SmokeStage::HelpPressed => point(1107., 647.),
        SmokeStage::HelpOpened | SmokeStage::HelpClosed => point(1193., 638.),
        // 右侧花瓣与退出按钮重叠，先摘花才能点击下层。
        SmokeStage::AfterHelp | SmokeStage::FlowerPressed => point(1204., 617.),
        SmokeStage::FlowerReleased | SmokeStage::OptionsPressed => point(1026., 614.),
        SmokeStage::OptionsClosed
        | SmokeStage::QuitPressed
        | SmokeStage::ReopenQuit
        | SmokeStage::ReopenQuitPressed => point(1193., 638.),
        _ => test.player_cursor,
    };
    test.original_cursor = window.physical_cursor_position();

    if let Some(position) = position {
        window.set_physical_cursor_position(Some(position.as_dvec2()));
    }
}

fn smoke_players(
    mut test: ResMut<SmokeTest>,
    players: Res<profiles::Profiles>,
    entrance: Query<&replanted_menu::EntranceMotion>,
    sign: Query<&Text, With<player_menu::PlayerName>>,
    sign_tint: Query<(&replanted_menu::MenuTextTint, &TextColor)>,
    dialogs: Query<(), With<player_menu::PlayerDialog>>,
    controls: Query<(Entity, &player_menu::Action)>,
    menu_controls: Query<(Entity, &MenuAction)>,
    stones: Query<(Entity, &ChildOf), With<replanted_menu::DialogButtonHit>>,
    geometry: Query<(&ComputedNode, &UiGlobalTransform, &RelativeCursorPosition)>,
    focus: Res<bevy::input_focus::InputFocus>,
    fields: Query<(Entity, &EditableText, &TextLayoutInfo), With<player_menu::NameField>>,
    window: Single<Entity, With<PrimaryWindow>>,
    mut ime: MessageWriter<bevy::window::Ime>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
) {
    use player_menu::Action;
    let SmokeTest {
        stage,
        player_cursor,
        name_glyph_y,
        updates,
        ..
    } = &mut *test;
    let SmokeStage::Players { step, pressed } = stage else {
        return;
    };
    const FIRST: &str = "11向日葵";
    const SECOND: &str = "豌豆";
    enum Probe {
        Field,
        Type(&'static str),
        EmptyName,
        Button(Action),
        Sign(&'static str),
    }
    let actions = [
        Probe::Button(Action::Confirm),
        Probe::EmptyName,
        Probe::Button(Action::Confirm),
        Probe::Field,
        Probe::Type("1"),
        Probe::Type("1"),
        Probe::Type("向日葵"),
        Probe::Button(Action::Confirm),
        Probe::Sign(FIRST),
        Probe::Button(Action::Create),
        Probe::Field,
        Probe::Type(SECOND),
        Probe::Button(Action::Confirm),
        Probe::Sign(SECOND),
        Probe::Button(Action::Choose(FIRST.into())),
        Probe::Button(Action::Delete),
        Probe::Button(Action::Cancel),
        Probe::Button(Action::Cancel),
        Probe::Sign(SECOND),
        Probe::Button(Action::Choose(FIRST.into())),
        Probe::Button(Action::Confirm),
    ];

    if let Ok((_, field, layout)) = fields.single()
        && let Some(glyph) = layout.glyphs.first()
    {
        let y = glyph.position.y - field.viewport.offset.y;
        assert!(
            (*name_glyph_y.get_or_insert(y) - y).abs() < 0.01,
            "The first glyph moved vertically while editing the player name"
        );
    }
    let target = match actions.get(*step) {
        Some(Probe::Type(name)) => {
            let (field, ..) = fields.single().expect("name field must exist");
            assert!(
                focus.get() == Some(field),
                "name field did not receive focus"
            );
            ime.write(bevy::window::Ime::Commit {
                window: *window,
                value: (*name).into(),
            });
            *step += 1;
            return;
        }
        Some(Probe::EmptyName) => {
            assert!(players.active().is_none());
            assert!(
                fields.is_empty(),
                "submitting an empty name must open an error dialog"
            );
            *step += 1;
            return;
        }
        Some(Probe::Field) => {
            if player_cursor.is_none() {
                *name_glyph_y = None;
            }
            let (field, ..) = fields.single().expect("name field must exist");
            field
        }
        Some(Probe::Sign(name)) => {
            assert!(dialogs.is_empty());
            assert_eq!(players.active(), Some(*name));

            if entrance.iter().any(|motion| !motion.settled()) {
                return;
            }
            menu_controls
                .iter()
                .find_map(|(entity, action)| (*action == MenuAction::Players).then_some(entity))
                .expect("missing player sign")
        }
        Some(Probe::Button(action)) => {
            match action {
                Action::Choose(_) | Action::Delete | Action::Cancel => assert_eq!(
                    players.active(),
                    Some(SECOND),
                    "a pending selection must not switch the active profile"
                ),
                _ => {}
            }
            controls
                .iter()
                .find_map(|(entity, candidate)| (candidate == action).then_some(entity))
                .unwrap_or_else(|| panic!("missing player control at step {step}: {action:?}"))
        }
        None => {
            assert!(dialogs.is_empty());
            assert_eq!(players.active(), Some(FIRST));
            assert_eq!(players.names().len(), 2);
            assert_eq!(sign.single().unwrap().as_str(), FIRST);
            *stage = SmokeStage::Locked { index: 0, step: 0 };
            println!(
                "Player dialogs passed: button hit testing, empty-name retry, input baseline, IME, creation, switching, and deletion cancellation."
            );
            return;
        }
    };
    let stone = stones
        .iter()
        .find_map(|(entity, parent)| (parent.parent() == target).then_some(entity));
    let (node, transform, hit) = geometry
        .get(stone.unwrap_or(target))
        .unwrap_or_else(|error| panic!("missing player control geometry at step {step}: {error}"));

    if player_cursor.is_none() {
        if node.size().min_element() <= 0.0 {
            *updates += 1;
            assert!(
                *updates <= 30,
                "player control did not finish layout at step {step}"
            );
            return;
        }
        *updates = 0;
        // 测试点取在父按钮下边界之外、可见石板之内。
        let y = if stone.is_some() {
            node.size().y * 0.39
        } else {
            0.0
        };
        let point = transform.affine().transform_point2(Vec2::new(0.0, y));

        if stone.is_some() {
            let (wrapper, wrapper_transform, _) = geometry.get(target).unwrap();
            assert!(!wrapper.contains_point(*wrapper_transform, point));
        }
        *player_cursor = Some(point);
        return;
    }
    assert!(
        hit.cursor_over(),
        "player control was not hit at step {step}"
    );

    if matches!(actions.get(*step), Some(Probe::Sign(_))) && !*pressed {
        if *updates == 0 {
            *updates = 1;
            return;
        }
        assert!(
            sign_tint.iter().any(|(label, color)| {
                label.action == MenuAction::Players
                    && *color == TextColor(replanted_menu::MENU_HIGHLIGHT)
            }),
            "player sign did not highlight"
        );
    }
    if *pressed {
        mouse.release(MouseButton::Left);
        *player_cursor = None;
        *step += 1;
    } else {
        mouse.press(MouseButton::Left);
    }
    *pressed = !*pressed;
}
