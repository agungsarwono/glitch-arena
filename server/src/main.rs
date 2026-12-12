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
    circle_rect_overlap, has_line_of_sight, resolve_circle_obstacles, sanitize_nickname,
    BulletState, ClientMsg,
    EffectEvent, EffectKind, KillEvent, PickupKind, PickupState, PlayerInput, PlayerState,
    ServerMsg, ARENA_HEIGHT, ARENA_WIDTH, BOT_FIRE_COOLDOWN_SECS, BULLET_DAMAGE, BULLET_RADIUS,
    BULLET_SPEED, DASH_COOLDOWN_SECS, DASH_DURATION_SECS, DASH_SPEED, FIRE_COOLDOWN_SECS,
    HEAL_AMOUNT, MAX_HP, OBSTACLES, OVERCLOCK_DURATION_SECS, OVERCLOCK_FIRE_COOLDOWN_SECS,
    PICKUP_RADIUS, PLAYER_RADIUS, PLAYER_SPEED, SERVER_TICK_HZ, SPAWN_SHIELD_SECS,
    TARGET_MIN_COMBATANTS,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::broadcast;
use tower_http::services::ServeDir;
use tracing::{info, warn};

const NEON_COLORS: &[&str] = &[
    "#00f5ff", "#ff2a85", "#a855f7", "#39ff14", "#ffbe0b", "#ff5e3a",
];

const BOT_NAMES: &[&str] = &[
    "[BOT] VEX",
    "[BOT] NYX",
    "[BOT] KORA",
    "[BOT] ZERO",
    "[BOT] HEX",
    "[BOT] RIFT",
];

const SPAWN_POINTS: &[(f32, f32)] = &[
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

const PICKUP_SPAWN_POINTS: &[(f32, f32)] = &[
    (800.0, 500.0),
    (480.0, 260.0),
    (1120.0, 260.0),
    (480.0, 740.0),
    (1120.0, 740.0),
    (800.0, 120.0),
    (800.0, 880.0),
];

const RESPAWN_DELAY_SECS: f32 = 2.5;
const BULLET_MAX_LIFETIME_SECS: f32 = 2.2;
const KILL_FEED_TTL_SECS: f32 = 5.0;
const KILL_FEED_MAX_LEN: usize = 4;
const PICKUP_SPAWN_INTERVAL_SECS: f32 = 7.0;
const MAX_ACTIVE_PICKUPS: usize = 3;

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
    color: String,
    ttl: f32,
}

struct Pickup {
    id: u32,
    x: f32,
    y: f32,
    kind: PickupKind,
}

struct GameWorld {
    next_player_id: u32,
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
    fn new() -> Self {
        Self {
            next_player_id: 1,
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

    fn pick_spawn_point(&self, id: u32) -> (f32, f32) {
        let base_idx = (id as usize).saturating_sub(1) % SPAWN_POINTS.len();
        for offset in 0..SPAWN_POINTS.len() {
            let (sx, sy) = SPAWN_POINTS[(base_idx + offset) % SPAWN_POINTS.len()];
            let occupied = self.players.values().any(|p| {
                p.alive && ((p.x - sx).powi(2) + (p.y - sy).powi(2)) < (PLAYER_RADIUS * 4.0).powi(2)
            });
            if !occupied {
                return (sx, sy);
            }
        }
        SPAWN_POINTS[base_idx]
    }

    fn add_player(&mut self) -> u32 {
        let id = self.next_player_id;
        self.next_player_id += 1;
        let color = NEON_COLORS[(id as usize - 1) % NEON_COLORS.len()].to_string();
        let (x, y) = self.pick_spawn_point(id);

        self.players.insert(
            id,
            Player {
                id,
                name: format!("Runner-{id}"),
                joined: false,
                is_bot: false,
                x,
                y,
                angle: 0.0,
                hp: MAX_HP,
                score: 0,
                color,
                alive: false,
                shield_secs: 0.0,
                respawn_timer: 0.0,
                fire_cooldown: 0.0,
                dash_timer: 0.0,
                dash_cooldown: 0.0,
                dash_dir_x: 1.0,
                dash_dir_y: 0.0,
                rapid_fire_secs: 0.0,
                hit_flash_secs: 0.0,
                input: PlayerInput::default(),
                ai_strafe_dir: 0.0,
                ai_strafe_timer: 0.0,
                ai_aim_offset: 0.0,
            },
        );
        id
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

    fn join_player(&mut self, id: u32, raw_name: &str) {
        let spawn = self.pick_spawn_point(id);
        let final_name = self.make_unique_nickname(id, raw_name);
        if let Some(p) = self.players.get_mut(&id) {
            p.name = final_name;
            p.joined = true;
            p.alive = true;
            p.hp = MAX_HP;
            p.x = spawn.0;
            p.y = spawn.1;
            p.shield_secs = SPAWN_SHIELD_SECS;
            p.respawn_timer = 0.0;
            p.fire_cooldown = 0.0;
            p.dash_timer = 0.0;
            p.dash_cooldown = 0.0;
            p.rapid_fire_secs = 0.0;
            p.hit_flash_secs = 0.0;
        }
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

        let mut rng = rand::rng();
        while bot_ids.len() < desired_bots {
            let id = self.next_player_id;
            self.next_player_id += 1;
            let name = BOT_NAMES[self.next_bot_name_idx % BOT_NAMES.len()].to_string();
            self.next_bot_name_idx += 1;
            let color = NEON_COLORS[(id as usize - 1) % NEON_COLORS.len()].to_string();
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
            let los = has_line_of_sight(bot.x, bot.y, tx, ty);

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

            bot.input = PlayerInput {
                left: move_x < -0.25,
                right: move_x > 0.25,
                up: move_y < -0.25,
                down: move_y > 0.25,
                aim_angle: angle + bot.ai_aim_offset,
                shoot: los && dist < 540.0,
                dash: bot.hp <= 50 && bot.dash_cooldown <= 0.0 && los && rng.random_bool(0.05),
            };
        }
    }

    fn update_pickups(&mut self, dt: f32) {
        let humans_present = self.players.values().any(|p| !p.is_bot && p.joined);
        if !humans_present {
            return;
        }

        self.pickup_spawn_timer -= dt;
        if self.pickup_spawn_timer <= 0.0 {
            self.pickup_spawn_timer = PICKUP_SPAWN_INTERVAL_SECS;
            if self.pickups.len() < MAX_ACTIVE_PICKUPS {
                let mut rng = rand::rng();
                let start = rng.random_range(0..PICKUP_SPAWN_POINTS.len());
                for offset in 0..PICKUP_SPAWN_POINTS.len() {
                    let (px, py) = PICKUP_SPAWN_POINTS[(start + offset) % PICKUP_SPAWN_POINTS.len()];
                    let occupied = self
                        .pickups
                        .iter()
                        .any(|pk| ((pk.x - px).powi(2) + (pk.y - py).powi(2)) < 48.0 * 48.0);
                    if !occupied {
                        let id = self.next_pickup_id;
                        self.next_pickup_id += 1;
                        let kind = if rng.random_bool(0.5) {
                            PickupKind::Heal
                        } else {
                            PickupKind::Overclock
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
                    match pk.kind {
                        PickupKind::Heal => {
                            p.hp = (p.hp + HEAL_AMOUNT).min(MAX_HP);
                            self.pending_effects.push(EffectEvent {
                                x: pk.x,
                                y: pk.y,
                                color: "#39ff14".to_string(),
                                kind: EffectKind::Pickup,
                                target_id: Some(pid),
                                value: HEAL_AMOUNT,
                            });
                        }
                        PickupKind::Overclock => {
                            p.rapid_fire_secs = OVERCLOCK_DURATION_SECS;
                            self.pending_effects.push(EffectEvent {
                                x: pk.x,
                                y: pk.y,
                                color: "#ffbe0b".to_string(),
                                kind: EffectKind::Pickup,
                                target_id: Some(pid),
                                value: 0,
                            });
                        }
                    }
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
            player.dash_cooldown = (player.dash_cooldown - dt).max(0.0);
            player.dash_timer = (player.dash_timer - dt).max(0.0);
            player.rapid_fire_secs = (player.rapid_fire_secs - dt).max(0.0);
            player.hit_flash_secs = (player.hit_flash_secs - dt).max(0.0);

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
                resolve_circle_obstacles(&mut player.x, &mut player.y, PLAYER_RADIUS);
            } else {
                let len_sq = dx * dx + dy * dy;
                if len_sq > 0.0 {
                    let inv_len = len_sq.sqrt().recip();
                    player.x += dx * inv_len * PLAYER_SPEED * dt;
                    player.y += dy * inv_len * PLAYER_SPEED * dt;
                    resolve_circle_obstacles(&mut player.x, &mut player.y, PLAYER_RADIUS);
                }
            }

            player.fire_cooldown = (player.fire_cooldown - dt).max(0.0);

            if player.input.shoot && player.fire_cooldown <= 0.0 {
                player.shield_secs = 0.0;
                player.fire_cooldown = if player.is_bot {
                    BOT_FIRE_COOLDOWN_SECS
                } else if player.rapid_fire_secs > 0.0 {
                    OVERCLOCK_FIRE_COOLDOWN_SECS
                } else {
                    FIRE_COOLDOWN_SECS
                };
                let dir_x = player.angle.cos();
                let dir_y = player.angle.sin();
                let muzzle_offset = PLAYER_RADIUS + BULLET_RADIUS + 4.0;
                let bullet_id = self.next_bullet_id;
                self.next_bullet_id += 1;
                spawn_bullets.push(Bullet {
                    id: bullet_id,
                    owner_id: player.id,
                    x: player.x + dir_x * muzzle_offset,
                    y: player.y + dir_y * muzzle_offset,
                    vx: dir_x * BULLET_SPEED,
                    vy: dir_y * BULLET_SPEED,
                    color: if player.rapid_fire_secs > 0.0 {
                        "#ffbe0b".to_string()
                    } else {
                        player.color.clone()
                    },
                    ttl: BULLET_MAX_LIFETIME_SECS,
                });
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
            }
        }

        self.bullets.extend(spawn_bullets);

        let hit_dist_sq = (PLAYER_RADIUS + BULLET_RADIUS).powi(2);
        let mut surviving_bullets = Vec::with_capacity(self.bullets.len());
        let mut hits: Vec<(u32, u32, f32, f32, String)> = Vec::new();

        for mut b in self.bullets.drain(..) {
            b.x += b.vx * dt;
            b.y += b.vy * dt;
            b.ttl -= dt;

            if b.ttl <= 0.0 {
                continue;
            }

            if b.x < 0.0 || b.x > ARENA_WIDTH || b.y < 0.0 || b.y > ARENA_HEIGHT {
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

            if OBSTACLES
                .iter()
                .any(|obs| circle_rect_overlap(b.x, b.y, BULLET_RADIUS, obs))
            {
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
                hits.push((b.owner_id, target_id, b.x, b.y, b.color));
            } else {
                surviving_bullets.push(b);
            }
        }

        self.bullets = surviving_bullets;

        for (owner_id, target_id, hx, hy, bullet_color) in hits {
            let mut victim_info: Option<(String, String, f32, f32)> = None;
            if let Some(target) = self.players.get_mut(&target_id) {
                if target.alive && target.shield_secs <= 0.0 {
                    target.hp -= BULLET_DAMAGE;
                    target.hit_flash_secs = 0.14;
                    self.pending_effects.push(EffectEvent {
                        x: hx,
                        y: hy,
                        color: bullet_color,
                        kind: EffectKind::Hit,
                        target_id: Some(target_id),
                        value: BULLET_DAMAGE,
                    });

                    if target.hp <= 0 {
                        target.hp = 0;
                        target.alive = false;
                        target.respawn_timer = RESPAWN_DELAY_SECS;
                        target.rapid_fire_secs = 0.0;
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
                if let Some(owner) = self.players.get_mut(&owner_id) {
                    owner.score += 1;
                    killer_info = Some((owner.name.clone(), owner.color.clone()));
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
            players,
            bullets,
            kill_feed,
            pickups,
            effects: self.pending_effects.clone(),
        }
    }
}

#[derive(Clone)]
struct AppState {
    world: Arc<Mutex<GameWorld>>,
    snapshot_tx: broadcast::Sender<String>,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let player_id = {
        let mut world = state.world.lock().expect("world mutex poisoned");
        world.add_player()
    };
    info!("Player {player_id} connected");

    let (mut sender, mut receiver) = socket.split();

    let welcome = ServerMsg::Welcome {
        id: player_id,
        arena_width: ARENA_WIDTH,
        arena_height: ARENA_HEIGHT,
    };
    if let Ok(json) = serde_json::to_string(&welcome) {
        if sender.send(Message::Text(json.into())).await.is_err() {
            state
                .world
                .lock()
                .expect("world mutex poisoned")
                .remove_player(player_id);
            return;
        }
    }

    let mut rx = state.snapshot_tx.subscribe();
    let send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Text(text) => {
                if let Ok(client_msg) = serde_json::from_str::<ClientMsg>(text.as_str()) {
                    let mut world = state.world.lock().expect("world mutex poisoned");
                    match client_msg {
                        ClientMsg::Join { name } => world.join_player(player_id, &name),
                        ClientMsg::Input(input) => world.set_input(player_id, input),
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    send_task.abort();
    state
        .world
        .lock()
        .expect("world mutex poisoned")
        .remove_player(player_id);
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

    let world = Arc::new(Mutex::new(GameWorld::new()));
    let (snapshot_tx, _) = broadcast::channel::<String>(64);

    let tick_world = Arc::clone(&world);
    let tick_tx = snapshot_tx.clone();
    tokio::spawn(async move {
        let dt = 1.0 / SERVER_TICK_HZ as f32;
        let mut interval = tokio::time::interval(Duration::from_millis(1000 / SERVER_TICK_HZ));
        loop {
            interval.tick().await;
            let snapshot_json = {
                let mut w = tick_world.lock().expect("world mutex poisoned");
                w.step(dt);
                serde_json::to_string(&w.snapshot()).ok()
            };
            if let Some(json) = snapshot_json {
                let _ = tick_tx.send(json);
            }
        }
    });

    let state = AppState { world, snapshot_tx };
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
    info!("Neon Breach server listening on http://127.0.0.1:{port}");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener");
    axum::serve(listener, app).await.expect("server error");
}
