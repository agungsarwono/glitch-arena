use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use shared::{
    circle_rect_overlap, has_line_of_sight_for_stage, resolve_circle_obstacles_for_stage,
    sanitize_nickname, weapon_level_for_score, BulletState, ClientMsg, EffectEvent, EffectKind,
    KillEvent, PickupKind, PickupState, PlayerInput, PlayerState, ServerMsg, StageId, ALL_STAGES,
    ARENA_HEIGHT, ARENA_WIDTH, BOT_FIRE_COOLDOWN_SECS, BULLET_BASE_RANGE, BULLET_RADIUS,
    BULLET_SPEED, DASH_COOLDOWN_SECS, DASH_DURATION_SECS, DASH_SPEED, FIRE_COOLDOWN_SECS,
    HEAL_AMOUNT, HYPER_CORE_BULLET_RADIUS, HYPER_CORE_DURATION_SECS, INFINITE_RANGE_DURATION_SECS,
    MAX_HP, OVERCLOCK_DURATION_SECS, PHASE_BOOST_DURATION_SECS, PHASE_BOOST_SPEED_MULT,
    PICKUP_RADIUS, PIXEL_SKIN_COUNT, PLASMA_SHIELD_AMOUNT, PLAYER_RADIUS, PLAYER_SPEED,
    RICOCHET_DURATION_SECS, SERVER_TICK_HZ, SPAWN_SHIELD_SECS, TARGET_MIN_COMBATANTS,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::Path,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tower_http::services::ServeDir;
use tracing::{info, warn};

const RESPAWN_DELAY_SECS: f32 = 2.5;
const BULLET_MAX_LIFETIME_SECS: f32 = 3.0;
const KILL_FEED_TTL_SECS: f32 = 5.0;
const KILL_FEED_MAX_LEN: usize = 4;
const PICKUP_SPAWN_INTERVAL_SECS: f32 = 7.0;
const MAX_ACTIVE_PICKUPS: usize = 3;

fn stage_colors(stage: StageId) -> &'static [&'static str] {
    match stage {
        StageId::NeonCyber => &[
            "#00f5ff", "#ff2a85", "#a855f7", "#39ff14", "#ffbe0b", "#38bdf8",
        ],
        StageId::Frontline1944 => &[
            "#e63946", "#f4a261", "#457b9d", "#e9c46a", "#2a9d8f", "#d62828",
        ],
        StageId::ArcanePixel => &[
            "#a855f7", "#ef4444", "#22c55e", "#3b82f6", "#eab308", "#ec4899",
        ],
    }
}

fn stage_bot_names(stage: StageId) -> &'static [&'static str] {
    match stage {
        StageId::NeonCyber => &[
            "[BOT] VEX",
            "[BOT] NYX",
            "[BOT] KORA",
            "[BOT] ZERO",
            "[BOT] HEX",
            "[BOT] RIFT",
        ],
        StageId::Frontline1944 => &[
            "[BOT] SGT. MILLER",
            "[BOT] PVT. HANS",
            "[BOT] CPL. IVAN",
            "[BOT] SGT. JACK",
            "[BOT] LT. OTTO",
            "[BOT] PVT. REX",
        ],
        StageId::ArcanePixel => &[
            "[BOT] ALDRIC",
            "[BOT] PYROMANCER",
            "[BOT] RUNEKEEPER",
            "[BOT] ARCHMAGE",
            "[BOT] WARLOCK",
            "[BOT] ELDER",
        ],
    }
}

fn stage_pickup_pair(stage: StageId) -> (PickupKind, PickupKind) {
    match stage {
        StageId::NeonCyber => (PickupKind::Heal, PickupKind::Overclock),
        StageId::Frontline1944 => (PickupKind::PlasmaShield, PickupKind::HyperCore),
        StageId::ArcanePixel => (PickupKind::PhaseBoost, PickupKind::Ricochet),
    }
}

fn weapon_pattern(level: u8) -> (&'static [f32], i32, f32, f32) {
    match level {
        1 => (&[0.0], 22, FIRE_COOLDOWN_SECS, 1.0),
        2 => (&[0.0], 26, 0.23, 1.1),
        3 => (&[-0.06, 0.06], 18, 0.25, 1.1),
        _ => (&[-0.11, 0.0, 0.11], 17, 0.24, 1.15),
    }
}

struct Player {
    id: u32,
    name: String,
    joined: bool,
    is_bot: bool,
    x: f32,
    y: f32,
    angle: f32,
    hp: i32,
    score: u32,
    color: String,
    alive: bool,
    shield_secs: f32,
    respawn_timer: f32,
    fire_cooldown: f32,
    dash_timer: f32,
    dash_cooldown: f32,
    dash_dir_x: f32,
    dash_dir_y: f32,
    rapid_fire_secs: f32,
    hit_flash_secs: f32,
    plasma_shield: i32,
    hyper_core_secs: f32,
    phase_boost_secs: f32,
    ricochet_secs: f32,
    weapon_level: u8,
    infinite_range_secs: f32,
    skin: u8,
    input: PlayerInput,
    ai_strafe_dir: f32,
    ai_strafe_timer: f32,
    ai_aim_offset: f32,
}

struct Bullet {
    id: u32,
    owner_id: u32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    radius: f32,
    damage: i32,
    bounces_left: u8,
    color: String,
    ttl: f32,
    traveled: f32,
    max_range: Option<f32>,
}

struct Pickup {
    id: u32,
    x: f32,
    y: f32,
    kind: PickupKind,
}

struct GameWorld {
    stage: StageId,
    next_bot_id: u32,
    next_bullet_id: u32,
    next_pickup_id: u32,
    next_bot_name_idx: usize,
    pickup_spawn_timer: f32,
    players: HashMap<u32, Player>,
    bullets: Vec<Bullet>,
    pickups: Vec<Pickup>,
    kill_feed: Vec<(KillEvent, f32)>,
    pending_effects: Vec<EffectEvent>,
}

impl GameWorld {
    fn new(stage: StageId) -> Self {
        Self {
            stage,
            next_bot_id: 1_000_000,
            next_bullet_id: 1,
            next_pickup_id: 1,
            next_bot_name_idx: 0,
            pickup_spawn_timer: 2.5,
            players: HashMap::new(),
            bullets: Vec::new(),
            pickups: Vec::new(),
            kill_feed: Vec::new(),
            pending_effects: Vec::new(),
        }
    }

    fn has_humans(&self) -> bool {
        self.players.values().any(|p| !p.is_bot && p.joined)
    }

    fn pick_spawn_point(&self, id: u32) -> (f32, f32) {
        let spawns = self.stage.spawn_points();
        let base_idx = (id as usize).saturating_sub(1) % spawns.len();
        for offset in 0..spawns.len() {
            let (sx, sy) = spawns[(base_idx + offset) % spawns.len()];
            let occupied = self.players.values().any(|p| {
                p.alive && ((p.x - sx).powi(2) + (p.y - sy).powi(2)) < (PLAYER_RADIUS * 4.0).powi(2)
            });
            if !occupied {
                return (sx, sy);
            }
        }
        spawns[base_idx]
    }

    fn make_unique_nickname(&self, self_id: u32, raw_name: &str) -> String {
        let clean = sanitize_nickname(raw_name);
        let base = if clean.chars().count() < 2 {
            format!("Runner-{self_id}")
        } else {
            clean
        };

        let is_taken = |candidate: &str| -> bool {
            let candidate_lower = candidate.to_lowercase();
            self.players.values().any(|other| {
                other.id != self_id
                    && other.joined
                    && other.name.to_lowercase() == candidate_lower
            })
        };

        if !is_taken(&base) {
            return base;
        }

        for n in 2..1000 {
            let suffix = format!(" #{n}");
            let max_base_chars = 16usize.saturating_sub(suffix.chars().count());
            let truncated: String = base.chars().take(max_base_chars).collect();
            let candidate = format!("{}{}", truncated.trim_end(), suffix);
            if !is_taken(&candidate) {
                return candidate;
            }
        }
        format!("Runner-{self_id}")
    }

    fn join_player(&mut self, id: u32, raw_name: &str, skin: u8) {
        let colors = stage_colors(self.stage);
        let color = colors[(id as usize).saturating_sub(1) % colors.len()].to_string();
        let (x, y) = self.pick_spawn_point(id);
        let final_name = self.make_unique_nickname(id, raw_name);

        self.players.insert(
            id,
            Player {
                id,
                name: final_name,
                joined: true,
                is_bot: false,
                x,
                y,
                angle: 0.0,
                hp: MAX_HP,
                score: 0,
                color,
                alive: true,
                shield_secs: SPAWN_SHIELD_SECS,
                respawn_timer: 0.0,
                fire_cooldown: 0.0,
                dash_timer: 0.0,
                dash_cooldown: 0.0,
                dash_dir_x: 1.0,
                dash_dir_y: 0.0,
                rapid_fire_secs: 0.0,
                hit_flash_secs: 0.0,
                plasma_shield: 0,
                hyper_core_secs: 0.0,
                phase_boost_secs: 0.0,
                ricochet_secs: 0.0,
                weapon_level: 1,
                infinite_range_secs: 0.0,
                skin: skin % PIXEL_SKIN_COUNT,
                input: PlayerInput::default(),
                ai_strafe_dir: 0.0,
                ai_strafe_timer: 0.0,
                ai_aim_offset: 0.0,
            },
        );
        self.sync_bots();
    }

    fn set_input(&mut self, id: u32, input: PlayerInput) {
        if let Some(p) = self.players.get_mut(&id) {
            if input.aim_angle.is_finite() {
                p.input = input;
            }
        }
    }

    fn remove_player(&mut self, id: u32) {
        self.players.remove(&id);
        self.sync_bots();
    }

    fn sync_bots(&mut self) {
        let humans = self
            .players
            .values()
            .filter(|p| !p.is_bot && p.joined)
            .count();

        if humans == 0 {
            self.players.retain(|_, p| !p.is_bot);
            self.bullets.clear();
            self.pickups.clear();
            self.kill_feed.clear();
            self.pending_effects.clear();
            return;
        }

        let desired_bots = TARGET_MIN_COMBATANTS.saturating_sub(humans);
        let mut bot_ids: Vec<u32> = self
            .players
            .values()
            .filter(|p| p.is_bot)
            .map(|p| p.id)
            .collect();
        bot_ids.sort_unstable();

        while bot_ids.len() > desired_bots {
            if let Some(id) = bot_ids.pop() {
                self.players.remove(&id);
            }
        }

        let bot_names = stage_bot_names(self.stage);
        let colors = stage_colors(self.stage);
        let bot_skins: [u8; 10] = [10, 1, 11, 2, 12, 13, 3, 14, 15, 0];
        let mut rng = rand::rng();
        while bot_ids.len() < desired_bots {
            let id = self.next_bot_id;
            self.next_bot_id += 1;
            let name = bot_names[self.next_bot_name_idx % bot_names.len()].to_string();
            let color = colors[self.next_bot_name_idx % colors.len()].to_string();
            let skin = bot_skins[self.next_bot_name_idx % bot_skins.len()];
            self.next_bot_name_idx += 1;
            let (x, y) = self.pick_spawn_point(id);

            self.players.insert(
                id,
                Player {
                    id,
                    name,
                    joined: true,
                    is_bot: true,
                    x,
                    y,
                    angle: 0.0,
                    hp: MAX_HP,
                    score: 0,
                    color,
                    alive: true,
                    shield_secs: SPAWN_SHIELD_SECS,
                    respawn_timer: 0.0,
                    fire_cooldown: rng.random_range(0.1..0.5),
                    dash_timer: 0.0,
                    dash_cooldown: 0.0,
                    dash_dir_x: 1.0,
                    dash_dir_y: 0.0,
                    rapid_fire_secs: 0.0,
                    hit_flash_secs: 0.0,
                    plasma_shield: 0,
                    hyper_core_secs: 0.0,
                    phase_boost_secs: 0.0,
                    ricochet_secs: 0.0,
                    weapon_level: 1,
                    infinite_range_secs: 0.0,
                    skin,
                    input: PlayerInput::default(),
                    ai_strafe_dir: if rng.random_bool(0.5) { 1.0 } else { -1.0 },
                    ai_strafe_timer: rng.random_range(0.4..1.4),
                    ai_aim_offset: rng.random_range(-0.14..0.14),
                },
            );
            bot_ids.push(id);
        }
    }

    fn update_bot_ai(&mut self, dt: f32) {
        let targets: Vec<(u32, f32, f32)> = self
            .players
            .values()
            .filter(|p| p.joined && p.alive)
            .map(|p| (p.id, p.x, p.y))
            .collect();

        let stage = self.stage;
        let mut rng = rand::rng();
        for bot in self.players.values_mut() {
            if !bot.is_bot || !bot.alive {
                continue;
            }

            bot.ai_strafe_timer -= dt;
            if bot.ai_strafe_timer <= 0.0 {
                bot.ai_strafe_timer = rng.random_range(0.8..1.8);
                let choices = [-1.0_f32, 0.0, 1.0];
                bot.ai_strafe_dir = choices[rng.random_range(0..choices.len())];
                bot.ai_aim_offset = rng.random_range(-0.14..0.14);
            }

            let nearest = targets
                .iter()
                .filter(|(tid, _, _)| *tid != bot.id)
                .min_by(|a, b| {
                    let da = (a.1 - bot.x).powi(2) + (a.2 - bot.y).powi(2);
                    let db = (b.1 - bot.x).powi(2) + (b.2 - bot.y).powi(2);
                    da.total_cmp(&db)
                });

            let Some(&(_, tx, ty)) = nearest else {
                bot.input = PlayerInput::default();
                continue;
            };

            let dx = tx - bot.x;
            let dy = ty - bot.y;
            let dist = (dx * dx + dy * dy).sqrt();
            let angle = dy.atan2(dx);
            let los = has_line_of_sight_for_stage(stage, bot.x, bot.y, tx, ty);

            let forward = if los {
                if dist > 340.0 {
                    1.0
                } else if dist < 180.0 {
                    -1.0
                } else {
                    0.0
                }
            } else {
                1.0
            };

            let strafe = if los {
                bot.ai_strafe_dir
            } else if bot.ai_strafe_dir == 0.0 {
                1.0
            } else {
                bot.ai_strafe_dir
            };

            let cos_a = angle.cos();
            let sin_a = angle.sin();
            let move_x = cos_a * forward - sin_a * strafe;
            let move_y = sin_a * forward + cos_a * strafe;

            let max_bot_shoot_dist = if bot.infinite_range_secs > 0.0 {
                680.0
            } else {
                370.0
            };

            bot.input = PlayerInput {
                left: move_x < -0.25,
                right: move_x > 0.25,
                up: move_y < -0.25,
                down: move_y > 0.25,
                aim_angle: angle + bot.ai_aim_offset,
                shoot: los && dist < max_bot_shoot_dist,
                dash: bot.hp <= 50 && bot.dash_cooldown <= 0.0 && los && rng.random_bool(0.05),
            };
        }
    }

    fn update_pickups(&mut self, dt: f32) {
        if !self.has_humans() {
            return;
        }

        self.pickup_spawn_timer -= dt;
        if self.pickup_spawn_timer <= 0.0 {
            self.pickup_spawn_timer = PICKUP_SPAWN_INTERVAL_SECS;
            if self.pickups.len() < MAX_ACTIVE_PICKUPS {
                let points = self.stage.pickup_spawn_points();
                let (kind_a, kind_b) = stage_pickup_pair(self.stage);
                let mut rng = rand::rng();
                let start = rng.random_range(0..points.len());
                for offset in 0..points.len() {
                    let (px, py) = points[(start + offset) % points.len()];
                    let occupied = self
                        .pickups
                        .iter()
                        .any(|pk| ((pk.x - px).powi(2) + (pk.y - py).powi(2)) < 48.0 * 48.0);
                    if !occupied {
                        let id = self.next_pickup_id;
                        self.next_pickup_id += 1;
                        let roll = rng.random_range(0..10);
                        let kind = if roll < 3 {
                            PickupKind::InfiniteRange
                        } else if rng.random_bool(0.5) {
                            kind_a
                        } else {
                            kind_b
                        };
                        self.pickups.push(Pickup {
                            id,
                            x: px,
                            y: py,
                            kind,
                        });
                        break;
                    }
                }
            }
        }

        let collect_dist_sq = (PLAYER_RADIUS + PICKUP_RADIUS).powi(2);
        let mut remaining = Vec::with_capacity(self.pickups.len());

        for pk in self.pickups.drain(..) {
            let collector = self.players.values().find_map(|p| {
                if p.joined && p.alive {
                    let dx = p.x - pk.x;
                    let dy = p.y - pk.y;
                    if dx * dx + dy * dy <= collect_dist_sq {
                        return Some(p.id);
                    }
                }
                None
            });

            if let Some(pid) = collector {
                if let Some(p) = self.players.get_mut(&pid) {
                    let (color, value) = match pk.kind {
                        PickupKind::Heal => {
                            p.hp = (p.hp + HEAL_AMOUNT).min(MAX_HP);
                            ("#39ff14", HEAL_AMOUNT)
                        }
                        PickupKind::Overclock => {
                            p.rapid_fire_secs = OVERCLOCK_DURATION_SECS;
                            ("#ffbe0b", 1)
                        }
                        PickupKind::PlasmaShield => {
                            p.plasma_shield = (p.plasma_shield + PLASMA_SHIELD_AMOUNT).min(PLASMA_SHIELD_AMOUNT);
                            ("#00f5ff", PLASMA_SHIELD_AMOUNT)
                        }
                        PickupKind::HyperCore => {
                            p.hyper_core_secs = HYPER_CORE_DURATION_SECS;
                            ("#ff4500", 2)
                        }
                        PickupKind::PhaseBoost => {
                            p.phase_boost_secs = PHASE_BOOST_DURATION_SECS;
                            ("#39ff14", 3)
                        }
                        PickupKind::Ricochet => {
                            p.ricochet_secs = RICOCHET_DURATION_SECS;
                            ("#c084fc", 4)
                        }
                        PickupKind::InfiniteRange => {
                            p.infinite_range_secs = INFINITE_RANGE_DURATION_SECS;
                            ("#00f5ff", 5)
                        }
                    };
                    self.pending_effects.push(EffectEvent {
                        x: pk.x,
                        y: pk.y,
                        color: color.to_string(),
                        kind: EffectKind::Pickup,
                        target_id: Some(pid),
                        value,
                    });
                }
            } else {
                remaining.push(pk);
            }
        }
        self.pickups = remaining;
    }

    fn step(&mut self, dt: f32) {
        self.pending_effects.clear();
        self.update_bot_ai(dt);

        for (_, ttl) in &mut self.kill_feed {
            *ttl -= dt;
        }
        self.kill_feed.retain(|(_, ttl)| *ttl > 0.0);

        let stage = self.stage;
        let obstacles = stage.obstacles();
        let mut spawn_bullets = Vec::new();
        let mut respawn_ids = Vec::new();
        let mut dash_effects = Vec::new();

        for player in self.players.values_mut() {
            if !player.joined {
                continue;
            }
            if !player.alive {
                player.respawn_timer -= dt;
                if player.respawn_timer <= 0.0 {
                    respawn_ids.push(player.id);
                }
                continue;
            }

            player.shield_secs = (player.shield_secs - dt).max(0.0);
            let dash_cd_rate = if player.phase_boost_secs > 0.0 { 2.0 } else { 1.0 };
            player.dash_cooldown = (player.dash_cooldown - dt * dash_cd_rate).max(0.0);
            player.dash_timer = (player.dash_timer - dt).max(0.0);
            player.rapid_fire_secs = (player.rapid_fire_secs - dt).max(0.0);
            player.hit_flash_secs = (player.hit_flash_secs - dt).max(0.0);
            player.hyper_core_secs = (player.hyper_core_secs - dt).max(0.0);
            player.phase_boost_secs = (player.phase_boost_secs - dt).max(0.0);
            player.ricochet_secs = (player.ricochet_secs - dt).max(0.0);
            player.infinite_range_secs = (player.infinite_range_secs - dt).max(0.0);

            let mut dx = 0.0_f32;
            let mut dy = 0.0_f32;
            if player.input.left {
                dx -= 1.0;
            }
            if player.input.right {
                dx += 1.0;
            }
            if player.input.up {
                dy -= 1.0;
            }
            if player.input.down {
                dy += 1.0;
            }

            player.angle = player.input.aim_angle;

            if player.input.dash && player.dash_cooldown <= 0.0 {
                let len_sq = dx * dx + dy * dy;
                if len_sq > 0.0 {
                    let inv_len = len_sq.sqrt().recip();
                    player.dash_dir_x = dx * inv_len;
                    player.dash_dir_y = dy * inv_len;
                } else {
                    player.dash_dir_x = player.angle.cos();
                    player.dash_dir_y = player.angle.sin();
                }
                player.dash_timer = DASH_DURATION_SECS;
                player.dash_cooldown = DASH_COOLDOWN_SECS;
                dash_effects.push(EffectEvent {
                    x: player.x,
                    y: player.y,
                    color: player.color.clone(),
                    kind: EffectKind::Dash,
                    target_id: Some(player.id),
                    value: 0,
                });
            }

            if player.dash_timer > 0.0 {
                player.x += player.dash_dir_x * DASH_SPEED * dt;
                player.y += player.dash_dir_y * DASH_SPEED * dt;
                resolve_circle_obstacles_for_stage(stage, &mut player.x, &mut player.y, PLAYER_RADIUS);
            } else {
                let len_sq = dx * dx + dy * dy;
                if len_sq > 0.0 {
                    let inv_len = len_sq.sqrt().recip();
                    let speed = if player.phase_boost_secs > 0.0 {
                        PLAYER_SPEED * PHASE_BOOST_SPEED_MULT
                    } else {
                        PLAYER_SPEED
                    };
                    player.x += dx * inv_len * speed * dt;
                    player.y += dy * inv_len * speed * dt;
                    resolve_circle_obstacles_for_stage(stage, &mut player.x, &mut player.y, PLAYER_RADIUS);
                }
            }

            player.fire_cooldown = (player.fire_cooldown - dt).max(0.0);

            if player.input.shoot && player.fire_cooldown <= 0.0 {
                player.shield_secs = 0.0;
                let (spreads, base_dmg, base_cd, speed_mult) = weapon_pattern(player.weapon_level);
                player.fire_cooldown = if player.is_bot {
                    BOT_FIRE_COOLDOWN_SECS
                } else if player.rapid_fire_secs > 0.0 {
                    base_cd * 0.55
                } else {
                    base_cd
                };
                let is_hyper = player.hyper_core_secs > 0.0;
                let radius = if is_hyper {
                    HYPER_CORE_BULLET_RADIUS
                } else {
                    BULLET_RADIUS
                };
                let damage = base_dmg + if is_hyper { 14 } else { 0 };
                let bounces_left = if player.ricochet_secs > 0.0 { 1 } else { 0 };
                let color = if is_hyper {
                    "#ff4500".to_string()
                } else if player.rapid_fire_secs > 0.0 {
                    "#ffbe0b".to_string()
                } else if bounces_left > 0 {
                    "#c084fc".to_string()
                } else {
                    player.color.clone()
                };

                let (max_range, ttl) = if player.infinite_range_secs > 0.0 {
                    (None, 5.0)
                } else {
                    (Some(BULLET_BASE_RANGE), BULLET_MAX_LIFETIME_SECS)
                };
                let muzzle_offset = PLAYER_RADIUS + radius + 4.0;
                for &angle_offset in spreads {
                    let shot_angle = player.angle + angle_offset;
                    let dir_x = shot_angle.cos();
                    let dir_y = shot_angle.sin();
                    let bullet_id = self.next_bullet_id;
                    self.next_bullet_id += 1;
                    spawn_bullets.push(Bullet {
                        id: bullet_id,
                        owner_id: player.id,
                        x: player.x + dir_x * muzzle_offset,
                        y: player.y + dir_y * muzzle_offset,
                        vx: dir_x * BULLET_SPEED * speed_mult,
                        vy: dir_y * BULLET_SPEED * speed_mult,
                        radius,
                        damage,
                        bounces_left,
                        color: color.clone(),
                        ttl,
                        traveled: 0.0,
                        max_range,
                    });
                }
            }
        }

        self.pending_effects.extend(dash_effects);

        for id in respawn_ids {
            let (sx, sy) = self.pick_spawn_point(id);
            if let Some(p) = self.players.get_mut(&id) {
                p.alive = true;
                p.hp = MAX_HP;
                p.x = sx;
                p.y = sy;
                p.shield_secs = SPAWN_SHIELD_SECS;
                p.respawn_timer = 0.0;
                p.dash_timer = 0.0;
                p.dash_cooldown = 0.0;
                p.rapid_fire_secs = 0.0;
                p.hit_flash_secs = 0.0;
                p.plasma_shield = 0;
                p.hyper_core_secs = 0.0;
                p.phase_boost_secs = 0.0;
                p.ricochet_secs = 0.0;
                p.infinite_range_secs = 0.0;
            }
        }

        self.bullets.extend(spawn_bullets);

        let mut surviving_bullets = Vec::with_capacity(self.bullets.len());
        let mut hits: Vec<(u32, u32, f32, f32, i32, String)> = Vec::new();

        for mut b in self.bullets.drain(..) {
            let prev_x = b.x;
            let prev_y = b.y;
            let step_dx = b.vx * dt;
            let step_dy = b.vy * dt;
            b.x += step_dx;
            b.y += step_dy;
            b.traveled += (step_dx * step_dx + step_dy * step_dy).sqrt();
            b.ttl -= dt;

            if b.ttl <= 0.0 || b.max_range.is_some_and(|limit| b.traveled >= limit) {
                continue;
            }

            let out_x = b.x < b.radius || b.x > ARENA_WIDTH - b.radius;
            let out_y = b.y < b.radius || b.y > ARENA_HEIGHT - b.radius;
            if out_x || out_y {
                if b.bounces_left > 0 {
                    if out_x {
                        b.vx = -b.vx;
                        b.x = b.x.clamp(b.radius, ARENA_WIDTH - b.radius);
                    }
                    if out_y {
                        b.vy = -b.vy;
                        b.y = b.y.clamp(b.radius, ARENA_HEIGHT - b.radius);
                    }
                    b.bounces_left -= 1;
                    self.pending_effects.push(EffectEvent {
                        x: b.x,
                        y: b.y,
                        color: b.color.clone(),
                        kind: EffectKind::WallSpark,
                        target_id: None,
                        value: 0,
                    });
                } else {
                    self.pending_effects.push(EffectEvent {
                        x: b.x.clamp(0.0, ARENA_WIDTH),
                        y: b.y.clamp(0.0, ARENA_HEIGHT),
                        color: b.color,
                        kind: EffectKind::WallSpark,
                        target_id: None,
                        value: 0,
                    });
                    continue;
                }
            }

            if let Some(obs) = obstacles
                .iter()
                .find(|obs| circle_rect_overlap(b.x, b.y, b.radius, obs))
            {
                if b.bounces_left > 0 {
                    let crossed_x = prev_x <= obs.x - b.radius || prev_x >= obs.x + obs.w + b.radius;
                    let crossed_y = prev_y <= obs.y - b.radius || prev_y >= obs.y + obs.h + b.radius;
                    if crossed_x {
                        b.vx = -b.vx;
                    }
                    if crossed_y || !crossed_x {
                        b.vy = -b.vy;
                    }
                    b.x = prev_x;
                    b.y = prev_y;
                    b.bounces_left -= 1;
                    self.pending_effects.push(EffectEvent {
                        x: b.x,
                        y: b.y,
                        color: b.color.clone(),
                        kind: EffectKind::WallSpark,
                        target_id: None,
                        value: 0,
                    });
                } else {
                    self.pending_effects.push(EffectEvent {
                        x: b.x,
                        y: b.y,
                        color: b.color,
                        kind: EffectKind::WallSpark,
                        target_id: None,
                        value: 0,
                    });
                    continue;
                }
            }

            let hit_dist_sq = (PLAYER_RADIUS + b.radius).powi(2);
            let hit_target = self.players.values().find_map(|p| {
                if p.joined && p.alive && p.shield_secs <= 0.0 && p.id != b.owner_id {
                    let dx = p.x - b.x;
                    let dy = p.y - b.y;
                    if dx * dx + dy * dy <= hit_dist_sq {
                        return Some(p.id);
                    }
                }
                None
            });

            if let Some(target_id) = hit_target {
                hits.push((b.owner_id, target_id, b.x, b.y, b.damage, b.color));
            } else {
                surviving_bullets.push(b);
            }
        }

        self.bullets = surviving_bullets;

        for (owner_id, target_id, hx, hy, dmg, bullet_color) in hits {
            let mut victim_info: Option<(String, String, f32, f32)> = None;
            if let Some(target) = self.players.get_mut(&target_id) {
                if target.alive && target.shield_secs <= 0.0 {
                    let absorbed = dmg.min(target.plasma_shield);
                    target.plasma_shield -= absorbed;
                    target.hp -= dmg - absorbed;
                    target.hit_flash_secs = 0.14;
                    self.pending_effects.push(EffectEvent {
                        x: hx,
                        y: hy,
                        color: bullet_color,
                        kind: EffectKind::Hit,
                        target_id: Some(target_id),
                        value: dmg,
                    });

                    if target.hp <= 0 {
                        target.hp = 0;
                        target.alive = false;
                        target.respawn_timer = RESPAWN_DELAY_SECS;
                        target.rapid_fire_secs = 0.0;
                        target.plasma_shield = 0;
                        target.hyper_core_secs = 0.0;
                        target.phase_boost_secs = 0.0;
                        target.ricochet_secs = 0.0;
                        target.infinite_range_secs = 0.0;
                        victim_info = Some((
                            target.name.clone(),
                            target.color.clone(),
                            target.x,
                            target.y,
                        ));
                    }
                }
            }
            if let Some((victim_name, victim_color, vx, vy)) = victim_info {
                self.pending_effects.push(EffectEvent {
                    x: vx,
                    y: vy,
                    color: victim_color.clone(),
                    kind: EffectKind::Kill,
                    target_id: Some(target_id),
                    value: 0,
                });

                let mut killer_info: Option<(String, String)> = None;
                let mut level_up_info: Option<(f32, f32, u8)> = None;
                if let Some(owner) = self.players.get_mut(&owner_id) {
                    owner.score += 1;
                    killer_info = Some((owner.name.clone(), owner.color.clone()));
                    let new_level = weapon_level_for_score(owner.score);
                    if new_level > owner.weapon_level {
                        owner.weapon_level = new_level;
                        level_up_info = Some((owner.x, owner.y, new_level));
                    }
                }
                if let Some((lx, ly, lvl)) = level_up_info {
                    self.pending_effects.push(EffectEvent {
                        x: lx,
                        y: ly,
                        color: "#facc15".to_string(),
                        kind: EffectKind::LevelUp,
                        target_id: Some(owner_id),
                        value: lvl as i32,
                    });
                }
                if let Some((killer_name, killer_color)) = killer_info {
                    self.kill_feed.push((
                        KillEvent {
                            killer: killer_name,
                            victim: victim_name,
                            killer_color,
                            victim_color,
                        },
                        KILL_FEED_TTL_SECS,
                    ));
                    if self.kill_feed.len() > KILL_FEED_MAX_LEN {
                        let excess = self.kill_feed.len() - KILL_FEED_MAX_LEN;
                        self.kill_feed.drain(0..excess);
                    }
                }
            }
        }

        self.update_pickups(dt);
    }

    fn snapshot(&self) -> ServerMsg {
        let mut players: Vec<PlayerState> = self
            .players
            .values()
            .filter(|p| p.joined)
            .map(|p| PlayerState {
                id: p.id,
                name: p.name.clone(),
                x: p.x,
                y: p.y,
                angle: p.angle,
                hp: p.hp,
                score: p.score,
                color: p.color.clone(),
                alive: p.alive,
                is_bot: p.is_bot,
                shield_secs: p.shield_secs,
                dash_cooldown: p.dash_cooldown,
                dash_active: p.dash_timer > 0.0,
                rapid_fire_secs: p.rapid_fire_secs,
                hit_flash_secs: p.hit_flash_secs,
                plasma_shield: p.plasma_shield,
                hyper_core_secs: p.hyper_core_secs,
                phase_boost_secs: p.phase_boost_secs,
                ricochet_secs: p.ricochet_secs,
                weapon_level: p.weapon_level,
                infinite_range_secs: p.infinite_range_secs,
                skin: p.skin,
            })
            .collect();
        players.sort_by_key(|p| p.id);

        let bullets = self
            .bullets
            .iter()
            .map(|b| BulletState {
                id: b.id,
                owner_id: b.owner_id,
                x: b.x,
                y: b.y,
                radius: b.radius,
                color: b.color.clone(),
            })
            .collect();

        let kill_feed = self.kill_feed.iter().map(|(ev, _)| ev.clone()).collect();
        let pickups = self
            .pickups
            .iter()
            .map(|pk| PickupState {
                id: pk.id,
                x: pk.x,
                y: pk.y,
                kind: pk.kind,
            })
            .collect();

        ServerMsg::Snapshot {
            stage: self.stage,
            players,
            bullets,
            kill_feed,
            pickups,
            effects: self.pending_effects.clone(),
        }
    }
}

#[derive(Clone)]
struct Room {
    world: Arc<Mutex<GameWorld>>,
    snapshot_tx: broadcast::Sender<String>,
}

#[derive(Clone)]
struct AppState {
    rooms: Arc<HashMap<StageId, Room>>,
    next_player_id: Arc<AtomicU32>,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let player_id = state.next_player_id.fetch_add(1, Ordering::Relaxed);
    info!("Player {player_id} connected");

    let (mut sender, mut receiver) = socket.split();
    let welcome = ServerMsg::Welcome {
        id: player_id,
        arena_width: ARENA_WIDTH,
        arena_height: ARENA_HEIGHT,
    };
    if let Ok(json) = serde_json::to_string(&welcome) {
        if sender.send(Message::Text(json.into())).await.is_err() {
            return;
        }
    }

    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();
    let writer_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    let mut active_stage: Option<StageId> = None;
    let mut forward_task: Option<JoinHandle<()>> = None;

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Text(text) => {
                if let Ok(client_msg) = serde_json::from_str::<ClientMsg>(text.as_str()) {
                    match client_msg {
                        ClientMsg::Join { name, stage, skin } => {
                            if let Some(prev_stage) = active_stage {
                                if let Some(prev_room) = state.rooms.get(&prev_stage) {
                                    prev_room
                                        .world
                                        .lock()
                                        .expect("world mutex poisoned")
                                        .remove_player(player_id);
                                }
                            }
                            if let Some(task) = forward_task.take() {
                                task.abort();
                            }

                            if let Some(room) = state.rooms.get(&stage) {
                                {
                                    let mut world =
                                        room.world.lock().expect("world mutex poisoned");
                                    world.join_player(player_id, &name, skin);
                                }
                                let mut rx = room.snapshot_tx.subscribe();
                                let tx = out_tx.clone();
                                forward_task = Some(tokio::spawn(async move {
                                    while let Ok(snapshot) = rx.recv().await {
                                        if tx.send(snapshot).is_err() {
                                            break;
                                        }
                                    }
                                }));
                                active_stage = Some(stage);
                                info!("Player {player_id} joined stage {:?}", stage);
                            }
                        }
                        ClientMsg::Input(input) => {
                            if let Some(stage) = active_stage {
                                if let Some(room) = state.rooms.get(&stage) {
                                    room.world
                                        .lock()
                                        .expect("world mutex poisoned")
                                        .set_input(player_id, input);
                                }
                            }
                        }
                        ClientMsg::Ping(ts) => {
                            if let Ok(json) = serde_json::to_string(&ServerMsg::Pong(ts)) {
                                let _ = out_tx.send(json);
                            }
                        }
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    if let Some(task) = forward_task.take() {
        task.abort();
    }
    writer_task.abort();

    if let Some(stage) = active_stage {
        if let Some(room) = state.rooms.get(&stage) {
            room.world
                .lock()
                .expect("world mutex poisoned")
                .remove_player(player_id);
        }
    }
    info!("Player {player_id} disconnected");
}

fn resolve_dist_dir() -> &'static str {
    if Path::new("client/dist").exists() {
        "client/dist"
    } else if Path::new("../client/dist").exists() {
        "../client/dist"
    } else {
        "client/dist"
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let mut rooms_map = HashMap::new();
    for &stage in ALL_STAGES {
        let (snapshot_tx, _) = broadcast::channel::<String>(64);
        rooms_map.insert(
            stage,
            Room {
                world: Arc::new(Mutex::new(GameWorld::new(stage))),
                snapshot_tx,
            },
        );
    }
    let rooms = Arc::new(rooms_map);

    let tick_rooms = Arc::clone(&rooms);
    tokio::spawn(async move {
        let dt = 1.0 / SERVER_TICK_HZ as f32;
        let mut interval = tokio::time::interval(Duration::from_millis(1000 / SERVER_TICK_HZ));
        loop {
            interval.tick().await;
            for &stage in ALL_STAGES {
                if let Some(room) = tick_rooms.get(&stage) {
                    let snapshot_json = {
                        let mut w = room.world.lock().expect("world mutex poisoned");
                        if !w.has_humans() {
                            continue;
                        }
                        w.step(dt);
                        serde_json::to_string(&w.snapshot()).ok()
                    };
                    if let Some(json) = snapshot_json {
                        let _ = room.snapshot_tx.send(json);
                    }
                }
            }
        }
    });

    let state = AppState {
        rooms,
        next_player_id: Arc::new(AtomicU32::new(1)),
    };
    let dist_dir = resolve_dist_dir();
    if !Path::new(dist_dir).exists() {
        warn!("Static dir '{dist_dir}' not found. Run `trunk build` inside `client/` first.");
    }

    let app = Router::new()
        .route("/ws", get(ws_handler))
        .fallback_service(ServeDir::new(dist_dir))
        .with_state(state);

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3000);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    info!("Glitch Arena server listening on http://127.0.0.1:{port}");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener");
    axum::serve(listener, app).await.expect("server error");
}
