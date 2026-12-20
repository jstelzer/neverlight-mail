mod app;
mod dnd_models;
mod ui;

fn main() -> cosmic::iced::Result {
    env_logger::init();

    let settings = cosmic::app::Settings::default().size_limits(
        cosmic::iced::Limits::NONE
            .min_width(800.0)
            .min_height(400.0),
    );

    let flags = app::Flags::from_args(std::env::args().skip(1));
    // One running app: a second launch (a mailto: link, #330) hands its link
    // to it over D-Bus and exits. D-Bus is Linux's.
    #[cfg(target_os = "linux")]
    let run = cosmic::app::run_single_instance::<app::AppModel>;
    #[cfg(not(target_os = "linux"))]
    let run = cosmic::app::run::<app::AppModel>;
    run(settings, flags)
}
