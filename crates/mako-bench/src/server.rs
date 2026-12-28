use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use mako_protocol::chunk::encode_column;
use mako_protocol::codec::Position;
use mako_protocol::codec::{
    read_string, read_u16, read_var_int, write_bool, write_f32, write_f64, write_i8, write_i32,
    write_i64, write_position, write_string, write_u8, write_u16, write_var_int,
};
use mako_world::{BlockState, World};

use crate::terrain::{self, Scene};

const PROTOCOL: i32 = 47;
const TICK: Duration = Duration::from_millis(50);
const NOON: i64 = 6000;
const MAX_FRAME: usize = 1 << 21;
const PLANT_IDS: [u16; 3] = [0, 31, 38];

pub struct Config {
    pub scene: Scene,
    pub view: i32,
    pub port: u16,
    pub sweep_ticks: u32,
}

fn frame(id: i32, body: &[u8]) -> Vec<u8> {
    let mut inner = Vec::with_capacity(body.len() + 5);
    write_var_int(&mut inner, id);
    inner.extend_from_slice(body);
    let mut out = Vec::with_capacity(inner.len() + 5);
    write_var_int(&mut out, inner.len() as i32);
    out.extend_from_slice(&inner);
    out
}

fn clear_air(world: &World, x: i32, y: i32, z: i32) -> bool {
    (0..3).all(|dy| PLANT_IDS.contains(&world.block(x, y + dy, z).id()))
}

pub fn spawn_point(world: &World, scene: Scene, radius: i32) -> [f64; 3] {
    match scene {
        Scene::Caves => [
            f64::from(terrain::cave_ring_radius(radius)) + 0.5,
            38.0,
            0.5,
        ],
        Scene::Hills => {
            for r in 0..64 {
                for (dx, dz) in [(r, 0), (-r, 0), (0, r), (0, -r), (r, r), (-r, -r)] {
                    let (x, z) = (8 + dx, 8 + dz);
                    let h = terrain::height(x, z);
                    let solid_below = world.block(x, h, z) != BlockState::AIR;
                    if h > 66 && solid_below && clear_air(world, x, h + 1, z) {
                        return [f64::from(x) + 0.5, f64::from(h + 1), f64::from(z) + 0.5];
                    }
                }
            }
            [8.5, 90.0, 8.5]
        }
    }
}

fn position_look(spawn: [f64; 3], yaw: f32, pitch: f32) -> Vec<u8> {
    let mut b = Vec::new();
    write_f64(&mut b, spawn[0]);
    write_f64(&mut b, spawn[1]);
    write_f64(&mut b, spawn[2]);
    write_f32(&mut b, yaw);
    write_f32(&mut b, pitch);
    write_i8(&mut b, 0);
    frame(0x08, &b)
}

fn time_update(age: i64) -> Vec<u8> {
    let mut b = Vec::new();
    write_i64(&mut b, age);
    write_i64(&mut b, -NOON);
    frame(0x03, &b)
}

fn read_frame(stream: &mut TcpStream) -> Result<Vec<u8>> {
    let len = read_var_int(stream)?;
    if len < 0 || len as usize > MAX_FRAME {
        bail!("bad frame length {len}");
    }
    let mut buf = vec![0u8; len as usize];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}

fn login(stream: &mut TcpStream) -> Result<String> {
    let handshake = read_frame(stream)?;
    let mut r = handshake.as_slice();
    let id = read_var_int(&mut r)?;
    let protocol = read_var_int(&mut r)?;
    read_string(&mut r, 255)?;
    read_u16(&mut r)?;
    let next = read_var_int(&mut r)?;
    if id != 0 || next != 2 {
        bail!("not a login handshake (state {next})");
    }
    if protocol != PROTOCOL {
        bail!("protocol {protocol}, expected {PROTOCOL}");
    }
    let start = read_frame(stream)?;
    let mut r = start.as_slice();
    read_var_int(&mut r)?;
    let name = read_string(&mut r, 16)?;
    let mut b = Vec::new();
    write_string(&mut b, "00000000-0000-3000-8000-000000000001", 36)?;
    write_string(&mut b, &name, 16)?;
    stream.write_all(&frame(0x02, &b))?;
    Ok(name)
}

fn join_packets(spawn: [f64; 3]) -> Result<Vec<Vec<u8>>> {
    let mut join = Vec::new();
    write_i32(&mut join, 1);
    write_u8(&mut join, 1);
    write_i8(&mut join, 0);
    write_u8(&mut join, 0);
    write_u8(&mut join, 1);
    write_string(&mut join, "flat", 16)?;
    write_bool(&mut join, false);

    let mut spawn_pos = Vec::new();
    write_position(
        &mut spawn_pos,
        Position {
            x: spawn[0] as i32,
            y: spawn[1] as i32,
            z: spawn[2] as i32,
        },
    );

    let mut abilities = Vec::new();
    write_i8(&mut abilities, 0);
    write_f32(&mut abilities, 0.05);
    write_f32(&mut abilities, 0.1);

    Ok(vec![
        frame(0x01, &join),
        frame(0x05, &spawn_pos),
        frame(0x39, &abilities),
    ])
}

fn world_radius(scene: Scene, view: i32) -> i32 {
    match scene {
        Scene::Hills => view + 6,
        Scene::Caves => view * 2 + 2,
    }
}

fn chunk_packets(world: &World, spawn: [f64; 3], view: i32) -> Vec<Vec<u8>> {
    let (cx, cz) = ((spawn[0] as i32) >> 4, (spawn[2] as i32) >> 4);
    let mut columns: Vec<_> = world
        .columns()
        .filter(|(pos, _)| (pos.x - cx).abs() <= view && (pos.z - cz).abs() <= view)
        .collect();
    columns.sort_by_key(|(pos, _)| (pos.x - cx).pow(2) + (pos.z - cz).pow(2));
    columns
        .into_iter()
        .map(|(pos, column)| {
            let mut column = column.clone();
            column.biomes = Some(Box::new([1u8; 256]));
            let (mask, data) = encode_column(&column, true, true);
            let mut b = Vec::with_capacity(data.len() + 16);
            write_i32(&mut b, pos.x);
            write_i32(&mut b, pos.z);
            write_bool(&mut b, true);
            write_u16(&mut b, mask);
            write_var_int(&mut b, data.len() as i32);
            b.extend_from_slice(&data);
            frame(0x21, &b)
        })
        .collect()
}

fn serve_client(
    mut stream: TcpStream,
    cfg: &Config,
    spawn: [f64; 3],
    chunks: &[Vec<u8>],
) -> Result<()> {
    stream.set_nodelay(true)?;
    let name = login(&mut stream)?;
    eprintln!("bench server: {name} joined");
    for packet in join_packets(spawn)? {
        stream.write_all(&packet)?;
    }
    stream.write_all(&time_update(0))?;
    stream.write_all(&position_look(spawn, 0.0, 0.0))?;
    for packet in chunks {
        stream.write_all(packet)?;
    }
    eprintln!("bench server: sent {} chunks", chunks.len());

    let gone = Arc::new(AtomicBool::new(false));
    let mut reader = stream.try_clone()?;
    let flag = gone.clone();
    std::thread::spawn(move || {
        while read_frame(&mut reader).is_ok() {}
        flag.store(true, Ordering::Relaxed);
    });

    let start = Instant::now();
    let mut tick: u64 = 0;
    while !gone.load(Ordering::Relaxed) {
        let yaw = (tick % u64::from(cfg.sweep_ticks)) as f32 * 360.0 / cfg.sweep_ticks as f32;
        stream.write_all(&position_look(spawn, yaw, 5.0))?;
        if tick.is_multiple_of(20) {
            stream.write_all(&time_update(tick as i64))?;
        }
        if tick.is_multiple_of(100) {
            let mut b = Vec::new();
            write_var_int(&mut b, (tick / 100) as i32);
            stream.write_all(&frame(0x00, &b))?;
        }
        tick += 1;
        let due = start + TICK * tick as u32;
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    eprintln!("bench server: {name} left after {tick} ticks");
    Ok(())
}

pub fn run(cfg: &Config) -> Result<()> {
    let radius = world_radius(cfg.scene, cfg.view);
    let world = terrain::generate(radius, cfg.scene);
    let spawn = spawn_point(&world, cfg.scene, radius);
    let chunks = chunk_packets(&world, spawn, cfg.view);
    let listener = TcpListener::bind(("127.0.0.1", cfg.port))
        .with_context(|| format!("cannot listen on port {}", cfg.port))?;
    eprintln!(
        "bench server: {} scene, {} chunks, spawn {:.1} {:.1} {:.1}, port {} (ready)",
        cfg.scene.name(),
        chunks.len(),
        spawn[0],
        spawn[1],
        spawn[2],
        cfg.port
    );
    for stream in listener.incoming() {
        let stream = stream?;
        if let Err(error) = serve_client(stream, cfg, spawn, &chunks) {
            eprintln!("bench server: connection ended: {error:#}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use mako_protocol::{ServerEvent, connect_offline};

    use super::*;

    fn config(scene: Scene, view: i32) -> Config {
        Config {
            scene,
            view,
            port: 0,
            sweep_ticks: 40,
        }
    }

    #[test]
    fn hills_spawn_stands_on_dry_clear_ground() {
        let cfg = config(Scene::Hills, 2);
        let radius = world_radius(cfg.scene, cfg.view);
        let world = terrain::generate(radius, cfg.scene);
        let spawn = spawn_point(&world, cfg.scene, radius);
        let (x, y, z) = (spawn[0] as i32, spawn[1] as i32, spawn[2] as i32);
        assert!(y > 66);
        assert_ne!(world.block(x, y - 1, z), BlockState::AIR);
        assert!(clear_air(&world, x, y, z));
    }

    #[test]
    fn caves_spawn_is_inside_the_ring_tunnel() {
        let radius = world_radius(Scene::Caves, 2);
        let world = terrain::generate(radius, Scene::Caves);
        let spawn = spawn_point(&world, Scene::Caves, radius);
        let (x, y, z) = (spawn[0] as i32, spawn[1] as i32, spawn[2] as i32);
        assert!(clear_air(&world, x, y, z));
        assert_ne!(world.block(x, y - 1, z), BlockState::AIR);
    }

    #[test]
    fn only_the_view_square_around_the_spawn_is_sent() {
        let radius = world_radius(Scene::Hills, 3);
        let world = terrain::generate(radius, Scene::Hills);
        let spawn = spawn_point(&world, Scene::Hills, radius);
        assert_eq!(chunk_packets(&world, spawn, 3).len(), 49);
        assert_eq!(chunk_packets(&world, spawn, 1).len(), 9);
    }

    #[test]
    fn a_protocol_47_client_joins_and_receives_chunks_and_a_sweeping_yaw() {
        let cfg = config(Scene::Hills, 2);
        let radius = world_radius(cfg.scene, cfg.view);
        let world = terrain::generate(radius, cfg.scene);
        let spawn = spawn_point(&world, cfg.scene, radius);
        let chunks = chunk_packets(&world, spawn, cfg.view);
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let expected = chunks.len();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let _ = serve_client(stream, &cfg, spawn, &chunks);
        });

        let mut client = connect_offline("127.0.0.1", port, "Bench").unwrap();
        let mut joined = false;
        let mut loaded = 0;
        let mut yaws = Vec::new();
        while loaded < expected || yaws.len() < 3 {
            match client.recv_timeout(Duration::from_secs(5)).unwrap() {
                ServerEvent::Joined { .. } => joined = true,
                ServerEvent::ChunkLoaded(..) => loaded += 1,
                ServerEvent::ChunksLoaded(columns) => loaded += columns.len(),
                ServerEvent::PositionAndLook { x, y, z, yaw, .. } => {
                    assert_eq!([x, y, z], spawn);
                    yaws.push(yaw);
                }
                _ => {}
            }
        }
        client.close();
        assert!(joined);
        assert_eq!(loaded, expected);
        assert_eq!(yaws[0], 0.0);
        assert!(yaws.windows(2).skip(1).all(|w| w[1] > w[0]));
    }
}
