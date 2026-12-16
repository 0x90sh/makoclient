use crate::chat::{self, Translations};

/// The English text of the translation keys a server sends as a kick reason
/// (public vanilla wording). A key that is not listed comes back unchanged.
pub fn vanilla_disconnect_text(reason: &str) -> String {
    let text = match reason.trim() {
        "multiplayer.disconnect.server_shutdown" => "Server closed",
        "multiplayer.disconnect.kicked" => "Kicked by an operator",
        "multiplayer.disconnect.banned" => "You are banned from this server",
        "multiplayer.disconnect.not_whitelisted" => "You are not white-listed on this server!",
        "multiplayer.disconnect.server_full" => "The server is full!",
        "multiplayer.disconnect.duplicate_login" => "You logged in from another location",
        "multiplayer.disconnect.idling" => "You have been idle for too long!",
        "multiplayer.disconnect.flying" => "Flying is not enabled on this server",
        "multiplayer.disconnect.generic" => "Disconnected",
        "disconnect.timeout" => "Timed out",
        "disconnect.closed" => "Connection closed",
        "disconnect.lost" => "Connection Lost",
        "disconnect.kicked" => "Was kicked from the game",
        "disconnect.endOfStream" => "End of stream",
        _ => return reason.to_string(),
    };
    text.to_string()
}

/// The text vanilla shows for a refused or timed out connection, instead of
/// the internal "cannot configure host:port: io error: ... (os error 111)".
pub fn friendly_connect_error(error: &anyhow::Error, address: &str) -> Option<String> {
    if let Some(mako_protocol::Error::LoginDisconnected(reason)) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<mako_protocol::Error>())
    {
        return Some(vanilla_disconnect_text(&chat::plain(&chat::parse(
            reason,
            &Translations::default(),
        ))));
    }
    let kind =
        error
            .chain()
            .find_map(|cause| match cause.downcast_ref::<mako_protocol::Error>() {
                Some(mako_protocol::Error::Io(io)) => Some(io.kind()),
                _ => cause
                    .downcast_ref::<std::io::Error>()
                    .map(std::io::Error::kind),
            })?;
    match kind {
        std::io::ErrorKind::ConnectionRefused => Some(format!(
            "Connection refused: no further information: {address}"
        )),
        std::io::ErrorKind::TimedOut => Some(format!(
            "Connection timed out: no further information: {address}"
        )),
        // A read that waited too long: Linux reports it as WouldBlock.
        std::io::ErrorKind::WouldBlock => Some("Timed out".into()),
        _ => None,
    }
}

#[cfg(test)]
mod friendly_connect_error_tests {
    use super::friendly_connect_error;
    use anyhow::Context;

    #[test]
    fn kick_reason_keys_read_as_english() {
        assert_eq!(
            super::vanilla_disconnect_text("multiplayer.disconnect.server_shutdown"),
            "Server closed"
        );
        assert_eq!(super::vanilla_disconnect_text("Banned: x"), "Banned: x");
    }

    #[test]
    fn refused_and_timed_out_connections_read_like_vanilla() {
        let refused = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
        let error = Err::<(), _>(refused)
            .context("cannot configure h:1")
            .unwrap_err();
        assert_eq!(
            friendly_connect_error(&error, "h:1").as_deref(),
            Some("Connection refused: no further information: h:1")
        );
        let timed_out = std::io::Error::from(std::io::ErrorKind::TimedOut);
        assert!(friendly_connect_error(&anyhow::Error::new(timed_out), "h:1").is_some());
        let wrapped = Err::<(), _>(mako_protocol::Error::Io(std::io::Error::from(
            std::io::ErrorKind::ConnectionRefused,
        )))
        .context("cannot configure h:1")
        .unwrap_err();
        assert!(friendly_connect_error(&wrapped, "h:1").is_some());
        let slow = std::io::Error::from(std::io::ErrorKind::WouldBlock);
        assert_eq!(
            friendly_connect_error(&anyhow::Error::new(slow), "h:1").as_deref(),
            Some("Timed out")
        );
        assert!(friendly_connect_error(&anyhow::anyhow!("other"), "h:1").is_none());
    }
}
