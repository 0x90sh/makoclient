/// Whether a sprint change needs a Player Command packet this tick.
///
/// The client keeps the last sprint state it told the server about and sends "start sprinting"
/// or "stop sprinting" when the player's flag differs after the tick, right before the movement
/// packet. Returns `Some(true)` for start, `Some(false)` for stop.
pub fn sprint_change(sent: &mut bool, sprinting: bool) -> Option<bool> {
    if *sent == sprinting {
        return None;
    }
    *sent = sprinting;
    Some(sprinting)
}

#[cfg(test)]
mod tests {
    use super::sprint_change;

    #[test]
    fn only_a_change_is_reported() {
        let mut sent = false;
        assert_eq!(sprint_change(&mut sent, false), None);
        assert_eq!(sprint_change(&mut sent, true), Some(true));
        assert_eq!(sprint_change(&mut sent, true), None);
        assert_eq!(sprint_change(&mut sent, false), Some(false));
        assert_eq!(sprint_change(&mut sent, false), None);
    }
}
