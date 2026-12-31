//! Sprites and player heads in texts (`{"sprite":"block/stone"}`, `{"player":"Steve"}`). A text names
//! one like a font whose only letter it is, so it is measured, coloured and shaded like any letter. Its
//! picture is read when a text first shows it. What they look like: `1.21.11-shots-fonts`, frame
//! `chat_objects`.

use mako_assets::{Image, PackPicture, VersionJar};
use mako_protocol::v774::address::offline_uuid;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::ProfileKind;
use mako_render::NamedFonts;
use mako_render::mc_font::OBJECT;
use mako_world_v774::PlayerList;
use serde_json::Value;

use crate::heads;
use crate::v774_game::entities::head_icons::HeadIcons;
use crate::v774_game::entities::{default_skin_index, default_skin_path};
use crate::v774_game::files::GameFiles;
use crate::v774_glint_sprites::{texture_path, with_namespace};

/// Files are read on the frame's thread.
const PICTURES_PER_FRAME: usize = 4;
/// The most bytes of a `textures` property. Mojang's have about 500.
const MAX_TEXTURES: usize = 8192;
const MAX_NAME: usize = 256;
/// The most heads that wait for their skin.
const MAX_WAITING_HEADS: usize = 512;
/// A larger picture is made smaller: it is shown 8 pixels wide.
const MAX_SIDE: u32 = 128;
/// Which default skin a head without a player has.
const STEVE: usize = 15;

/// What a component shows in place of letters, as the name of a font.
pub fn id_of(tag: &Nbt) -> Option<Box<str>> {
    let text = |key: &str| tag.get(key).and_then(Nbt::as_str);
    let id = if let Some(sprite) = text("sprite") {
        let atlas = with_namespace(text("atlas").unwrap_or("blocks"));
        format!("{OBJECT}sprite\n{atlas}\n{}", with_namespace(sprite))
    } else {
        let profile = crate::v774_tooltip::profile(tag.get("player")?);
        let ProfileKind::Partial {
            name,
            uuid,
            properties,
        } = profile.profile
        else {
            return None;
        };
        let textures = properties
            .into_iter()
            .find(|property| property.name == "textures" && property.value.len() <= MAX_TEXTURES)
            .map(|property| property.value);
        let hat = !matches!(tag.get("hat"), Some(Nbt::Byte(0)));
        let short = |text: Option<String>| text.filter(|text| text.len() <= MAX_NAME);
        format!(
            "{OBJECT}head\n{hat}\n{}\n{}\n{}\n{}",
            short(profile.skin_patch.body).unwrap_or_default(),
            textures.unwrap_or_default(),
            uuid.map(|uuid| uuid.to_string()).unwrap_or_default(),
            short(name).unwrap_or_default(),
        )
    };
    (id.len() <= MAX_TEXTURES + 4 * MAX_NAME).then(|| id.into())
}

/// The name of an object, taken apart.
#[derive(Debug, PartialEq)]
enum Object<'a> {
    Sprite {
        atlas: &'a str,
        name: &'a str,
    },
    Head {
        hat: bool,
        texture: Option<&'a str>,
        textures: Option<&'a str>,
        uuid: Option<u128>,
        name: Option<&'a str>,
    },
}

fn parse(id: &str) -> Option<Object<'_>> {
    let mut parts = id.strip_prefix(OBJECT)?.split('\n');
    let mut next = || parts.next();
    Some(match next()? {
        "sprite" => Object::Sprite {
            atlas: next()?,
            name: next()?,
        },
        _ => {
            let hat = next()? == "true";
            let mut next = || next().filter(|part| !part.is_empty());
            Object::Head {
                hat,
                texture: next(),
                textures: next(),
                uuid: next().and_then(|uuid| uuid.parse().ok()),
                name: next(),
            }
        }
    })
}

struct WaitingHead {
    id: String,
    textures: String,
    hat: bool,
}

/// Finds the pictures of the objects that texts show.
#[derive(Default)]
pub struct TextObjects {
    heads: Vec<WaitingHead>,
}

impl TextObjects {
    /// Once a frame. A head has its default skin until its own is here.
    pub fn update(
        &mut self,
        fonts: &NamedFonts,
        files: &GameFiles,
        skins: &mut HeadIcons,
        players: &PlayerList,
    ) {
        for id in fonts.take_wanted(PICTURES_PER_FRAME) {
            match parse(&id) {
                Some(Object::Sprite { atlas, name }) => {
                    let image = files.packed(|jar| sprite(jar, atlas, name));
                    let image = image.unwrap_or_else(crate::v774_pictures::missing);
                    fonts.set_object(&id, &image);
                }
                Some(Object::Head {
                    hat,
                    texture,
                    textures,
                    uuid,
                    name,
                }) => {
                    let uuid = uuid.or_else(|| name.map(offline_uuid));
                    let path = match texture {
                        Some(texture) => texture_path(texture),
                        None => default_skin_path(uuid.map_or(STEVE, default_skin_index)),
                    };
                    let skin = files.packed(|jar| Some(jar.read_picture(&path).ok()?.image));
                    if let Some(face) = skin.and_then(|skin| face(&skin, hat)) {
                        fonts.set_object(&id, &face);
                    }
                    if texture.is_some() {
                        continue;
                    }
                    let textures = textures.or_else(|| listed_textures(players, uuid, name));
                    if let Some(textures) = textures.map(str::to_owned) {
                        if self.heads.len() >= MAX_WAITING_HEADS {
                            self.heads.swap_remove(0);
                        }
                        self.heads.push(WaitingHead { id, textures, hat });
                    }
                }
                None => {}
            }
        }
        self.heads.retain(|head| {
            let Some((_, skin)) = skins.skin(&head.textures) else {
                return true;
            };
            if let Some(face) = face(skin, head.hat) {
                fonts.set_object(&head.id, &face);
            }
            false
        });
    }
}

/// The skin of a player who is on the server. The real client asks Mojang for a player without a skin
/// in the text, who has the same one there.
fn listed_textures<'a>(
    players: &'a PlayerList,
    uuid: Option<u128>,
    name: Option<&str>,
) -> Option<&'a str> {
    let named = |name| players.iter().find(|info| info.name == name);
    let info = uuid
        .and_then(|uuid| players.get(uuid))
        .or_else(|| named(name?))?;
    let property = info.properties.iter().find(|p| p.name == "textures")?;
    Some(&property.value)
}

fn face(skin: &Image, hat: bool) -> Option<Image> {
    if !hat {
        return heads::face_layers(skin).map(|(face, _)| face);
    }
    Some(Image {
        width: heads::HEAD_SIZE,
        height: heads::HEAD_SIZE,
        rgba: heads::face(skin)?.to_vec(),
    })
}

/// The first picture of a sprite, or `None` when its atlas has none of this name.
fn sprite(jar: &mut VersionJar, atlas: &str, name: &str) -> Option<Image> {
    let (namespace, path) = atlas.split_once(':')?;
    let lists = jar.read_layers(&format!("assets/{namespace}/atlases/{path}.json"));
    let mut found = None;
    for list in lists.ok()? {
        let list: Value = serde_json::from_slice(&list).unwrap_or_default();
        for source in list["sources"].as_array().into_iter().flatten() {
            let picture = file_of(source, name).and_then(|file| jar.read_picture(&file).ok());
            found = picture.or(found);
        }
    }
    first_frame(found?)
}

/// The file an atlas has a sprite from, if this source is where it comes from.
fn file_of(source: &Value, name: &str) -> Option<String> {
    let text = |key: &str| source[key].as_str();
    let kind = text("type")?;
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "directory" => {
            let (namespace, path) = name.split_once(':')?;
            let rest = path.strip_prefix(text("prefix")?)?;
            let folder = text("source")?;
            Some(texture_path(&format!("{namespace}:{folder}/{rest}")))
        }
        "single" => {
            let resource = text("resource")?;
            let sprite = with_namespace(text("sprite").unwrap_or(resource));
            (sprite == name).then(|| texture_path(resource))
        }
        _ => None,
    }
}

/// The upper left picture of an animated one, not larger than needed.
fn first_frame(picture: PackPicture) -> Option<Image> {
    let PackPicture { image, meta, .. } = picture;
    let meta: Value = meta
        .and_then(|meta| serde_json::from_slice(&meta).ok())
        .unwrap_or_default();
    let full = [image.width, image.height];
    let size = match meta.get("animation") {
        None => full,
        Some(animation) => {
            let side = |key: &str| {
                let side = animation[key].as_u64()?;
                u32::try_from(side).ok().filter(|side| *side > 0)
            };
            match (side("width"), side("height")) {
                (None, None) => [full[0].min(full[1]); 2],
                (w, h) => [w.unwrap_or(full[0]), h.unwrap_or(full[1])],
            }
        }
    };
    let [w, h] = [size[0].min(full[0]), size[1].min(full[1])];
    let [width, height] = [w, h].map(|side| side.min(MAX_SIDE));
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let at = (y * h / height * full[0] + x * w / width) as usize * 4;
            rgba.extend_from_slice(image.rgba.get(at..at + 4)?);
        }
    }
    Some(Image {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn compound(entries: &[(&str, Nbt)]) -> Nbt {
        let entries = entries.iter();
        Nbt::Compound(entries.map(|(k, v)| (k.to_string(), v.clone())).collect())
    }

    fn text(s: &str) -> Nbt {
        Nbt::String(s.into())
    }

    #[test]
    fn a_component_names_a_sprite_of_an_atlas() {
        let id = |entries: &[(&str, Nbt)]| id_of(&compound(entries)).unwrap();
        let stone = id(&[("sprite", text("block/stone"))]);
        assert_eq!(
            parse(&stone),
            Some(Object::Sprite {
                atlas: "minecraft:blocks",
                name: "minecraft:block/stone"
            })
        );
        let heart = id(&[("sprite", text("a:heart")), ("atlas", text("gui"))]);
        assert_eq!(
            parse(&heart),
            Some(Object::Sprite {
                atlas: "minecraft:gui",
                name: "a:heart"
            })
        );
        assert_eq!(id_of(&compound(&[("text", text("a"))])), None);
        let long = "a".repeat(MAX_TEXTURES * 2);
        assert_eq!(id_of(&compound(&[("sprite", text(&long))])), None);
    }

    #[test]
    fn a_component_names_a_player() {
        let id = |entries: &[(&str, Nbt)]| id_of(&compound(entries)).unwrap();
        let steve = id(&[("player", text("Steve"))]);
        let named = |hat, name| Object::Head {
            hat,
            texture: None,
            textures: None,
            uuid: None,
            name,
        };
        assert_eq!(parse(&steve), Some(named(true, Some("Steve"))));
        let profile = compound(&[("name", text("Steve"))]);
        let bare = id(&[("player", profile), ("hat", Nbt::Byte(0))]);
        assert_eq!(parse(&bare), Some(named(false, Some("Steve"))));
        assert_eq!(
            parse(&id(&[("player", compound(&[]))])),
            Some(named(true, None))
        );

        let property = compound(&[("name", text("textures")), ("value", text("abc="))]);
        let whole = id(&[(
            "player",
            compound(&[
                ("id", Nbt::IntArray(vec![0, 0, 0, 7])),
                ("texture", text("a:b/c")),
                ("properties", Nbt::List(vec![property])),
            ]),
        )]);
        assert_eq!(
            parse(&whole),
            Some(Object::Head {
                hat: true,
                texture: Some("a:b/c"),
                textures: Some("abc="),
                uuid: Some(7),
                name: None,
            })
        );
    }

    #[test]
    fn an_atlas_says_which_file_a_sprite_is() {
        let folder = serde_json::json!(
            {"type": "minecraft:directory", "source": "gui/sprites", "prefix": "icons/"}
        );
        assert_eq!(
            file_of(&folder, "a:icons/heart").as_deref(),
            Some("assets/a/textures/gui/sprites/heart.png")
        );
        assert_eq!(file_of(&folder, "a:heart"), None);
        let single = serde_json::json!({"type": "single", "resource": "b:c/d", "sprite": "bell"});
        assert_eq!(
            file_of(&single, "minecraft:bell").as_deref(),
            Some("assets/b/textures/c/d.png")
        );
        assert_eq!(file_of(&single, "b:c/d"), None);
    }

    /// A game with one atlas, one sprite in it and the skin of Steve, whose face is 9 and whose hat is 7.
    fn files(root: &std::path::Path) -> GameFiles {
        use std::io::Write;
        let png = |side: u32, texel: &dyn Fn(u32) -> [u8; 4]| {
            let rgba = (0..side * side).flat_map(texel).collect();
            let image = Image {
                width: side,
                height: side,
                rgba,
            };
            mako_assets::encode_png(&image).unwrap()
        };
        let skin = |at: u32| match at % 64 {
            0..40 => [9, 9, 9, 255],
            40..44 => [7, 7, 7, 255],
            _ => [0; 4],
        };
        let atlas = br#"{"sources":[{"type":"directory","source":"block","prefix":"block/"}]}"#;
        let dir = root.join("versions/1.21.11");
        std::fs::create_dir_all(&dir).unwrap();
        let mut zip = zip::ZipWriter::new(std::fs::File::create(dir.join("1.21.11.jar")).unwrap());
        for (name, bytes) in [
            ("atlases/blocks.json", atlas.to_vec()),
            ("textures/block/stone.png", png(16, &|_| [5, 5, 5, 255])),
            ("textures/entity/player/wide/steve.png", png(64, &skin)),
        ] {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(format!("assets/minecraft/{name}"), options)
                .unwrap();
            zip.write_all(&bytes).unwrap();
        }
        zip.finish().unwrap();
        let jar = mako_assets::MinecraftDir::at(root).version("1.21.11");
        GameFiles::new(jar.unwrap(), Vec::new())
    }

    #[test]
    fn a_text_that_shows_an_object_gets_its_picture() {
        let root = tempfile::tempdir().unwrap();
        let files = files(root.path());
        let fonts = NamedFonts::default();
        let mut objects = TextObjects::default();
        let mut skins = HeadIcons::default();
        let mut texels = |tag: &Nbt| {
            let number = fonts.number(&id_of(tag).unwrap());
            objects.update(&fonts, &files, &mut skins, &PlayerList::new());
            let ink = fonts.get(number)?.glyph('a')?.ink?;
            let (w, h) = (ink.bitmap.w, ink.bitmap.h);
            let first = ink.bitmap.pixels.rgba(0);
            Some(([w, h], first, ink.bitmap.pixels.rgba((w - 1) as usize)))
        };
        let grey = |level| [level, level, level, 255];
        let stone = compound(&[("sprite", text("block/stone"))]);
        assert_eq!(texels(&stone), Some(([16; 2], grey(5), grey(5))));
        let magenta = [0xf8, 0, 0xf8, 255];
        let checkers = Some(([16; 2], grey(0), magenta));
        let other = compound(&[("sprite", text("block/dirt"))]);
        assert_eq!(texels(&other), checkers);
        let other = compound(&[("sprite", text("block/stone")), ("atlas", text("gui"))]);
        assert_eq!(texels(&other), checkers);

        let steve = compound(&[("texture", text("entity/player/wide/steve"))]);
        let head = compound(&[("player", steve.clone())]);
        assert_eq!(texels(&head), Some(([8; 2], grey(7), grey(9))));
        let bare = compound(&[("player", steve), ("hat", Nbt::Byte(0))]);
        assert_eq!(texels(&bare), Some(([8; 2], grey(9), grey(9))));
        let nobody = compound(&[("player", compound(&[]))]);
        assert_eq!(texels(&nobody), Some(([8; 2], grey(7), grey(9))));
    }

    #[test]
    fn a_few_pictures_are_read_in_a_frame() {
        let root = tempfile::tempdir().unwrap();
        let files = files(root.path());
        let fonts = NamedFonts::default();
        let mut objects = TextObjects::default();
        let numbers: Vec<usize> = (0..PICTURES_PER_FRAME + 1)
            .map(|n| compound(&[("sprite", text(&n.to_string()))]))
            .map(|tag| fonts.number(&id_of(&tag).unwrap()))
            .collect();
        for shown in [PICTURES_PER_FRAME, PICTURES_PER_FRAME + 1] {
            let (skins, players) = (&mut HeadIcons::default(), &PlayerList::new());
            objects.update(&fonts, &files, skins, players);
            let has_ink = |number: &&usize| {
                let glyph = fonts.get(**number).unwrap().glyph('a').unwrap();
                glyph.ink.is_some()
            };
            assert_eq!(numbers.iter().filter(has_ink).count(), shown);
        }
    }

    fn picture(width: u32, height: u32, meta: Option<&str>) -> PackPicture {
        let texels = (0..width * height).flat_map(|at| (at as u8).to_le_bytes().repeat(4));
        PackPicture {
            image: Image {
                width,
                height,
                rgba: texels.collect(),
            },
            meta: meta.map(|meta| meta.as_bytes().to_vec()),
            own_size: (width, height),
        }
    }

    #[test]
    fn a_sprite_is_the_first_frame_of_its_picture() {
        let size = |picture| {
            let image = first_frame(picture).unwrap();
            assert_eq!(image.rgba.len() as u32, image.width * image.height * 4);
            (image.width, image.height)
        };
        assert_eq!(size(picture(4, 12, Some(r#"{"animation":{}}"#))), (4, 4));
        let wide = r#"{"animation":{"width":4,"height":2}}"#;
        assert_eq!(size(picture(4, 12, Some(wide))), (4, 2));
        assert_eq!(size(picture(6, 2, None)), (6, 2), "squeezed when drawn");
        assert_eq!(size(picture(512, 100, None)), (MAX_SIDE, 100));
        let small = first_frame(picture(2, 2, None)).unwrap();
        let first_of_each: Vec<u8> = small.rgba.iter().copied().step_by(4).collect();
        assert_eq!(first_of_each, [0, 1, 2, 3]);
    }

    #[test]
    fn a_head_without_a_skin_is_looked_for_among_the_players() {
        use mako_protocol::v774::entities::clientbound::{PlayerInfoEntry, PlayerInfoUpdate};
        use mako_protocol::v774::login::ProfileProperty;
        let property = ProfileProperty {
            name: "textures".into(),
            value: "abc=".into(),
            signature: None,
        };
        let mut players = PlayerList::new();
        players.apply_update(&PlayerInfoUpdate {
            actions: 0x01,
            entries: vec![PlayerInfoEntry {
                uuid: 7,
                name: Some("One".into()),
                properties: vec![property],
                ..Default::default()
            }],
        });
        assert_eq!(listed_textures(&players, Some(7), None), Some("abc="));
        assert_eq!(listed_textures(&players, None, Some("One")), Some("abc="));
        let uuid = Some(offline_uuid("One"));
        assert_eq!(listed_textures(&players, uuid, Some("One")), Some("abc="));
        assert_eq!(listed_textures(&players, Some(8), None), None);
    }
}
