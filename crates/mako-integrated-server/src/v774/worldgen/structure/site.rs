/// The part of the world a structure is built into. Block states are written as
/// `minecraft:name[key=value,...]` with sorted keys.
pub trait Site {
    fn block(&self, at: [i32; 3]) -> Option<&str>;
    /// Also empties a container that stood there.
    fn set(&mut self, at: [i32; 3], state: &str);
    /// The container at `at` is filled from this loot table when it is opened first.
    fn loot(&mut self, at: [i32; 3], table: &str, seed: i64);
}
