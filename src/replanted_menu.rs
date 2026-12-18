use std::time::Duration;

use bevy::{
    asset::UntypedAssetId,
    math::Rot2,
    picking::Pickable,
    prelude::*,
    sprite::{BorderRect, SliceScaleMode, TextureSlicer},
    text::{FontSize, FontSource, Justify},
    ui::{
        ComputedUiRenderTargetInfo, FocusPolicy, RelativeCursorPosition, UiTransform, Val2,
        widget::NodeImageMode,
    },
};

use crate::menu::{CANVAS_HEIGHT, MenuAction, MenuCursor, MenuFont, MenuPrompt, canvas_units};
use crate::player_menu::PlayerName;
use crate::replanted_options::OptionsArt;

mod flower_curves;
mod flowers;
mod leaves;
pub(crate) use flowers::{
    FlowerSlot, PluckFlower, animate as animate_flowers, pluck as pluck_flower,
};
pub(crate) use leaves::animate as animate_leaves;

const MENU_WIDTH: f32 = 4096.0;
const TREE_LEFT_BLEED: f32 = 1944.0;
const PLAYER_NAME_COLOR: Color = Color::srgb_u8(255, 245, 200);
pub(crate) const MENU_HIGHLIGHT: Color = Color::srgb_u8(194, 225, 126);
pub(crate) const HOVER_SHADOW: Color = Color::srgba_u8(18, 29, 10, 250);
pub(crate) const DIALOG_GOLD: Color = Color::srgb_u8(224, 187, 98);
const BUTTON_NORMAL: Color = Color::srgb_u8(183, 214, 138);
const BUTTON_HIGHLIGHT: Color = Color::srgb_u8(222, 249, 154);
// Noto Sans SC 在 75 磅时字高为 108.6 个单位，按比例换算，100 单位高的 TMP 标签用 69.05 磅。
pub(crate) const DIALOG_BUTTON_SIZE: f32 = 69.05;

#[cfg_attr(test, derive(Default))]
#[derive(Resource)]
pub(crate) struct ReplantedMenu {
    sky: Handle<Image>,
    clouds: [Handle<Image>; 6],
    flowers: [Handle<Image>; 3],
    leaf: Handle<Image>,
    horizon: Handle<Image>,
    distant_tree: Handle<Image>,
    tree: Handle<Image>,
    dirt: Handle<Image>,
    bushes: Handle<Image>,
    sign: Handle<Image>,
    sign_in: Handle<Image>,
    adventure: Handle<Image>,
    adventure_pressed: Handle<Image>,
    miniature_games: Handle<Image>,
    puzzle: Handle<Image>,
    survival: Handle<Image>,
    dialog_top: Handle<Image>,
    dialog_bottom: Handle<Image>,
    dialog_header: Handle<Image>,
    dialog_button: Handle<Image>,
    edit_box: Handle<Image>,
    engravings: [Handle<Image>; 4],
    dialog_inset: Handle<Image>,
    pub(crate) options: OptionsArt,
    brianne: Handle<Font>,
    dwarven: Handle<Font>,
}

#[derive(Component, Default, PartialEq, Eq)]
pub(crate) enum DialogButtonLook {
    #[default]
    Normal,
    Highlighted,
    Pressed,
}

#[derive(Component)]
pub(crate) struct PressOffset(pub(crate) Vec2);

#[derive(Component)]
pub(crate) struct DialogButtonHit;

pub(crate) fn dialog_button_is_hit(
    fallback: &RelativeCursorPosition,
    children: Option<&Children>,
    stones: &Query<&RelativeCursorPosition, With<DialogButtonHit>>,
) -> bool {
    children
        .and_then(|children| children.iter().find_map(|child| stones.get(child).ok()))
        .unwrap_or(fallback)
        .cursor_over()
}

#[derive(Clone, Copy, Component, PartialEq)]
pub(crate) enum AdventureVisual {
    Normal,
    Highlighted,
    Pressed,
}

#[derive(Clone, Copy, Component)]
pub(crate) struct MenuTextTint {
    pub(crate) action: MenuAction,
    normal: Color,
}

#[derive(Component)]
pub(crate) struct DialogSlices;

#[derive(Component)]
pub(crate) struct DialogFrame {
    top: Entity,
    bottom: Entity,
}

#[derive(Clone, Copy)]
struct CurveKey {
    time: f32,
    coefficients: [f32; 4],
}

fn sample_curve(keys: &[CurveKey], time: f32, initial: f32) -> f32 {
    let end = keys.partition_point(|key| key.time <= time);
    keys[..end].last().map_or(initial, |key| key.sample(time))
}

impl CurveKey {
    const fn new(time: f32, coefficients: [f32; 4]) -> Self {
        Self { time, coefficients }
    }

    const fn hold(time: f32, value: f32) -> Self {
        Self::new(time, [0.0, 0.0, 0.0, value])
    }

    fn sample(&self, time: f32) -> f32 {
        let t = time - self.time;
        let [a, b, c, d] = self.coefficients;
        ((a * t + b) * t + c) * t + d
    }
}

#[derive(Component)]
pub(crate) struct CloudOrbit {
    radius: f32,
    start: f32,
    end: f32,
    elapsed: f32,
    duration: f32,
    size: Vec2,
}

impl CloudOrbit {
    fn new(radius: f32, frames: u32, size: Vec2) -> Self {
        // 沿用宽屏天空的旋转中心，六条轨道都按每秒 0.5 帧播放。
        let edge = (MENU_WIDTH + size.length()) * 0.5;
        let duration = frames as f32 * 2.0;
        let delay = fastrand::i32(-6000..=2000) as f32;
        Self {
            radius,
            start: -((edge + 500.0) / radius).asin(),
            end: ((edge - 500.0) / radius).asin(),
            elapsed: if delay < 0.0 {
                -delay / 6000.0 * duration
            } else {
                -delay * 0.01
            },
            duration,
            size,
        }
    }

    fn advance(&mut self, delta: f32) {
        self.elapsed += delta;

        if self.elapsed >= self.duration {
            self.elapsed -= self.duration + fastrand::u32(2000..=4000) as f32 * 0.01;
        }
    }

    fn pose(&self) -> (Vec2, Rot2) {
        let angle = self
            .start
            .lerp(self.end, self.elapsed.max(0.0) / self.duration);
        let center = Vec2::new(
            -500.0 - self.radius * angle.sin(),
            4110.0 - self.radius * angle.cos(),
        );
        (center - self.size * 0.5, Rot2::radians(-angle))
    }
}

#[derive(Component, Clone, Copy)]
pub(crate) enum EntranceTrack {
    Ground,
    Tree,
    Grave,
    Sign,
    SignIn,
}

// SelectorScreen.reanim 以 100 Hz 计时，anim_open 和 anim_sign 按每秒 30 帧播放。
const OPEN_TICKS: u32 = (13u32 * 100).div_ceil(30);
const END_TICKS: u32 = OPEN_TICKS + (28u32 * 100).div_ceil(30);

#[derive(Component, Default)]
pub(crate) struct EntranceMotion {
    elapsed: Duration,
}

impl EntranceMotion {
    fn ticks(&self) -> u32 {
        (self.elapsed.as_millis() / 10) as u32
    }

    pub(crate) fn opening(&self) -> bool {
        self.ticks() < OPEN_TICKS
    }

    pub(crate) fn settled(&self) -> bool {
        self.ticks() >= END_TICKS
    }

    fn advance(&mut self, delta: Duration, has_player: bool) -> bool {
        if self.settled() || (!self.opening() && !has_player) {
            return false;
        }
        self.elapsed += delta;

        if !has_player && !self.opening() {
            self.elapsed = Duration::from_millis(u64::from(OPEN_TICKS) * 10);
            return true;
        }
        false
    }
}

impl EntranceTrack {
    fn start(self) -> (UiTransform, Self) {
        (
            UiTransform::from_translation(Val2::new(px(0), canvas_units(self.offset(0)))),
            self,
        )
    }

    pub(crate) fn offset(self, tick: u32) -> f32 {
        // 年度版轨迹以 600 像素高的画面为基准，动画结束时仍落在宽屏布局的原位。
        const GROUND: [f32; 13] = [
            310., 305., 300., 295., 290., 285., 280., 275., 270., 265., 260., 255., 250.,
        ];
        const TREE: [f32; 13] = [
            0., -6.5, -13.2, -19.8, -26.5, -33.2, -39.8, -46.5, -53.2, -59.8, -66.5, -73.2, -79.8,
        ];
        const GRAVE: [f32; 13] = [
            600., 553.4, 506.8, 460.3, 413.7, 367.1, 320.5, 273.9, 227.3, 180.7, 134.2, 87.6, 41.,
        ];
        const SIGN: [f32; 28] = [
            -180.9, -159.7, -138.4, -117.2, -95.9, -74.6, -53.4, -32.2, -10.9, -8.5, -6.2, -3.9,
            -5.3, -6.5, -7.9, -8.9, -9.9, -10.9, -10.0, -9.1, -8.3, -7.4, -6.6, -7.1, -7.5, -8.,
            -8., -8.,
        ];
        const SIGN_IN: [f32; 28] = [
            -98., -73.7, -49.4, -25., -0.7, 23.5, 47.8, 72.2, 96.5, 120.8, 125.8, 130.8, 135.8,
            132.8, 129.8, 126.8, 125.6, 124.4, 123.2, 122., 120.8, 124.5, 128.2, 131.8, 129.9,
            128., 126., 126.,
        ];
        fn sample(track: &[f32], tick: u32) -> f32 {
            let last = track.len() - 1;
            let t = (tick as f32 * 0.3 / track.len() as f32).min(1.);
            let frame = t * last as f32;
            let i = frame as usize;
            track[i].lerp(track[(i + 1).min(last)], frame.fract()) - track[last]
        }
        let sign_tick = tick.saturating_sub(OPEN_TICKS);
        let displacement = match self {
            Self::Ground => sample(&GROUND, tick),
            Self::Tree => sample(&TREE, tick),
            Self::Grave => sample(&GRAVE, tick),
            Self::Sign => sample(&SIGN, sign_tick),
            // 切换玩家的木牌挂在欢迎木牌下方，跟随父节点移动。
            Self::SignIn => sample(&SIGN_IN, sign_tick) - sample(&SIGN, sign_tick),
        };
        displacement * (CANVAS_HEIGHT / 600.)
    }
}

#[test]
fn player_prompt_waits_for_landing() {
    let mut motion = EntranceMotion::default();
    assert!(!motion.advance(Duration::from_millis(439), false));
    assert!(motion.opening());
    assert!(motion.advance(Duration::from_millis(21), false));
    assert!(!motion.opening());
    assert!(!motion.advance(Duration::from_secs(10), false));
    assert_eq!(motion.ticks(), 44);
    assert_eq!(EntranceTrack::Grave.offset(44), 0.);
    assert_eq!(
        EntranceTrack::Sign.offset(44),
        EntranceTrack::Sign.offset(0)
    );
    assert!(!motion.advance(Duration::from_millis(939), true));
    assert!(!motion.settled());
    assert!(!motion.advance(Duration::from_millis(1), true));
    assert!(motion.settled());
}

#[test]
fn welcome_signs_bounce_into_place() {
    let mut motion = EntranceMotion::default();
    assert!(!motion.advance(Duration::from_millis(840), true));
    let tick = motion.ticks();
    let sign = EntranceTrack::Sign.offset(tick);
    assert!(sign > 0.);
    assert!(sign + EntranceTrack::SignIn.offset(tick) > sign);
    assert!(!motion.advance(Duration::from_millis(540), true));
    assert!(motion.settled());
    assert_eq!(EntranceTrack::Sign.offset(motion.ticks()), 0.);
    assert_eq!(EntranceTrack::SignIn.offset(motion.ticks()), 0.);
}

impl ReplantedMenu {
    pub(crate) fn dialog_top(&self) -> ImageNode {
        frame_sprite(&self.dialog_top, 386.0, 351.0, 430.0, 0.0)
    }

    pub(crate) fn dialog_bottom(&self) -> ImageNode {
        frame_sprite(&self.dialog_bottom, 386.0, 122.0, 440.0, 280.0)
    }

    pub(crate) fn dialog_header(&self) -> ImageNode {
        sprite_image(&self.dialog_header)
    }

    pub(crate) fn dialog_button(&self) -> ImageNode {
        sliced_sprite(
            &self.dialog_button,
            127.0,
            0.0,
            126.0,
            0.0,
            SliceScaleMode::Tile { stretch_value: 1.0 },
        )
    }

    pub(crate) fn name_input_frame(&self) -> ImageNode {
        sliced_sprite(
            &self.edit_box,
            52.0,
            51.0,
            54.0,
            51.0,
            SliceScaleMode::Stretch,
        )
    }

    pub(crate) fn roster_inset(&self) -> ImageNode {
        sliced_sprite(
            &self.dialog_inset,
            8.0,
            8.0,
            8.0,
            8.0,
            SliceScaleMode::Stretch,
        )
    }

    pub(crate) fn name_input_font(&self, fallback: &MenuFont, size: f32) -> TextFont {
        native_font(&self.brianne, fallback, size)
    }

    pub(crate) fn dialog_font(&self, fallback: &MenuFont, size: f32) -> TextFont {
        native_font(&self.dwarven, fallback, size)
    }

    pub(crate) fn load(server: &AssetServer, root: &std::path::Path) -> Self {
        let lobby = |name: &str| server.load(format!("menu/lobby/{name}.png"));
        let dialog = |name: &str| server.load(format!("menu/dialog/{name}.png"));
        Self {
            sky: lobby("sky"),
            clouds: std::array::from_fn(|i| lobby(&format!("cloud-{}", i + 1))),
            flowers: std::array::from_fn(|i| lobby(&format!("flower-{}", i + 1))),
            leaf: lobby("leaf"),
            horizon: lobby("horizon"),
            distant_tree: lobby("distant-tree"),
            tree: lobby("tree"),
            dirt: lobby("grave"),
            bushes: lobby("bushes"),
            sign: lobby("welcome"),
            sign_in: lobby("switch-player"),
            adventure: lobby("adventure"),
            adventure_pressed: lobby("adventure-pressed"),
            miniature_games: lobby("mini-games"),
            puzzle: lobby("puzzle"),
            survival: lobby("survival"),
            dialog_top: dialog("top"),
            dialog_bottom: dialog("bottom"),
            dialog_header: dialog("header"),
            dialog_button: dialog("button"),
            edit_box: dialog("edit-box"),
            engravings: load_engraving_masks(server, root),
            dialog_inset: dialog("inset"),
            options: OptionsArt::load(server),
            brianne: server.load("fonts/brianne-tod.ttf"),
            dwarven: server.load("fonts/dwarven-todcraft.ttf"),
        }
    }

    pub(crate) fn dependencies(&self) -> impl Iterator<Item = UntypedAssetId> {
        [
            &self.sky,
            &self.leaf,
            &self.horizon,
            &self.distant_tree,
            &self.tree,
            &self.dirt,
            &self.bushes,
            &self.sign,
            &self.sign_in,
            &self.adventure,
            &self.adventure_pressed,
            &self.miniature_games,
            &self.puzzle,
            &self.survival,
            &self.dialog_top,
            &self.dialog_bottom,
            &self.dialog_header,
            &self.dialog_button,
            &self.dialog_inset,
            &self.edit_box,
        ]
        .into_iter()
        .chain(&self.clouds)
        .chain(&self.flowers)
        .chain(&self.engravings)
        .chain(self.options.textures())
        .map(|image| image.id().untyped())
        .chain([self.brianne.id().untyped(), self.dwarven.id().untyped()])
    }

    pub(crate) fn spawn_prompt(
        &self,
        commands: &mut Commands,
        font: &MenuFont,
        kind: MenuPrompt,
        title: &str,
        message: &str,
    ) {
        let choices: &[_] = match kind {
            MenuPrompt::Quit => &[
                (MenuAction::ConfirmExit, "退出"),
                (MenuAction::CancelExit, "取消"),
            ],
            MenuPrompt::Notice => &[(MenuAction::Dismiss, "确定")],
        };
        commands
            .spawn((
                kind,
                centered(Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                }),
                FocusPolicy::Block,
                BackgroundColor(Color::srgba_u8(0, 0, 0, 128)),
                GlobalZIndex(1),
                DespawnOnExit(crate::Screen::Menu),
            ))
            .with_children(|overlay| spawn_prompt(overlay, self, font, title, message, choices));
    }

    pub(crate) fn spawn(parent: &mut ChildSpawnerCommands, art: &Self, font: &MenuFont) {
        draw_image(
            parent,
            &art.sky,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
        );

        parent
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(50),
                    width: percent(100),
                    max_width: canvas_units(3840.0),
                    height: percent(100),
                    ..default()
                },
                FocusPolicy::Pass,
                EntranceMotion::default(),
                UiTransform::from_translation(Val2::new(percent(-50), px(0))),
            ))
            .with_children(|stage| {
                spawn_clouds(stage, art);
                stage
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: percent(50),
                            ..default()
                        },
                        FocusPolicy::Pass,
                        EntranceTrack::Ground.start(),
                    ))
                    .with_children(|center| {
                        draw_image(center, &art.horizon, placed(-1627.5, 540.9, 6937.0, 1693.0));
                        draw_image(
                            center,
                            &art.distant_tree,
                            placed(-2048.0, 1477.9, 581.0, 465.0),
                        );
                    });
                stage.spawn((
                    placed(
                        -188.0 - TREE_LEFT_BLEED,
                        -310.0,
                        2836.0 + TREE_LEFT_BLEED,
                        2624.0,
                    ),
                    sprite_image(&art.tree),
                    FocusPolicy::Pass,
                    EntranceTrack::Tree.start(),
                ));
                stage
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            right: px(0),
                            width: canvas_units(MENU_WIDTH),
                            height: percent(100),
                            ..default()
                        },
                        FocusPolicy::Pass,
                        EntranceTrack::Grave.start(),
                    ))
                    .with_children(|menu| {
                        draw_image(menu, &art.dirt, menu_slot(1051.0, -608.0, 5198.0, 3019.0));
                        draw_image(menu, &art.bushes, menu_slot(5.0, -741.0, 461.0, 183.0));

                        spawn_adventure(menu, art);
                        spawn_locked_modes(menu, art);
                        spawn_menu_text_button(menu, art, font, MenuAction::Options, "选项");
                        spawn_menu_text_button(menu, art, font, MenuAction::Help, "帮助");
                        spawn_menu_text_button(menu, art, font, MenuAction::Exit, "退出");
                        flowers::spawn(menu, &art.flowers);
                    });
                leaves::spawn(stage, &art.leaf);
                spawn_account_sign(stage, art, font);
            });
    }
}

fn spawn_prompt(
    overlay: &mut ChildSpawnerCommands,
    art: &ReplantedMenu,
    font: &MenuFont,
    title: &str,
    message: &str,
    choices: &[(MenuAction, &str)],
) {
    const TITLE_HEIGHT: f32 = 111.26;
    const TITLE_GAP: f32 = 40.0;
    // 没有标题时保持弹窗高度不变，让正文垂直居中。
    let inset = if title.is_empty() {
        (TITLE_HEIGHT + TITLE_GAP) * 0.5
    } else {
        0.0
    };
    overlay
        .spawn((
            Node {
                width: canvas_units(1500.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: canvas_units(TITLE_GAP),
                padding: UiRect {
                    left: canvas_units(200.0),
                    right: canvas_units(200.0),
                    top: canvas_units(140.0 + inset),
                    bottom: canvas_units(400.0 + inset),
                },
                ..default()
            },
            FocusPolicy::Pass,
        ))
        .with_children(|window| {
            spawn_dialog_art(window, art, 410.0);

            if !title.is_empty() {
                window
                    .spawn((
                        centered(Node {
                            width: percent(100),
                            height: canvas_units(TITLE_HEIGHT),
                            ..default()
                        }),
                        FocusPolicy::Pass,
                    ))
                    .with_child((
                        Text::new(title),
                        art.dialog_font(font, 118.0),
                        TextLayout::no_wrap(),
                        TextColor(DIALOG_GOLD),
                        FocusPolicy::Pass,
                    ));
            }
            window.spawn((
                Node {
                    width: percent(100),
                    ..default()
                },
                Text::new(message),
                art.dialog_font(font, 75.0),
                TextLayout::default().with_justify(Justify::Center),
                TextColor(DIALOG_GOLD),
                FocusPolicy::Pass,
            ));
            window
                .spawn((
                    centered(Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        height: canvas_units(140.0),
                        bottom: canvas_units(91.0),
                        column_gap: canvas_units(70.0),
                        ..default()
                    }),
                    FocusPolicy::Pass,
                ))
                .with_children(|buttons| {
                    for &(action, label) in choices {
                        spawn_dialog_button(buttons, art, font, action, label);
                    }
                });
        });
}

fn load_engraving_masks(server: &AssetServer, root: &std::path::Path) -> [Handle<Image>; 4] {
    // 中文版的文字直接画在四块石板的贴图上。
    ["adventure", "mini-games", "puzzle", "survival"].map(|name| {
        let path = root.join(format!("menu/lobby/{name}-engraving.png"));
        server.add_async(async move {
            let mut mask = crate::loading::read_local_png(&path)?;
            let w = mask.width() as usize;
            let pixels = mask
                .data
                .as_mut()
                .ok_or_else(|| std::io::Error::other("missing engraving pixels"))?;
            let (rgba, _) = pixels.as_chunks_mut::<4>();
            isolate_engraving(rgba, w);
            Ok::<_, std::io::Error>(mask)
        })
    })
}

fn isolate_engraving(pixels: &mut [[u8; 4]], width: usize) {
    // 石板凹坑再暗也有蓝色分量。文字笔画是纯黑色，
    // 石板的黑色外轮廓则紧邻透明像素。
    let mut stroke = vec![false; pixels.len()];

    for y in 6..(pixels.len() / width).saturating_sub(7) {
        for x in 7..width.saturating_sub(8) {
            let i = y * width + x;

            if [i, i + 1, i + width, i + width + 1]
                .into_iter()
                .map(|k| pixels[k])
                .all(|[_, _, blue, alpha]| blue < 12 && alpha > 200)
                && [i - 7, i + 8, i - 6 * width, i + 7 * width]
                    .into_iter()
                    .map(|k| pixels[k])
                    .all(|[_, _, _, alpha]| alpha > 200)
            {
                // 以每个 2×2 的笔画核心为准，向外保留一像素的抗锯齿边缘。
                for row in [i - width, i, i + width, i + 2 * width] {
                    stroke[row - 1..row + 3].fill(true);
                }
            }
        }
    }
    for (pixel, inside) in pixels.iter_mut().zip(stroke) {
        let [_, _, blue, _] = *pixel;
        let alpha = if inside {
            (90_u16.saturating_sub(u16::from(blue)) * 255 / 90) as u8
        } else {
            0
        };
        *pixel = [255, 255, 255, alpha];
    }
}

#[test]
fn engraving_excludes_stone_cracks() {
    let stone = [73, 74, 94, 255];
    let ink = [0, 0, 0, 255];
    let crack = [2, 2, 15, 255];
    let fringe = [35, 36, 45, 255];
    // 从左到右依次是石板外轮廓、裂缝、孤立黑点和带抗锯齿边缘的笔画。
    let row = [
        [[0; 4]; 8].as_slice(),
        &[ink; 2],
        &[stone; 6],
        &[crack; 3],
        &[stone; 3],
        &[ink],
        &[stone; 4],
        &[ink; 3],
        &[fringe],
        &[stone; 9],
    ]
    .concat();
    let mut pixels = row.repeat(16);
    isolate_engraving(&mut pixels, row.len());
    let mut rows = pixels.chunks_exact(row.len());
    let middle = rows.nth(rows.len() / 2).unwrap();
    let opacity = middle.iter().map(|[_, _, _, alpha]| *alpha);
    assert!(
        opacity.eq([0; 27]
            .into_iter()
            .chain([255, 255, 255, 127])
            .chain([0; 9]))
    );
}

fn spawn_locked_modes(menu: &mut ChildSpawnerCommands, art: &ReplantedMenu) {
    let [_, mini_games, puzzle, survival] = &art.engravings;

    for (image, engraving, caption, center, bounds, hit) in [
        (
            &art.miniature_games,
            mini_games,
            "迷你游戏",
            Vec2::new(1129.9, 228.5),
            Vec2::new(1128.0, 480.0),
            [-3.9, 11.7, 1124.2, 285.09, -0.076_197_05],
        ),
        (
            &art.puzzle,
            puzzle,
            "益智模式",
            Vec2::new(1095.7, -64.599_976),
            Vec2::new(1031.0, 443.0),
            [-19.899_902, 10.7, 977.4, 251.7, -0.107_999_37],
        ),
        (
            &art.survival,
            survival,
            "生存模式",
            Vec2::new(1075.8, -321.8),
            Vec2::new(948.0, 445.0),
            [0.0, 0.0, 948.0, 232.17, -0.104_615_35],
        ),
    ] {
        menu.spawn((
            menu_slot(center.x, center.y, bounds.x, bounds.y),
            sprite_image(image),
            Pickable::IGNORE,
            FocusPolicy::Pass,
        ))
        .with_children(|stone| {
            spawn_stone_hit(stone, bounds, hit, MenuAction::Locked(caption));
            stone.spawn((
                placed(0.0, 0.0, bounds.x, bounds.y),
                sprite_image(engraving).with_color(Color::srgb_u8(27, 27, 37)),
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ));
        });
    }
}

fn spawn_clouds(stage: &mut ChildSpawnerCommands, art: &ReplantedMenu) {
    stage
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                ..default()
            },
            FocusPolicy::Pass,
        ))
        .with_children(|clouds| {
            for (sprite, (radius, frames, width, height)) in art.clouds.iter().zip([
                (4421.0, 138, 1077.0, 321.0),
                (4117.1, 81, 696.0, 191.0),
                (3654.0, 66, 839.0, 257.0),
                (3982.6, 67, 1562.0, 518.0),
                (3411.2, 70, 299.0, 102.0),
                (3736.2, 86, 806.0, 263.0),
            ]) {
                let orbit = CloudOrbit::new(radius, frames, Vec2::new(width, height));
                let (origin, rotation) = orbit.pose();
                clouds.spawn((
                    placed(origin.x, origin.y, width, height),
                    UiTransform {
                        rotation,
                        ..default()
                    },
                    sprite_image(sprite),
                    orbit,
                    FocusPolicy::Pass,
                ));
            }
        });
}

pub(crate) fn spawn_dialog_art(
    window: &mut ChildSpawnerCommands,
    art: &ReplantedMenu,
    footer: f32,
) {
    window
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: canvas_units(19.0),
                right: canvas_units(-19.0),
                top: canvas_units(-4.0),
                bottom: canvas_units(-65.0),
                ..default()
            },
            FocusPolicy::Pass,
        ))
        .with_children(|frame| {
            let top = frame
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        top: px(0),
                        bottom: canvas_units(footer),
                        // 两条边的坐标分别取整时，可能出现一像素的缝隙。
                        margin: UiRect::bottom(px(-1)),
                        ..default()
                    },
                    art.dialog_top(),
                    FocusPolicy::Pass,
                ))
                .id();
            let bottom = frame
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        height: canvas_units(footer),
                        bottom: px(0),
                        ..default()
                    },
                    art.dialog_bottom(),
                    FocusPolicy::Pass,
                ))
                .id();
            let root = frame.target_entity();
            frame
                .commands()
                .entity(root)
                .insert(DialogFrame { top, bottom });
            frame.spawn((
                Node {
                    left: percent(50),
                    ..placed(0.0, -162.0, 675.0, 234.0)
                },
                UiTransform::from_translation(Val2::new(canvas_units(-360.5), px(0))),
                art.dialog_header(),
                FocusPolicy::Pass,
            ));
        });
}

fn spawn_dialog_button(
    buttons: &mut ChildSpawnerCommands,
    art: &ReplantedMenu,
    font: &MenuFont,
    action: MenuAction,
    caption: &str,
) {
    let mut button = buttons.spawn((
        centered(Node {
            width: canvas_units(575.0),
            height: canvas_units(140.0),
            ..default()
        }),
        action,
        RelativeCursorPosition::default(),
        FocusPolicy::Block,
    ));
    spawn_dialog_button_art(
        &mut button,
        art,
        art.dialog_font(font, DIALOG_BUTTON_SIZE),
        caption,
    );
}

pub(crate) fn spawn_dialog_button_art(
    button: &mut EntityCommands,
    art: &ReplantedMenu,
    font: TextFont,
    caption: &str,
) {
    button
        .insert(DialogButtonLook::default())
        .with_children(|parts| {
            // 按下时只移动石板和文字，避免指针停在边缘时反复进出点击区。
            let bounds = Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: canvas_units(-17.0),
                top: canvas_units(-2.0),
                height: canvas_units(166.0),
                ..default()
            };
            parts.spawn((
                bounds.clone(),
                DialogButtonHit,
                RelativeCursorPosition::default(),
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ));
            parts.spawn((
                bounds,
                art.dialog_button(),
                DialogSlices,
                PressOffset(Vec2::splat(CANVAS_HEIGHT / 600.0)),
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ));
            parts.spawn((
                Text::new(caption),
                font,
                TextLayout::no_wrap(),
                TextColor(BUTTON_NORMAL),
                PressOffset(Vec2::splat(CANVAS_HEIGHT / 600.0)),
                UiTransform::default(),
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ));
        });
}

fn spawn_account_sign(stage: &mut ChildSpawnerCommands, art: &ReplantedMenu, font: &MenuFont) {
    let change_player = "如果这不是你，请点击此处。";
    stage
        .spawn((
            placed(302.0, 0.0, 1033.0, 1033.0),
            FocusPolicy::Pass,
            EntranceTrack::Sign.start(),
        ))
        .with_children(|sign| {
            draw_image(sign, &art.sign, placed(0.0, -105.0, 1033.0, 676.0));
            sign.spawn((
                placed(12.5, 527.2, 1048.0, 246.0),
                sprite_image(&art.sign_in),
                FocusPolicy::Pass,
                EntranceTrack::SignIn.start(),
            ))
            .with_children(|button| {
                button.spawn((
                    placed(0.0, 15.11, 1048.0, 157.29),
                    MenuAction::Players,
                    FocusPolicy::Block,
                    RelativeCursorPosition::default(),
                ));
                button
                    .spawn((
                        centered(placed(60.0, 28.805, 928.0, 80.391)),
                        FocusPolicy::Pass,
                    ))
                    .with_child((
                        Text::new(change_player),
                        art.dialog_font(
                            font,
                            fit_menu_label(Vec2::new(928.0, 80.391), change_player, 62.0),
                        ),
                        TextColor(Color::WHITE),
                        TextLayout::no_wrap(),
                        FocusPolicy::Pass,
                        Pickable::IGNORE,
                        MenuTextTint {
                            action: MenuAction::Players,
                            normal: Color::WHITE,
                        },
                    ));
            });
            sign.spawn((
                centered(placed(44.133, 262.0, 953.903, 70.0)),
                FocusPolicy::Pass,
            ))
            .with_child((
                Text::new("欢迎回来，"),
                art.dialog_font(font, 60.0),
                TextLayout::no_wrap(),
                TextColor(Color::srgb_u8(152, 187, 100)),
                FocusPolicy::Pass,
            ));
            sign.spawn((
                centered(placed(116.5, 332.0, 800.0, 78.0)),
                FocusPolicy::Pass,
            ))
            .with_child((
                PlayerName,
                Text::default(),
                art.name_input_font(font, 69.8),
                TextLayout::no_wrap(),
                TextColor(PLAYER_NAME_COLOR),
                FocusPolicy::Pass,
            ));
        });
}

// 四块石板的 RectTransform 点击区域都小于对应的贴图。
fn spawn_stone_hit(
    parent: &mut ChildSpawnerCommands,
    stone: Vec2,
    [x, y, w, h, z]: [f32; 5],
    action: MenuAction,
) {
    let origin = (stone - Vec2::new(w, h)) * 0.5 + Vec2::new(x, -y);
    parent.spawn((
        placed(origin.x, origin.y, w, h),
        UiTransform {
            rotation: Rot2::radians(-2.0 * z.asin()),
            ..default()
        },
        action,
        FocusPolicy::Block,
        RelativeCursorPosition::default(),
    ));
}

const ADVENTURE_NORMAL: Color = Color::srgb_u8(162, 163, 175);

fn spawn_adventure(menu: &mut ChildSpawnerCommands, art: &ReplantedMenu) {
    const STONE_SIZE: Vec2 = Vec2::new(1189.0, 515.0);
    let [adventure, ..] = &art.engravings;

    menu.spawn((
        menu_slot(1155.8, 589.1, STONE_SIZE.x, STONE_SIZE.y),
        FocusPolicy::Pass,
    ))
    .with_children(|button| {
        spawn_stone_hit(
            button,
            STONE_SIZE,
            [-12.3, 24.43, 1150.13, 393.2, -0.077_328_086],
            MenuAction::Start,
        );

        // 石板提亮时，刻字仍保持黑色。
        for (state, image, shade, offset) in [
            (
                AdventureVisual::Normal,
                &art.adventure,
                ADVENTURE_NORMAL,
                Vec2::ZERO,
            ),
            (
                AdventureVisual::Highlighted,
                &art.adventure,
                Color::WHITE,
                Vec2::ZERO,
            ),
            (
                AdventureVisual::Pressed,
                &art.adventure_pressed,
                Color::WHITE,
                Vec2::new(30.0, 16.0),
            ),
        ] {
            button
                .spawn((
                    placed(0.0, 0.0, STONE_SIZE.x, STONE_SIZE.y),
                    sprite_image(image).with_color(shade),
                    FocusPolicy::Pass,
                    state,
                    if state == AdventureVisual::Normal {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                ))
                .with_children(|stone| {
                    let width = STONE_SIZE.x;
                    let height = STONE_SIZE.y;

                    for (dx, dy, tint) in [
                        (3.0, 4.0, Color::srgba(1.0, 1.0, 1.0, 0.45)),
                        (0.0, 0.0, Color::BLACK),
                    ] {
                        stone.spawn((
                            placed(
                                dx + offset.x + width * 0.04,
                                dy - offset.y + height * 0.04,
                                width * 0.92,
                                height * 0.92,
                            ),
                            sprite_image(adventure).with_color(tint),
                            FocusPolicy::Pass,
                            Pickable::IGNORE,
                        ));
                    }
                });
        }
    });
}

fn spawn_menu_text_button(
    menu: &mut ChildSpawnerCommands,
    art: &ReplantedMenu,
    font: &MenuFont,
    action: MenuAction,
    label: &str,
) {
    const HELP_QUIT_ROTATION: [f32; 4] =
        [0.001_403_085_7, -0.078_484_78, 0.017_819_146, 0.996_755_06];
    let (center, width, rotation, normal) = match action {
        MenuAction::Options => (
            Vec2::new(1286.2, -762.0),
            281.7849,
            [0.001_254_994_3, 0.047_066_13, -0.007_999_452, 0.998_859],
            Color::srgb_u8(60, 66, 63),
        ),
        MenuAction::Help => (
            Vec2::new(1530.4, -861.0),
            200.0,
            HELP_QUIT_ROTATION,
            Color::srgb_u8(61, 67, 65),
        ),
        MenuAction::Exit => (
            Vec2::new(1785.4, -833.8),
            200.0,
            HELP_QUIT_ROTATION,
            Color::srgb_u8(62, 68, 65),
        ),
        _ => unreachable!("only the three bottom menu labels use these transforms"),
    };
    let size = Vec2::new(width, 114.683_6);
    spawn_projected_label(
        menu,
        menu_slot(center.x, center.y, size.x, size.y),
        rotation,
        1.3,
        (
            Text::new(label),
            art.dialog_font(font, fit_menu_label(size, label, 94.0)),
            TextColor(normal),
        ),
        MenuTextTint { action, normal },
    );
}

fn fit_menu_label(size: Vec2, label: &str, max: f32) -> f32 {
    // 这些简体中文标签使用备用字体 Noto Sans SC Medium。
    // 随游戏提供的 TMP 字体在 75 磅时，上伸线到下伸线相距 108.600006 个单位，
    // 每个汉字的水平步进为 1 em。
    let height_limit = size.y / (108.600_006 / 75.0);
    max.min(height_limit)
        .min(size.x / label.chars().count() as f32)
}

fn spawn_projected_label(
    parent: &mut ChildSpawnerCommands,
    slot: Node,
    rotation: [f32; 4],
    height_scale: f32,
    text: (Text, TextFont, TextColor),
    tint: MenuTextTint,
) {
    // 将 Unity 中 RectTransform 的正交投影分解为两次旋转和一次缩放，
    // 让文字和点击区域落在同一平面上。
    let basis = Mat3::from_quat(Quat::from_array(rotation));
    let a = basis.x_axis.x;
    let b = -basis.y_axis.x * height_scale;
    let c = -basis.x_axis.y;
    let d = basis.y_axis.y * height_scale;
    let alpha = (c - b).atan2(a + d);
    let beta = (c + b).atan2(a - d);
    let sum = (a + d).hypot(c - b);
    let difference = (a - d).hypot(c + b);

    parent
        .spawn((
            centered(slot),
            UiTransform {
                rotation: Rot2::radians((alpha + beta) * 0.5),
                scale: Vec2::new(sum + difference, sum - difference) * 0.5,
                ..default()
            },
            FocusPolicy::Pass,
        ))
        .with_children(|plane| {
            plane
                .spawn((
                    centered(Node {
                        width: percent(100),
                        height: percent(100),
                        ..default()
                    }),
                    UiTransform {
                        rotation: Rot2::radians((alpha - beta) * 0.5),
                        ..default()
                    },
                    tint.action,
                    RelativeCursorPosition::default(),
                    FocusPolicy::Block,
                ))
                .with_child((
                    text,
                    TextLayout::no_wrap(),
                    FocusPolicy::Pass,
                    tint,
                    TextShadow {
                        offset: Vec2::ONE,
                        color: Color::NONE,
                    },
                ));
        });
}

fn draw_image(parent: &mut ChildSpawnerCommands, image: &Handle<Image>, node: Node) {
    parent.spawn((node, sprite_image(image), FocusPolicy::Pass));
}

pub(crate) fn sprite_image(image: &Handle<Image>) -> ImageNode {
    ImageNode {
        image_mode: NodeImageMode::Stretch,
        ..ImageNode::new(image.clone())
    }
}

fn frame_sprite(image: &Handle<Image>, left: f32, top: f32, right: f32, bottom: f32) -> ImageNode {
    let mut frame = sliced_sprite(image, left, top, right, bottom, SliceScaleMode::Stretch);

    if let NodeImageMode::Sliced(slicer) = &mut frame.image_mode {
        slicer.center_scale_mode = SliceScaleMode::Tile { stretch_value: 1.0 };
    }
    frame
}

pub(crate) fn sliced_sprite(
    image: &Handle<Image>,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    mode: SliceScaleMode,
) -> ImageNode {
    ImageNode {
        image_mode: NodeImageMode::Sliced(TextureSlicer {
            border: BorderRect {
                min_inset: Vec2::new(left, top),
                max_inset: Vec2::new(right, bottom),
            },
            center_scale_mode: mode,
            sides_scale_mode: mode,
            max_corner_scale: 1.0,
        }),
        ..ImageNode::new(image.clone())
    }
}

pub(crate) fn placed(x: f32, y: f32, width: f32, height: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: canvas_units(x),
        top: canvas_units(y),
        width: canvas_units(width),
        height: canvas_units(height),
        ..default()
    }
}

fn menu_slot(center_x: f32, center_y: f32, width: f32, height: f32) -> Node {
    placed(
        (MENU_WIDTH - width) * 0.5 + center_x,
        (CANVAS_HEIGHT - height) * 0.5 - center_y,
        width,
        height,
    )
}

pub(crate) fn centered(node: Node) -> Node {
    Node {
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..node
    }
}

fn native_font(primary: &Handle<Font>, fallback: &MenuFont, size: f32) -> TextFont {
    TextFont {
        font: FontSource::list([primary.clone(), fallback.handle.clone()]),
        ..TextFont::from_font_size(FontSize::Vh(size * 100.0 / CANVAS_HEIGHT))
    }
}

pub(crate) fn animate_menu(
    mut commands: Commands,
    time: Res<Time>,
    players: Res<crate::profiles::Profiles>,
    mut motion: Single<&mut EntranceMotion>,
    mut entry: Query<(&EntranceTrack, &mut UiTransform), Without<CloudOrbit>>,
    mut clouds: Query<(&mut CloudOrbit, &mut Node, &mut UiTransform)>,
) {
    let previous = motion.ticks();

    if motion.advance(time.delta(), players.active().is_some()) {
        commands.trigger(crate::player_menu::OpenPlayers);
    }
    let tick = motion.ticks();

    if tick != previous {
        for (track, mut transform) in &mut entry {
            transform.translation.y = canvas_units(track.offset(tick));
        }
    }
    for (mut cloud, mut node, mut transform) in &mut clouds {
        let waiting = cloud.elapsed <= 0.0;
        cloud.advance(time.delta_secs());

        if waiting && cloud.elapsed <= 0.0 {
            continue;
        }
        let (origin, rotation) = cloud.pose();
        node.left = canvas_units(origin.x);
        node.top = canvas_units(origin.y);
        transform.rotation = rotation;
    }
}

pub(crate) fn update_controls(
    cursor: Res<MenuCursor>,
    mut prompt: Query<(&MenuAction, &mut DialogButtonLook)>,
    mut adventure: Query<(&AdventureVisual, &mut Visibility)>,
    mut menu_labels: Query<(
        &MenuTextTint,
        &mut TextColor,
        &mut UiTransform,
        Option<&mut TextShadow>,
    )>,
) {
    if !cursor.is_changed() {
        return;
    }
    let adventure_state = if !cursor.highlights(MenuAction::Start) {
        AdventureVisual::Normal
    } else if cursor.pressed() == Some(MenuAction::Start) {
        AdventureVisual::Pressed
    } else {
        AdventureVisual::Highlighted
    };

    for (state, mut visibility) in &mut adventure {
        visibility.set_if_neq(if *state == adventure_state {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (tint, mut color, mut transform, shadow) in &mut menu_labels {
        let held = cursor.pressed() == Some(tint.action);
        let over = cursor.highlights(tint.action);
        // 年度版将切换玩家的文字画在按下状态的木牌贴图上。
        let highlighted = over || (held && tint.action == MenuAction::Players);
        let text_color = if highlighted {
            MENU_HIGHLIGHT
        } else {
            tint.normal
        };

        if color.set_if_neq(TextColor(text_color))
            && let Some(mut shadow) = shadow
        {
            shadow.color = if highlighted {
                HOVER_SHADOW
            } else {
                Color::NONE
            };
        }
        let offset = if held && over && tint.action != MenuAction::Players {
            canvas_units(CANVAS_HEIGHT / 600.0)
        } else {
            px(0)
        };
        let translation = Val2::new(offset, offset);

        if transform.translation != translation {
            transform.translation = translation;
        }
    }
    for (&action, mut look) in &mut prompt {
        look.set_if_neq(
            if cursor.pressed() == Some(action) && cursor.highlights(action) {
                DialogButtonLook::Pressed
            } else if cursor.highlights(action) {
                DialogButtonLook::Highlighted
            } else {
                DialogButtonLook::Normal
            },
        );
    }
}

#[test]
fn notice_without_title() {
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    world.init_resource::<ReplantedMenu>();
    world
        .run_system_once(|mut commands: Commands, art: Res<ReplantedMenu>| {
            art.spawn_prompt(
                &mut commands,
                &MenuFont::default(),
                MenuPrompt::Notice,
                "",
                "咕咕咕",
            );
        })
        .unwrap();

    let labels: Vec<_> = world
        .query::<&Text>()
        .iter(&world)
        .map(|text| text.as_str())
        .collect();
    assert_eq!(labels.len(), 2);
    assert!(labels.contains(&"咕咕咕") && labels.contains(&"确定"));
    let (action, look) = world
        .query::<(&MenuAction, &DialogButtonLook)>()
        .single(&world)
        .unwrap();
    assert!(*action == MenuAction::Dismiss && *look == DialogButtonLook::Normal);
}

#[test]
fn press_keeps_hitbox_still() {
    use bevy::ecs::system::RunSystemOnce;

    let mut world = World::new();
    let mut commands = world.commands();
    let mut button = commands.spawn_empty();
    spawn_dialog_button_art(&mut button, &ReplantedMenu::default(), default(), "确定");
    button.insert(DialogButtonLook::Pressed);
    world.flush();
    world.run_system_once(update_dialog_art).unwrap();

    let hit = world
        .query_filtered::<&UiTransform, With<DialogButtonHit>>()
        .single(&world)
        .unwrap();
    assert_eq!(hit.translation, Val2::ZERO);
    let stone = world
        .query_filtered::<&UiTransform, With<DialogSlices>>()
        .single(&world)
        .unwrap();
    assert_ne!(stone.translation, Val2::ZERO);
}

#[test]
fn waiting_cloud_stays_still() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    world.init_resource::<Time>();
    world.insert_resource(crate::profiles::Profiles::memory());
    world.spawn(EntranceMotion::default());
    let mut cloud = CloudOrbit::new(4421.0, 138, Vec2::new(1077.0, 321.0));
    cloud.elapsed = -1.0;
    let id = world.spawn((cloud, Node::default())).id();
    world.clear_trackers();
    world
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(16));
    world.run_system_once(animate_menu).unwrap();
    assert!(!world.entity(id).get_ref::<Node>().unwrap().is_changed());
    assert!(
        !world
            .entity(id)
            .get_ref::<UiTransform>()
            .unwrap()
            .is_changed()
    );
    world.get_mut::<CloudOrbit>(id).unwrap().elapsed = -0.001;
    world.run_system_once(animate_menu).unwrap();
    assert!(world.entity(id).get_ref::<Node>().unwrap().is_changed());
}

#[test]
fn dragged_button_tracks_hover() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = crate::menu::menu_world();
    world.run_system_once(crate::menu::spawn_menu).unwrap();
    world
        .query::<&mut EntranceMotion>()
        .single_mut(&mut world)
        .unwrap()
        .elapsed = Duration::from_secs(2);

    for action in [
        MenuAction::Start,
        MenuAction::Players,
        MenuAction::Options,
        MenuAction::Help,
        MenuAction::Exit,
    ] {
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);

        for over in [true, false, true, false] {
            for (target, mut hit) in world
                .query::<(&MenuAction, &mut RelativeCursorPosition)>()
                .iter_mut(&mut world)
            {
                hit.cursor_over = over && *target == action;
            }
            world.run_system_once(crate::menu::menu_input).unwrap();
            world.run_system_once(update_controls).unwrap();
            world.resource_mut::<ButtonInput<MouseButton>>().clear();
            assert!(world.resource::<MenuCursor>().pressed() == Some(action));
            let adventure = if over && action == MenuAction::Start {
                AdventureVisual::Pressed
            } else {
                AdventureVisual::Normal
            };

            for (state, visibility) in world
                .query::<(&AdventureVisual, &Visibility)>()
                .iter(&world)
            {
                assert_eq!(*visibility == Visibility::Inherited, *state == adventure);
            }
            for (label, &TextColor(color), transform) in world
                .query::<(&MenuTextTint, &TextColor, &UiTransform)>()
                .iter(&world)
            {
                let highlighted = label.action == action && (over || action == MenuAction::Players);
                assert_eq!(
                    color,
                    if highlighted {
                        MENU_HIGHLIGHT
                    } else {
                        label.normal
                    }
                );
                assert_eq!(
                    transform.translation != Val2::ZERO,
                    highlighted && action != MenuAction::Players
                );
            }
        }
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        world.run_system_once(crate::menu::menu_input).unwrap();
        world.run_system_once(update_controls).unwrap();
        world.resource_mut::<ButtonInput<MouseButton>>().clear();
        let cursor = world.resource::<MenuCursor>();
        assert!(cursor.pressed().is_none());

        assert!(world.query::<&MenuPrompt>().iter(&world).next().is_none());

        for (label, &TextColor(color)) in world.query::<(&MenuTextTint, &TextColor)>().iter(&world)
        {
            assert_eq!(color, label.normal);
        }
    }
}

pub(crate) fn fit_dialog_frames(
    frames: Query<(&DialogFrame, &ComputedUiRenderTargetInfo)>,
    mut parts: Query<(&ComputedNode, &mut ImageNode)>,
) {
    for (frame, target) in &frames {
        let Ok([(top, upper), (bottom, lower)]) = parts.get_many_mut([frame.top, frame.bottom])
        else {
            continue;
        };
        // Bevy 按各自的纹理高度限制横纵两个方向的缩放。
        // 上下两块统一取较小的上限，让石框边缘在同一横坐标处对齐。
        let scale = (target.physical_size().y as f32 / CANVAS_HEIGHT)
            .min(top.size().y / 548.0)
            .min(bottom.size().y / 415.0)
            / target.scale_factor();
        scale_slices(upper, scale);
        scale_slices(lower, scale);
    }
}

fn scale_slices(mut image: Mut<ImageNode>, scale: f32) {
    if let NodeImageMode::Sliced(slicer) = &image.image_mode
        && scale > 0.0
        && slicer.max_corner_scale != scale
        && let NodeImageMode::Sliced(slicer) = &mut image.image_mode
    {
        slicer.max_corner_scale = scale;

        for mode in [&mut slicer.center_scale_mode, &mut slicer.sides_scale_mode] {
            if let SliceScaleMode::Tile { stretch_value } = mode {
                *stretch_value = scale;
            }
        }
    }
}

pub(crate) fn update_dialog_art(
    buttons: Query<&DialogButtonLook, Changed<DialogButtonLook>>,
    mut parts: Query<(
        &ChildOf,
        &PressOffset,
        &mut UiTransform,
        Option<&mut TextColor>,
    )>,
    mut sliced: Query<(&mut ImageNode, &ComputedUiRenderTargetInfo), With<DialogSlices>>,
) {
    for (image, target) in &mut sliced {
        scale_slices(image, target.logical_size().y / CANVAS_HEIGHT);
    }

    for (parent, PressOffset(offset), mut transform, caption) in &mut parts {
        let Ok(look) = buttons.get(parent.parent()) else {
            continue;
        };
        let offset = if *look == DialogButtonLook::Pressed {
            *offset
        } else {
            Vec2::ZERO
        };
        transform.translation = Val2::new(canvas_units(offset.x), canvas_units(offset.y));

        if let Some(mut caption) = caption {
            *caption = TextColor(if *look == DialogButtonLook::Normal {
                BUTTON_NORMAL
            } else {
                BUTTON_HIGHLIGHT
            });
        }
    }
}
