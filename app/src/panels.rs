//! The two panels that replace Windows' flyouts (which look broken with the taskbar hidden):
//! the control center (Wi-Fi, Bluetooth, sound, brightness, what is playing, capture, Settings,
//! power), its sound page (the outputs and each app's volume) and the calendar (the time, the
//! date, the month).

use crate::draw::{Align, Fit, Rect};
use liquid_look::sprites;
use crate::status::Net;
use crate::ui::{App, PopupSpot, slider, tile};
use crate::view::paint::{self, Fill};
use crate::view::{centered, draw_filled, draw_icon};

const CONTROL_W: f32 = 360.0;
const PAD: f32 = 16.0;
const TILE_H: f32 = 76.0;
const ROW_H: f32 = 40.0;
const MEDIA_H: f32 = 76.0;
const FOOTER_H: f32 = 56.0;

// ---------- Control center ----------

pub fn control_size(app: &App, s: f32) -> (f32, f32) {
    let mut h = PAD + TILE_H + PAD + ROW_H;
    if app.controls.brightness.is_some() {
        h += 8.0 + ROW_H;
    }
    if app.playing.is_some() {
        h += PAD + MEDIA_H;
    }
    h += PAD + FOOTER_H;
    (CONTROL_W * s, h * s)
}

pub fn draw_control(app: &mut App, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let hover = app.popup.hover;
    let p = PAD * s;
    // Wi-Fi and Bluetooth: the tile switches the radio, its arrow opens the Settings page.
    let tw = (w - 2.0 * p - 12.0 * s) / 2.0;
    let wifi_sub = match (app.controls.wifi, app.status.net) {
        (_, Net::Wired) => app.controls.network.clone().unwrap_or_else(|| "Ethernet".into()),
        (Some(false), _) => "Off".into(),
        (_, Net::Wireless) => app.controls.network.clone().unwrap_or_else(|| "Connected".into()),
        (None, Net::None) => "Not available".into(),
        (_, Net::None) => "Not connected".into(),
    };
    let wifi_on = app.status.net == Net::Wired || app.controls.wifi == Some(true);
    let net_icon = match (app.status.net, app.controls.wifi) {
        (Net::Wired, _) => "network",
        (_, Some(false)) => "wifiOff",
        _ => "wifi",
    };
    let net_title = if app.status.net == Net::Wired { "Network" } else { "Wi-Fi" };
    let bt = app.controls.bluetooth;
    let bt_sub = match bt {
        Some(true) => "On",
        Some(false) => "Off",
        None => "Not available",
    };
    // Two plain switches: the networks and the sound have panels of their own, from the dock.
    let tiles = [
        (tile::WIFI, net_icon, net_title, wifi_sub, wifi_on),
        (tile::BLUETOOTH, "bluetooth", "Bluetooth", bt_sub.to_owned(), bt == Some(true)),
    ];
    for (n, (main, icon_name, title, sub, on)) in tiles.into_iter().enumerate() {
        let r = Rect::new(p + n as f32 * (tw + 12.0 * s), p, tw, TILE_H * s);
        let (bg, fg, sub_c) = if on { (paint::tone(Fill::None, 0.90), paint::ink(1.0), paint::ink(0.62)) } else { (paint::tone(Fill::None, 0.08), paint::text(Fill::None), paint::dim(Fill::None)) };
        app.gfx.fill(r, bg, 14.0 * s);
        if hover == Some(PopupSpot::Tile(main)) {
            app.gfx.fill(r, if on { paint::ink(0.06) } else { paint::hover() }, 14.0 * s);
        }
        draw_icon(app, icon_name, Rect::new(r.x + 14.0 * s, r.y + 13.0 * s, 20.0 * s, 20.0 * s), fg, s);
        app.gfx.text(title, r.x + 14.0 * s, r.y + 39.0 * s, r.w - 28.0 * s, 13.0 * s, 600, fg, Align::Left, 1, 0.0);
        app.gfx.text(&sub, r.x + 14.0 * s, r.y + 55.0 * s, r.w - 28.0 * s, 12.0 * s, 400, sub_c, Align::Left, 1, 0.0);
        hits.push((PopupSpot::Tile(main), r));
    }
    let mut y = p + TILE_H * s + p;
    // Sound: mute and the volume (outputs and apps are the speaker's own panel).
    let (mute, track) = draw_volume(app, y, w, s, hits);
    y += ROW_H * s;
    // Brightness, when a screen lets it be set.
    if let Some(b) = app.controls.brightness {
        y += 8.0 * s;
        draw_icon(app, "sun", centered(Rect::new(mute.x, y, mute.w, ROW_H * s), 19.0 * s), paint::text(Fill::None), s);
        let track = Rect::new(track.x, y, track.w, ROW_H * s);
        draw_slider(app, track, b as f32 / 100.0, app.popup.slide == Some(slider::BRIGHTNESS), s);
        hits.push((PopupSpot::Slider(slider::BRIGHTNESS), track));
        y += ROW_H * s;
    }
    // What is playing.
    if let Some(np) = app.playing.clone() {
        y += p;
        let card = Rect::new(p, y, w - 2.0 * p, MEDIA_H * s);
        app.gfx.fill(card, paint::tone(Fill::None, 0.07), 14.0 * s);
        let art = Rect::new(card.x + 12.0 * s, card.y + 12.0 * s, 52.0 * s, 52.0 * s);
        let with_art = crate::view::draw_art(app, np.art.as_deref(), art, 10.0 * s);
        let bw = 34.0 * s;
        let controls_x = card.right() - 8.0 * s - 3.0 * bw;
        let tx = if with_art { art.right() + 12.0 * s } else { card.x + 16.0 * s };
        let tw = controls_x - tx - 6.0 * s;
        app.gfx.text(&np.title, tx, card.y + 18.0 * s, tw, 14.0 * s, 600, paint::text(Fill::None), Align::Left, 1, 0.0);
        let by = if np.app.is_empty() { np.artist.clone() } else if np.artist.is_empty() { np.app.clone() } else { format!("{} · {}", np.artist, np.app) };
        app.gfx.text(&by, tx, card.y + 40.0 * s, tw, 12.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
        for (n, (t, name)) in [(tile::PREVIOUS, "skipBack"), (tile::PLAY, if np.playing { "pause" } else { "play" }), (tile::NEXT, "skipForward")].into_iter().enumerate() {
            let b = Rect::new(controls_x + n as f32 * bw, card.y + (card.h - bw) / 2.0, bw, bw);
            if hover == Some(PopupSpot::Tile(t)) {
                app.gfx.fill(b, paint::hover(), bw / 2.0);
            }
            draw_filled(app, name, centered(b, if t == tile::PLAY { 18.0 } else { 15.0 } * s), paint::text(Fill::None));
            hits.push((PopupSpot::Tile(t), b));
        }
        y += MEDIA_H * s;
    }
    // The footer: the battery, capture, Settings and power.
    y += p;
    app.gfx.fill(Rect::new(0.0, y, w, 1.0), paint::line(), 0.0);
    let fy = y + (FOOTER_H * s - 36.0 * s) / 2.0;
    if let Some((pct, charging)) = app.status.battery {
        let text = format!("{pct}%{}", if charging { ", charging" } else { "" });
        draw_icon(app, "battery", Rect::new(p, fy + 8.0 * s, 20.0 * s, 20.0 * s), paint::dim(Fill::None), s);
        app.gfx.text(&text, p + 28.0 * s, fy + 9.0 * s, 160.0 * s, 13.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
    }
    let names = [(tile::CAPTURE, "scissors"), (tile::SETTINGS, "settings"), (tile::POWER, "shutdown")];
    for (n, (t, name)) in names.into_iter().enumerate() {
        let b = Rect::new(w - p + 6.0 * s - (3 - n) as f32 * 40.0 * s, fy, 36.0 * s, 36.0 * s);
        if hover == Some(PopupSpot::Tile(t)) {
            app.gfx.fill(b, paint::hover(), 10.0 * s);
        }
        draw_icon(app, name, centered(b, 18.0 * s), paint::text(Fill::None), s);
        hits.push((PopupSpot::Tile(t), b));
    }
}

/// The mute button and the volume slider of the output in use, a row `ROW_H` tall from `y`;
/// returns where the two are, for rows below to line up. The control center and the sound panel
/// both have it.
fn draw_volume(app: &mut App, y: f32, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) -> (Rect, Rect) {
    let p = PAD * s;
    let (vol, muted) = app.status.volume.unwrap_or((0, true));
    let mute = Rect::new(p - 6.0 * s, y + (ROW_H * s - 36.0 * s) / 2.0, 36.0 * s, 36.0 * s);
    if app.popup.hover == Some(PopupSpot::Tile(tile::MUTE)) {
        app.gfx.fill(mute, paint::hover(), 10.0 * s);
    }
    draw_icon(app, if muted || vol == 0 { "volumeX" } else { "sound" }, centered(mute, 19.0 * s), paint::text(Fill::None), s);
    hits.push((PopupSpot::Tile(tile::MUTE), mute));
    let track = Rect::new(mute.right() + 8.0 * s, y, w - p - mute.right() - 8.0 * s, ROW_H * s);
    draw_slider(app, track, if muted { 0.0 } else { vol as f32 / 100.0 }, app.popup.slide == Some(slider::VOLUME), s);
    hits.push((PopupSpot::Slider(slider::VOLUME), track));
    (mute, track)
}

// ---------- The sound page ----------

const HEAD_H: f32 = 44.0;
const LABEL_H: f32 = 28.0;
const OUT_H: f32 = 40.0;
const APP_H: f32 = 56.0;
const LINK_H: f32 = 48.0;
/// Apps listed at most; more are left to Settings' volume mixer.
pub const MAX_APPS: usize = 8;

pub fn sound_size(app: &App, s: f32) -> (f32, f32) {
    let outs = app.mixer.outputs.len().max(1) as f32;
    let apps = app.mixer.apps.len().clamp(1, MAX_APPS) as f32;
    let h = 8.0 + HEAD_H + ROW_H + 8.0 + LABEL_H + outs * OUT_H + 8.0 + LABEL_H + apps * APP_H + 8.0 + LINK_H;
    (CONTROL_W * s, h * s)
}

pub fn draw_sound(app: &mut App, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let hover = app.popup.hover;
    let p = PAD * s;
    let mut y = draw_head(app, "Sound", false, w, s, hits);
    // The volume of the output in use, as in the control center.
    draw_volume(app, y, w, s, hits);
    y += ROW_H * s + 8.0 * s;
    // The outputs: the one in use has a check.
    app.gfx.fill(Rect::new(0.0, y, w, 1.0), paint::line(), 0.0);
    app.gfx.text("Output", p, y + 8.0 * s, w - 2.0 * p, 12.0 * s, 600, paint::dim(Fill::None), Align::Left, 1, 0.0);
    y += LABEL_H * s;
    let outputs = app.mixer.outputs.clone();
    if outputs.is_empty() {
        app.gfx.text("No sound outputs", p, y + 12.0 * s, w - 2.0 * p, 13.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
        y += OUT_H * s;
    }
    for (n, o) in outputs.iter().enumerate() {
        let r = Rect::new(p - 8.0 * s, y, w - 2.0 * p + 16.0 * s, OUT_H * s);
        let current = app.mixer.default.as_deref() == Some(&o.id);
        if current {
            app.gfx.fill(r, paint::tone(Fill::None, 0.08), 10.0 * s);
        }
        if hover == Some(PopupSpot::Output(n)) {
            app.gfx.fill(r, paint::hover(), 10.0 * s);
        }
        draw_icon(app, o.kind.icon(), Rect::new(p, y + 10.0 * s, 20.0 * s, 20.0 * s), if current { paint::text(Fill::None) } else { paint::dim(Fill::None) }, s);
        app.gfx.text(&o.name, p + 32.0 * s, y + 11.0 * s, w - 2.0 * p - 60.0 * s, 13.0 * s, if current { 500 } else { 400 }, paint::text(Fill::None), Align::Left, 1, 0.0);
        if current {
            draw_icon(app, "check", Rect::new(w - p - 18.0 * s, y + 11.0 * s, 18.0 * s, 18.0 * s), paint::text(Fill::None), s);
        }
        hits.push((PopupSpot::Output(n), r));
        y += OUT_H * s;
    }
    // Each app's volume.
    y += 8.0 * s;
    app.gfx.fill(Rect::new(0.0, y, w, 1.0), paint::line(), 0.0);
    app.gfx.text("Apps", p, y + 8.0 * s, w - 2.0 * p, 12.0 * s, 600, paint::dim(Fill::None), Align::Left, 1, 0.0);
    y += LABEL_H * s;
    let apps = app.mixer.apps.clone();
    if apps.is_empty() {
        app.gfx.text("No app is playing sound", p, y + 20.0 * s, w - 2.0 * p, 13.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
        y += APP_H * s;
    }
    for (n, a) in apps.iter().take(MAX_APPS).enumerate() {
        let icon = Rect::new(p, y + (APP_H * s - 24.0 * s) / 2.0, 24.0 * s, 24.0 * s);
        let file = a.exe.as_ref().and_then(|e| app.icon_of(&format!("sound:{e}")).cloned());
        match file {
            Some(f) => {
                app.gfx.image(&f, icon, Fit::Contain, 0.0, 1.0);
            }
            None => draw_icon(app, if a.key == crate::mixer::SYSTEM { "bell" } else { "app" }, centered(icon, 20.0 * s), paint::dim(Fill::None), s),
        }
        let tx = icon.right() + 12.0 * s;
        let mute = Rect::new(w - p - 30.0 * s, y + (APP_H * s - 36.0 * s) / 2.0, 36.0 * s, 36.0 * s);
        app.gfx.text(&a.name, tx, y + 8.0 * s, mute.x - tx - 4.0 * s, 12.0 * s, 400, if a.muted { paint::dim(Fill::None) } else { paint::text(Fill::None) }, Align::Left, 1, 0.0);
        let track = Rect::new(tx - 9.0 * s, y + 22.0 * s, mute.x - tx + 9.0 * s, 28.0 * s);
        let which = slider::APP + n as u8;
        draw_slider(app, track, if a.muted { 0.0 } else { a.volume as f32 / 100.0 }, app.popup.slide == Some(which), s);
        hits.push((PopupSpot::Slider(which), track));
        if hover == Some(PopupSpot::AppMute(n)) {
            app.gfx.fill(mute, paint::hover(), 10.0 * s);
        }
        draw_icon(app, if a.muted || a.volume == 0 { "volumeX" } else { "sound" }, centered(mute, 18.0 * s), if a.muted { paint::dim(Fill::None) } else { paint::text(Fill::None) }, s);
        hits.push((PopupSpot::AppMute(n), mute));
        y += APP_H * s;
    }
    // Everything else is in Settings.
    y += 8.0 * s;
    app.gfx.fill(Rect::new(0.0, y, w, 1.0), paint::line(), 0.0);
    let link = Rect::new(p - 8.0 * s, y + 8.0 * s, w - 2.0 * p + 16.0 * s, 32.0 * s);
    if hover == Some(PopupSpot::Tile(tile::MORE_SOUND)) {
        app.gfx.fill(link, paint::hover(), 8.0 * s);
    }
    app.gfx.text("More sound settings", p, link.y + 8.0 * s, link.w - 40.0 * s, 13.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
    draw_icon(app, "chevronRight", Rect::new(w - p - 16.0 * s, link.y + 8.0 * s, 16.0 * s, 16.0 * s), paint::dim(Fill::None), s);
    hits.push((PopupSpot::Tile(tile::MORE_SOUND), link));
}

/// A page's back arrow and name.
/// A panel's title; with `back`, an arrow back to the control center before it (its own pages
/// only: the network and sound panels stand alone).
fn draw_head(app: &mut App, title: &str, back: bool, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) -> f32 {
    let p = PAD * s;
    let y = 8.0 * s;
    let mut x = p;
    if back {
        let b = Rect::new(p - 8.0 * s, y + 4.0 * s, 36.0 * s, 36.0 * s);
        if app.popup.hover == Some(PopupSpot::Tile(tile::BACK)) {
            app.gfx.fill(b, paint::hover(), 10.0 * s);
        }
        draw_icon(app, "chevronLeft", centered(b, 18.0 * s), paint::text(Fill::None), s);
        hits.push((PopupSpot::Tile(tile::BACK), b));
        x = b.right() + 6.0 * s;
    }
    app.gfx.text(title, x, y + 12.0 * s, w - x - p, 15.0 * s, 600, paint::text(Fill::None), Align::Left, 1, 0.0);
    y + HEAD_H * s
}

/// A section's name, with a line above it unless it is the first.
fn draw_label(app: &mut App, text: &str, y: f32, w: f32, s: f32, line: bool) {
    if line {
        app.gfx.fill(Rect::new(0.0, y, w, 1.0), paint::line(), 0.0);
    }
    app.gfx.text(text, PAD * s, y + 8.0 * s, w - 2.0 * PAD * s, 12.0 * s, 600, paint::dim(Fill::None), Align::Left, 1, 0.0);
}

/// An on/off switch, its right edge at `right`, centred on `cy`.
pub fn draw_switch(app: &mut App, right: f32, cy: f32, on: bool, hovered: bool, s: f32) -> Rect {
    let (w, h) = (38.0 * s, 22.0 * s);
    let r = Rect::new(right - w, cy - h / 2.0, w, h);
    let track = paint::tone(Fill::None, match (on, hovered) { (true, true) => 1.0, (true, false) => 0.90, (false, true) => 0.24, (false, false) => 0.16 });
    app.gfx.fill(r, track, h / 2.0);
    let k = h - 6.0 * s;
    let kx = if on { r.right() - 3.0 * s - k } else { r.x + 3.0 * s };
    app.gfx.fill(Rect::new(kx, r.y + 3.0 * s, k, k), if on { paint::ink(1.0) } else { paint::tone(Fill::None, 0.95) }, k / 2.0);
    r
}

/// A link to a Settings page at the bottom of a page.
fn draw_link(app: &mut App, text: &str, t: u8, y: f32, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let p = PAD * s;
    app.gfx.fill(Rect::new(0.0, y, w, 1.0), paint::line(), 0.0);
    let link = Rect::new(p - 8.0 * s, y + 8.0 * s, w - 2.0 * p + 16.0 * s, 32.0 * s);
    if app.popup.hover == Some(PopupSpot::Tile(t)) {
        app.gfx.fill(link, paint::hover(), 8.0 * s);
    }
    app.gfx.text(text, p, link.y + 8.0 * s, link.w - 40.0 * s, 13.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
    draw_icon(app, "chevronRight", Rect::new(w - p - 16.0 * s, link.y + 8.0 * s, 16.0 * s, 16.0 * s), paint::dim(Fill::None), s);
    hits.push((PopupSpot::Tile(t), link));
}

// ---------- The network page ----------

const NET_ROW_H: f32 = 50.0;

pub fn network_size(app: &App, s: f32) -> (f32, f32) {
    let c = &app.controls;
    let mut h = 8.0 + HEAD_H;
    if !c.wired.is_empty() {
        h += c.wired.len() as f32 * NET_ROW_H + 8.0;
    }
    if let Some(on) = c.wifi {
        h += 8.0 + NET_ROW_H;
        if on {
            h += c.wlans.len().clamp(1, crate::controls::MAX_WLANS) as f32 * NET_ROW_H;
        }
        h += 8.0;
    }
    h += LINK_H;
    (CONTROL_W * s, h * s)
}

/// A device row of the network page: icon, name, state, and its switch (the only thing that
/// takes a click: switching a wired adapter asks Windows for consent).
#[allow(clippy::too_many_arguments)]
fn device_row(app: &mut App, icon_name: &'static str, name: &str, sub: &str, on: bool, spot: PopupSpot, y: f32, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let p = PAD * s;
    let fg = if on { paint::text(Fill::None) } else { paint::dim(Fill::None) };
    draw_icon(app, icon_name, Rect::new(p, y + 15.0 * s, 20.0 * s, 20.0 * s), fg, s);
    let tw = w - 2.0 * p - 32.0 * s - 56.0 * s;
    app.gfx.text(name, p + 32.0 * s, y + 8.0 * s, tw, 13.0 * s, 600, paint::text(Fill::None), Align::Left, 1, 0.0);
    app.gfx.text(sub, p + 32.0 * s, y + 27.0 * s, tw, 12.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
    let hovered = app.popup.hover == Some(spot);
    let sw = draw_switch(app, w - p, y + NET_ROW_H * s / 2.0, on, hovered, s);
    hits.push((spot, sw.inset(-6.0 * s)));
}

pub fn draw_network(app: &mut App, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let hover = app.popup.hover;
    let p = PAD * s;
    let mut y = draw_head(app, "Network", false, w, s, hits);
    let c = app.controls.clone();
    let mut first = true;
    if !c.wired.is_empty() {
        first = false;
        for (n, a) in c.wired.iter().enumerate() {
            let sub = match (a.enabled, a.connected) {
                _ if c.refused.as_ref() == Some(&a.name) => "Not changed",
                (false, _) => "Off",
                (true, false) => "No cable",
                (true, true) => "Connected",
            };
            device_row(app, "network", &a.name, sub, a.enabled, PopupSpot::Wired(n), y, w, s, hits);
            y += NET_ROW_H * s;
        }
        y += 8.0 * s;
    }
    if let Some(on) = c.wifi {
        // Each device row names itself: a line between the wired and the Wi-Fi part is enough.
        if !first {
            app.gfx.fill(Rect::new(0.0, y, w, 1.0), paint::line(), 0.0);
        }
        y += 8.0 * s;
        let joined = c.wlans.iter().find(|n| n.connected).map(|n| n.ssid.clone());
        // The network joined has its own row, checked, just below.
        let sub = match (on, joined) {
            (false, _) => "Off",
            (true, Some(_)) => "On",
            (true, None) => "Not connected",
        };
        device_row(app, if on { "wifi" } else { "wifiOff" }, "Wi-Fi", sub, on, PopupSpot::Tile(tile::WIFI_SWITCH), y, w, s, hits);
        y += NET_ROW_H * s;
        if on && c.wlans.is_empty() {
            app.gfx.text("Looking for networks…", p + 32.0 * s, y + 16.0 * s, w - 2.0 * p - 32.0 * s, 13.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
            y += NET_ROW_H * s;
        }
        if on {
            for (n, net) in c.wlans.iter().take(crate::controls::MAX_WLANS).enumerate() {
                let r = Rect::new(p - 8.0 * s, y, w - 2.0 * p + 16.0 * s, NET_ROW_H * s);
                if net.connected {
                    app.gfx.fill(r, paint::tone(Fill::None, 0.08), 10.0 * s);
                }
                if hover == Some(PopupSpot::Wlan(n)) && !net.connected {
                    app.gfx.fill(r, paint::hover(), 10.0 * s);
                }
                // The signal: a weak network's name is fainter.
                let a = 0.45 + 0.55 * (net.signal as f32 / 100.0);
                draw_icon(app, "wifi", Rect::new(p + 2.0 * s, y + 17.0 * s, 16.0 * s, 16.0 * s), paint::tone(Fill::None, a), s);
                let join = c.join.as_ref().filter(|j| j.ssid == net.ssid);
                let sub = match (net.connected, net.saved, net.secure) {
                    (true, _, _) => "Connected",
                    _ if join.is_some_and(|j| j.failed) => "Could not connect",
                    _ if join.is_some() => "Connecting…",
                    (false, true, _) => "Saved",
                    (false, false, false) => "Open",
                    (false, false, true) => "Secured, set up in Settings",
                };
                let tw = w - 2.0 * p - 32.0 * s - 30.0 * s;
                app.gfx.text(&net.ssid, p + 32.0 * s, y + 8.0 * s, tw, 13.0 * s, 600, paint::text(Fill::None), Align::Left, 1, 0.0);
                app.gfx.text(sub, p + 32.0 * s, y + 27.0 * s, tw, 12.0 * s, 400, paint::dim(Fill::None), Align::Left, 1, 0.0);
                let mark = Rect::new(w - p - 18.0 * s, y + 16.0 * s, 18.0 * s, 18.0 * s);
                if net.connected {
                    draw_icon(app, "check", mark, paint::text(Fill::None), s);
                } else if net.secure && !net.saved {
                    draw_icon(app, "lock", centered(mark, 15.0 * s), paint::dim(Fill::None), s);
                }
                hits.push((PopupSpot::Wlan(n), r));
                y += NET_ROW_H * s;
            }
        }
        y += 8.0 * s;
    }
    draw_link(app, "More network settings", tile::MORE_NETWORK, y, w, s, hits);
}

// ---------- The dock page ----------

const DOCK_SWITCHES: [(u8, &str); 4] = [(crate::ui::setting::ALWAYS_SHOW, "Always show the dock"), (crate::ui::setting::OVER_FULL_SCREEN, "Show over full-screen windows"), (crate::ui::setting::ALL_DISPLAYS, "Show on all displays"), (crate::ui::setting::AUTOSTART, "Start with Windows")];
const ENGINES: [&str; 4] = ["Bing", "Google", "DuckDuckGo", "Off"];

pub fn dock_size(s: f32) -> (f32, f32) {
    let h = 8.0 + HEAD_H + DOCK_SWITCHES.len() as f32 * OUT_H + 8.0 + LABEL_H + ENGINES.len() as f32 * OUT_H + 8.0 + LINK_H;
    (CONTROL_W * s, h * s)
}

pub fn draw_dock(app: &mut App, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let hover = app.popup.hover;
    let p = PAD * s;
    let mut y = draw_head(app, "Dock", true, w, s, hits);
    // The link to the decor page ends the title's line: a row of its own would not fit 1080p
    // at 200 %.
    let r = Rect::new(w - p - 80.0 * s, 12.0 * s, 88.0 * s, 36.0 * s);
    if hover == Some(PopupSpot::Tile(tile::DECOR)) {
        app.gfx.fill(r, paint::hover(), 10.0 * s);
    }
    app.gfx.text("Decor", r.x + 12.0 * s, r.y + 9.0 * s, 48.0 * s, 13.0 * s, 400, paint::text(Fill::None), Align::Left, 1, 0.0);
    draw_icon(app, "chevronRight", Rect::new(w - p - 16.0 * s, r.y + 10.0 * s, 16.0 * s, 16.0 * s), paint::dim(Fill::None), s);
    hits.push((PopupSpot::Tile(tile::DECOR), r));
    for (n, label) in DOCK_SWITCHES {
        let on = match n {
            crate::ui::setting::ALWAYS_SHOW => !app.store.flag("autoHide"),
            crate::ui::setting::ALL_DISPLAYS => app.store.flag("allDisplays"),
            crate::ui::setting::OVER_FULL_SCREEN => app.store.flag("overFullScreen"),
            _ => !app.qa && crate::install::autostart(),
        };
        let r = Rect::new(p - 8.0 * s, y, w - 2.0 * p + 16.0 * s, OUT_H * s);
        let hovered = hover == Some(PopupSpot::Setting(n));
        if hovered {
            app.gfx.fill(r, paint::hover(), 10.0 * s);
        }
        app.gfx.text(label, p, y + 11.0 * s, w - 2.0 * p - 56.0 * s, 13.0 * s, 400, paint::text(Fill::None), Align::Left, 1, 0.0);
        draw_switch(app, w - p, y + OUT_H * s / 2.0, on, hovered, s);
        hits.push((PopupSpot::Setting(n), r));
        y += OUT_H * s;
    }
    y += 8.0 * s;
    draw_label(app, "Web search in the launcher", y, w, s, true);
    y += LABEL_H * s;
    let web = app.web_search();
    for (n, name) in ENGINES.iter().enumerate() {
        let current = match crate::ui::WEB.get(n) {
            Some((_, _, url)) => web == *url,
            None => web.is_empty(),
        };
        let r = Rect::new(p - 8.0 * s, y, w - 2.0 * p + 16.0 * s, OUT_H * s);
        if current {
            app.gfx.fill(r, paint::tone(Fill::None, 0.08), 10.0 * s);
        }
        if hover == Some(PopupSpot::Engine(n)) {
            app.gfx.fill(r, paint::hover(), 10.0 * s);
        }
        app.gfx.text(name, p, y + 11.0 * s, w - 2.0 * p - 28.0 * s, 13.0 * s, if current { 500 } else { 400 }, paint::text(Fill::None), Align::Left, 1, 0.0);
        if current {
            draw_icon(app, "check", Rect::new(w - p - 18.0 * s, y + 11.0 * s, 18.0 * s, 18.0 * s), paint::text(Fill::None), s);
        }
        hits.push((PopupSpot::Engine(n), r));
        y += OUT_H * s;
    }
    y += 8.0 * s;
    draw_link(app, "Windows taskbar settings", tile::MORE_TASKBAR, y, w, s, hits);
}

// ---------- The decor page ----------

/// Wide enough for the longest label under an item ("No room now", "Watering can") at 12.
const DECOR_W: f32 = 528.0;
const ITEM_H: f32 = 72.0;
const ITEM_GAP: f32 = 6.0;
const ITEM_COLS: usize = 6;
const DECOR_SWITCHES: [(u8, &str, &str); 3] = [(crate::ui::setting::GARDEN, "garden", "Garden"), (crate::ui::setting::SHELF, "shelf", "Shelf"), (crate::ui::setting::WOOD_FRAME, "wood_frame", "Wood frame")];

pub fn decor_size(s: f32) -> (f32, f32) {
    let rows = sprites::SHELF.len().div_ceil(ITEM_COLS) as f32;
    let h = 8.0 + HEAD_H + DECOR_SWITCHES.len() as f32 * OUT_H + 8.0 + rows * ITEM_H + (rows - 1.0) * ITEM_GAP + PAD;
    (DECOR_W * s, h * s)
}

/// The decor's switches, and the shelf's items: a click puts one on the dock or takes it off.
pub fn draw_decor(app: &mut App, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let hover = app.popup.hover;
    let p = PAD * s;
    let mut y = draw_head(app, "Decor", true, w, s, hits);
    app.gfx.text("Drag items onto the dock", p, 22.0 * s, w - 2.0 * p, 12.0 * s, 400, paint::dim(Fill::None), Align::Right, 1, 0.0);
    for (n, key, label) in DECOR_SWITCHES {
        let r = Rect::new(p - 8.0 * s, y, w - 2.0 * p + 16.0 * s, OUT_H * s);
        let hovered = hover == Some(PopupSpot::Setting(n));
        if hovered {
            app.gfx.fill(r, paint::hover(), 10.0 * s);
        }
        app.gfx.text(label, p, y + 11.0 * s, w - 2.0 * p - 56.0 * s, 13.0 * s, 400, paint::text(Fill::None), Align::Left, 1, 0.0);
        draw_switch(app, w - p, y + OUT_H * s / 2.0, app.store.flag(key), hovered, s);
        hits.push((PopupSpot::Setting(n), r));
        y += OUT_H * s;
    }
    y += 8.0 * s;
    let bar = app.popup.bar;
    let layout = (bar < app.bars.len()).then(|| crate::view::bar_layout(app, bar));
    // Pixels to a cell of the sprites: whole, so that they stay sharp.
    let k = ((2.0 * s) as u32).max(1);
    let tw = (w - 2.0 * p - (ITEM_COLS - 1) as f32 * ITEM_GAP * s) / ITEM_COLS as f32;
    for (n, (name, label)) in sprites::SHELF.into_iter().enumerate() {
        let r = Rect::new(p + (n % ITEM_COLS) as f32 * (tw + ITEM_GAP * s), y + (n / ITEM_COLS) as f32 * (ITEM_H + ITEM_GAP) * s, tw, ITEM_H * s);
        let on = app.store.config().shelf_items.iter().any(|(i, _)| i == name);
        let full = !on && layout.as_ref().is_some_and(|l| crate::view::shelf_room(app, bar, l, name).is_none());
        app.gfx.fill(r, paint::tone(Fill::None, if on { 0.18 } else { 0.07 }), 10.0 * s);
        if hover == Some(PopupSpot::Item(n)) && !full {
            app.gfx.fill(r, paint::hover(), 10.0 * s);
        }
        if on {
            app.gfx.stroke(r.inset(0.5 * s), paint::tone(Fill::None, 0.60), 10.0 * s, 1.0 * s);
        }
        let moment = app.status.moment;
        if let Some(picture) = sprites::picture(sprites::shelf_sprite(name, moment.phase), moment) {
            let (pw, ph) = ((picture.w * k) as f32, (picture.h * k) as f32);
            // Standing on one line above the label.
            let at = Rect::new((r.x + (r.w - pw) / 2.0).round(), (r.y + 50.0 * s - ph).round(), pw, ph);
            crate::view::draw_shelf_item(app, name, k, at, if full { 0.35 } else { 1.0 });
        }
        let (text, colour) = if full { ("No room now", paint::dim(Fill::None)) } else { (label, paint::text(Fill::None)) };
        app.gfx.text(text, r.x, r.y + 53.0 * s, r.w, 12.0 * s, 400, colour, Align::Center, 1, 0.0);
        hits.push((PopupSpot::Item(n), r));
    }
}

// ---------- Power ----------

const POWER_ROWS: [(&str, &str); 5] = [("lock", "Lock"), ("user", "Sign out"), ("sleep", "Sleep"), ("restart", "Restart"), ("shutdown", "Shut down")];
const POWER_W: f32 = 220.0;

pub fn power_size(back: bool, s: f32) -> (f32, f32) {
    let head = if back { HEAD_H } else { 0.0 };
    let w = if back { CONTROL_W } else { POWER_W };
    (w * s, (8.0 + head + POWER_ROWS.len() as f32 * OUT_H + 8.0) * s)
}

pub fn draw_power(app: &mut App, back: bool, w: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let hover = app.popup.hover;
    let p = if back { PAD * s } else { 14.0 * s };
    let mut y = 8.0 * s;
    if back {
        let b = Rect::new(p - 8.0 * s, y + 4.0 * s, 36.0 * s, 36.0 * s);
        if hover == Some(PopupSpot::Tile(tile::BACK)) {
            app.gfx.fill(b, paint::hover(), 10.0 * s);
        }
        draw_icon(app, "chevronLeft", centered(b, 18.0 * s), paint::text(Fill::None), s);
        hits.push((PopupSpot::Tile(tile::BACK), b));
        app.gfx.text("Power", b.right() + 6.0 * s, y + 12.0 * s, w - b.right() - p, 15.0 * s, 600, paint::text(Fill::None), Align::Left, 1, 0.0);
        y += HEAD_H * s;
    }
    for (n, (icon, name)) in POWER_ROWS.iter().enumerate() {
        let r = Rect::new(p - 8.0 * s, y, w - 2.0 * p + 16.0 * s, OUT_H * s);
        if hover == Some(PopupSpot::Power(n)) {
            app.gfx.fill(r, paint::hover(), 10.0 * s);
        }
        draw_icon(app, icon, Rect::new(p, y + 10.0 * s, 20.0 * s, 20.0 * s), paint::text(Fill::None), s);
        app.gfx.text(name, p + 32.0 * s, y + 11.0 * s, w - 2.0 * p - 32.0 * s, 13.0 * s, 400, paint::text(Fill::None), Align::Left, 1, 0.0);
        hits.push((PopupSpot::Power(n), r));
        y += OUT_H * s;
    }
}

/// A slider: a thin track, filled up to `v` (0 to 1), and a round knob.
fn draw_slider(app: &mut App, r: Rect, v: f32, held: bool, s: f32) {
    let v = v.clamp(0.0, 1.0);
    let k = 18.0 * s;
    let track = Rect::new(r.x + k / 2.0, r.y + r.h / 2.0 - 3.0 * s, r.w - k, 6.0 * s);
    app.gfx.fill(track, paint::tone(Fill::None, 0.16), 3.0 * s);
    app.gfx.fill(Rect::new(track.x, track.y, track.w * v, track.h), paint::tone(Fill::None, 0.92), 3.0 * s);
    let cx = track.x + track.w * v;
    let knob = Rect::new(cx - k / 2.0, r.y + (r.h - k) / 2.0, k, k);
    app.gfx.fill(knob.inset(-s), paint::shade(0.22), k / 2.0 + s);
    app.gfx.fill(knob, paint::tone(Fill::None, if held { 0.92 } else { 1.0 }), k / 2.0);
}

// ---------- Calendar ----------

const CAL_W: f32 = 324.0;
const CELL: f32 = 40.0;

pub fn calendar_size(s: f32) -> (f32, f32) {
    (CAL_W * s, (GRID_TOP + 6.0 * CELL + 12.0 + 48.0) * s)
}

const GRID_TOP: f32 = 124.0;

/// Today, as (year, month 1-12, day). A QA run uses a fixed day.
pub fn today() -> (i32, u32, u32) {
    if crate::qa() {
        return (2026, 12, 15);
    }
    // SAFETY: a plain read of the local time.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (i32::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay))
}

/// The month `offset` months from (year, month).
pub fn add_months(y: i32, m: u32, offset: i32) -> (i32, u32) {
    let n = y * 12 + m as i32 - 1 + offset;
    (n.div_euclid(12), (n.rem_euclid(12) + 1) as u32)
}

pub fn days_in(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// 0 for Sunday … 6 for Saturday.
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d as i32).rem_euclid(7)) as u32
}

/// The first day of the week for this user, 0 for Sunday … 6 for Saturday.
fn first_weekday() -> u32 {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK};
    if crate::qa() {
        return 0;
    }
    let mut b = [0u16; 4];
    // SAFETY: writes into a local buffer of the given size; null means the user's locale.
    let n = unsafe { GetLocaleInfoEx(None, LOCALE_IFIRSTDAYOFWEEK, Some(&mut b)) };
    // Windows counts from Monday (0) to Sunday (6).
    let w = if n > 1 { u32::from(b[0].saturating_sub(u16::from(b'0'))) } else { 6 };
    (w + 1) % 7
}

/// A date in this user's words, with a format such as "MMMM yyyy" or "ddd".
fn date_text(y: i32, m: u32, d: u32, format: &str) -> String {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::Globalization::{ENUM_DATE_FORMATS_FLAGS, GetDateFormatEx};
    let st = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, wDayOfWeek: weekday(y, m, d) as u16, ..Default::default() };
    let f = windows::core::HSTRING::from(format);
    let mut b = [0u16; 128];
    // SAFETY: writes into a local buffer of the given size.
    let n = unsafe { GetDateFormatEx(None, ENUM_DATE_FORMATS_FLAGS(0), Some(&st), &f, Some(&mut b), None) };
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}

pub fn month_title(offset: i32) -> String {
    let (y, m, _) = today();
    let (y, m) = add_months(y, m, offset);
    date_text(y, m, 1, "MMMM yyyy")
}

pub fn draw_calendar(app: &mut App, month: i32, w: f32, h: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let hover = app.popup.hover;
    let p = 20.0 * s;
    let (ty, tm, td) = today();
    // Today's whole date (the dock shows the time); from another month, a click comes back.
    let long = date_text(ty, tm, td, "dddd, MMMM d, yyyy");
    let today_r = Rect::new(p - 6.0 * s, 14.0 * s, w - 2.0 * p + 12.0 * s, 32.0 * s);
    if month != 0 && hover == Some(PopupSpot::Tile(tile::TODAY)) {
        app.gfx.fill(today_r, paint::hover(), 8.0 * s);
    }
    app.gfx.text(&long, p, 20.0 * s, w - 2.0 * p, 15.0 * s, 600, paint::text(Fill::None), Align::Left, 1, 0.0);
    hits.push((PopupSpot::Tile(tile::TODAY), today_r));
    app.gfx.fill(Rect::new(0.0, 60.0 * s, w, 1.0), paint::line(), 0.0);
    // The month, with previous and next.
    let (y, m) = add_months(ty, tm, month);
    app.gfx.text(&date_text(y, m, 1, "MMMM yyyy"), p, 78.0 * s, w - 2.0 * p - 72.0 * s, 15.0 * s, 600, paint::text(Fill::None), Align::Left, 1, 0.0);
    for (n, (d, name)) in [(-1, "chevronLeft"), (1, "chevronRight")].into_iter().enumerate() {
        let b = Rect::new(w - p - 64.0 * s + n as f32 * 34.0 * s, 72.0 * s, 30.0 * s, 30.0 * s);
        if hover == Some(PopupSpot::Month(d)) {
            app.gfx.fill(b, paint::hover(), 8.0 * s);
        }
        draw_icon(app, name, centered(b, 16.0 * s), paint::text(Fill::None), s);
        hits.push((PopupSpot::Month(d), b));
    }
    // The days of the week and the grid, six weeks long so the panel never changes size.
    let first = first_weekday();
    let cw = (w - 2.0 * p + 8.0 * s) / 7.0;
    let gx = p - 4.0 * s;
    // A known week: 4 January 2026 was a Sunday.
    for c in 0..7u32 {
        let wd = (first + c) % 7;
        let name: String = date_text(2026, 1, 4 + wd, "ddd").chars().take(2).collect();
        app.gfx.text(&name, gx + c as f32 * cw, 106.0 * s, cw, 12.0 * s, 500, paint::dim(Fill::None), Align::Center, 1, 0.0);
    }
    let lead = (weekday(y, m, 1) + 7 - first) % 7;
    let (py, pm) = add_months(y, m, -1);
    let prev_days = days_in(py, pm);
    let days = days_in(y, m);
    for cell in 0..42u32 {
        let (row, col) = (cell / 7, cell % 7);
        let r = Rect::new(gx + col as f32 * cw, GRID_TOP * s + row as f32 * CELL * s, cw, CELL * s);
        let (d, inside) = if cell < lead {
            (prev_days - lead + cell + 1, false)
        } else if cell - lead < days {
            (cell - lead + 1, true)
        } else {
            (cell - lead - days + 1, false)
        };
        let is_today = inside && month == 0 && d == td;
        if is_today {
            let side = 32.0 * s;
            app.gfx.fill(centered(r, side), paint::tone(Fill::None, 0.92), side / 2.0);
        }
        let c = if is_today {
            paint::ink(1.0)
        } else if inside {
            paint::text(Fill::None)
        } else {
            paint::tone(Fill::None, liquid_look::style::MUTED)
        };
        app.gfx.text(&d.to_string(), r.x, r.y + (r.h - 18.0 * s) / 2.0, r.w, 13.0 * s, if is_today { 600 } else { 400 }, c, Align::Center, 1, 0.0);
    }
    // Windows' notifications, one click away, a link like the other panels' footers.
    draw_link(app, "Notifications", tile::NOTIFICATIONS, h - 48.0 * s, w, s, hits);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(weekday(2026, 1, 4), 0, "4 January 2026 was a Sunday");
        assert_eq!(weekday(2026, 12, 15), 2, "15 December 2026 is a Tuesday");
        assert_eq!(days_in(2028, 2), 29);
        assert_eq!(days_in(2100, 2), 28);
        assert_eq!(add_months(2026, 12, 1), (2027, 1));
        assert_eq!(add_months(2026, 1, -1), (2025, 12));
        assert_eq!(add_months(2026, 3, -15), (2024, 12));
    }
}
