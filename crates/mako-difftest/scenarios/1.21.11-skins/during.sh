#!/bin/bash
# The skin server of SkinProbe.java: its made-up skins come from this machine, and nothing is asked from Mojang.
echo "127.0.0.1 textures.minecraft.net" | sudo tee -a /etc/hosts
mkdir -p "$1/texture"
sudo python3 -I -m http.server 80 --bind 127.0.0.1 --directory "$1"
