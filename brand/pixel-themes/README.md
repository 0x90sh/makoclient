# Pixel themes

The four Mako themes in one pixel-art style, each with a matching cape. The pictures are the theme pictures of the game and the website since 0.2.1 (copies of `wallpapers/` are in `docs/images/wallpapers` and `web/assets/wallpapers`). The `.makotheme` files are built into the launcher as its Mako, Sakura, Autumn and Winter themes. The capes are not published yet.

![The four themes with their capes](overview.webp)

| Theme | Picture (3840 × 2160) | Launcher theme | Cape (2400 × 3840) | Cape for the game |
| --- | --- | --- | --- | --- |
| Mako | [graphite.webp](wallpapers/graphite.webp) | [mako-pixel.makotheme](themes/mako-pixel.makotheme) | [mako-4k.png](capes/mako-4k.png) | [Moonlit Lake](capes/moonlit_lake) |
| Sakura | [sakura.webp](wallpapers/sakura.webp) | [sakura-pixel.makotheme](themes/sakura-pixel.makotheme) | [sakura-4k.png](capes/sakura-4k.png) | [Sakura Lake](capes/sakura_lake) |
| Autumn | [autumn.webp](wallpapers/autumn.webp) | [autumn-pixel.makotheme](themes/autumn-pixel.makotheme) | [autumn-4k.png](capes/autumn-4k.png) | [Autumn River](capes/autumn_river) |
| Winter | [winter.webp](wallpapers/winter.webp) | [winter-pixel.makotheme](themes/winter-pixel.makotheme) | [winter-4k.png](capes/winter-4k.png) | [Winter Cabin](capes/winter_cabin) |

The pictures have the same names as the current ones in `docs/images/wallpapers`.

## Style

- Bright, clear colours. Never grey, grey-green or dark plum launcher panels.
- Mako is a deep blue night. Sakura, Autumn and Winter are light.
- No animals as the main thing. Only a tiny shark fin and a few birds far away.
- On the capes the main things stand on the sides, never in the middle.

All art is our own and comes from `draw.py`.

## Try them

- Launcher: Settings, Appearance, import a `.makotheme` file. Works in the Slint launcher.
- Game: Themes page, Folder, copy a `.makotheme` file into that folder.

## Make the files again

Needs Python with `numpy`, `opencv-python` and `pillow`.

```
mkdir raw
python draw.py wallpaper raw
python draw.py cape raw
python build.py raw .
```

## Publish the capes

At release time, from the repository root in PowerShell, as described in [../capes/README.md](../capes/README.md):

```
tools\publish-cosmetics.ps1 brand\pixel-themes\capes\moonlit_lake
tools\publish-cosmetics.ps1 brand\pixel-themes\capes\sakura_lake
tools\publish-cosmetics.ps1 brand\pixel-themes\capes\autumn_river
tools\publish-cosmetics.ps1 brand\pixel-themes\capes\winter_cabin
```

Each `cape.json` has `source: private`: only players who own the cape see it. The capes are earned as a reward, not free; the condition is not decided.
