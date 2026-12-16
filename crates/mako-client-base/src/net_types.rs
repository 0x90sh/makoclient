use anyhow::{Context, Result};
use mako_auth::GameSession;
use mako_protocol::client::ClientSettingsConfig;
use mako_protocol::play::server_ui::TitleAction;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub explicit_port: bool,
    pub name: String,
    pub session: Option<GameSession>,
    pub view_distance: Option<u8>,
    pub client_settings: Option<ClientSettingsConfig>,
    pub record_packets: bool,
}

impl Target {
    pub fn parse(address: &str, name: &str) -> Result<Self> {
        let (host, port) =
            mako_protocol::resolve::split_address(address).context("invalid server address")?;
        Ok(Self {
            host,
            port: port.unwrap_or(mako_protocol::resolve::DEFAULT_PORT),
            explicit_port: port.is_some(),
            name: name.to_string(),
            session: None,
            view_distance: None,
            client_settings: None,
            record_packets: false,
        })
    }

    pub fn with_session(mut self, session: Option<GameSession>) -> Self {
        if let Some(session) = &session {
            self.name.clone_from(&session.name);
        }
        self.session = session;
        self
    }
}

pub fn parse_uuid(text: &str) -> Option<u128> {
    let hex: String = text.chars().filter(|&c| c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

#[derive(Debug, Clone, PartialEq)]
pub enum UiEvent {
    Title(TitleAction),
    ActionBar(String),
    RainbowActionBar(String),
    TabHeaderFooter {
        header: String,
        footer: String,
    },
    BossData {
        id: i32,
        name: Option<String>,
        health: Option<f32>,
    },
}
