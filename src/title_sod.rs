use bevy::{
    math::Rot2,
    prelude::*,
    ui::{FocusPolicy, UiTransform, widget::NodeImageMode},
};

use crate::{
    menu::{SPLASH_TICKS, TITLE_SCALE, canvas_units},
    music::{UiSound, play_ui_sound},
};

mod head;

const BAR_LENGTH: f32 = 314.0;
const HEAD_START: f32 = 0.906;
const DECORATION_FPS: f32 = 18.0;
const DECORATION_FRAMES: usize = 17;
const GRASS_TINT: Color = Color::srgb_u8(246, 145, 118);
const SOIL_CENTER_X: f32 = 26.0;
const SOIL_HEIGHT: f32 = 191.0;
const GRASS_WIDTH: f32 = 1124.0;
const ROLL_WIDTH: f32 = 263.0;
const ROLL_HEIGHT: f32 = 256.0;
const GRASS_HEIGHT: f32 = 146.0;
const GRASS_Y: f32 = 99.0;

#[derive(Resource)]
pub(crate) struct SodArt {
    grass: Handle<Image>,
    sprouts: [Handle<Image>; DECORATION_FRAMES],
    heads: [Handle<Image>; DECORATION_FRAMES],
    soil: Handle<Image>,
    roll: Handle<Image>,
    eyes: Handle<Image>,
}

impl SodArt {
    pub(crate) fn load(server: &AssetServer) -> Self {
        let image = |name: &str| server.load(format!("menu/loading/{name}.png"));
        let frames = |name: &str| std::array::from_fn(|frame| image(&format!("{name}-{frame}")));

        Self {
            grass: image("grass"),
            sprouts: frames("sprout"),
            heads: frames("head"),
            soil: image("soil"),
            roll: image("roll"),
            eyes: server.load("menu/loading-eyes.png"),
        }
    }

    pub(crate) fn textures(&self) -> impl Iterator<Item = &Handle<Image>> {
        std::iter::once(&self.grass)
            .chain(&self.sprouts)
            .chain(&self.heads)
            .chain([&self.soil, &self.roll, &self.eyes])
    }
}

#[derive(Default, Resource)]
pub(crate) struct TitleProgress {
    ticks: u32,
    ready: bool,
    distance: f32,
    speed: f32,
    initial_load: f32,
    last_load: f32,
}

impl TitleProgress {
    pub(crate) fn can_enter(&self) -> bool {
        self.ready
    }

    pub(crate) fn fraction(&self) -> f32 {
        self.distance / BAR_LENGTH
    }

    pub(crate) fn advance(&mut self, cover_tick: u32, loaded: f32) {
        const ROLL_START: u32 = 100;

        if cover_tick == 0 {
            return;
        }
        // 封面开始计时就根据加载进度估算滚动速度，此时草卷还没落地。
        if self.speed == 0.0 {
            self.initial_load = loaded.min(0.9);
            let remaining = (SPLASH_TICKS + 1) as f32 * (1.0 - loaded) / loaded.max(f32::EPSILON);
            self.speed = BAR_LENGTH / remaining.clamp(100.0, 3000.0);
        }
        if cover_tick < ROLL_START {
            return;
        }
        let ticks = cover_tick - ROLL_START + 1;
        self.ready = loaded >= 1.0;
        let target = ((loaded - self.initial_load) / (1.0 - self.initial_load)).clamp(0.0, 1.0);
        let limit = if self.ready {
            BAR_LENGTH
        } else {
            BAR_LENGTH * 0.99
        };

        while self.ticks < ticks && self.distance < BAR_LENGTH {
            self.ticks += 1;
            self.distance = (self.distance + self.speed).min(limit);

            if self.ready || target > self.last_load + 0.01 {
                let error = BAR_LENGTH * target * target - self.distance;
                let gain = if self.ready {
                    0.0001
                } else {
                    0.0001_f32.lerp(0.00001, target)
                };
                self.speed = (self.speed + error * error.abs() * gain)
                    .clamp(0.2_f32.lerp(0.01, target), 2.0);
                self.last_load = target;
            }
        }
    }
}

#[derive(Clone, Copy, Component, PartialEq)]
pub(crate) enum SodLayer {
    Grass,
    Roll,
    Sprout { start: f32, elapsed: f32 },
    Head { elapsed: f32 },
}

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands, art: &SodArt) {
    parent.spawn((
        layer(SOIL_CENTER_X, 0.0, 1156.0, SOIL_HEIGHT * 1156.0 / 1161.0),
        ImageNode::new(art.soil.clone()).with_color(Color::srgb_u8(164, 118, 148)),
        FocusPolicy::Pass,
    ));
    spawn_grass(parent, art);
    parent.spawn((
        layer(-467.5 - 50.0, 175.0, ROLL_WIDTH, ROLL_HEIGHT),
        ImageNode::new(art.roll.clone()).with_color(GRASS_TINT),
        SodLayer::Roll,
        FocusPolicy::Pass,
    ));
    spawn_sprouts(parent, art);
    head::spawn(parent, art, 167.0);
}

fn spawn_sprouts(parent: &mut ChildSpawnerCommands, art: &SodArt) {
    let [first_frame, ..] = &art.sprouts;

    for (x, y, start, flip_x, scale) in [
        (-465.0, 144.0, 0.11, false, Vec2::ONE),
        (-245.0, 144.0, 0.32, true, Vec2::ONE),
        (
            -18.0,
            147.0 + 5.0 * TITLE_SCALE,
            0.54,
            false,
            Vec2::new(1.1, 1.3),
        ),
        (155.0, 147.0, 0.72, true, Vec2::ONE),
    ] {
        parent.spawn((
            layer(x, y, 108.0, 144.0),
            UiTransform::from_scale(scale),
            ImageNode {
                flip_x,
                color: Color::srgb_u8(211, 187, 155),
                ..ImageNode::new(first_frame.clone())
            },
            SodLayer::Sprout {
                start,
                elapsed: 0.0,
            },
            Visibility::Hidden,
            FocusPolicy::Pass,
        ));
    }
}

fn spawn_grass(parent: &mut ChildSpawnerCommands, art: &SodArt) {
    let mut grass = parent.spawn((
        Node {
            width: px(0),
            overflow: Overflow::clip(),
            ..layer(0., GRASS_Y, GRASS_WIDTH, GRASS_HEIGHT)
        },
        SodLayer::Grass,
    ));
    grass.with_child((
        Node {
            position_type: PositionType::Absolute,
            width: canvas_units(GRASS_WIDTH),
            height: canvas_units(GRASS_HEIGHT),
            ..default()
        },
        ImageNode::new(art.grass.clone()).with_color(GRASS_TINT),
    ));
}

fn layer(x: f32, y: f32, width: f32, height: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: canvas_units(600.0 + x - width * 0.5),
        top: canvas_units(100.0 - y - height * 0.5),
        width: canvas_units(width),
        height: canvas_units(height),
        ..default()
    }
}

pub(crate) fn sample(
    mut last_distance: Local<Option<f32>>,
    progress: Res<TitleProgress>,
    art: Res<SodArt>,
    clock: Res<Time>,
    mut sfx: Option<MessageWriter<UiSound>>,
    mut eyes: Query<
        (
            &head::Eye,
            &mut ImageNode,
            &mut UiTransform,
            &mut Visibility,
        ),
        Without<SodLayer>,
    >,
    mut layers: Query<(
        &mut SodLayer,
        &mut Node,
        &mut UiTransform,
        &mut Visibility,
        Option<&mut ImageNode>,
    )>,
) {
    let fraction = progress.fraction();
    let moved = last_distance.replace(progress.distance) != Some(progress.distance);

    for (mut layer_kind, mut node, mut transform, mut visibility, image) in &mut layers {
        let mut layer = *layer_kind;
        let (elapsed, frames) = match &mut layer {
            SodLayer::Grass if moved => {
                node.width = canvas_units(GRASS_WIDTH * fraction);
                continue;
            }
            SodLayer::Roll if moved => {
                let x = (-446.0_f32).lerp(567.0, fraction);
                let scale = 1.0 - 0.5 * fraction;
                let y = 163.0_f32.lerp(111.0, fraction);
                node.left = canvas_units(600.0 + x - 50.0 - ROLL_WIDTH * 0.5);
                node.top = canvas_units(100.0 - y - ROLL_HEIGHT * 0.5);
                transform.scale = Vec2::splat(scale);
                transform.rotation = Rot2::degrees(0.94 * progress.distance * 2.0);
                *visibility = if fraction < 1.0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                continue;
            }
            SodLayer::Sprout { start, elapsed } if fraction >= *start => (elapsed, &art.sprouts),
            SodLayer::Head { elapsed } if fraction >= HEAD_START => (elapsed, &art.heads),
            _ => continue,
        };
        let frame = advance_decoration(elapsed, clock.delta_secs(), visibility, frames.len());
        layer_kind.set_if_neq(layer);
        let Some(frame) = frame else { continue };

        if let Some(mut image) = image {
            image.image = frames[frame].clone();
        }
        if frame == 0 {
            play_ui_sound(&mut sfx, UiSound::SodSprout);
        }
        if matches!(*layer_kind, SodLayer::Head { .. }) {
            if frame == 0 {
                play_ui_sound(&mut sfx, UiSound::SodZombie);
            }
            for (eye, mut decal, mut transform, mut visible) in &mut eyes {
                if let Some((crop, pose)) = eye.pose(frame) {
                    decal.rect = Some(crop);
                    *transform = pose;
                    visible.set_if_neq(Visibility::Inherited);
                }
            }
        }
    }
}

fn advance_decoration(
    elapsed: &mut f32,
    delta: f32,
    mut visibility: Mut<Visibility>,
    frames: usize,
) -> Option<usize> {
    if *visibility == Visibility::Hidden {
        *visibility = Visibility::Inherited;
        return Some(0);
    }
    let previous = (*elapsed * DECORATION_FPS) as usize;

    if previous >= frames - 1 {
        return None;
    }
    *elapsed += delta;
    let frame = ((*elapsed * DECORATION_FPS) as usize).min(frames - 1);
    (frame != previous).then_some(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Screen,
        menu::{MenuArt, MenuFont, TitleLoadBarHit, spawn_title},
    };
    use ClickTarget::{Background, Start};
    use MouseButton::{Left, Right};
    use bevy::{
        ecs::system::RunSystemOnce,
        input::ButtonState::{Pressed, Released},
        picking::cursor::EntityCursor,
        ui::RelativeCursorPosition,
        window::SystemCursorIcon,
    };
    use std::time::Duration;

    fn title_world() -> World {
        let mut world = World::new();
        world.init_resource::<MenuFont>();
        world.insert_resource(MenuArt {
            splash: default(),
            title: default(),
            title_logo: default(),
        });
        let mut images = Assets::<Image>::default();
        world.insert_resource(SodArt {
            grass: default(),
            sprouts: default(),
            heads: std::array::from_fn(|_| images.add(Image::default())),
            soil: default(),
            roll: default(),
            eyes: default(),
        });
        world.run_system_once(spawn_title).unwrap();
        world
    }

    #[derive(Clone, Copy, PartialEq)]
    enum ClickTarget {
        Start,
        Background,
    }

    #[track_caller]
    fn opens_menu(
        progress: f32,
        key: MouseButton,
        press: ClickTarget,
        release: ClickTarget,
    ) -> bool {
        let mut world = title_world();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.insert_resource(TitleProgress {
            distance: progress * BAR_LENGTH,
            ..default()
        });
        world.init_resource::<NextState<Screen>>();
        world.init_resource::<Messages<UiSound>>();
        let button = world
            .query_filtered::<Entity, With<TitleLoadBarHit>>()
            .single(&world)
            .unwrap();
        world
            .entity_mut(button)
            .insert(InheritedVisibility::VISIBLE);
        let mut schedule = Schedule::default();
        schedule.add_systems(crate::menu::update_title_button);

        for (state, target) in [(Pressed, press), (Released, release)] {
            world
                .get_mut::<RelativeCursorPosition>(button)
                .unwrap()
                .cursor_over = target == Start;
            let mut mouse = world.resource_mut::<ButtonInput<MouseButton>>();
            mouse.clear();

            match state {
                Pressed => mouse.press(key),
                Released => mouse.release(key),
            }
            schedule.run(&mut world);

            let pointer = matches!(
                world.get::<EntityCursor>(button),
                Some(EntityCursor::System(SystemCursorIcon::Pointer))
            );
            assert_eq!(pointer, progress == 1.0);
            let sounds = world
                .resource_mut::<Messages<UiSound>>()
                .drain()
                .collect::<Vec<_>>();

            if state == Pressed && progress == 1.0 && key == Left && target == Start {
                assert_eq!(sounds, [UiSound::PlainClick]);
            } else {
                assert!(sounds.is_empty());
            }
            if state == Pressed {
                assert!(matches!(
                    world.resource::<NextState<Screen>>(),
                    NextState::Unchanged
                ));
            }
        }
        matches!(
            world.resource::<NextState<Screen>>(),
            NextState::Pending(Screen::Menu)
        )
    }

    #[test]
    fn start_waits_for_full_bar() {
        assert!(!opens_menu(0.0, Left, Start, Start));
        assert!(!opens_menu(0.99, Left, Start, Start));
    }

    #[test]
    fn start_accepts_left_clicks_only() {
        assert!(opens_menu(1.0, Left, Start, Start));
        assert!(!opens_menu(1.0, Right, Start, Start));
    }

    #[test]
    fn background_click_is_ignored() {
        assert!(!opens_menu(1.0, Left, Background, Background));
    }

    #[test]
    fn dragging_in_or_out_cancels_start() {
        assert!(!opens_menu(1.0, Left, Background, Start));
        assert!(!opens_menu(1.0, Left, Start, Background));
    }

    #[test]
    fn flowers_preserve_hitbox() {
        let mut world = title_world();
        let button = world
            .query_filtered::<&Node, With<TitleLoadBarHit>>()
            .single(&world)
            .unwrap();
        assert_eq!(button.width, canvas_units(1_042.432_6));
        assert_eq!(button.height, canvas_units(180.0));
        let mut flowers = world
            .query::<(&SodLayer, &Node, &ImageNode, &UiTransform)>()
            .iter(&world)
            .filter_map(|(layer, node, image, transform)| match layer {
                SodLayer::Sprout { start, .. } => {
                    Some((*start, image.flip_x, node.top, transform.scale))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        flowers.sort_by(|(left, ..), (right, ..)| left.total_cmp(right));
        assert_eq!(
            flowers,
            [
                (0.11, false, canvas_units(-116.0), Vec2::ONE),
                (0.32, true, canvas_units(-116.0), Vec2::ONE),
                (0.54, false, canvas_units(-137.0), Vec2::new(1.1, 1.3)),
                (0.72, true, canvas_units(-119.0), Vec2::ONE),
            ]
        );
    }

    #[test]
    fn stationary_roll_skips_layout() {
        let mut world = title_world();
        world.init_resource::<Time>();
        world.init_resource::<TitleProgress>();
        let mut schedule = Schedule::default();
        schedule.add_systems(sample);
        schedule.run(&mut world);

        for (tick, moved) in [
            (0, false),
            (1, false),
            (99, false),
            (100, true),
            (100, false),
        ] {
            world.clear_trackers();
            world.resource_mut::<TitleProgress>().advance(tick, 1.0);
            schedule.run(&mut world);
            let mut changed = world.query_filtered::<&SodLayer, Changed<Node>>();
            assert_eq!(changed.iter(&world).count(), if moved { 2 } else { 0 });
        }
    }

    #[test]
    fn full_bar_stops_relayout() {
        let mut world = title_world();
        world.init_resource::<Time>();
        world.insert_resource(TitleProgress {
            distance: BAR_LENGTH,
            ..default()
        });
        let mut schedule = Schedule::default();
        schedule.add_systems(sample);
        schedule.run(&mut world);
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(2));
        schedule.run(&mut world);
        world.clear_trackers();
        schedule.run(&mut world);
        type Redrawn = Or<(Changed<Node>, Changed<Visibility>, Changed<SodLayer>)>;
        let mut changed = world.query_filtered::<&SodLayer, Redrawn>();
        assert!(changed.iter(&world).next().is_none());
    }

    #[test]
    fn zombie_head_animation_timing() {
        let mut world = title_world();
        world.init_resource::<Time>();
        world.init_resource::<TitleProgress>();
        world.init_resource::<Messages<UiSound>>();
        let (head, _) = world
            .query::<(Entity, &SodLayer)>()
            .iter(&world)
            .find(|(_, layer)| matches!(layer, SodLayer::Head { .. }))
            .unwrap();

        for (fraction, dt, frame) in [
            (0.905, 100, None),
            (0.906, 100, Some(0)),
            (0.91, 55, Some(0)),
            (0.92, 1, Some(1)),
            (1.0, 350, Some(7)),
            (1.0, 50, Some(8)),
            (1.0, 160, Some(11)),
            (1.0, 400, Some(16)),
            (1.0, 1000, Some(16)),
        ] {
            world
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(dt));
            world.resource_mut::<TitleProgress>().distance = BAR_LENGTH * fraction;
            world.run_system_once(sample).unwrap();
            let shown = *world.get::<Visibility>(head).unwrap() == Visibility::Inherited;
            assert_eq!(shown, frame.is_some());

            if let Some(index) = frame {
                assert_eq!(
                    world.get::<ImageNode>(head).unwrap().image,
                    world.resource::<SodArt>().heads[index]
                );
            }
            let mut eyes = world.query_filtered::<(&Visibility, &ImageNode), With<head::Eye>>();
            let visible_eyes = eyes
                .iter(&world)
                .filter(|(v, _)| **v == Visibility::Inherited)
                .collect::<Vec<_>>();
            let expected = match frame {
                Some(8) => 1,
                Some(9..) => 2,
                _ => 0,
            };
            assert_eq!(visible_eyes.len(), expected);

            for (_, image) in visible_eyes {
                assert_eq!(image.image_mode, NodeImageMode::Stretch);
                assert!(image.rect.is_some());
            }
        }
        assert!(
            world
                .resource_mut::<Messages<UiSound>>()
                .drain()
                .eq([UiSound::SodSprout; 5]
                    .into_iter()
                    .chain([UiSound::SodZombie]))
        );
    }

    #[test]
    fn grass_waits_for_landing() {
        let mut bar = TitleProgress::default();
        bar.advance(1, 0.5);
        bar.advance(99, 1.0);
        assert_eq!(bar.fraction(), 0.0);
        assert!(!bar.can_enter());
        bar.advance(100, 1.0);
        assert_eq!(bar.distance, BAR_LENGTH / 201.0);
        assert!(bar.can_enter());
    }

    #[test]
    fn progress_ignores_frame_rate() {
        let mut bar = TitleProgress::default();
        bar.advance(0, 1.0);
        assert!(!bar.can_enter());
        assert_eq!(bar.fraction(), 0.0);

        for tick in 1..=255 {
            bar.advance(tick, 1.0);
        }
        let mut skipped = TitleProgress::default();
        skipped.advance(255, 1.0);
        assert_eq!(bar.fraction(), skipped.fraction());
        assert!(bar.fraction() < 1.0);
        assert!(bar.can_enter());
        bar.advance(256, 1.0);
        assert_eq!(bar.fraction(), 1.0);
    }

    #[test]
    fn progress_waits_for_assets() {
        let mut bar = TitleProgress::default();
        bar.advance(1, 0.0);
        bar.advance(500, 0.97);
        assert!((bar.fraction() - 0.99).abs() < f32::EPSILON);
        assert!(!bar.can_enter());
        bar.advance(510, 1.0);
        assert_eq!(bar.fraction(), 1.0);
    }
}
