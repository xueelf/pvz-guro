use bevy::{
    asset::UntypedAssetId,
    prelude::*,
    text::FontSize,
    ui::{FocusPolicy, RelativeCursorPosition, UiTransform, Val2, widget::NodeImageMode},
};

use crate::{
    Screen,
    menu::{CANVAS_HEIGHT, MenuFont, canvas_units, left_button_idle},
    music::{UiSound, play_ui_sound},
    replanted_menu::placed,
};

// 按原图在画布上的宽度平铺草格。
const GRASS_SCALE: f32 = 1387.0 / 1134.0;
const GOLD: Color = Color::srgb_u8(213, 159, 43);
const PRESSED: Color = Color::srgb_u8(255, 237, 90);

#[cfg_attr(test, derive(Default))]
#[derive(Resource)]
pub(crate) struct HelpArt {
    grass: Handle<Image>,
    note: Handle<Image>,
    letter: Handle<Image>,
    back: Handle<Image>,
    back_over: Handle<Image>,
}

impl HelpArt {
    pub(crate) fn load(server: &AssetServer) -> Self {
        Self {
            grass: server.load("menu/help-grass.png"),
            note: server.load("menu/help-note.png"),
            letter: server.load("menu/help-letter.png"),
            back: server.load("menu/back.png"),
            back_over: server.load("menu/back-hover.png"),
        }
    }

    pub(crate) fn dependencies(&self) -> [UntypedAssetId; 5] {
        [
            &self.grass,
            &self.note,
            &self.letter,
            &self.back,
            &self.back_over,
        ]
        .map(|image| image.id().untyped())
    }
}

#[derive(Default, Component)]
pub(crate) struct HelpOverlay {
    hovered: bool,
    pressed: bool,
    fade_elapsed: f32,
}

#[derive(Component)]
pub(crate) struct HelpButton;

#[derive(Component)]
pub(crate) struct HelpCaption;

#[derive(Component)]
pub(crate) struct EntryFade;

fn centered(x: f32, y: f32, width: f32, height: f32) -> Node {
    Node {
        left: percent(50),
        margin: UiRect::left(canvas_units(x - width / 2.0)),
        ..placed(0.0, (CANVAS_HEIGHT - height) / 2.0 - y, width, height)
    }
}

pub(crate) fn spawn(commands: &mut Commands, art: &HelpArt, font: &MenuFont) {
    let fullscreen = || Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        ..default()
    };
    commands
        .spawn((
            fullscreen(),
            GlobalZIndex(2),
            FocusPolicy::Block,
            DespawnOnExit(Screen::Menu),
            HelpOverlay::default(),
            ImageNode::new(art.grass.clone()),
        ))
        .with_children(|panel| {
            panel.spawn((
                centered(70.0, 0.0, 2298.1604, 1525.0),
                ImageNode::new(art.note.clone()).with_color(Color::srgb_u8(205, 198, 187)),
            ));
            panel.spawn((
                centered(-10.0, 0.0, 1888.0, 1174.0),
                ImageNode::new(art.letter.clone()),
            ));
            panel
                .spawn((
                    HelpButton,
                    Node {
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        padding: UiRect::all(canvas_units(20.0)),
                        ..centered(0.0, -956.0, 565.0, 148.0)
                    },
                    ImageNode::new(art.back.clone()).with_color(Color::srgb_u8(173, 199, 204)),
                    RelativeCursorPosition::default(),
                    FocusPolicy::Block,
                ))
                .with_child((
                    HelpCaption,
                    Text::new("主菜单"),
                    TextFont::from_font_size(FontSize::Vh(75.0 * 100.0 / CANVAS_HEIGHT))
                        .with_font(font.handle.clone()),
                    TextColor(GOLD),
                    FocusPolicy::Pass,
                ));
            panel.spawn((
                fullscreen(),
                BackgroundColor(Color::BLACK),
                EntryFade,
                FocusPolicy::Pass,
            ));
        });
}

pub(crate) fn update_help(
    mut commands: Commands,
    art: Res<HelpArt>,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    overlay: Single<(Entity, &mut HelpOverlay, Ref<ComputedNode>, &mut ImageNode)>,
    button: Single<
        (&RelativeCursorPosition, &mut ImageNode),
        (With<HelpButton>, Without<HelpOverlay>),
    >,
    caption: Single<(&mut TextColor, &mut UiTransform), With<HelpCaption>>,
    mut fade: Single<&mut BackgroundColor, With<EntryFade>>,
    mut audio: Option<MessageWriter<UiSound>>,
) {
    let (entity, mut state, node, mut grass) = overlay.into_inner();

    if node.is_changed() && node.size().y > 0.0 {
        grass.image_mode = NodeImageMode::Tiled {
            tile_x: true,
            tile_y: true,
            stretch_value: node.size().y * node.inverse_scale_factor() / CANVAS_HEIGHT
                * GRASS_SCALE,
        };
    }
    if state.fade_elapsed < 1.0 {
        state.fade_elapsed = (state.fade_elapsed + time.delta_secs()).min(1.0);
        let t = state.fade_elapsed;
        **fade =
            BackgroundColor(Color::BLACK.with_alpha(1.0 - t * t * (0.3175962 + 0.6824038 * t)));
    }

    let (cursor, mut image) = button.into_inner();
    let hovered = cursor.cursor_over();
    let pressed = mouse.just_pressed(MouseButton::Left);
    let released = mouse.just_released(MouseButton::Left);

    if keys.just_pressed(KeyCode::Escape) {
        commands.entity(entity).despawn();
        return;
    }
    if state.pressed && left_button_idle(&mouse) {
        state.pressed = false;
    } else if hovered == state.hovered && !pressed && !released {
        return;
    }
    if hovered && !state.hovered {
        play_ui_sound(&mut audio, UiSound::UiHover);
    }
    state.hovered = hovered;

    if pressed {
        state.pressed = hovered;

        if hovered {
            play_ui_sound(&mut audio, UiSound::Tap);
        }
    }
    if released && std::mem::take(&mut state.pressed) && hovered {
        commands.entity(entity).despawn();
        return;
    }

    // BasicButton02 的悬停和按下状态共用贴图，按下时只有文字移动。
    let (mut color, mut transform) = caption.into_inner();
    let (sprite, tint, offset) = match (hovered, state.pressed) {
        (false, _) => (&art.back, GOLD, 0.0),
        (true, false) => (&art.back_over, Color::WHITE, 0.0),
        (true, true) => (&art.back_over, PRESSED, 5.0),
    };
    image.image = sprite.clone();
    *color = TextColor(tint);
    transform.translation = Val2::new(canvas_units(offset), canvas_units(offset));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn ultrawide_centers_return() {
        let mut world = World::new();
        spawn(
            &mut world.commands(),
            &HelpArt::default(),
            &MenuFont::default(),
        );
        world.flush();

        let viewport = Vec2::new(3440.0, 1440.0);
        let horizontal = |v: Val| {
            v.resolve(1.0, viewport.x, viewport, default(), default())
                .unwrap()
        };
        let mut layers = world.query_filtered::<&Node, Or<(With<HelpOverlay>, With<EntryFade>)>>();
        assert_eq!(layers.iter(&world).count(), 2);

        for layer in layers.iter(&world) {
            assert_eq!(horizontal(layer.width), viewport.x);
            assert_eq!(layer.height, percent(100));
        }
        let button = world
            .query_filtered::<&Node, With<HelpButton>>()
            .single(&world)
            .unwrap();
        let center = horizontal(button.left)
            + horizontal(button.margin.left)
            + horizontal(button.width) / 2.0;
        assert!((center - viewport.x / 2.0).abs() < 0.01);
    }

    #[test]
    fn cancel_return_press() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        let art = HelpArt::default();
        spawn(&mut world.commands(), &art, &MenuFont::default());
        world.insert_resource(art);
        world.flush();

        let button = world
            .query_filtered::<Entity, With<RelativeCursorPosition>>()
            .single(&world)
            .unwrap();
        let label = world
            .query_filtered::<Entity, With<Text>>()
            .single(&world)
            .unwrap();
        let mut tick = |over: bool, down: Option<bool>| {
            world
                .get_mut::<RelativeCursorPosition>(button)
                .unwrap()
                .cursor_over = over;
            let mut mouse = world.resource_mut::<ButtonInput<MouseButton>>();
            mouse.clear();

            match down {
                Some(true) => mouse.press(MouseButton::Left),
                Some(false) => mouse.release(MouseButton::Left),
                None => mouse.reset(MouseButton::Left),
            }
            world.run_system_once(update_help).unwrap();
            world.get::<TextColor>(label).map(|TextColor(tint)| *tint)
        };
        assert_eq!(tick(true, Some(false)), Some(Color::WHITE));
        assert_eq!(tick(true, Some(true)), Some(PRESSED));
        assert_eq!(tick(false, Some(false)), Some(GOLD));
        assert_eq!(tick(true, Some(true)), Some(PRESSED));
        assert_eq!(tick(true, None), Some(Color::WHITE));
        assert_eq!(tick(true, Some(true)), Some(PRESSED));
        assert_eq!(tick(true, Some(false)), None);
    }
}
