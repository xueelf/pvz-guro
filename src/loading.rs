use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use bevy::{
    asset::{
        DependencyLoadState, LoadState, RecursiveDependencyLoadState, RenderAssetUsages,
        UntypedAssetId,
    },
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_phase::{PhaseItem, ViewSortedRenderPhases},
        render_resource::{PipelineCache, SpecializedRenderPipelines},
        texture::GpuImage,
        view::ExtractedView,
    },
    ui_render::{
        UiBatch, UiViewTarget,
        render_pass::TransparentUi,
        ui_texture_slice_pipeline::{UiTextureSlicePipeline, UiTextureSlicePipelineKey},
    },
    window::PrimaryWindow,
};

use crate::{
    Screen,
    menu::{MenuArt, MenuFont, TitleEntrance, animate_title},
    replanted_help::HelpArt,
    replanted_menu::ReplantedMenu,
    title_sod::{self, SodArt, TitleProgress},
};

#[derive(Resource)]
struct PendingLoad {
    artwork: Vec<UntypedAssetId>,
    total: usize,
}

#[derive(Clone, Default, Resource)]
pub(crate) struct TitleFrameReady {
    stage: Arc<AtomicU8>,
}

impl TitleFrameReady {
    const SPLASH: u8 = 1;
    const COVER: u8 = 2;

    fn mark_splash_ready(&self) {
        self.stage.store(Self::SPLASH, Ordering::Release);
    }

    fn mark_cover_ready(&self) {
        self.stage.store(Self::COVER, Ordering::Release);
    }

    pub(crate) fn splash_ready(&self) -> bool {
        self.stage.load(Ordering::Acquire) >= Self::SPLASH
    }

    pub(crate) fn cover_ready(&self) -> bool {
        self.stage.load(Ordering::Acquire) == Self::COVER
    }
}

#[derive(Resource)]
struct TitleTextureUpload {
    splash: AssetId<Image>,
    backdrop: AssetId<Image>,
    layers: Vec<AssetId<Image>>,
}

// 封面只用普通图片，首个弹窗才用到九宫格。
// 提前编译九宫格渲染管线，让弹窗的石框和文字同帧出现。
fn prepare_dialog_pipeline(
    views: Query<&ExtractedView, With<UiViewTarget>>,
    pipeline: Res<UiTextureSlicePipeline>,
    mut variants: ResMut<SpecializedRenderPipelines<UiTextureSlicePipeline>>,
    cache: Res<PipelineCache>,
) {
    for view in &views {
        variants.specialize(
            &cache,
            &pipeline,
            UiTextureSlicePipelineKey {
                target_format: view.target_format,
            },
        );
    }
}

fn mark_title_frame_ready(
    mut commands: Commands,
    images: Res<RenderAssets<GpuImage>>,
    phases: Res<ViewSortedRenderPhases<TransparentUi>>,
    batches: Query<&UiBatch>,
    pipelines: Res<PipelineCache>,
    ready: Res<TitleFrameReady>,
    pending: Res<TitleTextureUpload>,
) {
    // 纹理上传完成时，界面布局和着色器的异步编译可能还没结束。
    let drawn = |image| {
        phases.values().any(|phase| {
            phase.items.values().any(|item| {
                batches
                    .get(item.entity())
                    .is_ok_and(|batch| batch.image == image && !batch.range.is_empty())
                    && pipelines.get_render_pipeline(item.pipeline).is_some()
            })
        })
    };

    if !ready.splash_ready() {
        if !drawn(pending.splash) {
            return;
        }
        ready.mark_splash_ready();
    }
    if drawn(pending.backdrop) && pending.layers.iter().all(|&id| images.get(id).is_some()) {
        ready.mark_cover_ready();
        commands.remove_resource::<TitleTextureUpload>();
    }
}

pub(crate) fn show_title(
    ready: Res<TitleFrameReady>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    if ready.splash_ready() && !window.visible {
        window.visible = true;
    }
}

pub(crate) fn install(
    app: &mut App,
    root: PathBuf,
    title_art: Option<PathBuf>,
    title_logo: Option<PathBuf>,
) {
    let server = app.world().resource::<AssetServer>();
    let font = MenuFont {
        handle: server.load("fonts/noto-sans-sc-medium.ttf"),
    };
    let title_image = |custom: Option<PathBuf>, asset: &'static str| match custom {
        Some(path) => server.add_async(async move { read_local_png(&path) }),
        None => server.load(asset),
    };
    let art = MenuArt {
        splash: server.load("menu/splash.png"),
        title: title_image(title_art, "menu/title-background.png"),
        title_logo: title_image(title_logo, "menu/title-logo.png"),
    };
    let sod = SodArt::load(server);
    let menu = ReplantedMenu::load(server, &root);
    let help = HelpArt::load(server);
    app.insert_resource(menu).insert_resource(help);
    let ready = TitleFrameReady::default();

    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        let layers = std::iter::once(art.title_logo.id())
            .chain(sod.textures().map(Handle::id))
            .collect();
        render
            .insert_resource(ready.clone())
            .insert_resource(TitleTextureUpload {
                splash: art.splash.id(),
                backdrop: art.title.id(),
                layers,
            })
            .add_systems(
                Render,
                (
                    prepare_dialog_pipeline.in_set(RenderSystems::Queue),
                    mark_title_frame_ready
                        .after(RenderSystems::Render)
                        .before(RenderSystems::Cleanup),
                )
                    .run_if(resource_exists::<TitleTextureUpload>),
            );
    } else {
        ready.mark_cover_ready();
    }
    app.insert_resource(ready)
        .init_resource::<TitleEntrance>()
        .init_resource::<TitleProgress>()
        .insert_resource(font)
        .insert_resource(art)
        .insert_resource(sod)
        .add_systems(OnEnter(Screen::Loading), begin_loading)
        .add_systems(OnExit(Screen::Title), |mut commands: Commands| {
            commands.remove_resource::<MenuArt>();
            commands.remove_resource::<SodArt>();
        })
        .add_systems(
            Update,
            (animate_title, update_title_progress)
                .chain()
                .run_if(in_state(Screen::Loading).or_else(in_state(Screen::Title)))
                .run_if(|bar: Res<TitleProgress>| bar.fraction() < 1.0),
        )
        .add_systems(
            Update,
            title_sod::sample
                .after(update_title_progress)
                .run_if(in_state(Screen::Loading).or_else(in_state(Screen::Title))),
        );
}

pub(crate) fn read_local_png(path: &Path) -> io::Result<Image> {
    let bytes = fs::read(path)
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::default(),
    )
    .map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {error}", path.display()),
        )
    })
}

fn begin_loading(
    mut commands: Commands,
    art: Res<MenuArt>,
    font: Res<MenuFont>,
    sod: Res<SodArt>,
    menu: Res<ReplantedMenu>,
    help: Res<HelpArt>,
) {
    let artwork = [&art.splash, &art.title, &art.title_logo]
        .into_iter()
        .chain(sod.textures())
        .map(|image| image.id().untyped())
        .chain(menu.dependencies())
        .chain(help.dependencies())
        .chain([font.handle.id().untyped()])
        .collect::<Vec<_>>();
    commands.insert_resource(PendingLoad {
        total: artwork.len(),
        artwork,
    });
}

fn update_title_progress(
    mut commands: Commands,
    pending: Option<ResMut<PendingLoad>>,
    server: Res<AssetServer>,
    entrance: Res<TitleEntrance>,
    mut progress: ResMut<TitleProgress>,
    mut screen: ResMut<NextState<Screen>>,
    mut exit: MessageWriter<AppExit>,
) {
    let ticks = entrance.ticks();
    let Some(mut pending) = pending else {
        progress.advance(ticks, 1.0);
        return;
    };
    // 界面持有资源的强引用，加载期间只需轮询尚未就绪的依赖。
    let mut failure = None;
    pending
        .artwork
        .retain(|&id| match server.get_load_states(id) {
            Some((LoadState::Failed(error), _, _))
            | Some((_, DependencyLoadState::Failed(error), _))
            | Some((_, _, RecursiveDependencyLoadState::Failed(error))) => {
                failure.get_or_insert(error);
                true
            }
            Some((
                LoadState::Loaded,
                DependencyLoadState::Loaded,
                RecursiveDependencyLoadState::Loaded,
            )) => false,
            _ => true,
        });

    if let Some(error) = failure {
        exit.write(crate::startup_error(&format!("无法加载界面资源：{error}")));
        return;
    }

    if ticks == 0 {
        return;
    }
    let artwork = (pending.total - pending.artwork.len()) as f32 / pending.total as f32;
    progress.advance(ticks, artwork);

    if progress.can_enter() {
        commands.remove_resource::<PendingLoad>();
        screen.set(Screen::Title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{SplashLogo, TitleMotion};
    use bevy::{ecs::system::RunSystemOnce, ui::UiTransform};
    use std::time::Duration;

    #[test]
    fn timers_wait_for_first_frame() {
        let mut world = World::new();
        let window = world
            .spawn((
                Window {
                    visible: false,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<TitleEntrance>();
        world.init_resource::<TitleFrameReady>();
        world.insert_resource(Time::<()>::default());
        let curtain = world.spawn(Node::default()).id();
        let splash = world
            .spawn((SplashLogo, ChildOf(curtain), ImageNode::default()))
            .id();
        let logo = world
            .spawn((
                TitleMotion::Logo,
                UiTransform::default(),
                Visibility::Hidden,
            ))
            .id();
        let advance = |world: &mut World, ms| {
            world
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(ms));
            world.run_system_once(animate_title).unwrap();
            world.run_system_once(show_title).unwrap();
        };
        advance(&mut world, 2000);
        assert!(!world.get::<Window>(window).unwrap().visible);
        assert!(!world.resource::<TitleEntrance>().started());

        let ready = world.resource::<TitleFrameReady>().clone();
        ready.mark_splash_ready();

        for (ms, intensity) in [
            (0, 0),
            (250, 128),
            (250, 255),
            (1000, 255),
            (250, 128),
            (250, 0),
            (500, 0),
        ] {
            advance(&mut world, ms);
            assert!(world.get::<Window>(window).unwrap().visible);
            assert_eq!(
                world.get::<ImageNode>(splash).unwrap().color,
                Color::srgb_u8(intensity, intensity, intensity)
            );
            assert_eq!(world.get::<Visibility>(logo), Some(&Visibility::Hidden));
            assert_eq!(world.resource::<TitleEntrance>().ticks(), 0);
        }

        ready.mark_cover_ready();
        advance(&mut world, 10);
        assert!(world.get_entity(curtain).is_err());
        assert!(world.get_entity(splash).is_err());
        assert_eq!(world.resource::<TitleEntrance>().ticks(), 1);
        assert_eq!(world.get::<Visibility>(logo), Some(&Visibility::Inherited));

        advance(&mut world, 1500);
        world.clear_trackers();
        advance(&mut world, 16);
        assert!(
            !world
                .entity(logo)
                .get_ref::<UiTransform>()
                .unwrap()
                .is_changed()
        );
    }
}
