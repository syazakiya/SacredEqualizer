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
        self.render(RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
            time: Some(self.now),
            events,
            focused: true,
            ..Default::default()
        });
    }
    fn render(&mut self, raw: RawInput) -> FullOutput {
        self.ctx.run(raw, |ctx| {
            self.app.update(ctx, &mut eframe::Frame::_new_kittest())
        })
    }
    fn minimized_frame(&mut self, minimized: bool) -> FullOutput {
        self.now += 0.15;
        let mut raw = RawInput {
            time: Some(self.now),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
            ..Default::default()
        };
        raw.viewports.get_mut(&ViewportId::ROOT).unwrap().minimized = Some(minimized);
        self.render(raw)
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
fn repaint_budget_idle_and_minimized() {
    let mut h = Harness::new();
    for minimized in [false, true, false] {
        for _ in 0..4 {
            h.minimized_frame(minimized);
        }
        let out = h.minimized_frame(minimized);
        let delay = out.viewport_output[&ViewportId::ROOT].repaint_delay;
        if minimized {
            assert!(out.shapes.is_empty(), "a minimized EQ must skip drawing");
            assert_eq!(delay, Duration::MAX, "idle tray must wait for an event");
        } else {
            assert!(!out.shapes.is_empty());
            assert_eq!(delay, Duration::from_millis(120));
        }
    }
}

#[test]
fn repaint_budget_active_spectrum_waits_for_tick_even_on_fast_displays() {
    let ctx = Context::default();
    setup(&ctx, true);
    let mut controls = Controls::default();
    let settings = Settings::default();
    let mut render = |time| {
        let raw = RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
            ..Default::default()
        };
        ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                controls.show(ui, settings.mix, &settings.opts, Preview::signal(), "");
            });
        })
        .viewport_output[&ViewportId::ROOT]
            .repaint_delay
    };
    for i in 0..8 {
        render(i as f64 * 0.032);
    }
    // A pointer event 22 ms after the last tick leaves 10 ms, which is
    // shorter than egui's predicted frame. It must not cause a repaint loop.
    let delay = render(7. * 0.032 + 0.022);
    assert!(
        (Duration::from_millis(9)..=Duration::from_millis(11)).contains(&delay),
        "{delay:?}"
    );
}

#[test]
fn minimized_applies_once_and_services_close_confirmation() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.txt"), b"# temporary").unwrap();
    let high = Mix {
        bass: 24,
        ..Mix::default()
    };
    h.app.apo = Some(Apo::connect(dir.path(), high).unwrap());
    h.app.settings.mix = high.protect_cut(Mix::default(), true);
    h.app.apply_at = Some(Instant::now());
    h.minimized_frame(true);
    let next = h.app.apo.as_ref().unwrap().current();
    assert!(next.enabled && next.bass == 0 && next.system_preamp() == high.system_preamp());
    assert!(h.app.apply_at.is_none());
    std::fs::write(dir.path().join("config.txt"), b"# conflict").unwrap();
    let mut raw = RawInput::default();
    let viewport = raw.viewports.get_mut(&ViewportId::ROOT).unwrap();
    viewport.minimized = Some(true);
    viewport.events.push(ViewportEvent::Close);
    let out = h.render(raw);
    let commands = &out.viewport_output[&ViewportId::ROOT].commands;
    assert!(commands.contains(&Window::CancelClose));
    assert!(commands.contains(&Window::Minimized(false)));
    assert!(h.app.dialog.is_some());
}

#[test]
fn minimized_can_wake_for_a_finished_job_without_periodic_painting() {
    let mut h = Harness::new();
    for _ in 0..4 {
        h.minimized_frame(true);
    }
    let (send, recv) = std::sync::mpsc::channel();
    let job = thread::spawn(move || recv.recv().unwrap());
    h.app.job = Some((Job::CableDownload, job));
    let out = h.minimized_frame(true);
    assert!(out.shapes.is_empty());
    assert_eq!(
        out.viewport_output[&ViewportId::ROOT].repaint_delay,
        Duration::from_millis(100)
    );
    send.send(Err("test error".into())).unwrap();
    let start = Instant::now();
    while !h.app.job.as_ref().unwrap().1.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::yield_now();
    }
    let out = h.minimized_frame(true);
    assert!(
        out.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&Window::Minimized(false))
    );
    assert_eq!(h.app.dialog.as_ref().unwrap().body, "test error");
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
fn lowering_bass_by_drag_and_double_click_keeps_volume_warnings_armed() {
    let mut h = Harness::new();
    let original = h.app.settings.mix;
    let drag = |h: &mut Harness, dy: f32| {
        let start = pos2(132., 155.);
        let end = start + vec2(0., dy);
        h.frame(vec![Event::PointerMoved(start)]);
        h.frame(vec![Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![Event::PointerMoved(end)]);
        h.frame(vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
    };
    drag(&mut h, -50.);
    assert_eq!(h.app.settings.mix.bass, 16);
    drag(&mut h, 30.);
    assert!(h.app.dialog.is_none());
    assert_eq!(h.app.settings.mix.bass, 10);
    h.click(132., 155.);
    h.click(132., 155.);
    assert!(h.app.dialog.is_none());
    let cut = h.app.settings.mix;
    assert!(cut.held_db > 0);
    assert_eq!(
        cut,
        Mix {
            bass: 0,
            held_db: cut.held_db,
            ..original
        }
    );
    h.click(530., 263.);
    assert_eq!(h.app.settings.mix.held_db, cut.held_db - 2);
    assert!(h.app.settings.opts.warnings && !h.app.allow);
    h.app.edit(Mix {
        master: 12,
        ..h.app.settings.mix
    });
    assert!(h.app.dialog.is_some());
}

#[test]
fn bass_cut_in_apo_holds_the_dry_gain_until_explicit_release() {
    let mut h = Harness::new();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    std::fs::write(dir.join("config.txt"), b"# test\r\n").unwrap();
    let high = Mix {
        bass: 24,
        ..Mix::default()
    };
    h.app.settings.mix = high;
    h.app.apo = Some(Apo::connect(dir, high).unwrap());
    let target = Mix::default();
    h.app.edit(target);
    assert!(h.app.dialog.is_none());
    h.app.flush().unwrap();
    let cut = Apo::detect(dir).unwrap().unwrap().current();
    assert_eq!(cut.bass, 0);
    assert_eq!(cut.system_preamp(), high.system_preamp());
    assert_eq!(h.app.settings.mix, cut);
    assert!(h.app.apply_at.is_none());
    h.app.release_headroom().unwrap();
    let restored = Apo::detect(dir).unwrap().unwrap().current();
    assert_eq!(restored.system_preamp(), high.system_preamp() + 2);
    assert!(h.app.apply_at.is_none());
    h.app.edit(Mix {
        enabled: false,
        ..target
    });
    let dialog = h
        .app
        .dialog
        .take()
        .expect("live profile still has compensation");
    h.app.perform(dialog.task.unwrap()).unwrap();
    assert!(h.app.apply_at.is_none());
    assert!(!Apo::detect(dir).unwrap().unwrap().current().enabled);
    let off = std::fs::read_to_string(dir.join("SacredEqualizer.txt")).unwrap();
    assert!(off.contains("# Bypass") && !off.contains("Held attenuation"));
}

#[test]
fn reapply_asks_first_and_is_cancelled_when_the_device_changes() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.txt"), b"# tests").unwrap();
    h.app.installed = true;
    h.app.settings.opts.warnings = false;
    h.app.apo = Some(Apo::connect(dir.path(), h.app.settings.mix).unwrap());
    h.app.drawer = Some(Page::Windows);
    h.frame(vec![]);
    h.click(890., 429.);
    assert!(matches!(
        h.app.dialog.as_ref().and_then(|d| d.task.as_ref()),
        Some(Task::Reapply)
    ));
    h.app
        .update_route(h.app.endpoint.clone(), true, false)
        .unwrap();
    assert!(h.app.dialog.is_none() && h.app.sent_until.is_none());
    h.app
        .observe_output(Output {
            effects: Effects::Disabled,
            ..h.app.endpoint.clone()
        })
        .unwrap();
    h.click(890., 429.);
    assert!(h.app.dialog.is_none());
    assert!(h.app.perform(Task::Reapply).is_err());
    h.app
        .observe_output(Output {
            effects: Effects::Registered,
            ..h.app.endpoint.clone()
        })
        .unwrap();
    h.click(890., 429.);
    let task = h.app.dialog.take().unwrap().task.unwrap();
    h.app.perform(task).unwrap();
    assert!(h.app.sent_until.is_some());
    assert_eq!(
        Apo::detect(dir.path()).unwrap().unwrap().current(),
        h.app.settings.mix
    );
}

#[test]
fn output_picker_remembers_id_and_never_falls_back_by_name() {
    let mut h = Harness::new();
    h.app.settings.opts.warnings = false;
    h.app.settings.mix.master = 28;
    h.click(335., 22.);
    assert_eq!(h.app.drawer, Some(Page::Outputs));
    h.click(880., 243.);
    assert_eq!(h.app.selected.id, "speakers");
    assert_eq!(h.app.settings.mix.master, 0);
    let pin = h.app.selected.pin();
    assert_eq!(h.app.settings.output.as_ref(), Some(&pin));
    let original = h.app.endpoint.clone();
    let saved = h.app.outputs.pop().unwrap();
    let other = Output {
        id: "identical name".into(),
        ..saved.clone()
    };
    h.app.outputs.push(other.clone());
    h.app.observe_output(other).unwrap();
    assert!(h.app.selected.id.is_empty());
    assert_eq!(h.app.settings.output.as_ref(), Some(&pin));
    h.app.outputs.push(Output {
        name: "renamed".into(),
        ..saved
    });
    h.app.observe_output(original.clone()).unwrap();
    assert_eq!(h.app.selected.id, "speakers");
    assert_eq!(h.app.selected.name, "renamed");
    h.click(900., 146.);
    assert_eq!(h.app.settings.output, None);
    assert_eq!(h.app.selected, original);
    assert!(!h.app.settings.opts.warnings);
}

#[test]
fn fast_default_round_trip_in_tray_cancels_gain_even_when_pinned() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.txt"), b"# tests").unwrap();
    let zero = Mix {
        drive_version: 4,
        ..Mix::default()
    };
    h.app.apo = Some(Apo::connect(dir.path(), zero).unwrap());
    h.app.settings.mix = zero;
    h.app.settings.opts.warnings = false;
    h.app.choose_output(Some(h.app.outputs[1].pin())).unwrap();
    h.app.minimized = true;
    h.app.edit(Mix { master: 48, ..zero });
    assert!(h.app.apply_at.is_some());
    h.app
        .update_route(h.app.endpoint.clone(), true, false)
        .unwrap();
    assert_eq!(h.app.selected.id, "speakers");
    assert!(h.app.apply_at.is_none());
    assert_eq!(h.app.settings.mix, zero);
    assert_eq!(Apo::detect(dir.path()).unwrap().unwrap().current(), zero);
}

#[test]
fn disabled_pinned_output_blocks_shared_boost_even_if_default_is_ready() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.txt"), b"# tests").unwrap();
    let zero = Mix {
        drive_version: 4,
        ..Mix::default()
    };
    h.app.apo = Some(Apo::connect(dir.path(), zero).unwrap());
    h.app.settings.mix = zero;
    h.app.settings.opts.warnings = false;
    h.app.outputs[1].effects = Effects::Disabled;
    h.app.choose_output(Some(h.app.outputs[1].pin())).unwrap();
    h.app.edit(Mix { master: 12, ..zero });
    assert_eq!(
        h.app.dialog.take().unwrap().body,
        "Windows audio effects are off"
    );
    assert_eq!(h.app.settings.mix.master, 0);
    assert!(h.app.apply_at.is_none());
}

#[test]
fn default_output_change_drops_queued_boost_and_stale_confirmation() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.txt"), b"# test").unwrap();
    let headphones = h.app.endpoint.clone();
    let speakers = Output {
        id: "speakers".into(),
        ..headphones.clone()
    };
    let zero = Mix {
        drive_version: 4,
        ..Mix::default()
    };
    let boost = Mix { master: 48, ..zero };
    h.app.settings.mix = zero;
    h.app.settings.opts.visual = 2;
    h.app.apo = Some(Apo::connect(dir.path(), zero).unwrap());
    h.app.edit(boost);
    assert!(h.app.dialog.is_some());
    h.app.observe_output(speakers.clone()).unwrap();
    assert!(h.app.dialog.is_none());
    h.app.settings.opts.warnings = false;
    h.app.edit(boost);
    assert!(h.app.apply_at.is_some());
    h.app.observe_output(headphones.clone()).unwrap();
    assert!(h.app.apply_at.is_none());
    assert_eq!(h.app.settings.mix, zero);
    h.app
        .observe_output(Output {
            effects: Effects::Disabled,
            ..headphones.clone()
        })
        .unwrap();
    h.app.edit(boost);
    assert!(h.app.dialog.take().unwrap().task.is_none());
    assert!(h.app.apply_at.is_none());
    h.app.observe_output(headphones).unwrap();
    h.app.flush().unwrap();
    assert_eq!(Apo::detect(dir.path()).unwrap().unwrap().current(), zero);
    assert!(!h.app.settings.opts.warnings);
}

#[test]
fn locked_bass_write_is_cancelled_and_bypass_outlasts_the_lock() {
    use std::{fs, os::windows::fs::OpenOptionsExt};
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("config.txt"), b"# test").unwrap();
    let initial = h.app.settings.mix;
    h.app.apo = Some(Apo::connect(dir.path(), initial).unwrap());
    h.app.settings.opts.warnings = false;
    let target = dir.path().join("SacredEqualizer.txt");
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&target)
        .unwrap();
    h.app.edit(Mix {
        bass: 23,
        ..initial
    });
    h.app.apply_at = Some(Instant::now());
    h.app.apply_due();
    assert!(h.app.apply_at.is_some() && h.app.dialog.is_none());
    assert_eq!(h.app.apo.as_ref().unwrap().current(), initial);
    let reader = thread::spawn(move || {
        thread::sleep(Duration::from_millis(460));
        drop(lock);
    });
    h.app.edit(Mix {
        enabled: false,
        ..h.app.settings.mix
    });
    reader.join().unwrap();
    assert!(h.app.dialog.is_none() && h.app.apply_at.is_none());
    h.app.apply_due();
    let off = fs::read_to_string(target).unwrap();
    assert!(off.contains("# Bypass") && !off.contains("GraphicEQ:"));
    assert_eq!(Apo::detect(dir.path()).unwrap().unwrap().current().bass, 23);
}

#[test]
fn output_change_clears_active_master_without_arming_it_on_return() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.txt"), b"# test").unwrap();
    let zero = Mix {
        drive_version: 4,
        ..Mix::default().tone(1)
    };
    let boost = Mix { master: 48, ..zero };
    let mut profile = Apo::connect(dir.path(), zero).unwrap();
    profile.apply_test_module(boost).unwrap();
    h.app.apo = Some(profile);
    h.app.settings.mix = boost;
    let original = h.app.endpoint.clone();
    h.app
        .observe_output(Output {
            name: "renamed".into(),
            ..original.clone()
        })
        .unwrap();
    assert_eq!(h.app.settings.mix, boost);
    h.app.observe_output(Output::default()).unwrap();
    assert_eq!(h.app.settings.mix, zero);
    h.app.observe_output(original).unwrap();
    assert_eq!(Apo::detect(dir.path()).unwrap().unwrap().current(), zero);
    let text = std::fs::read_to_string(dir.path().join("SacredEqualizer.txt")).unwrap();
    assert!(!text.contains("VSTPlugin:") && text.contains("GraphicEQ:"));
}

#[test]
fn bypass_cancels_a_queued_bass_edit_before_the_warning() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.txt"), b"# test").unwrap();
    let old = h.app.settings.mix;
    h.app.apo = Some(Apo::connect(dir.path(), old).unwrap());
    h.app.edit(Mix { bass: 16, ..old });
    assert!(h.app.apply_at.is_some());
    h.app.edit(Mix {
        enabled: false,
        ..h.app.settings.mix
    });
    assert!(h.app.apply_at.is_none());
    h.app.flush().unwrap();
    assert_eq!(Apo::detect(dir.path()).unwrap().unwrap().current(), old);
    let task = h.app.dialog.take().unwrap().task.unwrap();
    h.app.perform(task).unwrap();
    let off = Apo::detect(dir.path()).unwrap().unwrap().current();
    assert!(!off.enabled && off.bass == 16 && off.master == 0);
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
fn uninstall_apo_requires_confirmation_and_cancel_preserves_the_profile() {
    let mut h = Harness::new();
    h.app.drawer = Some(Page::Windows);
    h.frame(vec![]);
    h.click(890., 353.);
    assert!(h.app.dialog.is_none());

    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("config.txt");
    let profile = temp.path().join("SacredEqualizer.txt");
    std::fs::write(&config, b"Include: another.txt\r\n").unwrap();
    h.app.installed = true;
    h.app.settings.opts.warnings = false;
    h.app.apo = Some(Apo::connect(temp.path(), h.app.settings.mix).unwrap());
    let before = (
        std::fs::read(&config).unwrap(),
        std::fs::read(&profile).unwrap(),
    );
    h.frame(vec![]);
    h.click(890., 386.);
    let prompt = h.app.dialog.as_ref().expect("uninstall must ask first");
    assert_eq!(prompt.title, "Uninstall Equalizer APO?");
    assert!(matches!(prompt.task, Some(Task::UninstallApo)));
    assert!(h.app.job.is_none());
    h.click(390., 390.);
    assert!(h.app.dialog.is_none());
    assert!(h.app.job.is_none());
    assert_eq!(h.app.apo.as_ref().unwrap().current(), h.app.settings.mix);
    assert_eq!(
        before,
        (
            std::fs::read(&config).unwrap(),
            std::fs::read(&profile).unwrap()
        )
    );
}

#[test]
fn uninstall_apo_is_available_without_a_linked_or_readable_profile() {
    let mut h = Harness::new();
    h.app.drawer = Some(Page::Windows);
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("config.txt"), b"# no profile").unwrap();
    for dir in [Some(temp.path().to_owned()), None] {
        h.app.refresh_profile(dir, true).unwrap();
        h.frame(vec![]);
        h.click(890., 353.);
        assert!(matches!(
            h.app.dialog.take().unwrap().task,
            Some(Task::UninstallApo)
        ));
        assert!(h.app.job.is_none());
    }
}

#[test]
fn uninstall_apo_drops_queued_writes_and_never_transfers_system_gain() {
    let mut h = Harness::new();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    std::fs::write(dir.join("config.txt"), b"# user filters").unwrap();
    h.app.apo = Some(Apo::connect(dir, h.app.settings.mix).unwrap());
    h.app.installed = true;
    let target = Mix {
        bass: 12,
        master: 18,
        drive_version: 4,
        ..h.app.settings.mix
    };
    h.app.commit(target).unwrap();
    assert!(h.app.apply_at.is_some());
    // Simulate discovery after removal, even if the wizard left files behind.
    let path = dir.join("SacredEqualizer.txt");
    let before = std::fs::read(&path).unwrap();
    h.app.refresh_profile(None, false).unwrap();
    assert!(!h.app.installed && !h.app.uncertain_apo);
    assert!(h.app.apo.is_none() && h.app.apply_at.is_none());
    assert_eq!(
        h.app.settings.mix,
        Mix {
            enabled: false,
            master: 0,
            drive_version: 0,
            ..target
        }
    );
    h.app.bypass_on_exit().unwrap();
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn beta_checkboxes_are_independent_and_never_route_on_selection() {
    let mut h = Harness::new();
    h.app.apps = [
        r"C:\Music\app.exe",
        r"C:\Chat\app.exe",
        r"D:\Work\other.exe",
    ]
    .into_iter()
    .map(AudioApp::offline)
    .collect();
    h.click(958., 24.);
    h.click(897., 510.);
    assert_eq!(h.app.drawer, Some(Page::Cable));
    assert!(h.app.checked_apps().is_err());
    h.click(822., 120.);
    h.click(823., 163.);
    assert_eq!(h.app.checked_apps().unwrap(), h.app.apps[..2]);
    h.app.apps.reverse();
    h.click(823., 160.);
    assert_eq!(h.app.checked_apps().unwrap(), [h.app.apps[2].clone()]);
    h.app.apps.clear();
    assert!(h.app.checked_apps().is_err());
    assert_eq!(h.app.settings.programs, [r"C:\Music\app.exe"]);
    h.click(829., 120.);
    assert!(h.app.settings.programs.is_empty());
    assert!(h.app.cable.is_none() && h.app.routes.is_none() && h.app.job.is_none());
}

#[test]
fn unreadable_profile_repair_requires_confirmation_even_with_warnings_off() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("config.txt"), b"# temp").unwrap();
    let original = h.app.settings.mix;
    h.app.apo = Some(Apo::connect(dir.path(), original).unwrap());
    apo::access::restricted_fixture(&dir.path().join("SacredEqualizer.txt"), false);
    h.app.reader_missing = h.app.apo.as_ref().unwrap().missing_reader();
    h.app.settings.opts.warnings = false;
    h.app.edit(Mix {
        bass: 22,
        ..original
    });
    assert!(matches!(
        h.app.dialog.take().unwrap().task,
        Some(Task::RepairReader)
    ));
    assert_eq!(h.app.apo.as_ref().unwrap().current(), original);
    assert!(h.app.apply_at.is_none());
    h.app.perform(Task::RepairReader).unwrap();
    assert!(!h.app.reader_missing && !h.app.settings.mix.enabled);
    assert!(!h.app.settings.opts.warnings);
    assert!(h.app.apo.as_ref().unwrap().verify_bypass().is_ok());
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
