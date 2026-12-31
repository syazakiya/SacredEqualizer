use super::*;
use crate::{
    mix::NAMES,
    settings::{COLORS, LANGS},
};

fn selected(on: bool, accent: Color32) -> (Color32, Color32) {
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
            Page::Settings | Page::Presets => None,
            Page::Cable => Some(Page::Windows),
            _ => Some(Page::Settings),
        };
        let x = left + 24.;
        let title = match page {
            Page::Settings => "Настройки",
            Page::Presets => "Пресеты",
            Page::Languages => "Язык",
            Page::About => "О приложении",
            Page::Windows => "EQ Windows",
            Page::Cable => "Виртуальное устройство",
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
        let prev = self.settings;
        match page {
            Page::Settings => self.settings_page(ui, x),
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
                for (y, key, url) in [
                    (
                        194.,
                        "Проект на GitHub  ↗",
                        "https://github.com/syazakiya/SacredEqualizer",
                    ),
                    (
                        248.,
                        "Релизы оригинального проекта",
                        "https://github.com/syazakiya/SacredEqualizer/releases",
                    ),
                ] {
                    let (bg, fg) = selected(y > 200., o.accent());
                    if button(ui, rect(x, y, 322., 40.), o.t(key), bg, fg)
                        && let Err(e) = platform::open(url)
                    {
                        self.error(e);
                    }
                }
                text_block(
                    ui,
                    x,
                    312.,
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
                if page == Page::Cable {
                    "←  Equalizer APO"
                } else {
                    o.t("←  В настройки")
                },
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
        let mode = if self.cable.is_some() {
            "VB-CABLE"
        } else if system {
            o.t("EQ Windows")
        } else {
            o.t("EQ плеера")
        };
        let desc = o.t(if risky {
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
        label(ui, x, 407., o.t("Основной цвет"), 13., MUTED, true);
        for (i, color) in COLORS.into_iter().enumerate() {
            let r = rect(x + i as f32 * 47., 427., 39., 26.);
            if button(ui, r, if o.theme == i { "✓" } else { "" }, color, BASE) {
                self.settings.opts.theme = i;
            }
        }
        if button(
            ui,
            rect(x, 490., 322., 36.),
            &toggle("Предупреждения о громкости:", o.warnings),
            TILE,
            if o.warnings { o.accent() } else { MUTED },
        ) {
            self.settings.opts.warnings = !o.warnings;
            self.allow = false;
        }
        if button(
            ui,
            rect(x, 540., 322., 32.),
            o.t("EQ Windows  ›"),
            TILE,
            o.accent(),
        ) {
            self.installed = apo::config_dir().is_some();
            self.drawer = Some(Page::Windows);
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
        let linked = self.apo.is_some();
        let cable = self.cable.is_some();
        let status = if cable {
            "VB-CABLE"
        } else if linked {
            "Профиль подключён"
        } else if self.installed {
            "Профиль не подключён"
        } else {
            "Equalizer APO не найден"
        };
        label(ui, x, 74., o.t(status), 14., o.accent(), true);
        text_block(ui,x,108.,322.,o.t("Выберите наушники или колонки в Device Selector. Перезагрузите ПК, если потребуется."),14.,LIGHT);
        let key = if self.installed {
            "Устройства воспроизведения"
        } else {
            "Установить Equalizer APO"
        };
        if button(ui, rect(x, 183., 322., 42.), o.t(key), TILE, LIGHT) {
            if self.installed {
                platform::device_selector()?;
            } else {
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
            }
        }
        text_block(ui,x,255.,322.,o.t("Подключите профиль для обработки звука всех приложений на выбранных выходах. Проверьте, что в Windows включены улучшения звука."),14.,LIGHT);
        if self.installed && !cable {
            let (key, body, task) = if linked {
                (
                    "Отключить профиль",
                    "Вернуться к обработке локальных файлов? Остальные фильтры APO сохранятся.",
                    Task::Disconnect,
                )
            } else {
                (
                    "Подключить профиль",
                    "Сохранится резервная копия config.txt. Общее усиление начнётся с 0 дБ.",
                    Task::Connect,
                )
            };
            if button(ui, rect(x, 350., 322., 42.), o.t(key), o.accent(), BASE) {
                self.ask(
                    key,
                    format!(
                        "{}\n{}",
                        o.t("Убавьте громкость и поставьте музыку на паузу."),
                        o.t(body)
                    ),
                    key,
                    task,
                );
            }
        }
        if button(
            ui,
            rect(x, 405., 322., 36.),
            o.t("Проверить подключение"),
            TILE,
            LIGHT,
        ) {
            self.detect()?;
        }
        if button(
            ui,
            rect(x, 479., 322., 42.),
            &format!("{}  ›", o.t("Виртуальное устройство")),
            TILE,
            o.accent(),
        ) {
            self.drawer = Some(Page::Cable);
            if !cable && !linked {
                self.scan_devices()?;
            }
        }
        Ok(())
    }
    fn scan_devices(&mut self) -> Result<(), String> {
        self.input = 0;
        self.output = 0;
        self.devices = Devices::scan()?;
        Ok(())
    }
    fn virtual_device(&mut self, ui: &mut Ui, x: f32) -> Result<(), String> {
        let o = self.settings.opts;
        if self.apo.is_some() {
            text_block(
                ui,
                x,
                93.,
                322.,
                o.t("Сначала отключите профиль APO."),
                14.,
                LIGHT,
            );
            return Ok(());
        }
        let running = self.cable.is_some();
        text_block(ui,x,73.,322.,o.t("В микшере Windows выберите CABLE Input как выход для Яндекс Музыки. Здесь укажите CABLE Output и свои наушники. Установите на обоих устройствах стерео, 48 000 Гц."),14.,LIGHT);
        if button(
            ui,
            rect(x, 180., 322., 35.),
            o.t("Микшер Windows"),
            TILE,
            LIGHT,
        ) {
            platform::open("ms-settings:apps-volume")?;
        }
        for (key, devices, idx, y) in [
            ("Вход", &self.devices.inputs, &mut self.input, 230.),
            ("Выход", &self.devices.outputs, &mut self.output, 301.),
        ] {
            label(ui, x, y + 8., o.t(key), 13., MUTED, true);
            let value = devices.get(*idx).map_or("—", String::as_str);
            let name = if devices.len() > 1 && !running {
                format!("{value}  ↻")
            } else {
                value.to_string()
            };
            if button(ui, rect(x, y + 23., 322., 35.), &name, TILE, LIGHT)
                && !running
                && !devices.is_empty()
            {
                *idx = (*idx + 1) % devices.len();
            }
        }
        if running {
            if button(
                ui,
                rect(x, 389., 322., 38.),
                o.t("Остановить"),
                o.accent(),
                BASE,
            ) {
                self.stop_cable();
            }
        } else {
            if button(
                ui,
                rect(x, 389., 154., 38.),
                o.t("Обновить список"),
                TILE,
                LIGHT,
            ) {
                self.scan_devices()?;
            }
            let install = self.devices.inputs.is_empty();
            if button(
                ui,
                rect(x + 166., 389., 156., 38.),
                if install {
                    "VB-CABLE  ↗"
                } else {
                    o.t("Подключить")
                },
                o.accent(),
                BASE,
            ) {
                if install {
                    platform::open("https://vb-audio.com/Cable/")?;
                } else {
                    self.ask(
                        "VB-CABLE",
                        format!(
                            "{}\n{}",
                            o.t("Убавьте громкость и поставьте музыку на паузу."),
                            o.t("После выхода из плеера верните обычный выход в микшере Windows.")
                        ),
                        "Подключить",
                        Task::StartCable,
                    );
                }
            }
        }
        text_block(
            ui,
            x,
            454.,
            322.,
            o.t("После выхода из плеера верните обычный выход в микшере Windows."),
            13.,
            MUTED,
        );
        Ok(())
    }
    pub(super) fn prompt(&mut self, ui: &mut Ui) {
        let o = self.settings.opts;
        if self.job.is_some() {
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
        let h = (text.size().y + 137.).clamp(234., 570.);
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
        if cancel || accept {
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
