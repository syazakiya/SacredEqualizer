use crate::{
    apo::{self, Apo},
    art::*,
    cable::{Cable, Devices},
    controls::{Action, Controls},
    media::Media,
    meter::Meter,
    mix::Mix,
    output::{Effects, Output, Pin, Watch},
    platform,
    player::Player,
    routing::{self, AudioApp, Routes},
    settings::Settings,
    tray::Tray,
    update,
};
use egui::{Context, ViewportCommand as Window, *};
use std::{
    path::PathBuf,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod apps;
mod devices;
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
    Outputs,
    Cable,
}
enum Job {
    Apo,
    UninstallApo,
    CableDownload,
    Master,
}
enum Task {
    Edit(Mix),
    ResetMaster(Mix),
    Reapply,
    RepairReader,
    DownloadUpdate(update::Release),
    Restart(update::Download),
    Install,
    UninstallApo,
    DownloadCable,
    Connect,
    Disconnect,
    Master,
    Open(Vec<PathBuf>),
    Skip(i32),
    Toggle,
    StartCable,
    StopCable { exit: bool },
    RetryCable { exit: bool },
    RetryExit,
    ForceExit,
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
    installed: bool,
    intro: bool,
    unplugged: bool,
    missing_cable: bool,
    reader_preview: bool,
    uninstall_prompt: bool,
    started: Instant,
    requested: bool,
}
impl Preview {
    pub fn parse(args: &[std::ffi::OsString]) -> Option<Self> {
        if args.len() < 2 || args[0] != "--preview" {
            return None;
        }
        let mode = args.get(2).and_then(|s| s.to_str());
        let page = match mode {
            Some("settings") => Some(Page::Settings),
            Some("presets") => Some(Page::Presets),
            Some("windows" | "windows-installed" | "uninstall" | "repair") => Some(Page::Windows),
            Some("about") => Some(Page::About),
            Some("outputs" | "unplugged") => Some(Page::Outputs),
            Some("cable" | "apps" | "apps-missing") => Some(Page::Cable),
            _ => None,
        };
        Some(Self {
            path: args[1].clone().into(),
            page,
            installed: matches!(
                mode,
                Some(
                    "windows-installed"
                        | "uninstall"
                        | "effects-off"
                        | "outputs"
                        | "unplugged"
                        | "repair"
                )
            ),
            intro: mode == Some("intro"),
            unplugged: mode == Some("unplugged"),
            missing_cable: mode == Some("apps-missing"),
            reader_preview: mode == Some("repair"),
            uninstall_prompt: mode == Some("uninstall"),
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
    intro_until: Option<Instant>,
    player: Player,
    media: Option<Media>,
    meter: Option<Meter>,
    endpoint: Output,
    selected: Output,
    outputs: Vec<Output>,
    watch: Option<Watch>,
    check_output_at: Option<Instant>,
    cover: Option<Cover>,
    apo: Option<Apo>,
    installed: bool,
    uncertain_apo: bool,
    reader_missing: bool,
    cable: Option<Cable>,
    routes: Option<Routes>,
    before_apps: Option<(Mix, Option<Apo>)>,
    guard_at: Option<Instant>,
    recovering: bool,
    apps: Vec<AudioApp>,
    manual_choice: bool,
    sessions_failed: bool,
    refresh_at: Option<Instant>,
    devices: Devices,
    input: usize,
    output: usize,
    drawer: Option<Page>,
    last_page: Page,
    dialog: Option<Dialog>,
    tray: Option<Tray>,
    minimized: bool,
    quitting: bool,
    force_exit: bool,
    allow: bool,
    feedback: Option<(Instant, bool)>,
    save_at: Option<Instant>,
    unsaved: bool,
    protect_settings: bool,
    apply_at: Option<Instant>,
    retry_until: Instant,
    route_revision: u64,
    sent_until: Option<Instant>,
    job: Option<(Job, JoinHandle<Result<(), String>>)>,
    update_job: Option<JoinHandle<Result<update::Response, String>>>,
    restart: Option<update::Download>,
}
impl Studio {
    pub fn new(ctx: &Context, icon_data: IconData, preview: Option<Preview>) -> Self {
        let live = preview.is_none();
        let loaded = if live {
            Settings::load()
        } else {
            Ok(Settings::default())
        };
        let mut settings = loaded.as_ref().cloned().unwrap_or_default();
        settings.opts.reduce_motion = !live || !platform::animations();
        let drawer = preview.as_ref().and_then(|p| p.page);
        if drawer.is_some() {
            settings.opts.language = 0;
        }
        setup(ctx, settings.opts.reduce_motion);
        let endpoint = if live {
            Output::default()
        } else {
            Output {
                id: "preview".into(),
                name: "Наушники (USB Audio Device)".into(),
                effects: if preview.as_ref().is_some_and(|p| p.installed) {
                    Effects::Disabled
                } else {
                    Effects::Registered
                },
            }
        };
        let outputs = if live {
            Vec::new()
        } else {
            vec![
                endpoint.clone(),
                Output {
                    id: "speakers".into(),
                    name: "Динамики (Realtek Audio)".into(),
                    effects: Effects::Registered,
                },
            ]
        };
        let mut s = Self {
            intro_until: None,
            selected: endpoint.clone(),
            outputs,
            watch: live.then(|| Watch::new(ctx.clone()).ok()).flatten(),
            endpoint,
            check_output_at: live.then(|| Instant::now() + Duration::from_secs(1)),
            installed: preview.as_ref().is_some_and(|p| p.installed),
            preview,
            controls: Controls::default(),
            player: Player::new(),
            media: live.then(Media::new),
            meter: live.then(|| {
                let ctx = ctx.clone();
                Meter::new(move || ctx.request_repaint())
            }),
            apo: None,
            uncertain_apo: false,
            reader_missing: false,
            cable: None,
            routes: None,
            before_apps: None,
            guard_at: None,
            recovering: false,
            apps: Vec::new(),
            manual_choice: false,
            sessions_failed: false,
            refresh_at: None,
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
            settings,
            minimized: false,
            quitting: false,
            force_exit: false,
            allow: false,
            feedback: None,
            save_at: None,
            unsaved: false,
            protect_settings: loaded.is_err(),
            apply_at: None,
            retry_until: Instant::now(),
            route_revision: 0,
            sent_until: None,
            job: None,
            update_job: None,
            restart: None,
        };
        if let Err(e) = loaded {
            s.error(e);
        }
        if live && let Err(e) = s.detect() {
            s.error(e);
        }
        if s.preview.as_ref().is_some_and(|p| p.uninstall_prompt) {
            s.ask_uninstall();
        }
        if s.preview.as_ref().is_some_and(|p| p.reader_preview) {
            s.reader_missing = true;
        }
        if s.preview.as_ref().is_some_and(|p| p.unplugged) {
            s.settings.output = Some(Pin {
                id: "offline".into(),
                name: "Наушники Bluetooth".into(),
            });
            s.selected = Output::default();
        }
        if !live && drawer == Some(Page::Cable) {
            s.apps = ["Spotify", "Discord", "chrome", "Яндекс Музыка", "Telegram"]
                .into_iter()
                .map(|name| AudioApp::offline(&format!(r"C:\Demo\{name}.exe")))
                .collect();
            s.settings.programs = vec![s.apps[0].path().into(), s.apps[3].path().into()];
        }
        if s.dialog.is_none()
            && ((live && !s.settings.opts.reduce_motion)
                || s.preview.as_ref().is_some_and(|p| p.intro))
        {
            s.intro_until = Some(Instant::now() + Duration::from_millis(820));
        }
        s.sync_audio();
        s
    }
    fn detect(&mut self) -> Result<(), String> {
        self.check_output()?;
        let dir = apo::config_dir();
        let installed = dir.is_some() || platform::apo_registered();
        self.refresh_profile(dir, installed)
    }
    fn check_output(&mut self) -> Result<(), String> {
        if self.check_output_at.is_none() {
            return Ok(());
        }
        self.check_output_at = Some(Instant::now() + Duration::from_secs(1));
        let events = self
            .watch
            .as_ref()
            .map(|w| w.take(&self.endpoint.id, &self.selected.id))
            .unwrap_or_default();
        self.refresh_outputs(events.default_changed, events.lost)
    }
    fn refresh_outputs(&mut self, default_changed: bool, lost: bool) -> Result<(), String> {
        let next = Output::read();
        if self.settings.output.is_some() || self.drawer == Some(Page::Outputs) {
            self.outputs = Output::scan().unwrap_or_default();
        }
        self.update_route(next, default_changed, lost || self.player.output_failed())
    }
    fn choose_output(&mut self, pin: Option<Pin>) -> Result<(), String> {
        if self.settings.output == pin {
            return Ok(());
        }
        self.settings.output = pin;
        self.dirty();
        if self.check_output_at.is_some() {
            self.check_output()
        } else {
            self.update_route(self.endpoint.clone(), false, false)
        }
    }
    #[cfg(test)]
    fn observe_output(&mut self, next: Output) -> Result<(), String> {
        self.update_route(next, false, false)
    }
    fn update_route(
        &mut self,
        next: Output,
        default_changed: bool,
        lost: bool,
    ) -> Result<(), String> {
        let selected = next.select(self.settings.output.as_ref(), &self.outputs);
        let system_changed = default_changed || self.endpoint.changed(&next);
        let invalidated = lost || (default_changed && self.settings.output.is_none());
        let changed = invalidated || self.selected.changed(&selected);
        self.endpoint = next;
        if changed {
            self.player.route_to(&selected.id, invalidated);
            if let Some(meter) = &mut self.meter {
                meter.follow("");
            }
        }
        self.selected = selected;
        if !(changed || system_changed && self.apo.is_some()) {
            return Ok(());
        }
        // A pending gesture or a confirmation belongs to the previous output.
        self.route_revision = self.route_revision.wrapping_add(1);
        self.sent_until = None;
        self.allow = false;
        self.controls = Controls::default();
        let pending = self.dialog.as_ref().and_then(|d| d.task.as_ref());
        if matches!(pending, Some(Task::Edit(m)) if m.enabled)
            || matches!(
                pending,
                Some(
                    Task::Open(_)
                        | Task::Skip(_)
                        | Task::Toggle
                        | Task::Master
                        | Task::Connect
                        | Task::StartCable
                        | Task::Reapply
                        | Task::RepairReader
                )
            )
        {
            self.dialog = None;
        }
        let Some(profile) = self.apo.as_mut() else {
            self.settings.mix.master = 0;
            self.sync_audio();
            return Ok(());
        };
        let queued = self.apply_at.take().is_some();
        if self.uncertain_apo
            || matches!(
                self.dialog.as_ref().and_then(|d| d.task.as_ref()),
                Some(Task::ResetMaster(_))
            )
        {
            return Ok(());
        }
        let live = profile.current();
        // Discard queued active edits. Only remove a boost started in this
        // session; never publish a new curve or re-enable a bypassed profile.
        if queued {
            self.settings.mix = live;
        }
        if live.uses_system_effect() {
            let zero = Mix { master: 0, ..live };
            let result = profile.apply(zero);
            self.settings.mix = profile.current();
            if let Err(error) = result {
                self.uncertain_apo = true;
                return Err(error);
            }
        }
        Ok(())
    }
    fn boost_blocker(&self) -> Option<&'static str> {
        if self.uncertain_apo {
            return Some("Проверьте профиль APO");
        }
        if self.reader_missing && self.cable.is_none() {
            return Some("Восстановить доступ APO");
        }
        // The shared profile also affects the default device, even when
        // the local player is pinned to a different endpoint.
        self.endpoint.warning().or_else(|| self.selected.warning())
    }
    fn refresh_profile(&mut self, dir: Option<PathBuf>, installed: bool) -> Result<(), String> {
        self.installed = installed;
        if self.cable.is_some() {
            return Ok(());
        }
        // An uninstaller can remove config.txt while a dial edit is queued.
        // Discard the queued write before touching the old profile.
        let Some(dir) = dir else {
            self.uncertain_apo = installed;
            if self.apo.is_some() {
                self.leave_system_eq();
            } else {
                self.sync_audio();
            }
            return Ok(());
        };
        self.flush()?;
        let was_uncertain = self.uncertain_apo;
        let profile = match Apo::detect(&dir) {
            Ok(profile) => {
                self.uncertain_apo = false;
                profile
            }
            Err(e) => {
                self.uncertain_apo = true;
                self.sync_audio();
                return Err(e);
            }
        };
        self.reader_missing = profile.as_ref().is_some_and(Apo::missing_reader);
        if let Some(p) = &profile {
            if !was_uncertain
                && self
                    .apo
                    .as_ref()
                    .is_some_and(|existing| existing.unchanged(p))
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
                self.ask("Сброс системного усилителя",self.settings.opts.t("Поставьте музыку на паузу и убавьте громкость. Убрать усилитель из старого профиля и сохранить EQ? При отмене обработка отключится и плеер закроется.").into(),"Сбросить до 0 дБ",Task::ResetMaster(m));
            }
        } else if self.apo.is_some() {
            self.leave_system_eq();
            return Ok(());
        }
        self.apo = profile;
        self.sync_audio();
        Ok(())
    }
    fn leave_system_eq(&mut self) {
        self.reader_missing = false;
        self.apply_at = None;
        self.apo = None;
        self.settings.mix = Mix {
            enabled: false,
            master: 0,
            drive_version: 0,
            held_db: 0,
            ..self.settings.mix
        };
        self.sync_audio();
        self.dirty();
    }
    fn sync_audio(&mut self) {
        let m = self.settings.mix;
        if let Some(c) = &self.cable
            && !self.recovering
        {
            c.apply(m);
        }
        // Player checks its actual output before bypassing local DSP for a cable.
        self.player.set_mix(
            if self.apo.is_some() || self.uncertain_apo || self.cable.is_some() {
                Mix {
                    enabled: false,
                    ..Mix::default()
                }
            } else {
                m
            },
            self.cable.as_ref().map(|c| &c.source),
        );
    }
    fn flush(&mut self) -> Result<(), String> {
        if self.apply_at.is_some() && self.settings.mix.enabled {
            self.check_output()?;
        }
        if self.apply_at.take().is_none() {
            return Ok(());
        }
        let blocker = self.boost_blocker();
        let Some(profile) = &mut self.apo else {
            return Ok(());
        };
        let m = self.settings.mix;
        let result = if m.uses_system_effect()
            && let Some(reason) = blocker
        {
            Err(reason.to_owned())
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
        self.sent_until = None;
        let old = self.settings.mix;
        self.settings.mix = m;
        self.sync_audio();
        self.feedback = None;
        if self.apo.is_some() {
            self.retry_until = Instant::now() + Duration::from_millis(640);
            self.apply_at = Some(Instant::now() + Duration::from_millis(165));
            if !m.enabled || m.master < old.master || !old.enabled {
                self.flush()?;
            }
        }
        self.dirty();
        Ok(())
    }
    fn dirty(&mut self) {
        self.unsaved = true;
        self.save_at = Some(Instant::now() + Duration::from_millis(550));
    }
    fn save(&mut self) -> Result<(), String> {
        self.save_at = None;
        if self.unsaved && self.preview.is_none() {
            if self.protect_settings {
                Settings::backup_unreadable().map_err(|e| e.to_string())?;
                self.protect_settings = false;
            }
            self.settings
                .save(self.apo.is_some() || self.cable.is_some())
                .map_err(|e| e.to_string())?;
            self.unsaved = false;
        }
        Ok(())
    }
    fn edit(&mut self, mut m: Mix) {
        if self.recovering {
            self.request_stop(false);
            return;
        }
        let current = self.settings.mix;
        if self.reader_missing
            && self.apo.is_some()
            && m.enabled
            && !(m.master == 0 && current.master > 0)
        {
            self.ask_repair();
            return;
        }
        if !m.enabled || !current.enabled {
            m.master = 0;
        }
        if self.apo.is_some()
            && m.master > 0
            && let Some(message) = self.boost_blocker()
        {
            self.error(message.to_owned());
            return;
        }
        if self.apo.is_some() && m.master > 0 && m.drive_version != 4 {
            self.toggle_master();
            return;
        }
        if m == current {
            return;
        }
        let system = self.apo.is_some();
        m = current.protect_cut(m, system);
        // Several small wheel changes may be coalesced into a single large
        // change by the profile writer. Compare with the published mix too.
        let live_risk = self.apo.as_ref().is_some_and(|profile| {
            let live = profile.current();
            m.held_db = m.held_db.max(live.protect_cut(m, true).held_db);
            live.needs_warning(m, true)
        });
        if !m.enabled {
            // Never send an active edit behind the power-off confirmation.
            self.apply_at = None;
        }
        if (current.needs_warning(m, self.apo.is_some()) || live_risk) && self.warn(Task::Edit(m)) {
            if !m.enabled
                && let Some(profile) = &self.apo
            {
                self.settings.mix = profile.current();
            }
            return;
        }
        if let Err(e) = self.commit(m) {
            self.error(e);
        }
    }
    fn release_headroom(&mut self) -> Result<(), String> {
        if self.reader_missing && self.apo.is_some() {
            self.ask_repair();
            return Ok(());
        }
        self.flush()?;
        let mut m = self.settings.mix;
        if m.enabled && m.held_db > 0 {
            m.held_db = (m.held_db - 2).max(0);
            self.commit(m)?;
            self.flush()?;
        }
        Ok(())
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
    fn ask_uninstall(&mut self) {
        let o = self.settings.opts;
        self.ask(
            "Удалить Equalizer APO?",
            format!("{}\n\n{}", o.t("Убавьте громкость и поставьте музыку на паузу."),
                o.t("Удаление отключит все фильтры APO для всех приложений. Откроется мастер удаления или список приложений Windows. Может потребоваться перезагрузка.")),
            "Продолжить удаление",
            Task::UninstallApo,
        );
    }
    fn ask_repair(&mut self) {
        let o = self.settings.opts;
        self.ask("Восстановить доступ APO", format!("{}\n\n{}",o.t("Убавьте громкость и поставьте музыку на паузу."),o.t("Sacred выключит EQ, сбросит Master до 0 дБ и разрешит LOCAL SERVICE только чтение SacredEqualizer.txt. Включите EQ вручную после проверки.")), "Применить",Task::RepairReader);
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
        } else if let Some(message) = self.boost_blocker() {
            self.error(message.to_owned());
        } else {
            self.ask("Подключить усилитель",self.settings.opts.t("Поставьте музыку на паузу и убавьте громкость. Windows запросит установку Sacred Master 4 для Equalizer APO. Усиление начнётся с 0 дБ.").into(),"Подключить",Task::Master);
        }
    }
    fn perform(&mut self, task: Task) -> Result<(), String> {
        if self.preview.is_some() {
            return Ok(());
        }
        if matches!(
            task,
            Task::Open(_)
                | Task::Skip(_)
                | Task::Toggle
                | Task::Reapply
                | Task::RepairReader
                | Task::Master
                | Task::Connect
                | Task::StartCable
        ) || matches!(task, Task::Edit(m) if m.enabled)
        {
            let revision = self.route_revision;
            self.check_output()?;
            if revision != self.route_revision {
                return Ok(());
            }
        }
        if matches!(task, Task::Open(_) | Task::Skip(_) | Task::Toggle) {
            if self
                .cable
                .as_ref()
                .is_some_and(|c| c.source_id.eq_ignore_ascii_case(&self.selected.id))
            {
                return Err(routing::BUSY.into());
            }
            if self.selected.id.is_empty() {
                return Err("Нет устройства вывода.".into());
            }
            if self.uncertain_apo && self.apo.as_ref().is_some_and(Apo::needs_reset) {
                return Err("Проверьте профиль APO".into());
            }
        }
        match task {
            Task::DownloadUpdate(release) if self.cable.is_none() => {
                self.update_job = Some(thread::spawn(move || release.download()));
            }
            Task::Restart(download) if self.cable.is_none() => {
                self.restart = Some(download);
                self.quitting = true;
            }
            Task::RepairReader
                if self.reader_missing && !self.uncertain_apo && self.cable.is_none() =>
            {
                self.apply_at = None;
                self.allow = false;
                let profile = self.apo.as_mut().ok_or("Профиль не подключён")?;
                let result = profile.repair_reader();
                self.settings.mix = profile.current();
                self.reader_missing = profile.missing_reader();
                self.sync_audio();
                self.dirty();
                result?;
                self.drawer = Some(Page::Windows);
            }
            Task::Reapply => {
                if let Some(reason) = self.boost_blocker() {
                    return Err(reason.into());
                }
                if self.apply_at.is_some() || !self.settings.mix.enabled {
                    return Err("Проверьте профиль APO".into());
                }
                let profile = self.apo.as_mut().ok_or("Профиль не подключён")?;
                let result = profile.reapply_zero();
                self.settings.mix = profile.current();
                result?;
                self.sent_until = Some(Instant::now() + Duration::from_secs(3));
                self.dirty();
            }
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
                self.reader_missing = profile.missing_reader();
                self.settings.mix = profile.current();
                self.apo = Some(profile);
                self.sync_audio();
                self.dirty();
            }
            Task::Disconnect => {
                if let Some(profile) = &mut self.apo {
                    profile.disconnect()?;
                }
                self.leave_system_eq();
            }
            Task::UninstallApo if self.installed && self.job.is_none() && self.cable.is_none() => {
                // Leave the profile linked if the user cancels UAC or the wizard.
                self.job = Some((Job::UninstallApo, thread::spawn(platform::uninstall_apo)));
            }
            Task::Install => {
                self.job = Some((
                    Job::Apo,
                    thread::spawn(|| platform::install_apo().map_err(|e| e.to_string())),
                ));
            }
            Task::DownloadCable if self.cable.is_none() => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(platform::CABLE_ZIP)
                    .add_filter("VB-CABLE", &["zip"])
                    .save_file()
                {
                    self.job = Some((
                        Job::CableDownload,
                        thread::spawn(move || {
                            platform::download_cable(&path).map_err(|e| e.to_string())
                        }),
                    ));
                }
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
            Task::StartCable if self.cable.is_none() => self.start_apps()?,
            Task::StopCable { exit } => self.finish_stop(exit),
            Task::RetryCable { exit } => self.request_stop(exit),
            Task::RetryExit => self.quitting = true,
            Task::ForceExit => {
                self.force_exit = true;
                self.quitting = true;
            }
            _ => {}
        }
        Ok(())
    }
    fn pending_apply(&self) -> Option<Instant> {
        if matches!(self.job, Some((Job::UninstallApo, _)))
            || matches!(
                self.dialog.as_ref().and_then(|d| d.task.as_ref()),
                Some(Task::RetryExit | Task::Disconnect | Task::UninstallApo)
            )
        {
            None
        } else {
            self.apply_at
        }
    }
    fn apply_due(&mut self) {
        let now = Instant::now();
        if self.quitting || !self.pending_apply().is_some_and(|at| now >= at) {
            return;
        }
        let requested = self.settings.mix;
        let revision = self.route_revision;
        if let Err(e) = self.flush() {
            if e == apo::BUSY
                && requested.enabled
                && now < self.retry_until
                && revision == self.route_revision
                && !self.uncertain_apo
            {
                // Only this one pending slot can be retried. A new edit,
                // power-off, output change or exit supersedes it immediately.
                self.settings.mix = requested;
                self.apply_at = Some(now + Duration::from_millis(45));
            } else {
                self.error(e);
            }
        }
    }
    fn tick(&mut self) -> Result<(), String> {
        let now = Instant::now();
        if self.dialog.is_none()
            && self
                .update_job
                .as_ref()
                .is_some_and(|job| job.is_finished())
        {
            let response = self
                .update_job
                .take()
                .unwrap()
                .join()
                .map_err(|_| "Не удалось обновить")??;
            let o = self.settings.opts;
            match response {
                update::Response::Current => self.dialog=Some(Dialog { title:o.t("Проверить обновления").into(),body:o.t("Установлена актуальная версия.").into(),ok:o.t("Понятно").into(),task:None,allow:false }),
                update::Response::Available(r) => self.ask("Обновить",o.t("Доступна версия {0}").replace("{0}",&r.tag),"Обновить",Task::DownloadUpdate(r)),
                update::Response::Ready(download) => self.ask("Обновление готово",format!("{}\n\n{}",o.t("Убавьте громкость и поставьте музыку на паузу."),o.t("Версия {0} проверена. Перезапустить Sacred Equalizer для установки? Локальное воспроизведение остановится. Настройки и пресеты сохранятся.").replace("{0}",&download.release.tag)),"Перезапустить",Task::Restart(download)),
            }
        }
        let events = self
            .watch
            .as_ref()
            .map(|w| w.take(&self.endpoint.id, &self.selected.id))
            .unwrap_or_default();
        if self
            .check_output_at
            .is_some_and(|at| now >= at || events.refresh || self.player.output_failed())
        {
            self.check_output_at = Some(now + Duration::from_secs(1));
            self.refresh_outputs(events.default_changed, events.lost)?;
        }
        if self.refresh_at.is_some_and(|at| now >= at) {
            self.refresh_at = None;
            if self.job.is_none()
                && self.dialog.is_none()
                && self.preview.is_none()
                && self.cable.is_none()
            {
                match self.drawer {
                    Some(Page::Cable) if self.media.is_some() => self.scan_devices()?,
                    // NSIS can hand off to a second process. Recheck on return
                    // from that wizard or from Windows Apps settings as well.
                    Some(Page::Windows) => self.detect()?,
                    _ => {}
                }
            }
        }
        if self.job.as_ref().is_some_and(|(_, j)| j.is_finished()) {
            let (kind, job) = self.job.take().unwrap();
            let result = job.join().map_err(|_| "Setup")?;
            match kind {
                Job::UninstallApo => {
                    self.detect()?;
                    result?;
                }
                Job::Apo => {
                    result?;
                    self.detect()?;
                }
                Job::CableDownload => {
                    result?;
                    let o = self.settings.opts;
                    self.dialog=Some(Dialog {title:"VB-CABLE · SHA-256 OK".into(),body:o.t("Распакуйте ZIP. Запустите VBCABLE_Setup_x64.exe от администратора, нажмите Install Driver и перезагрузите ПК.").into(),ok:o.t("Понятно").into(),task:None,allow:false});
                }
                Job::Master => {
                    result?;
                    self.commit(Mix {
                        drive_version: 4,
                        master: 0,
                        ..self.settings.mix
                    })?;
                }
            }
        }
        if self.save_at.is_some_and(|t| now >= t) {
            self.save()?;
        }
        if self.feedback.is_some_and(|(t, _)| now >= t) {
            self.feedback = None;
        }
        if self.sent_until.is_some_and(|t| now >= t) {
            self.sent_until = None;
        }
        if self.guard_at.is_some_and(|at| now >= at) && !self.recovering {
            self.guard_at = Some(now + Duration::from_millis(300));
            if let Err(error) = self.check_isolation() {
                self.request_stop(false);
                if self.dialog.is_none() {
                    return Err(error);
                }
            }
        }
        if !self.recovering && self.cable.as_ref().is_some_and(Cable::take_failure) {
            self.request_stop(false);
            if self.dialog.is_none() {
                return Err("Проверьте выбранные устройства.".into());
            }
        }
        self.player.tick()
    }
    fn request_stop(&mut self, exit: bool) {
        let o = self.settings.opts;
        if let Some(routes) = &mut self.routes {
            self.guard_at = None;
            self.recovering = true;
            if let Some(c) = &self.cable {
                c.silence();
            }
            self.settings.mix.enabled = false;
            self.settings.mix.master = 0;
            if let Err(e) = routes.restore() {
                let message = format!("{}\n\n{}", routes.pending_names(), o.t(&e));
                self.ask(
                    "EQ для приложений",
                    message,
                    "Повторить",
                    Task::RetryCable { exit },
                );
            } else {
                self.finish_stop(exit);
            }
        } else {
            self.ask("Звук приложения",o.t("В микшере Windows верните приложению выход «По умолчанию», иначе после остановки пропадёт звук.").into(),if exit{"Выйти"}else{"Остановить"},Task::StopCable{exit});
        }
    }
    fn finish_stop(&mut self, exit: bool) {
        self.routes = None;
        self.cable = None;
        self.guard_at = None;
        self.recovering = false;
        if let Some((before, apo)) = self.before_apps.take() {
            self.settings.mix = before;
            self.apo = apo;
        }
        self.settings.mix.master = 0;
        self.allow = false;
        self.sync_audio();
        self.dirty();
        self.quitting = exit;
    }
    fn close(&mut self, ctx: &Context) {
        if self.job.is_some() {
            ctx.send_viewport_cmd(Window::CancelClose);
            return;
        }
        if !self.force_exit {
            self.quitting = false;
            if self.cable.is_some() {
                self.request_stop(true);
                if self.cable.is_some() {
                    ctx.send_viewport_cmd(Window::CancelClose);
                    return;
                }
                self.quitting = false;
            }
            if let Err(e) = self.save() {
                self.exit_error(ctx, "Не удалось сохранить настройки.", e);
                return;
            }
            if let Err(e) = self.bypass_on_exit() {
                self.exit_error(
                    ctx,
                    "Не удалось отключить EQ. При выходе эффект может остаться включённым.",
                    e,
                );
                return;
            }
        } else {
            let _ = self.save();
            let _ = self.bypass_on_exit();
        }
        if let Some(download) = self.restart.take()
            && let Err(error) = download.restart()
        {
            ctx.send_viewport_cmd(Window::CancelClose);
            self.quitting = false;
            if let Some(profile) = &self.apo {
                self.settings.mix = profile.current();
            }
            self.error(error);
            return;
        }
        self.quitting = true;
        ctx.send_viewport_cmd(Window::Close);
    }
    fn exit_error(&mut self, ctx: &Context, key: &str, error: String) {
        self.restart = None;
        ctx.send_viewport_cmd(Window::CancelClose);
        self.ask(
            "Не удалось выполнить действие",
            format!("{}\n{error}", self.settings.opts.t(key)),
            "Повторить",
            Task::RetryExit,
        );
    }
    fn bypass_on_exit(&mut self) -> Result<(), String> {
        let Some(p) = &mut self.apo else {
            return Ok(());
        };
        // Keep the most recent wheel gesture, but never publish a pending boost on exit.
        self.apply_at = None;
        if self.settings.mix != p.current() {
            p.apply(Mix {
                enabled: false,
                master: 0,
                ..self.settings.mix
            })?;
            Ok(())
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
        self.output_button(ui);
        if self.cable.is_some() && self.drawer.is_none() {
            let text = format!(
                "{}  ·  {}  ›",
                o.t("EQ для приложений"),
                self.routes.as_ref().map_or_else(
                    || o.t("Микшер Windows").to_owned(),
                    |r| r.apps.len().to_string()
                )
            );
            if button(ui, rect(506., 9., 292., 30.), &text, CLEAR, o.accent()) {
                self.drawer = Some(Page::Cable);
            }
        }
        if self.installed
            && self.cable.is_none()
            && self.drawer.is_none()
            && let Some(message) = self.boost_blocker()
        {
            let warning = format!("{}  ›", o.t(message));
            if button(
                ui,
                rect(506., 9., 292., 30.),
                &warning,
                CLEAR,
                Color32::from_rgb(255, 176, 119),
            ) {
                self.drawer = Some(
                    if !self.reader_missing
                        && self.endpoint.warning().is_none()
                        && self.selected.warning().is_some()
                    {
                        Page::Outputs
                    } else {
                        Page::Windows
                    },
                );
            }
        }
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
            ui.ctx().send_viewport_cmd(Window::Minimized(true));
        }
        if icon(ui, 1032., 4., "\u{E8BB}", 12., o.t("Закрыть"), CLEAR) {
            self.close(ui.ctx());
        }
    }
    fn surface(&mut self, ui: &mut Ui) {
        let m = self.settings.mix;
        let o = self.settings.opts;
        self.header(ui);
        let levels = if self.intro_until.is_some()
            || self.update_job.is_some()
            || (self.selected.id.is_empty() && self.cable.is_none())
        {
            [0.; 40]
        } else if self.preview.is_some() {
            Preview::signal()
        } else if o.visual == 2 {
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
        if m.enabled && m.held_db > 0 {
            let text = format!(
                "{} −{} {}  ·  {} +{} {}",
                o.t("Компенсация:"),
                m.held_db,
                o.t("дБ"),
                o.t("Вернуть"),
                m.held_db.min(2),
                o.t("дБ")
            );
            if button(ui, rect(384., 251., 312., 28.), &text, TILE, LIGHT)
                && let Err(e) = self.release_headroom()
            {
                self.error(e);
            }
        }
        if let Err(e) = self.transport(ui) {
            self.error(e);
        }
    }

    fn schedule(&self, ctx: &Context) {
        // The analyzer schedules its own next tick while bars are moving.
        // Keep only the transport and background work on a periodic timer.
        let poll = if (self.player.loaded() && !self.player.waiting())
            || self.cable.is_some()
            || self.job.is_some()
            || self.update_job.is_some()
        {
            Some(if self.minimized { 100 } else { 32 })
        } else if !self.minimized {
            Some(120)
        } else {
            None
        };
        let now = Instant::now();
        let next = [
            poll.map(|ms| now + Duration::from_millis(ms)),
            self.pending_apply(),
            self.save_at,
            self.refresh_at,
            self.check_output_at.filter(|_| {
                !self.minimized || self.settings.mix.master > 0 || self.player.loaded()
            }),
            self.feedback.map(|(t, _)| t),
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(next) = next {
            repaint_after(ctx, next.saturating_duration_since(now));
        }
    }
}
impl eframe::App for Studio {
    fn raw_input_hook(&mut self, _: &Context, input: &mut RawInput) {
        // egui uses the GPU texture limit as the width of its font atlas.
        // This fixed-size UI only uploads glyphs and 128 px album covers.
        if let Some(side) = &mut input.max_texture_side {
            *side = (*side).min(2048);
        }
    }

    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if self.minimized != minimized {
            self.minimized = minimized;
            if self.tray.is_some() {
                crate::tray::taskbar_button(frame, !minimized);
            }
            if minimized {
                self.cover = None;
                self.controls = Controls::default();
            }
        }
        if self.quitting || ctx.input(|i| i.viewport().close_requested()) {
            self.close(ctx);
            if self.minimized && !self.quitting {
                crate::tray::show(ctx);
            }
            return;
        }
        if let Some(p) = &mut self.preview {
            p.tick(ctx);
        }
        if ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::WindowFocused(true)))
        }) {
            self.refresh_at = Some(Instant::now() + Duration::from_millis(350));
            if self.check_output_at.is_some() {
                self.check_output_at = Some(Instant::now());
            }
        }
        let had_dialog = self.dialog.is_some();
        if self.update_job.is_some()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.update_job = None;
        }
        if let Err(e) = self.tick() {
            self.error(e);
        }
        if let Some(end) = self.intro_until {
            if Instant::now() >= end
                || self.dialog.is_some()
                || self.minimized
                || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                self.intro_until = None;
            } else {
                repaint_after(ctx, Duration::from_millis(16));
            }
        }
        let active = self.intro_until.is_none() && !self.minimized && !self.player.loaded();
        if let Some(r) = &self.media {
            r.active(active);
        }
        if let Some(m) = &mut self.meter {
            m.follow(
                if active && self.settings.opts.visual != 2 && self.cable.is_none() {
                    &self.selected.id
                } else {
                    ""
                },
            );
        }
        if self.minimized {
            self.apply_due();
            if !had_dialog && self.dialog.is_some() {
                crate::tray::show(ctx);
            }
            self.schedule(ctx);
            return;
        }
        let size = ctx.content_rect().size() * ctx.zoom_factor();
        let zoom = (size.x / SIZE.x).min(size.y / SIZE.y).min(1.);
        if zoom > 0.2 && (zoom - ctx.zoom_factor()).abs() > 0.002 {
            ctx.set_zoom_factor(zoom);
        }
        let busy = self.job.is_some() || self.intro_until.is_some() || self.update_job.is_some();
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
        // Process clicks (especially power-off / X) before a write whose
        // deadline happened to fall in this frame.
        self.apply_due();
        self.schedule(ctx);
    }
}
