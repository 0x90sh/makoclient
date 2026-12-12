// SPDX-License-Identifier: MIT OR Apache-2.0

//! The host functions: they lift the mod's arguments (canonical ABI), apply the rules of the standard, call the
//! launcher's [`Host`], and lower the answer back into the mod's memory.

use std::fmt;

use wasmi::{Caller, Error, Linker, Memory, StoreLimits, TypedFunc};

use crate::abi::module_name;
use crate::error::Phase;
use crate::host::Host;
use crate::types::{
    ArmorSlot, Bind, BindError, BodyPart, Button, CameraOverride, ColumnSample, ConfigError,
    HudImage, Permission, Size, Skin, SkinBox, Vec3,
};

/// What the store keeps for one mod.
pub(crate) struct State<H> {
    pub host: H,
    pub limits: StoreLimits,
    /// The export that runs now; `None` between calls.
    pub phase: Option<Phase>,
    /// The area at the start of this `render`, updated by `request-size`.
    pub area: Size,
    pub draws: u32,
    pub draw_cap: u32,
    pub binds: Vec<Bind>,
    /// The mod's `memory` and `cabi_realloc`, set once after instantiation. Host functions read these instead of
    /// `Caller::get_export`, which reads a bad instance pointer on Windows (issue #37).
    pub memory: Option<Memory>,
    pub realloc: Option<TypedFunc<(i32, i32, i32, i32), i32>>,
    /// Boxes added during the running `build-skin-mesh`.
    pub skin_boxes: Vec<SkinBox>,
    pub skin_box_cap: u32,
    pub rgba_draws: u32,
    pub rgba_draw_cap: u32,
    pub max_rgba_side: u32,
}

/// The mod broke the canonical ABI. It stops the mod with [`crate::StopReason::Abi`].
#[derive(Debug)]
pub(crate) struct AbiError(pub String);

impl fmt::Display for AbiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl wasmi::errors::HostError for AbiError {}

fn abi(message: impl Into<String>) -> Error {
    Error::host(AbiError(message.into()))
}

type Cx<'a, H> = Caller<'a, State<H>>;

// ---- limits from the WIT files

pub(crate) const MAX_TEXT_CHARS: usize = 256;
pub(crate) const MAX_BINDS: usize = 16;
pub(crate) const MAX_CONFIG_KEYS: usize = 256;
pub(crate) const MAX_CONFIG_VALUE: usize = 4096;
pub(crate) const MAX_CONFIG_TOTAL: usize = 64 * 1024;
const ITEM_SIZE: i64 = 16;
const MAX_WAYPOINTS: usize = 256;
const MAX_RADAR_ENTITIES: usize = 256;
const MAX_SAMPLE_GRID_SIDE: u32 = 64;

/// The first `max` characters of `s`.
pub(crate) fn cut(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => s.get(..i).unwrap_or(s),
        None => s,
    }
}

pub(crate) fn valid_config_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.'))
}

fn valid_bind_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

// ---- memory access

fn memory<H>(c: &Cx<'_, H>) -> Result<Memory, Error> {
    c.data()
        .memory
        .ok_or_else(|| abi("the mod does not export `memory`"))
}

fn offset(ptr: i32) -> usize {
    // Pointers are unsigned 32-bit offsets.
    ptr as u32 as usize
}

fn read_bytes<H>(c: &Cx<'_, H>, ptr: i32, len: i32) -> Result<Vec<u8>, Error> {
    let mem = memory(c)?;
    let len = offset(len);
    let start = offset(ptr);
    if start
        .checked_add(len)
        .is_none_or(|end| end > mem.data_size(c))
    {
        return Err(abi(format!(
            "it passed {len} bytes at {start}, outside its memory"
        )));
    }
    let mut buf = vec![0; len];
    mem.read(c, start, &mut buf)
        .map_err(|e| abi(format!("reading its memory failed: {e}")))?;
    Ok(buf)
}

fn read_string<H>(c: &Cx<'_, H>, ptr: i32, len: i32) -> Result<String, Error> {
    String::from_utf8(read_bytes(c, ptr, len)?)
        .map_err(|_| abi("it passed text that is not valid UTF-8"))
}

/// Writes `bytes` at `ptr`, which must be aligned to `align` (canonical ABI).
fn write_at<H>(c: &mut Cx<'_, H>, ptr: u32, align: u32, bytes: &[u8]) -> Result<(), Error> {
    if align > 1 && !ptr.is_multiple_of(align) {
        return Err(abi(format!(
            "it passed the result pointer {ptr}, which is not aligned to {align}"
        )));
    }
    let mem = memory(c)?;
    let start = ptr as usize;
    if start
        .checked_add(bytes.len())
        .is_none_or(|end| end > mem.data_size(&*c))
    {
        return Err(abi(format!(
            "it passed the result pointer {ptr}, outside its memory"
        )));
    }
    mem.write(&mut *c, start, bytes)
        .map_err(|e| abi(format!("writing its memory failed: {e}")))
}

fn ret_ptr(ptr: i32) -> u32 {
    ptr as u32
}

/// Allocates `size` bytes in the mod with its `cabi_realloc`, as the canonical ABI does for returned strings and
/// lists.
fn alloc<H>(c: &mut Cx<'_, H>, align: u32, size: usize) -> Result<u32, Error> {
    let size = u32::try_from(size).map_err(|_| abi("a result is larger than 4 GiB"))?;
    let realloc = c
        .data()
        .realloc
        .ok_or_else(|| abi("the mod does not export `cabi_realloc`"))?;
    let ptr = realloc.call(&mut *c, (0, 0, align as i32, size as i32))? as u32;
    if align > 1 && !ptr.is_multiple_of(align) {
        return Err(abi(format!(
            "its cabi_realloc returned {ptr}, which is not aligned to {align}"
        )));
    }
    let mem = memory(c)?;
    if (ptr as usize)
        .checked_add(size as usize)
        .is_none_or(|end| end > mem.data_size(&*c))
    {
        return Err(abi(format!(
            "its cabi_realloc returned {ptr}, outside its memory"
        )));
    }
    Ok(ptr)
}

/// Copies a string into the mod; returns `(ptr, len)`.
fn store_string<H>(c: &mut Cx<'_, H>, s: &str) -> Result<(u32, u32), Error> {
    let ptr = alloc(c, 1, s.len())?;
    write_at(c, ptr, 1, s.as_bytes())?;
    Ok((ptr, s.len() as u32))
}

/// A small little-endian buffer for one lowered value.
struct Buf(Vec<u8>);

impl Buf {
    fn new(size: usize) -> Self {
        Buf(vec![0; size])
    }
    fn put(&mut self, at: usize, bytes: &[u8]) {
        if let Some(dst) = self.0.get_mut(at..at + bytes.len()) {
            dst.copy_from_slice(bytes);
        }
    }
    fn u8(&mut self, at: usize, v: u8) {
        self.put(at, &[v]);
    }
    fn i32(&mut self, at: usize, v: i32) {
        self.put(at, &v.to_le_bytes());
    }
    fn u32(&mut self, at: usize, v: u32) {
        self.put(at, &v.to_le_bytes());
    }
    fn f32(&mut self, at: usize, v: f32) {
        self.put(at, &v.to_le_bytes());
    }
    fn f64(&mut self, at: usize, v: f64) {
        self.put(at, &v.to_le_bytes());
    }
}

fn lift_button(case: i32, payload: i32) -> Result<Button, Error> {
    match case {
        // Narrow integers are lifted by wrapping, as the canonical ABI does.
        0 => Ok(Button::Key(payload as u16)),
        1 => Ok(Button::Mouse(payload as u8)),
        _ => Err(abi(format!(
            "it passed the button case {case}; only 0 (key) and 1 (mouse) exist"
        ))),
    }
}

fn in_phase<H>(c: &Cx<'_, H>, phase: Phase) -> bool {
    c.data().phase == Some(phase)
}

/// Counts one draw call; false when it must be dropped (not in `render`, or over the frame's budget).
fn take_draw<H>(c: &mut Cx<'_, H>) -> bool {
    let s = c.data_mut();
    if s.phase != Some(Phase::Render) || s.draws >= s.draw_cap {
        return false;
    }
    s.draws += 1;
    true
}

pub(crate) fn clip_rect(
    area: Size,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) -> Option<(i32, i32, u32, u32)> {
    let x0 = i64::from(x).max(0);
    let y0 = i64::from(y).max(0);
    let x1 = (i64::from(x) + i64::from(w)).min(i64::from(area.width));
    let y1 = (i64::from(y) + i64::from(h)).min(i64::from(area.height));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((
        i32::try_from(x0).ok()?,
        i32::try_from(y0).ok()?,
        u32::try_from(x1 - x0).ok()?,
        u32::try_from(y1 - y0).ok()?,
    ))
}

/// Is a box at `(x, y)` of `w` x `h` at least partly inside the area?
fn visible(area: Size, x: i32, y: i32, w: i64, h: i64) -> bool {
    let (x, y) = (i64::from(x), i64::from(y));
    x < i64::from(area.width) && y < i64::from(area.height) && x + w > 0 && y + h > 0
}

// ---- hud

fn hud_area<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let size = c.data_mut().host.area();
    let mut b = Buf::new(8);
    b.u32(0, size.width);
    b.u32(4, size.height);
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn hud_request_size<H: Host>(mut c: Cx<'_, H>, width: i32, height: i32) -> Result<(), Error> {
    let s = c.data_mut();
    s.host.request_size(Size {
        width: width as u32,
        height: height as u32,
    });
    if s.phase == Some(Phase::Render) {
        s.area = s.host.area();
    }
    Ok(())
}

fn hud_fill_rect<H: Host>(
    mut c: Cx<'_, H>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: i32,
) -> Result<(), Error> {
    if !take_draw(&mut c) {
        return Ok(());
    }
    let s = c.data_mut();
    if let Some((x, y, w, h)) = clip_rect(s.area, x, y, w as u32, h as u32) {
        s.host.fill_rect(x, y, w, h, color as u32);
    }
    Ok(())
}

fn hud_draw_text<H: Host>(
    mut c: Cx<'_, H>,
    ptr: i32,
    len: i32,
    x: i32,
    y: i32,
    color: i32,
    shadow: i32,
) -> Result<(), Error> {
    let text = read_string(&c, ptr, len)?;
    if !take_draw(&mut c) {
        return Ok(());
    }
    let text = cut(&text, MAX_TEXT_CHARS);
    let s = c.data_mut();
    let line = i64::from(s.host.line_height());
    // The width matters only when the text starts left of the area.
    let width = if x < 0 {
        i64::from(s.host.text_width(text))
    } else {
        1
    };
    if !text.is_empty() && visible(s.area, x, y, width, line) {
        s.host.draw_text(text, x, y, color as u32, shadow != 0);
    }
    Ok(())
}

fn hud_text_width<H: Host>(mut c: Cx<'_, H>, ptr: i32, len: i32) -> Result<i32, Error> {
    let text = read_string(&c, ptr, len)?;
    Ok(c.data_mut().host.text_width(cut(&text, MAX_TEXT_CHARS)) as i32)
}

fn hud_line_height<H: Host>(mut c: Cx<'_, H>) -> Result<i32, Error> {
    Ok(c.data_mut().host.line_height() as i32)
}

fn hud_draw_item<H: Host>(
    mut c: Cx<'_, H>,
    ptr: i32,
    len: i32,
    x: i32,
    y: i32,
) -> Result<(), Error> {
    let item = read_string(&c, ptr, len)?;
    if !take_draw(&mut c) {
        return Ok(());
    }
    let s = c.data_mut();
    if visible(s.area, x, y, ITEM_SIZE, ITEM_SIZE) {
        s.host.draw_item(&item, x, y);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn hud_draw_rgba<H: Host>(
    mut c: Cx<'_, H>,
    x: i32,
    y: i32,
    dst_w: i32,
    dst_h: i32,
    tex_w: i32,
    tex_h: i32,
    radius: i32,
    ptr: i32,
    len: i32,
) -> Result<(), Error> {
    let Ok(tex_w) = u32::try_from(tex_w) else {
        return Ok(());
    };
    let Ok(tex_h) = u32::try_from(tex_h) else {
        return Ok(());
    };
    let Ok(dst_w) = u32::try_from(dst_w) else {
        return Ok(());
    };
    let Ok(dst_h) = u32::try_from(dst_h) else {
        return Ok(());
    };
    let max_side = c.data().max_rgba_side;
    if dst_w == 0 || dst_h == 0 || tex_w == 0 || tex_h == 0 || tex_w > max_side || tex_h > max_side
    {
        return Ok(());
    }
    let expected = usize::try_from(tex_w)
        .ok()
        .and_then(|w| w.checked_mul(usize::try_from(tex_h).ok()?))
        .and_then(|px| px.checked_mul(4));
    if expected != usize::try_from(len).ok() {
        return Err(abi(
            "draw-rgba pixel buffer length does not match tex_w * tex_h * 4",
        ));
    }
    let rgba = read_bytes(&c, ptr, len)?;
    if !take_draw(&mut c) {
        return Ok(());
    }
    let s = c.data_mut();
    if s.rgba_draws >= s.rgba_draw_cap || !visible(s.area, x, y, i64::from(dst_w), i64::from(dst_h))
    {
        return Ok(());
    }
    s.rgba_draws += 1;
    s.host.draw_rgba(HudImage {
        x,
        y,
        dst_width: dst_w,
        dst_height: dst_h,
        tex_width: tex_w,
        tex_height: tex_h,
        radius: radius.max(0) as u32,
        rgba,
    });
    Ok(())
}

// ---- input

fn input_is_down<H: Host>(mut c: Cx<'_, H>, case: i32, payload: i32) -> Result<i32, Error> {
    let button = lift_button(case, payload)?;
    let host = &mut c.data_mut().host;
    Ok(i32::from(
        !host.text_field_focused() && host.is_down(button),
    ))
}

#[allow(clippy::too_many_arguments)] // The canonical ABI flattens the arguments.
fn input_register_bind<H: Host>(
    mut c: Cx<'_, H>,
    name_ptr: i32,
    name_len: i32,
    label_ptr: i32,
    label_len: i32,
    has_default: i32,
    case: i32,
    payload: i32,
    ret: i32,
) -> Result<(), Error> {
    let name = read_string(&c, name_ptr, name_len)?;
    let label = read_string(&c, label_ptr, label_len)?;
    let default_button = match has_default {
        0 => None,
        1 => Some(lift_button(case, payload)?),
        _ => {
            return Err(abi(format!(
                "it passed the option case {has_default}; only 0 and 1 exist"
            )));
        }
    };
    let in_init = in_phase(&c, Phase::Init);
    let s = c.data_mut();
    let label_chars = label.chars().count();
    let result = if !in_init {
        Err(BindError::NotInInit)
    } else if !valid_bind_name(&name) {
        Err(BindError::InvalidName)
    } else if label_chars == 0 || label_chars > 64 {
        Err(BindError::InvalidLabel)
    } else if s.binds.iter().any(|b| b.name == name) {
        Err(BindError::Duplicate)
    } else if s.binds.len() >= MAX_BINDS {
        Err(BindError::TooMany)
    } else {
        let bind = Bind {
            id: s.binds.len() as u32,
            name,
            label,
            default_button,
        };
        s.host.bind_registered(&bind);
        let id = bind.id;
        s.binds.push(bind);
        Ok(id)
    };
    // result<u32, bind-error>: case byte at 0, payload at 4.
    let mut b = Buf::new(8);
    match result {
        Ok(id) => b.u32(4, id),
        Err(e) => {
            b.u8(0, 1);
            b.u8(
                4,
                match e {
                    BindError::InvalidName => 0,
                    BindError::InvalidLabel => 1,
                    BindError::Duplicate => 2,
                    BindError::TooMany => 3,
                    BindError::NotInInit => 4,
                },
            );
        }
    }
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

// ---- player-state

fn ps_fps<H: Host>(mut c: Cx<'_, H>) -> Result<i32, Error> {
    Ok(c.data_mut().host.fps() as i32)
}

fn ps_cps<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let clicks = c.data_mut().host.cps();
    let mut b = Buf::new(8);
    b.u32(0, clicks.left);
    b.u32(4, clicks.right);
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

/// Lowers a list: allocates `elem_size * n` bytes aligned to `align`, fills it with `fill`, writes `(ptr, len)`
/// at `ret`.
fn store_list_aligned<H, T>(
    c: &mut Cx<'_, H>,
    ret: i32,
    items: &[T],
    elem_size: usize,
    align: u32,
    mut fill: impl FnMut(&mut Cx<'_, H>, &T, &mut Buf, usize) -> Result<(), Error>,
) -> Result<(), Error> {
    let total = items
        .len()
        .checked_mul(elem_size)
        .ok_or_else(|| abi("a list is too long"))?;
    let ptr = alloc(c, align, total)?;
    let mut buf = Buf::new(total);
    for (i, item) in items.iter().enumerate() {
        fill(c, item, &mut buf, i * elem_size)?;
    }
    write_at(c, ptr, align, &buf.0)?;
    let mut b = Buf::new(8);
    b.u32(0, ptr);
    b.u32(4, items.len() as u32);
    write_at(c, ret_ptr(ret), 4, &b.0)
}

/// Lowers a list with 4-byte alignment.
fn store_list<H, T>(
    c: &mut Cx<'_, H>,
    ret: i32,
    items: &[T],
    elem_size: usize,
    fill: impl FnMut(&mut Cx<'_, H>, &T, &mut Buf, usize) -> Result<(), Error>,
) -> Result<(), Error> {
    store_list_aligned(c, ret, items, elem_size, 4, fill)
}

fn ps_armor<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let armor = c.data_mut().host.armor();
    // armor-piece: slot u8 @0, item string @4, durability option @12 (case @12, left @16, max @20); 24 bytes.
    store_list(&mut c, ret, &armor, 24, |c, piece, b, at| {
        b.u8(
            at,
            match piece.slot {
                ArmorSlot::Head => 0,
                ArmorSlot::Chest => 1,
                ArmorSlot::Legs => 2,
                ArmorSlot::Feet => 3,
            },
        );
        let (p, l) = store_string(c, &piece.item)?;
        b.u32(at + 4, p);
        b.u32(at + 8, l);
        if let Some(d) = piece.durability {
            b.u8(at + 12, 1);
            b.u32(at + 16, d.left);
            b.u32(at + 20, d.max);
        }
        Ok(())
    })
}

fn ps_effects<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let effects = c.data_mut().host.effects();
    // effect: id string @0, level u8 @8, ticks-left option @12 (case @12, value @16); 20 bytes.
    store_list(&mut c, ret, &effects, 20, |c, effect, b, at| {
        let (p, l) = store_string(c, &effect.id)?;
        b.u32(at, p);
        b.u32(at + 4, l);
        b.u8(at + 8, effect.level);
        if let Some(t) = effect.ticks_left {
            b.u8(at + 12, 1);
            b.u32(at + 16, t);
        }
        Ok(())
    })
}

fn ps_position<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let pos = c.data_mut().host.position();
    // option<vec3>: case @0, x @8, y @16, z @24; aligned to 8.
    let mut b = Buf::new(32);
    if let Some(Vec3 { x, y, z }) = pos {
        b.u8(0, 1);
        b.f64(8, x);
        b.f64(16, y);
        b.f64(24, z);
    }
    write_at(&mut c, ret_ptr(ret), 8, &b.0)
}

fn ps_facing<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let facing = c.data_mut().host.facing();
    // option<rotation>: case @0, yaw @4, pitch @8.
    let mut b = Buf::new(12);
    if let Some(r) = facing {
        b.u8(0, 1);
        b.f32(4, r.yaw);
        b.f32(8, r.pitch);
    }
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn ps_health<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let health = c.data_mut().host.health();
    // option<health>: case @0, current @4, max @8, absorption @12.
    let mut b = Buf::new(16);
    if let Some(h) = health {
        b.u8(0, 1);
        b.f32(4, h.current);
        b.f32(8, h.max);
        b.f32(12, h.absorption);
    }
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn ps_food<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let food = c.data_mut().host.food();
    // option<food>: case @0, level @4, saturation @8.
    let mut b = Buf::new(12);
    if let Some(f) = food {
        b.u8(0, 1);
        b.u32(4, f.level);
        b.f32(8, f.saturation);
    }
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn ps_experience<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let experience = c.data_mut().host.experience();
    // option<experience>: case @0, level @4, progress @8.
    let mut b = Buf::new(12);
    if let Some(e) = experience {
        b.u8(0, 1);
        b.u32(4, e.level);
        b.f32(8, e.progress);
    }
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn ps_held_item<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let held = c.data_mut().host.held_item();
    // option<item-stack>: case @0, item string @4, count @12, durability option @16 (case @16, left @20,
    // max @24); 28 bytes.
    let mut b = Buf::new(28);
    if let Some(stack) = held {
        let (p, l) = store_string(&mut c, &stack.item)?;
        b.u8(0, 1);
        b.u32(4, p);
        b.u32(8, l);
        b.u32(12, stack.count);
        if let Some(d) = stack.durability {
            b.u8(16, 1);
            b.u32(20, d.left);
            b.u32(24, d.max);
        }
    }
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn ps_item_count<H: Host>(mut c: Cx<'_, H>, ptr: i32, len: i32) -> Result<i32, Error> {
    let item = read_string(&c, ptr, len)?;
    if item.is_empty() || item.chars().count() > MAX_TEXT_CHARS {
        return Ok(0);
    }
    Ok(c.data_mut().host.item_count(&item) as i32)
}

// ---- config

fn config_get<H: Host>(mut c: Cx<'_, H>, ptr: i32, len: i32, ret: i32) -> Result<(), Error> {
    let key = read_string(&c, ptr, len)?;
    let value = if valid_config_key(&key) {
        c.data_mut().host.config_get(&key)
    } else {
        None
    };
    // option<string>: case @0, ptr @4, len @8.
    let mut b = Buf::new(12);
    if let Some(v) = value {
        let (p, l) = store_string(&mut c, &v)?;
        b.u8(0, 1);
        b.u32(4, p);
        b.u32(8, l);
    }
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

/// Checks a `set` against the limits of `wit/config.wit`.
pub(crate) fn check_config_set(
    host: &mut impl Host,
    key: &str,
    value: &str,
) -> Result<(), ConfigError> {
    if !valid_config_key(key) {
        return Err(ConfigError::InvalidKey);
    }
    if value.len() > MAX_CONFIG_VALUE {
        return Err(ConfigError::TooLarge);
    }
    let mut count = 1;
    let mut total = key.len() + value.len();
    for k in sorted_keys(host) {
        if k == key {
            continue;
        }
        count += 1;
        total += k.len() + host.config_get(&k).map_or(0, |v| v.len());
    }
    if count > MAX_CONFIG_KEYS || total > MAX_CONFIG_TOTAL {
        return Err(ConfigError::Full);
    }
    Ok(())
}

/// The host's keys, valid ones only, sorted, without duplicates.
pub(crate) fn sorted_keys(host: &mut impl Host) -> Vec<String> {
    let mut keys: Vec<String> = host
        .config_keys()
        .into_iter()
        .filter(|k| valid_config_key(k))
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

fn config_set<H: Host>(
    mut c: Cx<'_, H>,
    kp: i32,
    kl: i32,
    vp: i32,
    vl: i32,
    ret: i32,
) -> Result<(), Error> {
    let key = read_string(&c, kp, kl)?;
    let value = read_string(&c, vp, vl)?;
    let host = &mut c.data_mut().host;
    let result = check_config_set(host, &key, &value);
    if result.is_ok() {
        host.config_set(&key, &value);
    }
    // result<_, config-error>: case @0, error @1.
    let mut b = Buf::new(2);
    if let Err(e) = result {
        b.u8(0, 1);
        b.u8(
            1,
            match e {
                ConfigError::InvalidKey => 0,
                ConfigError::TooLarge => 1,
                ConfigError::Full => 2,
            },
        );
    }
    write_at(&mut c, ret_ptr(ret), 1, &b.0)
}

fn config_remove<H: Host>(mut c: Cx<'_, H>, ptr: i32, len: i32) -> Result<(), Error> {
    let key = read_string(&c, ptr, len)?;
    if valid_config_key(&key) {
        c.data_mut().host.config_remove(&key);
    }
    Ok(())
}

fn config_keys<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let keys = sorted_keys(&mut c.data_mut().host);
    store_list(&mut c, ret, &keys, 8, |c, key, b, at| {
        let (p, l) = store_string(c, key)?;
        b.u32(at, p);
        b.u32(at + 4, l);
        Ok(())
    })
}

// ---- skin-mesh

/// Largest box side and farthest corner from the part's origin, in sixteenths of a skin pixel: 64 pixels.
pub(crate) const SKIN_LIMIT: i64 = 64 * 16;

/// Checks one `add-box` and turns it into a [`SkinBox`]; `None` for a box the host ignores.
#[allow(clippy::too_many_arguments)]
pub(crate) fn skin_box(
    part: i32,
    x: i32,
    y: i32,
    z: i32,
    width: i32,
    height: i32,
    depth: i32,
    u: i32,
    v: i32,
) -> Option<SkinBox> {
    let part = *BodyPart::ALL.get(usize::try_from(part).ok()?)?;
    let size = |s: i32| {
        let s = s as u32;
        (1..=SKIN_LIMIT as u32).contains(&s).then_some(s)
    };
    let (width, height, depth) = (size(width)?, size(height)?, size(depth)?);
    let inside = |at: i32, len: u32| {
        let at = i64::from(at);
        at >= -SKIN_LIMIT && at + i64::from(len) <= SKIN_LIMIT
    };
    if !(inside(x, width) && inside(y, height) && inside(z, depth)) {
        return None;
    }
    let pixel = |p: i32| {
        let p = p as u32;
        (p < Skin::SIZE as u32).then_some(p)
    };
    Some(SkinBox {
        part,
        x,
        y,
        z,
        width,
        height,
        depth,
        u: pixel(u)?,
        v: pixel(v)?,
    })
}

#[allow(clippy::too_many_arguments)]
fn skin_add_box<H: Host>(
    mut c: Cx<'_, H>,
    part: i32,
    x: i32,
    y: i32,
    z: i32,
    width: i32,
    height: i32,
    depth: i32,
    u: i32,
    v: i32,
) -> Result<(), Error> {
    if !in_phase(&c, Phase::SkinMesh) {
        return Ok(());
    }
    let s = c.data_mut();
    if s.skin_boxes.len() >= s.skin_box_cap as usize {
        return Ok(());
    }
    if let Some(b) = skin_box(part, x, y, z, width, height, depth, u, v) {
        s.skin_boxes.push(b);
    }
    Ok(())
}

// ---- world-map

fn wm_chunk_revision<H: Host>(mut c: Cx<'_, H>, cx: i32, cz: i32) -> Result<i32, Error> {
    Ok(c.data_mut().host.chunk_revision(cx, cz) as i32)
}

#[allow(clippy::too_many_arguments)]
fn wm_sample_columns<H: Host>(
    mut c: Cx<'_, H>,
    origin_x: i32,
    origin_z: i32,
    width: i32,
    height: i32,
    cave_y: i32,
    dst_ptr: i32,
    dst_len: i32,
) -> Result<i32, Error> {
    let Ok(width) = u32::try_from(width) else {
        return Ok(0);
    };
    let Ok(height) = u32::try_from(height) else {
        return Ok(0);
    };
    if width == 0 || height == 0 || width > MAX_SAMPLE_GRID_SIDE || height > MAX_SAMPLE_GRID_SIDE {
        return Ok(0);
    }
    let count = width as usize * height as usize;
    let expected = count * ColumnSample::BYTES;
    if usize::try_from(dst_len).ok() != Some(expected) {
        return Err(abi(
            "sample-columns buffer length does not match width * height * 8",
        ));
    }
    let cave_y = (cave_y >= 0).then_some(cave_y);
    let mut samples = vec![ColumnSample::default(); count];
    let ok =
        c.data_mut()
            .host
            .sample_columns(origin_x, origin_z, width, height, cave_y, &mut samples);
    if !ok {
        return Ok(0);
    }
    let mut bytes = vec![0u8; expected];
    let (chunks, _) = bytes.as_chunks_mut::<{ ColumnSample::BYTES }>();
    for (sample, chunk) in samples.iter().zip(chunks) {
        *chunk = sample.to_le_bytes();
    }
    write_at(&mut c, ret_ptr(dst_ptr), 1, &bytes)?;
    Ok(1)
}

fn wm_world_info<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let info = c.data_mut().host.world_info();
    let (p, l) = store_string(&mut c, cut(&info.biome_name, MAX_TEXT_CHARS))?;
    // world-info: dimension @0, time_of_day @4, under_roof @8, biome @9, biome_name (ptr @12, len @16); 20 bytes.
    let mut b = Buf::new(20);
    b.i32(0, info.dimension);
    b.u32(4, info.time_of_day);
    b.u8(8, u8::from(info.under_roof));
    b.u8(9, info.biome);
    b.u32(12, p);
    b.u32(16, l);
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn wm_waypoints<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let mut waypoints = c.data_mut().host.waypoints();
    waypoints.truncate(MAX_WAYPOINTS);
    // waypoint: name (ptr @0, len @4), x @8, y @12, z @16, color @20, enabled @24; 28 bytes.
    store_list(&mut c, ret, &waypoints, 28, |c, wp, b, at| {
        let (p, l) = store_string(c, cut(&wp.name, MAX_TEXT_CHARS))?;
        b.u32(at, p);
        b.u32(at + 4, l);
        b.i32(at + 8, wp.x);
        b.i32(at + 12, wp.y);
        b.i32(at + 16, wp.z);
        b.u32(at + 20, wp.color);
        b.u8(at + 24, u8::from(wp.enabled));
        Ok(())
    })
}

// ---- world-entities

fn we_nearby<H: Host>(mut c: Cx<'_, H>, max_distance: f32, ret: i32) -> Result<(), Error> {
    let dist = if max_distance.is_finite() {
        max_distance.clamp(1.0, 128.0)
    } else {
        0.0
    };
    let mut entities = if dist > 0.0 {
        c.data_mut().host.nearby_entities(dist)
    } else {
        Vec::new()
    };
    entities.truncate(MAX_RADAR_ENTITIES);
    // radar-entity: x @0 (f64), y @8, z @16, id @24, yaw @28, name (ptr @32, len @36), kind @40, invisible @41; 48 bytes.
    store_list_aligned(&mut c, ret, &entities, 48, 8, |c, e, b, at| {
        b.f64(at, e.x);
        b.f64(at + 8, e.y);
        b.f64(at + 16, e.z);
        b.i32(at + 24, e.id);
        b.f32(at + 28, e.yaw);
        let (p, l) = store_string(c, cut(&e.name, MAX_TEXT_CHARS))?;
        b.u32(at + 32, p);
        b.u32(at + 36, l);
        b.u8(at + 40, e.kind as u8);
        b.u8(at + 41, u8::from(e.invisible));
        Ok(())
    })
}

// ---- camera

fn cam_mouse_delta<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let (dx, dy) = c.data_mut().host.camera_mouse_delta();
    let mut b = Buf::new(8);
    b.f32(0, dx);
    b.f32(4, dy);
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn cam_scroll_delta<H: Host>(mut c: Cx<'_, H>) -> Result<f32, Error> {
    Ok(c.data_mut().host.camera_scroll_delta())
}

fn cam_move_input<H: Host>(mut c: Cx<'_, H>, ret: i32) -> Result<(), Error> {
    let input = c.data_mut().host.camera_move_input();
    let mut b = Buf::new(16);
    b.f32(0, input.forward);
    b.f32(4, input.right);
    b.f32(8, input.up);
    b.u8(12, u8::from(input.sprint));
    write_at(&mut c, ret_ptr(ret), 4, &b.0)
}

fn cam_set_override<H: Host>(
    mut c: Cx<'_, H>,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    capture_input: i32,
) -> Result<(), Error> {
    if !(x.is_finite() && y.is_finite() && z.is_finite() && yaw.is_finite() && pitch.is_finite()) {
        return Ok(());
    }
    c.data_mut().host.camera_set_override(CameraOverride {
        x,
        y,
        z,
        yaw,
        pitch: pitch.clamp(-90.0, 90.0),
        capture_input: capture_input != 0,
    });
    Ok(())
}

fn cam_clear_override<H: Host>(mut c: Cx<'_, H>) -> Result<(), Error> {
    c.data_mut().host.camera_clear_override();
    Ok(())
}

/// Defines the functions of the declared permissions, and nothing else.
pub(crate) fn link<H: Host + 'static>(
    linker: &mut Linker<State<H>>,
    permissions: &[Permission],
) -> Result<(), wasmi::errors::LinkerError> {
    for &p in permissions {
        let m = module_name(p.interface());
        let m = m.as_str();
        match p {
            Permission::Hud => {
                linker.func_wrap(m, "area", hud_area::<H>)?;
                linker.func_wrap(m, "request-size", hud_request_size::<H>)?;
                linker.func_wrap(m, "fill-rect", hud_fill_rect::<H>)?;
                linker.func_wrap(m, "draw-text", hud_draw_text::<H>)?;
                linker.func_wrap(m, "text-width", hud_text_width::<H>)?;
                linker.func_wrap(m, "line-height", hud_line_height::<H>)?;
                linker.func_wrap(m, "draw-item", hud_draw_item::<H>)?;
                linker.func_wrap(m, "draw-rgba", hud_draw_rgba::<H>)?;
            }
            Permission::Input => {
                linker.func_wrap(m, "is-down", input_is_down::<H>)?;
                linker.func_wrap(m, "register-bind", input_register_bind::<H>)?;
            }
            Permission::PlayerState => {
                linker.func_wrap(m, "fps", ps_fps::<H>)?;
                linker.func_wrap(m, "cps", ps_cps::<H>)?;
                linker.func_wrap(m, "armor", ps_armor::<H>)?;
                linker.func_wrap(m, "effects", ps_effects::<H>)?;
                linker.func_wrap(m, "position", ps_position::<H>)?;
                linker.func_wrap(m, "facing", ps_facing::<H>)?;
                linker.func_wrap(m, "health", ps_health::<H>)?;
                linker.func_wrap(m, "food", ps_food::<H>)?;
                linker.func_wrap(m, "experience", ps_experience::<H>)?;
                linker.func_wrap(m, "held-item", ps_held_item::<H>)?;
                linker.func_wrap(m, "item-count", ps_item_count::<H>)?;
            }
            Permission::Config => {
                linker.func_wrap(m, "get", config_get::<H>)?;
                linker.func_wrap(m, "set", config_set::<H>)?;
                linker.func_wrap(m, "remove", config_remove::<H>)?;
                linker.func_wrap(m, "keys", config_keys::<H>)?;
            }
            Permission::PlayerSkinMesh => {
                linker.func_wrap(m, "add-box", skin_add_box::<H>)?;
            }
            Permission::WorldMap => {
                linker.func_wrap(m, "chunk-revision", wm_chunk_revision::<H>)?;
                linker.func_wrap(m, "sample-columns", wm_sample_columns::<H>)?;
                linker.func_wrap(m, "world-info", wm_world_info::<H>)?;
                linker.func_wrap(m, "waypoints", wm_waypoints::<H>)?;
            }
            Permission::WorldEntities => {
                linker.func_wrap(m, "nearby", we_nearby::<H>)?;
            }
            Permission::Camera => {
                linker.func_wrap(m, "mouse-delta", cam_mouse_delta::<H>)?;
                linker.func_wrap(m, "scroll-delta", cam_scroll_delta::<H>)?;
                linker.func_wrap(m, "move-input", cam_move_input::<H>)?;
                linker.func_wrap(m, "set-override", cam_set_override::<H>)?;
                linker.func_wrap(m, "clear-override", cam_clear_override::<H>)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_boxes_are_checked() {
        let ok = skin_box(0, 0, -128, -72, 16, 16, 8, 40, 8);
        assert_eq!(
            ok.map(|b| (b.part, b.width, b.u)),
            Some((BodyPart::Head, 16, 40))
        );
        assert_eq!(skin_box(6, 0, 0, 0, 16, 16, 16, 0, 0), None, "part");
        assert_eq!(skin_box(-1, 0, 0, 0, 16, 16, 16, 0, 0), None, "part");
        assert_eq!(skin_box(0, 0, 0, 0, 0, 16, 16, 0, 0), None, "empty");
        assert_eq!(
            skin_box(0, 0, 0, 0, -16, 16, 16, 0, 0),
            None,
            "negative size"
        );
        assert_eq!(skin_box(0, 1000, 0, 0, 100, 16, 16, 0, 0), None, "too far");
        assert_eq!(skin_box(0, 0, 0, 0, 16, 16, 16, 64, 0), None, "texel");
        assert_eq!(skin_box(0, 0, 0, 0, 16, 16, 16, 0, -1), None, "texel");
        assert!(skin_box(5, -1024, -1024, -1024, 1024, 1024, 1024, 63, 63).is_some());
        assert_eq!(skin_box(5, 0, 0, 0, 1025, 16, 16, 0, 0), None, "too big");
    }

    #[test]
    fn cuts_by_characters() {
        assert_eq!(cut("héllo", 2), "hé");
        assert_eq!(cut("hi", 256), "hi");
    }

    #[test]
    fn keys() {
        assert!(valid_config_key("text-color"));
        assert!(valid_config_key("a.b_c-1"));
        assert!(!valid_config_key("Text Color"));
        assert!(!valid_config_key(""));
        assert!(!valid_config_key(&"a".repeat(65)));
    }

    #[test]
    fn clipping() {
        let area = Size {
            width: 80,
            height: 10,
        };
        assert_eq!(clip_rect(area, -5, 2, 10, 20), Some((0, 2, 5, 8)));
        assert_eq!(clip_rect(area, 80, 0, 10, 10), None);
        assert_eq!(clip_rect(area, 0, 0, 0, 10), None);
        assert_eq!(
            clip_rect(area, i32::MIN, i32::MIN, u32::MAX, u32::MAX),
            Some((0, 0, 80, 10))
        );
    }

    #[test]
    fn column_sample_packs_little_endian() {
        let sample = ColumnSample {
            r: 0x12,
            g: 0x34,
            b: 0x56,
            flags: ColumnSample::FLAG_LOADED
                | ColumnSample::FLAG_WATER
                | (12 << ColumnSample::LIGHT_SHIFT),
            height: -5,
            water_depth: 7,
            biome: 24,
        };
        assert_eq!(
            sample.to_le_bytes(),
            [0x12, 0x34, 0x56, 0xC3, 0xFB, 0xFF, 7, 24]
        );
    }
}
