//! A system-wide shortcut, registered through the desktop's own dialog.
use super::Msg;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use async_channel::Sender;
use gtk::glib;

pub async fn bind(tx: Sender<Msg>) -> Result<(String, glib::JoinHandle<()>), ashpd::Error> {
    // Tells the desktop which app is asking. Works once the package is installed.
    if let Ok(id) = ashpd::AppID::try_from(crate::APP_ID) {
        let _ = ashpd::register_host_app(id).await;
    }
    let g = GlobalShortcuts::new().await?;
    let session = g.create_session(Default::default()).await?;
    let want = [NewShortcut::new("toggle", "Show or hide Santool").preferred_trigger("CTRL+ALT+S")];
    let got = g
        .bind_shortcuts(&session, &want, None, Default::default())
        .await?
        .response()?;
    let keys = got
        .shortcuts()
        .first()
        .map(|s| s.trigger_description().to_string())
        .unwrap_or_default();
    let mut events = Box::pin(g.receive_activated().await?);
    let task = glib::spawn_future_local(async move {
        // The shortcut lasts as long as the session is kept.
        let _keep = (g, session);
        while let Some(e) =
            std::future::poll_fn(|c| futures_core::Stream::poll_next(events.as_mut(), c)).await
        {
            let token = e
                .options()
                .get("activation_token")
                .and_then(|v| <&str>::try_from(v).ok())
                .map(String::from);
            let _ = tx.try_send(Msg::Toggle(token));
        }
    });
    Ok((keys, task))
}
