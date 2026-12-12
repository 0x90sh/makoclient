# Packet recorder

Use it when something looks wrong on a real server (holograms, maps, scoreboards, chunks, kicks). The client saves what the server sent and what your client sent in the game. A developer plays it back on a PC, so the bug shows up again and can be fixed fast.

## Record (3 steps)

1. Open the Mako menu, go to Settings, then Developer. Turn on "Record server packets". (Or start the client with `--record-packets`.)
2. Join the server and walk around the place with the bug. The chat shows `[Mako] Recording packets to <path>`.
3. Leave the server, or turn the setting off. The chat shows `[Mako] Packet recording saved to <path>`.

The setting is off by default. It stays on until you turn it off. A new file starts at every join.

You can also turn it on while you are already on a server. Recording starts at once. The file begins with the server's join and the last respawn, so it can be replayed, but blocks and entities that were already loaded are missing. Switch lobby (or rejoin) after turning it on, so the server sends the whole area again. The chat says this too.

## Where the file is

In the Mako data folder, in `recordings`:

- Windows: `%APPDATA%\mako-client\recordings\`
- Linux: `~/.config/mako-client/recordings/`

The name is `<server>-<date>_<time>.makorec`. Files are compressed. A 10 minute walk is usually a few MB.

## Send it

Send the `.makorec` file to the Mako team (chat message or file share). Say what looks wrong and where in the lobby.

## What is inside

- What the server sent to you after the join finished (Play packets). This includes chat, player names and the world.
- What your client sent in the game (Play packets): your position, look, held slot, clicks, and the other game actions. It helps when the server reacts to something your client did, for example a kick.
- Not inside: login, encryption, your Microsoft or Minecraft token, and the text you type. Chat you type and commands are not saved. Neither are tab-complete text, sign text, or the book and anvil-rename plugin messages (channels `MC|BEdit`, `MC|BSign`, `MC|ItemName`), because they hold typed text. The client drops these packets before they are written.
- Other plugin messages from your client are saved with their payload, for example the brand (`MC|Brand`) and channel registration (`REGISTER`). Anti-cheat plugins read these, so they help when a kick is about the client.

The file shows what the server showed you. Do not send a file from a private server unless the owner is fine with it.

## Replay (developer)

```
python3 tools/replay-server.py <file>.makorec
cargo run -p mako-client -- --connect 127.0.0.1:25599
```

- The server binds `127.0.0.1` only. It accepts an offline login with any name.
- It sends the packets with the original timing. `--fast` sends them without waiting. `--port <n>` changes the port.
- It skips Keep Alive, Set Compression, Resource Pack Send and Disconnect. It also skips what your client sent, because the replay server only sends what the server sent. After the last packet it keeps the client connected with its own Keep Alive.
- It reads both file versions (`MAKOREC1` and `MAKOREC2`).
- Your own entity id is the one from the recording. The server prints it at start.
- The login UUID comes from the offline name, so the own entry in the recorded player list can differ from it.

## File format

`MAKOREC2`, then one zlib stream. In the stream: protocol number (i32, little endian), then records of `time_ms` (u32), `direction` (u8: 0 = server to client, 1 = client to server), `length` (u32), `length` bytes. The bytes are one decompressed and decrypted packet: packet id as var int, then the body. `time_ms` counts from the end of the login, and both directions use the same clock. A file that was cut off (crash) still reads up to the cut. Readers check every length (1 to 8 MiB) and every direction byte.

Older files start with `MAKOREC1`. They have no direction byte and every record is a server packet. Readers still accept them. Code: `crates/mako-protocol/src/recording.rs`.
