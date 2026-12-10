use super::*;

const FRAME_SIZE: Vec2 = Vec2::new(194., 226.);

#[derive(Component, Clone, Copy)]
pub(crate) enum Eye {
    Small,
    Large,
}

impl Eye {
    pub(super) fn pose(self, frame: usize) -> Option<(Rect, UiTransform)> {
        // 僵尸头钻出地面后，各原始动画帧中眼眶的中心和直径。
        const SOCKETS: [[[f32; 4]; 2]; 8] = [
            [[64., 157., 18., 18.], [111., 155., 30., 29.]],
            [[57., 137., 24., 31.], [114., 133., 39., 50.]],
            [[47., 114., 32., 42.], [121., 108., 51., 66.]],
            [[43., 122., 32., 38.], [117., 116., 52., 59.]],
            [[40., 128., 32., 33.], [117., 121., 52., 52.]],
            [[41., 148., 32., 27.], [118., 142., 53., 43.]],
            [[42., 137., 32., 32.], [118., 130., 52., 52.]],
            [[42., 136., 32., 32.], [118., 129., 52., 52.]],
        ];
        // 第 8 帧只有额头和较大眼睛的上缘露出地面。
        let [x, y, w, h] = match (self, frame) {
            (Self::Large, 8) => [106.5, 185., 23., 23.],
            _ => {
                let [small, large] = *SOCKETS.get(frame.checked_sub(9)?)?;

                match self {
                    Self::Small => small,
                    Self::Large => large,
                }
            }
        };
        let (crop, center, diameter) = match self {
            Self::Small => (
                Rect::new(380., 294., 698., 616.),
                Vec2::new(539., 455.),
                Vec2::new(287., 300.),
            ),
            Self::Large => (
                Rect::new(1102., 30., 1566., if frame == 8 { 340. } else { 784. }),
                Vec2::new(1334., 438.),
                Vec2::splat(428.),
            ),
        };
        let scale = Vec2::new(w, h) / diameter;
        let pos = Vec2::new(x, y) + (crop.center() - center) * scale;
        let offset = (pos / FRAME_SIZE - Vec2::splat(0.5)) * 100.;
        Some((
            crop,
            UiTransform {
                translation: Val2::new(percent(offset.x), percent(offset.y)),
                scale: crop.size() * scale / FRAME_SIZE,
                ..default()
            },
        ))
    }
}

pub(super) fn spawn(parent: &mut ChildSpawnerCommands, art: &SodArt, y: f32) {
    let [first_frame, ..] = &art.heads;
    let mut head = parent.spawn((
        layer(290.0, y, 216.0 * FRAME_SIZE.x / FRAME_SIZE.y, 216.0),
        ImageNode::new(first_frame.clone()).with_color(Color::srgb_u8(226, 202, 187)),
        SodLayer::Head { elapsed: 0.0 },
        Visibility::Hidden,
        FocusPolicy::Pass,
    ));

    for eye in [Eye::Small, Eye::Large] {
        head.with_child((
            eye,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            ImageNode::new(art.eyes.clone()).with_mode(NodeImageMode::Stretch),
            Visibility::Hidden,
            FocusPolicy::Pass,
        ));
    }
}
