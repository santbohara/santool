//! The tray icon. Talks to the desktop over the local session bus only.
use super::Msg;
use async_channel::Sender;

pub struct Tray {
    pub tx: Sender<Msg>,
    icon: Vec<ksni::Icon>,
}

impl Tray {
    pub fn new(tx: Sender<Msg>) -> Self {
        let icon = image::load_from_memory(include_bytes!("../../data/tray.png"))
            .map(|i| {
                let i = i.to_rgba8();
                let (width, height) = (i.width() as i32, i.height() as i32);
                let data = i.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
                vec![ksni::Icon {
                    width,
                    height,
                    data,
                }]
            })
            .unwrap_or_default();
        Tray { tx, icon }
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        crate::APP_ID.into()
    }
    fn title(&self) -> String {
        crate::APP_NAME.into()
    }
    fn icon_name(&self) -> String {
        crate::APP_ID.into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icon.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: crate::APP_NAME.into(),
            description: "Click to show or hide".into(),
            ..Default::default()
        }
    }
    fn activate(&mut self, _: i32, _: i32) {
        let _ = self
            .tx
            .try_send(Msg::Toggle(ksni::current_xdg_activation_token()));
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let item = |label: &str, f: fn() -> Msg| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |t: &mut Self| {
                    let _ = t.tx.try_send(f());
                }),
                ..Default::default()
            }
            .into()
        };
        vec![
            item("Open Santool", || {
                Msg::Show(ksni::current_xdg_activation_token())
            }),
            item("Pick a color", || {
                Msg::Pick(ksni::current_xdg_activation_token(), true)
            }),
            item("Copy text from the screen", || {
                Msg::Extract(ksni::current_xdg_activation_token(), true)
            }),
            item("Clear everything", || Msg::Clear),
            MenuItem::Separator,
            item("Quit", || Msg::Quit),
        ]
    }
    fn watcher_online(&self) {
        let _ = self.tx.try_send(Msg::TrayReady(true));
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        let _ = self.tx.try_send(Msg::TrayReady(false));
        true
    }
}
