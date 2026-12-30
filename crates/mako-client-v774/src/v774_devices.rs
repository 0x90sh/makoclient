//! The sound devices under the names the real client gives them, for its button and its options.
//!
//! On Linux they are the plain names of the system (`1.21.11-audio-device`, Oracle run
//! 52332988490). The sound library that the game brings along for Windows puts its own name in
//! front of each; the options hold it, the button leaves it out (`1.21.11-audio-device-lost`, run
//! 52346923815).

const LIBRARY: &str = "OpenAL Soft on ";
const PREFIX: &str = if cfg!(windows) { LIBRARY } else { "" };

/// The devices in the order in which the button goes through them.
pub fn listed() -> Vec<String> {
    let names = mako_audio::output_devices().into_iter();
    names.map(|name| format!("{PREFIX}{name}")).collect()
}

/// What the button calls a device.
pub fn label(listed: &str) -> &str {
    listed.strip_prefix(LIBRARY).unwrap_or(listed)
}

/// The name the system knows a listed device by, `None` for the system's default.
pub fn system_name(listed: &str) -> Option<&str> {
    let name = listed.strip_prefix(PREFIX).unwrap_or(listed);
    (!name.is_empty()).then_some(name)
}

/// The device after `current`, the system default (empty) before the first and after the last; one
/// that is gone goes back to the default.
pub fn after(current: &str, devices: &[String]) -> String {
    let next = if current.is_empty() {
        devices.first()
    } else {
        devices
            .iter()
            .position(|name| name == current)
            .and_then(|at| devices.get(at + 1))
    };
    next.cloned().unwrap_or_default()
}

/// What the real client makes of a saved name when it starts: the system's default when no device
/// has it. Older versions of Mako saved the system's name.
pub fn saved(name: &str, devices: &[String]) -> String {
    let same = |device: &&String| *device == name || device.strip_prefix(PREFIX) == Some(name);
    devices.iter().find(same).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn devices() -> [String; 2] {
        ["First", "Second"].map(|name| format!("{PREFIX}{name}"))
    }

    #[test]
    fn the_button_goes_round_the_devices_and_the_default() {
        let devices = devices();
        assert_eq!(after("", &devices), devices[0]);
        assert_eq!(after(&devices[0], &devices), devices[1]);
        assert_eq!(after(&devices[1], &devices), "");
        assert_eq!(after("gone", &devices), "");
        assert_eq!(after("", &[]), "");
    }

    /// `1.21.11-audio-device/03_gone` to `07_default`: the options of the real client.
    #[test]
    fn a_saved_name_counts_only_when_a_device_has_it() {
        let devices = devices();
        assert_eq!(saved(&devices[1], &devices), devices[1]);
        assert_eq!(saved("Second", &devices), devices[1]);
        assert_eq!(saved("Other maker on Second", &devices), "");
        assert_eq!(saved("", &devices), "");
        assert_eq!(saved("Second", &[]), "");
    }

    /// `1.21.11-audio-device-lost/05_names`: the options and the button of the real client.
    #[test]
    fn the_button_leaves_the_library_out() {
        assert_eq!(
            label("OpenAL Soft on Speakers (Third Sink)"),
            "Speakers (Third Sink)"
        );
        assert_eq!(label("FirstSink #2"), "FirstSink #2");
    }

    #[test]
    fn the_system_gets_its_own_name() {
        assert_eq!(system_name(""), None);
        assert_eq!(system_name("Second"), Some("Second"));
        assert_eq!(system_name(&devices()[1]), Some("Second"));
    }
}
