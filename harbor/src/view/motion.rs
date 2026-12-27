use super::*;

fn wait_for(condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(3), "GTK timed out");
        glib::MainContext::default().iteration(false);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "requires HARBOR_VIEW_FIXTURE=1 in a private GTK session"]
fn navigation_keeps_focus_and_honors_reduced_motion() {
    assert_eq!(std::env::var("HARBOR_VIEW_FIXTURE").as_deref(), Ok("1"));
    adw::init().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("test.txt"), "test").unwrap();
    let folder = gio::File::for_path(tmp.path());
    let view = View::new();
    let settings = view.0.root.settings();
    settings.set_gtk_enable_animations(true);
    let window = gtk::Window::builder()
        .child(&view.widget())
        .default_width(620)
        .default_height(420)
        .build();
    window.present();
    wait_for(|| view.widget().is_mapped());
    assert_eq!(view.widget().opacity(), 1.);
    let animating = || view.0.entrance.state() == adw::AnimationState::Playing;
    let load = || {
        view.load(&folder, "", false, false, false);
        wait_for(|| !view.0.spinner.is_spinning());
    };
    load();
    assert!(animating());
    wait_for(|| view.widget().opacity() < 1.);
    wait_for(|| !animating());
    assert_eq!(view.widget().opacity(), 1.);
    load();
    assert!(!animating(), "same folder reload must stay steady");
    let file = view.focus_first().unwrap();
    let check_focus = || {
        let focused = gtk::prelude::GtkWindowExt::focus(&window).unwrap();
        assert!(focused.is_ancestor(&view.widget()));
        assert_eq!(view.selected(), vec![file.clone()]);
    };
    check_focus();
    view.set_layout(true, 80, "name", false, true);
    assert!(animating());
    check_focus();
    wait_for(|| !animating());
    view.set_layout(true, 96, "name", false, true);
    assert!(!animating(), "zoom must not animate");
    settings.set_gtk_enable_animations(false);
    view.set_layout(false, 80, "name", false, true);
    assert!(!animating());
    assert_eq!(view.widget().opacity(), 1.);
    check_focus();
    let second = tempfile::tempdir().unwrap();
    view.load(&gio::File::for_path(second.path()), "", false, false, false);
    wait_for(|| !view.0.spinner.is_spinning());
    assert!(!animating());
    assert_eq!(view.widget().opacity(), 1.);
    window.destroy();
}
