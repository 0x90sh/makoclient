#![allow(clippy::unwrap_used)]

//! docs/data-we-send.md says that a request it does not list is a bug, so every address of ours and of Mojang's
//! services that this crate asks has to be in it.

use std::fs;
use std::path::Path;

/// The path of an address that is built as `{base}/path` or `{}/path`.
fn path(text: &str) -> Option<&str> {
    let path = text
        .strip_prefix("{base}")
        .or_else(|| text.strip_prefix("{}"))?;
    let path = path.split('{').next()?.trim_end_matches('/');
    path.starts_with('/').then_some(path)
}

#[test]
fn every_address_is_in_the_list_of_what_we_send() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let list = fs::read_to_string(here.join("../../docs/data-we-send.md")).unwrap();
    let mut checked = 0;
    for file in fs::read_dir(here.join("src")).unwrap() {
        let file = file.unwrap().path();
        // Microsoft's sign-in is listed as a whole.
        if file.ends_with("microsoft.rs") || file.ends_with("browser.rs") {
            continue;
        }
        let source = fs::read_to_string(&file).unwrap();
        let code = source.split("#[cfg(test)]").next().unwrap();
        for path in code.split('"').filter_map(path) {
            assert!(
                list.contains(path),
                "{path} of {} is not in it",
                file.display()
            );
            checked += 1;
        }
    }
    assert!(checked >= 15, "only {checked} addresses were found");
}
