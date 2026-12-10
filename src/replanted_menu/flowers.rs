use super::{flower_curves::*, *};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowerSlot {
    Left,
    Middle,
    Right,
}

#[derive(Event)]
pub(crate) struct PluckFlower {
    pub(crate) slot: FlowerSlot,
}

#[derive(Component)]
pub(crate) struct Flower {
    slot: FlowerSlot,
    pivot: Vec2,
    size: Vec2,
    elapsed: Option<f32>,
}

pub(super) fn spawn(parent: &mut ChildSpawnerCommands, images: &[Handle<Image>; 3]) {
    let [left, middle, right] = images;
    parent
        .spawn((menu_slot(1660.5, -608.0, 523.0, 350.0), Pickable::IGNORE))
        .with_children(|grove| {
            for (slot, image, position, size, pivot) in [
                (
                    FlowerSlot::Left,
                    left,
                    Vec2::new(-184.3, 15.5),
                    Vec2::new(150.0, 149.0),
                    Vec2::splat(0.5),
                ),
                (
                    FlowerSlot::Middle,
                    middle,
                    Vec2::new(-54.6, 92.2),
                    Vec2::new(134.0, 178.0),
                    Vec2::splat(0.5),
                ),
                (
                    FlowerSlot::Right,
                    right,
                    Vec2::new(172.1, -110.867_51),
                    Vec2::new(177.0, 212.0),
                    Vec2::new(0.445_122_75, 0.345_908_02),
                ),
            ] {
                let pivot = Vec2::new(pivot.x, 1.0 - pivot.y);
                let top_left = Vec2::new(261.5 + position.x, 175.0 - position.y) - size * pivot;
                grove
                    .spawn((
                        placed(top_left.x, top_left.y, size.x, size.y),
                        MenuAction::Flower(slot),
                        RelativeCursorPosition::default(),
                        FocusPolicy::Block,
                    ))
                    .with_child((
                        placed(0.0, 0.0, size.x, size.y),
                        sprite_image(image),
                        UiTransform::default(),
                        Pickable::IGNORE,
                        FocusPolicy::Pass,
                        Flower {
                            slot,
                            pivot,
                            size,
                            elapsed: None,
                        },
                    ));
            }
        });
}

pub(crate) fn pluck(
    trigger: On<PluckFlower>,
    mut commands: Commands,
    mut flowers: Query<(&mut Flower, &ChildOf)>,
    mut audio: Option<MessageWriter<crate::music::UiSound>>,
) {
    if let Some((mut flower, parent)) = flowers
        .iter_mut()
        .find(|(flower, _)| flower.slot == trigger.slot)
        && flower.elapsed.is_none()
    {
        commands
            .entity(parent.parent())
            .remove::<(MenuAction, RelativeCursorPosition)>()
            .insert((FocusPolicy::Pass, Pickable::IGNORE));
        flower.elapsed = Some(0.0);
        crate::music::play_ui_sound(&mut audio, crate::music::UiSound::Flower);
    }
}

pub(crate) fn animate(
    time: Res<Time>,
    mut flowers: Query<(&mut Flower, &mut Node, &mut UiTransform)>,
) {
    for (mut flower, mut node, mut transform) in &mut flowers {
        let Some(elapsed) = flower.elapsed else {
            continue;
        };
        let (duration, x_track, y_track, width_track) = match flower.slot {
            FlowerSlot::Left => (1.466_666_7, FLOWER_1_X, FLOWER_1_Y, [].as_slice()),
            FlowerSlot::Middle => (1.0, FLOWER_2_X, FLOWER_2_Y, FLOWER_2_WIDTH),
            FlowerSlot::Right => (0.833_333_3, FLOWER_3_X, FLOWER_3_Y, FLOWER_3_WIDTH),
        };

        if elapsed >= duration {
            continue;
        }
        let elapsed = (elapsed + time.delta_secs()).min(duration);
        flower.elapsed = Some(elapsed);
        let width = sample_curve(width_track, elapsed, flower.size.x);
        let size = Vec2::new(width, flower.size.y);
        let pivot_at = Vec2::new(
            flower.size.x * 0.5 + sample_curve(x_track, elapsed, 0.0),
            flower.size.y * 0.5 - sample_curve(y_track, elapsed, 0.0),
        );
        let top_left = pivot_at - size * flower.pivot;
        node.left = canvas_units(top_left.x);
        node.top = canvas_units(top_left.y);
        node.width = canvas_units(width);

        if flower.slot == FlowerSlot::Left {
            transform.rotation = Rot2::degrees(-sample_curve(FLOWER_1_ROTATION, elapsed, 0.0));
            transform.scale.y = sample_curve(FLOWER_1_HEIGHT_SCALE, elapsed, 1.0);
        }
    }
}

#[test]
fn plucked_flower_loses_hitbox() {
    let mut world = World::new();
    world.add_observer(pluck);
    world
        .commands()
        .spawn_empty()
        .with_children(|root| spawn(root, &default()));
    world.flush();
    world.trigger(PluckFlower {
        slot: FlowerSlot::Left,
    });
    world.flush();

    let mut buttons = world.query_filtered::<&MenuAction, With<RelativeCursorPosition>>();
    let remaining: Vec<_> = buttons.iter(&world).copied().collect();
    assert_eq!(remaining.len(), 2);
    assert!(remaining.contains(&MenuAction::Flower(FlowerSlot::Middle)));
    assert!(remaining.contains(&MenuAction::Flower(FlowerSlot::Right)));
    assert!(
        world
            .query::<&Flower>()
            .iter(&world)
            .any(|flower| flower.slot == FlowerSlot::Left && flower.elapsed == Some(0.0))
    );
}
