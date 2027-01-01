use super::*;
use crate::cable::{Endpoint, same};

fn choice(ui: &mut Ui, area: Rect, labels: &[String], index: &mut usize, locked: bool) {
    let Some(current) = labels.get(*index) else {
        return;
    };
    if locked || labels.len() == 1 {
        ui.painter().rect_filled(area, 7., TILE);
        line(
            ui,
            area.shrink2(vec2(10., 0.)),
            current,
            bold(13.),
            LIGHT,
            true,
        );
        return;
    }
    let mut slot = ui.new_child(
        UiBuilder::new()
            .id_salt(("choice", area.top() as i32))
            .max_rect(area),
    );
    let style = slot.style_mut();
    style.spacing.interact_size.y = area.height();
    style.spacing.button_padding = vec2(10., 6.);
    style.visuals.widgets.inactive.weak_bg_fill = TILE;
    style.visuals.widgets.inactive.bg_fill = TILE;
    style.visuals.widgets.inactive.corner_radius = 7.into();
    style.visuals.override_text_color = Some(LIGHT);
    style.visuals.selection.bg_fill = Color32::from_rgb(65, 58, 73);
    ComboBox::from_id_salt("list")
        .width(area.width())
        .height(188.)
        .truncate()
        .selected_text(RichText::new(current).font(bold(13.)))
        .show_ui(&mut slot, |list| {
            list.set_width(area.width() - 16.);
            list.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            for (i, name) in labels.iter().enumerate() {
                list.selectable_value(index, i, RichText::new(name).size(13.))
                    .on_hover_text(name);
            }
        });
}
fn names(list: &[Endpoint]) -> Vec<String> {
    list.iter()
        .enumerate()
        .map(|(i, d)| {
            if list.iter().any(|e| e.name == d.name && !std::ptr::eq(e, d)) {
                format!("{} · {}", i + 1, d.name)
            } else {
                d.name.clone()
            }
        })
        .collect()
}
fn preserve(previous: Option<&Endpoint>, current: &[Endpoint]) -> usize {
    previous
        .and_then(|old| current.iter().position(|d| same(&d.device, &old.device)))
        .unwrap_or_default()
}
impl Studio {
    fn vb_download(&mut self) {
        self.ask("VB-CABLE · VB-Audio",format!("download.vb-audio.com · ZIP · 1.3 MB\n\n{}",self.settings.opts.t("Распакуйте ZIP. Запустите VBCABLE_Setup_x64.exe от администратора, нажмите Install Driver и перезагрузите ПК.")),"Скачать VB-CABLE",Task::DownloadCable);
    }
    pub(super) fn scan_devices(&mut self) -> Result<(), String> {
        let devices = Devices::scan()?;
        self.input = preserve(self.devices.inputs.get(self.input), &devices.inputs);
        self.output = preserve(self.devices.outputs.get(self.output), &devices.outputs);
        self.devices = devices;
        let apps = routing::sessions();
        self.sessions_failed = apps.is_err();
        let apps = apps.unwrap_or_default();
        let previous = self.app_index.checked_sub(1).and_then(|i| self.apps.get(i));
        // Only suggest Yandex Music automatically; never silently pick a different app.
        self.app_index = apps
            .iter()
            .position(|a| {
                !self.manual_choice
                    && previous.map_or_else(|| a.yandex_music(), |old| old.same_program(a))
            })
            .map_or(0, |i| i + 1);
        self.apps = apps;
        Ok(())
    }
    pub(super) fn virtual_device(&mut self, ui: &mut Ui, x: f32) -> Result<(), String> {
        let o = self.settings.opts;
        let running = self.cable.is_some();
        let preview = self.preview.is_some();
        if self.apo.is_some() || self.uncertain_apo {
            let key = if self.uncertain_apo {
                "Проверьте профиль APO"
            } else {
                "Сначала отключите профиль APO."
            };
            text_block(ui, x, 95., 322., o.t(key), 14., LIGHT);
            return Ok(());
        }
        let mut inputs = names(&self.devices.inputs);
        let mut outputs = names(&self.devices.outputs);
        let mut apps = vec![o.t("Вручную через микшер Windows").to_owned()];
        apps.extend(self.apps.iter().map(|a| a.name().to_owned()));
        if preview {
            inputs.push("CABLE Input (VB-Audio Virtual Cable)".into());
            outputs.extend(["Динамики (Realtek(R) Audio)".into(), "USB Audio".into()]);
            apps.push("Яндекс Музыка".into());
            self.app_index = 1;
        }
        if inputs.is_empty() || outputs.is_empty() {
            let missing = inputs.is_empty();
            label(
                ui,
                x,
                91.,
                o.t(if missing {
                    "Кабель не найден"
                } else {
                    "Нет устройства вывода."
                }),
                15.,
                o.accent(),
                true,
            );
            let key = if missing {
                "Для отдельного приложения установите VB-CABLE или Virtual Audio Cable. Если кабель уже есть, включите его в устройствах воспроизведения Windows."
            } else {
                "Подключите наушники или колонки и обновите список."
            };
            text_block(ui, x, 128., 322., o.t(key), 14., LIGHT);
            if missing
                && button(
                    ui,
                    rect(x, 271., 322., 40.),
                    o.t("Скачать VB-CABLE"),
                    TILE,
                    LIGHT,
                )
            {
                self.vb_download();
            }
            if missing
                && button(
                    ui,
                    rect(x, 390., 322., 35.),
                    "vb-audio.com  ↗",
                    CLEAR,
                    MUTED,
                )
            {
                platform::open("https://vb-audio.com/Cable/")?;
            }
            if button(
                ui,
                rect(x, 328., 322., 40.),
                o.t("Обновить список"),
                o.accent(),
                BASE,
            ) {
                self.scan_devices()?;
            }
            return Ok(());
        }
        label(ui, x, 77., o.t("Приложение"), 13., MUTED, true);
        if !running
            && button(
                ui,
                rect(x + 166., 60., 156., 30.),
                o.t("Обновить список"),
                CLEAR,
                o.accent(),
            )
        {
            self.scan_devices()?;
            return Ok(());
        }
        let before = self.app_index;
        choice(
            ui,
            rect(x, 98., 322., 36.),
            &apps,
            &mut self.app_index,
            running,
        );
        let manual = self.app_index == 0;
        if before != self.app_index {
            self.manual_choice = manual;
        }
        text_block(
            ui,
            x,
            145.,
            322.,
            o.t(if running && !manual {
                "При остановке Sacred вернёт прежний выход."
            } else if running {
                "Верните обычный выход в микшере Windows."
            } else if self.sessions_failed {
                "Список приложений недоступен. Используйте микшер Windows."
            } else {
                "Нет в списке? Включите музыку и обновите список."
            }),
            12.,
            MUTED,
        );
        label(ui, x, 202., o.t("Наушники или колонки"), 13., MUTED, true);
        choice(
            ui,
            rect(x, 219., 322., 36.),
            &outputs,
            &mut self.output,
            running,
        );
        label(ui, x, 285., o.t("Виртуальный кабель"), 13., MUTED, true);
        if !running
            && !inputs.iter().any(|s| crate::cable::vb_cable(s))
            && button(
                ui,
                rect(x + 159., 268., 163., 30.),
                o.t("Скачать VB-CABLE"),
                CLEAR,
                o.accent(),
            )
        {
            self.vb_download();
        }
        choice(
            ui,
            rect(x, 302., 322., 36.),
            &inputs,
            &mut self.input,
            running,
        );
        let Some(cable) = inputs.get(self.input) else {
            return Ok(());
        };
        let Some(out) = outputs.get(self.output) else {
            return Ok(());
        };
        let signal = self.cable.as_ref().is_some_and(Cable::signal);
        let key = match (running, signal, manual) {
            (true, true, _) => "Кабель получает звук",
            (true, false, true) => {
                "Микшер Windows → приложение → Вывод → {0}. Общий выход не меняйте."
            }
            (true, false, false) => {
                "Ждём звук. Включите трек заново. Если тишина, проверьте выход в микшере Windows."
            }
            (false, _, true) => {
                "Сначала подключите кабель. Затем выберите его для приложения в микшере Windows."
            }
            _ => "Sacred переключит выход приложения. Для браузера это затронет все вкладки.",
        };
        text_block(
            ui,
            x,
            357.,
            322.,
            &o.t(key).replace("{0}", cable),
            13.,
            if signal { o.accent() } else { LIGHT },
        );
        let action = if running {
            "Остановить"
        } else if manual {
            "Подключить кабель"
        } else {
            "Подключить приложение"
        };
        if button(ui, rect(x, 436., 322., 40.), o.t(action), o.accent(), BASE) {
            if running {
                self.request_stop(false);
            } else {
                let details = if manual {
                    format!("{cable} → {out}")
                } else {
                    format!("{} → {cable} → {out}", apps[self.app_index])
                };
                self.ask(
                    "Звук приложения",
                    format!(
                        "{details}\n\n{}",
                        o.t("Убавьте громкость и поставьте музыку на паузу.")
                    ),
                    action,
                    Task::StartCable,
                );
            }
        }
        if button(
            ui,
            rect(x, 487., 322., 35.),
            o.t("Микшер Windows"),
            TILE,
            LIGHT,
        ) {
            platform::open("ms-settings:apps-volume")?;
        }
        Ok(())
    }
}
