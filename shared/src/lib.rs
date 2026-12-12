use serde::{Deserialize, Serialize};

pub const ARENA_WIDTH: f32 = 1600.0;
pub const ARENA_HEIGHT: f32 = 1000.0;
pub const PLAYER_RADIUS: f32 = 18.0;
pub const BULLET_RADIUS: f32 = 5.0;
pub const HYPER_CORE_BULLET_RADIUS: f32 = 8.0;
pub const PLAYER_SPEED: f32 = 225.0;
pub const BULLET_SPEED: f32 = 460.0;
pub const BULLET_BASE_RANGE: f32 = 380.0;
pub const INFINITE_RANGE_DURATION_SECS: f32 = 8.0;
pub const MAX_HP: i32 = 200;
pub const BULLET_DAMAGE: i32 = 25;
pub const HYPER_CORE_DAMAGE: i32 = 45;
pub const FIRE_COOLDOWN_SECS: f32 = 0.28;
pub const OVERCLOCK_FIRE_COOLDOWN_SECS: f32 = 0.14;
pub const OVERCLOCK_DURATION_SECS: f32 = 6.0;
pub const PLASMA_SHIELD_AMOUNT: i32 = 80;
pub const HYPER_CORE_DURATION_SECS: f32 = 6.0;
pub const PHASE_BOOST_DURATION_SECS: f32 = 6.0;
pub const PHASE_BOOST_SPEED_MULT: f32 = 1.35;
pub const RICOCHET_DURATION_SECS: f32 = 7.0;
pub const BOT_FIRE_COOLDOWN_SECS: f32 = 0.44;
pub const SPAWN_SHIELD_SECS: f32 = 2.0;
pub const DASH_SPEED: f32 = 700.0;
pub const DASH_DURATION_SECS: f32 = 0.16;
pub const DASH_COOLDOWN_SECS: f32 = 1.8;
pub const PICKUP_RADIUS: f32 = 14.0;
pub const HEAL_AMOUNT: i32 = 70;
pub const PIXEL_SKIN_COUNT: u8 = 16;
pub const TARGET_MIN_COMBATANTS: usize = 5;
pub const SERVER_TICK_HZ: u64 = 30;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum StageId {
    #[default]
    NeonCyber,
    Frontline1944,
    ArcanePixel,
}

pub const ALL_STAGES: &[StageId] = &[
    StageId::NeonCyber,
    StageId::Frontline1944,
    StageId::ArcanePixel,
];

#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Six symmetric circuit-board walls inside Cyber Grid.
pub const OBSTACLES: &[Obstacle] = &[
    Obstacle { x: 680.0, y: 220.0, w: 240.0, h: 28.0 },
    Obstacle { x: 680.0, y: 752.0, w: 240.0, h: 28.0 },
    Obstacle { x: 300.0, y: 180.0, w: 40.0, h: 180.0 },
    Obstacle { x: 300.0, y: 640.0, w: 40.0, h: 180.0 },
    Obstacle { x: 1260.0, y: 180.0, w: 40.0, h: 180.0 },
    Obstacle { x: 1260.0, y: 640.0, w: 40.0, h: 180.0 },
];

const REACTOR_OBSTACLES: &[Obstacle] = &[
    Obstacle { x: 720.0, y: 420.0, w: 160.0, h: 160.0 },
    Obstacle { x: 260.0, y: 200.0, w: 140.0, h: 32.0 },
    Obstacle { x: 1200.0, y: 200.0, w: 140.0, h: 32.0 },
    Obstacle { x: 260.0, y: 768.0, w: 140.0, h: 32.0 },
    Obstacle { x: 1200.0, y: 768.0, w: 140.0, h: 32.0 },
    Obstacle { x: 430.0, y: 400.0, w: 36.0, h: 200.0 },
    Obstacle { x: 1134.0, y: 400.0, w: 36.0, h: 200.0 },
];

const VOID_OBSTACLES: &[Obstacle] = &[
    Obstacle { x: 220.0, y: 240.0, w: 380.0, h: 24.0 },
    Obstacle { x: 1000.0, y: 240.0, w: 380.0, h: 24.0 },
    Obstacle { x: 220.0, y: 736.0, w: 380.0, h: 24.0 },
    Obstacle { x: 1000.0, y: 736.0, w: 380.0, h: 24.0 },
    Obstacle { x: 788.0, y: 120.0, w: 24.0, h: 210.0 },
    Obstacle { x: 788.0, y: 670.0, w: 24.0, h: 210.0 },
];

const CYBER_SPAWNS: &[(f32, f32)] = &[
    (160.0, 160.0),
    (1440.0, 160.0),
    (160.0, 840.0),
    (1440.0, 840.0),
    (800.0, 500.0),
    (520.0, 500.0),
    (1080.0, 500.0),
    (800.0, 120.0),
    (800.0, 880.0),
];

const REACTOR_SPAWNS: &[(f32, f32)] = &[
    (140.0, 140.0),
    (1460.0, 140.0),
    (140.0, 860.0),
    (1460.0, 860.0),
    (160.0, 500.0),
    (1440.0, 500.0),
    (800.0, 140.0),
    (800.0, 860.0),
    (590.0, 500.0),
];

const VOID_SPAWNS: &[(f32, f32)] = &[
    (130.0, 140.0),
    (1470.0, 140.0),
    (130.0, 860.0),
    (1470.0, 860.0),
    (140.0, 500.0),
    (1460.0, 500.0),
    (650.0, 120.0),
    (950.0, 880.0),
    (800.0, 500.0),
];

const CYBER_PICKUPS: &[(f32, f32)] = &[
    (800.0, 500.0),
    (480.0, 260.0),
    (1120.0, 260.0),
    (480.0, 740.0),
    (1120.0, 740.0),
    (800.0, 120.0),
    (800.0, 880.0),
];

const REACTOR_PICKUPS: &[(f32, f32)] = &[
    (800.0, 240.0),
    (800.0, 760.0),
    (580.0, 500.0),
    (1020.0, 500.0),
    (240.0, 500.0),
    (1360.0, 500.0),
];

const VOID_PICKUPS: &[(f32, f32)] = &[
    (800.0, 500.0),
    (440.0, 500.0),
    (1160.0, 500.0),
    (440.0, 130.0),
    (1160.0, 870.0),
    (800.0, 390.0),
];

impl StageId {
    pub fn display_name(self) -> &'static str {
        match self {
            StageId::NeonCyber => "NEON CYBER",
            StageId::Frontline1944 => "FRONTLINE 1944",
            StageId::ArcanePixel => "ARCANE PIXEL",
        }
    }

    pub fn obstacles(self) -> &'static [Obstacle] {
        match self {
            StageId::NeonCyber => OBSTACLES,
            StageId::Frontline1944 => REACTOR_OBSTACLES,
            StageId::ArcanePixel => VOID_OBSTACLES,
        }
    }

    pub fn spawn_points(self) -> &'static [(f32, f32)] {
        match self {
            StageId::NeonCyber => CYBER_SPAWNS,
            StageId::Frontline1944 => REACTOR_SPAWNS,
            StageId::ArcanePixel => VOID_SPAWNS,
        }
    }

    pub fn pickup_spawn_points(self) -> &'static [(f32, f32)] {
        match self {
            StageId::NeonCyber => CYBER_PICKUPS,
            StageId::Frontline1944 => REACTOR_PICKUPS,
            StageId::ArcanePixel => VOID_PICKUPS,
        }
    }
}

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
    Join {
        name: String,
        #[serde(default)]
        stage: StageId,
        #[serde(default)]
        skin: u8,
    },
    Input(PlayerInput),
    Ping(f64),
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
    pub plasma_shield: i32,
    pub hyper_core_secs: f32,
    pub phase_boost_secs: f32,
    pub ricochet_secs: f32,
    pub weapon_level: u8,
    pub infinite_range_secs: f32,
    pub skin: u8,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupKind {
    Heal,
    Overclock,
    PlasmaShield,
    HyperCore,
    PhaseBoost,
    Ricochet,
    InfiniteRange,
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
    LevelUp,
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
    pub radius: f32,
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum ServerMsg {
    Welcome {
        id: u32,
        arena_width: f32,
        arena_height: f32,
    },
    Pong(f64),
    Snapshot {
        stage: StageId,
        players: Vec<PlayerState>,
        bullets: Vec<BulletState>,
        kill_feed: Vec<KillEvent>,
        pickups: Vec<PickupState>,
        effects: Vec<EffectEvent>,
    },
}

/// Returns the weapon upgrade tier (1..=4) for a given kill score.
pub fn weapon_level_for_score(score: u32) -> u8 {
    match score {
        0..=1 => 1,
        2..=4 => 2,
        5..=8 => 3,
        _ => 4,
    }
}

/// Returns the kill score threshold needed for the next weapon upgrade, or `None` at Lv.4.
pub fn next_upgrade_score(level: u8) -> Option<u32> {
    match level {
        1 => Some(2),
        2 => Some(5),
        3 => Some(9),
        _ => None,
    }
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

/// Pushes a circle out of a stage's obstacles and clamps it within the arena bounds.
pub fn resolve_circle_obstacles_for_stage(stage: StageId, x: &mut f32, y: &mut f32, r: f32) {
    for rect in stage.obstacles() {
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

/// Pushes a circle out of Neon Cyber obstacles and clamps it within arena bounds.
pub fn resolve_circle_obstacles(x: &mut f32, y: &mut f32, r: f32) {
    resolve_circle_obstacles_for_stage(StageId::NeonCyber, x, y, r);
}

/// Returns true when the straight line between `(x1, y1)` and `(x2, y2)` is clear of stage obstacles.
pub fn has_line_of_sight_for_stage(stage: StageId, x1: f32, y1: f32, x2: f32, y2: f32) -> bool {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1.0 {
        return true;
    }
    let obstacles = stage.obstacles();
    let steps = (dist / 12.0).ceil() as usize;
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let sx = x1 + dx * t;
        let sy = y1 + dy * t;
        if obstacles
            .iter()
            .any(|obs| circle_rect_overlap(sx, sy, BULLET_RADIUS, obs))
        {
            return false;
        }
    }
    true
}

/// Returns true when the straight line between `(x1, y1)` and `(x2, y2)` is clear of Neon Cyber obstacles.
pub fn has_line_of_sight(x1: f32, y1: f32, x2: f32, y2: f32) -> bool {
    has_line_of_sight_for_stage(StageId::NeonCyber, x1, y1, x2, y2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_of_sight_detects_clear_and_blocked_paths() {
        assert!(has_line_of_sight(200.0, 500.0, 1400.0, 500.0));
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

    #[test]
    fn weapon_level_scales_from_1_to_4() {
        assert_eq!(weapon_level_for_score(0), 1);
        assert_eq!(weapon_level_for_score(1), 1);
        assert_eq!(weapon_level_for_score(2), 2);
        assert_eq!(weapon_level_for_score(4), 2);
        assert_eq!(weapon_level_for_score(5), 3);
        assert_eq!(weapon_level_for_score(8), 3);
        assert_eq!(weapon_level_for_score(9), 4);
        assert_eq!(next_upgrade_score(1), Some(2));
        assert_eq!(next_upgrade_score(4), None);
        assert!(BULLET_BASE_RANGE > 0.0);
        assert!(INFINITE_RANGE_DURATION_SECS > 0.0);
    }

    #[test]
    fn all_stages_spawn_points_are_obstacle_free() {
        for &stage in ALL_STAGES {
            let obstacles = stage.obstacles();
            for &(sx, sy) in stage.spawn_points() {
                assert!(
                    sx >= PLAYER_RADIUS && sx <= ARENA_WIDTH - PLAYER_RADIUS,
                    "{stage:?} spawn ({sx}, {sy}) out of X bounds"
                );
                assert!(
                    sy >= PLAYER_RADIUS && sy <= ARENA_HEIGHT - PLAYER_RADIUS,
                    "{stage:?} spawn ({sx}, {sy}) out of Y bounds"
                );
                for obs in obstacles {
                    assert!(
                        !circle_rect_overlap(sx, sy, PLAYER_RADIUS + 4.0, obs),
                        "{stage:?} spawn ({sx}, {sy}) overlaps obstacle {obs:?}"
                    );
                }
            }
            for &(px, py) in stage.pickup_spawn_points() {
                for obs in obstacles {
                    assert!(
                        !circle_rect_overlap(px, py, PICKUP_RADIUS + 4.0, obs),
                        "{stage:?} pickup ({px}, {py}) overlaps obstacle {obs:?}"
                    );
                }
            }
        }
    }
}
