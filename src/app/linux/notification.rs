use std::collections::HashMap;

use mpris_server::zbus::export::ordered_stream::OrderedStreamExt;
use mpris_server::zbus::{self, Connection, Proxy, Variant};

use super::media_controls::NAME;
use crate::errors::report;
use crate::session::{Session, with_session};

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const STAYS: i32 = 0;

/// Stays until it is answered, and opens the window when it is chosen.
pub fn notify(title: &str, message: &str) {
    let (title, message) = (title.to_owned(), message.to_owned());
    std::thread::spawn(move || {
        report("notification", zbus::block_on(show(&title, &message)));
    });
}

async fn show(title: &str, message: &str) -> zbus::Result<()> {
    let connection = Connection::session().await?;
    let desktop = Proxy::new(&connection, SERVICE, PATH, SERVICE).await?;
    let mut answers = desktop.receive_all_signals().await?;
    let actions = ["default", "Open", "open", "Open Adrenaline"];
    let hints = HashMap::from([("desktop-entry", Variant::from(NAME))]);
    let notification = (
        "Adrenaline",
        0u32,
        NAME,
        title,
        message,
        actions.as_slice(),
        hints,
        STAYS,
    );
    let own: u32 = desktop.call("Notify", &notification).await?;
    while let Some(answer) = answers.next().await {
        let header = answer.header();
        let kind = header.member().map(|member| member.as_str());
        match (kind, answer.body().deserialize::<(u32, String)>()) {
            (Some("ActionInvoked"), Ok((id, _))) if id == own => {
                with_session(Session::show_window);
                return Ok(());
            }
            _ => {}
        }
        let closed = answer.body().deserialize::<(u32, u32)>();
        if kind == Some("NotificationClosed") && closed.is_ok_and(|(id, _)| id == own) {
            return Ok(());
        }
    }
    Ok(())
}
