//! Player heads: the skin comes from the block entity's `profile` (its `textures` property),
//! so they are drawn by the entity pass with the skin cell of the entity sheet, like a player.
//!
//! The skin is fetched by the same worker as other players' skins (`textures.minecraft.net`
//! only, size limited, never on the frame thread); until it is ready, and for a head with no
//! profile, the head wears Steve. The shape (head box and hat layer) comes from
//! `mako_render::v774::block_entities::player_head_quads`.

use glam::{IVec3, Vec3};
use mako_protocol::skull::skin_url;
use mako_protocol::v774::nbt::Nbt;
use mako_render::v774::block_entities::{
    DRAGON_TEXTURE, DRAGON_TILE, dragon_head_quads, player_head_quads, skull_of,
};
use mako_render::v774::{EntityMeshV774, MobQuad, StillBlock};
use mako_world_v774::{BlockRegistry, World};
use rustc_hash::FxHashMap;

use super::entities::{
    EntitiesV774Client, default_skin_index, default_skin_index_of, default_skin_slot, dragon_slot,
    steve_slot,
};
use super::near::{Kind, NearBlocks};

const TEXTURE: f32 = 64.0;
const MAX_VALUES: usize = 256;
/// The jaw angle is `(sin((t - 1) * 0.2 pi) + 1) * 0.2` radians, time `t` in game ticks.
const JAW_SWING: f32 = 0.2;

#[derive(Debug, Default)]
pub struct Skulls {
    /// The skin URL of each `textures` property value seen, `None` when it has none.
    urls: FxHashMap<Box<str>, Option<Box<str>>>,
    quads: Vec<MobQuad>,
}

/// The base64 `textures` value of a skull's `profile`: a compound whose `properties` list holds
/// `{name, value}` entries. A profile that is only a name has none.
pub fn profile_textures(data: &Nbt) -> Option<&str> {
    let Nbt::List(properties) = data.get("profile")?.get("properties")? else {
        return None;
    };
    properties
        .iter()
        .find(|p| p.get("name").and_then(Nbt::as_str) == Some("textures"))?
        .get("value")?
        .as_str()
}

/// The default skin a profile names by its texture.
fn named_skin(data: &Nbt) -> Option<usize> {
    default_skin_index_of(data.get("profile")?.get("texture")?.as_str()?)
}

/// The default skin of a profile's id, which a head wears that has no other.
fn skin_of_id(data: &Nbt) -> Option<usize> {
    let Nbt::IntArray(words) = data.get("profile")?.get("id")? else {
        return None;
    };
    let words = <[i32; 4]>::try_from(words.as_slice()).ok()?;
    let id = words
        .iter()
        .fold(0, |id, word| id << 32 | u128::from(*word as u32));
    Some(default_skin_index(id))
}

impl Skulls {
    pub fn clear(&mut self) {
        self.urls.clear();
    }

    fn url(&mut self, value: &str) -> Option<&str> {
        if !self.urls.contains_key(value) {
            if self.urls.len() >= MAX_VALUES {
                self.urls.clear();
            }
            self.urls
                .insert(value.into(), skin_url(value).map(Into::into));
        }
        self.urls.get(value)?.as_deref()
    }

    /// Adds the player and dragon heads of `near` to `mesh`; `ticks` is the game time in ticks
    /// (a powered dragon head's jaw moves with it).
    pub fn fill(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        ticks: f64,
        entities: &mut EntitiesV774Client,
        mesh: &mut EntityMeshV774,
    ) {
        let origin = mesh.origin();
        for (pos, state) in near.of(Kind::Head) {
            let (Some(block), Some(info)) = (registry.block(state), registry.state(state)) else {
                continue;
            };
            let Some(skull) = skull_of(&block.short_name) else {
                continue;
            };
            let dragon = skull.tile == DRAGON_TILE;
            let data = world
                .block_entity(pos[0], pos[1], pos[2])
                .and_then(|entry| entry.data.as_ref());
            let slot = if dragon {
                dragon_slot()
            } else {
                // The texture a profile names comes before the skin it carries (oracle run
                // 52172422578, `heads_both`).
                data.and_then(named_skin)
                    .map(default_skin_slot)
                    .or_else(|| {
                        let url = self.url(profile_textures(data?)?)?;
                        entities.head_skin_slot(url)
                    })
                    .or_else(|| data.and_then(skin_of_id).map(default_skin_slot))
                    .unwrap_or_else(steve_slot)
            };
            let powered = dragon
                && info
                    .properties
                    .iter()
                    .any(|(name, value)| name.as_ref() == "powered" && value.as_ref() == "true");
            let texture = if dragon { DRAGON_TEXTURE } else { TEXTURE };
            let make = |corner: Vec3, out: &mut Vec<MobQuad>| {
                let quads = if dragon {
                    dragon_head_quads(skull, &info.properties, jaw_angle(powered, ticks))
                } else {
                    player_head_quads(skull, &info.properties)
                };
                out.extend(
                    quads
                        .iter()
                        .map(|q| mob_quad(q.corners, q.uvs, corner, texture)),
                );
            };
            let sky = world.sky_light(pos[0], pos[1], pos[2]).unwrap_or(15);
            let block_light = world.block_light(pos[0], pos[1], pos[2]).unwrap_or(0);
            let light = [sky, block_light];
            let tex_size = [texture as u32; 2];
            if powered {
                self.quads.clear();
                make((IVec3::from(pos) - origin).as_vec3(), &mut self.quads);
                mesh.push_in_cell(&self.quads, slot, tex_size, light);
            } else {
                // The light of `push_in_cell`, by value: other light makes the head anew.
                let (brightness, tint) = entities.light_levels(sky, block_light);
                let block = StillBlock {
                    at: IVec3::from(pos),
                    shape: state,
                    slot,
                    tex_size,
                    brightness,
                };
                mesh.set_light_tint(Some(tint));
                mesh.push_still(block, |quads| make(Vec3::ZERO, quads));
                mesh.set_light_tint(None);
            }
        }
    }
}

/// The jaw of a dragon head in radians. A shut head holds the animation time at 0, so its jaw
/// rests at 0.2; a powered one swings between 0 and 0.4 with a period of 10 ticks (real frames,
/// run 50508045144: the snout's dark pixel count per tick has its minimum at game time 118.5,
/// its maximum at 113.5, and the shut head sits at the middle of the swing).
fn jaw_angle(powered: bool, ticks: f64) -> f32 {
    let swing = if powered {
        (((ticks - 1.0) * 0.2).rem_euclid(2.0) * std::f64::consts::PI).sin() as f32
    } else {
        0.0
    };
    (swing + 1.0) * JAW_SWING
}

fn mob_quad(corners: [[f32; 3]; 4], uvs: [[f32; 2]; 4], corner: Vec3, texture: f32) -> MobQuad {
    let at = |i: usize| corner + Vec3::from_array(corners[i]) / 16.0;
    let uv = |i: usize| uvs[i].map(|v| v / texture);
    let corners = [at(0), at(3), at(2), at(1)];
    let normal = (corners[3] - corners[0])
        .cross(corners[2] - corners[0])
        .normalize_or_zero();
    MobQuad {
        corners,
        uvs: [uv(0), uv(3), uv(2), uv(1)],
        normal,
        part: "skull",
        overlay: false,
        translucent: false,
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine;

    #[test]
    fn the_jaw_swings_around_the_shut_heads_angle() {
        assert!((jaw_angle(false, 118.5) - 0.2).abs() < 1e-6);
        assert!((jaw_angle(false, 5.0) - 0.2).abs() < 1e-6);
        assert!(jaw_angle(true, 118.5).abs() < 1e-3);
        assert!((jaw_angle(true, 113.5) - 0.4).abs() < 1e-3);
        assert!((jaw_angle(true, 123.5) - jaw_angle(true, 113.5)).abs() < 1e-4);
    }

    #[test]
    fn the_dragon_cells_are_free() {
        use super::super::{banners, entities, maps};
        let first = usize::from(dragon_slot());
        let cells = [first, first + 1, first + 16, first + 17];
        assert!(
            cells
                .iter()
                .all(|&c| c < usize::from(mako_render::v774::SHEET_SLOTS))
        );
        assert!(
            usize::from(maps::maps_end()) <= first,
            "maps end at {}",
            maps::maps_end()
        );
        assert!(usize::from(banners::banner_start()) < first);
        assert!(usize::from(entities::hanging_end()) <= first);
        assert!(usize::from(entities::glint_slot()) < first);
        assert!(usize::from(entities::shadow_slot()) < first);
    }

    use super::*;

    fn profile(properties: Vec<Nbt>) -> Nbt {
        Nbt::Compound(vec![(
            "profile".into(),
            Nbt::Compound(vec![("properties".into(), Nbt::List(properties))]),
        )])
    }

    fn property(name: &str, value: &str) -> Nbt {
        Nbt::Compound(vec![
            ("name".into(), Nbt::String(name.into())),
            ("value".into(), Nbt::String(value.into())),
        ])
    }

    fn textures(url: &str) -> String {
        let json = format!(r#"{{"textures":{{"SKIN":{{"url":"{url}"}}}}}}"#);
        base64::engine::general_purpose::STANDARD.encode(json)
    }

    /// Oracle run 52170127559, `kinds_ground` and `kinds_wall`.
    #[test]
    fn a_head_without_a_skin_wears_the_default_one_of_its_id() {
        let head = |fields: Vec<(String, Nbt)>| {
            let data = Nbt::Compound(vec![("profile".into(), Nbt::Compound(fields))]);
            (named_skin(&data), skin_of_id(&data))
        };
        let id = |last| ("id".to_string(), Nbt::IntArray(vec![0, 0, 0, last]));
        assert_eq!(head(vec![id(1)]), (None, Some(1)));
        assert_eq!(head(vec![id(5)]), (None, Some(5)));
        let alex = Nbt::String("minecraft:entity/player/slim/alex".into());
        assert_eq!(
            head(vec![id(5), ("texture".into(), alex)]),
            (Some(0), Some(5))
        );
        let short = ("id".into(), Nbt::IntArray(vec![1, 2]));
        assert_eq!(head(vec![short]), (None, None));
        assert_eq!(head(vec![]), (None, None));
    }

    #[test]
    fn the_textures_value_is_read_from_the_profile() {
        let nbt = profile(vec![property("other", "x"), property("textures", "abc")]);
        assert_eq!(profile_textures(&nbt), Some("abc"));
        assert_eq!(profile_textures(&profile(vec![])), None);
        let name_only = Nbt::Compound(vec![("profile".into(), Nbt::String("Steve".into()))]);
        assert_eq!(profile_textures(&name_only), None);
        assert_eq!(profile_textures(&Nbt::Compound(vec![])), None);
    }

    #[test]
    fn only_textures_minecraft_net_urls_are_followed() {
        let mut skulls = Skulls::default();
        let good = textures("http://textures.minecraft.net/texture/ab12cd");
        assert_eq!(
            skulls.url(&good),
            Some("http://textures.minecraft.net/texture/ab12cd")
        );
        for bad in [
            "http://evil.example/texture/ab12cd",
            "http://textures.minecraft.net.evil.example/texture/ab12cd",
            "http://textures.minecraft.net/texture/not-hex",
            "file:///etc/passwd",
        ] {
            assert_eq!(skulls.url(&textures(bad)), None, "{bad}");
        }
        assert_eq!(skulls.url("not base64 at all"), None);
        assert_eq!(skulls.url(&"A".repeat(5000)), None);
    }

    #[test]
    fn the_value_cache_stays_bounded() {
        let mut skulls = Skulls::default();
        for i in 0..(MAX_VALUES * 3) {
            skulls.url(&format!("value{i}"));
        }
        assert!(skulls.urls.len() <= MAX_VALUES);
    }
}
