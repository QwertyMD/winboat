use ksni::TrayMethods;
use std::io::Cursor;
use tauri::{AppHandle, Manager};

const ICON_32_PNG: &[u8] = include_bytes!("../icons/32x32.png");
const ICON_128_PNG: &[u8] = include_bytes!("../icons/128x128.png");

pub type TrayHandle = ksni::Handle<WinboatTray>;

fn decode_png_to_ksni_icon(bytes: &[u8]) -> Option<ksni::Icon> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_len = reader.output_buffer_size()?;
    let mut buf = vec![0u8; buf_len];
    let info = reader.next_frame(&mut buf).ok()?;
    let pixels = &buf[..info.buffer_size()];

    let argb = match info.color_type {
        png::ColorType::Rgba => {
            let mut out = Vec::with_capacity(pixels.len());
            for chunk in pixels.chunks_exact(4) {
                out.extend_from_slice(&[chunk[3], chunk[0], chunk[1], chunk[2]]);
            }
            out
        }
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((pixels.len() / 3) * 4);
            for chunk in pixels.chunks_exact(3) {
                out.extend_from_slice(&[0xff, chunk[0], chunk[1], chunk[2]]);
            }
            out
        }
        _ => return None,
    };

    Some(ksni::Icon {
        width: info.width as i32,
        height: info.height as i32,
        data: argb,
    })
}

fn load_tray_icons() -> Vec<ksni::Icon> {
    [ICON_32_PNG, ICON_128_PNG]
        .into_iter()
        .filter_map(decode_png_to_ksni_icon)
        .collect()
}

pub fn should_show_on_left_click(visible: bool, minimized: bool) -> bool {
    !visible || minimized
}

pub fn show_main_window(app: &AppHandle, focus_if_visible: bool) {
    let app_clone = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(win) = app_clone.get_webview_window("main") else {
            return;
        };
        let visible = win.is_visible().unwrap_or(false);
        let minimized = win.is_minimized().unwrap_or(false);

        if should_show_on_left_click(visible, minimized) {
            if minimized {
                let _ = win.unminimize();
            }
            if !visible {
                let _ = win.show();
            }
            let _ = win.set_focus();
        } else if focus_if_visible {
            let _ = win.set_focus();
        }
    });
}

pub struct WinboatTray {
    app: AppHandle,
    icons: Vec<ksni::Icon>,
    pub quitting: bool,
}

impl ksni::Tray for WinboatTray {
    const MENU_ON_ACTIVATE: bool = false;

    fn id(&self) -> String {
        "winboat".into()
    }

    fn title(&self) -> String {
        "WinBoat".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "WinBoat".into(),
            description: if self.quitting {
                "Shutting down...".into()
            } else {
                "Windows for Penguins".into()
            },
            icon_pixmap: self.icons.clone(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if !self.quitting {
            show_main_window(&self.app, false);
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem};

        vec![
            StandardItem {
                label: "Show".into(),
                enabled: !self.quitting,
                activate: Box::new(|this: &mut Self| {
                    if !this.quitting {
                        show_main_window(&this.app, true);
                    }
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: if self.quitting {
                    "Quitting...".into()
                } else {
                    "Quit".into()
                },
                enabled: !self.quitting,
                activate: Box::new(|this: &mut Self| {
                    this.quitting = true;
                    crate::request_quit(this.app.clone());
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub async fn spawn_tray(app: AppHandle) -> Result<TrayHandle, ksni::Error> {
    let tray = WinboatTray {
        app,
        icons: load_tray_icons(),
        quitting: false,
    };
    tray.assume_sni_available(true).spawn().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_embedded_png_icons_to_argb() {
        let icon32 = decode_png_to_ksni_icon(ICON_32_PNG).expect("32x32 icon should decode");
        assert_eq!(icon32.width, 32);
        assert_eq!(icon32.height, 32);
        assert_eq!(icon32.data.len(), 32 * 32 * 4);

        let icon128 = decode_png_to_ksni_icon(ICON_128_PNG).expect("128x128 icon should decode");
        assert_eq!(icon128.width, 128);
        assert_eq!(icon128.height, 128);
        assert_eq!(icon128.data.len(), 128 * 128 * 4);
    }

    #[test]
    fn converts_rgba_bytes_to_argb() {
        let mut encoded = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut encoded, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[10, 20, 30, 40]).unwrap();
        }
        let icon = decode_png_to_ksni_icon(&encoded).unwrap();
        assert_eq!(icon.width, 1);
        assert_eq!(icon.height, 1);
        assert_eq!(icon.data, vec![40, 10, 20, 30]);
    }

    #[test]
    fn left_click_only_shows_when_hidden_or_minimized() {
        assert!(should_show_on_left_click(false, false));
        assert!(should_show_on_left_click(false, true));
        assert!(should_show_on_left_click(true, true));
        assert!(!should_show_on_left_click(true, false));
    }
}
