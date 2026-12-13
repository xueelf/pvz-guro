use std::{
    error::Error,
    path::Path,
    time::{Duration, Instant},
};

use bevy::{
    prelude::*,
    render::{
        render_resource::{PollType, TextureFormat},
        renderer::RenderDevice,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    time::TimeUpdateStrategy,
};

use crate::{DEFAULT_WINDOW_SIZE, Screen, menu::TitleEntrance};

#[derive(Resource)]
pub(crate) struct PreviewTarget {
    pub(crate) image: Handle<Image>,
}

#[derive(Default, Resource)]
struct Readback {
    image: Option<Image>,
}

pub(crate) fn save(app: &mut App, screen: Screen, path: &Path) -> Result<(), Box<dyn Error>> {
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            DEFAULT_WINDOW_SIZE.x,
            DEFAULT_WINDOW_SIZE.y,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    app.insert_resource(PreviewTarget {
        image: target.clone(),
    })
    .init_resource::<Readback>();
    app.finish();
    app.cleanup();

    let deadline = Instant::now() + Duration::from_secs(15);

    loop {
        match *app.world().resource::<State<Screen>>().get() {
            Screen::Loading | Screen::Title if screen == Screen::Loading => {
                if app.world().resource::<TitleEntrance>().ticks() >= 160 {
                    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
                    break;
                }
            }
            Screen::Title if screen == Screen::Title => {
                if app
                    .world()
                    .resource::<crate::title_sod::TitleProgress>()
                    .fraction()
                    >= 1.0
                {
                    break;
                }
            }
            active if active == screen => break,
            Screen::Title => app
                .world_mut()
                .resource_mut::<NextState<Screen>>()
                .set(Screen::Menu),
            _ => {}
        }
        render_frame(app)?;

        if Instant::now() >= deadline {
            return Err("The requested screen did not open before the capture deadline".into());
        }
    }
    for _ in 0..8 {
        render_frame(app)?;
    }
    if screen != Screen::Loading {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )));

        for _ in 0..if screen == Screen::Menu { 22 } else { 10 } {
            render_frame(app)?;
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    }
    app.world_mut().spawn(Screenshot::image(target)).observe(
        |capture: On<ScreenshotCaptured>, mut readback: ResMut<Readback>| {
            readback.image = Some(capture.image.clone());
        },
    );

    for _ in 0..32 {
        render_frame(app)?;

        if let Some(image) = app.world_mut().resource_mut::<Readback>().image.take() {
            image.try_into_dynamic()?.save(path)?;
            return Ok(());
        }
    }
    Err("The GPU did not return the screenshot".into())
}

fn render_frame(app: &mut App) -> Result<(), Box<dyn Error>> {
    app.update();

    if app.should_exit().is_some() {
        return Err("The application exited before capture completed".into());
    }
    app.world()
        .resource::<RenderDevice>()
        .wgpu_device()
        .poll(PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(2)),
        })?;
    Ok(())
}

#[test]
fn exit_aborts_capture() {
    let mut app = App::new();
    app.init_resource::<Assets<Image>>()
        .insert_resource(State::new(Screen::Menu))
        .add_systems(Update, |mut exit: MessageWriter<AppExit>| {
            exit.write(AppExit::error());
        });

    // 已在目标界面时，预热帧收到退出消息就应中止，不再等待 GPU。
    let error = save(&mut app, Screen::Menu, Path::new("unused.png")).unwrap_err();
    assert_eq!(
        error.to_string(),
        "The application exited before capture completed"
    );
}
