
type Made = Bake;
fn made(sprite: HeldSprite) -> Made {
    Bake::done(Some(sprite))
}
