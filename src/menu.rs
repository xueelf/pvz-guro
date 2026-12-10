use std::time::Duration;

use bevy::{
    picking::cursor::EntityCursor,
    prelude::*,
    text::FontSize,
    ui::{ComputedNode, FocusPolicy, RelativeCursorPosition, UiTransform, Val2},
    window::SystemCursorIcon,
};

use crate::{
    Screen,
    loading::TitleFrameReady,
    music::{UiSound, play_ui_sound},
    title_sod::{self, SodArt},
};

const INK: Color = Color::srgb_u8(0x16, 0x13, 0x0f);
pub(crate) const CANVAS_HEIGHT: f32 = 2160.0;
pub(crate) const TITLE_SCALE: f32 = CANVAS_HEIGHT / 600.0;
pub(crate) const SPLASH_TICKS: u32 = 200;
const TITLE_GOLD: Color = Color::srgb_u8(218, 184, 33);
const LOGO_TOP: f32 = 40.0;
const LOGO_BOUNDS: Vec2 = Vec2::new(1_996.134_8, 626.716_2);

pub(crate) fn canvas_units(value: f32) -> Val {
    vh(value * 100.0 / CANVAS_HEIGHT)
}

#[derive(Default, Resource)]
pub(crate) struct MenuFont {
    pub(crate) handle: Handle<Font>,
}

#[derive(Resource)]
pub(crate) struct MenuArt {
    pub splash: Handle<Image>,
    pub title: Handle<Image>,
    pub title_logo: Handle<Image>,
}

#[derive(Component)]
pub(crate) struct MenuBackdrop;

#[derive(Component)]
pub(crate) struct MenuLabel;

#[derive(Component)]
pub(crate) struct SplashLogo;

#[derive(Component)]
pub(crate) struct TitleLogo;

#[derive(Component)]
pub(crate) struct TitleLoadBarHit;

#[derive(Component)]
pub(crate) enum TitleMotion {
    Logo,
    LoadBar,
}

#[derive(Default, Resource)]
pub(crate) struct TitleEntrance {
    elapsed: Duration,
}

impl TitleEntrance {
    pub(crate) fn advance(&mut self, delta: Duration, cover_ready: bool) {
        self.elapsed += delta;

        if !cover_ready {
            self.elapsed = self
                .elapsed
                .min(Duration::from_millis(SPLASH_TICKS as u64 * 10));
        }
    }

    fn elapsed_ticks(&self) -> u32 {
        (self.elapsed.as_millis() / 10) as u32
    }

    pub(crate) fn ticks(&self) -> u32 {
        self.elapsed_ticks().saturating_sub(SPLASH_TICKS)
    }

    pub(crate) fn started(&self) -> bool {
        !self.elapsed.is_zero()
    }

    fn splash_tint(&self) -> Color {
        let tick = self.elapsed_ticks();
        let fade = tick.min(SPLASH_TICKS.saturating_sub(tick)).min(50);
        let value = ((fade * 255 + 25) / 50) as u8;
        Color::srgb_u8(value, value, value)
    }
}

pub(crate) fn spawn_title(
    mut commands: Commands,
    font: Res<MenuFont>,
    art: Res<MenuArt>,
    sod: Res<SodArt>,
) {
    commands.spawn((
        DespawnOnExit(Screen::Loading),
        GlobalZIndex(1),
        FocusPolicy::Block,
        BackgroundColor(Color::BLACK),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        children![(
            SplashLogo,
            ImageNode::new(art.splash.clone()).with_color(Color::BLACK),
            Node {
                height: vh(50.0),
                ..default()
            },
        )],
    ));
    spawn_entry(&mut commands, Some(&art.title), Screen::Title).with_children(|root| {
        root.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: canvas_units(LOGO_TOP),
                width: canvas_units(LOGO_BOUNDS.x),
                height: canvas_units(LOGO_BOUNDS.y),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            UiTransform::from_translation(Val2::new(percent(-50), px(0))),
            TitleMotion::Logo,
            Visibility::Hidden,
        ))
        .with_child((ImageNode::new(art.title_logo.clone()), TitleLogo));
        root.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                bottom: canvas_units(50.0),
                width: canvas_units(1200.0),
                height: canvas_units(200.0),
                ..default()
            },
            UiTransform::from_translation(Val2::new(percent(-50), px(0))),
            TitleMotion::LoadBar,
            Visibility::Hidden,
            FocusPolicy::Block,
        ))
        .with_children(|prompt| {
            title_sod::spawn(prompt, &sod);
            prompt.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: canvas_units((1200.0 - 1_042.432_6) * 0.5 - 1.924_804_7),
                    top: canvas_units((200.0 - 180.0) * 0.5 - 9.999_992),
                    width: canvas_units(1_042.432_6),
                    height: canvas_units(180.0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                TitleLoadBarHit,
                EntityCursor::default(),
                RelativeCursorPosition::default(),
                FocusPolicy::Pass,
                children![(
                    Text::new("载入中……"),
                    TextFont::from_font_size(FontSize::Vh(75.0 * 100.0 / CANVAS_HEIGHT))
                        .with_font(font.handle.clone()),
                    TextColor(TITLE_GOLD),
                    TextShadow {
                        offset: Vec2::new(1.0, 2.0),
                        color: INK,
                    },
                    TextLayout::no_wrap(),
                    MenuLabel,
                )],
            ));
        });
    });
}

pub(crate) fn animate_title(
    mut commands: Commands,
    time: Res<Time>,
    ready: Res<TitleFrameReady>,
    splash: Option<Single<(&ChildOf, &mut ImageNode), (With<SplashLogo>, Without<TitleLogo>)>>,
    mut entrance: ResMut<TitleEntrance>,
    images: Res<Assets<Image>>,
    mut layers: Query<(&TitleMotion, &mut UiTransform, &mut Visibility)>,
    logo: Option<Single<(&ImageNode, &mut Node), (With<TitleLogo>, Without<MenuBackdrop>)>>,
) {
    if !ready.splash_ready() {
        return;
    }
    let cover_ready = ready.cover_ready();
    entrance.advance(time.delta(), cover_ready);

    if let Some(splash) = splash {
        let (parent, mut image) = splash.into_inner();

        if entrance.elapsed_ticks() < SPLASH_TICKS || !cover_ready {
            let tint = entrance.splash_tint();

            if image.color != tint {
                image.color = tint;
            }
            return;
        }
        commands.entity(parent.parent()).despawn();
    }
    let tick = entrance.ticks();

    for (motion, mut transform, mut visibility) in &mut layers {
        visibility.set_if_neq(Visibility::Inherited);
        let y = canvas_units(motion.offset(tick) * TITLE_SCALE);

        if transform.translation.y != y {
            transform.translation.y = y;
        }
    }
    if let Some(logo) = logo {
        let (sprite, mut node) = logo.into_inner();

        if let Some(image) = images.get(&sprite.image) {
            let size = image.size_f32();
            let fitted = size * (LOGO_BOUNDS / size).min_element();
            let width = canvas_units(fitted.x);
            let height = canvas_units(fitted.y);

            if node.width != width || node.height != height {
                node.width = width;
                node.height = height;
            }
        }
    }
}

impl TitleMotion {
    fn offset(&self, tick: u32) -> f32 {
        // 标题图较高，计时到第 19 步时下沿才应进入画面。
        const ENTRY: f32 = 18.5 / 40.0;
        const DROP: f32 = (LOGO_TOP + LOGO_BOUNDS.y) / TITLE_SCALE / (1.0 - ENTRY * ENTRY);
        let (start, end, offset, bounce) = match self {
            Self::Logo => (0, 40, -DROP, 5.0),
            Self::LoadBar => (40, 90, 116.0, -5.0),
        };

        if tick < end {
            let t = tick.saturating_sub(start) as f32 / (end - start) as f32;
            offset * (1.0 - t * t)
        } else {
            bounce * (1.0 - (tick - end).abs_diff(5) as f32 / 5.0).max(0.0)
        }
    }
}

#[test]
fn logo_and_bar_bounce_once() {
    let logo = TitleMotion::Logo;
    let bar = TitleMotion::LoadBar;
    let bottom = |tick| LOGO_TOP + LOGO_BOUNDS.y + logo.offset(tick) * TITLE_SCALE;
    assert!(bottom(0) < 0.0);
    assert!(bottom(18) < 0.0);
    assert!(bottom(19) > 0.0);
    assert_eq!(logo.offset(40), 0.0);
    assert_eq!(logo.offset(45), 5.0);
    assert_eq!(logo.offset(50), 0.0);
    assert_eq!(bar.offset(0), 116.0);
    assert_eq!(bar.offset(40), bar.offset(0));
    assert_eq!(bar.offset(65), 87.0);
    assert_eq!(bar.offset(90), 0.0);
    assert_eq!(bar.offset(95), -5.0);
    assert_eq!(bar.offset(100), 0.0);
    assert_eq!(bar.offset(200), 0.0);
}

pub(crate) fn update_title_button(
    progress: Res<title_sod::TitleProgress>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    surface: Single<
        (
            &RelativeCursorPosition,
            &InheritedVisibility,
            &mut EntityCursor,
        ),
        With<TitleLoadBarHit>,
    >,
    label: Single<(&mut Text, &mut TextColor), With<MenuLabel>>,
    mut pressed: Local<bool>,
    mut next: ResMut<NextState<Screen>>,
    mut audio: Option<MessageWriter<UiSound>>,
) {
    let (mut text, mut color) = label.into_inner();

    if progress.fraction() < 1.0 {
        return;
    }
    let (hit, visible, mut cursor) = surface.into_inner();

    if progress.is_changed() {
        cursor.set_if_neq(EntityCursor::System(SystemCursorIcon::Pointer));
        *text = Text::new("点击开始！");
    }
    let over = visible.get() && hit.cursor_over();
    color.set_if_neq(TextColor(if over {
        Color::srgb_u8(250, 90, 15)
    } else {
        TITLE_GOLD
    }));

    if keys.get_just_pressed().next().is_some() {
        play_ui_sound(&mut audio, UiSound::PlainClick);
        next.set(Screen::Menu);
        return;
    }
    if mouse.just_pressed(MouseButton::Left) {
        *pressed = over;

        if over {
            play_ui_sound(&mut audio, UiSound::PlainClick);
        }
    }
    if mouse.just_released(MouseButton::Left) && std::mem::take(&mut *pressed) && over {
        next.set(Screen::Menu);
    }
}

fn spawn_entry<'a>(
    commands: &'a mut Commands,
    backdrop: Option<&Handle<Image>>,
    screen: Screen,
) -> EntityCommands<'a> {
    let mut root = commands.spawn((
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        FocusPolicy::Pass,
        BackgroundColor(if backdrop.is_some() {
            Color::BLACK
        } else {
            INK
        }),
        DespawnOnExit(screen),
    ));

    if let Some(backdrop) = backdrop {
        root.with_child((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                left: percent(50),
                max_width: canvas_units(4096.0),
                ..default()
            },
            UiTransform::from_translation(Val2::new(percent(-50), px(0))),
            ImageNode::new(backdrop.clone()),
            FocusPolicy::Pass,
            Visibility::Hidden,
            MenuBackdrop,
        ));
    }
    root
}

pub(crate) fn fit_backdrop(
    images: Res<Assets<Image>>,
    mut backgrounds: Query<(&ComputedNode, &mut ImageNode, &mut Visibility), With<MenuBackdrop>>,
) {
    for (node, mut background, mut visibility) in &mut backgrounds {
        let viewport = node.size();
        let Some(image) = images.get(&background.image) else {
            continue;
        };

        if viewport.min_element() <= 0.0 {
            continue;
        }
        let full = image.size_f32();
        let visible = viewport / (viewport / full).max_element();
        let origin = (full - visible).max(Vec2::ZERO) * 0.5;
        let crop = Rect::from_corners(origin, origin + visible);

        if background.rect != Some(crop) {
            background.rect = Some(crop);
        }
        visibility.set_if_neq(Visibility::Inherited);
    }
}
