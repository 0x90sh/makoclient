/// Whether the machine runs on its own battery now. Some laptops take milliseconds to answer, so
/// ask on a background thread.
pub fn on_battery() -> bool {
    crate::os::on_battery()
}

/// A mouse, headset or controller also shows up as a discharging battery, with the scope `Device`; it
/// says nothing about the computer.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn linux_on_battery(root: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap_or_default();
    let mut discharging = false;
    for entry in entries.flatten() {
        let path = entry.path();
        match read(path.join("type")).trim() {
            "Mains" if read(path.join("online")).trim() == "1" => return false,
            "Battery"
                if read(path.join("status")).trim() == "Discharging"
                    && read(path.join("scope")).trim() != "Device" =>
            {
                discharging = true;
            }
            _ => {}
        }
    }
    discharging
}

#[cfg(test)]
mod tests {
    use super::linux_on_battery;

    fn supply(root: &std::path::Path, name: &str, files: &[(&str, &str)]) {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap_or_default();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap_or_default();
        }
    }

    #[test]
    fn a_discharging_battery_without_a_charger_means_battery_power() {
        let root = std::env::temp_dir().join(format!("mako-power-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert!(!linux_on_battery(&root));
        supply(
            &root,
            "BAT0",
            &[("type", "Battery\n"), ("status", "Discharging\n")],
        );
        supply(&root, "AC", &[("type", "Mains\n"), ("online", "0\n")]);
        assert!(linux_on_battery(&root));
        supply(&root, "AC", &[("online", "1\n")]);
        assert!(!linux_on_battery(&root));
        supply(&root, "AC", &[("online", "0\n")]);
        supply(&root, "BAT0", &[("status", "Full\n")]);
        assert!(!linux_on_battery(&root));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_battery_of_a_mouse_is_not_battery_power() {
        let root = std::env::temp_dir().join(format!("mako-mouse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mouse = [
            ("type", "Battery\n"),
            ("status", "Discharging\n"),
            ("scope", "Device\n"),
        ];
        supply(&root, "hidpp_battery_0", &mouse);
        assert!(!linux_on_battery(&root));
        supply(
            &root,
            "BAT0",
            &[("type", "Battery\n"), ("status", "Discharging\n")],
        );
        assert!(linux_on_battery(&root));
        let _ = std::fs::remove_dir_all(&root);
    }
}
