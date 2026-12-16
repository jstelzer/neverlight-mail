use super::*;

/// A PNG `width` by `height`, each row's red the row number mod 251 (2048
/// isn't a multiple of it), so a strip's first row says where it was cut.
fn png(width: u32, height: u32) -> Vec<u8> {
    let page = ::image::RgbaImage::from_fn(width, height, |_, y| {
        ::image::Rgba([u8::try_from(y % 251).unwrap_or(0), 0, 0, 255])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    page.write_to(&mut out, ::image::ImageFormat::Png)
        .expect("encode");
    out.into_inner()
}

/// Each strip's width, height and its first pixel's red.
fn shapes(page: &Page) -> Vec<(u32, u32, u8)> {
    page.strips
        .iter()
        .map(|strip| match strip {
            image::Handle::Rgba {
                width,
                height,
                pixels,
                ..
            } => (*width, *height, pixels[0]),
            other => panic!("a strip is decoded pixels, not {other:?}"),
        })
        .collect()
}

#[test]
fn a_long_page_is_cut_into_strips_no_taller_than_the_limit() {
    let page = cut(&png(16, 5000)).expect("cut");
    // 2048 + 2048 + 904; each starts on the row after the last one's end.
    assert_eq!(
        shapes(&page),
        vec![
            (16, 2048, 0),
            (16, 2048, (2048 % 251) as u8),
            (16, 904, (4096 % 251) as u8)
        ]
    );
}

#[test]
fn a_short_page_is_one_strip() {
    let page = cut(&png(16, 40)).expect("cut");
    assert_eq!(shapes(&page), vec![(16, 40, 0)]);
}

#[test]
fn a_page_of_exactly_the_limit_is_one_strip() {
    let page = cut(&png(4, STRIP)).expect("cut");
    assert_eq!(shapes(&page), vec![(4, STRIP, 0)]);
}

#[test]
fn not_a_png_is_an_error() {
    assert!(cut(b"not a png").is_err());
}

/// What the status says about a window's remote content (#255).
mod window_status {
    use cosmic::app::Core;
    use neverlight_mail_core::config::LayoutConfig;

    use super::*;

    /// The original shown in its window, `remote` as it was asked for.
    fn in_window(remote: RemoteContent) -> AppModel {
        let mut app = AppModel::build(Core::default(), None, &LayoutConfig::default());
        let (commands, _) = mpsc::unbounded_channel();
        app.original = Some(Showing {
            session: 1,
            email_id: "e".into(),
            subject: "s".into(),
            remote,
            place: Place::Window,
            commands,
        });
        let _ = app.handle_original(OriginalMsg::Update(1, Update::Shown { links: Vec::new() }));
        app
    }

    #[test]
    fn a_window_shown_blocked_says_so() {
        let app = in_window(RemoteContent::Blocked);
        assert!(
            app.status_message.contains("blocked"),
            "{}",
            app.status_message
        );
    }

    #[test]
    fn a_window_shown_with_remote_content_says_it_loaded() {
        // Load Remote Content in the dialog, then Open in a window: the
        // window loads it (`OpenWindow` carries `remote` on).
        let app = in_window(RemoteContent::Allowed);
        assert!(
            !app.status_message.contains("blocked"),
            "remote content is allowed, yet: {}",
            app.status_message
        );
        assert!(
            app.status_message.contains("remote content loaded"),
            "{}",
            app.status_message
        );
    }
}
