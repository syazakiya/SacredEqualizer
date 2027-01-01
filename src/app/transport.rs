use super::*;

const FORMATS: &[&str] = &[
    "mp3", "wav", "flac", "m4a", "aac", "aif", "aiff", "ogg", "mp4", "wma",
];
fn take_press(input: &mut InputState, modifiers: Modifiers, key: Key) -> bool {
    let mut pressed = false;
    input.events.retain(|event| {
        if let Event::Key {
            key: k,
            modifiers: mods,
            pressed: true,
            repeat,
            ..
        } = event
            && *k == key
            && mods.matches_exact(modifiers)
        {
            // Consume repeats too, so holding Space cannot activate a focused button.
            pressed |= !repeat;
            return false;
        }
        true
    });
    pressed
}
fn playback_key(ctx: &Context) -> Option<i32> {
    // Focused faders use both horizontal arrows, including modified presses.
    let focused_widget = ctx.wants_keyboard_input();
    ctx.input_mut(|i| {
        if !i.focused {
            return None;
        }
        if take_press(i, Modifiers::NONE, Key::Space) {
            return Some(0);
        }
        if focused_widget {
            return None;
        }
        let previous = take_press(i, Modifiers::CTRL, Key::ArrowLeft);
        let next = take_press(i, Modifiers::CTRL, Key::ArrowRight);
        (previous != next).then_some(if previous { -1 } else { 1 })
    })
}
fn can_play(local: bool, remote: Option<&crate::media::Info>, delta: i32) -> bool {
    local
        || remote.is_some_and(|r| match delta {
            -1 => r.can_previous,
            0 => r.can_toggle,
            1 => r.can_next,
            _ => false,
        })
}
fn stamp(s: f64) -> String {
    let sec = s as u64;
    format!("{}:{:02}", sec / 60, sec % 60)
}
fn metadata_tip(ui: &Ui, area: Rect, text: &str, font: FontId, color: Color32) {
    let id = ui.id().with(("metadata", area.top() as i32));
    let response = ui.interact(area, id, Sense::hover());
    if response.hovered() {
        // Match art::line's layout so we can reuse egui's cached truncation result.
        let mut job =
            text::LayoutJob::simple_singleline(text.replace(['\r', '\n'], " "), font, color);
        job.wrap = text::TextWrapping::truncate_at_width(area.width());
        let galley = ui.painter().layout_job(job);
        if galley.elided {
            response.on_hover_text(galley.text());
        }
    }
}
fn seek_input(ui: &Ui, rail: Rect, len: f64, fraction: &mut f32) -> Option<f64> {
    if !ui.is_enabled() || !len.is_finite() || len <= 0. {
        return None;
    }
    let response = ui
        .interact(rail, Id::new("seek"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let commit = response.clicked_by(PointerButton::Primary)
        || response.drag_stopped_by(PointerButton::Primary);
    let adjusting =
        commit || (response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()));
    let pt = if adjusting {
        response.interact_pointer_pos()?
    } else {
        response.hover_pos()?
    };
    let target = ((pt.x - rail.left()) / rail.width()).clamp(0., 1.);
    let seconds = len * f64::from(target);
    if adjusting {
        *fraction = target;
    } else {
        response.on_hover_text_at_pointer(stamp(seconds + 0.0001));
    }
    commit.then_some(seconds)
}
fn decode(ctx: &Context, bytes: &[u8]) -> Option<TextureHandle> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    reader.limits(limits);
    let rgba = reader
        .decode()
        .ok()?
        .resize_to_fill(128, 128, image::imageops::FilterType::Triangle)
        .into_rgba8();
    Some(ctx.load_texture(
        "album",
        ColorImage::from_rgba_unmultiplied([128, 128], &rgba),
        TextureOptions::LINEAR,
    ))
}
impl Studio {
    fn playback(&mut self, task: Task) -> Result<(), String> {
        if self.settings.mix.boosted() && self.settings.opts.warnings && !self.allow {
            self.warn(task);
            Ok(())
        } else {
            self.perform(task)
        }
    }
    fn pick(&mut self) -> Result<(), String> {
        let o = self.settings.opts;
        if let Some(paths) = rfd::FileDialog::new()
            .set_title(o.t("Открыть музыку"))
            .add_filter(o.t("Открыть музыку"), FORMATS)
            .pick_files()
        {
            self.playback(Task::Open(paths))?;
        }
        Ok(())
    }
    fn play(&mut self, delta: i32) -> Result<(), String> {
        if self.player.loaded() {
            if delta != 0 {
                return self.playback(Task::Skip(delta));
            }
            if self.player.playing() {
                return self.player.toggle();
            }
            return self.playback(Task::Toggle);
        }
        if let Some(r) = &self.media
            && can_play(false, r.info().as_ref(), delta)
        {
            if delta != 0 {
                r.skip(delta);
            } else {
                r.toggle();
            }
        }
        Ok(())
    }
    pub(super) fn shortcuts(&mut self, ctx: &Context) -> Result<(), String> {
        if ctx.input_mut(|i| take_press(i, Modifiers::CTRL, Key::O)) {
            return self.pick();
        }
        if let Some(delta) = playback_key(ctx) {
            return self.play(delta);
        }
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        if !files.is_empty() {
            let paths: Vec<_> = files
                .into_iter()
                .filter_map(|f| f.path)
                .filter(|p| {
                    p.extension().is_some_and(|s| {
                        FORMATS.contains(&s.to_string_lossy().to_lowercase().as_str())
                    })
                })
                .collect();
            if paths.is_empty() {
                return Err(self
                    .settings
                    .opts
                    .t("Выберите музыкальные файлы, например MP3, FLAC или WAV.")
                    .into());
            }
            self.playback(Task::Open(paths))?;
        }
        Ok(())
    }
    pub(super) fn transport(&mut self, ui: &mut Ui) -> Result<(), String> {
        let o = self.settings.opts;
        let local = self.player.loaded();
        let remote = if local {
            None
        } else {
            self.media.as_ref().and_then(Media::info)
        };
        let playing = remote
            .as_ref()
            .map_or_else(|| self.player.playing(), |r| r.playing);
        let idle = !local && remote.is_none();
        for (i, (glyph, tip)) in [
            ("\u{E892}", format!("{} (Ctrl+←)", o.t("Предыдущий трек"))),
            (
                if playing { "\u{E769}" } else { "\u{E768}" },
                o.t(if idle {
                    "Открыть музыку (Ctrl+O)"
                } else {
                    "Воспроизвести или приостановить"
                })
                .to_owned(),
            ),
            ("\u{E893}", format!("{} (Ctrl+→)", o.t("Следующий трек"))),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 22. + i as f32 * 46.;
            let mut target = ui.new_child(
                UiBuilder::new()
                    .id_salt(("transport", i))
                    .max_rect(rect(x, 565., 40., 40.)),
            );
            let delta = i as i32 - 1;
            let open = idle && delta == 0;
            if !open && !can_play(local, remote.as_ref(), delta) {
                target.disable();
                // Preserve the original idle panel; dim unsupported session controls only.
                if !idle {
                    target.set_opacity(0.4);
                }
            }
            if icon(
                &mut target,
                x,
                565.,
                glyph,
                if i == 1 { 19. } else { 16. },
                &tip,
                if i == 1 { o.accent() } else { CLEAR },
            ) {
                if open {
                    self.pick()?;
                } else {
                    self.play(delta)?;
                }
            }
        }
        let art = remote.as_ref().and_then(|r| r.cover.as_ref());
        if let Some(data) = art {
            if self
                .cover
                .as_ref()
                .is_none_or(|c| !Arc::ptr_eq(&c.encoded, data))
            {
                self.cover = Some(Cover {
                    texture: decode(ui.ctx(), data),
                    encoded: data.clone(),
                });
            }
        } else {
            self.cover = None;
        }
        let p = ui.painter();
        let tile = rect(174., 559., 50., 50.);
        p.rect_filled(tile, 6., TILE);
        if let Some(tex) = self.cover.as_ref().and_then(|c| c.texture.as_ref()) {
            p.add(
                egui::epaint::RectShape::filled(tile, 6., Color32::WHITE)
                    .with_texture(tex.id(), rect(0., 0., 1., 1.)),
            );
        } else {
            mark(p, 183., 568., 32., None);
        }
        let switch = remote
            .as_ref()
            .is_none_or(|r| r.choices.len() > 1 || !r.automatic);
        let (title, artist, source, pos, len, seek) = if let Some(r) = remote {
            let title = if r.title.trim().is_empty() {
                o.t("Без названия").to_string()
            } else {
                r.title
            };
            let prefix = if r.automatic {
                format!("{} · ", o.t("Авто"))
            } else {
                String::new()
            };
            let suffix = if switch { "  ↻" } else { "" };
            let artist = if r.title_only {
                o.t("Вкладка браузера · только название").to_owned()
            } else {
                r.artist
            };
            (
                title,
                artist,
                format!("{prefix}{}{suffix}", r.source),
                r.position,
                r.duration,
                r.can_seek,
            )
        } else if local {
            (
                self.player.title(),
                o.t(if !self.player.waiting() {
                    "Локальный файл"
                } else if self.selected.id.is_empty() {
                    "Выход отключён · позиция сохранена"
                } else {
                    "На паузе · нажмите ▶ для продолжения"
                })
                .into(),
                o.t("К медиапанели").into(),
                self.player.position(),
                self.player.duration(),
                true,
            )
        } else {
            (
                o.t("Включите музыку").into(),
                o.t("Или выберите файл").into(),
                String::new(),
                0.,
                0.,
                false,
            )
        };
        for (area, text, font, color) in [
            (rect(238., 559., 291., 23.), &title, bold(14.), LIGHT),
            (
                rect(238., 582., 291., 22.),
                &artist,
                FontId::proportional(12.),
                MUTED,
            ),
        ] {
            line(ui, area, text, font.clone(), color, false);
            metadata_tip(ui, area, text, font, color);
        }
        if !source.is_empty() {
            let area = rect(773., 555., 220., 28.);
            if switch {
                if button(ui, area, &source, CLEAR, MUTED) {
                    if local {
                        self.player.close();
                    } else if let Some(r) = &self.media {
                        r.switch();
                    }
                }
                metadata_tip(ui, area.shrink2(vec2(5., 0.)), &source, bold(13.), MUTED);
            } else {
                line(ui, area, &source, bold(13.), MUTED, true);
                metadata_tip(ui, area, &source, bold(13.), MUTED);
            }
        }
        let rail = rect(540., 586., 445., 20.);
        let mut fraction = if len > 0. {
            (pos / len).clamp(0., 1.) as f32
        } else {
            0.
        };
        if seek && let Some(seconds) = seek_input(ui, rail, len, &mut fraction) {
            if local {
                self.player.seek(seconds)?;
            } else if let Some(r) = &self.media {
                r.seek(seconds);
            }
        }
        label(
            ui,
            540.,
            569.,
            &format!("{} / {}", stamp(len * fraction as f64 + 0.0001), stamp(len)),
            12.,
            MUTED,
            false,
        );
        ui.painter().rect_filled(
            rect(540., 594., 445., 4.),
            2.,
            Color32::from_rgb(48, 51, 61),
        );
        if fraction > 0. {
            let mut mesh = Mesh::default();
            for (x, c) in [
                (540., o.accent()),
                (540. + 445. * fraction, Color32::from_rgb(189, 145, 255)),
            ] {
                for y in [594., 598.] {
                    mesh.colored_vertex(pos2(x, y), c);
                }
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 2, 3);
            ui.painter().add(mesh);
        }
        if icon(
            ui,
            1012.,
            565.,
            "\u{E8E5}",
            16.,
            o.t("Открыть музыку (Ctrl+O)"),
            CLEAR,
        ) {
            self.pick()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_shortcuts_fire_once_per_press_with_exact_modifiers() {
        let ctx = Context::default();
        for (key, required) in [
            (Key::Space, Modifiers::NONE),
            (Key::O, Modifiers::CTRL),
            (Key::ArrowLeft, Modifiers::CTRL),
            (Key::ArrowRight, Modifiers::CTRL),
        ] {
            // On Windows egui reports both Ctrl and the platform command modifier.
            let mods = if required.ctrl {
                Modifiers::CTRL | Modifiers::COMMAND
            } else {
                required
            };
            let frame = |modifiers, pressed, expected| {
                let input = RawInput {
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    ctx.input_mut(|i| {
                        assert_eq!(take_press(i, required, key), expected);
                        assert_eq!(
                            i.key_pressed(key),
                            pressed && !modifiers.matches_exact(required)
                        );
                    })
                });
            };
            frame(mods, true, true);
            frame(mods, true, false);
            frame(mods, false, false);
            frame(mods, true, true);
            frame(mods, false, false);
            for extra in [Modifiers::SHIFT, Modifiers::ALT] {
                frame(mods | extra, true, false);
                frame(mods | extra, false, false);
            }
        }
    }

    #[test]
    fn track_shortcuts_leave_slider_keys_alone() {
        for (key, delta) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
            for (focused, modifiers, expected) in [
                (false, Modifiers::CTRL, Some(delta)),
                (false, Modifiers::NONE, None),
                (true, Modifiers::CTRL, None),
            ] {
                let input = RawInput {
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                };
                let _ = Context::default().run(input, |ctx| {
                    if focused {
                        ctx.memory_mut(|m| m.request_focus(Id::new("slider")));
                    }
                    assert_eq!(playback_key(ctx), expected);
                    assert_eq!(ctx.input(|i| i.key_pressed(key)), expected.is_none());
                });
            }
        }
    }

    #[test]
    fn playback_respects_session_capabilities() {
        let remote = crate::media::Info {
            can_next: true,
            ..Default::default()
        };
        for delta in [-1, 0, 1] {
            assert!(!can_play(false, None, delta));
            assert!(can_play(true, None, delta));
            assert_eq!(can_play(false, Some(&remote), delta), delta == 1);
        }
    }

    // Headless egui needs one frame for hit testing and one to size the tooltip.
    fn hover_text(mut show: impl FnMut(&Ui, Rect)) -> Vec<String> {
        let ctx = Context::default();
        let area = rect(50., 50., 100., 20.);
        let mut output = FullOutput::default();
        for frame in 0..4 {
            let input = RawInput {
                events: if frame == 0 {
                    vec![Event::PointerMoved(area.center())]
                } else {
                    vec![]
                },
                time: Some(frame as f64),
                ..Default::default()
            };
            output = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| show(ui, area));
            });
        }
        output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_truncated_metadata_gets_a_tooltip() {
        let tips = |text: &str| {
            hover_text(|ui, area| {
                metadata_tip(ui, area, text, FontId::proportional(14.), LIGHT);
            })
        };
        assert!(tips("Track").is_empty());
        let title = "Very long track title with additional credits";
        assert_eq!(tips(title), [title]);
    }

    #[test]
    fn hover_previews_time_without_seeking_or_moving_playhead() {
        let tips = |len| {
            hover_text(|ui, area| {
                let mut fraction = 0.25;
                assert_eq!(seek_input(ui, area, len, &mut fraction), None);
                assert_eq!(fraction, 0.25);
            })
        };
        assert_eq!(tips(180.), ["1:30"]);
        assert!(tips(0.).is_empty());
    }

    #[test]
    fn drag_previews_until_release_and_clamps_outside_the_rail() {
        let ctx = Context::default();
        let rail = rect(50., 50., 100., 20.);
        let frame = |event| {
            let mut result = (0.25, None);
            let input = RawInput {
                events: vec![event],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    result.1 = seek_input(ui, rail, 180., &mut result.0);
                });
            });
            result
        };
        let click = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let end = rail.right_center() + vec2(20., 0.);
        frame(Event::PointerMoved(rail.center()));
        assert_eq!(frame(click(rail.center(), true)), (0.5, None));
        assert_eq!(frame(Event::PointerMoved(end)), (1., None));
        assert_eq!(frame(click(end, false)), (1., Some(180.)));
    }
}
