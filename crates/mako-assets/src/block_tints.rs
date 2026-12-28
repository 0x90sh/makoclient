//! The colours of tinted faces that hang on the block's state and not on the biome: stems and
//! redstone wire of 1.21.11. Read off the dust that falls from each state in the real client
//! (`1.21.11-shots-stems`, oracle run 52317826171).

/// Melon and pumpkin stems by their age.
const STEMS: [u32; 8] = [
    0x00_ff_00, 0x20_f7_04, 0x40_ef_08, 0x60_e7_0c, 0x80_df_10, 0xa0_d7_14, 0xc0_cf_18, 0xe0_c7_1c,
];
/// Both stems with a fruit.
const ATTACHED: u32 = 0xe0_c7_1c;
/// Redstone wire by its power.
const WIRE: [u32; 16] = [
    0x4c_00_00, 0x70_00_00, 0x7a_00_00, 0x84_00_00, 0x8e_00_00, 0x99_00_00, 0xa3_00_00, 0xad_00_00,
    0xb7_00_00, 0xc1_00_00, 0xcc_00_00, 0xd6_00_00, 0xe0_00_00, 0xea_06_00, 0xf4_1b_00, 0xff_32_00,
];

/// The colour of a block whose tint hangs on its state. `property` gives the value of one of its
/// properties.
pub fn state_tint<'a>(block: &str, property: impl Fn(&str) -> Option<&'a str>) -> Option<u32> {
    let pick = |colours: &[u32], key: &str| {
        let value: usize = property(key).and_then(|v| v.parse().ok()).unwrap_or(0);
        colours.get(value).or(colours.last()).copied()
    };
    match block {
        "melon_stem" | "pumpkin_stem" => pick(&STEMS, "age"),
        "attached_melon_stem" | "attached_pumpkin_stem" => Some(ATTACHED),
        "redstone_wire" => pick(&WIRE, "power"),
        _ => None,
    }
}
