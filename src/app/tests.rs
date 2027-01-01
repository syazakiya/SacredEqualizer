use super::*;
use eframe::App;

// Use the real application and egui hit testing without a window, transport,
// audio stream, tray or settings I/O. Only the explicit temp profile may change.
struct Harness {
    app: Studio,
    ctx: Context,
    now: f64,
}
impl Harness {
    fn new() -> Self {
        let ctx = Context::default();
        let mut app = Studio::new(
            &ctx,
            IconData::default(),
            Preview::parse(&["--preview".into(), "unused.png".into()]),
        );
        app.preview = None;
        let mut h = Self { app, ctx, now: 0. };
        h.frame(vec![]);
        h
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.now += 0.04;
        self.app.save_at = None;
        self.app.unsaved = false;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
            time: Some(self.now),
            events,
            focused: true,
            ..Default::default()
        };
        let _ = self.ctx.run(raw, |ctx| {
            self.app.update(ctx, &mut eframe::Frame::_new_kittest())
        });
    }
    fn click(&mut self, x: f32, y: f32) {
        let pos = pos2(x, y);
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(vec![]);
    }
}

#[test]
fn settings_languages_and_presets_are_clickable() {
    let mut h = Harness::new();
    h.click(958., 24.);
    assert_eq!(h.app.drawer, Some(Page::Settings));
    h.click(898., 128.);
    assert_eq!(h.app.drawer, Some(Page::Languages));
    h.click(900., 169.);
    assert_eq!(h.app.settings.opts.language, 0);
    h.click(900., 240.);
    assert_eq!(h.app.settings.opts.visual, 1);
    h.click(900., 556.);
    assert_eq!(h.app.drawer, Some(Page::Windows));
    h.click(1042., 38.);
    assert_eq!(h.app.drawer, None);
    h.click(870., 24.);
    assert_eq!(h.app.drawer, Some(Page::Presets));
    h.click(900., 290.);
    assert_eq!(h.app.settings.mix, Mix::default().tone(3));
    h.click(900., 556.);
    assert_eq!(h.app.settings.favorite, Some(h.app.settings.mix));
}

#[test]
fn gain_requires_permission_and_modal_blocks_the_eq() {
    let mut h = Harness::new();
    let original = h.app.settings.mix;
    h.app.edit(Mix {
        master: 18,
        ..original
    });
    assert!(h.app.dialog.is_some());
    h.frame(vec![]);
    h.click(1023., 378.);
    assert_eq!(h.app.settings.mix, original);
    h.click(390., 386.);
    assert!(h.app.dialog.is_none());
    assert!(!h.app.allow);
    h.click(1023., 378.);
    // The stock bass preset attenuates by 11 dB. Bypass removes that
    // compensation, so the original warning must appear here as well.
    assert!(h.app.dialog.is_some());
    h.click(600., 386.);
    assert!(h.app.allow);
    assert!(!h.app.settings.mix.enabled);
}

#[test]
fn slider_publishes_to_apo_and_exit_preserves_last_adjustment() {
    let mut h = Harness::new();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::write(dir.join("config.txt"), b"# Test\r\n").unwrap();
    h.app.apo = Some(Apo::connect(dir, h.app.settings.mix).unwrap());
    h.click(115., 381.);
    assert_eq!(h.app.settings.mix.bands[0], 5);
    h.app.flush().unwrap();
    assert_eq!(
        Apo::detect(dir).unwrap().unwrap().current(),
        h.app.settings.mix
    );
    h.click(206., 399.);
    assert_eq!(h.app.settings.mix.bands[1], 2);
    h.app.bypass_on_exit().unwrap();
    let off = Apo::detect(dir).unwrap().unwrap().current();
    assert_eq!(off.bands, h.app.settings.mix.bands);
    assert!(!off.enabled);
    assert_eq!(off.master, 0);
}

#[test]
fn retry_exit_rechecks_a_conflicting_profile() {
    let mut h = Harness::new();
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("config.txt");
    std::fs::write(&config, b"# original").unwrap();
    h.app.apo = Some(Apo::connect(temp.path(), h.app.settings.mix).unwrap());
    let valid = std::fs::read(&config).unwrap();
    h.app.settings.mix.bands[1] = 9;
    h.app.apply_at = Some(Instant::now() + Duration::from_millis(150));
    std::fs::write(&config, b"# changed").unwrap();
    h.app.close(&h.ctx);
    let dialog = h.app.dialog.take().unwrap();
    assert_eq!(dialog.ok, "Retry");
    assert!(!h.app.quitting);
    h.app.perform(dialog.task.unwrap()).unwrap();
    h.frame(vec![]);
    assert!(!h.app.quitting);
    assert!(h.app.apo.as_ref().unwrap().current().enabled);
    std::fs::write(&config, valid).unwrap();
    let retry = h.app.dialog.take().unwrap().task.unwrap();
    h.app.perform(retry).unwrap();
    h.frame(vec![]);
    assert!(h.app.quitting);
    let saved = Apo::detect(temp.path()).unwrap().unwrap().current();
    assert!(!saved.enabled);
    assert_eq!(saved.bands[1], 9);
}

#[test]
fn main_windows_action_selects_setup_or_profile_before_optional_routing() {
    let mut h = Harness::new();
    h.app.drawer = Some(Page::Windows);
    h.frame(vec![]);
    h.click(889., 229.);
    assert!(matches!(
        h.app.dialog.take().unwrap().task,
        Some(Task::Install)
    ));
    h.app.installed = true;
    h.frame(vec![]);
    h.click(889., 229.);
    assert!(matches!(
        h.app.dialog.take().unwrap().task,
        Some(Task::Connect)
    ));
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("config.txt"), b"# user filters\r\n").unwrap();
    let off = Mix {
        enabled: false,
        ..Mix::default()
    };
    h.app.apo = Some(Apo::connect(tmp.path(), off).unwrap());
    h.app.settings.mix = off;
    h.frame(vec![]);
    h.click(889., 229.);
    assert!(Apo::detect(tmp.path()).unwrap().unwrap().current().enabled);
    assert!(h.app.cable.is_none());
    assert!(h.app.job.is_none());
}

#[test]
fn manual_cable_exit_requires_confirmation() {
    let mut h = Harness::new();
    h.app.request_stop(true);
    assert!(!h.app.quitting);
    let task = h.app.dialog.take().unwrap().task.unwrap();
    assert!(matches!(task, Task::StopCable { exit: true }));
    h.app.perform(task).unwrap();
    assert!(h.app.quitting);
}
