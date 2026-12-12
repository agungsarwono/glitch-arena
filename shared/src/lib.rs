use serde::{Deserialize, Serialize};

pub const ARENA_WIDTH: f32 = 1600.0;
pub const ARENA_HEIGHT: f32 = 1000.0;
pub const PLAYER_RADIUS: f32 = 18.0;
pub const BULLET_RADIUS: f32 = 5.0;
pub const PLAYER_SPEED: f32 = 270.0;
pub const BULLET_SPEED: f32 = 720.0;
pub const MAX_HP: i32 = 100;
pub const BULLET_DAMAGE: i32 = 25;
pub const FIRE_COOLDOWN_SECS: f32 = 0.22;
pub const OVERCLOCK_FIRE_COOLDOWN_SECS: f32 = 0.11;
pub const OVERCLOCK_DURATION_SECS: f32 = 6.0;
pub const BOT_FIRE_COOLDOWN_SECS: f32 = 0.40;
pub const SPAWN_SHIELD_SECS: f32 = 2.0;
pub const DASH_SPEED: f32 = 820.0;
pub const DASH_DURATION_SECS: f32 = 0.16;
pub const DASH_COOLDOWN_SECS: f32 = 1.8;
pub const PICKUP_RADIUS: f32 = 14.0;
pub const HEAL_AMOUNT: i32 = 40;
pub const TARGET_MIN_COMBATANTS: usize = 5;
pub const SERVER_TICK_HZ: u64 = 30;

#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Six symmetric circuit-board walls inside the 1600x1000 arena.
pub const OBSTACLES: &[Obstacle] = &[
    Obstacle { x: 680.0, y: 220.0, w: 240.0, h: 28.0 },
    Obstacle { x: 680.0, y: 752.0, w: 240.0, h: 28.0 },
    Obstacle { x: 300.0, y: 180.0, w: 40.0, h: 180.0 },
    Obstacle { x: 300.0, y: 640.0, w: 40.0, h: 180.0 },
    Obstacle { x: 1260.0, y: 180.0, w: 40.0, h: 180.0 },
    Obstacle { x: 1260.0, y: 640.0, w: 40.0, h: 180.0 },
];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerInput {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub aim_angle: f32,
    pub shoot: bool,
    pub dash: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum ClientMsg {
    Join { name: String },
    Input(PlayerInput),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PlayerState {
    pub id: u32,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub hp: i32,
    pub score: u32,
    pub color: String,
    pub alive: bool,
    pub is_bot: bool,
    pub shield_secs: f32,
    pub dash_cooldown: f32,
    pub dash_active: bool,
    pub rapid_fire_secs: f32,
    pub hit_flash_secs: f32,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupKind {
    Heal,
    Overclock,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PickupState {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub kind: PickupKind,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectKind {
    Hit,
    Kill,
    Dash,
    Pickup,
    WallSpark,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct EffectEvent {
    pub x: f32,
    pub y: f32,
    pub color: String,
    pub kind: EffectKind,
    pub target_id: Option<u32>,
    pub value: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct KillEvent {
    pub killer: String,
    pub victim: String,
    pub killer_color: String,
    pub victim_color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BulletState {
    pub id: u32,
    pub owner_id: u32,
    pub x: f32,
    pub y: f32,
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum ServerMsg {
    Welcome {
        id: u32,
        arena_width: f32,
        arena_height: f32,
    },
    Snapshot {
        players: Vec<PlayerState>,
        bullets: Vec<BulletState>,
        kill_feed: Vec<KillEvent>,
        pickups: Vec<PickupState>,
        effects: Vec<EffectEvent>,
    },
}

/// Returns true when the straight line between `(x1, y1)` and `(x2, y2)` is clear of obstacles.
pub fn has_line_of_sight(x1: f32, y1: f32, x2: f32, y2: f32) -> bool {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1.0 {
        return true;
    }
    let steps = (dist / 12.0).ceil() as usize;
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let sx = x1 + dx * t;
        let sy = y1 + dy * t;
        if OBSTACLES
            .iter()
            .any(|obs| circle_rect_overlap(sx, sy, BULLET_RADIUS, obs))
        {
            return false;
        }
    }
    true
}

/// Sanitizes a player's nickname: strips control chars, collapses whitespace, and caps at 16 chars.
pub fn sanitize_nickname(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
        if out.chars().count() >= 16 {
            break;
        }
    }
    out.trim().chars().take(16).collect()
}

/// Checks whether a circle overlaps an axis-aligned rectangular obstacle.
pub fn circle_rect_overlap(cx: f32, cy: f32, r: f32, rect: &Obstacle) -> bool {
    let closest_x = cx.clamp(rect.x, rect.x + rect.w);
    let closest_y = cy.clamp(rect.y, rect.y + rect.h);
    let dx = cx - closest_x;
    let dy = cy - closest_y;
    dx * dx + dy * dy < r * r
}

/// Pushes a circle out of arena obstacles and clamps it within the arena bounds.
pub fn resolve_circle_obstacles(x: &mut f32, y: &mut f32, r: f32) {
    for rect in OBSTACLES {
        let closest_x = x.clamp(rect.x, rect.x + rect.w);
        let closest_y = y.clamp(rect.y, rect.y + rect.h);
        let dx = *x - closest_x;
        let dy = *y - closest_y;
        let dist_sq = dx * dx + dy * dy;

        if dist_sq < r * r {
            if dist_sq > 1e-6 {
                let dist = dist_sq.sqrt();
                let push = r - dist;
                *x += (dx / dist) * push;
                *y += (dy / dist) * push;
            } else {
                // Center is inside the rectangle; push out along the shortest axis.
                let left_pen = *x - rect.x;
                let right_pen = (rect.x + rect.w) - *x;
                let top_pen = *y - rect.y;
                let bottom_pen = (rect.y + rect.h) - *y;
                let min_pen = left_pen.min(right_pen).min(top_pen).min(bottom_pen);
                if min_pen == left_pen {
                    *x = rect.x - r;
                } else if min_pen == right_pen {
                    *x = rect.x + rect.w + r;
                } else if min_pen == top_pen {
                    *y = rect.y - r;
                } else {
                    *y = rect.y + rect.h + r;
                }
            }
        }
    }

    *x = x.clamp(r, ARENA_WIDTH - r);
    *y = y.clamp(r, ARENA_HEIGHT - r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_of_sight_detects_clear_and_blocked_paths() {
        // Middle horizontal corridor is open
        assert!(has_line_of_sight(200.0, 500.0, 1400.0, 500.0));
        // Crossing the top center wall at (680..920, 220..248) must be blocked
        assert!(!has_line_of_sight(800.0, 150.0, 800.0, 320.0));
    }

    #[test]
    fn resolve_circle_obstacles_pushes_out_and_clamps() {
        let mut x = 800.0;
        let mut y = 234.0;
        resolve_circle_obstacles(&mut x, &mut y, PLAYER_RADIUS);
        assert!(!circle_rect_overlap(x, y, PLAYER_RADIUS, &OBSTACLES[0]));

        let mut bx = -50.0;
        let mut by = ARENA_HEIGHT + 50.0;
        resolve_circle_obstacles(&mut bx, &mut by, PLAYER_RADIUS);
        assert_eq!(bx, PLAYER_RADIUS);
        assert_eq!(by, ARENA_HEIGHT - PLAYER_RADIUS);
    }

    #[test]
    fn sanitize_nickname_trims_and_caps_length() {
        assert_eq!(sanitize_nickname("   Cyber\t  Fox\n  "), "Cyber Fox");
        assert_eq!(sanitize_nickname("\x00\x1bAb"), "Ab");
        assert_eq!(
            sanitize_nickname("12345678901234567890"),
            "1234567890123456"
        );
    }
}
