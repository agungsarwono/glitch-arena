use shared::{
    next_upgrade_score, sanitize_nickname, BulletState, ClientMsg, EffectEvent, EffectKind,
    KillEvent, PickupKind, PickupState, PlayerInput, PlayerState, ServerMsg, StageId, ARENA_HEIGHT,
    ARENA_WIDTH, MAX_HP, PICKUP_RADIUS, PLASMA_SHIELD_AMOUNT, PLAYER_RADIUS,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    AudioContext, CanvasRenderingContext2d, CloseEvent, Document, ErrorEvent, HtmlButtonElement,
    HtmlCanvasElement, HtmlElement, HtmlInputElement, KeyboardEvent, MessageEvent, MouseEvent,
    OscillatorType, WebSocket, Window,
};

#[derive(Clone, Copy)]
struct RenderPlayer {
    x: f64,
    y: f64,
    angle: f64,
}

struct Particle {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    color: String,
    radius: f64,
    life: f64,
    max_life: f64,
}

struct ShockwaveRing {
    x: f64,
    y: f64,
    radius: f64,
    max_radius: f64,
    color: String,
    life: f64,
    max_life: f64,
}

struct Afterimage {
    x: f64,
    y: f64,
    color: String,
    life: f64,
    max_life: f64,
}

struct FloatingText {
    x: f64,
    y: f64,
    text: String,
    color: String,
    life: f64,
    max_life: f64,
}

struct SoundEngine {
    ctx: Option<AudioContext>,
    muted: bool,
}

impl SoundEngine {
    fn new() -> Self {
        Self {
            ctx: None,
            muted: false,
        }
    }

    fn ensure_init(&mut self) {
        if self.ctx.is_none() {
            self.ctx = AudioContext::new().ok();
        }
        if let Some(ctx) = &self.ctx {
            let _ = ctx.resume();
        }
    }

    fn play_tone(
        &self,
        freq_start: f32,
        freq_end: f32,
        duration_secs: f64,
        gain_peak: f32,
        osc_type: OscillatorType,
    ) {
        if self.muted {
            return;
        }
        let Some(ctx) = &self.ctx else {
            return;
        };
        let Ok(osc) = ctx.create_oscillator() else {
            return;
        };
        let Ok(gain) = ctx.create_gain() else {
            return;
        };

        osc.set_type(osc_type);
        let now = ctx.current_time();
        let end_time = now + duration_secs;

        let _ = osc
            .frequency()
            .set_value_at_time(freq_start.max(20.0), now);
        let _ = osc
            .frequency()
            .exponential_ramp_to_value_at_time(freq_end.max(20.0), end_time);

        let _ = gain.gain().set_value_at_time(gain_peak.max(0.001), now);
        let _ = gain
            .gain()
            .exponential_ramp_to_value_at_time(0.0001, end_time);

        let _ = osc.connect_with_audio_node(&gain);
        let _ = gain.connect_with_audio_node(&ctx.destination());
        let _ = osc.start();
        let _ = osc.stop_with_when(end_time);
    }

    fn play_shoot(&self) {
        self.play_tone(780.0, 210.0, 0.08, 0.08, OscillatorType::Sawtooth);
    }

    fn play_hit_self(&self) {
        self.play_tone(190.0, 55.0, 0.14, 0.18, OscillatorType::Square);
    }

    fn play_hit_confirm(&self) {
        self.play_tone(960.0, 480.0, 0.06, 0.07, OscillatorType::Triangle);
    }

    fn play_kill(&self) {
        self.play_tone(280.0, 42.0, 0.28, 0.2, OscillatorType::Sawtooth);
    }

    fn play_dash(&self) {
        self.play_tone(320.0, 900.0, 0.11, 0.09, OscillatorType::Sine);
    }

    fn play_pickup(&self) {
        self.play_tone(520.0, 1180.0, 0.16, 0.11, OscillatorType::Triangle);
    }
}

struct ClientState {
    my_id: Option<u32>,
    connected: bool,
    joined: bool,
    selected_stage: StageId,
    current_stage: StageId,
    input: PlayerInput,
    last_sent_input: PlayerInput,
    last_send_ms: f64,
    last_frame_ms: f64,
    last_afterimage_ms: f64,
    mouse_x: f64,
    mouse_y: f64,
    camera_x: f64,
    camera_y: f64,
    players: Vec<PlayerState>,
    bullets: Vec<BulletState>,
    pickups: Vec<PickupState>,
    kill_feed: Vec<KillEvent>,
    pending_effects: Vec<EffectEvent>,
    render_players: HashMap<u32, RenderPlayer>,
    render_bullets: HashMap<u32, (f64, f64)>,
    prev_bullets: HashMap<u32, (f64, f64)>,
    seen_bullets: HashSet<u32>,
    particles: Vec<Particle>,
    rings: Vec<ShockwaveRing>,
    afterimages: Vec<Afterimage>,
    floating_texts: Vec<FloatingText>,
    shake_intensity: f64,
    damage_vignette: f64,
    rng_state: u32,
    sound: SoundEngine,
    ui_dirty: bool,
    ws: Option<WebSocket>,
}

impl ClientState {
    fn new() -> Self {
        Self {
            my_id: None,
            connected: false,
            joined: false,
            selected_stage: StageId::NeonCyber,
            current_stage: StageId::NeonCyber,
            input: PlayerInput::default(),
            last_sent_input: PlayerInput::default(),
            last_send_ms: 0.0,
            last_frame_ms: 0.0,
            last_afterimage_ms: 0.0,
            mouse_x: 400.0,
            mouse_y: 300.0,
            camera_x: ARENA_WIDTH as f64 * 0.5,
            camera_y: ARENA_HEIGHT as f64 * 0.5,
            players: Vec::new(),
            bullets: Vec::new(),
            pickups: Vec::new(),
            kill_feed: Vec::new(),
            pending_effects: Vec::new(),
            render_players: HashMap::new(),
            render_bullets: HashMap::new(),
            prev_bullets: HashMap::new(),
            seen_bullets: HashSet::new(),
            particles: Vec::new(),
            rings: Vec::new(),
            afterimages: Vec::new(),
            floating_texts: Vec::new(),
            shake_intensity: 0.0,
            damage_vignette: 0.0,
            rng_state: 0x9e37_79b9,
            sound: SoundEngine::new(),
            ui_dirty: true,
            ws: None,
        }
    }

    fn clear_arena_visuals(&mut self) {
        self.players.clear();
        self.bullets.clear();
        self.pickups.clear();
        self.kill_feed.clear();
        self.pending_effects.clear();
        self.render_players.clear();
        self.render_bullets.clear();
        self.prev_bullets.clear();
        self.seen_bullets.clear();
        self.particles.clear();
        self.rings.clear();
        self.afterimages.clear();
        self.floating_texts.clear();
        self.shake_intensity = 0.0;
        self.damage_vignette = 0.0;
        self.ui_dirty = true;
    }

    fn next_rand(&mut self) -> f64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x as f64) / (u32::MAX as f64)
    }

    fn spawn_burst(&mut self, x: f64, y: f64, color: &str, count: usize, speed_max: f64, life: f64) {
        for i in 0..count {
            if self.particles.len() >= 400 {
                break;
            }
            let angle = self.next_rand() * PI * 2.0;
            let speed = 50.0 + self.next_rand() * speed_max;
            let radius = 2.0 + self.next_rand() * 2.6;
            let p_color = if i % 4 == 0 {
                "#ffffff".to_string()
            } else {
                color.to_string()
            };
            self.particles.push(Particle {
                x,
                y,
                vx: angle.cos() * speed,
                vy: angle.sin() * speed,
                color: p_color,
                radius,
                life,
                max_life: life,
            });
        }
    }
}

fn build_ws_url(window: &Window) -> Result<String, JsValue> {
    let location = window.location();
    let protocol = location.protocol()?;
    let host = location.host()?;
    let ws_proto = if protocol == "https:" { "wss" } else { "ws" };
    Ok(format!("{ws_proto}://{host}/ws"))
}

fn send_client_msg(state: &ClientState, msg: &ClientMsg) {
    if !state.connected {
        return;
    }
    if let Some(ws) = &state.ws {
        if ws.ready_state() == WebSocket::OPEN {
            if let Ok(json) = serde_json::to_string(msg) {
                let _ = ws.send_with_str(&json);
            }
        }
    }
}

const NICKNAME_STORAGE_KEY: &str = "neon_breach_nickname";

fn set_status_text(doc: &Document, text: &str, online: bool) {
    if let Some(el) = doc.get_element_by_id("hud-status") {
        el.set_text_content(Some(text));
        if online {
            let _ = el.class_list().remove_1("offline");
        } else {
            let _ = el.class_list().add_1("offline");
        }
    }
}

fn set_join_button_state(doc: &Document, enabled: bool, label: &str) {
    if let Some(btn) = doc
        .get_element_by_id("join-btn")
        .and_then(|el| el.dyn_into::<HtmlButtonElement>().ok())
    {
        btn.set_disabled(!enabled);
        btn.set_text_content(Some(label));
    }
}

fn set_join_error(doc: &Document, msg: &str) {
    if let Some(el) = doc.get_element_by_id("join-error") {
        el.set_text_content(Some(msg));
    }
}

fn load_saved_nickname(window: &Window, doc: &Document) {
    let saved = window
        .local_storage()
        .ok()
        .flatten()
        .and_then(|storage| storage.get_item(NICKNAME_STORAGE_KEY).ok().flatten())
        .map(|s| sanitize_nickname(&s))
        .unwrap_or_default();

    if !saved.is_empty() {
        if let Some(input) = doc
            .get_element_by_id("name-input")
            .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
        {
            input.set_value(&saved);
        }
    }
}

fn save_nickname(window: &Window, name: &str) {
    if let Ok(Some(storage)) = window.local_storage() {
        let _ = storage.set_item(NICKNAME_STORAGE_KEY, name);
    }
}

fn select_stage_ui(state: &Rc<RefCell<ClientState>>, doc: &Document, stage: StageId) {
    state.borrow_mut().selected_stage = stage;
    let pairs = [
        ("stage-cyber", StageId::NeonCyber),
        ("stage-ww2", StageId::Frontline1944),
        ("stage-pixel", StageId::ArcanePixel),
    ];
    for (id, st) in pairs {
        if let Some(el) = doc.get_element_by_id(id) {
            if st == stage {
                let _ = el.class_list().add_1("selected");
            } else {
                let _ = el.class_list().remove_1("selected");
            }
        }
    }
}

fn open_stage_menu(state: &Rc<RefCell<ClientState>>, doc: &Document) {
    {
        let mut s = state.borrow_mut();
        s.joined = false;
        s.input.up = false;
        s.input.down = false;
        s.input.left = false;
        s.input.right = false;
        s.input.shoot = false;
        s.input.dash = false;
    }
    if let Some(overlay) = doc.get_element_by_id("join-overlay") {
        let _ = overlay.class_list().remove_1("hidden");
    }
    if let Some(canvas) = doc.get_element_by_id("game-canvas") {
        let _ = canvas.class_list().remove_1("in-game");
    }
    if let Some(input) = doc
        .get_element_by_id("name-input")
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
    {
        let _ = input.focus();
    }
}

fn connect_websocket(state: Rc<RefCell<ClientState>>, window: &Window, doc: Document) {
    let url = match build_ws_url(window) {
        Ok(u) => u,
        Err(err) => {
            web_sys::console::error_1(&err);
            return;
        }
    };

    let ws = match WebSocket::new(&url) {
        Ok(ws) => ws,
        Err(err) => {
            web_sys::console::error_1(&err);
            set_status_text(&doc, "FAILED", false);
            return;
        }
    };

    {
        let mut s = state.borrow_mut();
        s.ws = Some(ws.clone());
    }

    let state_open = Rc::clone(&state);
    let doc_open = doc.clone();
    let onopen = Closure::<dyn FnMut()>::new(move || {
        state_open.borrow_mut().connected = true;
        set_status_text(&doc_open, "ONLINE", true);
        set_join_button_state(&doc_open, true, "MASUK ARENA");
        set_join_error(&doc_open, "");
    });
    ws.set_onopen(Some(onopen.as_ref().unchecked_ref()));
    onopen.forget();

    let state_msg = Rc::clone(&state);
    let onmessage = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        if let Some(text) = e.data().as_string() {
            if let Ok(msg) = serde_json::from_str::<ServerMsg>(&text) {
                let mut s = state_msg.borrow_mut();
                match msg {
                    ServerMsg::Welcome { id, .. } => {
                        s.my_id = Some(id);
                    }
                    ServerMsg::Snapshot {
                        stage,
                        players,
                        bullets,
                        kill_feed,
                        pickups,
                        effects,
                    } => {
                        s.current_stage = stage;
                        s.players = players;
                        s.bullets = bullets;
                        s.kill_feed = kill_feed;
                        s.pickups = pickups;
                        s.pending_effects.extend(effects);
                        s.ui_dirty = true;
                    }
                }
            }
        }
    });
    ws.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
    onmessage.forget();

    let state_close = Rc::clone(&state);
    let doc_close = doc.clone();
    let onclose = Closure::<dyn FnMut(CloseEvent)>::new(move |_e: CloseEvent| {
        state_close.borrow_mut().connected = false;
        set_status_text(&doc_close, "DISCONNECTED", false);
        set_join_button_state(&doc_close, false, "DISCONNECTED");
    });
    ws.set_onclose(Some(onclose.as_ref().unchecked_ref()));
    onclose.forget();

    let doc_err = doc;
    let onerror = Closure::<dyn FnMut(ErrorEvent)>::new(move |_e: ErrorEvent| {
        set_status_text(&doc_err, "ERROR", false);
    });
    ws.set_onerror(Some(onerror.as_ref().unchecked_ref()));
    onerror.forget();
}

fn trigger_join(state: &Rc<RefCell<ClientState>>, window: &Window, doc: &Document) {
    let mut s = state.borrow_mut();
    s.sound.ensure_init();
    if !s.connected {
        set_join_error(doc, "Sedang menyambung ke server...");
        return;
    }

    let input_el = doc
        .get_element_by_id("name-input")
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok());
    let raw_name = input_el.as_ref().map(|el| el.value()).unwrap_or_default();
    let name = sanitize_nickname(&raw_name);

    if name.chars().count() < 2 {
        set_join_error(doc, "Nickname minimal 2 karakter");
        if let Some(el) = input_el {
            let _ = el.focus();
        }
        return;
    }

    set_join_error(doc, "");
    save_nickname(window, &name);

    let stage = s.selected_stage;
    s.clear_arena_visuals();
    s.current_stage = stage;
    s.joined = true;

    if let Some(hud_name) = doc.get_element_by_id("hud-name") {
        hud_name.set_text_content(Some(&name));
    }
    if let Some(hud_stage) = doc.get_element_by_id("hud-stage") {
        hud_stage.set_text_content(Some(stage.display_name()));
    }

    send_client_msg(&s, &ClientMsg::Join { name, stage });

    if let Some(overlay) = doc.get_element_by_id("join-overlay") {
        let _ = overlay.class_list().add_1("hidden");
    }
    if let Some(canvas) = doc.get_element_by_id("game-canvas") {
        let _ = canvas.class_list().add_1("in-game");
    }
}

fn update_movement_key(input: &mut PlayerInput, code: &str, pressed: bool) -> bool {
    match code {
        "KeyW" | "ArrowUp" => {
            input.up = pressed;
            true
        }
        "KeyS" | "ArrowDown" => {
            input.down = pressed;
            true
        }
        "KeyA" | "ArrowLeft" => {
            input.left = pressed;
            true
        }
        "KeyD" | "ArrowRight" => {
            input.right = pressed;
            true
        }
        "Space" | "ShiftLeft" | "ShiftRight" => {
            input.dash = pressed;
            true
        }
        _ => false,
    }
}

fn setup_events(
    state: Rc<RefCell<ClientState>>,
    window: &Window,
    doc: &Document,
    canvas: &HtmlCanvasElement,
) {
    let stage_cards = [
        ("stage-cyber", StageId::NeonCyber),
        ("stage-ww2", StageId::Frontline1944),
        ("stage-pixel", StageId::ArcanePixel),
    ];
    for (id, stage) in stage_cards {
        if let Some(card) = doc
            .get_element_by_id(id)
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
        {
            let state_st = Rc::clone(&state);
            let doc_st = doc.clone();
            let onclick = Closure::<dyn FnMut()>::new(move || {
                select_stage_ui(&state_st, &doc_st, stage);
            });
            card.set_onclick(Some(onclick.as_ref().unchecked_ref()));
            onclick.forget();
        }
    }

    if let Some(btn) = doc
        .get_element_by_id("join-btn")
        .and_then(|el| el.dyn_into::<HtmlButtonElement>().ok())
    {
        let state_btn = Rc::clone(&state);
        let win_btn = window.clone();
        let doc_btn = doc.clone();
        let onclick = Closure::<dyn FnMut()>::new(move || {
            trigger_join(&state_btn, &win_btn, &doc_btn);
        });
        btn.set_onclick(Some(onclick.as_ref().unchecked_ref()));
        onclick.forget();
    }

    if let Some(name_input) = doc
        .get_element_by_id("name-input")
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
    {
        let state_enter = Rc::clone(&state);
        let win_enter = window.clone();
        let doc_enter = doc.clone();
        let onkeydown = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
            if e.key() == "Enter" {
                e.prevent_default();
                trigger_join(&state_enter, &win_enter, &doc_enter);
            }
        });
        let _ = name_input.add_event_listener_with_callback(
            "keydown",
            onkeydown.as_ref().unchecked_ref(),
        );
        onkeydown.forget();
    }

    let state_kd = Rc::clone(&state);
    let doc_kd = doc.clone();
    let onkeydown = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
        if e.code() == "Escape" && state_kd.borrow().joined {
            e.prevent_default();
            open_stage_menu(&state_kd, &doc_kd);
            return;
        }
        let mut s = state_kd.borrow_mut();
        if !s.joined {
            return;
        }
        s.sound.ensure_init();
        if e.code() == "KeyM" {
            s.sound.muted = !s.sound.muted;
            if let Some(audio_el) = doc_kd.get_element_by_id("hud-audio") {
                audio_el.set_text_content(Some(if s.sound.muted { "MUTED" } else { "ON" }));
            }
            return;
        }
        if update_movement_key(&mut s.input, &e.code(), true) {
            e.prevent_default();
        }
    });
    let _ = window.add_event_listener_with_callback("keydown", onkeydown.as_ref().unchecked_ref());
    onkeydown.forget();

    let state_ku = Rc::clone(&state);
    let onkeyup = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
        let mut s = state_ku.borrow_mut();
        update_movement_key(&mut s.input, &e.code(), false);
    });
    let _ = window.add_event_listener_with_callback("keyup", onkeyup.as_ref().unchecked_ref());
    onkeyup.forget();

    let state_blur = Rc::clone(&state);
    let onblur = Closure::<dyn FnMut()>::new(move || {
        let mut s = state_blur.borrow_mut();
        s.input.up = false;
        s.input.down = false;
        s.input.left = false;
        s.input.right = false;
        s.input.shoot = false;
        s.input.dash = false;
    });
    let _ = window.add_event_listener_with_callback("blur", onblur.as_ref().unchecked_ref());
    onblur.forget();

    let state_mm = Rc::clone(&state);
    let canvas_mm = canvas.clone();
    let onmousemove = Closure::<dyn FnMut(MouseEvent)>::new(move |e: MouseEvent| {
        let rect = canvas_mm.get_bounding_client_rect();
        let mut s = state_mm.borrow_mut();
        s.mouse_x = e.client_x() as f64 - rect.left();
        s.mouse_y = e.client_y() as f64 - rect.top();
    });
    let _ = window.add_event_listener_with_callback(
        "mousemove",
        onmousemove.as_ref().unchecked_ref(),
    );
    onmousemove.forget();

    let state_md = Rc::clone(&state);
    let onmousedown = Closure::<dyn FnMut(MouseEvent)>::new(move |e: MouseEvent| {
        if e.button() == 0 {
            let mut s = state_md.borrow_mut();
            s.sound.ensure_init();
            if s.joined {
                s.input.shoot = true;
            }
        }
    });
    let _ = window.add_event_listener_with_callback(
        "mousedown",
        onmousedown.as_ref().unchecked_ref(),
    );
    onmousedown.forget();

    let state_mu = Rc::clone(&state);
    let onmouseup = Closure::<dyn FnMut(MouseEvent)>::new(move |e: MouseEvent| {
        if e.button() == 0 {
            state_mu.borrow_mut().input.shoot = false;
        }
    });
    let _ = window.add_event_listener_with_callback("mouseup", onmouseup.as_ref().unchecked_ref());
    onmouseup.forget();
}

fn lerp_angle(a: f64, b: f64, t: f64) -> f64 {
    let diff = (b - a + PI).rem_euclid(2.0 * PI) - PI;
    a + diff * t
}

fn update_interpolation(state: &mut ClientState, dt: f64, now_ms: f64) {
    let alpha_p = 1.0 - (-18.0 * dt).exp();
    let mut active_players = HashSet::with_capacity(state.players.len());

    let mut dash_afterimages = Vec::new();
    for p in &state.players {
        active_players.insert(p.id);
        let tx = p.x as f64;
        let ty = p.y as f64;
        let ta = p.angle as f64;

        match state.render_players.get_mut(&p.id) {
            Some(rp) if p.alive => {
                let dist_sq = (tx - rp.x).powi(2) + (ty - rp.y).powi(2);
                if dist_sq > 180.0 * 180.0 {
                    rp.x = tx;
                    rp.y = ty;
                    rp.angle = ta;
                } else {
                    rp.x += (tx - rp.x) * alpha_p;
                    rp.y += (ty - rp.y) * alpha_p;
                    rp.angle = lerp_angle(rp.angle, ta, alpha_p);
                }
            }
            _ => {
                state.render_players.insert(
                    p.id,
                    RenderPlayer {
                        x: tx,
                        y: ty,
                        angle: ta,
                    },
                );
            }
        }

        if p.alive && p.dash_active && (now_ms - state.last_afterimage_ms) >= 28.0 {
            if let Some(rp) = state.render_players.get(&p.id) {
                dash_afterimages.push(Afterimage {
                    x: rp.x,
                    y: rp.y,
                    color: p.color.clone(),
                    life: 0.22,
                    max_life: 0.22,
                });
            }
        }
    }
    if !dash_afterimages.is_empty() {
        state.last_afterimage_ms = now_ms;
        state.afterimages.extend(dash_afterimages);
    }
    state
        .render_players
        .retain(|id, _| active_players.contains(id));

    let alpha_b = 1.0 - (-28.0 * dt).exp();
    let mut active_bullets = HashSet::with_capacity(state.bullets.len());
    let mut new_my_shots = Vec::new();

    for b in &state.bullets {
        active_bullets.insert(b.id);
        let tx = b.x as f64;
        let ty = b.y as f64;

        if !state.seen_bullets.contains(&b.id) {
            state.seen_bullets.insert(b.id);
            if Some(b.owner_id) == state.my_id {
                new_my_shots.push((tx, ty, b.color.clone()));
            }
        }

        match state.render_bullets.get_mut(&b.id) {
            Some((rx, ry)) => {
                state.prev_bullets.insert(b.id, (*rx, *ry));
                let dist_sq = (tx - *rx).powi(2) + (ty - *ry).powi(2);
                if dist_sq > 140.0 * 140.0 {
                    *rx = tx;
                    *ry = ty;
                } else {
                    *rx += (tx - *rx) * alpha_b;
                    *ry += (ty - *ry) * alpha_b;
                }
            }
            None => {
                state.render_bullets.insert(b.id, (tx, ty));
                state.prev_bullets.insert(b.id, (tx, ty));
            }
        }
    }
    state
        .render_bullets
        .retain(|id, _| active_bullets.contains(id));
    state
        .prev_bullets
        .retain(|id, _| active_bullets.contains(id));
    state.seen_bullets.retain(|id| active_bullets.contains(id));

    if !new_my_shots.is_empty() {
        state.sound.play_shoot();
        for (sx, sy, color) in new_my_shots {
            state.spawn_burst(sx, sy, &color, 4, 120.0, 0.16);
        }
    }
}

fn process_effects_and_particles(state: &mut ClientState, dt: f64) {
    let effects: Vec<EffectEvent> = state.pending_effects.drain(..).collect();
    let my_id = state.my_id;
    let cam_x = state.camera_x;
    let cam_y = state.camera_y;
    let stage = state.current_stage;

    for ev in effects {
        let ex = ev.x as f64;
        let ey = ev.y as f64;
        let near_cam = (ex - cam_x).powi(2) + (ey - cam_y).powi(2) < 900.0 * 900.0;

        match ev.kind {
            EffectKind::Hit => {
                state.spawn_burst(ex, ey, &ev.color, 14, 240.0, 0.34);
                state.rings.push(ShockwaveRing {
                    x: ex,
                    y: ey,
                    radius: 8.0,
                    max_radius: 42.0,
                    color: ev.color.clone(),
                    life: 0.24,
                    max_life: 0.24,
                });
                if ev.value > 0 {
                    state.floating_texts.push(FloatingText {
                        x: ex,
                        y: ey - 16.0,
                        text: format!("-{}", ev.value),
                        color: if stage == StageId::Frontline1944 {
                            "#fde047".to_string()
                        } else {
                            "#ff2a85".to_string()
                        },
                        life: 0.75,
                        max_life: 0.75,
                    });
                }
                if ev.target_id == my_id && my_id.is_some() {
                    state.damage_vignette = 0.65;
                    state.shake_intensity = state.shake_intensity.max(10.0);
                    state.sound.play_hit_self();
                } else if near_cam {
                    state.shake_intensity = state.shake_intensity.max(3.5);
                    state.sound.play_hit_confirm();
                }
            }
            EffectKind::Kill => {
                state.spawn_burst(ex, ey, &ev.color, 32, 340.0, 0.55);
                state.rings.push(ShockwaveRing {
                    x: ex,
                    y: ey,
                    radius: 10.0,
                    max_radius: 75.0,
                    color: ev.color.clone(),
                    life: 0.36,
                    max_life: 0.36,
                });
                state.rings.push(ShockwaveRing {
                    x: ex,
                    y: ey,
                    radius: 14.0,
                    max_radius: 110.0,
                    color: "#ffffff".to_string(),
                    life: 0.45,
                    max_life: 0.45,
                });
                let kill_label = match stage {
                    StageId::NeonCyber => "ELIMINATED!",
                    StageId::Frontline1944 => "DOWN!",
                    StageId::ArcanePixel => "VANQUISHED!",
                };
                state.floating_texts.push(FloatingText {
                    x: ex,
                    y: ey - 24.0,
                    text: kill_label.to_string(),
                    color: ev.color,
                    life: 1.0,
                    max_life: 1.0,
                });
                if near_cam {
                    state.shake_intensity = state.shake_intensity.max(12.0);
                    state.sound.play_kill();
                }
            }
            EffectKind::Dash => {
                state.spawn_burst(ex, ey, &ev.color, 10, 180.0, 0.26);
                state.rings.push(ShockwaveRing {
                    x: ex,
                    y: ey,
                    radius: 8.0,
                    max_radius: 36.0,
                    color: ev.color,
                    life: 0.22,
                    max_life: 0.22,
                });
                if ev.target_id == my_id || near_cam {
                    state.sound.play_dash();
                }
            }
            EffectKind::Pickup => {
                state.spawn_burst(ex, ey, &ev.color, 16, 200.0, 0.40);
                state.rings.push(ShockwaveRing {
                    x: ex,
                    y: ey,
                    radius: 10.0,
                    max_radius: 52.0,
                    color: ev.color.clone(),
                    life: 0.32,
                    max_life: 0.32,
                });
                let label = match ev.value {
                    1 => "OVERCLOCK!".to_string(),
                    2 => "HEAVY MG!".to_string(),
                    3 => "HASTE POTION!".to_string(),
                    4 => "ARCANE BOUNCE!".to_string(),
                    v if ev.color == "#00f5ff" => format!("+{v} ARMOR"),
                    v => format!("+{v} HP"),
                };
                state.floating_texts.push(FloatingText {
                    x: ex,
                    y: ey - 18.0,
                    text: label,
                    color: ev.color,
                    life: 0.9,
                    max_life: 0.9,
                });
                if ev.target_id == my_id && my_id.is_some() {
                    state.sound.play_pickup();
                }
            }
            EffectKind::WallSpark => {
                state.spawn_burst(ex, ey, &ev.color, 6, 150.0, 0.20);
            }
            EffectKind::LevelUp => {
                state.spawn_burst(ex, ey, "#facc15", 24, 280.0, 0.50);
                state.rings.push(ShockwaveRing {
                    x: ex,
                    y: ey,
                    radius: 10.0,
                    max_radius: 58.0,
                    color: "#facc15".to_string(),
                    life: 0.34,
                    max_life: 0.34,
                });
                state.rings.push(ShockwaveRing {
                    x: ex,
                    y: ey,
                    radius: 14.0,
                    max_radius: 92.0,
                    color: "#ffffff".to_string(),
                    life: 0.44,
                    max_life: 0.44,
                });
                state.floating_texts.push(FloatingText {
                    x: ex,
                    y: ey - 24.0,
                    text: format!("WEAPON LV.{}!", ev.value),
                    color: "#facc15".to_string(),
                    life: 1.1,
                    max_life: 1.1,
                });
                if ev.target_id == my_id && my_id.is_some() {
                    state.sound.play_pickup();
                }
            }
        }
    }

    for p in &mut state.particles {
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        p.vx *= 1.0 - (4.5 * dt).min(0.9);
        p.vy *= 1.0 - (4.5 * dt).min(0.9);
        p.life -= dt;
    }
    state.particles.retain(|p| p.life > 0.0);

    for ring in &mut state.rings {
        ring.life -= dt;
        let t = 1.0 - (ring.life / ring.max_life).clamp(0.0, 1.0);
        ring.radius = 8.0 + (ring.max_radius - 8.0) * t;
    }
    state.rings.retain(|r| r.life > 0.0);

    for img in &mut state.afterimages {
        img.life -= dt;
    }
    state.afterimages.retain(|img| img.life > 0.0);

    for ft in &mut state.floating_texts {
        ft.y -= 38.0 * dt;
        ft.life -= dt;
    }
    state.floating_texts.retain(|ft| ft.life > 0.0);

    state.shake_intensity = (state.shake_intensity - 28.0 * dt).max(0.0);
    state.damage_vignette = (state.damage_vignette - 1.8 * dt).max(0.0);
}

fn draw_arena_floor(ctx: &CanvasRenderingContext2d, stage: StageId) {
    ctx.set_shadow_blur(0.0);
    match stage {
        StageId::NeonCyber => {
            ctx.set_stroke_style_str("rgba(0, 245, 255, 0.08)");
            ctx.set_line_width(1.0);
            let step = 80.0;
            let mut x = 0.0;
            while x <= ARENA_WIDTH as f64 {
                ctx.begin_path();
                ctx.move_to(x, 0.0);
                ctx.line_to(x, ARENA_HEIGHT as f64);
                ctx.stroke();
                x += step;
            }
            let mut y = 0.0;
            while y <= ARENA_HEIGHT as f64 {
                ctx.begin_path();
                ctx.move_to(0.0, y);
                ctx.line_to(ARENA_WIDTH as f64, y);
                ctx.stroke();
                y += step;
            }
            ctx.save();
            ctx.set_stroke_style_str("#00f5ff");
            ctx.set_shadow_color("#00f5ff");
            ctx.set_shadow_blur(14.0);
            ctx.set_line_width(3.0);
            ctx.stroke_rect(0.0, 0.0, ARENA_WIDTH as f64, ARENA_HEIGHT as f64);
            ctx.restore();
        }
        StageId::Frontline1944 => {
            // Cartoonist olive battlefield floor + dirt patches + grass tufts + comic border
            ctx.set_fill_style_str("#566840");
            ctx.fill_rect(0.0, 0.0, ARENA_WIDTH as f64, ARENA_HEIGHT as f64);

            // Subtle comic battlefield terrain patches
            ctx.set_fill_style_str("#695b3f");
            let dirt_patches = [
                (220.0, 180.0, 95.0, 52.0),
                (1320.0, 210.0, 110.0, 58.0),
                (780.0, 480.0, 260.0, 210.0),
                (310.0, 790.0, 120.0, 62.0),
                (1210.0, 780.0, 105.0, 55.0),
            ];
            for (px, py, rw, rh) in dirt_patches {
                ctx.fill_rect(px, py, rw, rh);
            }

            // Comic grass tuft accents
            ctx.set_stroke_style_str("#3c4c2a");
            ctx.set_line_width(2.0);
            let mut gx = 90.0;
            while gx < ARENA_WIDTH as f64 - 60.0 {
                let mut gy = 90.0;
                while gy < ARENA_HEIGHT as f64 - 60.0 {
                    ctx.begin_path();
                    ctx.move_to(gx - 5.0, gy + 3.0);
                    ctx.line_to(gx, gy - 5.0);
                    ctx.line_to(gx + 5.0, gy + 3.0);
                    ctx.stroke();
                    gy += 180.0;
                }
                gx += 210.0;
            }

            // Thick comic trench border
            ctx.set_stroke_style_str("#7c542b");
            ctx.set_line_width(10.0);
            ctx.stroke_rect(0.0, 0.0, ARENA_WIDTH as f64, ARENA_HEIGHT as f64);
            ctx.set_stroke_style_str("#181818");
            ctx.set_line_width(4.0);
            ctx.stroke_rect(0.0, 0.0, ARENA_WIDTH as f64, ARENA_HEIGHT as f64);
        }
        StageId::ArcanePixel => {
            // 8-bit retro stone dungeon tile floor
            ctx.set_fill_style_str("#1b1829");
            ctx.fill_rect(0.0, 0.0, ARENA_WIDTH as f64, ARENA_HEIGHT as f64);

            let tile = 64.0;
            let mut tx = 0;
            while (tx as f64) * tile < ARENA_WIDTH as f64 {
                let mut ty = 0;
                while (ty as f64) * tile < ARENA_HEIGHT as f64 {
                    let x = tx as f64 * tile;
                    let y = ty as f64 * tile;
                    if (tx + ty) % 2 == 0 {
                        ctx.set_fill_style_str("#231f36");
                        ctx.fill_rect(x + 2.0, y + 2.0, tile - 4.0, tile - 4.0);
                    }
                    // Tiny pixel crack detail
                    if (tx * 7 + ty * 13) % 5 == 0 {
                        ctx.set_fill_style_str("#131020");
                        ctx.fill_rect(x + 16.0, y + 20.0, 12.0, 4.0);
                        ctx.fill_rect(x + 24.0, y + 24.0, 4.0, 8.0);
                    }
                    ty += 1;
                }
                tx += 1;
            }

            // Pixel castle perimeter wall
            ctx.set_stroke_style_str("#4b436e");
            ctx.set_line_width(8.0);
            ctx.stroke_rect(0.0, 0.0, ARENA_WIDTH as f64, ARENA_HEIGHT as f64);
            ctx.set_stroke_style_str("#0d0b14");
            ctx.set_line_width(3.0);
            ctx.stroke_rect(4.0, 4.0, ARENA_WIDTH as f64 - 8.0, ARENA_HEIGHT as f64 - 8.0);
        }
    }
}

fn draw_obstacles(ctx: &CanvasRenderingContext2d, stage: StageId, now_ms: f64) {
    ctx.set_shadow_blur(0.0);
    match stage {
        StageId::NeonCyber => {
            ctx.save();
            ctx.set_fill_style_str("rgba(15, 23, 42, 0.92)");
            ctx.set_stroke_style_str("#ff2a85");
            ctx.set_shadow_color("#ff2a85");
            ctx.set_shadow_blur(12.0);
            ctx.set_line_width(2.0);
            for obs in stage.obstacles() {
                ctx.fill_rect(obs.x as f64, obs.y as f64, obs.w as f64, obs.h as f64);
                ctx.stroke_rect(obs.x as f64, obs.y as f64, obs.w as f64, obs.h as f64);
            }
            ctx.restore();
        }
        StageId::Frontline1944 => {
            for (idx, obs) in stage.obstacles().iter().enumerate() {
                let ox = obs.x as f64;
                let oy = obs.y as f64;
                let ow = obs.w as f64;
                let oh = obs.h as f64;

                if idx == 0 || ow < 60.0 {
                    // Cartoon Wooden Ammo Crates / Barricades
                    ctx.set_fill_style_str("#9c6631");
                    ctx.fill_rect(ox, oy, ow, oh);
                    ctx.set_fill_style_str("#b77d42");
                    ctx.fill_rect(ox + 4.0, oy + 4.0, ow - 8.0, 8.0);

                    ctx.set_stroke_style_str("#69411b");
                    ctx.set_line_width(2.5);
                    ctx.begin_path();
                    ctx.move_to(ox + 6.0, oy + 6.0);
                    ctx.line_to(ox + ow - 6.0, oy + oh - 6.0);
                    ctx.move_to(ox + ow - 6.0, oy + 6.0);
                    ctx.line_to(ox + 6.0, oy + oh - 6.0);
                    ctx.stroke();

                    ctx.set_stroke_style_str("#181818");
                    ctx.set_line_width(3.0);
                    ctx.stroke_rect(ox, oy, ow, oh);
                } else {
                    // Cartoon Stacked Sandbag Barriers
                    ctx.set_fill_style_str("#c9b382");
                    ctx.fill_rect(ox, oy, ow, oh);
                    ctx.set_fill_style_str("#ab9464");
                    ctx.fill_rect(ox, oy + oh * 0.55, ow, oh * 0.45);

                    ctx.set_stroke_style_str("#181818");
                    ctx.set_line_width(2.5);
                    ctx.stroke_rect(ox, oy, ow, oh);

                    let seg = 35.0;
                    let mut sx = ox + seg;
                    while sx < ox + ow - 8.0 {
                        ctx.begin_path();
                        ctx.move_to(sx, oy);
                        ctx.line_to(sx, oy + oh);
                        ctx.stroke();
                        sx += seg;
                    }
                }
            }
        }
        StageId::ArcanePixel => {
            let torch_flicker = ((now_ms * 0.01).sin() > 0.0) as i32;
            for (idx, obs) in stage.obstacles().iter().enumerate() {
                let ox = obs.x as f64;
                let oy = obs.y as f64;
                let ow = obs.w as f64;
                let oh = obs.h as f64;

                // 8-bit dungeon stone masonry wall
                ctx.set_fill_style_str("#3d3559");
                ctx.fill_rect(ox, oy, ow, oh);

                // Top-left bevel highlight & bottom-right pixel shadow
                ctx.set_fill_style_str("#6d6399");
                ctx.fill_rect(ox, oy, ow, 4.0);
                ctx.fill_rect(ox, oy, 4.0, oh);
                ctx.set_fill_style_str("#1b162b");
                ctx.fill_rect(ox, oy + oh - 4.0, ow, 4.0);
                ctx.fill_rect(ox + ow - 4.0, oy, 4.0, oh);

                // Pixel brick seams
                ctx.set_fill_style_str("#29233d");
                let mut bx = ox + 28.0;
                while bx < ox + ow - 8.0 {
                    ctx.fill_rect(bx, oy + 4.0, 4.0, oh - 8.0);
                    bx += 32.0;
                }
                let mut by = oy + 24.0;
                while by < oy + oh - 8.0 {
                    ctx.fill_rect(ox + 4.0, by, ow - 8.0, 4.0);
                    by += 28.0;
                }

                // Pixel outline
                ctx.set_stroke_style_str("#0d0b14");
                ctx.set_line_width(3.0);
                ctx.stroke_rect(ox, oy, ow, oh);

                // Pixel torches on vertical gate walls
                if idx >= 4 {
                    let tx = ox + ow * 0.5;
                    let ty = oy + oh * 0.5;
                    ctx.set_fill_style_str("#f97316");
                    ctx.fill_rect(tx - 6.0, ty - 6.0, 12.0, 12.0);
                    ctx.set_fill_style_str(if torch_flicker == 1 { "#fde047" } else { "#fb923c" });
                    ctx.fill_rect(tx - 3.0, ty - 9.0, 6.0, 8.0);
                }
            }
        }
    }
}

fn draw_pickups(ctx: &CanvasRenderingContext2d, pickups: &[PickupState], now_ms: f64) {
    ctx.set_shadow_blur(0.0);
    for pk in pickups {
        let bob = (now_ms * 0.005 + pk.id as f64).sin() * 3.0;
        let px = pk.x as f64;
        let py = pk.y as f64 + bob;
        let r = PICKUP_RADIUS as f64;

        ctx.save();
        match pk.kind {
            PickupKind::Heal => {
                ctx.set_stroke_style_str("#39ff14");
                ctx.set_fill_style_str("#39ff14");
                ctx.set_shadow_color("#39ff14");
                ctx.set_shadow_blur(14.0);
                ctx.set_line_width(2.2);

                ctx.save();
                let _ = ctx.translate(px, py);
                let _ = ctx.rotate(PI * 0.25);
                ctx.stroke_rect(-r * 0.85, -r * 0.85, r * 1.7, r * 1.7);
                ctx.restore();

                ctx.fill_rect(px - 2.5, py - 7.0, 5.0, 14.0);
                ctx.fill_rect(px - 7.0, py - 2.5, 14.0, 5.0);
            }
            PickupKind::Overclock => {
                ctx.set_stroke_style_str("#ffbe0b");
                ctx.set_fill_style_str("#ffbe0b");
                ctx.set_shadow_color("#ffbe0b");
                ctx.set_shadow_blur(14.0);
                ctx.set_line_width(2.2);

                ctx.begin_path();
                let _ = ctx.arc(px, py, r, 0.0, PI * 2.0);
                ctx.stroke();

                ctx.begin_path();
                ctx.move_to(px + 2.0, py - 8.0);
                ctx.line_to(px - 5.0, py + 1.0);
                ctx.line_to(px + 0.5, py + 1.0);
                ctx.line_to(px - 2.0, py + 8.0);
                ctx.line_to(px + 5.0, py - 1.0);
                ctx.line_to(px - 0.5, py - 1.0);
                ctx.close_path();
                ctx.fill();
            }
            PickupKind::PlasmaShield => {
                // Cartoonist WW2 Armor Vest
                ctx.set_fill_style_str("#3b82f6");
                ctx.set_stroke_style_str("#181818");
                ctx.set_line_width(2.6);
                ctx.begin_path();
                ctx.move_to(px - 10.0, py - 10.0);
                ctx.line_to(px + 10.0, py - 10.0);
                ctx.line_to(px + 12.0, py + 2.0);
                ctx.line_to(px, py + 13.0);
                ctx.line_to(px - 12.0, py + 2.0);
                ctx.close_path();
                ctx.fill();
                ctx.stroke();

                ctx.set_fill_style_str("#e2f1ff");
                ctx.fill_rect(px - 2.0, py - 5.0, 4.0, 10.0);
                ctx.fill_rect(px - 5.0, py - 2.0, 10.0, 4.0);
            }
            PickupKind::HyperCore => {
                // Cartoonist WW2 Heavy MG Brass Ammo Box
                ctx.set_fill_style_str("#d97706");
                ctx.set_stroke_style_str("#181818");
                ctx.set_line_width(2.6);
                ctx.fill_rect(px - 12.0, py - 9.0, 24.0, 18.0);
                ctx.stroke_rect(px - 12.0, py - 9.0, 24.0, 18.0);

                ctx.set_fill_style_str("#fde047");
                ctx.fill_rect(px - 8.0, py - 4.0, 4.0, 8.0);
                ctx.fill_rect(px - 2.0, py - 4.0, 4.0, 8.0);
                ctx.fill_rect(px + 4.0, py - 4.0, 4.0, 8.0);
            }
            PickupKind::PhaseBoost => {
                // 8-bit Pixel Haste Potion
                ctx.set_fill_style_str("#0d0b14");
                ctx.fill_rect(px - 10.0, py - 12.0, 20.0, 24.0);
                ctx.set_fill_style_str("#94a3b8");
                ctx.fill_rect(px - 4.0, py - 12.0, 8.0, 4.0);
                ctx.set_fill_style_str("#e2e8f0");
                ctx.fill_rect(px - 6.0, py - 8.0, 12.0, 4.0);
                ctx.set_fill_style_str("#39ff14");
                ctx.fill_rect(px - 8.0, py - 4.0, 16.0, 12.0);
                ctx.set_fill_style_str("#bbf7d0");
                ctx.fill_rect(px - 6.0, py - 2.0, 4.0, 4.0);
            }
            PickupKind::Ricochet => {
                // 8-bit Pixel Arcane Spellbook
                ctx.set_fill_style_str("#0d0b14");
                ctx.fill_rect(px - 11.0, py - 12.0, 22.0, 24.0);
                ctx.set_fill_style_str("#7e22ce");
                ctx.fill_rect(px - 9.0, py - 10.0, 18.0, 20.0);
                ctx.set_fill_style_str("#facc15");
                ctx.fill_rect(px - 9.0, py - 10.0, 4.0, 20.0);
                ctx.set_fill_style_str("#e879f9");
                ctx.fill_rect(px - 1.0, py - 4.0, 6.0, 8.0);
            }
        }
        ctx.restore();
    }
}

fn draw_afterimages(ctx: &CanvasRenderingContext2d, stage: StageId, afterimages: &[Afterimage]) {
    ctx.set_shadow_blur(0.0);
    for img in afterimages {
        let alpha = (img.life / img.max_life).clamp(0.0, 1.0) * 0.45;
        ctx.save();
        ctx.set_global_alpha(alpha);
        ctx.set_stroke_style_str(&img.color);
        ctx.set_line_width(2.5);
        if stage == StageId::ArcanePixel {
            let r = PLAYER_RADIUS as f64;
            ctx.stroke_rect(img.x - r, img.y - r, r * 2.0, r * 2.0);
        } else {
            ctx.begin_path();
            let _ = ctx.arc(img.x, img.y, PLAYER_RADIUS as f64, 0.0, PI * 2.0);
            ctx.stroke();
        }
        ctx.restore();
    }
}

fn draw_bullets(
    ctx: &CanvasRenderingContext2d,
    stage: StageId,
    bullets: &[BulletState],
    render_bullets: &HashMap<u32, (f64, f64)>,
    prev_bullets: &HashMap<u32, (f64, f64)>,
) {
    ctx.set_shadow_blur(0.0);
    for b in bullets {
        let (bx, by) = render_bullets
            .get(&b.id)
            .copied()
            .unwrap_or((b.x as f64, b.y as f64));
        let (px, py) = prev_bullets.get(&b.id).copied().unwrap_or((bx, by));
        let br = b.radius as f64;
        let dx = bx - px;
        let dy = by - py;

        match stage {
            StageId::NeonCyber => {
                ctx.save();
                ctx.set_shadow_color(&b.color);
                ctx.set_shadow_blur(12.0);
                if dx * dx + dy * dy > 1.0 {
                    ctx.set_stroke_style_str(&b.color);
                    ctx.set_line_width((br * 0.75).max(2.8));
                    ctx.set_global_alpha(0.65);
                    ctx.begin_path();
                    ctx.move_to(bx - dx * 2.2, by - dy * 2.2);
                    ctx.line_to(bx, by);
                    ctx.stroke();
                    ctx.set_global_alpha(1.0);
                }
                ctx.set_fill_style_str(&b.color);
                ctx.begin_path();
                let _ = ctx.arc(bx, by, br, 0.0, PI * 2.0);
                ctx.fill();
                ctx.restore();
            }
            StageId::Frontline1944 => {
                // Cartoon brass/tracer bullet with bold comic outline & smoke puff trail
                ctx.save();
                if dx * dx + dy * dy > 1.0 {
                    ctx.set_fill_style_str("rgba(226, 232, 240, 0.5)");
                    ctx.begin_path();
                    let _ = ctx.arc(bx - dx * 1.5, by - dy * 1.5, br * 0.85, 0.0, PI * 2.0);
                    ctx.fill();
                }
                ctx.set_fill_style_str(if br > 6.0 { "#ff5722" } else { "#f59e0b" });
                ctx.set_stroke_style_str("#181818");
                ctx.set_line_width(1.8);
                ctx.begin_path();
                let _ = ctx.arc(bx, by, br + 0.5, 0.0, PI * 2.0);
                ctx.fill();
                ctx.stroke();
                ctx.restore();
            }
            StageId::ArcanePixel => {
                // 8-bit square pixel fireball / magic bolt
                let s = (br * 1.5).round().max(6.0);
                ctx.save();
                ctx.set_fill_style_str(&b.color);
                ctx.fill_rect(bx - s, by - s * 0.5, s * 2.0, s);
                ctx.fill_rect(bx - s * 0.5, by - s, s, s * 2.0);
                ctx.set_fill_style_str("#fff3b0");
                ctx.fill_rect(bx - s * 0.45, by - s * 0.45, s * 0.9, s * 0.9);
                if dx * dx + dy * dy > 1.0 {
                    ctx.set_fill_style_str(&b.color);
                    ctx.fill_rect(bx - dx * 1.8 - 2.0, by - dy * 1.8 - 2.0, 4.0, 4.0);
                }
                ctx.restore();
            }
        }
    }
}

fn draw_drone_neon(
    ctx: &CanvasRenderingContext2d,
    p: &PlayerState,
    px: f64,
    py: f64,
    angle: f64,
    my_id: Option<u32>,
) {
    let r = PLAYER_RADIUS as f64;
    ctx.save();
    ctx.set_shadow_color(&p.color);
    ctx.set_shadow_blur(16.0);

    let barrel_color = if p.rapid_fire_secs > 0.0 {
        "#ffbe0b"
    } else {
        &p.color
    };

    ctx.save();
    let _ = ctx.translate(px, py);
    let _ = ctx.rotate(angle);
    ctx.set_fill_style_str(barrel_color);
    ctx.fill_rect(4.0, -4.0, r + 8.0, 8.0);
    ctx.restore();

    ctx.set_fill_style_str("#090f24");
    ctx.set_stroke_style_str(&p.color);
    ctx.set_line_width(3.0);
    ctx.begin_path();
    let _ = ctx.arc(px, py, r, 0.0, PI * 2.0);
    ctx.fill();
    ctx.stroke();

    if p.hit_flash_secs > 0.0 {
        ctx.set_fill_style_str("rgba(255, 255, 255, 0.78)");
        ctx.begin_path();
        let _ = ctx.arc(px, py, r - 2.0, 0.0, PI * 2.0);
        ctx.fill();
    } else if p.is_bot {
        ctx.save();
        let _ = ctx.translate(px, py);
        let _ = ctx.rotate(PI * 0.25);
        ctx.set_stroke_style_str(&p.color);
        ctx.set_line_width(1.8);
        ctx.stroke_rect(-4.5, -4.5, 9.0, 9.0);
        ctx.restore();
    } else if Some(p.id) == my_id {
        ctx.set_fill_style_str("#ffffff");
        ctx.begin_path();
        let _ = ctx.arc(px, py, 4.5, 0.0, PI * 2.0);
        ctx.fill();
    }
    ctx.restore();
}

fn draw_soldier_ww2(
    ctx: &CanvasRenderingContext2d,
    p: &PlayerState,
    px: f64,
    py: f64,
    angle: f64,
    my_id: Option<u32>,
) {
    let r = PLAYER_RADIUS as f64;
    ctx.save();
    ctx.set_shadow_blur(0.0);
    let _ = ctx.translate(px, py);
    let _ = ctx.rotate(angle);

    // Uniform shoulders (olive drab + squad color shoulder patches)
    ctx.set_fill_style_str("#4b5b37");
    ctx.set_stroke_style_str("#181818");
    ctx.set_line_width(2.5);
    ctx.begin_path();
    let _ = ctx.arc(0.0, 0.0, r, 0.0, PI * 2.0);
    ctx.fill();
    ctx.stroke();

    ctx.set_fill_style_str(&p.color);
    ctx.fill_rect(-5.0, -r + 2.0, 10.0, 5.0);
    ctx.fill_rect(-5.0, r - 7.0, 10.0, 5.0);

    // WW2 Rifle / Thompson SMG (wooden stock + steel barrel + optional Heavy MG drum)
    ctx.set_fill_style_str("#8b5a2b");
    ctx.set_stroke_style_str("#181818");
    ctx.set_line_width(1.8);
    ctx.fill_rect(2.0, -3.5, 11.0, 7.0);
    ctx.stroke_rect(2.0, -3.5, 11.0, 7.0);

    if p.hyper_core_secs > 0.0 {
        // Heavy MG drum & thick barrel
        ctx.set_fill_style_str("#272b30");
        ctx.fill_rect(12.0, -3.5, r + 4.0, 7.0);
        ctx.stroke_rect(12.0, -3.5, r + 4.0, 7.0);
        ctx.set_fill_style_str("#d97706");
        ctx.begin_path();
        let _ = ctx.arc(14.0, 5.0, 5.0, 0.0, PI * 2.0);
        ctx.fill();
        ctx.stroke();
    } else {
        ctx.set_fill_style_str("#272b30");
        ctx.fill_rect(12.0, -2.5, r + 2.0, 5.0);
        ctx.stroke_rect(12.0, -2.5, r + 2.0, 5.0);
    }

    // Round WW2 Steel Helmet with comic highlight
    ctx.set_fill_style_str(if p.hit_flash_secs > 0.0 {
        "#ffffff"
    } else {
        "#3a4829"
    });
    ctx.set_stroke_style_str("#181818");
    ctx.set_line_width(2.5);
    ctx.begin_path();
    let _ = ctx.arc(0.0, 0.0, r * 0.72, 0.0, PI * 2.0);
    ctx.fill();
    ctx.stroke();

    // Comic helmet highlight arc
    ctx.set_stroke_style_str("#84a962");
    ctx.set_line_width(2.0);
    ctx.begin_path();
    let _ = ctx.arc(0.0, 0.0, r * 0.48, -2.3, -1.0);
    ctx.stroke();

    if !p.is_bot && Some(p.id) == my_id {
        ctx.set_fill_style_str("#fde047");
        ctx.fill_rect(-2.5, -2.5, 5.0, 5.0);
    }
    ctx.restore();
}

fn draw_mage_pixel(
    ctx: &CanvasRenderingContext2d,
    p: &PlayerState,
    px: f64,
    py: f64,
    angle: f64,
    my_id: Option<u32>,
) {
    let r = PLAYER_RADIUS as f64;
    ctx.save();
    ctx.set_shadow_blur(0.0);
    let _ = ctx.translate(px, py);
    let _ = ctx.rotate(angle);

    // 8-bit pixel dark outline + wizard robe shoulders
    ctx.set_fill_style_str("#0d0b14");
    ctx.fill_rect(-r, -r, r * 2.0, r * 2.0);

    ctx.set_fill_style_str(if p.hit_flash_secs > 0.0 {
        "#ffffff"
    } else {
        &p.color
    });
    ctx.fill_rect(-r + 3.0, -r + 3.0, r * 2.0 - 6.0, r * 2.0 - 6.0);

    // Pixel Wooden Staff & Arcane Crystal
    ctx.set_fill_style_str("#0d0b14");
    ctx.fill_rect(4.0, 5.0, r + 10.0, 6.0);
    ctx.set_fill_style_str("#7c4d2b");
    ctx.fill_rect(6.0, 6.0, r + 4.0, 4.0);

    let crystal_color = if p.ricochet_secs > 0.0 {
        "#e879f9"
    } else {
        "#fde047"
    };
    ctx.set_fill_style_str(crystal_color);
    ctx.fill_rect(r + 6.0, 3.0, 8.0, 10.0);
    ctx.set_fill_style_str("#ffffff");
    ctx.fill_rect(r + 8.0, 5.0, 4.0, 4.0);

    // Pointed Pixel Wizard Hat + gold pixel band
    ctx.set_fill_style_str("#251c3d");
    ctx.fill_rect(-12.0, -12.0, 24.0, 24.0);
    ctx.set_fill_style_str("#facc15");
    ctx.fill_rect(-8.0, -8.0, 16.0, 16.0);
    ctx.set_fill_style_str("#3b2d63");
    ctx.fill_rect(-6.0, -6.0, 12.0, 12.0);
    ctx.set_fill_style_str("#56418f");
    ctx.fill_rect(-3.0, -3.0, 6.0, 6.0);

    if !p.is_bot && Some(p.id) == my_id {
        ctx.set_fill_style_str("#ffffff");
        ctx.fill_rect(-2.0, -2.0, 4.0, 4.0);
    }
    ctx.restore();
}

fn draw_players(
    ctx: &CanvasRenderingContext2d,
    stage: StageId,
    players: &[PlayerState],
    render_players: &HashMap<u32, RenderPlayer>,
    my_id: Option<u32>,
    now_ms: f64,
) {
    for p in players {
        if !p.alive {
            continue;
        }

        let rp = render_players.get(&p.id).copied().unwrap_or(RenderPlayer {
            x: p.x as f64,
            y: p.y as f64,
            angle: p.angle as f64,
        });
        let px = rp.x;
        let py = rp.y;
        let r = PLAYER_RADIUS as f64;

        // Active buff auras
        if p.rapid_fire_secs > 0.0 || p.hyper_core_secs > 0.0 || p.ricochet_secs > 0.0 {
            let aura_color = if p.hyper_core_secs > 0.0 {
                "#ff4500"
            } else if p.rapid_fire_secs > 0.0 {
                "#ffbe0b"
            } else {
                "#c084fc"
            };
            ctx.save();
            ctx.set_shadow_blur(0.0);
            let _ = ctx.translate(px, py);
            let _ = ctx.rotate(now_ms * 0.005);
            ctx.set_stroke_style_str(aura_color);
            ctx.set_line_width(2.2);
            for k in 0..4 {
                let start = k as f64 * (PI * 0.5) + 0.15;
                ctx.begin_path();
                let _ = ctx.arc(0.0, 0.0, r + 6.0, start, start + 0.85);
                ctx.stroke();
            }
            ctx.restore();
        }

        if p.phase_boost_secs > 0.0 {
            ctx.save();
            ctx.set_shadow_blur(0.0);
            ctx.set_stroke_style_str("rgba(57, 255, 20, 0.8)");
            ctx.set_line_width(2.0);
            ctx.stroke_rect(px - r - 6.0, py - r - 6.0, (r + 6.0) * 2.0, (r + 6.0) * 2.0);
            ctx.restore();
        }

        match stage {
            StageId::NeonCyber => draw_drone_neon(ctx, p, px, py, rp.angle, my_id),
            StageId::Frontline1944 => draw_soldier_ww2(ctx, p, px, py, rp.angle, my_id),
            StageId::ArcanePixel => draw_mage_pixel(ctx, p, px, py, rp.angle, my_id),
        }

        // Spawn Shield or Armor/Plasma Shield ring
        if p.shield_secs > 0.0 || p.plasma_shield > 0 {
            ctx.save();
            let pulse = if p.shield_secs > 0.0 {
                0.45 + 0.35 * (now_ms * 0.012).sin()
            } else {
                0.7
            };
            let shield_col = if stage == StageId::Frontline1944 {
                format!("rgba(59, 130, 246, {pulse:.2})")
            } else {
                format!("rgba(0, 245, 255, {pulse:.2})")
            };
            ctx.set_stroke_style_str(&shield_col);
            ctx.set_shadow_blur(if stage == StageId::NeonCyber { 10.0 } else { 0.0 });
            ctx.set_line_width(2.4);
            ctx.begin_path();
            let _ = ctx.arc(px, py, r + 8.0, 0.0, PI * 2.0);
            ctx.stroke();
            ctx.restore();
        }

        // Name pill & HP + Armor bar above player
        ctx.save();
        ctx.set_shadow_blur(0.0);
        ctx.set_font("bold 13px monospace");
        ctx.set_text_align("center");

        let display_label = if p.weapon_level > 1 {
            format!("{} [L{}]", p.name, p.weapon_level)
        } else {
            p.name.clone()
        };
        let text_w = ctx
            .measure_text(&display_label)
            .map(|m| m.width())
            .unwrap_or((display_label.chars().count() as f64) * 8.0);
        let pill_w = (text_w + 14.0).max(48.0);
        let pill_h = 18.0;
        let pill_x = px - pill_w * 0.5;
        let pill_y = py - r - 38.0;

        ctx.set_fill_style_str("rgba(5, 10, 24, 0.86)");
        ctx.fill_rect(pill_x, pill_y, pill_w, pill_h);
        ctx.set_stroke_style_str(if stage == StageId::Frontline1944 {
            "#181818"
        } else {
            &p.color
        });
        ctx.set_line_width(if stage == StageId::Frontline1944 { 2.0 } else { 1.0 });
        ctx.stroke_rect(pill_x, pill_y, pill_w, pill_h);

        ctx.set_fill_style_str(if p.is_bot { "#cbd5e1" } else { "#ffffff" });
        let _ = ctx.fill_text(&display_label, px, pill_y + 13.0);

        let bar_w = 54.0;
        let bar_h = 7.0;
        let hp_ratio = (p.hp as f64 / MAX_HP as f64).clamp(0.0, 1.0);
        let hp_color = if hp_ratio > 0.55 {
            "#39ff14"
        } else if hp_ratio > 0.25 {
            "#facc15"
        } else {
            "#ff2a55"
        };
        ctx.set_fill_style_str("rgba(15, 23, 42, 0.92)");
        ctx.fill_rect(px - bar_w * 0.5, py - r - 14.0, bar_w, bar_h);
        ctx.set_fill_style_str(hp_color);
        ctx.fill_rect(px - bar_w * 0.5, py - r - 14.0, bar_w * hp_ratio, bar_h);
        ctx.set_stroke_style_str("#090f24");
        ctx.set_line_width(1.0);
        ctx.stroke_rect(px - bar_w * 0.5, py - r - 14.0, bar_w, bar_h);

        if p.plasma_shield > 0 {
            let shield_ratio =
                (p.plasma_shield as f64 / PLASMA_SHIELD_AMOUNT as f64).clamp(0.0, 1.0);
            ctx.set_fill_style_str("#3b82f6");
            ctx.fill_rect(px - bar_w * 0.5, py - r - 18.0, bar_w * shield_ratio, 3.0);
        }
        ctx.restore();
    }
}

fn draw_effects(
    ctx: &CanvasRenderingContext2d,
    stage: StageId,
    particles: &[Particle],
    rings: &[ShockwaveRing],
    floating_texts: &[FloatingText],
) {
    ctx.set_shadow_blur(0.0);
    for ring in rings {
        let alpha = (ring.life / ring.max_life).clamp(0.0, 1.0);
        ctx.save();
        ctx.set_global_alpha(alpha);
        ctx.set_stroke_style_str(&ring.color);
        if stage == StageId::NeonCyber {
            ctx.set_shadow_color(&ring.color);
            ctx.set_shadow_blur(10.0);
        }
        ctx.set_line_width(2.6);
        if stage == StageId::ArcanePixel {
            let r = ring.radius.round();
            ctx.stroke_rect(ring.x - r, ring.y - r, r * 2.0, r * 2.0);
        } else {
            ctx.begin_path();
            let _ = ctx.arc(ring.x, ring.y, ring.radius, 0.0, PI * 2.0);
            ctx.stroke();
        }
        ctx.restore();
    }

    for p in particles {
        let alpha = (p.life / p.max_life).clamp(0.0, 1.0);
        let sz = p.radius * (0.4 + 0.6 * alpha);
        ctx.save();
        ctx.set_global_alpha(alpha);
        ctx.set_fill_style_str(&p.color);
        match stage {
            StageId::NeonCyber => {
                ctx.set_shadow_color(&p.color);
                ctx.set_shadow_blur(8.0);
                ctx.begin_path();
                let _ = ctx.arc(p.x, p.y, sz, 0.0, PI * 2.0);
                ctx.fill();
            }
            StageId::Frontline1944 => {
                ctx.set_stroke_style_str("#181818");
                ctx.set_line_width(1.2);
                ctx.begin_path();
                let _ = ctx.arc(p.x, p.y, sz + 0.8, 0.0, PI * 2.0);
                ctx.fill();
                ctx.stroke();
            }
            StageId::ArcanePixel => {
                let px_sz = (sz * 2.0).round().max(4.0);
                ctx.fill_rect(p.x - px_sz * 0.5, p.y - px_sz * 0.5, px_sz, px_sz);
            }
        }
        ctx.restore();
    }

    for ft in floating_texts {
        let alpha = (ft.life / ft.max_life).clamp(0.0, 1.0);
        ctx.save();
        ctx.set_global_alpha(alpha);
        ctx.set_font("bold 14px monospace");
        ctx.set_text_align("center");
        if stage == StageId::Frontline1944 {
            ctx.set_stroke_style_str("#181818");
            ctx.set_line_width(3.0);
            let _ = ctx.stroke_text(&ft.text, ft.x, ft.y);
        } else if stage == StageId::NeonCyber {
            ctx.set_shadow_color(&ft.color);
            ctx.set_shadow_blur(8.0);
        }
        ctx.set_fill_style_str(&ft.color);
        let _ = ctx.fill_text(&ft.text, ft.x, ft.y);
        ctx.restore();
    }
}

fn draw_damage_vignette(ctx: &CanvasRenderingContext2d, w: f64, h: f64, intensity: f64) {
    if intensity <= 0.01 {
        return;
    }
    ctx.save();
    ctx.set_stroke_style_str(&format!("rgba(255, 25, 75, {:.2})", intensity * 0.75));
    ctx.set_shadow_color("#ff194b");
    ctx.set_shadow_blur(36.0);
    ctx.set_line_width(24.0);
    ctx.stroke_rect(0.0, 0.0, w, h);
    ctx.restore();
}

fn draw_crosshair(ctx: &CanvasRenderingContext2d, mx: f64, my: f64, stage: StageId) {
    ctx.save();
    ctx.set_shadow_blur(0.0);
    match stage {
        StageId::NeonCyber => {
            ctx.set_stroke_style_str("#00f5ff");
            ctx.set_shadow_color("#00f5ff");
            ctx.set_shadow_blur(8.0);
            ctx.set_line_width(1.6);
            ctx.begin_path();
            let _ = ctx.arc(mx, my, 10.0, 0.0, PI * 2.0);
            ctx.move_to(mx - 15.0, my);
            ctx.line_to(mx - 6.0, my);
            ctx.move_to(mx + 6.0, my);
            ctx.line_to(mx + 15.0, my);
            ctx.move_to(mx, my - 15.0);
            ctx.line_to(mx, my - 6.0);
            ctx.move_to(mx, my + 6.0);
            ctx.line_to(mx, my + 15.0);
            ctx.stroke();
        }
        StageId::Frontline1944 => {
            ctx.set_stroke_style_str("#181818");
            ctx.set_line_width(3.6);
            ctx.begin_path();
            let _ = ctx.arc(mx, my, 10.0, 0.0, PI * 2.0);
            ctx.move_to(mx - 15.0, my);
            ctx.line_to(mx + 15.0, my);
            ctx.move_to(mx, my - 15.0);
            ctx.line_to(mx, my + 15.0);
            ctx.stroke();

            ctx.set_stroke_style_str("#fde047");
            ctx.set_line_width(1.6);
            ctx.stroke();
        }
        StageId::ArcanePixel => {
            ctx.set_fill_style_str("#0d0b14");
            ctx.fill_rect(mx - 10.0, my - 10.0, 20.0, 20.0);
            ctx.set_stroke_style_str("#facc15");
            ctx.set_line_width(2.0);
            ctx.stroke_rect(mx - 8.0, my - 8.0, 16.0, 16.0);
            ctx.set_fill_style_str("#facc15");
            ctx.fill_rect(mx - 2.0, my - 2.0, 4.0, 4.0);
        }
    }
    ctx.restore();
}

fn update_hud(doc: &Document, my_player: Option<&PlayerState>, stage: StageId) {
    if let Some(stage_el) = doc.get_element_by_id("hud-stage") {
        stage_el.set_text_content(Some(stage.display_name()));
    }
    if let Some(p) = my_player {
        if let Some(name_el) = doc.get_element_by_id("hud-name") {
            name_el.set_text_content(Some(&p.name));
        }
        if let Some(hp_el) = doc.get_element_by_id("hud-hp") {
            let text = if !p.alive {
                "REBOOTING...".to_string()
            } else if p.plasma_shield > 0 {
                format!("{} + {} ARMOR", p.hp, p.plasma_shield)
            } else {
                format!("{} / {}", p.hp, MAX_HP)
            };
            hp_el.set_text_content(Some(&text));
        }

        let hp_ratio = if p.alive {
            (p.hp as f64 / MAX_HP as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Some(fill_el) = doc
            .get_element_by_id("hud-hp-fill")
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
        {
            let pct = format!("{:.1}%", hp_ratio * 100.0);
            let color = if hp_ratio > 0.55 {
                "#39ff14"
            } else if hp_ratio > 0.25 {
                "#facc15"
            } else {
                "#ff2a55"
            };
            let _ = fill_el.style().set_property("width", &pct);
            let _ = fill_el.style().set_property("background-color", color);
        }
        if let Some(shield_el) = doc
            .get_element_by_id("hud-shield-fill")
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
        {
            let sh_ratio = if p.alive {
                (p.plasma_shield as f64 / PLASMA_SHIELD_AMOUNT as f64).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let _ = shield_el
                .style()
                .set_property("width", &format!("{:.1}%", sh_ratio * 100.0));
        }
        if let Some(weapon_el) = doc.get_element_by_id("hud-weapon") {
            let w_text = match next_upgrade_score(p.weapon_level) {
                Some(req) => format!("LV.{} ({}/{})", p.weapon_level, p.score, req),
                None => "LV.4 MAX".to_string(),
            };
            weapon_el.set_text_content(Some(&w_text));
        }
        if let Some(score_el) = doc.get_element_by_id("hud-score") {
            score_el.set_text_content(Some(&p.score.to_string()));
        }
        if let Some(dash_el) = doc.get_element_by_id("hud-dash") {
            let text = if p.dash_cooldown <= 0.05 {
                "READY".to_string()
            } else {
                format!("{:.1}s", p.dash_cooldown)
            };
            dash_el.set_text_content(Some(&text));
        }
    }
}

fn update_leaderboard_and_feed(
    doc: &Document,
    players: &[PlayerState],
    kill_feed: &[KillEvent],
    my_id: Option<u32>,
) {
    if let Some(list_el) = doc.get_element_by_id("leaderboard-list") {
        list_el.set_text_content(Some(""));
        let mut sorted: Vec<&PlayerState> = players.iter().collect();
        sorted.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.id.cmp(&b.id)));

        for (idx, p) in sorted.into_iter().take(5).enumerate() {
            if let Ok(row) = doc.create_element("div") {
                let is_me = Some(p.id) == my_id;
                row.set_class_name(if is_me { "lb-row me" } else { "lb-row" });

                if let Ok(name_span) = doc.create_element("span") {
                    name_span.set_class_name("lb-name");
                    name_span.set_text_content(Some(&format!("{}. {}", idx + 1, p.name)));
                    if let Ok(el) = name_span.clone().dyn_into::<HtmlElement>() {
                        let _ = el.style().set_property("color", &p.color);
                    }
                    let _ = row.append_child(&name_span);
                }

                if let Ok(score_span) = doc.create_element("span") {
                    score_span.set_class_name("lb-score");
                    score_span.set_text_content(Some(&p.score.to_string()));
                    let _ = row.append_child(&score_span);
                }

                let _ = list_el.append_child(&row);
            }
        }
    }

    if let Some(feed_el) = doc.get_element_by_id("kill-feed") {
        feed_el.set_text_content(Some(""));
        for ev in kill_feed {
            if let Ok(pill) = doc.create_element("div") {
                pill.set_class_name("kill-pill");

                if let Ok(k) = doc.create_element("span") {
                    k.set_text_content(Some(&ev.killer));
                    if let Ok(el) = k.clone().dyn_into::<HtmlElement>() {
                        let _ = el.style().set_property("color", &ev.killer_color);
                    }
                    let _ = pill.append_child(&k);
                }

                if let Ok(sep) = doc.create_element("span") {
                    sep.set_class_name("kill-sep");
                    sep.set_text_content(Some("⚡"));
                    let _ = pill.append_child(&sep);
                }

                if let Ok(v) = doc.create_element("span") {
                    v.set_text_content(Some(&ev.victim));
                    if let Ok(el) = v.clone().dyn_into::<HtmlElement>() {
                        let _ = el.style().set_property("color", &ev.victim_color);
                    }
                    let _ = pill.append_child(&v);
                }

                let _ = feed_el.append_child(&pill);
            }
        }
    }
}

fn render_frame(
    state: &Rc<RefCell<ClientState>>,
    window: &Window,
    doc: &Document,
    canvas: &HtmlCanvasElement,
    ctx: &CanvasRenderingContext2d,
    now_ms: f64,
) {
    let width = window
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(1280.0)
        .max(320.0) as u32;
    let height = window
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(720.0)
        .max(240.0) as u32;

    if canvas.width() != width || canvas.height() != height {
        canvas.set_width(width);
        canvas.set_height(height);
    }

    let w_f = width as f64;
    let h_f = height as f64;

    let (shake_x, shake_y) = {
        let mut s = state.borrow_mut();
        let dt = if s.last_frame_ms > 0.0 {
            ((now_ms - s.last_frame_ms) * 0.001).clamp(0.0, 0.1)
        } else {
            0.016
        };
        s.last_frame_ms = now_ms;

        update_interpolation(&mut s, dt, now_ms);
        process_effects_and_particles(&mut s, dt);

        let my_id = s.my_id;
        let my_alive = my_id
            .and_then(|id| s.players.iter().find(|p| p.id == id))
            .map(|p| p.alive)
            .unwrap_or(false);
        let my_pos = if my_alive {
            my_id.and_then(|id| s.render_players.get(&id).map(|rp| (rp.x, rp.y)))
        } else {
            None
        };

        if let Some((px, py)) = my_pos {
            let alpha = 1.0 - (-10.0 * dt).exp();
            s.camera_x += (px - s.camera_x) * alpha;
            s.camera_y += (py - s.camera_y) * alpha;
        }

        let offset_x = w_f * 0.5 - s.camera_x;
        let offset_y = h_f * 0.5 - s.camera_y;

        if let Some((px, py)) = my_pos {
            let world_mouse_x = s.mouse_x - offset_x;
            let world_mouse_y = s.mouse_y - offset_y;
            s.input.aim_angle = (world_mouse_y - py).atan2(world_mouse_x - px) as f32;
        }

        if s.joined && s.connected {
            let changed = s.input.up != s.last_sent_input.up
                || s.input.down != s.last_sent_input.down
                || s.input.left != s.last_sent_input.left
                || s.input.right != s.last_sent_input.right
                || s.input.shoot != s.last_sent_input.shoot
                || s.input.dash != s.last_sent_input.dash;

            if changed || (now_ms - s.last_send_ms) >= 33.0 {
                let input_copy = s.input;
                send_client_msg(&s, &ClientMsg::Input(input_copy));
                s.last_sent_input = input_copy;
                s.last_send_ms = now_ms;
            }
        }

        if s.ui_dirty {
            update_leaderboard_and_feed(doc, &s.players, &s.kill_feed, s.my_id);
            s.ui_dirty = false;
        }

        if s.shake_intensity > 0.2 {
            let sx = (s.next_rand() - 0.5) * 2.0 * s.shake_intensity;
            let sy = (s.next_rand() - 0.5) * 2.0 * s.shake_intensity;
            (sx, sy)
        } else {
            (0.0, 0.0)
        }
    };

    let s = state.borrow();
    let stage = if s.joined {
        s.current_stage
    } else {
        s.selected_stage
    };
    let offset_x = w_f * 0.5 - s.camera_x + shake_x;
    let offset_y = h_f * 0.5 - s.camera_y + shake_y;

    let bg_color = match stage {
        StageId::NeonCyber => "#050811",
        StageId::Frontline1944 => "#323a25",
        StageId::ArcanePixel => "#0f0c18",
    };
    ctx.set_shadow_blur(0.0);
    ctx.set_fill_style_str(bg_color);
    ctx.fill_rect(0.0, 0.0, w_f, h_f);

    ctx.save();
    let _ = ctx.translate(offset_x, offset_y);
    draw_arena_floor(ctx, stage);
    draw_obstacles(ctx, stage, now_ms);
    draw_pickups(ctx, &s.pickups, now_ms);
    draw_afterimages(ctx, stage, &s.afterimages);
    draw_bullets(ctx, stage, &s.bullets, &s.render_bullets, &s.prev_bullets);
    draw_players(ctx, stage, &s.players, &s.render_players, s.my_id, now_ms);
    draw_effects(ctx, stage, &s.particles, &s.rings, &s.floating_texts);
    ctx.restore();

    draw_damage_vignette(ctx, w_f, h_f, s.damage_vignette);

    let my_player = s.players.iter().find(|p| Some(p.id) == s.my_id);
    update_hud(doc, my_player, stage);

    if let Some(p) = my_player {
        if !p.alive && s.joined {
            ctx.save();
            ctx.set_font("bold 26px monospace");
            ctx.set_text_align("center");
            ctx.set_fill_style_str("#ff2a85");
            ctx.set_shadow_color("#ff2a85");
            ctx.set_shadow_blur(14.0);
            let _ = ctx.fill_text("SIGNAL LOST — REBOOTING...", w_f * 0.5, h_f * 0.45);
            ctx.restore();
        }
    }

    if s.joined {
        draw_crosshair(ctx, s.mouse_x, s.mouse_y, stage);
    }
}

fn main() {
    let window = web_sys::window().expect("no global window");
    let doc = window.document().expect("no document");
    let canvas = doc
        .get_element_by_id("game-canvas")
        .expect("missing #game-canvas")
        .dyn_into::<HtmlCanvasElement>()
        .expect("#game-canvas is not a canvas");

    let ctx = canvas
        .get_context("2d")
        .expect("get_context failed")
        .expect("missing 2d context")
        .dyn_into::<CanvasRenderingContext2d>()
        .expect("context is not CanvasRenderingContext2d");

    if let Some(body) = doc.body() {
        let _ = body
            .dyn_into::<HtmlElement>()
            .map(|el| el.style().set_property("margin", "0"));
    }

    let state = Rc::new(RefCell::new(ClientState::new()));
    load_saved_nickname(&window, &doc);
    connect_websocket(Rc::clone(&state), &window, doc.clone());
    setup_events(Rc::clone(&state), &window, &doc, &canvas);

    let raf_cb: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    let raf_cb_clone = Rc::clone(&raf_cb);
    let win_loop = window.clone();

    *raf_cb.borrow_mut() = Some(Closure::new(move |now_ms: f64| {
        render_frame(&state, &win_loop, &doc, &canvas, &ctx, now_ms);
        if let Some(cb) = raf_cb_clone.borrow().as_ref() {
            let _ = win_loop.request_animation_frame(cb.as_ref().unchecked_ref());
        }
    }));

    if let Some(cb) = raf_cb.borrow().as_ref() {
        let _ = window.request_animation_frame(cb.as_ref().unchecked_ref());
    };
}
