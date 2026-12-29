//! The Mako capes of the players. Who wears which one comes from the same [`CosmeticsSync`] as in
//! 1.8.9, which the title screen lends to the game: one sign-in for both, and play time goes on.

use std::sync::Arc;
use std::time::Instant;

use mako_client_cosmetics::cosmetics::{self, CapeChoice};
use mako_client_cosmetics::cosmetics_sync::CosmeticsSync;

/// The name of a cape's picture and the picture itself, a PNG.
type Picture = (Arc<str>, Arc<[u8]>);

pub struct Cosmetics {
    /// `None` in a run that measures or takes pictures.
    sync: Option<CosmeticsSync>,
    own: CapeChoice,
    /// A server can turn Mako's cosmetics off.
    allowed: bool,
}

impl Default for Cosmetics {
    fn default() -> Self {
        Self {
            sync: None,
            own: CapeChoice::NONE,
            allowed: true,
        }
    }
}

impl Cosmetics {
    pub fn lend(&mut self, sync: CosmeticsSync) {
        self.sync = Some(sync);
    }

    pub fn give_back(&mut self) -> CosmeticsSync {
        self.own = CapeChoice::NONE;
        self.sync.take().unwrap_or_else(CosmeticsSync::disabled)
    }

    /// Once per drawn frame. `players` are those of the player list.
    pub fn update(
        &mut self,
        now: Instant,
        playing: bool,
        allowed: bool,
        own_uuid: Option<u128>,
        players: impl Iterator<Item = u128>,
    ) {
        let Some(sync) = &mut self.sync else {
            return;
        };
        self.allowed = allowed;
        self.own = cosmetics::effective();
        sync.play(now, playing);
        let players = players.filter(|_| allowed);
        sync.tick(now, cosmetics::current(), own_uuid, players);
    }

    /// The Mako cape of a player, which hides the cape of their Minecraft account.
    pub(super) fn cape(&self, uuid: u128, own: bool) -> Option<Picture> {
        if !self.allowed {
            return None;
        }
        let choice = if own {
            self.own
        } else {
            self.sync.as_ref()?.cape(uuid)?
        };
        choice.texture()
    }

    /// The cape the own player wears in the pictures of the shot tool (`MAKO_SHOT_CAPE=mako_beta`).
    #[cfg(feature = "dev")]
    pub fn wear_for_pictures(&mut self) {
        let item = std::env::var("MAKO_SHOT_CAPE").unwrap_or_default();
        self.own = CapeChoice::from_item(&item).unwrap_or(CapeChoice::NONE);
    }

    #[cfg(test)]
    pub(super) fn wear(&mut self, own: CapeChoice, allowed: bool) {
        self.own = own;
        self.allowed = allowed;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use mako_protocol::v774::configuration::{Registry, RegistryEntry};
    use mako_protocol::v774::entities::clientbound::{
        ACTION_ADD_PLAYER, PlayerInfoEntry, PlayerInfoUpdate,
    };

    use super::super::*;
    use super::*;

    const PLAYER: u128 = 11;
    const ID: i32 = 2;
    const ELYTRA: i32 = 1;
    const ALL_PARTS: i8 = 0x7f;

    fn registry(id: &str, names: &[&str]) -> Registry {
        let entry = |name: &&str| RegistryEntry {
            id: format!("minecraft:{name}"),
            data: None,
        };
        Registry {
            id: format!("minecraft:{id}"),
            entries: names.iter().map(entry).collect(),
        }
    }

    /// A player who shows `parts` of the skin, with a cape of their Minecraft account or without.
    fn world(parts: i8, account_cape: bool, chest: Option<i32>) -> World {
        use base64::Engine;
        let mut world = World::new(mako_world_v774::Dimension::OVERWORLD);
        let registries = [
            registry("entity_type", &["player"]),
            registry("item", &["air", "elytra"]),
        ];
        world.registries =
            mako_world_v774::RegistryLookups::from_registries(&registries, &[]).unwrap();
        world.entities.spawn(&SpawnEntity {
            entity_id: ID,
            uuid: PLAYER,
            kind: 0,
            position: [4.0, 64.0, 0.0],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        let entity = world.entities.get_mut(ID).unwrap();
        entity
            .metadata
            .insert(skin_parts::META_SKIN_PARTS, EntityDataValue::Byte(parts));
        if let Some(item_id) = chest {
            let stack = Slot {
                count: 1,
                item_id,
                ..Slot::default()
            };
            entity.equipment.insert(4, stack);
        }
        let cape = r#"{"textures":{"CAPE":{"url":"http://textures.minecraft.net/texture/aa11"}}}"#;
        let textures = ProfileProperty {
            name: "textures".into(),
            value: base64::engine::general_purpose::STANDARD.encode(cape),
            signature: None,
        };
        world.players.apply_update(&PlayerInfoUpdate {
            actions: ACTION_ADD_PLAYER,
            entries: vec![PlayerInfoEntry {
                uuid: PLAYER,
                name: Some("Player".into()),
                properties: account_cape.then_some(textures).into_iter().collect(),
                ..Default::default()
            }],
        });
        world
    }

    /// The player as drawn once all pictures are there, and the pictures.
    fn drawn(world: &World, mako: CapeChoice, allowed: bool) -> (String, Vec<Image>) {
        let mut client = EntitiesV774Client::default();
        let (jobs, asked) = channel();
        client.textures.jobs = Some(jobs);
        client.own_profile.uuid = Some(PLAYER);
        client.cosmetics.wear(mako, allowed);
        let camera = Camera::new(Vec3::new(0.0, 64.0, 0.0), -std::f32::consts::FRAC_PI_2, 0.0);
        let mut mesh = EntityMeshV774::default();
        let mut pictures = Vec::new();
        for _ in 0..3 {
            client.fill(
                &EntityScene {
                    world,
                    camera: &camera,
                    aspect: 16.0 / 9.0,
                    dt: 0.0,
                    local_id: 99,
                    viewer: Viewer::default(),
                    render_distance: 8,
                    water: None,
                },
                &mut mesh,
            );
            while let Ok(job) = asked.try_recv() {
                let image = match &job.source {
                    Source::Url(_) => Some(cape_cell(&Image {
                        width: 64,
                        height: 32,
                        rgba: vec![255; 64 * 32 * 4],
                    })),
                    Source::Picture(_) => load_skin(None, None, &job),
                };
                let done = Done {
                    hash: job.hash,
                    image,
                    cape: job.cape,
                };
                assert!(client.textures.done_tx.send(done).is_ok());
            }
            pictures.extend(client.textures.drain_uploads().map(|(_, image)| image));
        }
        (format!("{mesh:?}"), pictures)
    }

    fn beta() -> CapeChoice {
        CapeChoice::from_item("mako_beta").unwrap()
    }

    #[test]
    fn a_mako_cape_hangs_where_the_cape_of_the_account_does() {
        let (account, _) = drawn(&world(ALL_PARTS, true, None), CapeChoice::NONE, true);
        let (bare, none) = drawn(&world(ALL_PARTS, false, None), CapeChoice::NONE, true);
        assert_ne!(account, bare);
        assert!(none.is_empty());

        let (mako, pictures) = drawn(&world(ALL_PARTS, false, None), beta(), true);
        assert_eq!(mako, account);
        let (_, png) = beta().texture().unwrap();
        assert_eq!(pictures.len(), 1);
        assert_eq!(
            pictures[0].rgba,
            cape_cell(&player_cape(&png).unwrap()).rgba
        );

        // It hides the cape of the account.
        let (both, _) = drawn(&world(ALL_PARTS, true, None), beta(), true);
        assert_eq!(both, account);
    }

    #[test]
    fn a_mako_cape_is_off_with_the_cape_option_and_where_a_server_forbids_it() {
        let hidden = world(ALL_PARTS & !1, false, None);
        assert_eq!(
            drawn(&hidden, beta(), true),
            drawn(&hidden, CapeChoice::NONE, true)
        );
        let shown = world(ALL_PARTS, false, None);
        assert_eq!(
            drawn(&shown, beta(), false),
            drawn(&shown, CapeChoice::NONE, true)
        );
    }

    /// The part of the picture that wings are painted with is empty in every Mako cape.
    #[test]
    fn wings_do_not_take_the_mako_cape() {
        let world = world(ALL_PARTS, false, Some(ELYTRA));
        let (wings, _) = drawn(&world, CapeChoice::NONE, true);
        assert_eq!(drawn(&world, beta(), true).0, wings);
    }
}
