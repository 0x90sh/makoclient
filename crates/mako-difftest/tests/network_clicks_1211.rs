//! Custom Click Action on 1.21.11: the recorded dialogs go to our dialog screen, and the click must
//! have the bytes of the real client. Recorded by Oracle traces runs 52117247716 (`clicks.json`) and
//! 52133064866 (`order.json`) from `scenarios/1.21.11-network`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod network_fixture;

use std::time::Instant;

use mako_client_v774::v774_options::Lang;
use mako_client_v774::v774_server_screens::{ScreenSend, ServerScreens};
use mako_protocol::Packet;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::screens::DialogRef;
use mako_protocol::v774::screens::clientbound::ShowDialog;
use mako_protocol::v774::screens::serverbound::CustomClickAction;
use network_fixture::{connections, hex, unhex};
use serde_json::Value;
use winit::keyboard::KeyCode;

const CUSTOM_CLICK: i64 = 0x41;

/// The NBT the fixture server makes of a dialog in a scenario file. Reading the file loses the order
/// of the fields; the scene numbers them from 1 in the order they were sent.
fn nbt(value: &Value) -> Nbt {
    match value {
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by_key(|(_, value)| value.as_i64());
            Nbt::Compound(fields.iter().map(|(k, v)| ((*k).clone(), nbt(v))).collect())
        }
        Value::String(text) => Nbt::String(text.clone()),
        Value::Number(number) => Nbt::Int(number.as_i64().unwrap() as i32),
        other => panic!("{other}"),
    }
}

/// The dialog as the server sent it. The one of more than 600 bytes is not in the log.
fn dialog(event: &Value) -> Nbt {
    let Some(frames) = event["frames"].as_str() else {
        return nbt(&event["dialog"]);
    };
    let frames = unhex(frames);
    let length = 1 + frames.iter().position(|byte| byte & 0x80 == 0).unwrap();
    let id = 2;
    let shown = ShowDialog::decode_body(&mut &frames[length + id..]).unwrap();
    let DialogRef::Inline(tag) = shown.dialog else {
        panic!("a registry dialog")
    };
    tag
}

fn click(tag: &Nbt) -> CustomClickAction {
    let mut screens = ServerScreens::new();
    let lang = Lang::new();
    let now = Instant::now();
    assert!(screens.show_dialog(tag, &lang, now));
    // Escape does what the button of a notice does.
    let done = screens.key(KeyCode::Escape, None, false, false, &lang, now);
    let [ScreenSend::Custom(click)] = done.send.as_slice() else {
        panic!("{done:?}")
    };
    click.clone()
}

#[test]
fn clicks_have_the_bytes_of_the_real_client() {
    let mut seen = 0;
    for (file, scenario) in [
        ("clicks", "click_static"),
        ("clicks", "click_static_payload"),
        ("clicks", "click_static_text"),
        ("clicks", "click_dynamic"),
        ("clicks", "click_dynamic_additions"),
        ("orders", "click_orders"),
        ("orders", "click_dynamic_orders"),
    ] {
        let connection = connections(file, scenario).remove(0);
        let events = connection["events"].as_array().unwrap();
        let dialogs = events.iter().filter(|e| e["kind"] == "dialog");
        let clicks = events
            .iter()
            .filter(|e| e["dir"] == "in" && e["state"] == "play" && e["id"] == CUSTOM_CLICK);
        assert_eq!(dialogs.clone().count(), clicks.clone().count());
        for (dialog_event, real) in dialogs.zip(clicks) {
            let real = unhex(real["hex"].as_str().unwrap());
            let click = click(&dialog(dialog_event));
            let mut ours = Vec::new();
            click.encode_body(&mut ours).unwrap();
            assert_eq!(hex(&ours), hex(&real), "{scenario} {}", click.id);
            seen += 1;
        }
    }
    assert_eq!(seen, 24);
}
