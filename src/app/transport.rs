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
fn stamp(s: f64) -> String {
    let sec = s as u64;
    format!("{}:{:02}", sec / 60, sec % 60)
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
            && r.info().is_some()
        {
            if delta != 0 {
                r.skip(delta);
            } else {
                r.toggle();
            }
            return Ok(());
        }
        self.pick()
    }
    pub(super) fn shortcuts(&mut self, ctx: &Context) -> Result<(), String> {
        if ctx.input_mut(|i| take_press(i, Modifiers::CTRL, Key::O)) {
            return self.pick();
        }
        if ctx.input_mut(|i| take_press(i, Modifiers::NONE, Key::Space)) {
            return self.play(0);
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
        let can = remote
            .as_ref()
            .map_or([true; 3], |r| [r.can_previous, r.can_toggle, r.can_next]);
        for (i, (glyph, key)) in [
            ("\u{E892}", "Предыдущий трек"),
            (
                if playing { "\u{E769}" } else { "\u{E768}" },
                "Воспроизвести или приостановить",
            ),
            ("\u{E893}", "Следующий трек"),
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
            if !can[i] {
                target.disable();
                target.set_opacity(0.4);
            }
            if icon(
                &mut target,
                x,
                565.,
                glyph,
                if i == 1 { 19. } else { 16. },
                o.t(key),
                if i == 1 { o.accent() } else { CLEAR },
            ) {
                self.play(i as i32 - 1)?;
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
                o.t("Локальный файл").into(),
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
        line(
            ui,
            rect(238., 559., 291., 23.),
            &title,
            bold(14.),
            LIGHT,
            false,
        );
        line(
            ui,
            rect(238., 582., 291., 22.),
            &artist,
            FontId::proportional(12.),
            MUTED,
            false,
        );
        if !switch {
            line(
                ui,
                rect(773., 555., 220., 28.),
                &source,
                bold(13.),
                MUTED,
                true,
            );
        } else if !source.is_empty()
            && button(ui, rect(773., 555., 220., 28.), &source, CLEAR, MUTED)
        {
            if local {
                self.player.close();
            } else if let Some(r) = &self.media {
                r.switch();
            }
        }
        let rail = rect(540., 586., 445., 20.);
        let mut fraction = if len > 0. {
            (pos / len).clamp(0., 1.) as f32
        } else {
            0.
        };
        if seek && len > 0. {
            let response = ui
                .interact(rail, Id::new("seek"), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::PointingHand);
            if (response.is_pointer_button_down_on()
                || response.clicked()
                || response.drag_stopped())
                && let Some(pt) = ui.input(|i| i.pointer.latest_pos())
            {
                fraction = ((pt.x - rail.left()) / rail.width()).clamp(0., 1.);
                if response.clicked() || response.drag_stopped() {
                    if local {
                        self.player.seek(fraction as f64 * len)?;
                    } else if let Some(r) = &self.media {
                        r.seek(fraction as f64 * len);
                    }
                }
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
        for (key, required) in [(Key::Space, Modifiers::NONE), (Key::O, Modifiers::CTRL)] {
            // On Windows egui reports both Ctrl and the platform command modifier.
            let mods = if key == Key::O {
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
}
