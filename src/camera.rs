//! Shared co-op camera, ported from the "Co-op Shared Camera" Lua mod (v1.3, JABrules)
//! for Spelunky 2 Switch 1.28.
//!
//! Addresses and struct offsets were found in the 1.28 Switch binary. The struct layouts follow
//! Overlunky's, adjusted for libc++ container sizes where they differ from MSVC.
//!
//! Door teleport: detaches the player (mount, being carried) and plays the teleport sound; no particles.

use core::arch::asm;
use skyline::hooks::{getRegionAddress, Region};

/// `Camera::update(Camera*)`: runs every frame and moves the camera toward its focus.
#[allow(dead_code)]
const CAMERA_UPDATE_OFFSET: usize = 0x2463d0;
/// GOT slot whose target holds the base that is added to the thread-local state offset.
const STATE_BASE_GOT_OFFSET: usize = 0x15a14b00;
/// Local-exec TLS offset of the thread's state offset (see `movk x0, #0x2000; mrs tpidr_el0`).
const STATE_TLS_OFFSET: usize = 0x2000;

/// `GameAPI*` global (returned by the getter at 0x30b930); `renderer` is at +0x10 and the game
/// writes 13.5 to `renderer + 0x80558` when it resets the zoom, i.e. Overlunky's `target_zoom`.
const GAME_API_GLOBAL_OFFSET: usize = 0x1604c088;
const GAME_API_RENDERER: usize = 0x10;
const RENDERER_TARGET_ZOOM: usize = 0x80558;
const DEFAULT_ZOOM: f32 = 13.5;

// StateMemory
const STATE_WIDTH: usize = 0x48;
const STATE_SCREEN: usize = 0xc;
const STATE_TIME_LEVEL: usize = 0xa44;
/// `SCREEN.LEVEL`; the Lua mod's ON.FRAME callback only runs on this screen.
const SCREEN_LEVEL: u32 = 12;
const STATE_ITEMS: usize = 0x12f0;
// Items
const ITEMS_LEADER: usize = 0x0;
const ITEMS_PLAYERS: usize = 0x8;
// Entity
const ENT_OVERLAY: usize = 0x10;
const ENT_UID: usize = 0x38;
const ENT_X: usize = 0x40;
const ENT_Y: usize = 0x44;
const ENT_ABS_X: usize = 0x48;
const ENT_ABS_Y: usize = 0x4c;
// Movable (libc++ layout)
const MOV_MOVEY: usize = 0xec;
const MOV_BUTTONS: usize = 0xf0;
const MOV_STATE: usize = 0x124;
const MOV_VELX: usize = 0x118;
const MOV_VELY: usize = 0x11c;
const MOV_HEALTH: usize = 0x127;
// Camera
const CAM_FOCUS_X: usize = 0x2c;
const CAM_FOCUS_Y: usize = 0x30;
const CAM_FOCUSED_UID: usize = 0x54;

/// `play_sound(Entity*, SOUNDID)`: plays a sound effect attached to an entity (calls the sound
/// manager, then the entity's `set_as_sound_source` virtual).
const PLAY_SOUND_AT_ENTITY_OFFSET: usize = 0x12958;
/// "event:/Shared/Teleport" is registered as sound id 0xa1 (see 0x2bb614).
const SOUND_SHARED_TELEPORT: u32 = 0xa1;
/// `Entity::remove_item(Entity*, bool autokill_check)` vtable slot: Overlunky index 21, +1 for the
/// second destructor slot in the Itanium ABI.
const VT_REMOVE_ITEM: usize = 22 * 8;

const MAX_PLAYERS: usize = 4;
const CHAR_STATE_ENTERING: u8 = 19;
const CHAR_STATE_EXITING: u8 = 21;
/// Lua `test_flag(buttons, 6)`: the Door button.
const BUTTON_DOOR: u8 = 1 << 5;
static mut LOOK_FRAMES: [i32; MAX_PLAYERS] = [0; MAX_PLAYERS];
static mut ZOOM_CHANGED: bool = false;
/// True while we own the camera (focused uid set to -1 by us).
static mut ACTIVE: bool = false;
static mut LAST_TIME_LEVEL: u32 = u32::MAX;

/// Stop managing the camera. With `restore_focus` (we stop mid-level, e.g. a co-op player died
/// and their slot emptied) the camera is pointed back at a living player, otherwise the focus
/// would stay frozen where we last put it. On other screens and at level start the game sets
/// the camera up itself, so it is left alone.
unsafe fn release(camera: *mut u8, items: *const u8, restore_focus: bool) {
    reset_zoom();
    if !ACTIVE {
        return;
    }
    ACTIVE = false;
    if !restore_focus || items.is_null() {
        return;
    }
    let mut fallback: Option<i32> = None;
    for i in 0..MAX_PLAYERS {
        let p: *const u8 = rd(items, ITEMS_PLAYERS + i * 8);
        if p.is_null() {
            continue;
        }
        let uid: i32 = rd(p, ENT_UID);
        if rd::<u8>(p, MOV_HEALTH) > 0 {
            wr::<i32>(camera, CAM_FOCUSED_UID, uid);
            return;
        }
        fallback.get_or_insert(uid);
    }
    if let Some(uid) = fallback {
        wr::<i32>(camera, CAM_FOCUSED_UID, uid);
    }
}

unsafe fn set_zoom(level: f32) {
    let text = getRegionAddress(Region::Text) as usize;
    let game_api = *((text + GAME_API_GLOBAL_OFFSET) as *const *mut u8);
    if game_api.is_null() {
        return;
    }
    let renderer: *mut u8 = rd(game_api, GAME_API_RENDERER);
    if renderer.is_null() {
        return;
    }
    wr::<f32>(renderer, RENDERER_TARGET_ZOOM, level);
    ZOOM_CHANGED = level != DEFAULT_ZOOM;
}

/// Put the zoom back once, after we stop managing the camera (level transition, co-op ended).
unsafe fn reset_zoom() {
    if ZOOM_CHANGED {
        set_zoom(DEFAULT_ZOOM);
    }
}

unsafe fn rd<T: Copy>(base: *const u8, off: usize) -> T {
    (base.add(off) as *const T).read_unaligned()
}

unsafe fn wr<T>(base: *mut u8, off: usize, v: T) {
    (base.add(off) as *mut T).write_unaligned(v)
}

unsafe fn state_ptr() -> *mut u8 {
    let text = getRegionAddress(Region::Text) as usize;
    let var = *((text + STATE_BASE_GOT_OFFSET) as *const usize);
    if var == 0 {
        return core::ptr::null_mut();
    }
    let base = *(var as *const usize);
    let tp: usize;
    asm!("mrs {}, tpidr_el0", out(reg) tp);
    let off = *((tp + STATE_TLS_OFFSET) as *const usize);
    if base == 0 || off == 0 {
        return core::ptr::null_mut();
    }
    (base + off) as *mut u8
}

unsafe fn abs_position(ent: *const u8) -> (f32, f32) {
    // Entities attached to others (mounts, held items, chain/rope segments while climbing) store
    // x/y relative to their overlay; chains are long overlay hierarchies, so walk all of it.
    let mut x: f32 = rd(ent, ENT_X);
    let mut y: f32 = rd(ent, ENT_Y);
    let mut overlay: *const u8 = rd(ent, ENT_OVERLAY);
    let mut depth = 0;
    while !overlay.is_null() {
        if depth == 256 {
            // Something is wrong (a cycle?): fall back to the game's cached absolute position.
            return (rd(ent, ENT_ABS_X), rd(ent, ENT_ABS_Y));
        }
        x += rd::<f32>(overlay, ENT_X);
        y += rd::<f32>(overlay, ENT_Y);
        overlay = rd(overlay, ENT_OVERLAY);
        depth += 1;
    }
    (x, y)
}

unsafe fn in_door(p: *const u8) -> bool {
    let st: u8 = rd(p, MOV_STATE);
    st == CHAR_STATE_ENTERING || st == CHAR_STATE_EXITING
}

/// Port of the Lua mod's door teleport: while at least one player is in a doorway and another is
/// not, a player pressing Door is moved to the closest player who is in a doorway.
unsafe fn door_teleport(players: &[*const u8; MAX_PLAYERS]) {
    let (mut any_in, mut any_out) = (false, false);
    for &p in players.iter().filter(|p| !p.is_null()) {
        if in_door(p) {
            any_in = true;
        } else {
            any_out = true;
        }
    }
    if !(any_in && any_out) {
        return;
    }
    for &p in players.iter() {
        if p.is_null()
            || in_door(p)
            || rd::<u8>(p, MOV_BUTTONS) & BUTTON_DOOR == 0
            || rd::<u8>(p, MOV_HEALTH) < 1
        {
            continue;
        }
        let (x, y) = abs_position(p);
        let mut best: Option<(f32, f32)> = None;
        let mut best_d = f32::MAX;
        for &q in players.iter() {
            if q.is_null() || !in_door(q) {
                continue;
            }
            let (qx, qy) = abs_position(q);
            let d = (qx - x).powi(2) + (qy - y).powi(2);
            if d < best_d {
                best_d = d;
                best = Some((qx, qy));
            }
        }
        if let Some((tx, ty)) = best {
            if best_d < 16.0 {
                continue;
            }
            let p = p as *mut u8;
            detach(p);
            wr::<f32>(p, ENT_X, tx);
            wr::<f32>(p, ENT_Y, ty);
            wr::<f32>(p, MOV_VELX, 0.0);
            wr::<f32>(p, MOV_VELY, 0.0);
            play_sound_at(p, SOUND_SHARED_TELEPORT);
        }
    }
}

unsafe fn play_sound_at(ent: *mut u8, sound: u32) {
    let text = getRegionAddress(Region::Text) as usize;
    let f: extern "C" fn(*mut u8, u32) -> *mut u8 =
        core::mem::transmute(text + PLAY_SOUND_AT_ENTITY_OFFSET);
    f(ent, sound);
}

/// Overlunky's `Entity::detach(false)`: `overlay->remove_item(this, false)`.
unsafe fn detach(ent: *mut u8) {
    let overlay: *mut u8 = rd(ent, ENT_OVERLAY);
    if overlay.is_null() {
        return;
    }
    let vtable: *const usize = rd(overlay, 0);
    let remove_item: extern "C" fn(*mut u8, *mut u8, bool) =
        core::mem::transmute(*vtable.add(VT_REMOVE_ITEM / 8));
    remove_item(overlay, ent, false);
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

unsafe fn apply_shared_camera(camera: *mut u8) {
    let state = state_ptr();
    if state.is_null() {
        return;
    }
    let items: *const u8 = rd(state, STATE_ITEMS);
    let time_level: u32 = rd(state, STATE_TIME_LEVEL);
    // Like Lua ON.FRAME: only during a level (not camp, transition, menus, arena) and only when
    // level time advanced (not paused, fading, or in a cutscene that stops the timer).
    if rd::<u32>(state, STATE_SCREEN) != SCREEN_LEVEL || items.is_null() || time_level < 3 {
        release(camera, items, false);
        LAST_TIME_LEVEL = time_level;
        return;
    }
    if time_level == LAST_TIME_LEVEL {
        return;
    }
    LAST_TIME_LEVEL = time_level;

    let mut players: [*const u8; MAX_PLAYERS] = [core::ptr::null(); MAX_PLAYERS];
    let mut player_slots = 0;
    for i in 0..MAX_PLAYERS {
        players[i] = rd(items, ITEMS_PLAYERS + i * 8);
        if !players[i].is_null() {
            player_slots += 1;
        }
    }
    // The Lua mod only runs in local co-op by default.
    if player_slots < 2 {
        release(camera, items, true);
        return;
    }

    door_teleport(&players);

    let mut pos = [(0f32, 0f32); MAX_PLAYERS];
    let mut alive = [false; MAX_PLAYERS];
    let (mut mid_x, mut mid_y, mut count) = (0f32, 0f32, 0u32);
    let mut shift_y = 0f32;

    for i in 0..MAX_PLAYERS {
        let p = players[i];
        if p.is_null() || rd::<u8>(p, MOV_HEALTH) == 0 {
            continue;
        }
        alive[i] = true;
        pos[i] = abs_position(p);

        let vx: f32 = rd(p, MOV_VELX);
        let vy: f32 = rd(p, MOV_VELY);
        let movey: f32 = rd(p, MOV_MOVEY);
        if vx * vx + vy * vy > 0.00001 || movey.abs() < 0.5 {
            LOOK_FRAMES[i] = 0;
        } else if movey > 0.0 {
            LOOK_FRAMES[i] += 1;
            if LOOK_FRAMES[i] > 40 {
                shift_y += 4.0;
            }
        } else {
            LOOK_FRAMES[i] -= 1;
            if LOOK_FRAMES[i] < -40 {
                shift_y -= 4.0;
            }
        }

        mid_x += pos[i].0;
        mid_y += pos[i].1;
        count += 1;
    }
    if count == 0 {
        release(camera, items, true);
        return;
    }
    mid_x /= count as f32;
    mid_y /= count as f32;

    let (mut max_dx, mut max_dy) = (0f32, 0f32);
    for i in 0..MAX_PLAYERS {
        for j in 0..MAX_PLAYERS {
            if i != j && alive[i] && alive[j] {
                max_dx = max_dx.max((pos[i].0 - pos[j].0).abs());
                max_dy = max_dy.max((pos[i].1 - pos[j].1).abs());
            }
        }
    }
    let max_dist = max_dx.max(max_dy * 1.77777);

    if max_dist > 5.0 {
        let (max_zoom, max_from_leader) = if rd::<u32>(state, STATE_WIDTH) < 4 {
            (23.08f32, 6.6f32)
        } else {
            (29.87f32, 10.0f32)
        };
        set_zoom(lerp(DEFAULT_ZOOM, max_zoom, (max_dist - 5.0) / 25.0).min(max_zoom));

        let leader = rd::<u8>(items, ITEMS_LEADER) as usize;
        let leader = if leader < MAX_PLAYERS && alive[leader] {
            leader
        } else {
            (0..MAX_PLAYERS).find(|&i| alive[i]).unwrap_or(0)
        };
        let (lx, ly) = pos[leader];
        let d = ((lx - mid_x).powi(2) + (ly - mid_y).powi(2)).sqrt();
        if d > max_from_leader {
            mid_x = lerp(lx, mid_x, max_from_leader / d);
            mid_y = lerp(ly, mid_y, max_from_leader / d);
        }
    } else {
        set_zoom(DEFAULT_ZOOM);
    }

    ACTIVE = true;
    wr::<i32>(camera, CAM_FOCUSED_UID, -1);
    wr::<f32>(camera, CAM_FOCUS_X, mid_x);
    wr::<f32>(camera, CAM_FOCUS_Y, mid_y + shift_y);
}

#[skyline::hook(offset = 0x2463d0)] // CAMERA_UPDATE_OFFSET
unsafe fn camera_update(camera: *mut u8) {
    if !camera.is_null() {
        apply_shared_camera(camera);
    }
    call_original!(camera)
}

pub fn install() {
    skyline::install_hook!(camera_update);
}
