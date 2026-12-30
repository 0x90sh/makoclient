use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::{Mutex, PoisonError, TryLockError};

const LINES: usize = 200;
const MAX_LINE: usize = 1024;
const MAX_HOSTS: usize = 8;
/// A shorter name is more likely a part of other words than a server.
const MIN_HOST: usize = 4;
const CONNECTING: &str = "connecting to ";
const HIDDEN_SERVER: &str = "<server>";

static TAIL: Mutex<Tail> = Mutex::new(Tail::new());

pub struct Tee;

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        if let Ok(mut tail) = TAIL.lock() {
            tail.push(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

pub fn snapshot() -> String {
    match TAIL.try_lock() {
        Ok(tail) => tail.text(),
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner().text(),
        Err(TryLockError::WouldBlock) => String::new(),
    }
}

/// Logs the server this run connects to and hides its address in every later line. The join code calls this itself,
/// because a log line can hold text that a server chose.
pub fn connecting(host: &str, port: u16) {
    TAIL.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remember(host);
    log::info!("{CONNECTING}{host}:{port}");
}

/// `text` without the addresses of the servers this run connected to.
pub fn hide_servers(text: &str) -> String {
    match TAIL.try_lock() {
        Ok(tail) => hide_hosts(text, &tail.hosts),
        Err(TryLockError::Poisoned(poisoned)) => hide_hosts(text, &poisoned.into_inner().hosts),
        Err(TryLockError::WouldBlock) => text.to_owned(),
    }
}

struct Tail {
    lines: VecDeque<String>,
    partial: Vec<u8>,
    hosts: VecDeque<String>,
}

impl Tail {
    const fn new() -> Self {
        Self {
            lines: VecDeque::new(),
            partial: Vec::new(),
            hosts: VecDeque::new(),
        }
    }

    fn remember(&mut self, host: &str) {
        let host = host.trim_matches(['[', ']']);
        if host.len() < MIN_HOST {
            return;
        }
        self.hosts.retain(|known| !known.eq_ignore_ascii_case(host));
        if self.hosts.len() == MAX_HOSTS {
            self.hosts.pop_front();
        }
        self.hosts.push_back(host.to_owned());
    }

    fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == b'\n' {
                self.finish_line();
            } else if self.partial.len() < MAX_LINE * 4 {
                self.partial.push(byte);
            }
        }
    }

    fn finish_line(&mut self) {
        let raw = String::from_utf8_lossy(&self.partial).into_owned();
        self.partial.clear();
        let raw = raw.trim_end_matches('\r');
        let line = clean(raw, &self.hosts);
        if self.lines.len() == LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    fn text(&self) -> String {
        let mut text = String::new();
        for line in &self.lines {
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

fn hide_hosts(text: &str, hosts: &VecDeque<String>) -> String {
    hosts
        .iter()
        .fold(text.to_owned(), |text, host| hide_host(&text, host))
}

fn hide_host(text: &str, host: &str) -> String {
    let bytes = text.as_bytes();
    let inside_word = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_alphanumeric);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut at = 0;
    while let Some(found) = bytes.get(at..at + host.len()) {
        let end = at + host.len();
        if found.eq_ignore_ascii_case(host.as_bytes())
            && !inside_word(at.checked_sub(1).and_then(|before| bytes.get(before)))
            && !inside_word(bytes.get(end))
        {
            out.push_str(&text[copied..at]);
            out.push_str(HIDDEN_SERVER);
            copied = end;
            at = end;
        } else {
            at += 1;
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn clean(line: &str, hosts: &VecDeque<String>) -> String {
    let mut line = mako_auth::redact(line);
    if let Some(at) = line.find(CONNECTING) {
        line.truncate(at + CONNECTING.len());
        line.push_str(HIDDEN_SERVER);
    }
    let line = hide_hosts(&line, hosts);
    let mut line = mask_ipv4(&line);
    if line.len() > MAX_LINE {
        let mut end = MAX_LINE;
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        line.truncate(end);
    }
    line
}

fn mask_ipv4(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        let starts_number = bytes[i].is_ascii_digit()
            && (i == 0 || !(bytes[i - 1].is_ascii_digit() || bytes[i - 1] == b'.'));
        if starts_number && let Some(end) = ipv4_end(bytes, i) {
            out.push_str(&text[copied..i]);
            out.push_str("<ip>");
            copied = end;
            i = end;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn ipv4_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    for group in 0..4 {
        let digits = bytes[at..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if digits == 0 || digits > 3 {
            return None;
        }
        let value: u32 = std::str::from_utf8(&bytes[at..at + digits])
            .ok()?
            .parse()
            .ok()?;
        if value > 255 {
            return None;
        }
        at += digits;
        if group < 3 {
            if bytes.get(at) != Some(&b'.') {
                return None;
            }
            at += 1;
        }
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(input: &str) -> String {
        text_after_joining(&[], input)
    }

    fn text_after_joining(hosts: &[&str], input: &str) -> String {
        let mut tail = Tail::new();
        for host in hosts {
            tail.remember(host);
        }
        tail.push(input.as_bytes());
        tail.text()
    }

    #[test]
    fn only_the_last_lines_are_kept() {
        let mut tail = Tail::new();
        for n in 0..(LINES + 50) {
            tail.push(format!("line {n}\n").as_bytes());
        }
        let text = tail.text();
        assert_eq!(text.lines().count(), LINES);
        assert!(text.starts_with("line 50\n"));
        assert!(text.ends_with(&format!("line {}\n", LINES + 49)));
    }

    #[test]
    fn a_line_split_over_two_writes_is_joined() {
        let mut tail = Tail::new();
        tail.push(b"hello ");
        tail.push(b"world\r\nnext\n");
        assert_eq!(tail.text(), "hello world\nnext\n");
    }

    #[test]
    fn tokens_are_redacted_in_the_tail() {
        let text = text_of("login failed access_token=ABC123&user=me\n");
        assert!(!text.contains("ABC123"));
        assert!(text.contains("[redacted]"));
    }

    #[test]
    fn server_and_ip_addresses_are_removed() {
        let text =
            text_of("connecting to play.example.net:25565\nlost 192.168.0.12:25565 and 8.8.8.8\n");
        assert!(!text.contains("example.net"));
        assert!(!text.contains("192.168"));
        assert!(!text.contains("8.8.8.8"));
        assert!(text.contains("connecting to <server>"));
        assert!(text.contains("<ip>:25565"));
    }

    #[test]
    fn the_server_stays_hidden_in_every_line_after_the_join() {
        let text = text_after_joining(
            &["Play.Example.net"],
            "connecting to Play.Example.net:25565\nlogged in to play.example.net:25565 as Steve\nconnection failed: Connection refused: no further information: play.example.net\ndisplay.example.network is another word\n",
        );
        assert!(!text.to_lowercase().contains("play.example.net:"), "{text}");
        assert!(
            text.contains("logged in to <server>:25565 as Steve"),
            "{text}"
        );
        assert!(
            text.contains("no further information: <server>\n"),
            "{text}"
        );
        assert!(
            text.contains("display.example.network is another word"),
            "{text}"
        );
        for host in ["[2001:db8::7]", "2001:db8::7"] {
            let text = text_after_joining(&[host], "lost [2001:db8::7]:25565 ä\n");
            assert_eq!(text, "lost [<server>]:25565 ä\n");
        }
        assert_eq!(
            text_after_joining(&["mc"], "mc is short\n"),
            "mc is short\n"
        );
    }

    #[test]
    fn text_from_a_server_cannot_push_out_its_address() {
        let mut input = String::new();
        for n in 0..MAX_HOSTS * 2 {
            input += &format!("chat: connecting to fake{n}.example.org:25565\n");
        }
        input += "kicked by play.example.net\nfake0.example.org\n";
        let text = text_after_joining(&["play.example.net"], &input);
        assert!(
            text.ends_with("kicked by <server>\nfake0.example.org\n"),
            "{text}"
        );
    }

    #[test]
    fn a_server_joined_again_is_the_last_to_be_forgotten() {
        let others: Vec<String> = (1..MAX_HOSTS)
            .map(|n| format!("s{n}.example.org"))
            .collect();
        let mut hosts = vec!["play.example.net"];
        hosts.extend(others.iter().map(String::as_str));
        hosts.extend(["PLAY.example.net", "new.example.org"]);
        let text = text_after_joining(&hosts, "play.example.net s1.example.org s2.example.org\n");
        assert_eq!(text, "<server> s1.example.org <server>\n");
    }

    #[test]
    fn versions_and_numbers_are_kept() {
        let text = text_of("version 1.8.9 driver 31.0.101.4502 value 300.1.1.1\n");
        assert_eq!(text, "version 1.8.9 driver 31.0.101.4502 value 300.1.1.1\n");
    }

    #[test]
    fn a_very_long_line_is_cut() {
        let text = text_of(&format!("{}\n", "x".repeat(MAX_LINE * 3)));
        assert_eq!(text.trim_end().len(), MAX_LINE);
    }
}
