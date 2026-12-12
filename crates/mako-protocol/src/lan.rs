const MAX_PACKET: usize = 1024;
const MAX_MOTD: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    pub motd: String,
    pub port: u16,
}

pub fn parse(bytes: &[u8]) -> Option<Announcement> {
    if bytes.len() > MAX_PACKET {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let motd = tag(text, "MOTD")?;
    let port: u16 = tag(text, "AD")?.parse().ok()?;
    if port == 0 {
        return None;
    }
    Some(Announcement {
        motd: motd.chars().take(MAX_MOTD).collect(),
        port,
    })
}

fn tag(text: &str, name: &str) -> Option<String> {
    let open = format!("[{name}]");
    let close = format!("[/{name}]");
    let start = text.find(&open)? + open.len();
    let end = start + text[start..].find(&close)?;
    Some(text[start..end].to_string())
}

pub fn build(motd: &str, port: u16) -> Option<Vec<u8>> {
    if port == 0 {
        return None;
    }
    let clean: String = motd
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '[' | ']'))
        .take(MAX_MOTD)
        .collect();
    let packet = format!("[MOTD]{clean}[/MOTD][AD]{port}[/AD]");
    (packet.len() <= MAX_PACKET).then(|| packet.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_world_announcement() {
        let game = parse(b"[MOTD]My World[/MOTD][AD]25565[/AD]").unwrap();
        assert_eq!(game.motd, "My World");
        assert_eq!(game.port, 25565);
    }

    #[test]
    fn tags_may_come_in_any_order_and_extra_text_is_ignored() {
        let game = parse(b"noise[AD]1234[/AD][MOTD]Hi[/MOTD]trailing").unwrap();
        assert_eq!(game.motd, "Hi");
        assert_eq!(game.port, 1234);
    }

    #[test]
    fn missing_tags_junk_and_bad_ports_are_ignored() {
        assert!(parse(b"[MOTD]My World[/MOTD]").is_none());
        assert!(parse(b"[AD]25565[/AD]").is_none());
        assert!(parse(b"").is_none());
        assert!(parse(b"hello world").is_none());
        assert!(parse(b"[MOTD]x[/MOTD][AD]not a port[/AD]").is_none());
        assert!(parse(b"[MOTD]x[/MOTD][AD]0[/AD]").is_none());
        assert!(parse(b"[MOTD]x[/MOTD][AD]70000[/AD]").is_none());
        assert!(parse(b"[MOTD]x[/MOTD][AD]-1[/AD]").is_none());
        assert!(parse(b"[MOTD]unclosed[AD]25565[/AD]").is_none());
        assert!(parse(&[0xff, 0xfe, 0xfd]).is_none());
    }

    #[test]
    fn oversize_packets_are_ignored() {
        let mut packet = b"[MOTD]".to_vec();
        packet.extend(std::iter::repeat_n(b'a', MAX_PACKET));
        packet.extend(b"[/MOTD][AD]25565[/AD]");
        assert!(parse(&packet).is_none());
    }

    #[test]
    fn long_motds_are_shortened() {
        let mut packet = b"[MOTD]".to_vec();
        packet.extend(std::iter::repeat_n(b'a', 500));
        packet.extend(b"[/MOTD][AD]25565[/AD]");
        let game = parse(&packet).unwrap();
        assert_eq!(game.motd.chars().count(), MAX_MOTD);
        assert_eq!(game.port, 25565);
    }

    #[test]
    fn multibyte_motds_survive_shortening() {
        let mut packet = "[MOTD]".to_string();
        packet.push_str(&"\u{1f30d}".repeat(80));
        packet.push_str("[/MOTD][AD]25565[/AD]");
        let game = parse(packet.as_bytes()).unwrap();
        assert_eq!(game.motd.chars().count(), MAX_MOTD);
        assert!(game.motd.starts_with('\u{1f30d}'));
    }

    #[test]
    fn build_round_trips_through_parse() {
        let packet = build("My World", 25565).unwrap();
        let game = parse(&packet).unwrap();
        assert_eq!(game.motd, "My World");
        assert_eq!(game.port, 25565);
    }

    #[test]
    fn build_strips_tag_breaking_and_control_characters() {
        let packet = build("a[/MOTD]\r\nb[x]c", 25565).unwrap();
        let game = parse(&packet).unwrap();
        assert_eq!(game.motd, "a/MOTDbxc");
    }

    #[test]
    fn build_rejects_a_zero_port_and_truncates_long_motds() {
        assert!(build("World", 0).is_none());
        let long: String = "x".repeat(MAX_PACKET);
        let packet = build(&long, 25565).unwrap();
        assert!(packet.len() <= MAX_PACKET);
        assert_eq!(parse(&packet).unwrap().motd.chars().count(), MAX_MOTD);
        let multibyte: String = "\u{1f30d}".repeat(MAX_MOTD);
        assert!(build(&multibyte, 25565).is_some());
    }
}
