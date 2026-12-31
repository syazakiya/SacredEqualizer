use crate::{
    apo::{self, Apo},
    art::*,
    cable::{Cable, Devices},
    controls::{Action, Controls},
    media::Media,
    meter::Meter,
    mix::Mix,
    platform,
    player::Player,
    settings::Settings,
    tray::Tray,
};
use egui::{Context, ViewportCommand as Window, *};
use std::{
    path::PathBuf,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod drawers;
#[cfg(test)]
mod tests;
mod transport;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Page {
    Settings,
    Presets,
    Languages,
    About,
    Windows,
    Cable,
}
enum Job {
    Apo,
    Master,
}
enum Task {
    Edit(Mix),
    ResetMaster(Mix),
    Install,
    Connect,
    Disconnect,
    Master,
    Open(Vec<PathBuf>),
    Skip(i32),
    Toggle,
    StartCable,
    Quit,
}
struct Dialog {
    title: String,
    body: String,
    ok: String,
    task: Option<Task>,
    allow: bool,
}
struct Cover {
    encoded: Arc<Vec<u8>>,
    texture: Option<TextureHandle>,
}

/// Screenshot mode uses the WPF preview test signal. No profiles, devices,
/// media sessions, tray, settings writes or network activity.
pub struct Preview {
    path: PathBuf,
    page: Option<Page>,
    started: Instant,
    requested: bool,
}
impl Preview {
    pub fn parse(args: &[std::ffi::OsString]) -> Option<Self> {
        if args.len() < 2 || args[0] != "--preview" {
            return None;
        }
        let page = match args.get(2).and_then(|s| s.to_str()) {
            Some("settings") => Some(Page::Settings),
            Some("presets") => Some(Page::Presets),
            Some("windows") => Some(Page::Windows),
            Some("cable") => Some(Page::Cable),
            _ => None,
        };
        Some(Self {
            path: args[1].clone().into(),
            page,
            started: Instant::now(),
            requested: false,
        })
    }
    fn tick(&mut self, ctx: &Context) {
        if !self.requested && self.started.elapsed() > Duration::from_millis(550) {
            ctx.send_viewport_cmd(Window::Screenshot(Default::default()));
            self.requested = true;
        }
        let image = ctx.input(|i| {
            i.events.iter().find_map(|ev| {
                if let Event::Screenshot { image, .. } = ev {
                    Some(image.clone())
                } else {
                    None
                }
            })
        });
        if let Some(frame) = image {
            let data: Vec<_> = frame.pixels.iter().flat_map(|p| p.to_array()).collect();
            let _ = image::save_buffer(
                &self.path,
                &data,
                frame.width() as u32,
                frame.height() as u32,
                image::ColorType::Rgba8,
            );
            ctx.send_viewport_cmd(Window::Close);
        } else if self.started.elapsed() > Duration::from_secs(6) {
            ctx.send_viewport_cmd(Window::Close);
        }
    }
    fn signal() -> [f32; 40] {
        std::array::from_fn(|i| {
            let x = i as f32;
            0.53 + 0.19 * (x * 0.86).sin() + 0.12 * (x * 1.91).cos() + 0.10 * (x * 0.34).sin()
        })
    }
}
pub struct Studio {
    settings: Settings,
    controls: Controls,
    preview: Option<Preview>,
    player: Player,
    media: Option<Media>,
    meter: Option<Meter>,
    cover: Option<Cover>,
    apo: Option<Apo>,
    installed: bool,
    cable: Option<Cable>,
    devices: Devices,
    input: usize,
    output: usize,
    drawer: Option<Page>,
    last_page: Page,
    dialog: Option<Dialog>,
    tray: Option<Tray>,
    hidden: bool,
    quitting: bool,
    allow: bool,
    feedback: Option<(Instant, bool)>,
    save_at: Option<Instant>,
    apply_at: Option<Instant>,
    job: Option<(Job, JoinHandle<Result<(), String>>)>,
}
impl Studio {
    pub fn new(ctx: &Context, icon_data: IconData, preview: Option<Preview>) -> Self {
        let live = preview.is_none();
        let loaded = if live {
            Settings::load()
        } else {
            Ok(Settings::default())
        };
        let mut settings = loaded.as_ref().copied().unwrap_or_default();
        settings.opts.reduce_motion = !live || !platform::animations();
        let drawer = preview.as_ref().and_then(|p| p.page);
        if drawer.is_some() {
            settings.opts.language = 0;
        }
        setup(ctx, settings.opts.reduce_motion);
        let mut s = Self {
            settings,
            preview,
            controls: Controls::default(),
            player: Player::new(),
            media: live.then(Media::new),
            meter: live.then(Meter::new),
            apo: None,
            installed: false,
            cable: None,
            devices: Devices::default(),
            input: 0,
            output: 0,
            cover: None,
            drawer,
            last_page: drawer.unwrap_or(Page::Settings),
            dialog: None,
            tray: if live {
                Tray::new(ctx, settings.opts, icon_data).ok()
            } else {
                None
            },
            hidden: false,
            quitting: false,
            allow: false,
            feedback: None,
            save_at: None,
            apply_at: None,
            job: None,
        };
        if let Err(e) = loaded {
            s.error(e);
        }
        if live && let Err(e) = s.detect() {
            s.error(e);
        }
        s.sync_audio();
        s
    }
    fn detect(&mut self) -> Result<(), String> {
        let dir = apo::config_dir();
        self.installed = dir.is_some();
        if self.cable.is_some() {
            return Ok(());
        }
        self.flush()?;
        let profile = dir.map(|p| Apo::detect(&p)).transpose()?.flatten();
        if let Some(p) = &profile {
            if self
                .apo
                .as_ref()
                .is_some_and(|existing| existing.current() == p.current())
                && self.settings.mix == p.current()
            {
                self.apo = profile;
                return Ok(());
            }
            let mut m = p.current();
            let reset = p.needs_reset();
            m.master = 0;
            if m.drive_version != 4 || !platform::module_ready() {
                m.drive_version = 0;
            }
            self.settings.mix = m;
            if reset {
                self.ask("Сброс системного усилителя",self.settings.opts.t("Поставьте музыку на паузу и убавьте громкость. Убрать усилитель из старого профиля и сохранить EQ? При отмене обработка отключится и плеер закроется.").into(),"Сбросить на 0 дБ",Task::ResetMaster(m));
            }
        } else if self.apo.is_some() {
            self.settings.mix = Mix {
                enabled: false,
                ..Mix::default()
            };
        }
        self.apo = profile;
        self.sync_audio();
        Ok(())
    }
    fn sync_audio(&mut self) {
        let m = self.settings.mix;
        if let Some(c) = &self.cable {
            c.apply(m);
        }
        // A file playing into an APO/cable must not receive a second EQ pass.
        self.player
            .set_mix(if self.apo.is_some() || self.cable.is_some() {
                Mix {
                    enabled: false,
                    ..Mix::default()
                }
            } else {
                m
            });
    }
    fn flush(&mut self) -> Result<(), String> {
        if self.apply_at.take().is_none() {
            return Ok(());
        }
        let Some(profile) = &mut self.apo else {
            return Ok(());
        };
        let m = self.settings.mix;
        let result = if m.uses_system_effect() && !platform::module_ready() {
            Err(self.settings.opts.t("Модуль Sacred Master недоступен. Подключите его заново или отключите усилитель.").into())
        } else {
            profile.apply(m)
        };
        if result.is_err() {
            self.settings.mix = profile.current();
            self.sync_audio();
        }
        result
    }
    fn commit(&mut self, m: Mix) -> Result<(), String> {
        let old = self.settings.mix;
        self.settings.mix = m;
        self.sync_audio();
        self.feedback = None;
        if self.apo.is_some() {
            self.apply_at = Some(Instant::now() + Duration::from_millis(165));
            if !m.enabled || m.master < old.master || !old.enabled {
                self.flush()?;
            }
        }
        self.dirty();
        Ok(())
    }
    fn dirty(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_millis(550));
    }
    fn save(&mut self) -> Result<(), String> {
        if self.save_at.take().is_some() && self.preview.is_none() {
            self.settings
                .save(self.apo.is_some() || self.cable.is_some())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    fn edit(&mut self, mut m: Mix) {
        let current = self.settings.mix;
        if !m.enabled || !current.enabled {
            m.master = 0;
        }
        if self.apo.is_some() && m.master > 0 && m.drive_version != 4 {
            self.toggle_master();
            return;
        }
        if m == current {
            return;
        }
        if current.needs_warning(m, self.apo.is_some()) && self.warn(Task::Edit(m)) {
            return;
        }
        if let Err(e) = self.commit(m) {
            self.error(e);
        }
    }
    fn warn(&mut self, task: Task) -> bool {
        if self.allow || !self.settings.opts.warnings {
            return false;
        }
        let text=self.settings.opts.t("Сначала убавьте громкость колонок или наушников. Усиление может резко поднять уровень звука.\n\nБольше не спрашивать до закрытия приложения?");
        self.ask(
            "Громкость может вырасти",
            text.into(),
            "Разрешить до выхода",
            task,
        );
        self.dialog.as_mut().unwrap().allow = true;
        true
    }
    fn ask(&mut self, title: &str, body: String, ok: &str, task: Task) {
        let opts = self.settings.opts;
        self.dialog = Some(Dialog {
            title: opts.t(title).into(),
            body,
            ok: opts.t(ok).into(),
            task: Some(task),
            allow: false,
        });
    }
    fn error(&mut self, e: String) {
        let o = self.settings.opts;
        self.dialog = Some(Dialog {
            title: o.t("Не удалось выполнить действие").into(),
            body: o.t(&e).into(),
            ok: o.t("Понятно").into(),
            task: None,
            allow: false,
        });
    }
    fn toggle_master(&mut self) {
        if self.apo.is_none() {
            return;
        }
        let mut m = self.settings.mix;
        if !m.enabled {
            m.enabled = true;
            self.edit(m);
        } else if m.drive_version == 4 {
            m.master = 0;
            m.drive_version = 0;
            self.edit(m);
        } else {
            self.ask("Подключить усилитель",self.settings.opts.t("Поставьте музыку на паузу и убавьте громкость. Windows запросит установку Sacred Master 4 для Equalizer APO. Усиление начнётся с 0 дБ.").into(),"Подключить",Task::Master);
        }
    }
    fn perform(&mut self, task: Task) -> Result<(), String> {
        if self.preview.is_some() {
            return Ok(());
        }
        match task {
            Task::Edit(m) => self.commit(m)?,
            Task::ResetMaster(m) => {
                self.commit(m)?;
                self.flush()?;
            }
            Task::Connect if self.apo.is_none() && self.cable.is_none() => {
                let dir = apo::config_dir()
                    .ok_or_else(|| self.settings.opts.t("Equalizer APO не найден").to_string())?;
                let m = Mix {
                    enabled: true,
                    auto: true,
                    master: 0,
                    drive_version: 0,
                    ..self.settings.mix
                };
                let profile = Apo::connect(&dir, m)?;
                self.settings.mix = profile.current();
                self.apo = Some(profile);
                self.sync_audio();
                self.dirty();
            }
            Task::Disconnect => {
                self.apply_at = None;
                if let Some(profile) = &mut self.apo {
                    profile.disconnect()?;
                }
                self.apo = None;
                self.settings.mix = Mix {
                    enabled: false,
                    master: 0,
                    drive_version: 0,
                    ..self.settings.mix
                };
                self.sync_audio();
                self.dirty();
            }
            Task::Install => {
                self.job = Some((
                    Job::Apo,
                    thread::spawn(|| platform::install_apo().map_err(|e| e.to_string())),
                ));
            }
            Task::Master if self.apo.is_some() => {
                self.flush()?;
                let o = self.settings.opts;
                self.job = Some((
                    Job::Master,
                    thread::spawn(move || platform::enable_module(o)),
                ));
            }
            Task::Open(paths) => self.player.open(paths)?,
            Task::Skip(d) => self.player.skip(d)?,
            Task::Toggle => self.player.toggle()?,
            Task::StartCable if self.apo.is_none() && self.cable.is_none() => {
                let (Some(a), Some(b)) = (
                    self.devices.inputs.get(self.input),
                    self.devices.outputs.get(self.output),
                ) else {
                    return Err("VB-CABLE".into());
                };
                let m = Mix {
                    master: 0,
                    enabled: true,
                    auto: true,
                    drive_version: 0,
                    ..self.settings.mix
                };
                self.cable = Some(Cable::start(a, b, m)?);
                self.settings.mix = m;
                self.sync_audio();
                self.dirty();
            }
            Task::Quit => self.quitting = true,
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if self.job.as_ref().is_some_and(|(_, j)| j.is_finished()) {
            let (kind, job) = self.job.take().unwrap();
            job.join().map_err(|_| "Setup")??;
            match kind {
                Job::Apo => self.detect()?,
                Job::Master => self.commit(Mix {
                    drive_version: 4,
                    master: 0,
                    ..self.settings.mix
                })?,
            }
        }
        if self.apply_at.is_some_and(|t| now >= t) {
            self.flush()?;
        }
        if self.save_at.is_some_and(|t| now >= t) {
            self.save()?;
        }
        if self.feedback.is_some_and(|(t, _)| now >= t) {
            self.feedback = None;
        }
        if self.cable.as_ref().is_some_and(Cable::failed) {
            self.stop_cable();
            return Err("VB-CABLE: device disconnected".into());
        }
        self.player.tick()
    }
    fn stop_cable(&mut self) {
        self.cable = None;
        self.settings.mix.master = 0;
        self.sync_audio();
        self.dirty();
    }
    fn close(&mut self, ctx: &Context) {
        if self.job.is_some() {
            ctx.send_viewport_cmd(Window::CancelClose);
            return;
        }
        if !self.quitting {
            if let Err(e) = self.bypass_on_exit() {
                ctx.send_viewport_cmd(Window::CancelClose);
                self.ask("Громкость может вырасти",format!("{}\n{e}",self.settings.opts.t("Не удалось отключить EQ. Повторить запись? При выборе «Нет» обработка может остаться включённой после выхода.")),"Выйти",Task::Quit);
                return;
            }
            self.quitting = true;
        }
        let _ = self.save();
        ctx.send_viewport_cmd(Window::Close);
    }
    fn bypass_on_exit(&mut self) -> Result<(), String> {
        let Some(p) = &mut self.apo else {
            return Ok(());
        };
        // Keep the most recent wheel gesture, but never publish a pending boost on exit.
        if self.apply_at.take().is_some() {
            p.apply(Mix {
                enabled: false,
                master: 0,
                ..self.settings.mix
            })
        } else {
            p.bypass()
        }
    }
    fn header(&mut self, ui: &mut Ui) {
        let o = self.settings.opts;
        if ui
            .interact(rect(0., 0., 811., 47.), Id::new("title"), Sense::drag())
            .drag_started()
        {
            ui.ctx().send_viewport_cmd(Window::StartDrag);
        }
        mark(ui.painter(), 21., 13., 22., None);
        label(ui, 52., 22., "Sacred Equalizer", 15., LIGHT, true);
        label(ui, 177., 22., env!("CARGO_PKG_VERSION"), 11., MUTED, false);
        if button(ui, rect(818., 9., 110., 30.), o.t("Пресеты"), TILE, LIGHT) {
            self.drawer = Some(Page::Presets);
        }
        if icon(ui, 938., 4., "\u{E713}", 16., o.t("Настройки"), CLEAR) {
            self.drawer = Some(Page::Settings);
        }
        if icon(ui, 991., 4., "\u{E921}", 12., o.t("Свернуть в трей"), CLEAR) {
            if let Err(e) = self.flush().and_then(|_| self.save()) {
                self.error(e);
                return;
            }
            self.hidden = self.tray.is_some();
            ui.ctx().send_viewport_cmd(if self.hidden {
                Window::Visible(false)
            } else {
                Window::Minimized(true)
            });
        }
        if icon(ui, 1032., 4., "\u{E8BB}", 12., o.t("Закрыть"), CLEAR) {
            self.close(ui.ctx());
        }
    }
    fn surface(&mut self, ui: &mut Ui) {
        let m = self.settings.mix;
        let o = self.settings.opts;
        self.header(ui);
        let levels = if self.preview.is_some() {
            Preview::signal()
        } else if o.visual == 2 || self.hidden {
            [0.; 40]
        } else if let Some(c) = &mut self.cable {
            c.levels()
        } else if self.player.loaded() {
            self.player.levels()
        } else {
            self.meter.as_ref().map_or([0.; 40], Meter::levels)
        };
        let subtitle = if self.apo.is_none() {
            ""
        } else if !m.enabled {
            "Обработка отключена"
        } else if m.drive_version != 4 {
            "Усилить весь звук  ›"
        } else if m.master == 0 {
            "Без усиления · 0 дБ"
        } else {
            "Усилитель Windows: вкл."
        };
        match self.controls.show(ui, m, &o, levels, o.t(subtitle)) {
            Some(Action::Edit(m)) => self.edit(m),
            Some(Action::Master) => self.toggle_master(),
            None => {}
        }
        if let Err(e) = self.transport(ui) {
            self.error(e);
        }
    }
}
impl eframe::App for Studio {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if self.quitting || ctx.input(|i| i.viewport().close_requested()) {
            self.close(ctx);
            return;
        }
        if let Some(p) = &mut self.preview {
            p.tick(ctx);
        }
        if self.hidden
            && ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, Event::WindowFocused(true)))
            })
        {
            self.hidden = false;
        }
        let size = ctx.content_rect().size() * ctx.zoom_factor();
        let zoom = (size.x / SIZE.x).min(size.y / SIZE.y).min(1.);
        if zoom > 0.2 && (zoom - ctx.zoom_factor()).abs() > 0.002 {
            ctx.set_zoom_factor(zoom);
        }
        if let Err(e) = self.tick() {
            self.error(e);
        }
        let active = !self.hidden && !self.player.loaded();
        if let Some(r) = &self.media {
            r.active(active);
        }
        if let Some(m) = &self.meter {
            m.active(active && self.settings.opts.visual != 2 && self.cable.is_none());
        }
        let busy = self.job.is_some();
        let modal = self.dialog.is_some();
        let open = self.drawer.is_some();
        if !busy
            && !modal
            && !open
            && self.preview.is_none()
            && let Err(e) = self.shortcuts(ctx)
        {
            self.error(e);
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(BASE))
            .show(ctx, |ui| {
                let mut surface = ui.new_child(
                    UiBuilder::new()
                        .id_salt("surface")
                        .max_rect(Rect::from_min_size(Pos2::ZERO, SIZE)),
                );
                if busy || modal || open || self.preview.is_some() {
                    surface.disable();
                }
                self.surface(&mut surface);
                self.drawers(ui);
                self.prompt(ui);
            });
        ctx.request_repaint_after(Duration::from_millis(if self.hidden {
            150
        } else if busy || self.settings.opts.visual != 2 {
            32
        } else {
            120
        }));
    }
}
