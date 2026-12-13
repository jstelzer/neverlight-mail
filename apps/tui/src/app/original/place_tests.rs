use super::*;

fn env(set: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    move |name| {
        set.iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| (*v).to_string())
    }
}

#[test]
fn a_linux_desktop_is_a_wayland_session() {
    assert!(desktop_session(
        Os::Linux,
        env(&[("WAYLAND_DISPLAY", "wayland-1")])
    ));
    assert!(!desktop_session(Os::Linux, env(&[("WAYLAND_DISPLAY", "")])));
    // WPE, the helper's engine on Linux, has no X11 platform.
    assert!(!desktop_session(Os::Linux, env(&[("DISPLAY", ":0")])));
    assert!(!desktop_session(Os::Linux, env(&[])));
}

#[test]
fn a_mac_desktop_is_a_local_login() {
    assert!(desktop_session(Os::Mac, env(&[])));
    assert!(!desktop_session(
        Os::Mac,
        env(&[("SSH_CONNECTION", "10.0.0.1 1 10.0.0.2 22")])
    ));
    assert!(!desktop_session(
        Os::Mac,
        env(&[("SSH_TTY", "/dev/ttys001")])
    ));
    assert!(!desktop_session(Os::Other, env(&[("DISPLAY", ":0")])));
}

#[test]
fn halfblocks_shows_no_images() {
    assert!(shows_images(Some(ProtocolType::Kitty)));
    assert!(shows_images(Some(ProtocolType::Iterm2)));
    assert!(shows_images(Some(ProtocolType::Sixel)));
    assert!(!shows_images(Some(ProtocolType::Halfblocks)));
    assert!(!shows_images(None));
}

const BOTH: Offered = Offered {
    window: Ok(()),
    inline: Ok(()),
};
const NO_WINDOW: Offered = Offered {
    window: Err(Unavailable::NoDesktop),
    inline: Ok(()),
};
const NEITHER: Offered = Offered {
    window: Err(Unavailable::NoDesktop),
    inline: Err(Unavailable::NoImages),
};

#[test]
fn the_main_key_takes_the_preferred_place_else_the_other() {
    use OriginalPlace::{Inline, Window};
    assert_eq!(BOTH.choose(Wanted::Preferred, Window), Ok(Window));
    assert_eq!(BOTH.choose(Wanted::Preferred, Inline), Ok(Inline));
    assert_eq!(NO_WINDOW.choose(Wanted::Preferred, Window), Ok(Inline));
    assert_eq!(
        NEITHER.choose(Wanted::Preferred, Inline),
        Err(Unavailable::NoImages)
    );
}

#[test]
fn a_named_place_is_that_place_or_why_not() {
    use OriginalPlace::{Inline, Window};
    assert_eq!(NO_WINDOW.choose(Wanted::Only(Inline), Window), Ok(Inline));
    assert_eq!(
        NO_WINDOW.choose(Wanted::Only(Window), Inline),
        Err(Unavailable::NoDesktop)
    );
}

#[test]
fn a_wide_pane_draws_the_page_larger_not_wider() {
    assert_eq!(
        Snap::for_pane(600),
        Snap {
            width: 600,
            scale: 1.0
        }
    );
    assert_eq!(
        Snap::for_pane(1200),
        Snap {
            width: 800,
            scale: 1.5
        }
    );
    assert_eq!(
        Snap::for_pane(2400),
        Snap {
            width: 1200,
            scale: 2.0
        }
    );
    let resized = Snap::for_pane(1200).resized(900);
    assert_eq!(
        resized,
        Snap {
            width: 600,
            scale: 1.5
        }
    );
    assert_eq!(Snap::for_pane(0).width, 1);
}

#[test]
fn the_crop_stays_on_the_page() {
    assert_eq!(crop(1000, 300, 0), (0, 300));
    assert_eq!(crop(1000, 300, 500), (500, 300));
    assert_eq!(crop(1000, 300, 900), (700, 300));
    assert_eq!(crop(200, 300, 50), (0, 200));
}
