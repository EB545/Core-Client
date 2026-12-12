//! Runs the Minecraft connection (Azalea) on its own thread and shares what it sees with the window.

use std::collections::VecDeque;
use std::sync::Arc;

use azalea::physics::local_player::WalkDirection;
use azalea::prelude::*;
use azalea::{BlockPos, ClientBuilder, Event};
use parking_lot::Mutex;

/// What the window can ask the client to do.
#[derive(Clone, Debug)]
pub enum Command {
    Chat(String),
    Walk(WalkDirection),
    Jump(bool),
    Sneak(bool),
    Turn(f32),
    Disconnect,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Connecting(String),
    Online(String),
    Disconnected(String),
}

pub const MAP_RADIUS: i32 = 40;
pub const MAP_SIZE: usize = (MAP_RADIUS * 2 + 1) as usize;

/// One column of the top-down map.
#[derive(Clone, Copy, Default)]
pub struct Cell {
    /// Index into the palette; 0 = unknown/unloaded.
    pub color: [u8; 3],
    pub known: bool,
    /// Height of the top block relative to the player.
    pub dy: i16,
}

pub struct Shared {
    pub status: Status,
    pub chat: VecDeque<String>,
    pub players: Vec<(String, i32)>,
    pub health: f32,
    pub food: u32,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub map: Vec<Cell>,
    pub map_center: (i32, i32),
    pub cmds: VecDeque<Command>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            status: Status::Idle,
            chat: VecDeque::new(),
            players: vec![],
            health: 20.0,
            food: 20,
            pos: [0.0; 3],
            yaw: 0.0,
            map: vec![Cell::default(); MAP_SIZE * MAP_SIZE],
            map_center: (0, 0),
            cmds: VecDeque::new(),
        }
    }
}

impl Shared {
    pub fn log(&mut self, line: impl Into<String>) {
        self.chat.push_back(line.into());
        while self.chat.len() > 500 {
            self.chat.pop_front();
        }
    }
}

pub type SharedRef = Arc<Mutex<Shared>>;

type Repaint = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Component, Default)]
struct State {
    shared: Option<SharedRef>,
    repaint: Option<Repaint>,
}

/// Azalea wants a plain function as the event handler.
async fn on_event(bot: Client, event: Event, state: State) -> eyre::Result<()> {
    if let Some(shared) = &state.shared {
        handle(&bot, event, shared);
    }
    if let Some(r) = &state.repaint {
        r();
    }
    Ok(())
}

/// Connect in the background. Returns immediately.
pub fn connect(shared: SharedRef, account: azalea::account::Account, address: String, repaint: impl Fn() + Send + Sync + 'static) {
    {
        let mut s = shared.lock();
        s.status = Status::Connecting(address.clone());
        s.log(format!("» Connecting to {address} as {}…", account.username()));
        s.cmds.clear();
    }
    let repaint: Repaint = Arc::new(repaint);
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                shared.lock().status = Status::Disconnected(format!("couldn't start: {e}"));
                return;
            }
        };
        let state = State { shared: Some(shared.clone()), repaint: Some(repaint.clone()) };
        rt.block_on(async move {
            let _ = ClientBuilder::new()
                .set_handler(on_event)
                .set_state(state)
                .reconnect_after(None)
                .start(account, address.as_str())
                .await;
        });
        repaint();
    });
}

fn plain(text: &azalea::FormattedText) -> String {
    text.to_string()
}

fn handle(bot: &Client, event: Event, shared: &SharedRef) {
    match event {
        Event::Login => {
            let mut s = shared.lock();
            let addr = match &s.status {
                Status::Connecting(a) => a.clone(),
                _ => String::new(),
            };
            s.status = Status::Online(addr);
            s.log("» Joined the server");
        }
        Event::Chat(m) => shared.lock().log(plain(&m.message())),
        Event::Death(_) => shared.lock().log("» You died (respawning)"),
        Event::Disconnect(reason) => {
            let why = reason.map(|r| plain(&r)).unwrap_or_else(|| "connection closed".into());
            let mut s = shared.lock();
            s.log(format!("» Disconnected: {why}"));
            s.status = Status::Disconnected(why);
            bot.exit();
        }
        Event::ConnectionFailed(e) => {
            let mut s = shared.lock();
            s.log(format!("» Couldn't connect: {e}"));
            s.status = Status::Disconnected(e.to_string());
            bot.exit();
        }
        Event::Tick => tick(bot, shared),
        _ => {}
    }
}

fn tick(bot: &Client, shared: &SharedRef) {
    // Commands from the window
    let cmds: Vec<Command> = shared.lock().cmds.drain(..).collect();
    for c in cmds {
        match c {
            Command::Chat(text) => {
                if let Some(cmd) = text.strip_prefix('/') {
                    bot.write_command_packet(cmd);
                } else {
                    bot.chat(text);
                }
            }
            Command::Walk(d) => bot.walk(d),
            Command::Jump(on) => bot.set_jumping(on),
            Command::Sneak(on) => bot.set_crouching(on),
            Command::Turn(delta) => {
                let dir = bot.direction();
                bot.set_direction(dir.y_rot() + delta, 0.0);
            }
            Command::Disconnect => {
                bot.disconnect();
                let mut s = shared.lock();
                s.status = Status::Disconnected("you left".into());
                s.log("» Left the server");
                drop(s);
                bot.exit();
                return;
            }
        }
    }

    let me = bot.entity();
    let pos = me.position();
    let health = me.health();
    let food = bot.hunger().food;
    let yaw = bot.direction().y_rot();
    let ticks = bot.ticks_connected();

    let mut players: Vec<(String, i32)> = bot
        .tab_list()
        .values()
        .map(|p| (p.profile.name.clone(), p.latency))
        .collect();
    players.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

    // The map is the expensive part: refresh twice a second.
    let map = if ticks % 10 == 0 { Some(scan_map(bot, pos)) } else { None };

    let mut s = shared.lock();
    s.pos = [pos.x, pos.y, pos.z];
    s.health = health;
    s.food = food;
    s.yaw = yaw;
    s.players = players;
    if let Some((center, cells)) = map {
        s.map_center = center;
        s.map = cells;
    }
}

fn scan_map(bot: &Client, pos: azalea::Vec3) -> ((i32, i32), Vec<Cell>) {
    let cx = pos.x.floor() as i32;
    let cz = pos.z.floor() as i32;
    let py = pos.y.floor() as i32;
    let world = bot.world();
    let world = world.read();
    let mut cells = vec![Cell::default(); MAP_SIZE * MAP_SIZE];
    for dz in -MAP_RADIUS..=MAP_RADIUS {
        for dx in -MAP_RADIUS..=MAP_RADIUS {
            let (x, z) = (cx + dx, cz + dz);
            let idx = ((dz + MAP_RADIUS) as usize) * MAP_SIZE + (dx + MAP_RADIUS) as usize;
            // From a bit above the player downwards, find the first solid block.
            // Starting near the player keeps caves and indoor areas readable.
            for y in (py - 48..=py + 24).rev() {
                let Some(state) = world.get_block_state(BlockPos::new(x, y, z)) else {
                    break; // chunk not loaded
                };
                if state.is_air() {
                    continue;
                }
                let block: Box<dyn azalea::block::BlockTrait> = state.into();
                cells[idx] = Cell { color: crate::palette::color(block.id()), known: true, dy: (y - py) as i16 };
                break;
            }
        }
    }
    ((cx, cz), cells)
}
