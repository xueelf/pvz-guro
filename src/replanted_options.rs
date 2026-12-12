use std::{fs, io, path::PathBuf};

use bevy::{
    input::mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    sprite::{BorderRect, TextureSlicer},
    text::Justify,
    ui::{
        ComputedUiRenderTargetInfo, FocusPolicy, RelativeCursorPosition, ScrollPosition,
        widget::NodeImageMode,
    },
    ui_widgets::{ControlOrientation, Scrollbar, ScrollbarThumb},
    window::{
        Monitor, MonitorSelection, OnMonitor, PresentMode, PrimaryMonitor, PrimaryWindow,
        VideoModeSelection, WindowCloseRequested, WindowMode, WindowPosition,
    },
};
use serde::{Deserialize, Serialize};

#[cfg(windows)]
mod gamepad;
#[cfg(test)]
mod tests;

use crate::{
    Screen,
    menu::{CANVAS_HEIGHT, MenuFont, canvas_units, menu_input},
    music::{UiSound, play_ui_sound},
    replanted_menu::{
        DIALOG_BUTTON_SIZE, DIALOG_GOLD, DialogButtonHit, DialogButtonLook, DialogSlices,
        HOVER_SHADOW, PressOffset, ReplantedMenu, dialog_button_is_hit, placed, spawn_dialog_art,
        spawn_dialog_button_art,
    },
};

// 年度版菜单按 720p 坐标布局，只拉伸墓碑两肩下方没有装饰的直段。
const SCALE: f32 = CANVAS_HEIGHT / 720.0;
const WIDTH: f32 = 423.0;
const HEIGHT: f32 = 654.0;
const MUSIC_Y: f32 = 135.0;
const RESOLUTION_Y: f32 = 219.0;
const MODE_Y: f32 = RESOLUTION_Y + 32.0;
const FOOTER_Y: f32 = HEIGHT - 117.0;
const LABEL: Color = Color::srgb_u8(160, 163, 193);
const DROPDOWN_LABEL: Color = Color::srgb_u8(152, 190, 111);
const MARK_TINT: Color = Color::srgb_u8(226, 194, 156);
const HANDLE_WIDTH: f32 = 22.0;
const SLIDER_TRAVEL: f32 = 113.0;
const SLIDER_HIT_WIDTH: f32 = SLIDER_TRAVEL + HANDLE_WIDTH;
const DISPLAY_TIMEOUT_SECS: u64 = 15;
const MIN_ASPECT: f32 = 16.0 / 10.0;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Node {
    placed(x * SCALE, y * SCALE, w * SCALE, h * SCALE)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum DisplayMode {
    Fullscreen,
    Borderless,
    #[default]
    Windowed,
}

impl DisplayMode {
    const ALL: [Self; 3] = [Self::Fullscreen, Self::Borderless, Self::Windowed];

    fn label(self) -> &'static str {
        match self {
            Self::Fullscreen => "全屏显示",
            Self::Borderless => "无边框",
            Self::Windowed => "窗口化",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Display {
    mode: DisplayMode,
    size: Option<[u32; 2]>,
}

impl Display {
    fn apply(self, window: &mut Window, monitor: Option<&Monitor>) {
        let current = MonitorSelection::Current;
        window.mode = match self.mode {
            DisplayMode::Fullscreen => {
                let mode = monitor
                    .zip(self.size)
                    .and_then(|(monitor, size)| {
                        monitor
                            .video_modes
                            .iter()
                            .filter(|mode| mode.physical_size.to_array() == size)
                            .max_by_key(|mode| (mode.refresh_rate_millihertz, mode.bit_depth))
                    })
                    .copied()
                    .map_or(VideoModeSelection::Current, VideoModeSelection::Specific);
                WindowMode::Fullscreen(current, mode)
            }
            DisplayMode::Borderless => WindowMode::BorderlessFullscreen(current),
            DisplayMode::Windowed => {
                if let Some([width, height]) = self.size {
                    window.resolution.set_physical_resolution(width, height);
                }
                WindowMode::Windowed
            }
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Preferences {
    pub(crate) music: f32,
    pub(crate) effects: f32,
    cursor_speed: f32,
    vibration: bool,
    vsync: bool,
    screen_shake: bool,
    high_contrast: bool,
    half_speed: bool,
    display: Display,
    window_position: Option<[i32; 2]>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            music: 1.0,
            effects: 1.0,
            cursor_speed: 0.5,
            vibration: true,
            vsync: true,
            screen_shake: true,
            high_contrast: false,
            half_speed: false,
            display: Display::default(),
            window_position: None,
        }
    }
}

#[derive(Default, Resource)]
pub(crate) struct Settings {
    pub(crate) preferences: Preferences,
    path: Option<PathBuf>,
    saved: Preferences,
}

impl Settings {
    fn open(use_disk: bool) -> Self {
        let path = use_disk
            .then(|| std::env::var_os("LOCALAPPDATA"))
            .flatten()
            .map(PathBuf::from)
            .map(|path| path.join("pvz-guro").join("options.ron"));
        path.map_or_else(Self::default, Self::open_path)
    }

    fn open_path(path: PathBuf) -> Self {
        let mut preferences: Preferences = match fs::read(&path)
            .and_then(|bytes| ron::de::from_bytes(&bytes).map_err(io::Error::other))
        {
            Ok(preferences) => preferences,
            Err(err) if err.kind() == io::ErrorKind::NotFound => Preferences::default(),
            Err(err) => {
                // 读取失败时仅使用内存设置，避免退出时保存窗口位置覆盖原文件。
                warn!("Could not load {}: {err}", path.display());
                return Self::default();
            }
        };
        preferences.music = valid_gain(preferences.music);
        preferences.effects = valid_gain(preferences.effects);
        preferences.cursor_speed = valid_gain(preferences.cursor_speed);
        preferences.display.size = preferences.display.size.filter(supported_resolution);
        Self {
            preferences,
            path: Some(path),
            saved: preferences,
        }
    }

    fn save(&mut self) {
        if self.preferences == self.saved {
            return;
        }
        let Some(path) = &self.path else { return };
        let result = (|| -> io::Result<()> {
            let data = ron::ser::to_string(&self.preferences).map_err(io::Error::other)?;
            fs::create_dir_all(path.parent().expect("options directory"))?;
            let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
            fs::write(&temporary, data)
                .and_then(|()| fs::rename(&temporary, path))
                .inspect_err(|_| {
                    let _ = fs::remove_file(&temporary);
                })
        })();

        match result {
            Ok(()) => self.saved = self.preferences,
            Err(err) => warn!("Could not save display and sound options: {err}"),
        }
    }
}

fn valid_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

#[cfg_attr(test, derive(Default))]
pub(crate) struct OptionsArt {
    track: Handle<Image>,
    handle: [Handle<Image>; 2],
    checkbox: [Handle<Image>; 3],
    frame: Handle<Image>,
    back: [Handle<Image>; 2],
    item_check: Handle<Image>,
    arrow: Handle<Image>,
}

#[derive(Event)]
pub(crate) struct OpenOptions;

#[derive(Component, Default)]
pub(crate) struct OptionsOverlay {
    pressed: Option<Control>,
    hovered: Option<Control>,
    drag_offset: f32,
    list: Option<Entity>,
    confirmation: Option<DisplayConfirmation>,
}

struct DisplayConfirmation {
    dialog: Entity,
    next: Display,
    previous_mode: WindowMode,
    previous_size: UVec2,
    previous_position: WindowPosition,
    started: std::time::Duration,
}

impl OptionsOverlay {
    fn shortcut(&self, keys: &ButtonInput<KeyCode>) -> Option<Control> {
        let escape = keys.just_pressed(KeyCode::Escape);

        if self.list.is_some() {
            return escape.then_some(Control::CloseList);
        }
        // 只有点击确认才保留显示设置的改动。
        if self.confirmation.is_some() {
            return escape.then_some(Control::Cancel);
        }
        let confirm = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]);
        (escape || confirm).then_some(Control::Close)
    }
}

#[derive(Clone, Copy, Component, PartialEq, Eq)]
enum Control {
    Music,
    Effects,
    CursorSpeed,
    Check(Toggle),
    Mode,
    Resolution,
    ChooseMode(DisplayMode),
    ChooseResolution([u32; 2]),
    CloseList,
    Close,
    Confirm,
    Cancel,
}

impl Control {
    fn is_disabled(self, mode: DisplayMode) -> bool {
        self == Self::Resolution && mode == DisplayMode::Borderless
    }

    fn is_slider(self) -> bool {
        matches!(self, Self::Music | Self::Effects | Self::CursorSpeed)
    }

    fn is_stone(self) -> bool {
        matches!(self, Self::Close | Self::Confirm | Self::Cancel)
    }
}

#[derive(Component)]
struct SliderHandle(Control);

#[derive(Component)]
struct StoneFace;

#[derive(Component)]
struct DropdownLabel(Control);

#[derive(Component)]
struct ConfirmCaption;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Toggle {
    Vibration,
    VSync,
    Shake,
    HighContrast,
    HalfSpeed,
}

impl Toggle {
    const ROWS: [(Self, &'static str); 5] = [
        (Self::Vibration, "振动"),
        (Self::VSync, "垂直同步"),
        (Self::Shake, "屏幕震动"),
        (Self::HighContrast, "高对比度"),
        (Self::HalfSpeed, "半速"),
    ];

    fn enabled(self, mut values: Preferences) -> bool {
        *self.setting(&mut values)
    }

    fn setting(self, p: &mut Preferences) -> &mut bool {
        match self {
            Self::Vibration => &mut p.vibration,
            Self::VSync => &mut p.vsync,
            Self::Shake => &mut p.screen_shake,
            Self::HighContrast => &mut p.high_contrast,
            Self::HalfSpeed => &mut p.half_speed,
        }
    }
}

impl Preferences {
    fn slider(self, control: Control) -> f32 {
        match control {
            Control::Music => self.music,
            Control::Effects => self.effects,
            Control::CursorSpeed => self.cursor_speed,
            _ => unreachable!("slider expected"),
        }
    }
}

pub(crate) fn install(app: &mut App, use_disk: bool) {
    #[cfg(windows)]
    if use_disk {
        gamepad::install(app);
    }
    app.insert_resource(Settings::open(use_disk))
        .add_observer(open)
        .add_systems(Startup, apply_preferences)
        .add_systems(
            Last,
            save_window_position
                .run_if(on_message::<AppExit>.or_else(on_message::<WindowCloseRequested>)),
        )
        .add_systems(
            Update,
            (scroll_list, update)
                .chain()
                .after(menu_input)
                .run_if(any_with_component::<OptionsOverlay>),
        )
        .add_systems(
            PostUpdate,
            refresh
                .after(bevy::ui::UiSystems::Propagate)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                .before(crate::replanted_menu::update_dialog_art)
                .run_if(any_with_component::<OptionsOverlay>),
        );
}

impl OptionsArt {
    pub(crate) fn load(server: &AssetServer) -> Self {
        let sprite = |name: &str| server.load(format!("menu/options/{name}.png"));
        Self {
            track: sprite("track"),
            handle: ["handle", "handle-pressed"].map(sprite),
            checkbox: ["checkbox", "checkbox-pressed", "checkbox-checked"].map(sprite),
            frame: sprite("frame"),
            back: ["back", "back-pressed"].map(sprite),
            item_check: sprite("check"),
            arrow: sprite("arrow"),
        }
    }

    pub(crate) fn textures(&self) -> impl Iterator<Item = &Handle<Image>> {
        [&self.track, &self.item_check, &self.arrow, &self.frame]
            .into_iter()
            .chain(&self.handle)
            .chain(&self.checkbox)
            .chain(&self.back)
    }
}

fn apply_vsync(window: &mut Window, enabled: bool) {
    window.present_mode = if enabled {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    };
}

type DisplayWindow<'a> = (Entity, &'a mut Window, Option<&'a OnMonitor>);

fn apply_preferences(
    _main_thread: bevy::ecs::system::NonSendMarker,
    settings: Res<Settings>,
    displayed: Option<Single<DisplayWindow, With<PrimaryWindow>>>,
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
) {
    let preferences = settings.preferences;

    if let Some(displayed) = displayed {
        let (entity, mut window, current) = displayed.into_inner();
        apply_vsync(&mut window, preferences.vsync);
        let monitor = window_monitor(&monitors, current);
        preferences.display.apply(&mut window, monitor);

        if window.mode == WindowMode::Windowed {
            let saved = preferences.window_position.map(IVec2::from_array);
            place_window(entity, &mut window, monitor, saved);
        }
    }
}

fn place_window(
    entity: Entity,
    window: &mut Window,
    monitor: Option<&Monitor>,
    saved: Option<IVec2>,
) {
    let client = window.resolution.physical_size().as_ivec2();
    // 此时 Winit 还没应用已保存的分辨率，只测量窗口边框。
    let frame = bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let native = windows.get_window(entity)?;
        let outer = native.outer_size();
        let inner = native.inner_size();
        Some(IVec2::new(
            outer.width as i32 - inner.width as i32,
            outer.height as i32 - inner.height as i32,
        ))
    });
    #[cfg(windows)]
    let screen = frame.and_then(|border| {
        monitor_area(saved.map_or(IVec2::ZERO, |p| p.saturating_add((client + border) / 2)))
    });
    #[cfg(not(windows))]
    let screen = None;
    let Some((extent, area)) = screen.or_else(|| {
        let monitor = monitor?;
        let origin = monitor.physical_position;
        let extent = IVec2::new(
            monitor.physical_width as i32,
            monitor.physical_height as i32,
        );
        Some((extent, IRect::from_corners(origin, origin + extent)))
    }) else {
        window.position = WindowPosition::Centered(MonitorSelection::Primary);
        return;
    };
    let border = frame.unwrap_or_default();

    // 换到更小的显示器时恢复默认窗口，避免不可拖拽的窗口挡住选项入口。
    if client.cmpgt(extent).any() {
        let available = (area.size() - border).max(IVec2::ONE);
        let scale = (available.as_vec2() / crate::DEFAULT_WINDOW_SIZE.as_vec2())
            .min_element()
            .min(1.0);
        let size = (crate::DEFAULT_WINDOW_SIZE.as_vec2() * scale)
            .as_uvec2()
            .max(UVec2::ONE);
        window.resolution.set_physical_resolution(size.x, size.y);
    }
    let size = window.resolution.physical_size().as_ivec2() + border;
    window.position = WindowPosition::At(initial_position(area, size, saved));
}

#[cfg(windows)]
fn monitor_area(point: IVec2) -> Option<(IVec2, IRect)> {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
    };

    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..default()
    };
    // SAFETY: MonitorFromPoint 返回系统提供的显示器句柄，info 为完整的输出结构体预留了空间。
    unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: point.x,
                y: point.y,
            },
            MONITOR_DEFAULTTOPRIMARY,
        );

        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
    }
    let screen = info.rcMonitor;
    let extent = IVec2::new(screen.right - screen.left, screen.bottom - screen.top);
    let r = info.rcWork;
    Some((extent, IRect::new(r.left, r.top, r.right, r.bottom)))
}

fn initial_position(area: IRect, size: IVec2, saved: Option<IVec2>) -> IVec2 {
    let space = (area.size() - size).max(IVec2::ZERO);

    match saved {
        Some(p) if area.contains(p.saturating_add(size / 2)) => p.clamp(area.min, area.min + space),
        _ => area.min + space / 2,
    }
}

fn save_window_position(
    window: Single<&Window, With<PrimaryWindow>>,
    mut settings: ResMut<Settings>,
    options: Query<&OptionsOverlay>,
) {
    if window.mode == WindowMode::Windowed
        && let WindowPosition::At(position) = window.position
        && !options.iter().any(|o| o.confirmation.is_some())
        && settings.preferences.window_position != Some(position.to_array())
    {
        settings.preferences.window_position = Some(position.to_array());
        settings.save();
    }
}

fn window_monitor<'a>(
    monitors: &'a Query<(&Monitor, Has<PrimaryMonitor>)>,
    current: Option<&OnMonitor>,
) -> Option<&'a Monitor> {
    current
        .and_then(|OnMonitor(entity)| monitors.get(*entity).ok())
        .or_else(|| monitors.iter().find(|(_, is_primary)| *is_primary))
        .map(|(monitor, _)| monitor)
}

fn open(
    _: On<OpenOptions>,
    mut commands: Commands,
    fonts: Res<MenuFont>,
    menu: Res<ReplantedMenu>,
    settings: Res<Settings>,
    existing: Query<(), With<OptionsOverlay>>,
) {
    if !existing.is_empty() {
        return;
    }
    let art = &menu.options;
    let [idle_handle, _] = &art.handle;
    let [checkbox_frame, _, checkmark] = &art.checkbox;
    commands
        .spawn((
            OptionsOverlay::default(),
            DespawnOnExit(Screen::Menu),
            GlobalZIndex(100),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.30)),
            FocusPolicy::Block,
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    OptionsPanel,
                    Node {
                        width: canvas_units(WIDTH * SCALE),
                        height: canvas_units(HEIGHT * SCALE),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ImageNode::new(art.frame.clone()).with_mode(NodeImageMode::Sliced(
                        TextureSlicer {
                            border: BorderRect {
                                min_inset: Vec2::new(0.0, 330.0),
                                max_inset: Vec2::new(0.0, 142.0),
                            },
                            max_corner_scale: f32::MAX,
                            ..default()
                        },
                    )),
                    FocusPolicy::Pass,
                ))
                .with_children(|panel| {
                    for (i, (control, label)) in [
                        (Control::Music, "音乐"),
                        (Control::Effects, "音效"),
                        (Control::CursorSpeed, "光标速度"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let center = MUSIC_Y + 27.0 * i as f32;
                        option_label(panel, &menu, &fonts, label, center, 186.0);
                        panel
                            .spawn((
                                control,
                                RelativeCursorPosition::default(),
                                rect(199.0, center - 13.0, SLIDER_HIT_WIDTH, 26.0),
                                FocusPolicy::Block,
                            ))
                            .with_children(|slider| {
                                slider.spawn((
                                    rect(0.0, 10.0, SLIDER_HIT_WIDTH, 7.0),
                                    ImageNode::new(art.track.clone()),
                                    FocusPolicy::Pass,
                                ));
                                let volume = settings.preferences.slider(control);
                                slider.spawn((
                                    SliderHandle(control),
                                    rect(volume * SLIDER_TRAVEL, -2.0, HANDLE_WIDTH, 30.0),
                                    ImageNode::new(idle_handle.clone()),
                                    FocusPolicy::Pass,
                                ));
                            });
                    }
                    for (control, label) in
                        [(Control::Resolution, "分辨率"), (Control::Mode, "屏幕模式")]
                    {
                        let (x, center, width) = dropdown_geometry(control);
                        option_label(panel, &menu, &fonts, label, center, 186.0);
                        panel
                            .spawn((
                                control,
                                RelativeCursorPosition::default(),
                                ImageNode::new(checkbox_frame.clone()).with_mode(
                                    NodeImageMode::Sliced(TextureSlicer {
                                        border: BorderRect {
                                            min_inset: Vec2::new(45.0, 76.0),
                                            max_inset: Vec2::new(54.0, 48.0),
                                        },
                                        ..default()
                                    }),
                                ),
                                DialogSlices,
                                rect(x, center - 14.0, width, 34.0),
                                FocusPolicy::Pass,
                            ))
                            .with_children(|dropdown| {
                                dropdown.spawn((
                                    DialogButtonHit,
                                    RelativeCursorPosition::default(),
                                    rect(2.0, 0.0, width - 7.0, 28.0),
                                    FocusPolicy::Block,
                                ));
                                dropdown.spawn((
                                    rect(width - 27.0, 9.0, 14.0, 10.0),
                                    ImageNode::new(art.arrow.clone()).with_color(MARK_TINT),
                                    FocusPolicy::Pass,
                                ));
                                dropdown
                                    .spawn((
                                        Node {
                                            align_items: AlignItems::Center,
                                            ..rect(12.0, 0.0, width - 39.0, 28.0)
                                        },
                                        FocusPolicy::Pass,
                                    ))
                                    .with_child((
                                        DropdownLabel(control),
                                        Text::default(),
                                        menu.dialog_font(&fonts, 14.0 * SCALE),
                                        TextColor(DROPDOWN_LABEL),
                                        TextLayout::no_wrap(),
                                        FocusPolicy::Pass,
                                    ));
                            });
                    }
                    for (i, (toggle, label)) in Toggle::ROWS.into_iter().enumerate() {
                        let center = MODE_Y + 30.0 + 29.0 * i as f32;
                        option_label(panel, &menu, &fonts, label, center, 274.0);
                        let mut checkbox = panel.spawn((
                            Control::Check(toggle),
                            RelativeCursorPosition::default(),
                            rect(288.0, center - 12.0, 32.0, 29.0),
                            ImageNode::new(checkbox_frame.clone()),
                            FocusPolicy::Pass,
                        ));
                        checkbox.with_children(|button| {
                            button.spawn((
                                toggle,
                                rect(0.0, 0.0, 32.0, 29.0),
                                ImageNode::new(checkmark.clone()).with_color(MARK_TINT),
                                FocusPolicy::Pass,
                            ));
                            // 透明投影要避开下一行的点击区域。
                            button.spawn((
                                DialogButtonHit,
                                RelativeCursorPosition::default(),
                                rect(-95.0, 0.0, 123.0, 24.0),
                                FocusPolicy::Block,
                            ));
                        });
                    }
                    close_button(panel, &menu, &fonts);
                });
        });
}

fn caption<'a>(
    parent: &'a mut ChildSpawnerCommands,
    menu: &ReplantedMenu,
    fonts: &MenuFont,
    content: impl Into<String>,
    size: f32,
    color: Color,
    region: Node,
) -> EntityCommands<'a> {
    let mut label = parent.spawn((
        Node {
            justify_content: if region.justify_content == JustifyContent::Default {
                JustifyContent::Center
            } else {
                region.justify_content
            },
            align_items: AlignItems::Center,
            ..region
        },
        FocusPolicy::Pass,
    ));
    label.with_child((
        Text::new(content),
        menu.dialog_font(fonts, size),
        TextColor(color),
        TextLayout::no_wrap(),
        FocusPolicy::Pass,
    ));
    label
}

fn option_label(
    panel: &mut ChildSpawnerCommands,
    menu: &ReplantedMenu,
    fonts: &MenuFont,
    text: &str,
    center: f32,
    right: f32,
) {
    caption(
        panel,
        menu,
        fonts,
        text,
        17.0 * SCALE,
        LABEL,
        Node {
            justify_content: JustifyContent::End,
            ..rect(right - 120.0, center - 14.0, 120.0, 28.0)
        },
    );
}

fn close_button(panel: &mut ChildSpawnerCommands, menu: &ReplantedMenu, fonts: &MenuFont) {
    let [normal, _] = &menu.options.back;
    panel
        .spawn((
            Control::Close,
            DialogButtonLook::default(),
            RelativeCursorPosition::default(),
            FocusPolicy::Block,
            Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..rect(30.0, FOOTER_Y, 360.0, 100.0)
            },
        ))
        .with_children(|button| {
            button.spawn((
                StoneFace,
                rect(0.0, 0.0, 360.0, 100.0),
                ImageNode::new(normal.clone()).with_mode(NodeImageMode::Stretch),
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ));
            button.spawn((
                PressOffset(Vec2::Y * (CANVAS_HEIGHT / 600.0)),
                Text::new("确定"),
                Node {
                    top: canvas_units(-3.0 * SCALE),
                    ..default()
                },
                menu.dialog_font(fonts, 34.0 * SCALE),
                TextShadow {
                    offset: Vec2::Y,
                    color: HOVER_SHADOW,
                },
                TextLayout::no_wrap(),
                FocusPolicy::Pass,
                Pickable::IGNORE,
            ));
        });
}

fn stone_button(
    parent: &mut ChildSpawnerCommands,
    menu: &ReplantedMenu,
    fonts: &MenuFont,
    control: Control,
    label: &str,
    region: Node,
) {
    let mut button = parent.spawn((
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..region
        },
        control,
        RelativeCursorPosition::default(),
        FocusPolicy::Block,
    ));
    spawn_dialog_button_art(
        &mut button,
        menu,
        menu.dialog_font(fonts, DIALOG_BUTTON_SIZE),
        label,
    );
}

fn dropdown_geometry(control: Control) -> (f32, f32, f32) {
    (
        197.0,
        if control == Control::Mode {
            MODE_Y
        } else {
            RESOLUTION_Y
        },
        142.0,
    )
}

#[derive(Component)]
struct OptionsPanel;

fn update(
    _main_thread: bevy::ecs::system::NonSendMarker,
    mut commands: Commands,
    mut overlay: Single<(Entity, &mut OptionsOverlay)>,
    panel: Single<Entity, With<OptionsPanel>>,
    inputs: Query<(&Control, &RelativeCursorPosition, Option<&Children>)>,
    stones: Query<&RelativeCursorPosition, With<DialogButtonHit>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    displayed: Option<Single<DisplayWindow, With<PrimaryWindow>>>,
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
    mut settings: ResMut<Settings>,
    menu: Res<ReplantedMenu>,
    fonts: Res<MenuFont>,
    mut sfx: Option<MessageWriter<UiSound>>,
) {
    let (entity, overlay) = &mut *overlay;
    let mode = settings.preferences.display.mode;
    let pending = overlay.confirmation.is_some();
    let hovered = inputs
        .iter()
        .find_map(|(control, cursor, children)| {
            let active = if pending {
                matches!(control, Control::Confirm | Control::Cancel)
            } else if overlay.list.is_some() {
                matches!(
                    control,
                    Control::ChooseMode(_) | Control::ChooseResolution(_)
                )
            } else {
                !control.is_disabled(mode)
            };
            (active && dialog_button_is_hit(cursor, children, &stones)).then_some(*control)
        })
        .or_else(|| {
            let (_, cursor, _) = inputs.get(overlay.list?).ok()?;
            (!cursor.cursor_over()).then_some(Control::CloseList)
        });

    if overlay.hovered != hovered {
        if hovered.is_some_and(Control::is_stone) {
            play_ui_sound(&mut sfx, UiSound::UiHover);
        }
        overlay.hovered = hovered;
    }
    if buttons.just_pressed(MouseButton::Left) {
        overlay.pressed = hovered;

        match hovered {
            Some(control) if control.is_stone() => play_ui_sound(&mut sfx, UiSound::UiClick),
            Some(Control::CloseList) | None => {}
            Some(_) => play_ui_sound(&mut sfx, UiSound::PlainClick),
        }
    } else if overlay.pressed.is_some() && crate::menu::left_button_idle(&buttons) {
        overlay.pressed = None;
    }
    if let Some(control) = overlay.pressed.filter(|control| control.is_slider())
        && let Some(pointer) = inputs
            .iter()
            .find(|(candidate, ..)| **candidate == control)
            .and_then(|(_, cursor, _)| cursor.normalized)
            .map(|position| (position.x + 0.5) * SLIDER_HIT_WIDTH)
    {
        if buttons.just_pressed(MouseButton::Left) {
            let gain = settings.preferences.slider(control);
            let offset = pointer - gain * SLIDER_TRAVEL;
            // 滑块的锚点在左边缘，拖动时要保留鼠标按下位置与锚点的偏移。
            overlay.drag_offset = if (0.0..=HANDLE_WIDTH).contains(&offset) {
                offset
            } else {
                0.0
            };
        }
        let x = ((pointer - overlay.drag_offset) / SLIDER_TRAVEL).clamp(0.0, 1.0);

        if x != settings.preferences.slider(control) {
            match control {
                Control::Music => settings.preferences.music = x,
                Control::Effects => settings.preferences.effects = x,
                Control::CursorSpeed => settings.preferences.cursor_speed = x,
                _ => unreachable!(),
            }
        }
    }
    let action = if let Some(DisplayConfirmation { started, .. }) = &overlay.confirmation
        && (time.elapsed() - *started).as_secs() >= DISPLAY_TIMEOUT_SECS
    {
        Some(Control::Cancel)
    } else if let Some(shortcut) = overlay.shortcut(&keys) {
        if shortcut == Control::Close && !keys.just_pressed(KeyCode::Escape) {
            play_ui_sound(&mut sfx, UiSound::UiClick);
        }
        Some(shortcut)
    } else if buttons.just_released(MouseButton::Left) {
        let pressed = overlay.pressed.take();

        if pressed.is_some_and(Control::is_slider) {
            settings.save();
        }
        pressed.filter(|&pressed| Some(pressed) == hovered && !pressed.is_slider())
    } else {
        None
    };
    let Some(action) = action else { return };
    let displayed = displayed.map(Single::into_inner);
    overlay.pressed = None;

    if let Some(list) = overlay.list.take() {
        commands.entity(list).despawn();
    }
    match action {
        Control::Close => {
            settings.save();
            commands.entity(*entity).despawn();
        }
        Control::Check(toggle) => {
            let value = toggle.setting(&mut settings.preferences);
            *value = !*value;

            if toggle == Toggle::VSync
                && let Some((_, mut window, _)) = displayed
            {
                apply_vsync(&mut window, *value);
            }
            settings.save();
        }
        Control::Mode | Control::Resolution => {
            let (selected, entries) = if action == Control::Mode {
                (
                    Control::ChooseMode(mode),
                    DisplayMode::ALL
                        .into_iter()
                        .map(|mode| (Control::ChooseMode(mode), mode.label().to_owned()))
                        .collect::<Vec<_>>(),
                )
            } else {
                let Some((_, window, location)) = displayed else {
                    return;
                };
                let monitor = window_monitor(&monitors, location);
                let current = window.physical_size().to_array();
                (
                    Control::ChooseResolution(current),
                    resolutions(monitor, current)
                        .into_iter()
                        .filter(|&[w, h]| {
                            mode != DisplayMode::Windowed
                                || monitor
                                    .is_none_or(|m| w <= m.physical_width && h <= m.physical_height)
                        })
                        .map(|size| (Control::ChooseResolution(size), resolution_label(size)))
                        .collect(),
                )
            };

            if entries.is_empty() {
                return;
            }
            overlay.list = Some(spawn_list(
                &mut commands,
                *panel,
                &menu,
                &fonts,
                action,
                selected,
                entries,
            ));
        }
        Control::ChooseMode(_) | Control::ChooseResolution(_) => {
            let Some((id, mut window, location)) = displayed else {
                return;
            };
            let monitor = window_monitor(&monitors, location);
            let mut current = settings.preferences.display;

            if current.mode != DisplayMode::Borderless {
                current.size = Some(window.physical_size().to_array());
            }
            let mut next = current;

            match action {
                Control::ChooseMode(mode) => next.mode = mode,
                Control::ChooseResolution(size) => next.size = Some(size),
                _ => unreachable!(),
            }
            if current != next {
                // 预览只修改窗口。实际模式（含刷新率）和尺寸可能与存档不同。
                let previous_mode = window.mode;
                let previous_size = window.physical_size();
                let previous_position = window.position;
                next.apply(&mut window, monitor);

                if window.mode == WindowMode::Windowed {
                    let saved = match (previous_mode, previous_position) {
                        (WindowMode::Windowed, WindowPosition::At(position)) => Some(position),
                        _ => settings.preferences.window_position.map(IVec2::from_array),
                    };
                    place_window(id, &mut window, monitor, saved);
                    next.size = Some(window.physical_size().to_array());
                }
                overlay.confirmation = Some(DisplayConfirmation {
                    dialog: spawn_confirmation(&mut commands, *entity, &menu, &fonts),
                    next,
                    previous_mode,
                    previous_size,
                    previous_position,
                    started: time.elapsed(),
                });
            }
        }
        Control::Confirm | Control::Cancel => {
            let Some(confirmation) = overlay.confirmation.take() else {
                return;
            };
            commands.entity(confirmation.dialog).despawn();

            if action == Control::Confirm {
                if confirmation.previous_mode == WindowMode::Windowed
                    && confirmation.next.mode != DisplayMode::Windowed
                    && let WindowPosition::At(position) = confirmation.previous_position
                {
                    settings.preferences.window_position = Some(position.to_array());
                }
                settings.preferences.display = confirmation.next;
                settings.save();
            } else if let Some((_, mut window, _)) = displayed {
                window.mode = confirmation.previous_mode;
                window.position = confirmation.previous_position;
                let size = confirmation.previous_size;
                window.resolution.set_physical_resolution(size.x, size.y);
            }
        }
        Control::CloseList | Control::Music | Control::Effects | Control::CursorSpeed => {}
    }
}

fn supported_resolution(&[width, height]: &[u32; 2]) -> bool {
    (720..=16_384).contains(&height)
        && width <= 16_384
        && width as f32 / height as f32 >= MIN_ASPECT
}

fn resolutions(monitor: Option<&Monitor>, current: [u32; 2]) -> Vec<[u32; 2]> {
    let mut sizes: Vec<_> = monitor
        .into_iter()
        .flat_map(|monitor| &monitor.video_modes)
        .map(|mode| mode.physical_size.to_array())
        .collect();

    if sizes.is_empty() {
        sizes.push(current);
    }
    sizes.retain(supported_resolution);
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    sizes.dedup();
    sizes
}

fn resolution_label([width, height]: [u32; 2]) -> String {
    format!("{width}x{height}")
}

#[derive(Component)]
struct DropdownViewport(Entity);

fn scroll_list(
    scroll: Res<AccumulatedMouseScroll>,
    list: Single<(
        &DropdownViewport,
        &ComputedUiRenderTargetInfo,
        &RelativeCursorPosition,
    )>,
    mut positions: Query<&mut ScrollPosition>,
) {
    let (&DropdownViewport(viewport), target, cursor) = *list;

    if scroll.delta.y != 0.0
        && cursor.cursor_over()
        && let Ok(mut position) = positions.get_mut(viewport)
    {
        let amount = match scroll.unit {
            MouseScrollUnit::Line => target.logical_size().y * 100.0 / CANVAS_HEIGHT,
            MouseScrollUnit::Pixel => 1.0,
        };
        position.y -= scroll.delta.y * amount;
    }
}

fn spawn_list(
    commands: &mut Commands,
    panel: Entity,
    menu: &ReplantedMenu,
    fonts: &MenuFont,
    control: Control,
    selected: Control,
    entries: Vec<(Control, String)>,
) -> Entity {
    let (x, center_y, width) = dropdown_geometry(control);
    let width = (width - 10.0) * SCALE;
    let content_height = entries.len() as f32 * 64.0;
    let height = content_height.min(500.0);
    let scrollable = content_height > height;
    let list = commands
        .spawn((
            ChildOf(panel),
            GlobalZIndex(101),
            placed((x + 3.0) * SCALE, (center_y + 14.0) * SCALE, width, height),
            Control::CloseList,
            RelativeCursorPosition::default(),
            BackgroundColor(Color::srgb_u8(42, 44, 53)),
        ))
        .id();
    let viewport_width = if scrollable { width - 17.0 } else { width };
    let viewport = commands
        .spawn((
            ChildOf(list),
            Node {
                overflow: Overflow::scroll_y(),
                ..placed(0.0, 0.0, viewport_width, height)
            },
            ScrollPosition::default(),
        ))
        .with_children(|list| {
            for (index, (control, value)) in entries.into_iter().enumerate() {
                caption(
                    list,
                    menu,
                    fonts,
                    value,
                    14.0 * SCALE,
                    DROPDOWN_LABEL,
                    Node {
                        justify_content: JustifyContent::Start,
                        padding: UiRect::left(canvas_units(49.0)),
                        ..placed(0.0, index as f32 * 64.0, viewport_width - 8.0, 64.0)
                    },
                )
                .insert((
                    control,
                    RelativeCursorPosition::default(),
                    BackgroundColor::default(),
                ));

                if control == selected {
                    list.spawn((
                        placed(14.641, index as f32 * 64.0 + 17.0, 30.0, 30.0),
                        ImageNode::new(menu.options.item_check.clone()).with_color(MARK_TINT),
                        FocusPolicy::Pass,
                    ));
                }
            }
        })
        .id();
    commands.entity(list).insert(DropdownViewport(viewport));

    if scrollable {
        commands
            .spawn((
                ChildOf(list),
                placed(width - 24.0, 2.0, 20.0, height - 4.0),
                BackgroundColor(Color::srgb_u8(41, 44, 52)),
                Scrollbar::new(viewport, ControlOrientation::Vertical, 1.0),
            ))
            .with_child((
                ScrollbarThumb::default(),
                BackgroundColor(Color::srgb_u8(33, 33, 52)),
            ));
    }
    list
}

fn spawn_confirmation(
    commands: &mut Commands,
    overlay: Entity,
    menu: &ReplantedMenu,
    fonts: &MenuFont,
) -> Entity {
    commands
        .spawn((
            ChildOf(overlay),
            GlobalZIndex(102),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
            FocusPolicy::Block,
        ))
        .with_children(|cover| {
            cover
                .spawn(Node {
                    width: canvas_units(1500.0),
                    height: canvas_units(962.87),
                    ..default()
                })
                .with_children(|panel| {
                    spawn_dialog_art(panel, menu, 410.0);
                    caption(
                        panel,
                        menu,
                        fonts,
                        "你确定吗？",
                        118.0,
                        DIALOG_GOLD,
                        placed(200.0, 140.0, 1100.0, 100.0),
                    );
                    panel
                        .spawn(Node {
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..placed(200.0, 280.0, 1100.0, 282.87)
                        })
                        .with_child((
                            ConfirmCaption,
                            Text::default(),
                            TextLayout::no_wrap().with_justify(Justify::Center),
                            menu.dialog_font(fonts, 75.0),
                            TextColor(DIALOG_GOLD),
                        ));

                    for (control, label, x) in [
                        (Control::Confirm, "是", 140.0),
                        (Control::Cancel, "否", 785.0),
                    ] {
                        stone_button(
                            panel,
                            menu,
                            fonts,
                            control,
                            label,
                            placed(x, 731.87, 575.0, 140.0),
                        );
                    }
                });
        })
        .id()
}

fn refresh(
    time: Res<Time<Real>>,
    overlay: Single<Ref<OptionsOverlay>>,
    settings: Res<Settings>,
    menu: Res<ReplantedMenu>,
    target: Single<Ref<ComputedUiRenderTargetInfo>, With<OptionsPanel>>,
    mut handles: Query<(&SliderHandle, &mut Node, &mut ImageNode), Without<Control>>,
    mut face: Single<&mut ImageNode, (With<StoneFace>, Without<SliderHandle>, Without<Control>)>,
    mut checkmarks: Query<(&Toggle, &mut Visibility)>,
    mut controls: Query<
        (
            &Control,
            Option<&mut DialogButtonLook>,
            Option<&mut ImageNode>,
            Option<&mut BackgroundColor>,
        ),
        Without<SliderHandle>,
    >,
    mut labels: Query<(&DropdownLabel, &mut Text, &mut TextColor), Without<ConfirmCaption>>,
    confirmation: Option<Single<&mut Text, With<ConfirmCaption>>>,
) {
    if let Some(DisplayConfirmation { started, .. }) = &overlay.confirmation
        && let Some(mut text) = confirmation
    {
        let elapsed = time.elapsed() - *started;

        if text.is_added() || elapsed.as_secs() != elapsed.saturating_sub(time.delta()).as_secs() {
            let seconds = DISPLAY_TIMEOUT_SECS.saturating_sub(elapsed.as_secs());
            **text = Text::new(format!(
                "确定要保留这些更改吗？\n\n{seconds} 秒后恢复原设置。"
            ));
        }
    }

    if !overlay.is_changed() && !settings.is_changed() && !target.is_changed() {
        return;
    }
    let art = &menu.options;
    let pressed = control_look(&overlay, Control::Close) == DialogButtonLook::Pressed;
    let [normal, down] = &art.back;
    let sprite = if pressed { down } else { normal };

    if face.image != *sprite {
        face.image = sprite.clone();
    }
    for (toggle, mut checkmark) in &mut checkmarks {
        checkmark.set_if_neq(if toggle.enabled(settings.preferences) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (SliderHandle(control), mut node, mut image) in &mut handles {
        let volume = settings.preferences.slider(*control);
        let left = canvas_units(volume * SLIDER_TRAVEL * SCALE);

        if node.left != left {
            node.left = left;
        }
        let state = control_look(&overlay, *control);
        let [normal, down] = &art.handle;
        let sprite = if state == DialogButtonLook::Pressed {
            down
        } else {
            normal
        };
        let tint = highlight_tint(&state);

        if image.color != tint {
            image.color = tint;
        }

        if image.image != *sprite {
            image.image = sprite.clone();
        }
    }
    let mode = overlay
        .confirmation
        .as_ref()
        .map_or(settings.preferences.display.mode, |preview| {
            preview.next.mode
        });

    for (control, look, image, bg) in &mut controls {
        let state = control_look(&overlay, *control);

        if let Some(mut image) = image {
            let tint = if control.is_disabled(mode) {
                Color::srgba(1.0, 1.0, 1.0, 0.5)
            } else {
                highlight_tint(&state)
            };

            if image.color != tint {
                image.color = tint;
            }
            if matches!(control, Control::Check(_)) {
                let [normal, down, _] = &art.checkbox;
                let sprite = if state == DialogButtonLook::Pressed {
                    down
                } else {
                    normal
                };

                if image.image != *sprite {
                    image.image = sprite.clone();
                }
            }
        }
        if matches!(
            control,
            Control::ChooseMode(_) | Control::ChooseResolution(_)
        ) && let Some(mut bg) = bg
        {
            bg.set_if_neq(BackgroundColor(match state {
                DialogButtonLook::Highlighted => Color::srgb_u8(62, 65, 87),
                DialogButtonLook::Pressed => Color::srgb_u8(21, 22, 27),
                DialogButtonLook::Normal => Color::srgb_u8(35, 36, 53),
            }));
        }
        if let Some(mut look) = look {
            look.set_if_neq(state);
        }
    }
    for (DropdownLabel(control), mut text, mut color) in &mut labels {
        color.set_if_neq(TextColor(if control.is_disabled(mode) {
            DROPDOWN_LABEL.with_alpha(0.5)
        } else if overlay.hovered == Some(*control) {
            Color::WHITE
        } else {
            DROPDOWN_LABEL
        }));

        if *control == Control::Mode {
            if text.as_str() != mode.label() {
                mode.label().clone_into(&mut text);
            }
        } else if target.is_changed() {
            let size = target.physical_size().to_array();
            text.set_if_neq(Text::new(resolution_label(size)));
        }
    }
}

fn highlight_tint(state: &DialogButtonLook) -> Color {
    if *state == DialogButtonLook::Highlighted {
        Color::linear_rgb(1.6, 1.6, 1.6)
    } else {
        Color::WHITE
    }
}

fn control_look(overlay: &OptionsOverlay, control: Control) -> DialogButtonLook {
    let hovered = overlay.hovered == Some(control);

    if overlay.pressed == Some(control) && (hovered || !control.is_stone()) {
        DialogButtonLook::Pressed
    } else if hovered {
        DialogButtonLook::Highlighted
    } else {
        DialogButtonLook::Normal
    }
}
