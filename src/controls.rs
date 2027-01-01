//! Fixed-coordinate controls for the two main panels. Only committed gestures
//! leave this module; during capture the readout and thumb have a local preview.

mod analyzer;
mod paint;

use crate::mix::{HZ, Mix};
use crate::settings::Options;
use egui::{
    Color32, CursorIcon, Event, EventFilter, FontFamily, FontId, Key, MouseWheelUnit, Painter,
    PointerButton, Pos2, Rect, Response, Sense, Ui, WidgetInfo, WidgetType, pos2,
};
use paint::{MUTED, rect, rgb, signed};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Edit(Mix),
    Master,
}

#[derive(Default)]
pub struct Controls {
    bass: Fader,
    master: Fader,
    bands: [Fader; 10],
    analyzer: analyzer::Analyzer,
}

impl Controls {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        mix: Mix,
        opts: &Options,
        levels: [f32; 40],
        master_label: &str,
    ) -> Option<Action> {
        let top = rect(18., 52., 1044., 236.);
        let bottom = rect(18., 299., 1044., 242.);
        paint::panels(ui.painter(), top, bottom, opts);

        let mut next = mix;
        if let Some(value) = self.bass.show(ui, opts, Control::Bass, mix.bass) {
            next.bass = value;
            // A reduction must not also move the boost to a different frequency.
            next.legacy_bass = mix.legacy_bass && value > 0 && value < mix.bass;
        }
        let mut master_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("master")
                .max_rect(Control::Master.area()),
        );
        if !mix.enabled {
            master_ui.disable();
        }
        if let Some(value) = self
            .master
            .show(&master_ui, opts, Control::Master, mix.master)
        {
            next.master = value;
        }
        let master_clicked = master_subtitle(ui, opts, mix, master_label);
        let p = ui.painter();
        self.analyzer.show(p, opts, mix, levels);

        for (i, band) in self.bands.iter_mut().enumerate() {
            if let Some(value) = band.show(ui, opts, Control::Band(i), mix.bands[i]) {
                next.bands[i] = value;
            }
        }
        if button(
            ui,
            opts,
            rect(1003., 421., 40., 40.),
            "\u{e72c}",
            opts.t("Сбросить уровни"),
            MUTED,
        ) {
            next.bass = 0;
            next.legacy_bass = false;
            next.master = 0;
            next.auto = true;
            next.bands = [0; 10];
        }

        // The original fades each panel as a single layer. The power button
        // sits above this fade, so it stays legible while bypassed.
        let power = if opts.reduce_motion {
            f32::from(mix.enabled)
        } else {
            ui.ctx().animate_bool_with_time_and_easing(
                ui.id().with("processing"),
                mix.enabled,
                0.18,
                egui::emath::easing::cubic_out,
            )
        };
        if power < 1. {
            let dim = rgb(0x0a0b0e).gamma_multiply(0.60 * (1. - power));
            p.rect_filled(top, 14, dim);
            p.rect_filled(bottom, 14, dim);
        }
        if button(
            ui,
            opts,
            rect(1003., 358., 40., 40.),
            "\u{e7e8}",
            opts.t(if mix.enabled {
                "Выключить обработку"
            } else {
                "Включить обработку"
            }),
            if mix.enabled { opts.accent() } else { MUTED },
        ) {
            next.enabled = !mix.enabled;
            next.master = 0;
        }

        if master_clicked {
            Some(Action::Master)
        } else if next != mix {
            ui.ctx().request_repaint();
            Some(Action::Edit(next))
        } else {
            None
        }
    }
}

fn master_subtitle(ui: &Ui, opts: &Options, mix: Mix, text: &str) -> bool {
    if text.is_empty() {
        let reserve = mix.reserve();
        if mix.enabled && reserve > 0 {
            let label = format!(
                "{} {} {}",
                opts.t("Компенсация:"),
                signed(-reserve),
                opts.t("дБ")
            );
            paint::label(ui.painter(), pos2(948., 258.), label, 11., MUTED, false);
        }
        return false;
    }

    let (tip, color) = if text == opts.t("Модуль недоступен  ›") {
        ("Восстановить усилитель", rgb(0xffb077))
    } else {
        let tip = if text == opts.t("Обновить усилитель  ›") {
            "Обновить усилитель  ›"
        } else if !mix.enabled {
            "Включить обработку"
        } else if mix.drive_version != 0 {
            "Отключить усилитель"
        } else {
            "Подключить усилитель"
        };
        let on = mix.enabled && mix.drive_version != 0 && mix.master > 0;
        (tip, if on { opts.accent() } else { rgb(0xeff1f6) })
    };
    button(
        ui,
        opts,
        rect(845., 247., 206., 29.),
        text,
        opts.t(tip),
        color,
    )
}

fn button(ui: &Ui, opts: &Options, area: Rect, text: &str, tip: &str, color: Color32) -> bool {
    let id = ui.id().with(("eq-button", area.top() as i32));
    let response = ui
        .interact(area, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, response.enabled(), tip));
    let mut zoom = 1.;
    if !opts.reduce_motion {
        let animate = |key, on| {
            ui.ctx().animate_bool_with_time_and_easing(
                id.with(key),
                on,
                0.13,
                egui::emath::easing::cubic_out,
            )
        };
        zoom += 0.055 * animate("hover", response.hovered() || response.has_focus());
        zoom -= 0.115 * animate("press", response.is_pointer_button_down_on());
    }
    let font = if area.width() == 40. {
        FontId::new(16. * zoom, FontFamily::Name("icons".into()))
    } else {
        FontId::new(12. * zoom, FontFamily::Name("bold".into()))
    };
    ui.painter().text(
        area.center(),
        egui::Align2::CENTER_CENTER,
        text,
        font,
        color,
    );
    response.on_hover_text(tip).clicked()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Control {
    Bass,
    Master,
    Band(usize),
}

impl Control {
    fn area(self) -> Rect {
        match self {
            Self::Bass => rect(11., 53., 242., 222.),
            Self::Master => rect(827., 53., 242., 222.),
            Self::Band(i) => rect(74. + 91. * i as f32, 317., 82., 204.),
        }
    }

    fn caption(self, opts: &Options) -> String {
        match self {
            Self::Bass => opts.t("Бас").to_owned(),
            Self::Master => opts.t("Общее усиление").to_owned(),
            Self::Band(i) if HZ[i] < 1000 => HZ[i].to_string(),
            Self::Band(i) => format!("{} {}", HZ[i] / 1000, opts.t("кГц")),
        }
    }

    fn limit(self, value: f32) -> f32 {
        match self {
            Self::Bass => value.clamp(0., 24.),
            Self::Master => value.clamp(0., 48.),
            Self::Band(_) => value.clamp(-12., 12.),
        }
    }
}

struct Drag {
    last: Pos2,
    horizontal: Option<bool>,
    position: f32,
}

impl Drag {
    fn update(&mut self, kind: Control, pointer: Pos2, speed: usize, fine: bool) {
        if matches!(kind, Control::Band(_)) {
            self.position = kind.limit((411. - pointer.y) / 6.).round_ties_even();
            return;
        }
        // Master locks to the first deliberate axis for the entire gesture.
        let movement = pointer - self.last;
        if self.horizontal.is_none() {
            if movement.abs().max_elem() < 2. {
                return;
            }
            self.horizontal = Some(movement.x.abs() > movement.y.abs());
        }
        let delta = if self.horizontal == Some(true) {
            movement.x
        } else {
            -movement.y
        };
        let mut distance = match speed {
            0 => 8.,
            1 => 5.,
            _ => 3.,
        };
        if kind == Control::Master {
            distance *= 0.75;
        }
        self.position = kind.limit(self.position + delta / if fine { 12. } else { distance });
        self.last = pointer;
    }
}

#[derive(Default)]
struct Fader {
    drag: Option<Drag>,
    last_click: Option<Pos2>,
    wheel: f32,
    target: Option<i32>,
    from: f32,
    changed: f64,
}

impl Fader {
    fn show(&mut self, ui: &Ui, opts: &Options, kind: Control, value: i32) -> Option<i32> {
        let area = kind.area();
        let id = ui.id().with(("eq-fader", kind));
        let response = ui.interact(area, id, Sense::click_and_drag());
        let caption = kind.caption(opts);
        let edit = self.input(&response, opts, kind, value);
        let hover = response.hovered() || response.has_focus() || self.drag.is_some();
        let position = if let Some(drag) = &self.drag {
            drag.position
        } else if let Some(new) = edit {
            self.target = None;
            new as f32
        } else {
            self.level(ui.painter(), value, opts.reduce_motion)
        };
        let display = if self.drag.is_some() {
            position.round_ties_even() as i32
        } else {
            edit.unwrap_or(value)
        };
        response.widget_info(|| WidgetInfo::slider(response.enabled(), display as f64, &caption));
        let view = paint::FaderView {
            kind,
            caption: &caption,
            position,
            display,
            hover,
        };
        view.paint(ui.painter(), opts);

        let cursor = if kind == Control::Master {
            CursorIcon::Move
        } else {
            CursorIcon::ResizeVertical
        };
        let response = response.on_hover_and_drag_cursor(cursor);
        if response.hovered() && self.drag.is_none() {
            let hint = opts.t(if kind == Control::Master {
                "· тяните вверх или вправо для усиления, двойной щелчок — 0 дБ"
            } else {
                "· тяните вверх или вниз, двойной щелчок — 0 дБ"
            });
            let mut tip = format!("{caption} {}", hint.trim());
            if !matches!(kind, Control::Band(_)) {
                tip.push(' ');
                tip.push_str(opts.t("· Shift — точно").trim());
            }
            response.on_hover_text(tip);
        }
        edit
    }

    fn input(&mut self, r: &Response, opts: &Options, kind: Control, value: i32) -> Option<i32> {
        let ctx = &r.ctx;
        if !r.enabled() || !ctx.input(|i| i.focused) {
            self.drag = None;
            return None;
        }
        let clicked = r.clicked_by(PointerButton::Primary);
        let pressed = r.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_pressed());
        if clicked || pressed {
            r.request_focus();
        }
        if r.has_focus() {
            ctx.memory_mut(|mem| {
                mem.set_focus_lock_filter(
                    r.id,
                    EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
        }
        // egui counts consecutive clicks globally. A quick jump to a
        // neighboring band is a new adjustment, not a reset.
        let reset = clicked
            && (r.double_clicked() || r.triple_clicked())
            && self
                .last_click
                .zip(r.interact_pointer_pos())
                .is_some_and(|(a, b)| a.distance(b) < 5.);
        if clicked {
            self.last_click = if reset {
                None
            } else {
                r.interact_pointer_pos()
            };
        } else if r.dragged() {
            self.last_click = None;
        }
        if reset {
            self.drag = None;
            return (value != 0).then_some(0);
        }

        if (pressed || clicked && self.drag.is_none())
            && let Some(pos) = r.interact_pointer_pos()
        {
            self.drag = Some(Drag {
                last: ctx.input(|i| i.pointer.press_origin()).unwrap_or(pos),
                horizontal: (kind != Control::Master).then_some(false),
                position: value as f32,
            });
        }
        let mut steps = 0;
        let mut zero = false;
        if r.hovered() || r.has_focus() {
            let focused = r.has_focus();
            ctx.input(|i| {
                if focused {
                    steps = (i.num_presses(Key::ArrowUp) + i.num_presses(Key::ArrowRight)) as i32
                        - (i.num_presses(Key::ArrowDown) + i.num_presses(Key::ArrowLeft)) as i32;
                    zero = i.key_pressed(Key::Home) || i.key_pressed(Key::Num0);
                }
                if r.hovered() {
                    for event in &i.events {
                        if let Event::MouseWheel { unit, delta, .. } = event {
                            self.wheel += match unit {
                                MouseWheelUnit::Point => delta.y / 40.,
                                MouseWheelUnit::Line | MouseWheelUnit::Page => delta.y,
                            };
                        }
                    }
                    steps += self.wheel.trunc() as i32;
                    self.wheel = self.wheel.fract();
                }
            });
        }

        let target = if let Some(drag) = &mut self.drag {
            let (released, down, fine) = ctx.input(|i| {
                (
                    i.pointer.primary_released(),
                    i.pointer.primary_down(),
                    i.modifiers.shift,
                )
            });
            // A quick press/release may move beyond egui's click threshold
            // before it reports a drag. Keep the final captured position.
            if let Some(pos) = r
                .interact_pointer_pos()
                .or_else(|| ctx.input(|i| i.pointer.interact_pos()))
            {
                drag.update(kind, pos, opts.speed, fine);
            }
            if zero || steps != 0 {
                drag.position = if zero {
                    0.
                } else {
                    kind.limit(drag.position + steps as f32)
                };
            }
            if !released {
                if !down || !r.is_pointer_button_down_on() {
                    self.drag = None;
                }
                return None;
            }
            let target = drag.position.round_ties_even() as i32;
            self.drag = None;
            target
        } else if zero {
            0
        } else if steps == 0 {
            return None;
        } else {
            kind.limit(value as f32 + steps as f32) as i32
        };
        (target != value).then_some(target)
    }

    // Presets and reset ease to the new levels. Direct adjustments snap.
    fn level(&mut self, p: &Painter, value: i32, reduced: bool) -> f32 {
        let now = p.ctx().input(|i| i.time);
        let Some(previous) = self.target.replace(value) else {
            self.from = value as f32;
            return self.from;
        };
        let mut t = ((now - self.changed) / 0.22).clamp(0., 1.) as f32;
        if previous != value {
            self.from = egui::lerp(
                self.from..=previous as f32,
                egui::emath::easing::cubic_out(t),
            );
            self.changed = now;
            t = 0.;
        }
        if !reduced && t < 1. && self.from != value as f32 {
            p.ctx().request_repaint();
            egui::lerp(self.from..=value as f32, egui::emath::easing::cubic_out(t))
        } else {
            value as f32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypassed_master_does_not_preview_or_commit_a_drag() {
        let ctx = egui::Context::default();
        crate::art::setup(&ctx, true);
        let mut controls = Controls::default();
        let opts = Options {
            reduce_motion: true,
            ..Default::default()
        };
        let start = pos2(948., 155.);
        let end = pos2(948., 125.);
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for enabled in [false, true] {
            let mix = Mix {
                enabled,
                ..Default::default()
            };
            let mut frame = |event| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, crate::art::SIZE)),
                    events: vec![event],
                    ..Default::default()
                };
                let mut action = None;
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        action = controls.show(ui, mix, &opts, [0.; 40], "");
                    });
                });
                (controls.master.drag.is_some(), action)
            };
            frame(Event::PointerMoved(start));
            assert_eq!(frame(pointer(start, true)), (enabled, None));
            assert_eq!(frame(Event::PointerMoved(end)), (enabled, None));
            let expected = enabled.then_some(Action::Edit(Mix { master: 8, ..mix }));
            assert_eq!(frame(pointer(end, false)), (false, expected));
        }
    }

    #[test]
    fn master_locks_one_axis_and_spans_the_full_range_at_each_speed() {
        for (speed, travel) in [288., 180., 108.].into_iter().enumerate() {
            let mut drag = Drag {
                last: Pos2::ZERO,
                horizontal: None,
                position: 0.,
            };
            drag.update(Control::Master, pos2(1., -1.), speed, false);
            assert_eq!(drag.horizontal, None);
            drag.update(Control::Master, pos2(24., 0.), speed, true);
            drag.update(Control::Master, pos2(120., 80.), speed, true);
            assert_eq!(drag.position, 10.);
            drag.update(Control::Master, pos2(120. - travel, 0.), speed, false);
            assert_eq!(drag.position, 0.);
            drag.update(Control::Master, pos2(120., 0.), speed, false);
            assert_eq!(drag.position, 48.);
        }
    }
}
