// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loading a mod and running its lifecycle.

use wasmi::{
    Config, Engine, ExternType, Instance, Linker, Memory, Module, Store, StoreLimitsBuilder,
    TrapCode, TypedFunc,
};

use crate::abi;
use crate::error::{CallError, LoadError, Phase, StopReason, Stopped};
use crate::host::Host;
use crate::limits::Limits;
use crate::link::{self, AbiError, State};
use crate::types::{Bind, Event, Permission, Size, Skin, SkinBox};

const WASM_PAGE: u64 = 64 * 1024;

/// Loads mods. Make one per launcher and share it; each [`Mod`] it loads is isolated from the others.
///
/// ```no_run
/// # fn run<H: peakstone_host::Host + 'static>(wasm: &[u8], host: H) -> Result<(), Box<dyn std::error::Error>> {
/// use peakstone_host::{Event, Limits, Runtime};
///
/// let runtime = Runtime::new(Limits::default());
/// let mut m = runtime.load(wasm, ["hud", "player_state"], host)?; // refuses a mod that breaks the rules
/// m.init()?;
/// m.on_event(Event::WorldJoined)?;
/// m.tick()?;   // 20 times a second while in a world
/// m.render()?; // every frame the HUD is drawn
/// # Ok(()) }
/// ```
#[derive(Debug, Clone)]
pub struct Runtime {
    engine: Engine,
    limits: Limits,
}

impl Default for Runtime {
    fn default() -> Self {
        Runtime::new(Limits::default())
    }
}

impl Runtime {
    /// A runtime that enforces `limits` on every mod it loads.
    pub fn new(limits: Limits) -> Runtime {
        let mut config = Config::default();
        config
            .consume_fuel(true)
            .allow_start_fn(false)
            .wasm_multi_memory(false)
            .wasm_custom_page_sizes(false)
            .set_max_recursion_depth(limits.max_call_depth.max(1));
        // wasmi asks for min <= max; lower the minimum first for small stacks.
        if limits.stack_bytes < 1000 {
            config.set_min_stack_height(limits.stack_bytes);
        }
        config.set_max_stack_height(limits.stack_bytes);
        Runtime {
            engine: Engine::new(&config),
            limits,
        }
    }

    /// The limits this runtime enforces.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Checks `wasm` against the standard and the declared `permissions` (the manifest's `permissions`), then
    /// instantiates it with the functions of those permissions only. No code of the mod runs here.
    ///
    /// Check the package (signature, `manifest.json`, `mako_api`) before you call this; `spec/host-rules.md`
    /// rules 1 and 2. This function applies rules 3 to 8.
    pub fn load<H, I, S>(&self, wasm: &[u8], permissions: I, host: H) -> Result<Mod<H>, LoadError>
    where
        H: Host + 'static,
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let permissions = abi::parse_permissions(permissions)?;
        abi::check_bytes(wasm, self.limits.module_bytes)?;
        let module = Module::new(&self.engine, wasm).map_err(abi::invalid)?;
        abi::check_module(&module, &permissions)?;
        if let Some(ExternType::Memory(ty)) = module.get_export("memory") {
            let min = ty.minimum().saturating_mul(WASM_PAGE);
            if min > self.limits.memory_bytes as u64 {
                return Err(LoadError::new(
                    "wasm-limit",
                    format!(
                        "mod.wasm starts with {min} bytes of memory; this host allows {}. Fix: use less static data, or a smaller stack (`-C link-arg=-zstack-size=...`)",
                        self.limits.memory_bytes
                    ),
                ));
            }
        }

        let state = State {
            host,
            limits: StoreLimitsBuilder::new()
                .memory_size(self.limits.memory_bytes)
                .table_elements(self.limits.table_elements)
                .instances(1)
                .memories(1)
                .tables(1)
                .trap_on_grow_failure(true)
                .build(),
            phase: None,
            area: Size::default(),
            draws: 0,
            draw_cap: self.limits.draws_per_render,
            binds: Vec::new(),
            memory: None,
            realloc: None,
            skin_boxes: Vec::new(),
            skin_box_cap: self.limits.skin_boxes,
            rgba_draws: 0,
            rgba_draw_cap: self.limits.rgba_draws_per_render,
            max_rgba_side: self.limits.max_rgba_side,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(self.limits.init_fuel)
            .map_err(|e| LoadError::new("wasm-instantiate", e.to_string()))?;

        let mut linker = Linker::new(&self.engine);
        link::link(&mut linker, &permissions)
            .map_err(|e| LoadError::new("wasm-instantiate", e.to_string()))?;
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| {
                let code = if e.to_string().contains("limit") {
                    "wasm-limit"
                } else {
                    "wasm-instantiate"
                };
                LoadError::new(
                    code,
                    format!("mod.wasm could not be instantiated: {e}. Fix: rebuild it with the peakstone-mod SDK; a table or memory may be larger than this host allows"),
                )
            })?;

        let exports = Exports::get(&store, instance).map_err(|e| {
            LoadError::new(
                "wasm-export",
                format!("{e}. Fix: rebuild the mod with the peakstone-mod SDK"),
            )
        })?;
        let realloc = instance
            .get_typed_func::<(i32, i32, i32, i32), i32>(&store, "cabi_realloc")
            .ok();
        let state = store.data_mut();
        state.memory = Some(exports.memory);
        state.realloc = realloc;
        Ok(Mod {
            store,
            exports,
            permissions,
            status: Status::Loaded,
            fuel: Fuel {
                init: self.limits.init_fuel,
                tick: self.limits.tick_fuel,
                render: self.limits.render_fuel,
                event: self.limits.event_fuel,
                skin_mesh: self.limits.skin_mesh_fuel,
                camera: self.limits.camera_fuel,
            },
            last_fuel: 0,
        })
    }
}

struct Exports {
    memory: Memory,
    init: TypedFunc<(), i32>,
    tick: TypedFunc<(), ()>,
    render: TypedFunc<(), ()>,
    on_event: TypedFunc<(i32, i32, i32), ()>,
    post_init: Option<TypedFunc<i32, ()>>,
    build_skin_mesh: Option<TypedFunc<(i32, i32, i32), ()>>,
    update_camera: Option<TypedFunc<f32, ()>>,
}

impl Exports {
    fn get<H>(store: &Store<State<H>>, i: Instance) -> Result<Exports, wasmi::Error> {
        let func = |name: &str| {
            i.get_func(store, name)
                .ok_or_else(|| wasmi::Error::new(format!("mod.wasm does not export `{name}`")))
        };
        Ok(Exports {
            memory: i
                .get_memory(store, "memory")
                .ok_or_else(|| wasmi::Error::new("mod.wasm does not export `memory`"))?,
            init: func("init")?.typed(store)?,
            tick: func("tick")?.typed(store)?,
            render: func("render")?.typed(store)?,
            on_event: func("on-event")?.typed(store)?,
            post_init: match i.get_func(store, "cabi_post_init") {
                Some(f) => Some(f.typed(store)?),
                None => None,
            },
            build_skin_mesh: match i.get_func(store, "build-skin-mesh") {
                Some(f) => Some(f.typed(store)?),
                None => None,
            },
            update_camera: match i.get_func(store, "update-camera") {
                Some(f) => Some(f.typed(store)?),
                None => None,
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    Loaded,
    Active,
    Stopped(Stopped),
}

/// One loaded mod and the launcher's [`Host`] for it.
///
/// Call [`init`](Mod::init) once, then [`tick`](Mod::tick), [`render`](Mod::render) and
/// [`on_event`](Mod::on_event) from one thread. When a call returns [`CallError::Stopped`], the mod is unloaded:
/// every later call returns the same error without running mod code. Show the message and drop the `Mod`.
pub struct Mod<H> {
    store: Store<State<H>>,
    exports: Exports,
    permissions: Vec<Permission>,
    status: Status,
    fuel: Fuel,
    last_fuel: u64,
}

impl<H: Host + 'static> Mod<H> {
    /// Runs `init`. On `ok` the mod is active. On `err(message)` it stops with
    /// [`StopReason::InitFailed`]; show the message to the player.
    pub fn init(&mut self) -> Result<(), CallError> {
        match &self.status {
            Status::Loaded => {}
            Status::Active => return Err(CallError::AlreadyInitialized),
            Status::Stopped(s) => return Err(CallError::Stopped(s.clone())),
        }
        let (init, post, memory) = (
            self.exports.init,
            self.exports.post_init,
            self.exports.memory,
        );
        let fuel = self.fuel.init;
        let outcome = self.run(Phase::Init, fuel, |store| {
            let ptr = init.call(&mut *store, ())?;
            let result = read_init_result(store, memory, ptr);
            if let Some(post) = post {
                post.call(&mut *store, ptr)?;
            }
            result
        })?;
        match outcome {
            Ok(()) => {
                self.status = Status::Active;
                Ok(())
            }
            Err(message) => Err(self.stop(Phase::Init, StopReason::InitFailed(message))),
        }
    }

    /// Runs `tick`. Call it 20 times a second while the player is in a world.
    pub fn tick(&mut self) -> Result<(), CallError> {
        self.active()?;
        let (f, fuel) = (self.exports.tick, self.fuel.tick);
        self.run(Phase::Tick, fuel, |store| f.call(store, ()))
    }

    /// Runs `render`. Call it on every frame the HUD is drawn; draw calls reach the host only during it.
    pub fn render(&mut self) -> Result<(), CallError> {
        self.active()?;
        let s = self.store.data_mut();
        s.draws = 0;
        s.rgba_draws = 0;
        s.area = s.host.area();
        let (f, fuel) = (self.exports.render, self.fuel.render);
        self.run(Phase::Render, fuel, |store| f.call(store, ()))
    }

    /// Delivers an event. Events the mod may not receive are dropped without calling it: input events without
    /// `input`, `area-resized` without `hud`, button and bind events while a text field is focused, and bind ids
    /// the mod never registered.
    pub fn on_event(&mut self, event: Event) -> Result<(), CallError> {
        self.active()?;
        let has = |p| self.permissions.contains(&p);
        let deliver = match event {
            Event::BindPressed(id) | Event::BindReleased(id) => {
                has(Permission::Input)
                    && self.store.data().binds.iter().any(|b| b.id == id)
                    && !self.store.data_mut().host.text_field_focused()
            }
            Event::ButtonPressed(_) | Event::ButtonReleased(_) => {
                has(Permission::Input) && !self.store.data_mut().host.text_field_focused()
            }
            Event::AreaResized(_) => has(Permission::Hud),
            Event::WorldJoined | Event::WorldLeft => true,
        };
        if !deliver {
            return Ok(());
        }
        let args = lower_event(event);
        let (f, fuel) = (self.exports.on_event, self.fuel.event);
        self.run(Phase::Event, fuel, |store| f.call(store, args))
    }

    /// Whether [`build_skin_mesh`](Mod::build_skin_mesh) does anything: the mod declares `player_skin_mesh` and
    /// exports `build-skin-mesh`.
    pub fn builds_skin_meshes(&self) -> bool {
        self.permissions.contains(&Permission::PlayerSkinMesh)
            && self.exports.build_skin_mesh.is_some()
    }

    /// Runs `build-skin-mesh` for one skin and returns the boxes the mod added (at most
    /// [`Limits::skin_boxes`](crate::Limits::skin_boxes)). Call it once per skin and cache the result; the mod gets
    /// only the pixels and the model, never whose skin it is. Returns no boxes when
    /// [`builds_skin_meshes`](Mod::builds_skin_meshes) is false or `pixels` is not 64 x 64 RGBA.
    pub fn build_skin_mesh(&mut self, skin: &Skin) -> Result<Vec<SkinBox>, CallError> {
        self.active()?;
        let Some(f) = self
            .exports
            .build_skin_mesh
            .filter(|_| self.permissions.contains(&Permission::PlayerSkinMesh))
        else {
            return Ok(Vec::new());
        };
        if skin.pixels.len() != Skin::BYTES {
            return Ok(Vec::new());
        }
        let realloc = self.store.data().realloc;
        let memory = self.exports.memory;
        let slim = i32::from(skin.slim);
        let fuel = self.fuel.skin_mesh;
        self.store.data_mut().skin_boxes.clear();
        self.run(Phase::SkinMesh, fuel, |store| {
            let realloc = realloc.ok_or_else(|| {
                wasmi::Error::host(AbiError(
                    "the mod does not export `cabi_realloc`".to_owned(),
                ))
            })?;
            let len = Skin::BYTES as i32;
            let ptr = realloc.call(&mut *store, (0, 0, 1, len))?;
            memory
                .write(&mut *store, ptr as u32 as usize, &skin.pixels)
                .map_err(|_| {
                    wasmi::Error::host(AbiError(format!(
                        "cabi_realloc returned {ptr}, which has no room for the skin"
                    )))
                })?;
            f.call(&mut *store, (slim, ptr, len))
        })?;
        Ok(std::mem::take(&mut self.store.data_mut().skin_boxes))
    }

    /// Whether [`update_camera`](Mod::update_camera) runs for this mod: it declares `camera` and exports
    /// `update-camera`.
    pub fn controls_camera(&self) -> bool {
        self.permissions.contains(&Permission::Camera) && self.exports.update_camera.is_some()
    }

    /// Runs `update-camera` once per rendered frame while active.
    pub fn update_camera(&mut self, dt: f32) -> Result<(), CallError> {
        self.active()?;
        let Some(f) = self
            .exports
            .update_camera
            .filter(|_| self.permissions.contains(&Permission::Camera))
        else {
            return Ok(());
        };
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.25)
        } else {
            0.0
        };
        let fuel = self.fuel.camera;
        self.run(Phase::Camera, fuel, |store| f.call(store, dt))
    }

    fn active(&self) -> Result<(), CallError> {
        match &self.status {
            Status::Active => Ok(()),
            Status::Loaded => Err(CallError::NotInitialized),
            Status::Stopped(s) => Err(CallError::Stopped(s.clone())),
        }
    }

    fn run<R>(
        &mut self,
        phase: Phase,
        fuel: u64,
        f: impl FnOnce(&mut Store<State<H>>) -> Result<R, wasmi::Error>,
    ) -> Result<R, CallError> {
        if let Err(e) = self.store.set_fuel(fuel) {
            return Err(self.stop(phase, StopReason::Trap(e.to_string())));
        }
        self.store.data_mut().phase = Some(phase);
        let result = f(&mut self.store);
        self.store.data_mut().phase = None;
        self.last_fuel = fuel.saturating_sub(self.store.get_fuel().unwrap_or(0));
        result.map_err(|e| self.stop(phase, classify(&e)))
    }

    fn stop(&mut self, phase: Phase, reason: StopReason) -> CallError {
        let stopped = Stopped { phase, reason };
        self.status = Status::Stopped(stopped.clone());
        CallError::Stopped(stopped)
    }
}

impl<H> Mod<H> {
    /// The launcher's host for this mod.
    pub fn host(&self) -> &H {
        &self.store.data().host
    }

    /// The launcher's host for this mod, to change its state between calls.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.store.data_mut().host
    }

    /// The permissions the mod declared, sorted.
    pub fn permissions(&self) -> &[Permission] {
        &self.permissions
    }

    /// The key binds the mod added in `init`.
    pub fn binds(&self) -> &[Bind] {
        &self.store.data().binds
    }

    /// Why the mod stopped, or `None` while it can run.
    pub fn stopped(&self) -> Option<&Stopped> {
        match &self.status {
            Status::Stopped(s) => Some(s),
            _ => None,
        }
    }

    /// True after a successful `init` and before any stop.
    pub fn is_active(&self) -> bool {
        self.status == Status::Active
    }

    /// Fuel the last call used. Useful to show which mod is slow.
    pub fn last_fuel_used(&self) -> u64 {
        self.last_fuel
    }
}

/// Fuel for each export, copied from [`Limits`].
#[derive(Debug, Clone, Copy)]
struct Fuel {
    init: u64,
    tick: u64,
    render: u64,
    event: u64,
    skin_mesh: u64,
    camera: u64,
}

/// `init` returns a pointer to a `result<_, string>`: case byte at 0, string pointer at 4, length at 8.
fn read_init_result<H>(
    store: &Store<State<H>>,
    memory: Memory,
    ptr: i32,
) -> Result<Result<(), String>, wasmi::Error> {
    let abi_err = |m: String| wasmi::Error::host(AbiError(m));
    let at = ptr as u32 as usize;
    if !at.is_multiple_of(4) {
        return Err(abi_err(format!(
            "init returned the pointer {at}, which is not aligned to 4"
        )));
    }
    let mut head = [0u8; 12];
    memory.read(store, at, &mut head).map_err(|_| {
        abi_err(format!(
            "init returned the pointer {at}, outside its memory"
        ))
    })?;
    let [case, _, _, _, p0, p1, p2, p3, l0, l1, l2, l3] = head;
    match case {
        0 => Ok(Ok(())),
        1 => {
            let p = u32::from_le_bytes([p0, p1, p2, p3]) as usize;
            let l = u32::from_le_bytes([l0, l1, l2, l3]) as usize;
            // Check the range before allocating, so a bad length cannot make the launcher allocate 4 GiB.
            if p.checked_add(l)
                .is_none_or(|end| end > memory.data_size(store))
            {
                return Err(abi_err(
                    "init returned an error text outside its memory".to_owned(),
                ));
            }
            let mut text = vec![0; l];
            memory.read(store, p, &mut text).map_err(|_| {
                abi_err("init returned an error text outside its memory".to_owned())
            })?;
            let text = String::from_utf8(text)
                .map_err(|_| abi_err("init returned an error text that is not UTF-8".to_owned()))?;
            Ok(Err(link::cut(&text, 256).to_owned()))
        }
        other => Err(abi_err(format!(
            "init returned the result case {other}; only 0 (ok) and 1 (err) exist"
        ))),
    }
}

/// `on-event` takes the case, then the payload flattened into two `i32` (canonical ABI).
fn lower_event(event: Event) -> (i32, i32, i32) {
    let button = |b| match b {
        crate::Button::Key(k) => (0, i32::from(k)),
        crate::Button::Mouse(m) => (1, i32::from(m)),
    };
    match event {
        Event::BindPressed(id) => (0, id as i32, 0),
        Event::BindReleased(id) => (1, id as i32, 0),
        Event::ButtonPressed(b) => {
            let (c, p) = button(b);
            (2, c, p)
        }
        Event::ButtonReleased(b) => {
            let (c, p) = button(b);
            (3, c, p)
        }
        Event::AreaResized(s) => (4, s.width as i32, s.height as i32),
        Event::WorldJoined => (5, 0, 0),
        Event::WorldLeft => (6, 0, 0),
    }
}

fn classify(e: &wasmi::Error) -> StopReason {
    if let Some(AbiError(m)) = e.downcast_ref::<AbiError>() {
        return StopReason::Abi(m.clone());
    }
    match e.as_trap_code() {
        Some(TrapCode::OutOfFuel) => StopReason::OutOfFuel,
        Some(TrapCode::StackOverflow) => StopReason::StackOverflow,
        Some(TrapCode::GrowthOperationLimited | TrapCode::OutOfSystemMemory) => {
            StopReason::MemoryLimit
        }
        _ => StopReason::Trap(e.to_string()),
    }
}
