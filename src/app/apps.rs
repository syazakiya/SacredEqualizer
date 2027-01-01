//! A dedicated virtual output keeps the apps' mix separate from Windows audio.
//! Checkboxes are preferences only. Never reroute programs at startup.
use super::devices::{choice, names};
use super::*;

impl Studio {
    pub(super) fn open_apps(&mut self) -> Result<(), String> {
        self.drawer = Some(Page::Cable);
        if self.cable.is_none() {
            self.manual_choice = false;
            self.scan_devices()?;
        }
        Ok(())
    }

    pub(super) fn checked_apps(&self) -> Result<Vec<AudioApp>, String> {
        if self.settings.programs.is_empty() {
            return Err(routing::NO_APPS.into());
        }
        self.settings
            .programs
            .iter()
            .map(|path| {
                self.apps
                    .iter()
                    .find(|a| a.path().eq_ignore_ascii_case(path))
                    .cloned()
                    .ok_or_else(|| "Перезапустите музыку и обновите список.".to_owned())
            })
            .collect()
    }

    fn programs(&mut self, ui: &mut Ui, x: f32, locked: bool) {
        let o = self.settings.opts;
        let mut list = ui.new_child(
            UiBuilder::new()
                .id_salt("programs")
                .max_rect(rect(x, 104., 322., 155.)),
        );
        let mut rows = self.apps.clone();
        for path in &self.settings.programs {
            if !rows.iter().any(|a| a.path().eq_ignore_ascii_case(path)) {
                rows.push(AudioApp::offline(path));
            }
        }
        if rows.is_empty() {
            text_block(
                ui,
                x,
                135.,
                322.,
                o.t(if self.sessions_failed {
                    "Список приложений недоступен. Используйте микшер Windows."
                } else {
                    "Нет в списке? Включите музыку и обновите список."
                }),
                13.,
                MUTED,
            );
        }
        ScrollArea::vertical()
            .max_height(155.)
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                for (i, app) in rows.iter().enumerate() {
                    let checked = self
                        .settings
                        .programs
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case(app.path()));
                    let offline = i >= self.apps.len();
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
                    let response = ui.interact(
                        r,
                        ui.id().with(app.path()),
                        if locked {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                    );
                    let on = checked.is_some();
                    let bg = if on {
                        o.accent().gamma_multiply(0.14)
                    } else {
                        TILE
                    };
                    ui.painter().rect_filled(
                        r,
                        7.,
                        if !locked && (response.hovered() || response.has_focus()) {
                            bg.lerp_to_gamma(LIGHT, 0.08)
                        } else {
                            bg
                        },
                    );
                    let check =
                        Rect::from_center_size(r.left_center() + vec2(18., 0.), vec2(16., 16.));
                    ui.painter().rect(
                        check,
                        4.,
                        if on { o.accent() } else { CLEAR },
                        (1., if on { o.accent() } else { MUTED }),
                        StrokeKind::Inside,
                    );
                    if on {
                        ui.painter().text(
                            check.center(),
                            Align2::CENTER_CENTER,
                            "✓",
                            bold(12.),
                            BASE,
                        );
                    }
                    let name = if offline {
                        format!("{} · {}", app.name(), o.t("Не запущено"))
                    } else {
                        app.name().to_owned()
                    };
                    line(
                        ui,
                        rect(r.left() + 36., r.top(), r.width() - 45., 34.),
                        &name,
                        bold(13.),
                        if offline { MUTED } else { LIGHT },
                        false,
                    );
                    response.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            ui.is_enabled() && !locked,
                            on,
                            &name,
                        )
                    });
                    if response.on_hover_text(app.path()).clicked() && !locked {
                        if let Some(index) = checked {
                            self.settings.programs.remove(index);
                        } else {
                            self.settings.programs.push(app.path().to_owned());
                        }
                    }
                }
            });
    }

    pub(super) fn virtual_device(&mut self, ui: &mut Ui, x: f32) -> Result<(), String> {
        if self.manual_choice {
            return self.manual_device(ui, x);
        }
        let o = self.settings.opts;
        let running = self.cable.is_some();
        let mut inputs = names(&self.devices.inputs);
        let mut outputs = names(&self.devices.outputs);
        if self.preview.as_ref().is_some_and(|p| !p.missing_cable) {
            inputs.push("CABLE Input (VB-Audio Virtual Cable)".into());
            outputs.extend([
                "Наушники (USB Audio Device)".into(),
                "Динамики (Realtek Audio)".into(),
            ]);
        }
        label(
            ui,
            x,
            79.,
            &format!("{} · {}", o.t("Выбрано"), self.settings.programs.len()),
            13.,
            o.accent(),
            true,
        );
        if !running
            && button(
                ui,
                rect(x + 162., 62., 160., 32.),
                o.t("Обновить список"),
                CLEAR,
                MUTED,
            )
        {
            self.scan_devices()?;
            return Ok(());
        }
        self.programs(ui, x, running);
        if inputs.is_empty() || outputs.is_empty() {
            let missing = inputs.is_empty();
            label(
                ui,
                x,
                305.,
                o.t(if missing {
                    "Кабель не найден"
                } else {
                    "Нет устройства вывода."
                }),
                15.,
                LIGHT,
                true,
            );
            let key = if missing {
                "Для отдельного приложения установите VB-CABLE или Virtual Audio Cable. Если кабель уже есть, включите его в устройствах воспроизведения Windows."
            } else {
                "Подключите наушники или колонки и обновите список."
            };
            text_block(ui, x, 330., 322., o.t(key), 13., MUTED);
            if missing
                && button(
                    ui,
                    rect(x, 429., 322., 40.),
                    o.t("Скачать VB-CABLE"),
                    TILE,
                    o.accent(),
                )
            {
                self.vb_download();
            }
            if missing
                && button(
                    ui,
                    rect(x, 483., 322., 35.),
                    "vb-audio.com  ↗",
                    CLEAR,
                    MUTED,
                )
            {
                platform::open("https://vb-audio.com/Cable/")?;
            }
            return Ok(());
        }
        label(ui, x, 294., o.t("Наушники или колонки"), 12., MUTED, true);
        choice(
            ui,
            rect(x, 308., 322., 32.),
            &outputs,
            &mut self.output,
            running,
        );
        label(ui, x, 356., o.t("Виртуальный кабель"), 12., MUTED, true);
        choice(
            ui,
            rect(x, 370., 322., 32.),
            &inputs,
            &mut self.input,
            running,
        );
        let blocked = self
            .apo
            .as_ref()
            .is_some_and(|p| p.current().enabled || self.settings.mix.enabled);
        let signal = self.cable.as_ref().is_some_and(Cable::signal);
        let (hint, action) = if self.recovering {
            ("Верните обычный выход в микшере Windows.", "Повторить")
        } else if running {
            (
                if signal {
                    "Кабель получает звук"
                } else {
                    "При остановке Sacred вернёт прежний выход."
                },
                "Остановить",
            )
        } else if self.uncertain_apo {
            ("Проверьте профиль APO", "EQ Windows  ›")
        } else if blocked {
            (
                "Сначала выключите общий EQ. Профиль останется подключён.",
                "Выключить обработку",
            )
        } else {
            (
                "Только отмеченные программы. Для браузера — все вкладки.",
                "Включить для выбранных",
            )
        };
        text_block(
            ui,
            x,
            411.,
            322.,
            o.t(hint),
            12.,
            if signal { o.accent() } else { MUTED },
        );
        if button(ui, rect(x, 453., 322., 40.), o.t(action), o.accent(), BASE) {
            if running {
                self.request_stop(false);
            } else if self.uncertain_apo {
                self.drawer = Some(Page::Windows);
            } else if blocked {
                self.edit(Mix {
                    enabled: false,
                    master: 0,
                    ..self.settings.mix
                });
            } else {
                let apps = self.checked_apps()?;
                let names = apps
                    .iter()
                    .map(AudioApp::name)
                    .collect::<Vec<_>>()
                    .join(", ");
                let names = if names.chars().count() > 150 {
                    format!(
                        "{}… ({}: {})",
                        names.chars().take(145).collect::<String>(),
                        o.t("Выбрано"),
                        apps.len()
                    )
                } else {
                    names
                };
                let details = format!("{}\n\n{names}\n{} → {}\n\n{}",o.t("Убавьте громкость и поставьте музыку на паузу."),inputs[self.input],outputs[self.output],o.t("Sacred изменит выход выбранных программ в Windows. Выделите им свободный кабель. При остановке Sacred попробует вернуть прежние выходы."));
                self.ask("EQ для приложений", details, action, Task::StartCable);
            }
        }
        if button(
            ui,
            rect(x, 502., 322., 34.),
            o.t(if running {
                "Микшер Windows"
            } else {
                "Вручную через микшер Windows"
            }),
            CLEAR,
            MUTED,
        ) {
            if running {
                platform::open("ms-settings:apps-volume")?;
            } else if !blocked && !self.uncertain_apo {
                self.manual_choice = true;
            } else {
                self.drawer = Some(Page::Windows);
            }
        }
        Ok(())
    }

    pub(super) fn check_isolation(&self) -> Result<(), String> {
        let (Some(cable), Some(routes)) = (&self.cable, &self.routes) else {
            return Ok(());
        };
        if cable.source_id.eq_ignore_ascii_case(&self.selected.id) {
            return Err(routing::BUSY.into());
        }
        routing::check_cable(&cable.source_id, &routes.apps)?;
        if let Some((_, Some(profile))) = &self.before_apps {
            profile.verify_bypass()?;
        } else if let Some(dir) = apo::config_dir()
            && Apo::detect(&dir)?.is_some()
        {
            return Err("Проверьте профиль APO".into());
        }
        Ok(())
    }

    pub(super) fn start_apps(&mut self) -> Result<(), String> {
        if self.media.is_none() {
            return Err(routing::UNAVAILABLE.into());
        }
        self.detect()?;
        if self.dialog.is_some() {
            return Ok(());
        }
        if self.reader_missing {
            return Err("Восстановить доступ APO".into());
        }
        if self.uncertain_apo || self.apply_at.is_some() {
            return Err("Проверьте профиль APO".into());
        }
        if let Some(profile) = &self.apo {
            profile.verify_bypass()?;
        }
        let apps = if self.manual_choice {
            Vec::new()
        } else {
            self.checked_apps()?
        };
        let (Some(a), Some(b)) = (
            self.devices.inputs.get(self.input),
            self.devices.outputs.get(self.output),
        ) else {
            return Err("Проверьте выбранные устройства.".into());
        };
        if a.id.eq_ignore_ascii_case(&self.selected.id) {
            return Err(routing::BUSY.into());
        }
        routing::check_cable(&a.id, &[])?;
        let m = Mix {
            master: 0,
            enabled: true,
            auto: true,
            drive_version: 0,
            ..self.settings.mix
        };
        let cable = Cable::start(a, b, m)?;
        let routes = if self.manual_choice {
            None
        } else {
            match Routes::connect(&apps, &a.id) {
                Ok(routes) => Some(routes),
                Err(routes) if routes.pending() => {
                    self.before_apps = Some((self.settings.mix, self.apo.take()));
                    self.cable = Some(cable);
                    self.routes = Some(routes);
                    self.request_stop(false);
                    if self.dialog.is_some() {
                        return Ok(());
                    }
                    return Err(routing::UNAVAILABLE.into());
                }
                Err(_) => return Err(routing::UNAVAILABLE.into()),
            }
        };
        self.before_apps = Some((self.settings.mix, self.apo.take()));
        self.routes = routes;
        self.cable = Some(cable);
        self.settings.mix = m;
        self.allow = false;
        self.sync_audio();
        if let Err(e) = self.check_isolation() {
            self.request_stop(false);
            if self.dialog.is_none() {
                return Err(e);
            }
            return Ok(());
        }
        self.cable.as_ref().unwrap().permit();
        self.guard_at = self
            .routes
            .as_ref()
            .map(|_| Instant::now() + Duration::from_millis(300));
        self.dirty();
        Ok(())
    }
}
