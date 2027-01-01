use crate::settings::Options;
use egui::{Context, ViewportCommand};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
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
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}

/// Keep the window eligible for WM_PAINT. A hidden HWND cannot service
/// winit redraw requests, leaving eframe polling and tray commands stuck.
/// If Explorer is unavailable, ordinary minimization is still usable.
pub fn taskbar_button(frame: &eframe::Frame, show: bool) {
    use windows::Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{ITaskbarList, TaskbarList},
    };
    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(window.hwnd.get() as _);
    // winit initializes COM on the window thread. Use the frame's own HWND
    // only for the duration of this call, including after an Explorer restart.
    unsafe {
        let Ok(list) =
            CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
        else {
            return;
        };
        if list.HrInit().is_ok() {
            let _ = if show {
                list.AddTab(hwnd)
            } else {
                list.DeleteTab(hwnd)
            };
        }
    }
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
            if ev.id == id {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                show(&ctx);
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
