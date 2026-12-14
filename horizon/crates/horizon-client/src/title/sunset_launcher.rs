//! Sunset's launcher page (unofficial Xbox port, docs/xbox/UPSTREAM-CHANGES.md in the port
//! repository): on the console it takes the title's main menu's place. On a PC, Horizon's own
//! launcher chooses the mods before the game starts; here this page does, and checks them
//! (`sunset_launcher::check`) before a world opens, as Horizon's loader quits the game at start-up
//! when the switched-on mods can't load.
//!
//! - Tabs: PLAY (this page), MODS (each installed mod, its kind, whether it can run, a switch),
//!   WORLDS (the world list), SETTINGS (Options).
//! - The look is the approved design (voxel synthwave), drawn with fills on a 1280x720 frame
//!   scaled to the screen.
//! - Mods are read only at start-up, so after a change the page offers a restart.
//! - `SUNSET_LAUNCHER=0` in `environment.txt` brings back Horizon's title menu; `1` shows this
//!   page on other platforms too.
use super::*;
use crate::widgets::{self, Kind as WidgetKind};
use ::sunset_launcher::{Kind, ModCheck, Status};

const NIGHT: u32 = rgba(0x0a, 0x02, 0x16, 255);
const GRID: u32 = rgba(0x3b, 0x14, 0x77, 255);
const NEON: u32 = rgba(0xe0, 0x6b, 0xff, 255);
const CYAN: u32 = rgba(0x4f, 0xd8, 0xff, 255);
const SUN: u32 = rgba(0xff, 0xe4, 0x5c, 255);
const DUSK: u32 = rgba(0xff, 0x3d, 0x6e, 255);
const TEXT: u32 = rgba(0xf5, 0xe9, 0xff, 255);
const MUTED: u32 = rgba(0xcd, 0xb8, 0xe6, 255);
const PANEL: u32 = rgba(0x14, 0x03, 0x1f, 235);
const GOOD: u32 = rgba(0x7d, 0xff, 0xa8, 255);

/// Mod rows a page of the Mods tab shows.
const ROWS: usize = 5;

/// Whether the launcher replaces the title menu: on the console, unless `SUNSET_LAUNCHER=0`.
pub(super) fn enabled() -> bool {
    match std::env::var("SUNSET_LAUNCHER").as_deref() {
        Ok("0") => false,
        Ok("1") => true,
        _ => cfg!(target_vendor = "uwp"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    Home,
    Mods,
}

/// What a press on the page hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Home,
    Mods,
    Worlds,
    Settings,
    Play,
    /// The card's button when the mods would stop the game: the Mods tab.
    FixMods,
    Toggle(usize),
    Restart,
    PrevPage,
    NextPage,
}

pub(super) struct Launcher {
    game_dir: PathBuf,
    tab: Cell<Tab>,
    checks: RefCell<Vec<ModCheck>>,
    /// Why the game would refuse the switched-on mods at its next start.
    blocker: RefCell<Option<String>>,
    /// The mods switched on when the game started: the ones it loaded.
    loaded: std::collections::BTreeSet<String>,
    /// The switched-on mods differ from the loaded ones: a restart applies them.
    changed: Cell<bool>,
    page: Cell<usize>,
    /// A line for the player after a failed restart or switch.
    note: RefCell<Option<String>>,
    /// Where each control was drawn last frame, for presses.
    hits: RefCell<Vec<(Hit, [f32; 4])>>,
}

impl Launcher {
    /// The launcher for the game folder that holds `saves`, when it is enabled.
    pub(super) fn if_enabled(saves: &Path) -> Option<Self> {
        if !enabled() {
            return None;
        }
        let game_dir = saves.parent().unwrap_or(saves).to_owned();
        log::info!(
            "Sunset launcher: mods in {}",
            game_dir.join("horizon-mods").display()
        );
        let launcher = Self {
            loaded: ::sunset_launcher::enabled_ids(&game_dir),
            game_dir,
            tab: Cell::new(Tab::Home),
            checks: RefCell::default(),
            blocker: RefCell::default(),
            changed: Cell::new(false),
            page: Cell::new(0),
            note: RefCell::default(),
            hits: RefCell::default(),
        };
        launcher.refresh();
        Some(launcher)
    }

    /// Read the mod folders and `horizon-mods.txt` again.
    pub(super) fn refresh(&self) {
        let checks = ::sunset_launcher::check(&self.game_dir);
        let blocker = ::sunset_launcher::play_blocker(&checks, &self.game_dir);
        for c in &checks {
            log::info!(
                "Sunset launcher: {} ({}, {}): {}",
                c.id,
                c.kind.label(),
                if c.on { "on" } else { "off" },
                match &c.status {
                    Status::Ready => "can run",
                    Status::Blocked(why) => why,
                }
            );
        }
        if let Some(why) = &blocker {
            log::warn!("Sunset launcher: the mods would stop the game: {why}");
        }
        self.changed
            .set(::sunset_launcher::enabled_ids(&self.game_dir) != self.loaded);
        let pages = checks.len().div_ceil(ROWS).max(1);
        self.page.set(self.page.get().min(pages - 1));
        *self.checks.borrow_mut() = checks;
        *self.blocker.borrow_mut() = blocker;
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits
            .borrow()
            .iter()
            .find(|(_, r)| inside((x, y), *r))
            .map(|(hit, _)| *hit)
    }

    /// B or Escape: from the Mods tab back to PLAY. False when there was nowhere to go.
    pub(super) fn back(&self) -> bool {
        if self.tab.get() == Tab::Mods {
            self.tab.set(Tab::Home);
            return true;
        }
        false
    }

    pub(super) fn open_tab(&self, tab: Tab) {
        self.tab.set(tab);
        *self.note.borrow_mut() = None;
        self.refresh();
    }

    pub(super) fn may_play(&self) -> bool {
        self.blocker.borrow().is_none()
    }

    pub(super) fn toggle(&self, i: usize) {
        let Some(c) = self.checks.borrow().get(i).cloned() else {
            return;
        };
        if !c.on && !c.can_turn_on() {
            return;
        }
        if let Err(e) = ::sunset_launcher::set_on(&self.game_dir, &c.id, !c.on) {
            *self.note.borrow_mut() = Some(format!("Couldn't save horizon-mods.txt: {e}"));
        }
        log::info!(
            "Sunset launcher: {} switched {}",
            c.id,
            if c.on { "off" } else { "on" }
        );
        self.refresh();
    }

    pub(super) fn restart(&self) {
        log::info!("Sunset launcher: restarting to apply the mods");
        crate::logging::flush();
        *self.note.borrow_mut() = Some("Restarting…".to_owned());
        ::sunset_launcher::restart();
    }

    pub(super) fn page(&self, delta: isize) {
        let pages = self.checks.borrow().len().div_ceil(ROWS).max(1);
        let page = (self.page.get() as isize + delta).clamp(0, pages as isize - 1);
        self.page.set(page as usize);
    }

    pub(super) fn draw(
        &self,
        atlas: &HudAtlas,
        batch: &mut HudBatch,
        cursor: (f32, f32),
        last_world: Option<&WorldEntry>,
    ) {
        let mut f = Frame::new(batch);
        if let Some(why) = ::sunset_launcher::restart_failure() {
            log::warn!("Sunset launcher: no restart: {why}");
            *self.note.borrow_mut() =
                Some("Close Sunset and open it again to apply the mods.".to_owned());
        }
        self.hits.borrow_mut().clear();
        f.background(atlas, batch);
        self.header(&mut f, atlas, batch, cursor);
        match self.tab.get() {
            Tab::Home => self.home(&mut f, atlas, batch, cursor, last_world),
            Tab::Mods => self.mods(&mut f, atlas, batch, cursor),
        }
        // The controller's buttons, bottom right.
        let mut x = 1232.0;
        for hint in ["LB RB TABS", "(B) BACK", "(A) SELECT"] {
            let tw = f.text_w(atlas, hint, 13.0) + 28.0;
            x -= tw;
            f.fill(
                atlas,
                batch,
                [x, 672.0 - 38.0, tw, 38.0],
                rgba(0x0a, 0x02, 0x16, 204),
            );
            f.outline(
                atlas,
                batch,
                [x, 634.0, tw, 38.0],
                2.0,
                rgba(0xe0, 0x6b, 0xff, 102),
            );
            f.text(atlas, batch, hint, x + 14.0, 647.0, 13.0, MUTED);
            x -= 12.0;
        }
    }

    fn control(
        &self,
        f: &Frame,
        hit: Hit,
        label: &str,
        rect: [f32; 4],
        kind: WidgetKind,
        cursor: (f32, f32),
    ) -> bool {
        let r = f.rect(rect);
        widgets::record_with_id(None, label, r, true, kind);
        widgets::target_as(r, kind);
        let hovered = inside(cursor, r);
        widgets::widget_cursor(hovered, true);
        self.hits.borrow_mut().push((hit, r));
        hovered
    }

    fn header(&self, f: &mut Frame, atlas: &HudAtlas, batch: &mut HudBatch, cursor: (f32, f32)) {
        f.fill_gradient(
            atlas,
            batch,
            [0.0, 0.0, 1280.0, 110.0],
            rgba(5, 1, 13, 204),
            rgba(5, 1, 13, 0),
        );
        f.sun_logo(atlas, batch, 48.0, 28.0, 40.0);
        f.text(atlas, batch, "SUNSET", 102.0, 36.0, 28.0, TEXT);
        let tabs = [
            (Hit::Home, "PLAY", self.tab.get() == Tab::Home),
            (Hit::Mods, "MODS", self.tab.get() == Tab::Mods),
            (Hit::Worlds, "WORLDS", false),
            (Hit::Settings, "SETTINGS", false),
        ];
        let mut x = 330.0;
        for (hit, label, active) in tabs {
            let w = f.text_w(atlas, label, 16.0) + 36.0;
            let rect = [x, 28.0, w, 42.0];
            let hovered = self.control(f, hit, label, rect, WidgetKind::Tab(active), cursor);
            if active {
                f.fill(atlas, batch, rect, SUN);
            } else {
                f.fill(atlas, batch, rect, rgba(0x0a, 0x02, 0x16, 150));
            }
            let border = if hovered {
                CYAN
            } else {
                rgba(0xe0, 0x6b, 0xff, 102)
            };
            if !active || hovered {
                f.outline(atlas, batch, rect, 2.0, border);
            }
            f.text(
                atlas,
                batch,
                label,
                x + 18.0,
                42.0,
                16.0,
                if active { NIGHT } else { TEXT },
            );
            x += w + 8.0;
        }
    }

    fn home(
        &self,
        f: &mut Frame,
        atlas: &HudAtlas,
        batch: &mut HudBatch,
        cursor: (f32, f32),
        last_world: Option<&WorldEntry>,
    ) {
        let on = self.checks.borrow().iter().filter(|c| c.on).count();
        let world = last_world.map_or_else(|| "none yet".to_owned(), |w| w.name.clone());
        let line = format!(
            "Last world: {world} · {on} mod{} on",
            if on == 1 { "" } else { "s" }
        );
        let blocker = self.blocker.borrow().clone();
        let lines = blocker
            .as_deref()
            .map_or_else(Vec::new, |why| f.wrap(atlas, why, 13.0, 384.0, 4));
        let card_h =
            250.0 + lines.len() as f32 * 20.0 + if self.changed.get() { 24.0 } else { 0.0 };
        let card = [48.0, 672.0 - card_h, 440.0, card_h];
        f.fill(atlas, batch, card, rgba(0x0a, 0x02, 0x16, 217));
        f.outline(
            atlas,
            batch,
            card,
            2.0,
            if blocker.is_some() { DUSK } else { CYAN },
        );
        let mut y = card[1] + 28.0;
        let (kicker, kicker_color) = if blocker.is_some() {
            ("MODS NEED A LOOK", DUSK)
        } else {
            ("READY TO PLAY", CYAN)
        };
        f.text(atlas, batch, kicker, 76.0, y, 13.0, kicker_color);
        y += 30.0;
        f.text(atlas, batch, "Java Edition 26.3", 76.0, y, 30.0, TEXT);
        y += 46.0;
        f.text(atlas, batch, &line, 76.0, y, 15.0, MUTED);
        y += 26.0;
        for l in &lines {
            f.text(atlas, batch, l, 76.0, y, 13.0, DUSK);
            y += 20.0;
        }
        if self.changed.get() {
            f.text(
                atlas,
                batch,
                "Mods changed: they apply at the next start.",
                76.0,
                y,
                13.0,
                SUN,
            );
            y += 24.0;
        }
        let button = [76.0, y + 4.0, 384.0, 72.0];
        let (hit, label) = if blocker.is_some() {
            (Hit::FixMods, "OPEN MODS")
        } else {
            (Hit::Play, "PLAY")
        };
        let hovered = self.control(f, hit, label, button, WidgetKind::Button, cursor);
        if blocker.is_some() {
            f.fill(atlas, batch, button, rgba(0x3b, 0x14, 0x77, 255));
        } else {
            f.fill_gradient(atlas, batch, button, SUN, DUSK);
        }
        if hovered {
            f.outline(atlas, batch, button, 3.0, CYAN);
        }
        let tw = f.text_w(atlas, label, 28.0);
        let color = if blocker.is_some() { TEXT } else { NIGHT };
        f.text(
            atlas,
            batch,
            label,
            button[0] + (button[2] - tw) / 2.0,
            button[1] + 22.0,
            28.0,
            color,
        );
    }

    fn mods(&self, f: &mut Frame, atlas: &HudAtlas, batch: &mut HudBatch, cursor: (f32, f32)) {
        let panel = [48.0, 104.0, 1184.0, 516.0];
        f.fill(atlas, batch, panel, rgba(0x0a, 0x02, 0x16, 225));
        f.outline(atlas, batch, panel, 2.0, rgba(0xe0, 0x6b, 0xff, 102));
        let checks = self.checks.borrow();
        let on = checks.iter().filter(|c| c.on).count();
        f.text(atlas, batch, "MODS", 76.0, 128.0, 24.0, TEXT);
        let summary = format!(
            "{} installed · {on} on · folder LocalState\\game\\horizon-mods",
            checks.len()
        );
        f.text(atlas, batch, &summary, 200.0, 134.0, 14.0, MUTED);
        // What stops play, else what a restart would do.
        let mut y = 166.0;
        let blocker = self.blocker.borrow();
        let note = self.note.borrow();
        if let Some(why) = blocker.as_deref() {
            for l in f.wrap(
                atlas,
                &format!("The game would stop at start-up: {why}"),
                13.0,
                1120.0,
                2,
            ) {
                f.text(atlas, batch, &l, 76.0, y, 13.0, DUSK);
                y += 18.0;
            }
        } else if let Some(note) = note.as_deref() {
            f.text(atlas, batch, note, 76.0, y, 13.0, SUN);
            y += 18.0;
        }
        if self.changed.get() {
            f.text(
                atlas,
                batch,
                "Mods changed: they apply at the next start.",
                76.0,
                y + 6.0,
                13.0,
                SUN,
            );
            let rect = [860.0, y - 4.0, 344.0, 36.0];
            let label = "RESTART NOW";
            let hovered = self.control(f, Hit::Restart, label, rect, WidgetKind::Button, cursor);
            f.fill_gradient(atlas, batch, rect, SUN, DUSK);
            if hovered {
                f.outline(atlas, batch, rect, 3.0, CYAN);
            }
            let tw = f.text_w(atlas, label, 16.0);
            f.text(
                atlas,
                batch,
                label,
                rect[0] + (rect[2] - tw) / 2.0,
                rect[1] + 11.0,
                16.0,
                NIGHT,
            );
            y += 40.0;
        }
        y = y.max(206.0);
        if checks.is_empty() {
            let lines = [
                "No mods yet.",
                "Upload .hmod files with Device Portal to LocalState\\game\\horizon-mods,",
                "then open this tab again.",
            ];
            for l in lines {
                f.text(atlas, batch, l, 76.0, y, 16.0, MUTED);
                y += 28.0;
            }
            return;
        }
        let first = self.page.get() * ROWS;
        // Room for the page buttons under the rows when there is more than one page.
        let bottom = if checks.len() > ROWS { 570.0 } else { 604.0 };
        let row_h = ((bottom - y) / ROWS as f32).min(80.0);
        for (i, c) in checks.iter().enumerate().skip(first).take(ROWS) {
            self.mod_row(
                f,
                atlas,
                batch,
                cursor,
                i,
                c,
                [76.0, y, 1128.0, row_h - 8.0],
            );
            y += row_h;
        }
        let pages = checks.len().div_ceil(ROWS);
        if pages > 1 {
            let label = format!("PAGE {} OF {pages}", self.page.get() + 1);
            f.text(atlas, batch, &label, 560.0, 586.0, 13.0, MUTED);
            for (hit, label, x) in [
                (Hit::PrevPage, "< PREV", 420.0),
                (Hit::NextPage, "NEXT >", 720.0),
            ] {
                let rect = [x, 578.0, 120.0, 30.0];
                let hovered = self.control(f, hit, label, rect, WidgetKind::Button, cursor);
                f.outline(atlas, batch, rect, 2.0, if hovered { CYAN } else { NEON });
                f.text(atlas, batch, label, x + 22.0, 587.0, 13.0, TEXT);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn mod_row(
        &self,
        f: &mut Frame,
        atlas: &HudAtlas,
        batch: &mut HudBatch,
        cursor: (f32, f32),
        i: usize,
        c: &ModCheck,
        row: [f32; 4],
    ) {
        let [x, y, w, h] = row;
        f.fill(atlas, batch, row, PANEL);
        // The kind's letter in the icon square.
        let icon = h - 16.0;
        f.fill(atlas, batch, [x + 8.0, y + 8.0, icon, icon], GRID);
        let letter = match c.kind {
            Kind::Content => "C",
            Kind::Wasm => "W",
            Kind::Native => "N",
            Kind::Unreadable => "?",
        };
        let lw = f.text_w(atlas, letter, 20.0);
        f.text(
            atlas,
            batch,
            letter,
            x + 8.0 + (icon - lw) / 2.0,
            y + h / 2.0 - 8.0,
            20.0,
            MUTED,
        );
        let tx = x + icon + 24.0;
        f.text(atlas, batch, &c.name, tx, y + 10.0, 17.0, TEXT);
        f.text(
            atlas,
            batch,
            &c.detail(),
            tx + f.text_w(atlas, &c.name, 17.0) + 16.0,
            y + 12.0,
            13.0,
            MUTED,
        );
        let (status, color) = match &c.status {
            Status::Ready if c.kind == Kind::Wasm => (
                "Can run (WebAssembly mods are untested on the console)".to_owned(),
                GOOD,
            ),
            Status::Ready => ("Can run".to_owned(), GOOD),
            Status::Blocked(why) => (why.clone(), DUSK),
        };
        let mut sy = y + 34.0;
        for l in f.wrap(atlas, &status, 12.0, w - icon - 220.0, 2) {
            f.text(atlas, batch, &l, tx, sy, 12.0, color);
            sy += 16.0;
        }
        // The switch, or why there is none.
        let sw = [x + w - 150.0, y + (h - 32.0) / 2.0, 60.0, 32.0];
        if c.on || c.can_turn_on() {
            let label = format!("{} {}", c.name, if c.on { "on" } else { "off" });
            let hit_rect = [sw[0] - 10.0, y, 160.0, h];
            let hovered = self.control(
                f,
                Hit::Toggle(i),
                &label,
                hit_rect,
                WidgetKind::Button,
                cursor,
            );
            if hovered {
                f.outline(atlas, batch, row, 2.0, CYAN);
            }
            f.fill(atlas, batch, sw, if c.on { SUN } else { GRID });
            let knob = if c.on {
                sw[0] + sw[2] - 28.0
            } else {
                sw[0] + 4.0
            };
            f.fill(
                atlas,
                batch,
                [knob, sw[1] + 4.0, 24.0, 24.0],
                if c.on { NIGHT } else { MUTED },
            );
            f.text(
                atlas,
                batch,
                if c.on { "ON" } else { "OFF" },
                sw[0] + 72.0,
                sw[1] + 10.0,
                13.0,
                TEXT,
            );
        } else {
            f.text(atlas, batch, "CAN'T RUN", sw[0], sw[1] + 10.0, 13.0, DUSK);
        }
    }
}

fn inside((x, y): (f32, f32), [rx, ry, rw, rh]: [f32; 4]) -> bool {
    x >= rx && x < rx + rw && y >= ry && y < ry + rh
}

/// The 1280x720 design frame, scaled and centred on the screen (GUI pixels).
struct Frame {
    k: f32,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    /// GUI pixels to screen pixels, so text lands on whole screen pixels.
    gui_scale: f32,
}

impl Frame {
    fn new(batch: &HudBatch) -> Self {
        let (w, h) = (batch.width.ceil(), batch.height.ceil());
        let k = (w / 1280.0).min(h / 720.0);
        Self {
            k,
            ox: (w - 1280.0 * k) / 2.0,
            oy: (h - 720.0 * k) / 2.0,
            w,
            h,
            gui_scale: batch.scale.max(1.0),
        }
    }
    fn rect(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        [
            self.ox + x * self.k,
            self.oy + y * self.k,
            w * self.k,
            h * self.k,
        ]
    }
    fn point(&self, x: f32, y: f32) -> [f32; 2] {
        [self.ox + x * self.k, self.oy + y * self.k]
    }
    fn fill(&self, atlas: &HudAtlas, batch: &mut HudBatch, r: [f32; 4], color: u32) {
        let [x, y, w, h] = self.rect(r);
        batch.fill(atlas, x, y, w, h, color);
    }
    fn fill_gradient(
        &self,
        atlas: &HudAtlas,
        batch: &mut HudBatch,
        r: [f32; 4],
        top: u32,
        bottom: u32,
    ) {
        let [x, y, w, h] = self.rect(r);
        batch.fill_gradient(atlas, (x, y, w, h), top, bottom);
    }
    fn outline(
        &self,
        atlas: &HudAtlas,
        batch: &mut HudBatch,
        [x, y, w, h]: [f32; 4],
        t: f32,
        color: u32,
    ) {
        self.fill(atlas, batch, [x, y, w, t], color);
        self.fill(atlas, batch, [x, y + h - t, w, t], color);
        self.fill(atlas, batch, [x, y + t, t, h - 2.0 * t], color);
        self.fill(atlas, batch, [x + w - t, y + t, t, h - 2.0 * t], color);
    }
    /// The font's scale for a design size in px: whole screen pixels per font pixel.
    fn text_scale(&self, size: f32) -> f32 {
        let screen_px = (size * self.k * self.gui_scale / 8.0).round().max(1.0);
        screen_px / self.gui_scale
    }
    fn text_w(&self, atlas: &HudAtlas, s: &str, size: f32) -> f32 {
        HudBatch::text_width(atlas, s) * self.text_scale(size) / self.k
    }
    /// `s` with its top left at design `(x, y)`, its capitals about `size` px tall.
    fn text(
        &self,
        atlas: &HudAtlas,
        batch: &mut HudBatch,
        s: &str,
        x: f32,
        y: f32,
        size: f32,
        color: u32,
    ) {
        let [gx, gy] = self.point(x, y);
        let (gx, gy) = (
            (gx * self.gui_scale).round() / self.gui_scale,
            (gy * self.gui_scale).round() / self.gui_scale,
        );
        let start = batch.vertices.len();
        batch.text(atlas, s, gx, gy, color, false);
        let s = self.text_scale(size);
        batch.scale_since(start, gx, gy, s, s);
    }
    /// `s` cut into lines no wider than `width` design px, at most `max` (the last one ends in …).
    fn wrap(&self, atlas: &HudAtlas, s: &str, size: f32, width: f32, max: usize) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in s.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && self.text_w(atlas, &candidate, size) > width {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = candidate;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        if lines.len() > max {
            lines.truncate(max);
            if let Some(last) = lines.last_mut() {
                while !last.is_empty() && self.text_w(atlas, &format!("{last}…"), size) > width {
                    last.pop();
                }
                last.push('…');
            }
        }
        lines
    }

    /// The square, striped sun of the logo: solid on top, bands thinning downward (32 units).
    fn sun_logo(&self, atlas: &HudAtlas, batch: &mut HudBatch, x: f32, y: f32, size: f32) {
        let u = size / 32.0;
        for (top, h) in [
            (0.0, 14.0),
            (16.0, 4.0),
            (22.0, 3.0),
            (27.0, 2.0),
            (31.0, 1.0),
        ] {
            let t = (top + h / 2.0) / 32.0;
            self.fill(atlas, batch, [x, y + top * u, size, h * u], sun_color(t));
        }
    }

    /// The design's background: starry dusk, the striped sun on the horizon, block hills and a
    /// neon grid floor with the sun's reflection.
    fn background(&self, atlas: &HudAtlas, batch: &mut HudBatch) {
        batch.fill(atlas, 0.0, 0.0, self.w, self.h, NIGHT);
        let start = batch.vertices.len();
        let horizon = 432.0;
        self.fill_gradient(
            atlas,
            batch,
            [0.0, 0.0, 1280.0, 250.0],
            NIGHT,
            rgba(0x24, 0x06, 0x3a, 255),
        );
        self.fill_gradient(
            atlas,
            batch,
            [0.0, 250.0, 1280.0, horizon - 250.0],
            rgba(0x24, 0x06, 0x3a, 255),
            rgba(0x6a, 0x10, 0x3c, 255),
        );
        // Stars: the same scatter every frame.
        let mut seed = 0x5eed_u32;
        for _ in 0..90 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = (seed >> 8) as f32 % 1280.0;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let y = (seed >> 8) as f32 % 300.0;
            let s = if seed & 7 == 0 { 3.0 } else { 2.0 };
            let alpha = 120 + (seed >> 24) as u8 % 120;
            self.fill(atlas, batch, [x, y, s, s], rgba(0xf5, 0xe9, 0xff, alpha));
        }
        // The sun, its lower bands cut by widening gaps.
        let (size, sx) = (256.0, 640.0 - 128.0);
        let sy = horizon - size + 24.0;
        let u = size / 32.0;
        for (top, h) in [
            (0.0, 14.0),
            (16.0, 4.0),
            (22.0, 3.0),
            (27.0, 2.0),
            (31.0, 1.0),
        ] {
            let t = (top + h / 2.0) / 32.0;
            let y0 = sy + top * u;
            let y1 = (y0 + h * u).min(horizon);
            if y1 > y0 {
                self.fill(atlas, batch, [sx, y0, size, y1 - y0], sun_color(t));
            }
        }
        // Block hills, left and right, in one-block steps.
        let block = 32.0;
        let left = [3, 5, 6, 6, 5, 4, 4, 3, 2, 1];
        let right = [1, 2, 2, 3, 4, 5, 5, 6, 7, 7];
        for (heights, x0) in [(&left, 0.0), (&right, 1280.0 - 10.0 * block)] {
            for (i, &n) in heights.iter().enumerate() {
                let x = x0 + i as f32 * block;
                let top = horizon - n as f32 * block;
                self.fill(
                    atlas,
                    batch,
                    [x, top, block, horizon - top],
                    rgba(0x1c, 0x07, 0x3a, 255),
                );
                self.fill(atlas, batch, [x, top, block, 2.0], CYAN);
                for j in 1..n {
                    let y = top + j as f32 * block;
                    self.fill(atlas, batch, [x, y, block, 1.0], rgba(0x4f, 0xd8, 0xff, 60));
                }
                self.fill(
                    atlas,
                    batch,
                    [x, top, 1.0, horizon - top],
                    rgba(0x4f, 0xd8, 0xff, 60),
                );
            }
        }
        // The floor and its grid.
        self.fill(atlas, batch, [0.0, horizon, 1280.0, 720.0 - horizon], NIGHT);
        self.fill(atlas, batch, [0.0, horizon, 1280.0, 2.0], NEON);
        for i in 1..14 {
            let d = (i * i) as f32 * 1.6;
            let y = horizon + d;
            if y > 720.0 {
                break;
            }
            let alpha = (60.0 + d * 0.9).min(220.0) as u8;
            self.fill(
                atlas,
                batch,
                [0.0, y, 1280.0, 2.0],
                rgba(0xe0, 0x6b, 0xff, alpha),
            );
        }
        for i in -12..=12 {
            let bottom = 640.0 + i as f32 * 150.0;
            let top = 640.0 + i as f32 * 14.0;
            let quad = [
                self.point(top - 0.5, horizon),
                self.point(top + 0.5, horizon),
                self.point(bottom + 1.5, 720.0),
                self.point(bottom - 1.5, 720.0),
            ];
            batch.fill_quad(atlas, quad, rgba(0xe0, 0x6b, 0xff, 150));
        }
        // The sun's reflection: short bars fading under it.
        for i in 0..6 {
            let y = horizon + 10.0 + i as f32 * 14.0;
            let w = 220.0 - i as f32 * 30.0;
            let alpha = 140 - i * 20;
            self.fill(
                atlas,
                batch,
                [640.0 - w / 2.0, y, w, 4.0],
                rgba(0xff, 0x8a, 0x4c, alpha as u8),
            );
        }
        // Nothing past the frame (a screen of another shape shows night there).
        let [x0, y0] = self.point(0.0, 0.0);
        let [x1, y1] = self.point(1280.0, 720.0);
        batch.clip_since(start, x0, y0, x1, y1);
    }
}

/// The sun's colour at `t` (0 top, 1 bottom): sun yellow, orange, then dusk.
fn sun_color(t: f32) -> u32 {
    let stops = [
        (0.0, (0xff, 0xe4, 0x5c)),
        (0.5, (0xff, 0xa6, 0x2b)),
        (1.0, (0xff, 0x3d, 0x6e)),
    ];
    let t = t.clamp(0.0, 1.0);
    let (a, b) = if t < 0.5 {
        (stops[0], stops[1])
    } else {
        (stops[1], stops[2])
    };
    let f = (t - a.0) / (b.0 - a.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    rgba(mix(a.1.0, b.1.0), mix(a.1.1, b.1.1), mix(a.1.2, b.1.2), 255)
}
