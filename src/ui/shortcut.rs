//! System-wide shortcuts, registered through the desktop's own dialog.
use super::Msg;
use ashpd::desktop::Session;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use async_channel::Sender;
use gtk::glib;

pub const TOGGLE: &str = "toggle";
pub const PICK: &str = "color";
pub const EXTRACT: &str = "extract";

/// What the desktop calls them, and the keys to suggest.
const ALL: [(&str, &str, &str); 3] = [
    (TOGGLE, "Show or hide Santool", "CTRL+ALT+S"),
    (PICK, "Pick a color", "LOGO+SHIFT+c"),
    (EXTRACT, "Copy text from the screen", "LOGO+SHIFT+t"),
];

/// Shortcuts that work until this is closed.
pub struct Bound {
    session: Session<GlobalShortcuts>,
    task: glib::JoinHandle<()>,
    /// The keys of each shortcut, in the desktop's words.
    pub keys: Vec<(String, String)>,
}

impl Bound {
    /// Gives the keys back. Only dropping it would leave them taken.
    pub async fn close(self) {
        self.task.abort();
        let _ = self.session.close().await;
    }
}

/// A session can be given shortcuts only once, so all of them go together.
pub async fn bind(tx: Sender<Msg>, on: &[&str]) -> Result<Bound, ashpd::Error> {
    // Tells the desktop which app is asking. Works once the package is installed.
    if let Ok(id) = ashpd::AppID::try_from(crate::APP_ID) {
        let _ = ashpd::register_host_app(id).await;
    }
    let g = GlobalShortcuts::new().await?;
    let session = g.create_session(Default::default()).await?;
    let want: Vec<_> = ALL
        .iter()
        .filter(|s| on.contains(&s.0))
        .map(|(id, name, keys)| NewShortcut::new(*id, *name).preferred_trigger(*keys))
        .collect();
    let bound = async {
        g.bind_shortcuts(&session, &want, None, Default::default())
            .await?
            .response()
    };
    let got = match bound.await {
        Ok(got) => got,
        Err(e) => {
            let _ = session.close().await;
            return Err(e);
        }
    };
    let keys = got
        .shortcuts()
        .iter()
        .map(|s| (s.id().to_string(), s.trigger_description().to_string()))
        .collect();
    let mut events = Box::pin(g.receive_activated().await?);
    let task = glib::spawn_future_local(async move {
        let _keep = g;
        while let Some(e) =
            std::future::poll_fn(|c| futures_core::Stream::poll_next(events.as_mut(), c)).await
        {
            let token = e
                .options()
                .get("activation_token")
                .and_then(|v| <&str>::try_from(v).ok())
                .map(String::from);
            let _ = tx.try_send(match e.shortcut_id() {
                PICK => Msg::Pick(token, false),
                EXTRACT => Msg::Extract(token, false),
                _ => Msg::Toggle(token),
            });
        }
    });
    Ok(Bound {
        session,
        task,
        keys,
    })
}
