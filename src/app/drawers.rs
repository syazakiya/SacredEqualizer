use super::*;
use crate::{
    mix::NAMES,
    settings::{COLORS, LANGS},
};

pub(super) fn selected(on: bool, accent: Color32) -> (Color32, Color32) {
    if on { (accent, BASE) } else { (TILE, LIGHT) }
}
impl Studio {
    pub(super) fn drawers(&mut self, ui: &mut Ui) {
        let o = self.settings.opts;
        let t = ui.ctx().animate_bool_with_time_and_easing(
            Id::new("drawer"),
            self.drawer.is_some(),
            if o.reduce_motion { 0. } else { 0.19 },
            |f| 1. - (1. - f).powi(3),
        );
        if t <= 0. {
            return;
        }
        let page = self.drawer.unwrap_or(self.last_page);
        self.last_page = page;
        let mut panel = ui.new_child(
            UiBuilder::new()
                .id_salt(page)
                .max_rect(Rect::from_min_size(Pos2::ZERO, SIZE)),
        );
        let ui = &mut panel;
        if self.dialog.is_some()
            || self.job.is_some()
            || self.update_job.is_some()
            || self.drawer.is_none()
            || self.preview.is_some()
        {
            ui.disable();
        }
        let left = 1080. - 370. * t;
        ui.painter().rect_filled(
            rect(0., 0., 1080., 628.),
            0.,
            Color32::from_black_alpha((136. * t) as u8),
        );
        ui.painter().rect_filled(
            rect(left, 0., 370., 628.),
            0.,
            Color32::from_rgb(22, 24, 30),
        );
        let back = match page {
            Page::Settings | Page::Presets | Page::Outputs => None,
            _ => Some(Page::Settings),
        };
        let x = left + 24.;
        let title = match page {
            Page::Settings => "Настройки",
            Page::Presets => "Пресеты",
            Page::Languages => "Язык",
            Page::About => "О приложении",
            Page::Windows => "EQ Windows",
            Page::Outputs => "Выход плеера",
            Page::Cable => "EQ для приложений",
        };
        label(ui, x, 37., o.t(title), 21., LIGHT, true);
        if icon(ui, left + 312., 17., "\u{E8BB}", 13., o.t("Закрыть"), CLEAR)
            || ui
                .interact(rect(0., 0., left, 628.), Id::new("shade"), Sense::click())
                .clicked()
        {
            self.drawer = None;
        }
        if ui.is_enabled() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.drawer = back;
        }
        let prev = self.settings.clone();
        match page {
            Page::Settings => self.settings_page(ui, x),
            Page::Outputs => {
                if let Err(e) = self.outputs_page(ui, x) {
                    self.error(e);
                }
            }
            Page::Presets => self.presets(ui, x),
            Page::Windows => {
                if let Err(e) = self.windows(ui, x) {
                    self.error(e);
                }
            }
            Page::Cable => {
                if let Err(e) = self.virtual_device(ui, x) {
                    self.error(e);
                }
            }
            Page::Languages => {
                for (row, i) in [1, 0, 2, 3, 4, 5].into_iter().enumerate() {
                    let (bg, fg) = selected(i == o.language, o.accent());
                    if button(
                        ui,
                        rect(x, 88. + row as f32 * 63., 322., 50.),
                        LANGS[i],
                        bg,
                        fg,
                    ) {
                        self.settings.opts.language = i;
                        self.drawer = back;
                        if let Some(tray) = &self.tray {
                            tray.localize(self.settings.opts);
                        }
                    }
                }
            }
            Page::About => {
                mark(ui.painter(), x, 100., 62., None);
                label(ui, x + 77., 116., "Sacred Equalizer", 21., LIGHT, true);
                label(
                    ui,
                    x + 77.,
                    145.,
                    &format!(
                        "{} · Rust",
                        o.t("Версия {0}").replace("{0}", env!("CARGO_PKG_VERSION"))
                    ),
                    14.,
                    MUTED,
                    false,
                );
                if button(
                    ui,
                    rect(x, 194., 322., 40.),
                    o.t("Проверить обновления"),
                    o.accent(),
                    BASE,
                ) && self.media.is_some()
                {
                    if self.cable.is_some() {
                        self.error("Сначала остановите EQ для приложений.".into());
                    } else {
                        self.update_job = Some(thread::spawn(update::check));
                    }
                }
                for (y, key, url) in [
                    (
                        248.,
                        "Проект на GitHub  ↗",
                        "https://github.com/syazakiya/SacredEqualizer",
                    ),
                    (
                        302.,
                        "Релизы оригинального проекта",
                        "https://github.com/syazakiya/SacredEqualizer/releases",
                    ),
                ] {
                    if button(ui, rect(x, y, 322., 40.), o.t(key), TILE, LIGHT)
                        && let Err(e) = platform::open(url)
                    {
                        self.error(e);
                    }
                }
                text_block(
                    ui,
                    x,
                    366.,
                    322.,
                    "Onest · SIL Open Font License 1.1\nEqualizer APO · GNU GPL v2+\nVB-CABLE · VB-Audio",
                    13.,
                    MUTED,
                );
            }
        }
        if back.is_some()
            && button(
                ui,
                rect(x, 555., 322., 34.),
                o.t("←  В настройки"),
                TILE,
                LIGHT,
            )
        {
            self.drawer = back;
        }
        if prev != self.settings {
            self.dirty();
        }
    }
    fn settings_page(&mut self, ui: &mut Ui, x: f32) {
        let o = self.settings.opts;
        let m = self.settings.mix;
        let system = self.apo.is_some();
        let level = m.level(system);
        let risky = m.enabled && m.peak() + level as f64 > 0.;
        let mode = if self.uncertain_apo {
            o.t("Проверьте профиль APO")
        } else if self.cable.is_some() {
            o.t("Звук приложения")
        } else if system {
            o.t("EQ Windows")
        } else {
            o.t("EQ плеера")
        };
        let desc = o.t(if self.uncertain_apo {
            "Обработка отключена"
        } else if risky {
            "Высокое усиление"
        } else if system {
            "профиль Equalizer APO"
        } else if self.cable.is_some() {
            "Виртуальное устройство"
        } else {
            "только локальные файлы"
        });
        label(
            ui,
            x,
            64.,
            &format!("{mode} · {desc}"),
            12.,
            if risky {
                Color32::from_rgb(255, 176, 119)
            } else {
                MUTED
            },
            false,
        );
        let gain = if m.enabled {
            format!("{} {} {}", o.t("Предусиление:"), level, o.t("дБ"))
        } else {
            o.t("Обработка отключена").to_owned()
        };
        label(ui, x, 87., &gain, 12., MUTED, false);
        if button(
            ui,
            rect(x, 111., 322., 34.),
            &format!("{}  ·  {}  ›", o.t("Язык"), LANGS[o.language]),
            TILE,
            LIGHT,
        ) {
            self.drawer = Some(Page::Languages);
        }
        label(ui, x, 164., o.t("Звук и отображение"), 14., MUTED, true);
        let toggle = |key: &str, on: bool| {
            format!("{} {}", o.t(key), o.t(if on { "вкл." } else { "выкл." }))
        };
        if button(
            ui,
            rect(x, 181., 322., 34.),
            &toggle("Автокомпенсация:", m.auto),
            TILE,
            LIGHT,
        ) {
            self.edit(Mix { auto: !m.auto, ..m });
        }
        if button(
            ui,
            rect(x, 223., 322., 34.),
            &format!(
                "{} {}",
                o.t("Визуализатор:"),
                o.t(["неон", "точки", "график EQ"][o.visual])
            ),
            TILE,
            LIGHT,
        ) {
            self.settings.opts.visual = (o.visual + 1) % 3;
        }
        label(ui, x, 282., o.t("Скорость крутилок"), 13., MUTED, true);
        for (i, title) in ["Медленно", "Средне", "Быстро"].iter().enumerate() {
            let (bg, fg) = selected(o.speed == i, o.accent());
            if button(
                ui,
                rect(x + i as f32 * 110., 298., 102., 32.),
                o.t(title),
                bg,
                fg,
            ) {
                self.settings.opts.speed = i;
            }
        }
        text_block(
            ui,
            x,
            337.,
            322.,
            o.t("Shift + мышь для точной настройки.\nДвойной щелчок сбрасывает уровень."),
            12.,
            MUTED,
        );
        label(ui, x, 386., o.t("Основной цвет"), 13., MUTED, true);
        for (i, color) in COLORS.into_iter().enumerate() {
            let r = rect(x + i as f32 * 47., 402., 39., 26.);
            if button(ui, r, if o.theme == i { "✓" } else { "" }, color, BASE) {
                self.settings.opts.theme = i;
            }
        }
        if button(
            ui,
            rect(x, 448., 322., 34.),
            &toggle("Предупреждения о громкости:", o.warnings),
            TILE,
            if o.warnings { o.accent() } else { MUTED },
        ) {
            self.settings.opts.warnings = !o.warnings;
            self.allow = false;
        }
        let apps = format!(
            "{}  ·  {}  ›",
            o.t("EQ для приложений"),
            if self.cable.is_some() {
                o.t("вкл.")
            } else {
                "Beta"
            }
        );
        if button(ui, rect(x, 494., 322., 34.), &apps, TILE, o.accent())
            && let Err(e) = self.open_apps()
        {
            self.error(e);
        }
        if button(
            ui,
            rect(x, 540., 322., 32.),
            o.t("EQ Windows  ›"),
            TILE,
            o.accent(),
        ) {
            self.drawer = Some(Page::Windows);
            // Only a live instance should adopt the machine's APO profile.
            if self.media.is_some()
                && let Err(e) = self.detect()
            {
                self.error(e);
            }
        }
        if button(
            ui,
            rect(x, 581., 322., 34.),
            o.t("О приложении  ›"),
            CLEAR,
            MUTED,
        ) {
            self.drawer = Some(Page::About);
        }
    }
    fn presets(&mut self, ui: &mut Ui, x: f32) {
        let o = self.settings.opts;
        let m = self.settings.mix;
        let saved = Some(m) == self.settings.favorite;
        let style = |on| {
            if on {
                (o.accent().gamma_multiply(0.15), o.accent())
            } else {
                (TILE, LIGHT)
            }
        };
        label(ui, x, 82., o.t("Готовые профили"), 13., MUTED, true);
        for (i, name) in NAMES.iter().enumerate() {
            let tone = m.tone(i);
            let y = 103. + 54. * i as f32;
            let active = !saved && tone == m;
            let (bg, fg) = style(active);
            if button(ui, rect(x, y, 322., 45.), o.t(name), bg, fg) {
                self.edit(tone);
            }
            for j in 0..10 {
                let h = 4. + (tone.gain_at_band(j) as f32 + 4.) * 0.96;
                ui.painter().rect_filled(
                    rect(x + 17. + j as f32 * 5., y + 32. - h, 3., h),
                    1.5,
                    MUTED,
                );
            }
            if active {
                label(ui, x + 285., y + 22., "✓", 17., fg, true);
            }
        }
        label(ui, x, 459., o.t("Личный профиль"), 13., MUTED, true);
        let (bg, fg) = style(saved);
        if button(
            ui,
            rect(x, 480., 322., 44.),
            o.t("Мой звук"),
            bg,
            if self.settings.favorite.is_none() {
                MUTED
            } else {
                fg
            },
        ) {
            if let Some(f) = self.settings.favorite {
                self.edit(m.recall(f));
            } else {
                self.dialog = Some(Dialog {
                    title: o.t("Мой звук").into(),
                    body: o.t("Настройте звук и нажмите «Сохранить».").into(),
                    ok: o.t("Понятно").into(),
                    task: None,
                    allow: false,
                });
            }
        }
        if saved {
            label(ui, x + 285., 502., "✓", 17., fg, true);
        }
        let (title, tint) = match self.feedback {
            Some((_, true)) => ("Заменить?", Color32::from_rgb(255, 176, 119)),
            Some((_, false)) => ("Сохранено", o.accent()),
            None => ("Сохранить", LIGHT),
        };
        if button(ui, rect(x, 539., 322., 38.), o.t(title), TILE, tint) {
            let confirm = self.settings.favorite.is_some()
                && !saved
                && !self.feedback.is_some_and(|(_, confirm)| confirm);
            if !confirm {
                self.settings.favorite = Some(m);
            }
            self.feedback = Some((Instant::now() + Duration::from_millis(2500), confirm));
        }
        text_block(
            ui,
            x,
            585.,
            322.,
            o.t("Сохранить текущие уровни в «Мой звук»"),
            12.,
            MUTED,
        );
    }
    fn windows(&mut self, ui: &mut Ui, x: f32) -> Result<(), String> {
        let o = self.settings.opts;
        let linked = self.apo.is_some() || self.preview.as_ref().is_some_and(|p| p.reader_preview);
        let cable = self.cable.is_some();
        let status = if self.uncertain_apo {
            "Проверьте профиль APO"
        } else if cable {
            "Виртуальное устройство"
        } else if linked {
            "Профиль подключён"
        } else if self.installed {
            "Профиль не подключён"
        } else {
            "Equalizer APO не найден"
        };
        label(ui, x, 76., o.t("Для всей системы"), 15., LIGHT, true);
        if !cable {
            self.system_controls(ui, x, status)?;
        } else {
            text_block(
                ui,
                x,
                108.,
                322.,
                o.t("Перед настройкой APO остановите передачу звука через кабель."),
                14.,
                MUTED,
            );
        }
        let y = if cable {
            226.
        } else if linked {
            482.
        } else {
            392.
        };
        label(ui, x, y, o.t("EQ для приложений"), 15., LIGHT, true);
        let app_hint = if self.uncertain_apo {
            "Проверьте профиль APO"
        } else if linked {
            "Откройте «EQ для приложений» в настройках."
        } else if cable {
            "Виртуальное устройство"
        } else {
            "Только отмеченные программы. Для браузера — все вкладки."
        };
        text_block(ui, x, y + 20., 322., o.t(app_hint), 13., MUTED);
        if linked
            && self.settings.mix.enabled
            && self.boost_blocker().is_none()
            && self.apply_at.is_none()
        {
            let action = "Применить EQ заново";
            if button(
                ui,
                rect(x, 411., 322., 36.),
                o.t(if self.sent_until.is_some() {
                    "Профиль отправлен · 0 дБ"
                } else {
                    action
                }),
                TILE,
                o.accent(),
            ) && self.sent_until.is_none()
            {
                self.ask(action, format!("{}\n\n{}", o.t("Убавьте громкость и поставьте музыку на паузу."), o.t("Профиль будет проверен и отправлен в APO с усилением 0 дБ. Это повлияет на все выходы APO.")), "Применить", Task::Reapply);
            }
        }
        if linked || self.uncertain_apo {
            return Ok(());
        }
        let (bg, fg) = selected(cable, o.accent());
        if button(
            ui,
            rect(x, y + 90., 322., 40.),
            o.t(if cable {
                "Управление звуком  ›"
            } else {
                "EQ для приложений"
            }),
            bg,
            fg,
        ) {
            self.open_apps()?;
        }
        Ok(())
    }
    fn system_controls(&mut self, ui: &mut Ui, x: f32, status: &str) -> Result<(), String> {
        let o = self.settings.opts;
        let linked = self.apo.is_some() || self.preview.as_ref().is_some_and(|p| p.reader_preview);
        let enabled = self.settings.mix.enabled;
        let state = if linked && !self.uncertain_apo && !enabled {
            "Обработка отключена"
        } else {
            status
        };
        label(ui, x, 103., o.t(state), 13., o.accent(), true);
        let name = if self.endpoint.name.is_empty() {
            o.t("Выход неизвестен")
        } else {
            &self.endpoint.name
        };
        let output = format!("{} {}", o.t("Выход Windows:"), name);
        let area = rect(x, 115., 322., 21.);
        line(ui, area, &output, bold(12.), LIGHT, false);
        ui.interact(area, ui.id().with("output"), Sense::hover())
            .on_hover_text(&output);
        let warning = self.installed.then(|| self.boost_blocker()).flatten();
        let hint = if self.uncertain_apo {
            "Проверьте config.txt и нажмите «Проверить подключение»."
        } else if self.reader_missing {
            "У аудиослужбы может не быть доступа к профилю. Полосы сохраняются, но звук не меняется."
        } else if self.installed && self.endpoint.effects == Effects::Disabled {
            "Эффекты Windows выключены. Убавьте громкость и проверьте «Улучшения звука» для этого выхода."
        } else if self.installed && self.endpoint.effects == Effects::Missing {
            "APO не найден на этом выходе. Проверьте устройство в Device Selector."
        } else if let Some(message) = warning {
            message
        } else if linked {
            "Звук всех приложений на выбранных выходах. Если эффекта нет, проверьте устройства и улучшения звука Windows."
        } else if self.installed {
            "Выберите наушники или колонки в Device Selector. Перезагрузите ПК, если потребуется."
        } else {
            "Виртуальный кабель не нужен. Установите Equalizer APO и выберите свои наушники или колонки в Device Selector."
        };
        let color = if warning.is_some() {
            Color32::from_rgb(255, 176, 119)
        } else {
            MUTED
        };
        text_block(ui, x, 140., 322., o.t(hint), 12., color);
        let key = if self.uncertain_apo {
            "Проверить подключение"
        } else if self.reader_missing {
            "Восстановить доступ APO"
        } else if !self.installed {
            "Установить Equalizer APO"
        } else if !linked {
            "Подключить профиль"
        } else if !enabled {
            "Включить обработку"
        } else {
            "Выключить обработку"
        };
        if button(ui, rect(x, 209., 322., 40.), o.t(key), o.accent(), BASE) {
            if self.uncertain_apo {
                self.detect()?;
            } else if self.reader_missing {
                self.ask_repair();
            } else if !self.installed {
                self.ask(
                    "Equalizer APO 1.4.2",
                    format!(
                        "{}\ndownloads.sourceforge.net · 12 MB\n{}",
                        o.t("Скачать и запустить установщик?"),
                        o.t("Требуется подтверждение администратора.")
                    ),
                    "Установить Equalizer APO",
                    Task::Install,
                );
            } else if linked {
                self.edit(Mix {
                    enabled: !enabled,
                    master: 0,
                    ..self.settings.mix
                });
            } else {
                self.ask(
                    key,
                    format!(
                        "{}\n{}",
                        o.t("Убавьте громкость и поставьте музыку на паузу."),
                        o.t(
                            "Сохранится резервная копия config.txt. Общее усиление начнётся с 0 дБ."
                        )
                    ),
                    key,
                    Task::Connect,
                );
            }
        }
        if self.installed
            && button(
                ui,
                rect(x, 261., 322., 36.),
                o.t("Устройства воспроизведения"),
                TILE,
                LIGHT,
            )
        {
            platform::device_selector()?;
        }
        if !self.uncertain_apo
            && button(
                ui,
                rect(x, if self.installed { 304. } else { 261. }, 322., 32.),
                o.t("Проверить подключение"),
                CLEAR,
                MUTED,
            )
        {
            self.detect()?;
        }
        if linked
            && !self.uncertain_apo
            && button(
                ui,
                rect(x, 337., 322., 32.),
                o.t("Отключить профиль"),
                CLEAR,
                MUTED,
            )
        {
            self.ask(
                "Отключить профиль",
                format!(
                    "{}\n{}",
                    o.t("Убавьте громкость и поставьте музыку на паузу."),
                    o.t(
                        "Вернуться к обработке локальных файлов? Остальные фильтры APO сохранятся."
                    )
                ),
                "Отключить профиль",
                Task::Disconnect,
            );
        }
        if self.installed
            && button(
                ui,
                rect(x, if linked { 371. } else { 337. }, 322., 32.),
                o.t("Удалить Equalizer APO"),
                CLEAR,
                Color32::from_rgb(255, 156, 156),
            )
        {
            self.ask_uninstall();
        }
        Ok(())
    }
    pub(super) fn prompt(&mut self, ui: &mut Ui) {
        let o = self.settings.opts;
        if self.job.is_some()
            || self.intro_until.is_some()
            || (self.update_job.is_some() && self.dialog.is_none())
        {
            ui.painter().rect_filled(
                rect(0., 0., 1080., 628.),
                0.,
                Color32::from_rgba_unmultiplied(4, 5, 9, 220),
            );
            let phase = if o.reduce_motion {
                None
            } else {
                Some(ui.input(|i| (i.time / 0.9).fract() as f32))
            };
            mark(ui.painter(), 508., 282., 64., phase);
            return;
        }
        let Some(d) = &self.dialog else {
            return;
        };
        let p = ui.painter();
        p.rect_filled(
            rect(0., 0., 1080., 628.),
            0.,
            Color32::from_rgba_unmultiplied(4, 5, 9, 172),
        );
        let text = p.layout(
            d.body.clone(),
            FontId::proportional(14.),
            Color32::from_rgb(205, 209, 222),
            406.,
        );
        let retry = matches!(d.task, Some(Task::RetryExit));
        let mixer = matches!(
            d.task,
            Some(Task::StopCable { .. } | Task::RetryCable { .. })
        );
        let recovery = matches!(d.task, Some(Task::RetryCable { .. }));
        let extra = if retry || mixer { 40. } else { 0. };
        let h = (text.size().y + 144. + extra).clamp(234. + extra, 570.);
        let y = (628. - h) * 0.5;
        p.rect(
            rect(310., y, 460., h),
            18.,
            Color32::from_rgb(24, 26, 32),
            (1., Color32::from_rgb(55, 57, 66)),
            StrokeKind::Inside,
        );
        mark(p, 336., y + 25., 27., None);
        line(
            ui,
            rect(376., y + 14., 370., 43.),
            &d.title,
            bold(19.),
            LIGHT,
            false,
        );
        p.with_clip_rect(rect(337., y + 61., 408., h - 128.))
            .galley(pos2(337., y + 69.), text, LIGHT);
        let mixer_click = mixer
            && button(
                ui,
                rect(337., y + h - 104., if recovery { 195. } else { 406. }, 32.),
                o.t("Микшер Windows"),
                CLEAR,
                MUTED,
            );
        let manual = recovery
            && button(
                ui,
                rect(537., y + h - 104., 206., 32.),
                o.t("Я вернул выход вручную"),
                CLEAR,
                MUTED,
            );
        let force = retry
            && button(
                ui,
                rect(337., y + h - 104., 406., 32.),
                o.t("Всё равно выйти"),
                CLEAR,
                MUTED,
            );
        let cancel = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            || (d.task.is_some()
                && button(
                    ui,
                    rect(337., y + h - 63., 139., 38.),
                    o.t("Отмена"),
                    TILE,
                    LIGHT,
                ));
        let accept = button(
            ui,
            rect(487., y + h - 63., 256., 38.),
            &d.ok,
            o.accent(),
            BASE,
        );
        if mixer_click {
            if let Err(e) = platform::open("ms-settings:apps-volume") {
                self.error(e);
            }
        } else if manual {
            let exiting = matches!(d.task, Some(Task::RetryCable { exit: true }));
            self.dialog = None;
            self.finish_stop(exiting);
        } else if force {
            self.dialog = None;
            let _ = self.perform(Task::ForceExit);
        } else if cancel || accept {
            let d = self.dialog.take().unwrap();
            if cancel {
                if matches!(d.task, Some(Task::ResetMaster(_))) {
                    self.close(ui.ctx());
                }
            } else if let Some(task) = d.task {
                self.allow |= d.allow;
                if let Err(e) = self.perform(task) {
                    self.error(e);
                }
            }
        }
    }
}
