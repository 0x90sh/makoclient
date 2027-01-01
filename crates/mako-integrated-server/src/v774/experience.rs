//! Which orbs an amount of experience becomes, as the real 1.21.11 server has it
//! (`tools/server-probe/stations.py`, scene `grind`; 617 and 1237 are from the Minecraft Wiki,
//! "Experience").

/// What an orb can be worth when it comes into the world.
const SIZES: [i32; 11] = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];

/// The orbs of an amount: always the largest that still fits.
pub fn split(mut amount: i32) -> impl Iterator<Item = i32> {
    std::iter::from_fn(move || {
        let size = SIZES.into_iter().find(|size| *size <= amount)?;
        amount -= size;
        Some(size)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_becomes_the_largest_orbs_that_fit() {
        assert_eq!(split(23).collect::<Vec<_>>(), [17, 3, 3]);
        assert_eq!(split(2780).collect::<Vec<_>>(), [2477, 149, 149, 3, 1, 1]);
        assert_eq!(split(0).chain(split(-5)).count(), 0);
    }
}
