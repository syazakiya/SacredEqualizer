use crate::settings::Options;
use egui::{Context, ViewportCommand};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

pub struct Tray {
    _handle: TrayIcon,
    open: MenuItem,
    quit: MenuItem,
}
pub fn show(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
    ctx.request_repaint();
}
impl Tray {
    pub fn new(
        ctx: &Context,
        opts: Options,
        icon: egui::IconData,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let open = MenuItem::new(opts.t("Открыть"), true, None);
        let quit = MenuItem::new(opts.t("Полностью выйти"), true, None);
        let menu = Menu::with_items(&[&open, &PredefinedMenuItem::separator(), &quit])?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Sacred Equalizer")
            .with_icon(tray_icon::Icon::from_rgba(
                icon.rgba,
                icon.width,
                icon.height,
            )?)
            .build()?;
        let restore = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |ev| {
            if matches!(
                ev,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show(&restore);
            }
        }));
        let ctx = ctx.clone();
        let id = quit.id().clone();
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            show(&ctx);
            if ev.id == id {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }));
        Ok(Self {
            _handle: tray,
            open,
            quit,
        })
    }
    pub fn localize(&self, opts: Options) {
        self.open.set_text(opts.t("Открыть"));
        self.quit.set_text(opts.t("Полностью выйти"));
    }
}
