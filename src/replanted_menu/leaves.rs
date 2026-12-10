use super::*;

type Track = &'static [CurveKey];
type LeafMotion = [Track; 3];

#[derive(Component)]
pub(crate) struct FallingLeaves {
    clip: usize,
    elapsed: f32,
    next: f32,
}

impl FallingLeaves {
    fn start(clip: usize) -> Self {
        let duration = CLIPS[clip]
            .iter()
            .flatten()
            .flatten()
            .filter_map(|track| track.last())
            .map(|key| key.time)
            .fold(0.0, f32::max);
        Self {
            clip,
            // 菜单控制器在调用 Play 前一秒选定动画片段。
            elapsed: -1.0,
            next: duration + 0.25 + fastrand::f32() * 2.75,
        }
    }
}

pub(super) fn spawn(stage: &mut ChildSpawnerCommands, image: &Handle<Image>) {
    stage
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: percent(50),
                ..default()
            },
            FocusPolicy::Pass,
            Pickable::IGNORE,
            FallingLeaves::start(fastrand::usize(..CLIPS.len())),
        ))
        .with_children(|branch| {
            for height in [150.0, 120.0] {
                branch.spawn((
                    placed(-45.0, -height / 2.0, 90.0, height),
                    sprite_image(image),
                    UiTransform::default(),
                    Visibility::Hidden,
                    Pickable::IGNORE,
                    FocusPolicy::Pass,
                ));
            }
        });
}

pub(crate) fn animate(
    time: Res<Time>,
    controller: Single<(&mut FallingLeaves, &Children)>,
    mut leaves: Query<(&mut UiTransform, &mut Visibility)>,
) {
    let (mut state, children) = controller.into_inner();
    state.elapsed += time.delta_secs();

    if state.elapsed >= state.next {
        let next = (state.clip + fastrand::usize(1..CLIPS.len())) % CLIPS.len();
        *state = FallingLeaves::start(next);
    }
    if state.elapsed < 0.0 {
        return;
    }

    for (entity, motion) in children.iter().zip(&CLIPS[state.clip]) {
        let Ok((mut transform, mut visibility)) = leaves.get_mut(entity) else {
            continue;
        };
        let Some(tracks) = motion else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let [x, y, degrees] = tracks.map(|track| sample_curve(track, state.elapsed, 0.0));
        visibility.set_if_neq(Visibility::Inherited);
        transform.translation = Val2::new(canvas_units(x), canvas_units(-y));
        transform.rotation = Rot2::degrees(-degrees);
    }
}

// A_MainMenu_FallingLeaf_01 至 04 的动画和画面外的复位轨迹，每列对应一片叶子。
const CLIPS: [[Option<LeafMotion>; 2]; 5] = [
    [
        None,
        Some([CLIP_1_LEAF_2_X, CLIP_1_LEAF_2_Y, CLIP_1_LEAF_2_ANGLE]),
    ],
    [
        Some([CLIP_2_LEAF_1_X, CLIP_2_LEAF_1_Y, CLIP_2_LEAF_1_ANGLE]),
        None,
    ],
    [
        Some([CLIP_3_LEAF_1_X, CLIP_3_LEAF_1_Y, CLIP_3_LEAF_1_ANGLE]),
        None,
    ],
    [
        Some([CLIP_4_LEAF_1_X, CLIP_4_LEAF_1_Y, CLIP_4_LEAF_1_ANGLE]),
        Some([CLIP_4_LEAF_2_X, CLIP_4_LEAF_2_Y, CLIP_4_LEAF_2_ANGLE]),
    ],
    [None, None],
];

const CLIP_1_LEAF_2_X: &[CurveKey] = &[
    CurveKey::new(0.0, [25.261996, 91.703_72, 0.0, -232.0]),
    CurveKey::new(2.25, [24.87899, -86.545615, 796.3333, 520.0]),
    CurveKey::new(4.5, [-28.041333, -194.90734, 784.7277, 2157.0]),
    CurveKey::hold(6.016667, 2801.0),
];

const CLIP_1_LEAF_2_Y: &[CurveKey] = &[
    CurveKey::new(0.0, [99.555_56, -453.33333, 0.0, 1163.0]),
    CurveKey::new(2.25, [6.303518, -19.516249, -528.0, 2.0]),
    CurveKey::new(4.5, [200.41494, -284.48641, -520.08844, -1213.0]),
    CurveKey::hold(6.016667, -1957.0),
];

const CLIP_1_LEAF_2_ANGLE: &[CurveKey] = &[
    CurveKey::new(0.0, [7.8001377, 17.820874, -17.014495, -82.742]),
    CurveKey::new(0.18333334, [-2.9384239, 20.148858, -9.693_661, -85.214_28]),
    CurveKey::new(4.4833364, [1070.8438, -35.688662, 0.592_031_5, 12.03009]),
    CurveKey::hold(4.5, 12.035001),
];

const CLIP_2_LEAF_1_X: &[CurveKey] = &[
    CurveKey::new(0.0, [-9.765625, 78.125, 0.0, -756.0]),
    CurveKey::new(4.0, [1.4515174e-05, -1.8143971e-05, 175.19997, -131.0]),
    CurveKey::hold(4.8333335, 15.0),
];

const CLIP_2_LEAF_1_Y: &[CurveKey] = &[
    CurveKey::new(0.0, [38.859375, -310.875, 0.0, 1193.0]),
    CurveKey::new(4.0, [3.432_967e-5, -4.2912097e-05, -740.39984, -1294.0]),
    CurveKey::hold(4.8333335, -1911.0),
];

const CLIP_2_LEAF_1_ANGLE: &[CurveKey] = &[
    CurveKey::new(0.0, [-185.13112, -25.726226, -0.853_079_5, -347.802]),
    CurveKey::new(0.06666667, [6.4118933, -50.011567, -6.7516583, -348.02806]),
    CurveKey::new(3.9833302, [183876.89, -3039.4843, -103.42842, -756.418_8]),
    CurveKey::new(3.999997, [-185346.51, 6178.7445, -51.512178, -758.135_7]),
    CurveKey::new(
        4.0166636,
        [-0.013555932, 0.022141444, -0.009_041_125, -758.136],
    ),
    CurveKey::hold(4.8333335, -758.136),
];

const CLIP_3_LEAF_1_Y: &[CurveKey] = &[
    CurveKey::new(0.0, [101.47727, -435.70455, 0.0, 1159.0]),
    CurveKey::new(2.0, [7.281_207, -35.213355, -525.0909, 228.0]),
    CurveKey::new(5.5, [629.99997, -692.99994, -504.00003, -1729.0]),
    CurveKey::hold(6.5, -2296.0),
];

const CLIP_3_LEAF_1_X: &[CurveKey] = &[
    CurveKey::new(0.0, [-48.272725, 273.54545, 0.0, -804.0]),
    CurveKey::new(2.0, [-21.116589, 104.0973, 514.9091, -96.0]),
    CurveKey::new(5.5, [-584.44446, 642.888_9, 467.55554, 2076.0]),
    CurveKey::hold(6.5, 2602.0),
];

const CLIP_3_LEAF_1_ANGLE: &[CurveKey] = &[
    CurveKey::new(0.0, [-35.055933, -22.817929, -0.53098344, 287.488]),
    CurveKey::new(0.11666667, [3.8680054, -30.557194, -7.2866177, 287.059_8]),
    CurveKey::new(5.48335, [-1915.5008, 63.78182, -1.0575542, -34.264_23]),
    CurveKey::hold(5.5, -34.273),
];

const CLIP_4_LEAF_1_X: &[CurveKey] = &[
    CurveKey::new(0.0, [-80.306_97, 265.405_9, 0.0, -83.0]),
    CurveKey::new(1.6833333, [-16.428304, 111.1859, 210.85715, 286.0]),
    CurveKey::hold(7.0, 2081.0),
];

const CLIP_4_LEAF_1_Y: &[CurveKey] = &[
    CurveKey::new(0.0, [400.59846, -919.56436, 0.0, 1195.0]),
    CurveKey::new(1.5, [5_341.343, -1_365.434, -54.653465, 478.0]),
    CurveKey::new(1.6833333, [52.187633, -414.623_3, -16.727272, 455.0]),
    CurveKey::hold(7.0, -3511.0),
];

const CLIP_4_LEAF_1_ANGLE: &[CurveKey] = &[
    CurveKey::new(0.0, [6.402548, 18.738734, 0.38783937, 239.388]),
    CurveKey::new(0.16666667, [-7.481896, 19.644_29, 7.1676299, 240.0028]),
    CurveKey::new(1.4833326, [6_430.088, -99.63327, 19.985516, 266.41764]),
    CurveKey::new(1.5166659, [-2151.3529, 430.46423, 34.776_89, 267.21127]),
    CurveKey::new(1.6666658, [6830.4603, -657.596_6, 18.699946, 274.85243]),
    CurveKey::new(1.6999991, [34.096086, -70.610759, -2.3716301, 274.99808]),
    CurveKey::new(2.799998, [-375.67084, 29.49601, -33.946_6, 232.33219]),
    CurveKey::new(2.8666646, [4.6482574, -24.582493, -35.022_74, 230.08887]),
    CurveKey::new(6.98337, [-1986.3768, 66.066_97, -1.0947729, -6.400_935]),
    CurveKey::hold(7.0, -6.410_006),
];

const CLIP_4_LEAF_2_X: &[CurveKey] = &[
    CurveKey::new(0.0, [0.0, 0.0, 0.0, -1109.0]),
    CurveKey::new(3.0666666, [-309.948_9, 406.3775, 0.0, -1109.0]),
    CurveKey::new(3.5333333, [-1313.593, 730.101_9, 176.7857, -1052.0]),
    CurveKey::new(4.0, [702.545_8, -1036.2547, 0.0, -944.0]),
    CurveKey::new(4.983333, [-648.91956, 1005.826, 0.0, -1278.0]),
    CurveKey::new(6.016667, [166.06699, -369.49897, 0.0, -920.0]),
    CurveKey::new(7.5, [-633.02213, 596.534_1, 0.0, -1191.0]),
    CurveKey::new(7.883333, [-1199.0573, 1295.0942, 178.28566, -1139.0]),
    CurveKey::new(8.666667, [136.78045, -174.39487, 0.0, -781.0]),
    CurveKey::hold(9.516666, -823.0),
];

const CLIP_4_LEAF_2_Y: &[CurveKey] = &[
    CurveKey::new(0.0, [0.0, 0.0, 0.0, 1169.0]),
    CurveKey::new(3.0666666, [2012.2081, -1747.1936, 0.0, 1169.0]),
    CurveKey::new(3.5333333, [-255.88763, 250.28155, -316.0714, 993.0]),
    CurveKey::new(4.0, [-223.97862, 222.82504, -249.65521, 874.0]),
    CurveKey::new(4.983333, [325.900_5, -533.8749, -461.15698, 631.0]),
    CurveKey::new(6.016667, [-68.576_3, 169.49435, -520.5298, -56.0]),
    CurveKey::new(7.5, [2102.4037, -1314.2535, -470.35724, -679.0]),
    CurveKey::new(7.883333, [-523.98847, 481.72257, -551.1427, -934.0]),
    CurveKey::new(8.666667, [1731.1413, -1759.5429, -761.02045, -1322.0]),
    CurveKey::hold(9.516666, -2177.0),
];

const CLIP_4_LEAF_2_ANGLE: &[CurveKey] = &[
    CurveKey::new(0.0, [-0.23021993, -12.968484, -0.24612504, -110.387]),
    CurveKey::new(0.26666668, [3.2200923, -12.23639, -7.211_764, -111.3792]),
    CurveKey::new(3.0499978, [5_034.634, -66.971_01, -0.49010686, -156.81389]),
    CurveKey::new(3.083331, [-274.94679, 350.55906, 11.827155, -156.71817]),
    CurveKey::new(3.9333303, [1575.9011, -356.708_9, 11.830874, -62.237876]),
    CurveKey::new(3.9833302, [120.62354, -174.90709, -12.020732, -62.341116]),
    CurveKey::new(4.966676, [-184.39773, 169.98947, -6.0913779, -128.594_7]),
    CurveKey::new(5.0666776, [-84.025_45, 123.93902, 22.374_95, -127.6883]),
    CurveKey::new(6.1166916, [161.00493, -129.01416, 4.7287617, -64.821_73]),
    CurveKey::new(6.216693, [62.962297, -89.72076, -16.244149, -65.478_01]),
    CurveKey::new(7.233373, [-6157.496, 204.76276, -3.4380422, -108.56615]),
    CurveKey::hold(7.25, -108.59501),
];
