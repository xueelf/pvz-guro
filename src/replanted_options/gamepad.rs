use bevy::{
    input::{
        InputSystems,
        keyboard::KeyboardInput,
        mouse::{AccumulatedMouseMotion, MouseButtonInput},
    },
    prelude::*,
    ui::UiSystems,
    window::PrimaryWindow,
};
use windows::Gaming::Input::{Gamepad as Device, GamepadButtons, GamepadReading};

use super::Settings;

pub(super) fn install(app: &mut App) {
    app.init_resource::<Controller>()
        .add_systems(PreUpdate, poll.after(InputSystems).before(UiSystems::Focus));
}

#[derive(Default, Resource)]
struct Controller {
    device: Option<Device>,
    next_scan: f64,
    fraction: Vec2,
    click: Button,
    cancel: Button,
}

impl Controller {
    fn read(&mut self, now: f64) -> Option<GamepadReading> {
        if self.device.is_none() && now < self.next_scan {
            return None;
        }
        self.next_scan = now + 0.5;
        let device = Device::Gamepads().ok()?.First().ok()?.next()?;

        if self.device.as_ref().is_some_and(|old| *old != device) {
            return None;
        }
        let reading = device.GetCurrentReading().ok()?;
        self.device = Some(device);
        Some(reading)
    }
}

#[derive(Default, PartialEq, Eq)]
enum Button {
    #[default]
    WaitingForRelease,
    Ready,
    Owned,
}

impl Button {
    fn sync<T: Copy + Eq + std::hash::Hash + Send + Sync + 'static>(
        &mut self,
        input: &mut ButtonInput<T>,
        key: T,
        down: Option<bool>,
        physical: bool,
    ) {
        if *self == Self::Owned && !physical {
            match down {
                Some(true) => return,
                Some(false) => input.release(key),
                // 手柄断开或窗口失焦时，取消尚未完成的点击。
                None => input.reset(key),
            }
        }
        *self = match down {
            Some(false) => Self::Ready,
            Some(true) if !physical && *self == Self::Ready && !input.pressed(key) => {
                input.press(key);
                Self::Owned
            }
            _ => Self::WaitingForRelease,
        };
    }
}

fn move_cursor(mut window: Mut<Window>, fraction: &mut Vec2, stick: Vec2, speed: f32, dt: f32) {
    const DEAD_ZONE: f32 = 0.2;
    let strength = ((stick.length() - DEAD_ZONE) / (1. - DEAD_ZONE)).clamp(0., 1.);

    if strength <= 0. {
        *fraction = Vec2::ZERO;
        return;
    }
    let size = window.physical_size().as_vec2();
    let position = window.physical_cursor_position();
    let current = position.unwrap_or(size * 0.5);
    let distance = strength * (0.5 + speed) * size.y * dt.min(0.05);
    let next = (current + *fraction + stick.normalize() * distance)
        .clamp(Vec2::ZERO, (size - Vec2::ONE).max(Vec2::ZERO));
    let pixel = next.round();
    *fraction = next - pixel;

    if position != Some(pixel) {
        window.set_physical_cursor_position(Some(pixel.as_dvec2()));
    }
}

fn poll(
    mut pad: ResMut<Controller>,
    window: Single<&mut Window, With<PrimaryWindow>>,
    settings: Res<Settings>,
    time: Res<Time<Real>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    mut click: MessageReader<MouseButtonInput>,
    mut keyboard: MessageReader<KeyboardInput>,
) {
    let reading = if window.visible && window.focused {
        pad.read(time.elapsed_secs_f64())
    } else {
        // 失焦时系统可能不再上报实体鼠标的松开事件，不能把拖动留到下一次聚焦。
        mouse.reset(MouseButton::Left);
        None
    };

    if reading.is_none() && pad.device.is_none() {
        click.clear();
        keyboard.clear();
        return;
    }
    let left = click
        .read()
        .filter(|e| e.button == MouseButton::Left)
        .count()
        != 0;
    let escape = keyboard
        .read()
        .filter(|e| e.key_code == KeyCode::Escape)
        .count()
        != 0;
    pad.click.sync(
        &mut mouse,
        MouseButton::Left,
        reading.map(|r| r.Buttons.contains(GamepadButtons::A)),
        left,
    );
    pad.cancel.sync(
        &mut keys,
        KeyCode::Escape,
        reading.map(|r| r.Buttons.contains(GamepadButtons::B)),
        escape,
    );
    let Some(reading) = reading else {
        pad.device = None;
        pad.fraction = Vec2::ZERO;
        return;
    };
    let stick = Vec2::new(
        reading.LeftThumbstickX as f32,
        -reading.LeftThumbstickY as f32,
    );

    if motion.delta == Vec2::ZERO
        && !left
        && (!mouse.pressed(MouseButton::Left) || pad.click == Button::Owned)
    {
        move_cursor(
            window.into_inner(),
            &mut pad.fraction,
            stick,
            settings.preferences.cursor_speed,
            time.delta_secs(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_loss_cancels_physical_click() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<Controller>();
        world.init_resource::<Settings>();
        world.init_resource::<Time<Real>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<AccumulatedMouseMotion>();
        world.init_resource::<Messages<KeyboardInput>>();
        world.init_resource::<Messages<MouseButtonInput>>();
        world.spawn((
            Window {
                focused: false,
                ..default()
            },
            PrimaryWindow,
        ));

        for released in [false, true] {
            let mut mouse = ButtonInput::default();
            mouse.press(MouseButton::Left);

            if released {
                mouse.release(MouseButton::Left);
            }
            world.insert_resource(mouse);
            world.run_system_once(poll).unwrap();
            let mouse = world.resource::<ButtonInput<MouseButton>>();
            assert!(crate::menu::left_button_idle(mouse));
            assert!(!mouse.just_pressed(MouseButton::Left));
        }
    }

    #[test]
    fn reconnect_waits_for_release() {
        let mut button = Button::default();
        let mut mouse = ButtonInput::default();
        let left = MouseButton::Left;

        for down in [Some(false), Some(true)] {
            button.sync(&mut mouse, left, down, false);
        }
        assert!(mouse.just_pressed(left));
        button.sync(&mut mouse, left, None, false);
        assert!(!mouse.pressed(left) && !mouse.just_released(left));
        button.sync(&mut mouse, left, Some(true), false);
        assert!(!mouse.pressed(left));

        for down in [false, true, false] {
            button.sync(&mut mouse, left, Some(down), false);
        }
        assert!(mouse.just_released(left));
    }

    #[test]
    fn physical_press_takes_ownership() {
        let mut button = Button::default();
        let mut keys = ButtonInput::default();

        for (held, physical) in [(false, false), (true, false), (true, true), (false, false)] {
            button.sync(&mut keys, KeyCode::Escape, Some(held), physical);
        }
        assert!(keys.pressed(KeyCode::Escape));
    }

    #[test]
    fn stationary_cursor_keeps_window_unchanged() {
        let mut world = World::new();
        let mut window = Window::default();
        window.set_physical_cursor_position(Some(Vec2::ZERO.as_dvec2()));
        let id = world.spawn(window).id();
        world.clear_trackers();
        let mut window = world.get_mut::<Window>(id).unwrap();
        let mut fraction = Vec2::ZERO;

        for stick in [Vec2::ZERO, Vec2::NEG_X, Vec2::X] {
            move_cursor(window.reborrow(), &mut fraction, stick, 1., 0.0001);
            assert!(!window.is_changed(), "{stick:?}");
        }
    }

    #[test]
    fn stick_respects_dead_zone_and_bounds() {
        let mut world = World::new();
        let id = world.spawn(Window::default()).id();
        let mut window = world.get_mut::<Window>(id).unwrap();
        window.resolution.set_physical_resolution(1280, 720);
        let mut fraction = Vec2::ZERO;
        move_cursor(window.reborrow(), &mut fraction, Vec2::splat(0.1), 1., 0.05);
        assert!(window.cursor_position().is_none());

        for (speed, expected) in [(0., 18.), (0.5, 36.), (1., 54.)] {
            window.set_physical_cursor_position(Some(Vec2::ZERO.as_dvec2()));
            move_cursor(window.reborrow(), &mut fraction, Vec2::X, speed, 0.05);
            assert_eq!(window.physical_cursor_position(), Some(Vec2::X * expected));
        }
        window.set_physical_cursor_position(Some(Vec2::new(1278., 718.).as_dvec2()));
        move_cursor(window.reborrow(), &mut fraction, Vec2::ONE, 1., 0.05);
        assert_eq!(
            window.physical_cursor_position(),
            Some(Vec2::new(1279., 719.))
        );
    }
}
