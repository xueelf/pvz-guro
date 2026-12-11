#[cfg(any(not(windows), test))]
use bevy::clipboard::ClipboardRead;
use bevy::{
    clipboard::Clipboard,
    input_focus::{AutoFocus, FocusCause, InputFocus, tab_navigation::TabIndex},
    picking::Pickable,
    prelude::*,
    text::{
        ComputedTextBlock, EditableText, EmSize, FontCx, FontSize, FontStyle, LayoutCx,
        TextCursorStyle, TextEdit, TextLayoutInfo, TextViewport,
    },
    ui::{ComputedUiRenderTargetInfo, FocusPolicy, RelativeCursorPosition, UiTransform, Val2},
    ui_widgets::TextInput,
};

use crate::{
    Screen,
    menu::{CANVAS_HEIGHT, MenuFont, canvas_units},
    music::{UiSound, play_ui_sound},
    profiles::{PROFILE_LIMIT, ProfileError, Profiles, name_input},
    replanted_menu::{
        DIALOG_BUTTON_SIZE, DIALOG_GOLD, DialogButtonHit, DialogButtonLook, DialogSlices,
        ReplantedMenu, dialog_button_is_hit, spawn_dialog_art, spawn_dialog_button_art,
    },
};

#[derive(Component)]
pub(crate) struct PlayerName;

#[derive(Component)]
pub(crate) struct NameField {
    auto_size: bool,
    capitalize_next: bool,
    deferred: Vec<TextEdit>,
    ime_selection: Option<(String, usize, usize)>,
}

#[cfg(all(windows, not(test)))]
mod system_clipboard {
    use bevy::{
        clipboard::{ClipboardError, ClipboardRead},
        platform::sync::Mutex,
    };
    use std::sync::Arc;
    use windows::ApplicationModel::DataTransfer::{Clipboard, DataPackage};

    pub(super) fn copy(text: &str) -> windows::core::Result<()> {
        let data = DataPackage::new()?;
        data.SetText(&text.into())?;
        Clipboard::SetContent(&data)
    }

    pub(super) fn paste(used: usize) -> Option<ClipboardRead> {
        let read = Clipboard::GetContent().ok()?.GetTextAsync().ok()?;
        let result = Arc::new(Mutex::new(None));
        let pending = ClipboardRead::Pending(result.clone());
        read.when(move |value| {
            let text = value
                .ok()
                .and_then(|v| super::name_input(&v.to_string_lossy(), used));

            if let Ok(mut slot) = result.lock() {
                *slot = Some(text.ok_or(ClipboardError::ContentNotAvailable));
            }
        })
        .ok()?;
        Some(pending)
    }
}

impl NameField {
    fn apply_edits(
        &mut self,
        field: &mut EditableText,
        fonts: &mut FontCx,
        layout: &mut LayoutCx,
        clipboard: &mut Clipboard,
    ) {
        if field.pending_paste.is_some() {
            self.deferred.append(&mut field.pending_edits);
            return;
        }
        // 同一帧内连续编辑时，每次都要沿用上一次编辑后的选区。
        // Bevy 的 max_characters 按 Unicode 标量计数，输入法提交时还会把选区内的文字算进去。
        let mut driver = field.editor.driver(fonts, layout);
        let mut edits = std::mem::take(&mut self.deferred)
            .into_iter()
            .chain(field.pending_edits.drain(..));

        while let Some(mut edit) = edits.next() {
            let used = || {
                let selected = driver.editor.selected_text().unwrap_or_default();
                driver
                    .editor
                    .text()
                    .chars()
                    .map(char::len_utf16)
                    .sum::<usize>()
                    - selected.encode_utf16().count()
            };

            match &mut edit {
                TextEdit::Insert(text) => {
                    let Some(mut accepted) = name_input(text, used()) else {
                        continue;
                    };

                    if self.capitalize_next
                        && let Some(i) = accepted.find(|c: char| c.is_ascii_alphabetic())
                    {
                        accepted[i..=i].make_ascii_uppercase();
                        self.capitalize_next = false;
                    }
                    *text = accepted.into();
                }
                TextEdit::ImeSetCompose { value, .. }
                    if !value.is_empty() && !driver.editor.is_composing() =>
                {
                    // 输入法开始预编辑时，Parley 就会移除选中的文字。
                    let selection = driver.editor.raw_selection();
                    self.ime_selection = driver.editor.selected_text().map(|text| {
                        (
                            text.to_owned(),
                            selection.anchor().index(),
                            selection.focus().index(),
                        )
                    });
                }
                TextEdit::ImeCommit { value } => {
                    // editor.text() 不包含预编辑文本。拒绝提交时仍要清除预编辑状态，
                    // 同时保留原选区，避免用空字符串覆盖选中的文字。
                    if let Some(accepted) = name_input(value, used()) {
                        self.ime_selection = None;
                        *value = accepted.into();
                    } else {
                        edit = TextEdit::clear_ime_compose();
                    }
                }
                #[cfg(all(windows, not(test)))]
                TextEdit::Copy | TextEdit::Cut => {
                    if let Some(text) = driver.editor.selected_text()
                        && system_clipboard::copy(text).is_ok()
                        && edit == TextEdit::Cut
                    {
                        edit = TextEdit::Delete;
                    } else {
                        continue;
                    }
                }
                TextEdit::Paste => {
                    #[cfg(all(windows, not(test)))]
                    let read = system_clipboard::paste(used());
                    #[cfg(any(not(windows), test))]
                    let read = clipboard
                        .fetch_text()
                        .poll_result()
                        .and_then(Result::ok)
                        .and_then(|raw| name_input(&raw, used()))
                        .map(|text| ClipboardRead::Ready(Ok(text)));

                    if read.is_some() {
                        field.pending_paste = read;
                        self.deferred.extend(edits);
                        break;
                    }
                    continue;
                }
                _ => {}
            }
            if matches!(&edit, TextEdit::ImeSetCompose { value, .. } if value.is_empty())
                && let Some((text, anchor, focus)) = self.ime_selection.take()
                && driver.editor.is_composing()
            {
                // 取消输入或超出长度限制时，恢复原选区供下次编辑。
                driver.clear_compose();
                driver.insert_or_replace_selection(&text);
                driver.select_byte_range(anchor, focus);
            }
            edit.apply(
                &mut driver,
                &mut field.viewport,
                field.cursor_margin,
                clipboard,
                None,
                |_| true,
            );
        }
    }
}

#[derive(Component)]
pub(crate) struct RosterName;

#[derive(Component)]
pub(crate) struct NameHint;

#[derive(Event)]
pub(crate) struct OpenPlayers;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Roster,
    Create,
    Rename,
    Delete,
}

#[derive(Component)]
pub(crate) struct PlayerDialog {
    page: Page,
    selected: String,
    draft: String,
    error: Option<ProfileError>,
    pressed: Option<Entity>,
    hovered: Option<Entity>,
    submit_after_edit: bool,
}

impl PlayerDialog {
    // 玩家确认前，选中的名字只保存在当前弹窗里。
    fn confirm(&mut self, players: &mut Profiles) -> Result<Option<Page>, ProfileError> {
        match self.page {
            Page::Roster => {
                players.select(&self.selected)?;
                Ok(None)
            }
            Page::Create => {
                players.create(&self.draft)?;
                Ok(None)
            }
            Page::Rename => {
                self.selected = players.rename(&self.selected, &self.draft)?;
                Ok(Some(Page::Roster))
            }
            Page::Delete => {
                let previous =
                    players
                        .roster_names()
                        .array_windows()
                        .find_map(|&[previous, current]| {
                            (current == self.selected).then(|| previous.to_owned())
                        });
                players.delete(&self.selected)?;
                self.selected = previous.unwrap_or_default();
                Ok(Some(Page::Roster))
            }
        }
    }
}

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Choose(String),
    Create,
    Rename,
    Delete,
    Confirm,
    Cancel,
}

impl Action {
    fn is_roster_entry(&self) -> bool {
        matches!(self, Self::Choose(_) | Self::Create)
    }
}

pub(crate) fn update_sign(
    players: Res<Profiles>,
    mut labels: Query<
        (
            &mut Text,
            &mut TextFont,
            &ComputedTextBlock,
            &ChildOf,
            Has<PlayerName>,
        ),
        Or<(With<PlayerName>, With<RosterName>)>,
    >,
    bounds: Query<&ComputedNode>,
) {
    let name = players.active().unwrap_or_default();

    for (mut label, mut font, block, parent, sign) in &mut labels {
        if sign && label.as_str() != name {
            *label = Text::new(name);
            font.font_size = FontSize::Vh(69.8 / 21.6);
        } else if let Ok(rect) = bounds.get(parent.parent()) {
            fit_name_font(
                font,
                if sign { 69.8 } else { 72.0 },
                block.buffer().full_width(),
                rect.content_box().width(),
            );
        }
    }
}

// 按排版后的整行测量，计入备用字体的字形。两个宽度都用物理像素表示。
fn fit_name_font(mut font: Mut<TextFont>, max: f32, width: f32, available: f32) {
    let FontSize::Vh(size) = font.font_size else {
        return;
    };

    if available <= 0.0 || (available - width).abs() < 0.01 {
        return;
    }
    let fitted = if width > 0.0 {
        (size * available / width).clamp(18.0 / 21.6, max / 21.6)
    } else {
        max / 21.6
    };

    if (size - fitted).abs() > 0.000_01 {
        font.font_size = FontSize::Vh(fitted);
    }
}

pub(crate) fn open(
    _: On<OpenPlayers>,
    mut commands: Commands,
    players: Res<Profiles>,
    font: Res<MenuFont>,
    art: Res<ReplantedMenu>,
    existing: Query<(), With<PlayerDialog>>,
) {
    if !existing.is_empty() {
        return;
    }
    let active = players.active();
    let dialog = PlayerDialog {
        page: if active.is_some() {
            Page::Roster
        } else {
            Page::Create
        },
        selected: active.unwrap_or_default().to_owned(),
        draft: String::new(),
        error: None,
        pressed: None,
        hovered: None,
        submit_after_edit: false,
    };
    let mut root = commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::srgba_u8(0, 0, 0, 128)),
        Pickable::IGNORE,
        GlobalZIndex(3),
        FocusPolicy::Block,
        DespawnOnExit(Screen::Menu),
    ));
    root.with_children(|root| render(root, &dialog, &players, &font, &art));
    root.insert(dialog);
}

const SELECTED: Color = Color::srgb_u8(20, 180, 15);
const ROSTER_TEXT: Color = Color::srgb_u8(235, 225, 180);
const INPUT_TEXT: Color = Color::srgb_u8(240, 240, 255);
const CARET_WIDTH_PER_HEIGHT: f32 = 2.0 / 600.0;

fn dialog_label(
    parent: &mut ChildSpawnerCommands,
    font: &MenuFont,
    art: &ReplantedMenu,
    text: &str,
    size: f32,
    node: Node,
) {
    parent
        .spawn((
            Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..node
            },
            Pickable::IGNORE,
        ))
        .with_child((
            Text::new(text),
            art.dialog_font(font, size),
            TextLayout::default().with_justify(Justify::Center),
            TextColor(DIALOG_GOLD),
            FocusPolicy::Pass,
            Pickable::IGNORE,
        ));
}

struct FooterRow {
    cell_width: f32,
    gap: f32,
    bottom: f32,
    offset_x: f32,
}

impl FooterRow {
    fn centered(cell_width: f32, bottom: f32) -> Self {
        Self {
            cell_width,
            gap: 70.0,
            bottom,
            offset_x: 0.0,
        }
    }

    fn spawn(
        self,
        panel: &mut ChildSpawnerCommands,
        font: &MenuFont,
        art: &ReplantedMenu,
        buttons: &[(Action, &str)],
    ) {
        let count = buttons.len() as f32;
        panel
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(50),
                    margin: UiRect::left(canvas_units(self.offset_x)),
                    bottom: canvas_units(self.bottom),
                    width: canvas_units(self.cell_width * count + self.gap * (count - 1.0)),
                    max_width: percent(96),
                    height: canvas_units(140.0),
                    column_gap: canvas_units(self.gap),
                    ..default()
                },
                UiTransform::from_translation(Val2::new(percent(-50), px(0))),
                Pickable::IGNORE,
            ))
            .with_children(|row| {
                for (action, caption) in buttons {
                    let mut button = row.spawn((
                        Node {
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            height: percent(100),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        RelativeCursorPosition::default(),
                        FocusPolicy::Block,
                        action.clone(),
                    ));
                    spawn_dialog_button_art(
                        &mut button,
                        art,
                        art.dialog_font(font, DIALOG_BUTTON_SIZE),
                        caption,
                    );
                }
            });
    }
}

fn render(
    root: &mut ChildSpawnerCommands,
    dialog: &PlayerDialog,
    players: &Profiles,
    font: &MenuFont,
    art: &ReplantedMenu,
) {
    match (dialog.page, &dialog.error) {
        (Page::Delete, _) | (_, Some(_)) => notice(root, dialog, font, art),
        (Page::Roster, None) => roster(root, players, &dialog.selected, font, art),
        (Page::Create | Page::Rename, None) => name_form(root, dialog, players, font, art),
    }
}

fn roster(
    root: &mut ChildSpawnerCommands,
    players: &Profiles,
    selected: &str,
    font: &MenuFont,
    art: &ReplantedMenu,
) {
    root.spawn(Node {
        width: canvas_units(3840.0),
        max_width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    })
    .with_children(|main| {
        roster_contents(main, players, selected, font, art);

        for (bottom, buttons) in [
            (
                512.0,
                [(Action::Rename, "重命名"), (Action::Delete, "删除")],
            ),
            (346.0, [(Action::Confirm, "确定"), (Action::Cancel, "取消")]),
        ] {
            FooterRow {
                cell_width: 917.0,
                gap: 36.0,
                bottom,
                offset_x: -4.0,
            }
            .spawn(main, font, art, &buttons);
        }
    });
}

fn roster_contents(
    main: &mut ChildSpawnerCommands,
    players: &Profiles,
    selected: &str,
    font: &MenuFont,
    art: &ReplantedMenu,
) {
    main.spawn(Node {
        width: canvas_units(2187.0),
        height: canvas_units(1604.0),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|panel| {
        panel
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    left: canvas_units(3.0),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|frame| spawn_dialog_art(frame, art, 545.0));
        dialog_label(
            panel,
            font,
            art,
            "你是谁？",
            118.0,
            Node {
                width: canvas_units(1200.0),
                height: canvas_units(150.0),
                position_type: PositionType::Absolute,
                left: canvas_units(493.5),
                top: canvas_units(112.0),
                ..default()
            },
        );
        panel
            .spawn(Node {
                width: canvas_units(1650.0),
                height: canvas_units(800.0),
                position_type: PositionType::Absolute,
                left: canvas_units(268.5),
                top: canvas_units(301.0),
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|list| {
                list.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        height: percent(100),
                        ..default()
                    },
                    art.roster_inset(),
                    DialogSlices,
                    Pickable::IGNORE,
                ));

                for name in players.roster_names() {
                    roster_entry(
                        list,
                        font,
                        art,
                        name,
                        Action::Choose(name.into()),
                        selected == name,
                    );
                }
                if players.names().len() < PROFILE_LIMIT {
                    // 半角括号不能用于玩家名，创建入口始终能和玩家区分。
                    roster_entry(list, font, art, "(创建新用户)", Action::Create, false);
                }
            });
    });
}

fn roster_color(selected: bool) -> BackgroundColor {
    BackgroundColor(if selected { SELECTED } else { Color::NONE })
}

fn roster_entry(
    list: &mut ChildSpawnerCommands,
    font: &MenuFont,
    art: &ReplantedMenu,
    caption: &str,
    action: Action,
    selected: bool,
) {
    list.spawn((
        Node {
            height: canvas_units(90.0),
            overflow: Overflow::clip_x(),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        roster_color(selected),
        action,
        RelativeCursorPosition::default(),
        FocusPolicy::Block,
    ))
    .with_child((
        RosterName,
        Text::new(caption),
        art.name_input_font(font, 72.0),
        TextLayout::no_wrap(),
        TextColor(ROSTER_TEXT),
        FocusPolicy::Pass,
        Pickable::IGNORE,
    ));
}

fn notice(
    root: &mut ChildSpawnerCommands,
    dialog: &PlayerDialog,
    font: &MenuFont,
    art: &ReplantedMenu,
) {
    let deleting = dialog.error.is_none();
    let (heading_height, body_height) = if deleting {
        (100.0, 235.0)
    } else {
        (111.26, 141.44)
    };
    let (title, message) = match &dialog.error {
        None => (
            "你确定吗？",
            format!("“{}”将从用户名录中被永久删除。", dialog.selected),
        ),
        Some(ProfileError::EmptyName) => (
            "输入你的名称",
            "请输入用户名称，创建一个新的用户档案，用以储存高分数据和游戏进程。".to_owned(),
        ),
        Some(ProfileError::DuplicateName) => (
            "此用户名已存在",
            "你输入的用户名已被使用，请输入一个新的用户名。".to_owned(),
        ),
        Some(ProfileError::Io(err)) if err.kind() == std::io::ErrorKind::StorageFull => (
            "保存失败",
            "空间不足，无法进行此操作。请释放空间并重试。".to_owned(),
        ),
        Some(error) => ("玩家档案", error.to_string()),
    };
    root.spawn(Node {
        width: canvas_units(1500.0),
        max_width: percent(94),
        flex_direction: FlexDirection::Column,
        padding: UiRect {
            top: canvas_units(140.0),
            right: canvas_units(200.0),
            bottom: canvas_units(400.0),
            left: canvas_units(200.0),
        },
        row_gap: canvas_units(40.0),
        ..default()
    })
    .with_children(|panel| {
        spawn_dialog_art(panel, art, 410.0);
        dialog_label(
            panel,
            font,
            art,
            title,
            if deleting { 106.05 } else { 118.0 },
            Node {
                min_height: canvas_units(heading_height),
                ..default()
            },
        );
        dialog_label(
            panel,
            font,
            art,
            &message,
            75.0,
            Node {
                min_height: canvas_units(body_height),
                ..default()
            },
        );

        if deleting {
            FooterRow::centered(575.0, 95.0).spawn(
                panel,
                font,
                art,
                &[(Action::Confirm, "是"), (Action::Cancel, "否")],
            );
        } else {
            FooterRow::centered(1000.0, 98.0).spawn(panel, font, art, &[(Action::Confirm, "确定")]);
        }
    });
}

fn name_form(
    root: &mut ChildSpawnerCommands,
    dialog: &PlayerDialog,
    players: &Profiles,
    font: &MenuFont,
    art: &ReplantedMenu,
) {
    let rename = dialog.page == Page::Rename;
    let can_cancel = players.active().is_some();
    root.spawn((
        Node {
            width: canvas_units(1824.0),
            max_width: percent(94),
            height: canvas_units(924.72),
            margin: UiRect {
                top: canvas_units(if rename { 0.0 } else { 22.0 }),
                ..default()
            },
            flex_direction: FlexDirection::Column,
            padding: UiRect {
                left: canvas_units(200.0),
                right: canvas_units(200.0),
                top: canvas_units(140.0),
                ..default()
            },
            row_gap: canvas_units(40.0),
            align_items: AlignItems::Stretch,
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(|form| {
        spawn_dialog_art(form, art, 410.0);

        for (caption, height, size) in [
            (
                if rename {
                    "重命名用户"
                } else {
                    "新用户"
                },
                100.0,
                if rename { 106.05 } else { 118.0 },
            ),
            ("请输入你的名称：", 70.72, 75.0),
        ] {
            dialog_label(
                form,
                font,
                art,
                caption,
                size,
                Node {
                    height: canvas_units(height),
                    ..default()
                },
            );
        }
        spawn_name_input(form, font, art, &dialog.draft, rename);
        let buttons: &[_] = if can_cancel {
            &[(Action::Confirm, "确定"), (Action::Cancel, "取消")]
        } else {
            &[(Action::Confirm, "确定")]
        };
        FooterRow::centered(735.0, if rename { 97.0 } else { 95.0 })
            .spawn(form, font, art, buttons);
    });
}

fn spawn_name_input(
    form: &mut ChildSpawnerCommands,
    font: &MenuFont,
    art: &ReplantedMenu,
    draft: &str,
    rename: bool,
) {
    const FONT_SIZE: f32 = 80.0;
    let mut editor = EditableText {
        cursor_width: CARET_WIDTH_PER_HEIGHT * CANVAS_HEIGHT / FONT_SIZE,
        // 以 100 Hz 更新，每 15 次切换一次光标的显示状态。
        cursor_blink_period: std::time::Duration::from_millis(300),
        ..EditableText::new(draft)
    };

    if !draft.is_empty() {
        editor.queue_edit(TextEdit::SelectAll);
    }
    let (inset_y, center_offset) = if rename { (20.0, 0.0) } else { (24.42, 1.10) };
    let padding = UiRect {
        top: canvas_units(inset_y - center_offset),
        bottom: canvas_units(inset_y + center_offset),
        ..UiRect::horizontal(canvas_units(40.0))
    };
    form.spawn((
        Node {
            height: canvas_units(134.0),
            align_items: AlignItems::Center,
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(|field| {
        field.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: canvas_units(-13.0),
                right: canvas_units(-13.0),
                top: canvas_units(-13.0),
                bottom: canvas_units(-13.0),
                ..default()
            },
            art.name_input_frame(),
            DialogSlices,
            FocusPolicy::Pass,
            Pickable::IGNORE,
        ));
        field.spawn((
            Node {
                width: percent(100),
                height: percent(100),
                padding,
                overflow: Overflow::clip(),
                ..default()
            },
            TextInput,
            NameField {
                auto_size: !rename,
                capitalize_next: !rename && !draft.bytes().any(|b| b.is_ascii_alphabetic()),
                deferred: Vec::new(),
                ime_selection: None,
            },
            editor,
            TextCursorStyle {
                color: Color::WHITE,
                selection_color: Color::WHITE,
                selected_text_color: Some(Color::BLACK),
                unfocused_selection_color: Color::NONE,
                ..default()
            },
            AutoFocus,
            TabIndex(0),
            RelativeCursorPosition::default(),
            art.name_input_font(font, FONT_SIZE),
            TextColor(INPUT_TEXT),
            TextLayout::no_wrap(),
            FocusPolicy::Block,
        ));
        field.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: padding.left,
                right: padding.right,
                top: padding.top,
                bottom: padding.bottom,
                ..default()
            },
            Text::new(if rename {
                "输入文本……"
            } else {
                "输入你的名称"
            }),
            TextLayout::no_wrap(),
            TextFont {
                style: FontStyle::Italic,
                ..art.name_input_font(font, if rename { FONT_SIZE } else { 76.85 })
            },
            TextColor(Color::NONE),
            FocusPolicy::Pass,
            Pickable::IGNORE,
            NameHint,
        ));
    });
}

pub(crate) fn update_name_input(
    field: Single<&EditableText, With<NameField>>,
    mut hint: Single<&mut TextColor, With<NameHint>>,
) {
    // 文字可能在可见性传递后才更新，直接改颜色让提示语在本帧显隐。
    hint.set_if_neq(TextColor(if field.value() == "" && !field.is_composing() {
        Color::srgba_u8(255, 255, 255, 5)
    } else {
        Color::NONE
    }));
}

fn align_caret(caret: &mut Rect, viewport: TextViewport, screen_height: f32) {
    // 按屏幕高度计算光标宽度，避免长名字缩小字号时光标跟着变细。
    let width = (CARET_WIDTH_PER_HEIGHT * screen_height).round().max(1.0);
    let x = (caret.min.x - viewport.offset.x)
        .round()
        .clamp(0.0, (viewport.size.x - width).max(0.0));
    caret.min.x = viewport.offset.x + x;
    caret.max.x = caret.min.x + width;
}

pub(crate) fn align_name_baseline(
    field: Single<(
        &mut EditableText,
        &EmSize,
        &ComputedUiRenderTargetInfo,
        &mut TextLayoutInfo,
        &NameField,
        &mut TextFont,
    )>,
) {
    let (mut field, &EmSize(em), target, mut info, name, font) = field.into_inner();

    if let Some((true, caret)) = &mut info.cursor {
        align_caret(caret, field.viewport, target.physical_size().y as f32);
    }
    let Some(layout) = field.editor().try_layout() else {
        return;
    };

    if name.auto_size {
        fit_name_font(font, 80.0, layout.full_width(), field.viewport.size.x);
    }
    let Some(line) = layout.lines().next() else {
        return;
    };
    // 单行文字对齐 BrianneTod 居中排版时的基线，输入法组字期间也保持不动。
    const BASELINE_FROM_CENTER_EM: f32 = (67.895_51 - 15.893_555) / (2.0 * 75.0);
    let em_pixels = em * target.scale_factor();
    let baseline = (field.viewport.size.y * 0.5 + em_pixels * BASELINE_FROM_CENTER_EM).round();
    let offset = line.metrics().baseline - baseline;

    if field.viewport.offset.y != offset {
        field.viewport.offset.y = offset;
    }
}

pub(crate) fn handle(
    mut commands: Commands,
    dialog: Single<(Entity, &mut PlayerDialog)>,
    mut players: ResMut<Profiles>,
    font: Res<MenuFont>,
    art: Res<ReplantedMenu>,
    mut buttons: Query<(
        Entity,
        &Action,
        &RelativeCursorPosition,
        &mut BackgroundColor,
        Option<&mut DialogButtonLook>,
        Option<&Children>,
    )>,
    stones: Query<&RelativeCursorPosition, With<DialogButtonHit>>,
    mut roster_labels: Query<&mut TextColor>,
    mut input: Query<(
        Entity,
        &mut EditableText,
        &RelativeCursorPosition,
        &mut NameField,
    )>,
    mut focus: ResMut<InputFocus>,
    editing: Option<(ResMut<FontCx>, ResMut<LayoutCx>, ResMut<Clipboard>)>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut clicks: MessageReader<PointerClick>,
    mut sfx: Option<MessageWriter<UiSound>>,
) {
    let (root, mut dialog) = dialog.into_inner();
    let mut target = None;

    for (entity, action, cursor, _, look, children) in &mut buttons {
        let hovered = dialog_button_is_hit(cursor, children, &stones);

        if let Some(mut look) = look {
            look.set_if_neq(if hovered {
                if mouse.just_pressed(MouseButton::Left)
                    || (dialog.pressed == Some(entity) && mouse.pressed(MouseButton::Left))
                {
                    DialogButtonLook::Pressed
                } else {
                    DialogButtonLook::Highlighted
                }
            } else {
                DialogButtonLook::Normal
            });
        } else if let Some(label) = children.and_then(|children| children.iter().next())
            && let Ok(mut color) = roster_labels.get_mut(label)
        {
            color.set_if_neq(TextColor(if hovered { Color::WHITE } else { ROSTER_TEXT }));
        }
        if hovered {
            target = Some((entity, action));
        }
    }
    let hovered = target.map(|(entity, _)| entity);

    if dialog.hovered != hovered {
        dialog.hovered = hovered;

        if target.is_some_and(|(_, action)| !action.is_roster_entry()) {
            play_ui_sound(&mut sfx, UiSound::UiHover);
        }
    }
    if mouse.just_pressed(MouseButton::Left) {
        dialog.pressed = hovered;

        if let Some((_, action)) = target {
            play_ui_sound(
                &mut sfx,
                if action.is_roster_entry() {
                    UiSound::PlainClick
                } else {
                    UiSound::UiClick
                },
            );
        }
    } else if dialog.pressed.is_some() && crate::menu::left_button_idle(&mouse) {
        dialog.pressed = None;
    }
    let double_click = clicks.read().any(|click| {
        click.button == PointerButton::Primary && click.count == 2 && Some(click.entity) == hovered
    });
    let click = if mouse.just_released(MouseButton::Left) {
        let pressed = dialog.pressed.take();
        target
            .filter(|(entity, _)| Some(*entity) == pressed)
            .map(|(_, action)| action.clone())
    } else {
        None
    };
    let mut field = input.single_mut().ok();
    let mut composing = false;

    if let Some((entity, field, hit, name)) = field.as_mut() {
        if hit.cursor_over() && mouse.just_pressed(MouseButton::Left) {
            if dialog.page == Page::Create {
                play_ui_sound(&mut sfx, UiSound::PlainClick);
            }
            if focus.get() != Some(*entity) {
                focus.set(*entity, FocusCause::Pressed);
            }
        }
        composing = field.is_composing()
            || field.pending_edits.iter().any(|edit| {
                matches!(
                    edit,
                    TextEdit::ImeCommit { .. } | TextEdit::ImeSetCompose { .. }
                )
            });

        if (!field.pending_edits.is_empty() || !name.deferred.is_empty())
            && let Some((mut fonts, mut layout, mut clipboard)) = editing
        {
            name.apply_edits(field, &mut fonts, &mut layout, &mut clipboard);
        }
    }
    let submit_after_edit = dialog.submit_after_edit;

    if submit_after_edit {
        dialog.submit_after_edit = false;
    }
    let deleting = dialog.page == Page::Delete && dialog.error.is_none();
    // 删除不可撤销，取消键和确认点击同帧出现时优先取消。
    let action = if !composing
        && (keys.just_pressed(KeyCode::Escape) || (deleting && keys.just_pressed(KeyCode::KeyN)))
    {
        Some(Action::Cancel)
    } else if click.is_some() || composing {
        click
    } else if submit_after_edit {
        Some(Action::Confirm)
    } else if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
        || (deleting && keys.any_just_pressed([KeyCode::KeyY, KeyCode::Space]))
    {
        play_ui_sound(&mut sfx, UiSound::UiClick);
        Some(Action::Confirm)
    } else {
        None
    };
    let Some(action) = action else { return };

    if action == Action::Confirm
        && let Some((_, field, _, name)) = &field
    {
        // Bevy 在 PostUpdate 阶段处理待完成的剪贴板读取。
        if field
            .pending_edits
            .iter()
            .chain(&name.deferred)
            .any(TextEdit::is_destructive)
            || field.pending_paste.is_some()
        {
            dialog.submit_after_edit = true;
            return;
        }
        if field.is_composing() {
            return;
        }
        dialog.draft = field.value().to_string();
    }
    let input_entity = field.map(|(entity, ..)| entity);

    if let Some(entity) = input_entity {
        if action == Action::Cancel && players.active().is_none() {
            focus.set(entity, FocusCause::Auto);
            return;
        }
        if focus.get() == Some(entity) {
            focus.clear();
        }
    }
    if dialog.error.take().is_none() {
        let next = match action {
            Action::Choose(name) => {
                if name != dialog.selected {
                    dialog.selected = name;

                    for (_, action, _, mut color, ..) in &mut buttons {
                        if let Action::Choose(row) = action {
                            color.set_if_neq(roster_color(row == &dialog.selected));
                        }
                    }
                    return;
                }
                if !double_click {
                    return;
                }
                dialog.confirm(&mut players)
            }
            Action::Rename => {
                dialog.draft = dialog.selected.clone();
                Ok(Some(Page::Rename))
            }
            Action::Create => Ok(Some(Page::Create)),
            Action::Delete => Ok(Some(Page::Delete)),
            Action::Cancel if dialog.page == Page::Roster => Ok(None),
            Action::Cancel => Ok(Some(Page::Roster)),
            Action::Confirm => dialog.confirm(&mut players),
        };

        match next {
            Ok(None) => {
                commands.entity(root).despawn();
                return;
            }
            Ok(Some(page)) => dialog.page = page,
            Err(ProfileError::EmptyName) if dialog.page == Page::Rename => {
                if let Some(entity) = input_entity {
                    focus.set(entity, FocusCause::Auto);
                }
                return;
            }
            Err(error) => {
                dialog.error = Some(error);
            }
        }
        if dialog.page == Page::Roster {
            dialog.draft.clear();

            if let Some(active) = players.active() {
                if dialog.selected.is_empty() {
                    dialog.selected = active.to_owned();
                }
            } else {
                dialog.page = Page::Create;
            }
        }
    }
    dialog.hovered = None;
    dialog.pressed = None;
    commands
        .entity(root)
        .despawn_related::<Children>()
        .with_children(|r| render(r, &dialog, &players, &font, &art));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn open_menu(players: Profiles) -> World {
        let mut world = World::new();
        init_menu(&mut world, players);
        world
    }

    fn init_menu(world: &mut World, players: Profiles) {
        world.insert_resource(players);
        world.insert_resource(MenuFont::default());
        world.init_resource::<ReplantedMenu>();
        let mut fonts = FontCx::default();
        let font = Font::from_bytes(bevy::text::DEFAULT_FONT_DATA.to_vec());
        fonts.collection.register_fonts(font.data, None);
        fonts.set_sans_serif_family("Fira Mono").unwrap();
        world.insert_resource(fonts);
        world.init_resource::<LayoutCx>();
        world.init_resource::<Clipboard>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Messages<PointerClick>>();
        world.init_resource::<InputFocus>();
        world.add_observer(open);
        world.trigger(OpenPlayers);
        world.flush();
    }

    fn tick(world: &mut World) {
        world.run_system_once(handle).unwrap();
        world.run_system_once(bevy::text::apply_text_edits).unwrap();
        world.resource_mut::<ButtonInput<MouseButton>>().clear();
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
    }

    fn press(world: &mut World, action: Action) {
        let button = world
            .query::<(Entity, &Action)>()
            .iter(world)
            .find_map(|(e, a)| (*a == action).then_some(e))
            .expect("button must be visible");
        let entity = if action.is_roster_entry() {
            button
        } else {
            world
                .query_filtered::<(Entity, &ChildOf), With<DialogButtonHit>>()
                .iter(world)
                .find_map(|(e, parent)| (parent.parent() == button).then_some(e))
                .expect("dialog button must have a stone hit area")
        };

        for (e, mut hit) in world
            .query::<(Entity, &mut RelativeCursorPosition)>()
            .iter_mut(world)
        {
            hit.cursor_over = e == entity;
        }
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        tick(world);
    }

    fn click(world: &mut World, action: Action) {
        press(world, action);
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        tick(world);
    }

    fn page(world: &mut World) -> Page {
        world.query::<&PlayerDialog>().single(world).unwrap().page
    }

    #[test]
    fn idle_dialog_stays_unchanged() {
        let mut world = open_menu(Profiles::memory());
        tick(&mut world);
        world.clear_trackers();
        tick(&mut world);
        assert!(
            world
                .query_filtered::<Entity, Changed<PlayerDialog>>()
                .iter(&world)
                .next()
                .is_none()
        );
    }

    #[test]
    fn name_font_fits_text() {
        let mut world = open_menu(Profiles::memory());
        let label = focused_field(&world);
        let mut check = |width, expected: f32| {
            fit_name_font(
                world.get_mut::<TextFont>(label).unwrap(),
                80.0,
                width,
                1344.0,
            );
            let FontSize::Vh(size) = world.get::<TextFont>(label).unwrap().font_size else {
                panic!("name sizes use the reference canvas");
            };
            assert!((size * 21.6 - expected).abs() < 0.001);
        };
        check(832.0, 80.0);
        check(1920.0, 56.0);
        check(1344.0, 56.0);
        check(112.0, 80.0);
        check(8000.0, 18.0);
        check(0.0, 80.0);
    }

    #[test]
    fn save_failure_keeps_draft() {
        let mut world = open_menu(Profiles::memory());
        let root = world
            .query_filtered::<Entity, With<PlayerDialog>>()
            .single(&world)
            .unwrap();
        let mut dialog = world.entity_mut(root).take::<PlayerDialog>().unwrap();
        dialog.draft = "戴夫".into();
        dialog.error = Some(ProfileError::Io(std::io::ErrorKind::StorageFull.into()));
        world
            .commands()
            .entity(root)
            .despawn_related::<Children>()
            .with_children(|parent| {
                notice(
                    parent,
                    &dialog,
                    &MenuFont::default(),
                    &ReplantedMenu::default(),
                )
            })
            .insert(dialog);
        world.flush();
        assert!(
            world
                .query::<&Text>()
                .iter(&world)
                .any(|text| text.as_str() == "保存失败")
        );
        assert_eq!(
            world.query::<&Action>().single(&world).unwrap(),
            &Action::Confirm
        );
        click(&mut world, Action::Confirm);
        let name = world.get::<EditableText>(focused_field(&world)).unwrap();
        assert!(name.value() == "戴夫");
        assert!(world.resource::<Profiles>().active().is_none());
    }

    #[test]
    fn caret_snaps_to_pixels() {
        for height in [600_f32, 720., 1080., 2160.] {
            let scale = height / 2160.;
            let width = 2.0 * height / 600.0;
            let viewport = TextViewport {
                offset: Vec2::new(24.375, 0.0),
                size: Vec2::new(1344.0, 85.16) * scale,
            };

            for (x, expected) in [
                (0., 0.),
                (31.7, 32.),
                (viewport.size.x, viewport.size.x - width.round()),
            ] {
                let start = viewport.offset.x + x;
                let mut caret = Rect::new(start, 0.0, start + 1.0, viewport.size.y);
                align_caret(&mut caret, viewport, height);
                assert_eq!(caret.min.x - viewport.offset.x, expected);
                assert_eq!(caret.width(), width.round());
            }
        }
    }

    #[test]
    fn row_click_keeps_hover() {
        let mut players = Profiles::memory();
        players.create("Dave").unwrap();
        players.create("Sunflower").unwrap();
        let mut world = open_menu(players);
        world.init_resource::<Messages<UiSound>>();
        let mut labels = world.query_filtered::<(Entity, &Text, &ChildOf), With<RosterName>>();
        let mut find_row = |name: &str| {
            labels
                .iter(&world)
                .find_map(|(label, text, parent)| {
                    (text.as_str() == name).then_some((parent.parent(), label))
                })
                .unwrap()
        };
        let (row, label) = find_row("Dave");
        let (previous_row, previous) = find_row("Sunflower");
        let normal = *world.get::<TextColor>(label).unwrap();
        click(&mut world, Action::Choose("Dave".into()));
        assert_eq!(
            world.get::<BackgroundColor>(previous_row),
            Some(&BackgroundColor(Color::NONE))
        );
        assert_eq!(world.resource::<Profiles>().active(), Some("Sunflower"));
        assert_eq!(
            world.get::<BackgroundColor>(row),
            Some(&BackgroundColor(SELECTED))
        );
        assert_eq!(
            world.get::<TextColor>(label),
            Some(&TextColor(Color::WHITE))
        );
        world
            .get_mut::<RelativeCursorPosition>(row)
            .unwrap()
            .cursor_over = false;
        tick(&mut world);
        assert_eq!(world.get::<TextColor>(label), Some(&TextColor(ROSTER_TEXT)));
        assert_eq!(world.get::<TextColor>(previous), Some(&normal));
        let sounds = world
            .resource_mut::<Messages<UiSound>>()
            .drain()
            .collect::<Vec<_>>();
        assert_eq!(sounds, [UiSound::PlainClick]);
        click(&mut world, Action::Confirm);
        assert_eq!(world.resource::<Profiles>().active(), Some("Dave"));
        assert!(world.query::<&PlayerDialog>().iter(&world).next().is_none());
    }

    #[test]
    fn double_click_switches_player() {
        use bevy::{
            camera::NormalizedRenderTarget,
            picking::{
                backend::HitData,
                pointer::{Location, PointerId},
            },
        };
        let mut players = Profiles::memory();
        players.create("戴夫").unwrap();
        players.create("豌豆射手").unwrap();
        let mut world = open_menu(players);
        let choose = Action::Choose("戴夫".into());
        click(&mut world, choose.clone());
        click(&mut world, Action::Cancel);
        assert_eq!(world.resource::<Profiles>().active(), Some("豌豆射手"));

        world.trigger(OpenPlayers);
        world.flush();
        click(&mut world, choose.clone());
        let row = world
            .query::<(Entity, &Action)>()
            .iter(&world)
            .find_map(|(e, a)| (*a == choose).then_some(e))
            .unwrap();
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        tick(&mut world);
        world.write_message(PointerClick {
            entity: row,
            pointer: Pointer::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::None {
                        width: 1280,
                        height: 720,
                    },
                    position: Vec2::ZERO,
                },
            ),
            button: PointerButton::Primary,
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            duration: default(),
            count: 2,
        });
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        tick(&mut world);
        assert!(world.query::<&PlayerDialog>().iter(&world).next().is_none());
        assert_eq!(world.resource::<Profiles>().active(), Some("戴夫"));
    }

    #[test]
    fn edits_target_selected_player() {
        let mut players = Profiles::memory();

        for name in ["Sunflower", "Dave", "豌豆射手"] {
            players.create(name).unwrap();
        }
        let mut world = open_menu(players);
        click(&mut world, Action::Choose("Sunflower".into()));
        click(&mut world, Action::Rename);
        let field = focused_field(&world);
        let mut name = world.get_mut::<EditableText>(field).unwrap();
        assert!(name.value() == "Sunflower");
        *name = EditableText::new("  Twin   Sunflower ");
        click(&mut world, Action::Confirm);
        assert_eq!(
            world.resource::<Profiles>().roster_names(),
            ["豌豆射手", "Dave", "Twin Sunflower"]
        );
        click(&mut world, Action::Delete);
        assert!(
            world
                .query::<&Text>()
                .iter(&world)
                .any(|t| t.contains("“Twin Sunflower”"))
        );
        press_key(&mut world, KeyCode::KeyY);
        assert_eq!(
            world.resource::<Profiles>().roster_names(),
            ["豌豆射手", "Dave"]
        );
        assert_eq!(
            world
                .query::<&PlayerDialog>()
                .single(&world)
                .unwrap()
                .selected,
            "Dave"
        );
    }

    #[test]
    fn reset_cancels_press() {
        let mut players = Profiles::memory();
        players.create("戴夫").unwrap();
        let mut world = open_menu(players);
        press(&mut world, Action::Delete);
        let mut dialogs = world.query::<&PlayerDialog>();
        assert!(dialogs.single(&world).unwrap().pressed.is_some());
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset(MouseButton::Left);
        tick(&mut world);
        assert!(dialogs.single(&world).unwrap().pressed.is_none());
        assert_eq!(page(&mut world), Page::Roster);
    }

    #[test]
    fn cancel_wins_over_delete_click() {
        for key in [KeyCode::Escape, KeyCode::KeyN] {
            let mut players = Profiles::memory();
            players.create("戴夫").unwrap();
            let mut world = open_menu(players);
            click(&mut world, Action::Delete);
            press(&mut world, Action::Confirm);
            world
                .resource_mut::<ButtonInput<MouseButton>>()
                .release(MouseButton::Left);
            press_key(&mut world, key);
            assert_eq!(world.resource::<Profiles>().active(), Some("戴夫"));
            assert_eq!(page(&mut world), Page::Roster);
        }
    }

    #[test]
    fn creation_row_is_distinct() {
        let mut players = Profiles::memory();
        players.create("（创建新用户）").unwrap();
        let mut world = open_menu(players);
        let mut rows = world.query_filtered::<&Text, With<RosterName>>();
        assert_eq!(
            rows.iter(&world)
                .filter(|t| t.as_str() == "（创建新用户）")
                .count(),
            1
        );
    }

    #[test]
    fn last_deletion_opens_creation() {
        let mut players = Profiles::memory();
        players.create("戴夫").unwrap();
        let mut world = open_menu(players);
        click(&mut world, Action::Delete);
        assert_eq!(page(&mut world), Page::Delete);
        click(&mut world, Action::Cancel);
        assert_eq!(page(&mut world), Page::Roster);
        assert_eq!(world.resource::<Profiles>().active(), Some("戴夫"));

        click(&mut world, Action::Delete);
        click(&mut world, Action::Confirm);
        assert_eq!(world.resource::<Profiles>().names().len(), 0);
        assert_eq!(page(&mut world), Page::Create);
        assert!(
            !world
                .query::<&Action>()
                .iter(&world)
                .any(|a| *a == Action::Cancel)
        );
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        tick(&mut world);
        assert_eq!(page(&mut world), Page::Create);
    }

    fn focused_field(world: &World) -> Entity {
        let field = world.resource::<InputFocus>().get().unwrap();
        assert!(world.get::<NameField>(field).is_some());
        field
    }

    fn press_key(world: &mut World, key: KeyCode) {
        world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        tick(world);
    }

    #[test]
    fn first_name_accepts_enter() {
        let mut world = open_menu(Profiles::memory());
        let field = focused_field(&world);
        assert!(world.get::<NameField>(field).unwrap().auto_size);
        *world.get_mut::<EditableText>(field).unwrap() = EditableText::new("戴夫");
        press_key(&mut world, KeyCode::Enter);
        assert!(world.query::<&PlayerDialog>().iter(&world).next().is_none());
        assert!(world.resource::<InputFocus>().get().is_none());
        assert_eq!(world.resource::<Profiles>().active(), Some("戴夫"));
    }

    #[test]
    fn capitalizes_first_ascii_letter() {
        use bevy::{
            input::{
                ButtonState,
                keyboard::{Key, KeyboardInput},
            },
            input_focus::FocusedInput,
            ui_widgets::TextInputPlugin,
        };
        let mut app = App::new();
        app.add_plugins(TextInputPlugin)
            .init_resource::<ButtonInput<Key>>();
        let world = app.world_mut();
        init_menu(world, Profiles::memory());
        let field = focused_field(world);

        for (key_code, text) in [
            (KeyCode::Digit1, "1"),
            (KeyCode::Digit1, "!"),
            (KeyCode::Space, " "),
            (KeyCode::KeyA, "a"),
            (KeyCode::KeyB, "b"),
            (KeyCode::Minus, "-"),
        ] {
            world.trigger(FocusedInput::new(
                field,
                KeyboardInput {
                    key_code,
                    logical_key: Key::Character(text.into()),
                    state: ButtonState::Pressed,
                    text: Some(text.into()),
                    repeat: false,
                    window: Entity::PLACEHOLDER,
                },
                Entity::PLACEHOLDER,
            ));
            tick(world);
        }
        assert!(world.get::<EditableText>(field).unwrap().value() == "1 Ab");
    }

    #[test]
    fn paste_filters_first_line() {
        let mut world = open_menu(Profiles::memory());
        let field = focused_field(&world);

        for (existing, source, expected) in [
            ("", "da!ve\t_ 戴夫1\r\nignored", "dave 戴夫1"),
            ("", "dave\nignored", "dave"),
            ("", "戴夫\u{0085}向日葵", "戴夫"),
            ("", "戴夫\u{2028}向日葵", "戴夫"),
            ("", "戴夫\u{2029}向日葵", "戴夫"),
            ("123456789012345678901", "🌱🌱", "🌱"),
            ("", "!@#$%^&*()_+", ""),
            ("", "\u{200b}\u{feff}\u{2060}", ""),
            ("", "戴\u{200b}夫", "戴夫"),
        ] {
            world.resource_mut::<Clipboard>().set_text(source).unwrap();
            let mut input = world.get_mut::<EditableText>(field).unwrap();
            *input = EditableText::new(existing);
            input.queue_edit(TextEdit::Paste);
            tick(&mut world);
            assert_eq!(
                world
                    .get::<EditableText>(field)
                    .unwrap()
                    .value()
                    .to_string(),
                format!("{existing}{expected}")
            );
            assert!(world.get::<NameField>(field).unwrap().capitalize_next);
        }
    }

    #[test]
    fn paste_precedes_later_typing() {
        let mut players = Profiles::memory();
        players.create(&"葵".repeat(24)).unwrap();
        let mut world = open_menu(players);
        click(&mut world, Action::Rename);
        let field = focused_field(&world);
        world.resource_mut::<Clipboard>().set_text("a").unwrap();
        world.get_mut::<EditableText>(field).unwrap().pending_edits = vec![
            TextEdit::TextEnd(false),
            TextEdit::SelectAll,
            TextEdit::Paste,
            TextEdit::Insert("b".into()),
        ];
        press_key(&mut world, KeyCode::Enter);
        assert!(world.get::<EditableText>(field).unwrap().value() == "a");
        tick(&mut world);
        assert_eq!(world.resource::<Profiles>().active(), Some("ab"));
    }

    #[test]
    fn ime_respects_name_limit() {
        let mut world = open_menu(Profiles::memory());
        let field = focused_field(&world);
        let prefix = "𠮷".repeat(11);
        let mut input = world.get_mut::<EditableText>(field).unwrap();
        input.queue_edit(TextEdit::Insert(prefix.clone().into()));
        input.queue_edit(TextEdit::ImeSetCompose {
            value: "fengkuang".into(),
            cursor: None,
        });
        tick(&mut world);
        assert!(world.get::<EditableText>(field).unwrap().is_composing());
        let mut input = world.get_mut::<EditableText>(field).unwrap();
        input.queue_edit(TextEdit::ImeCommit {
            value: "疯\u{200b}狂戴夫".into(),
        });
        input.queue_edit(TextEdit::Insert("a".into()));
        tick(&mut world);
        let expected = format!("{prefix}疯狂");
        let input = world.get::<EditableText>(field).unwrap();
        assert!(!input.is_composing());
        assert_eq!(input.value().to_string(), expected);
        press_key(&mut world, KeyCode::Enter);
        assert_eq!(
            world.resource::<Profiles>().active(),
            Some(expected.as_str())
        );
    }

    #[test]
    fn replacement_respects_utf16_limit() {
        let prefix = "1".repeat(21);

        for edit in [
            TextEdit::Insert("𠮷x".into()),
            TextEdit::ImeCommit {
                value: "𠮷x".into(),
            },
            TextEdit::Paste,
        ] {
            let mut players = Profiles::memory();
            players.create(&format!("{prefix}abZ")).unwrap();
            let mut world = open_menu(players);
            click(&mut world, Action::Rename);
            let field = focused_field(&world);
            world.resource_mut::<Clipboard>().set_text("𠮷x").unwrap();
            let mut input = world.get_mut::<EditableText>(field).unwrap();
            input.pending_edits = vec![
                TextEdit::TextEnd(false),
                TextEdit::Left(false),
                TextEdit::Left(true),
                edit.clone(),
            ];
            tick(&mut world);
            let input = world.get::<EditableText>(field).unwrap();
            assert_eq!(input.value().to_string(), format!("{prefix}abZ"));
            assert_eq!(input.editor.selected_text(), Some("b"));
            let mut input = world.get_mut::<EditableText>(field).unwrap();
            input.queue_edit(TextEdit::Left(true));
            input.queue_edit(edit);
            tick(&mut world);
            let mut input = world.get_mut::<EditableText>(field).unwrap();
            assert_eq!(input.value().to_string(), format!("{prefix}𠮷Z"));
            input.queue_edit(TextEdit::Left(true));
            input.queue_edit(TextEdit::Insert("xyz".into()));
            press_key(&mut world, KeyCode::Enter);
            assert_eq!(
                world.resource::<Profiles>().active(),
                Some(format!("{prefix}xyZ").as_str())
            );
        }
    }

    #[test]
    fn rejected_ime_restores_selection() {
        let prefix = "𠮷".repeat(11);
        let mut players = Profiles::memory();
        players.create(&format!("{prefix}xy")).unwrap();
        let mut world = open_menu(players);
        click(&mut world, Action::Rename);
        let field = focused_field(&world);
        let mut input = world.get_mut::<EditableText>(field).unwrap();
        input.pending_edits = vec![
            TextEdit::TextEnd(false),
            TextEdit::Left(true),
            TextEdit::ImeSetCompose {
                value: "ji".into(),
                cursor: None,
            },
        ];
        tick(&mut world);
        world
            .get_mut::<EditableText>(field)
            .unwrap()
            .queue_edit(TextEdit::ImeCommit {
                value: "𠮷".into()
            });
        tick(&mut world);
        let input = world.get::<EditableText>(field).unwrap();
        assert_eq!(input.value().to_string(), format!("{prefix}xy"));
        assert_eq!(input.editor.selected_text(), Some("y"));
        assert!(!input.is_composing());
    }

    #[test]
    fn empty_rename_keeps_editor_open() {
        let mut players = Profiles::memory();
        players.create("戴夫").unwrap();
        let mut world = open_menu(players);
        click(&mut world, Action::Rename);
        let field = focused_field(&world);

        for draft in ["", "   ", "\u{200d}", "\u{2800}"] {
            *world.get_mut::<EditableText>(field).unwrap() = EditableText::new(draft);
            click(&mut world, Action::Confirm);
            assert_eq!(focused_field(&world), field);
            assert_eq!(page(&mut world), Page::Rename);
            assert_eq!(world.resource::<Profiles>().active(), Some("戴夫"));
        }
    }

    #[test]
    fn escape_cancels_rename() {
        let mut players = Profiles::memory();
        players.create("戴夫").unwrap();
        let mut world = open_menu(players);
        click(&mut world, Action::Rename);
        let field = focused_field(&world);
        assert!(!world.get::<NameField>(field).unwrap().auto_size);
        assert!(!world.get::<NameField>(field).unwrap().capitalize_next);
        let cursor = world.get::<TextCursorStyle>(field).unwrap();
        assert_eq!(cursor.selection_color, Color::WHITE);
        assert_eq!(cursor.selected_text_color, Some(Color::BLACK));
        assert_eq!(world.get::<TextColor>(field), Some(&TextColor(INPUT_TEXT)));
        let mut name = world.get_mut::<EditableText>(field).unwrap();
        assert_eq!(
            name.cursor_blink_period,
            std::time::Duration::from_millis(300)
        );
        assert!(name.value() == "戴夫");
        assert_eq!(name.editor.selected_text(), Some("戴夫"));
        *name = EditableText::new("豌豆射手");
        press_key(&mut world, KeyCode::Escape);
        assert_eq!(page(&mut world), Page::Roster);
        assert_eq!(world.resource::<Profiles>().active(), Some("戴夫"));
        click(&mut world, Action::Create);
        assert!(
            world
                .get::<EditableText>(focused_field(&world))
                .unwrap()
                .value()
                == ""
        );
    }

    #[test]
    fn ime_enter_skips_submit() {
        let mut world = open_menu(Profiles::memory());
        let field = focused_field(&world);
        world
            .get_mut::<EditableText>(field)
            .unwrap()
            .queue_edit(TextEdit::ImeCommit {
                value: "戴夫".into(),
            });
        press_key(&mut world, KeyCode::Enter);
        assert_eq!(focused_field(&world), field);
        assert!(world.resource::<Profiles>().active().is_none());
    }
}
