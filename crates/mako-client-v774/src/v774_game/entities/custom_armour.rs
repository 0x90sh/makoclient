//! Armour that only a resource pack has: the `equippable` component of a stack names an asset, whose
//! file `equipment/<name>.json` lists the textures for the upper body and for the legs. They share the
//! texture cells of the trims.

use std::collections::HashMap;

use mako_protocol::v774::slot::Slot;
use mako_render::v774::ArmourPiece;
use serde_json::Value;

use super::armour::own_dye;
use super::trims::{TEXTURE, TrimLook};

/// Assets kept in mind; a server may name any number of them.
const MOST: usize = 256;

/// One texture of an asset.
#[derive(Debug, PartialEq)]
pub struct Layer {
    /// [`TEXTURE`] and the path of the file.
    key: String,
    /// The colour of a dyeable layer without a dye; such a layer without one is left out then.
    undyed: Option<Option<u32>>,
}

impl Layer {
    pub fn look(&self) -> TrimLook<'_> {
        TrimLook {
            pattern: &self.key,
            palette: "",
            darker: false,
            leggings: false,
        }
    }

    /// The colour of the layer on `stack`, `None` if it is not drawn.
    pub fn tint(&self, stack: &Slot) -> Option<[f32; 3]> {
        let Some(undyed) = self.undyed else {
            return Some([1.0; 3]);
        };
        let [_, r, g, b] = own_dye(stack).or(undyed)?.to_be_bytes();
        Some([r, g, b].map(|channel| f32::from(channel) / 255.0))
    }
}

#[derive(Debug, Default)]
pub struct CustomArmour {
    /// The layers of the upper body and of the legs.
    known: HashMap<String, [Vec<Layer>; 2]>,
}

impl CustomArmour {
    /// Reads the asset `id` once; `read` returns a file of the player's jar and packs.
    pub fn ensure(&mut self, id: &str, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) {
        if self.known.contains_key(id) {
            return;
        }
        if self.known.len() >= MOST {
            self.known.clear();
        }
        self.known
            .insert(id.to_string(), load(id, read).unwrap_or_default());
    }

    pub fn layers(&self, id: &str, piece: ArmourPiece) -> &[Layer] {
        let layers = self.known.get(id);
        layers.map_or(&[], |layers| &layers[usize::from(piece.leggings_layer())])
    }
}

/// `None` for an id that could leave the assets folder too.
fn load(id: &str, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<[Vec<Layer>; 2]> {
    let (namespace, name) = split(id)?;
    let file = read(&format!("assets/{namespace}/equipment/{name}.json"))?;
    let json: Value = serde_json::from_slice(&file).ok()?;
    Some(["humanoid", "humanoid_leggings"].map(|kind| {
        let listed = json
            .pointer(&format!("/layers/{kind}"))
            .and_then(Value::as_array);
        let layers = listed.into_iter().flatten().filter_map(|layer| {
            let (namespace, name) = split(layer.get("texture")?.as_str()?)?;
            let path = format!("textures/entity/equipment/{kind}/{name}.png");
            Some(Layer {
                key: format!("{TEXTURE}assets/{namespace}/{path}"),
                undyed: layer.get("dyeable").map(|dye| {
                    let colour = dye.get("color_when_undyed")?.as_i64()?;
                    Some(colour as u32 & 0xff_ffff)
                }),
            })
        });
        layers.take(8).collect()
    }))
}

pub(super) fn split(id: &str) -> Option<(&str, &str)> {
    let (namespace, name) = id.split_once(':').unwrap_or(("minecraft", id));
    let safe = |part: &str| {
        let allowed = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-./".contains(&c);
        !part.is_empty() && !part.contains("..") && part.bytes().all(allowed)
    };
    (safe(namespace) && safe(name)).then_some((namespace, name))
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::slot::DataComponent;

    use super::*;

    #[test]
    fn an_asset_of_a_pack_lists_its_layers_and_dyes() {
        let json = br#"{"layers": {"humanoid": [
            {"texture": "gems:ruby"},
            {"texture": "gems:ruby_cloth", "dyeable": {"color_when_undyed": -65536}},
            {"texture": "gems:ruby_dyed", "dyeable": {}}
        ], "humanoid_leggings": [{"texture": "../secret"}]}}"#;
        let mut asked = Vec::new();
        let mut custom = CustomArmour::default();
        for id in ["gems:ruby", "gems:ruby", "gems:../ruby", "gems:none"] {
            custom.ensure(id, &mut |path| {
                asked.push(path.to_string());
                (path == "assets/gems/equipment/ruby.json").then(|| json.to_vec())
            });
        }
        assert_eq!(
            asked,
            [
                "assets/gems/equipment/ruby.json",
                "assets/gems/equipment/none.json"
            ]
        );
        assert!(custom.layers("gems:none", ArmourPiece::Chest).is_empty());
        assert!(custom.layers("gems:ruby", ArmourPiece::Legs).is_empty());
        let layers = custom.layers("gems:ruby", ArmourPiece::Chest);
        assert_eq!(
            layers[0].look().pattern,
            "texture:assets/gems/textures/entity/equipment/humanoid/ruby.png"
        );
        let tints = |stack: &Slot| {
            layers
                .iter()
                .map(|layer| layer.tint(stack))
                .collect::<Vec<_>>()
        };
        let (white, red, blue) = ([1.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let mut stack = Slot::default();
        assert_eq!(tints(&stack), [Some(white), Some(red), None]);
        stack.added.push(DataComponent::DyedColor(255));
        assert_eq!(tints(&stack), [Some(white), Some(blue), Some(blue)]);
    }
}
