//! Where everything on the dock goes, what a click or a key means there, and what each button is
//! called: decisions only, no Windows types, so all of it is tested on any system. Measures named
//! in `Metrics` are device-independent pixels; everything else is pixels, with the dock's top left
//! corner at 0, 0.

use crate::config::{self, Size, WindowsOn};
use crate::draw::Rect;
use crate::logic;
use crate::taskgroup::{Combine, Show};
use crate::traydata::TrayId;
use liquid_look::{decor, frame, sprites};
use liquid_look::theme::{EndArt, Theme};
use std::ops::Range;

/// The dock's measures (device-independent pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub bar_h: f32,
    pub button: f32,
    pub icon: f32,
    /// A notification area button's width (as tall as the others).
    pub small: f32,
    /// Between the dock and the screen's edges.
    pub margin: f32,
    pub radius: f32,
    /// A button's corners, docked or not.
    pub button_radius: f32,
    /// Between buttons, and between the dock's end and its first button.
    pub gap: f32,
    /// Between the apps and the notification area.
    pub zone_gap: f32,
    pub label_text: f32,
    /// The widest a button's label gets.
    pub label_max: f32,
    /// The show-desktop strip at the far right.
    pub strip: f32,
    /// Pixel art at both ends, where there is room to spare.
    pub art: bool,
    /// The wooden frame instead of glass (`liquid_look::frame`): its posts stay free.
    pub frame: bool,
}

impl Metrics {
    pub const STANDARD: Metrics = Metrics { bar_h: 48.0, button: 40.0, icon: 24.0, small: 28.0, margin: 6.0, radius: 16.0, button_radius: 12.0, gap: 4.0, zone_gap: 12.0, label_text: 12.0, label_max: 160.0, strip: 12.0, art: false, frame: false };
    pub const COMPACT: Metrics = Metrics { bar_h: 36.0, button: 32.0, icon: 16.0, small: 24.0, ..Metrics::STANDARD };
    pub const TOUCH: Metrics = Metrics { bar_h: 56.0, button: 48.0, icon: 28.0, small: 40.0, ..Metrics::STANDARD };

    /// The measures a theme gives for the settings' `size` and `docked`. What a theme does not
    /// hold (the notification buttons, the labels, the strip) comes from the size's constant.
    pub fn from_theme(theme: &Theme, size: Size, docked: bool) -> Metrics {
        let (base, of) = match size {
            Size::Standard => (Metrics::STANDARD, &theme.size.standard),
            Size::Compact => (Metrics::COMPACT, &theme.size.compact),
            Size::Touch => (Metrics::TOUCH, &theme.size.touch),
        };
        let (l, r) = (&theme.layout, &theme.radius);
        let (margin, radius) = if docked { (l.margin_docked, r.bar_docked) } else { (l.margin_floating, r.bar) };
        Metrics { bar_h: of.bar, button: of.button, icon: of.icon, small: base.small.min(of.button), margin, radius, button_radius: r.button, gap: l.button_gap, zone_gap: l.zone_gap, art: l.end_art != EndArt::None, ..base }
    }

    /// The same sizes against the screen's edge instead of floating.
    pub const fn docked(self) -> Metrics {
        Metrics { margin: 0.0, radius: 0.0, ..self }
    }
}

/// The screen edge the dock is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Bottom,
    Top,
}

/// Everything that can be on the dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Start,
    Search,
    TaskView,
    Sofa,
    /// An app's button (its index in the dock's items).
    Item(usize),
    /// The menu of everything that did not fit.
    More,
    Media,
    MediaPlay,
    /// The menu of hidden notification icons.
    Chevron,
    /// A shown notification icon.
    Tray(TrayId),
    Input,
    Net,
    Volume,
    Battery,
    Control,
    Clock,
    Notifications,
    ShowDesktop,
}

/// What gives way first on a screen too narrow for all of it (after the notification icons).
/// What is dropped stays reachable through `More`.
const DROP: [Target; 14] = [
    Target::Sofa,
    Target::Search,
    Target::TaskView,
    Target::Input,
    Target::Control,
    Target::Battery,
    Target::Volume,
    Target::Net,
    Target::ShowDesktop,
    Target::Notifications,
    Target::Clock,
    Target::Chevron,
    Target::Start,
    Target::More,
];

/// Notification icons give way before fewer apps than this are left on the dock.
const KEEP_APPS: usize = 3;

/// An app's button: its label's width in pixels (0: an icon only).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemIn {
    pub label: f32,
    pub active: bool,
}

pub struct Input<'a> {
    /// The dock's size (pixels).
    pub w: f32,
    pub h: f32,
    pub scale: f32,
    pub edge: Edge,
    pub metrics: Metrics,
    /// Before the apps.
    pub start: &'a [Target],
    pub items: &'a [ItemIn],
    /// Nice to have, with their widths: gone, not in the menu, as soon as space is short.
    pub extras: &'a [(Target, f32)],
    /// Shown notification icons, and whether there are hidden ones too.
    pub tray: &'a [TrayId],
    pub tray_hidden: bool,
    /// After the notification icons, with their widths.
    pub end: &'a [(Target, f32)],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub target: Target,
    /// Where it is drawn: always inside the dock.
    pub rect: Rect,
    /// Where a click means it: reaches the screen's edge, past the dock's end when it floats.
    pub hit: Rect,
    /// An app's button drawn with its label.
    pub label: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// Left to right.
    pub places: Vec<Place>,
    /// What did not fit, for the `More` menu.
    pub hidden: Vec<Target>,
    /// Notification icons still on the dock; the rest are behind the chevron.
    pub tray: usize,
    pub art: Option<Art>,
}

/// Where the pixel art goes: whole pixels inside the dock, clear of every button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Art {
    pub left: Rect,
    pub right: Rect,
    /// Pixels to a cell of the sprites (`liquid_look::decor`).
    pub scale: u32,
}

fn inside(r: &Rect, x: f32, y: f32) -> bool {
    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
}

impl Layout {
    /// The same with the apps numbered from `first`: the dock's own start in a list of every
    /// dock's buttons.
    pub fn items_from(mut self, first: usize) -> Layout {
        for t in self.places.iter_mut().map(|p| &mut p.target).chain(&mut self.hidden) {
            if let Target::Item(n) = t {
                *n += first;
            }
        }
        self
    }

    /// What a click at a point (dock pixels; outside the dock in its margin too) is on.
        pub fn hit(&self, x: f32, y: f32) -> Option<Target> {
        self.places.iter().find(|p| inside(&p.hit, x, y)).map(|p| p.target)
    }
}

fn row(widths: &[(Target, f32)], gap: f32) -> f32 {
    widths.iter().map(|(_, w)| w).sum::<f32>() + gap * widths.len().saturating_sub(1) as f32
}

/// The apps shown when `k` fit: the first ones, the last of them giving its place to the active
/// app when that is further along.
fn shown(items: &[ItemIn], k: usize) -> Vec<usize> {
    let mut v: Vec<usize> = (0..k.min(items.len())).collect();
    if let Some(a) = items.iter().position(|i| i.active)
        && a >= k
        && let Some(last) = v.last_mut()
    {
        *last = a;
    }
    v
}

/// Places everything. Nothing is ever outside the dock, whatever its size.
pub fn layout(i: &Input) -> Layout {
    with_art(i).unwrap_or_else(|| place(i, inner(i)))
}

/// How far in from the dock's two ends the buttons start: past the frame's posts when it is on.
fn inner(i: &Input) -> f32 {
    let gap = (i.metrics.gap * i.scale).round();
    let post = (sprites::cell(i.h) * frame::POST) as f32;
    // (On a dock of a few buttons' width the buttons go over the posts rather than give way.)
    if i.metrics.frame && i.w >= 10.0 * post { post.max(gap) } else { gap }
}

/// The layout with the art at both ends; None when it is off or anything would have to give way
/// for it: a label, what is playing, a tray icon, a button or an app.
fn with_art(i: &Input) -> Option<Layout> {
    let m = &i.metrics;
    let px = |v: f32| (v * i.scale).round();
    let (w, h) = (i.w.max(0.0), i.h.max(0.0));
    // In from the dock's end and edges, far enough to stay inside its rounded corners.
    let pad = px(m.gap).max((0.3 * px(m.radius)).ceil());
    let k = if m.art { decor::scale(h, pad) } else { 0 };
    let (aw, ah) = ((decor::W * k) as f32, (decor::H * k) as f32);
    let end = pad + aw + px(m.gap);
    if k == 0 || w < 2.0 * end {
        return None;
    }
    let mut l = place(i, end);
    let has = |t: Target| l.places.iter().any(|p| p.target == t);
    let labelled = |n: usize| l.places.iter().any(|p| p.target == Target::Item(n) && p.label);
    let complete = l.hidden.is_empty()
        && l.tray == i.tray.len()
        && i.extras.iter().all(|&(t, _)| has(t))
        && i.items.iter().enumerate().all(|(n, x)| x.label <= 0.0 || labelled(n));
    if !complete {
        return None;
    }
    let y = ((h - ah) / 2.0).floor();
    l.art = Some(Art { left: Rect::new(pad, y, aw, ah), right: Rect::new(w - pad - aw, y, aw, ah), scale: k });
    Some(l)
}

/// The cell grid of the wooden frame on a bar `w` by `h` pixels, cells of `k` pixels, whose top
/// is `top` pixels down its window. As `frame::pixels`: the pixels left over widen the middle
/// column and row.
#[derive(Clone, Copy)]
pub struct Grid {
    pub w: u32,
    pub h: u32,
    pub k: u32,
    pub top: f32,
}

impl Grid {
    fn line(v: f32, total: u32, k: u32) -> f32 {
        let (k, mid, rest) = (k as f32, (total / k / 2) as f32, (total % k) as f32);
        let i = (v / k).round();
        if i <= mid { i * k } else { ((v - rest) / k).round().max(mid + 1.0) * k + rest }
    }

    /// The grid line nearest `x`, and nearest `y` of the window.
    pub fn x(&self, x: f32) -> f32 {
        Self::line(x, self.w, self.k)
    }
    pub fn y(&self, y: f32) -> f32 {
        Self::line(y - self.top, self.h, self.k) + self.top
    }

    /// `r` with all four sides on the grid.
    pub fn snap(&self, r: Rect) -> Rect {
        let (x, y) = (self.x(r.x), self.y(r.y));
        Rect::new(x, y, self.x(r.right()) - x, self.y(r.bottom()) - y)
    }
}

/// A button's shallow inset on the frame, in `r` with cells of `c` pixels: the face, then the
/// edges at the top, left, bottom and right. The corner cells are left out; none overlap.
pub fn plate(r: Rect, c: f32) -> [Rect; 5] {
    let (w, h) = ((r.w - 2.0 * c).max(0.0), (r.h - 2.0 * c).max(0.0));
    [
        Rect::new(r.x + c, r.y + c, w, h),
        Rect::new(r.x + c, r.y, w, c),
        Rect::new(r.x, r.y + c, c, h),
        Rect::new(r.x + c, r.bottom() - c, w, c),
        Rect::new(r.right() - c, r.y + c, c, h),
    ]
}

/// How strong a plate's edges are: the dark ink at the top and left, the light at the bottom and
/// right.
pub const PLATE_HOVER: (f32, f32) = (0.32, 0.60);
pub const PLATE_ACTIVE: (f32, f32) = (0.55, 0.90);
pub const PLATE_ATTENTION: (f32, f32) = (0.25, 0.47);
/// How strong the amber face of a button asking for attention is.
pub const PLATE_AMBER: f32 = 0.13;

/// The shelf's items a click changes.
pub const CLICKABLE: [&str; 2] = ["cat", "lantern"];

/// The sprite a shelf item is drawn with: the hour's (`sprites::shelf_sprite`), or with `flipped`
/// the other one of a clickable item.
pub fn shelf_form(name: &str, phase: sprites::Phase, flipped: bool) -> &str {
    let hour = sprites::shelf_sprite(name, phase);
    match hour {
        "cat" if flipped => "catsleep",
        "catsleep" if flipped => "cat",
        "lantern_on" if flipped => "lantern_off",
        "lantern_off" if flipped => "lantern_on",
        _ => hour,
    }
}

/// Where the shelf's items stand on a finished layout: `(index, rect)` of those with room.
/// `items` are each one's place (0 to 1000 along the dock of width `w`) and size in cells of `k`
/// pixels. They stand 3 cells above a bar's bottom (`h`), each with a cell of air on both sides,
/// clear of the buttons, the end art and the items before; `ends` pixels at both ends are taken.
pub fn shelf(l: &Layout, items: &[(u32, (u32, u32))], w: f32, h: f32, k: u32, ends: f32) -> Vec<(usize, Rect)> {
    let cell = k as f32;
    let mut taken: Vec<(f32, f32)> = l.places.iter().map(|p| (p.rect.x, p.rect.right())).collect();
    taken.extend(l.art.iter().flat_map(|a| [a.left, a.right]).map(|r| (r.x, r.right())));
    let mut out = Vec::new();
    for (n, &(at, (cw, ch))) in items.iter().enumerate() {
        let x = (at as f32 * w / 1000.0 / cell).floor() * cell;
        let r = Rect::new(x, h - ((ch + 3) * k) as f32, (cw * k) as f32, (ch * k) as f32);
        let (from, to) = (r.x - cell, r.right() + cell);
        if k > 0 && from >= ends && to <= w - ends && taken.iter().all(|&(a, b)| to <= a || from >= b) {
            taken.push((r.x, r.right()));
            out.push((n, r));
        }
    }
    out
}

/// The first place from the left where one more item of `size` cells has room beside `items`.
pub fn shelf_free(l: &Layout, items: &[(u32, (u32, u32))], size: (u32, u32), w: f32, h: f32, k: u32, ends: f32) -> Option<u32> {
    let with = beside(l, items, w, h, k, ends);
    (0..=1000).find(|&at| !shelf(&with, &[(at, size)], w, h, k, ends).is_empty())
}

/// The layout with the items standing there taking their room like buttons: one more item comes
/// after them all.
fn beside(l: &Layout, items: &[(u32, (u32, u32))], w: f32, h: f32, k: u32, ends: f32) -> Layout {
    let mut with = l.clone();
    with.places.extend(shelf(l, items, w, h, k, ends).into_iter().map(|(_, rect)| Place { target: Target::Start, rect, hit: rect, label: false }));
    with
}

/// Where an item of `size` cells dragged to have its left edge at `x` would stand beside `items`
/// (the others): the free place nearest to `x`, and its rect. None when the nearest is more than
/// half the item's width away: the place under the pointer is taken, or there is none.
#[allow(clippy::too_many_arguments)]
pub fn shelf_target(l: &Layout, items: &[(u32, (u32, u32))], size: (u32, u32), x: f32, w: f32, h: f32, k: u32, ends: f32) -> Option<(u32, Rect)> {
    let with = beside(l, items, w, h, k, ends);
    (0..=1000)
        .filter_map(|at| shelf(&with, &[(at, size)], w, h, k, ends).pop().map(|(_, r)| (at, r)))
        .min_by(|a, b| (a.1.x - x).abs().total_cmp(&(b.1.x - x).abs()))
        .filter(|(_, r)| (r.x - x).abs() <= (size.0 * k) as f32 / 2.0)
}

/// `items` without what is being dragged: the one entry `name` at `from` when taken from a dock,
/// the first `name` when brought from the page.
pub fn shelf_without(items: &[(String, u32)], name: &str, from: Option<u32>) -> Vec<(String, u32)> {
    let mut out = items.to_vec();
    if let Some(n) = out.iter().position(|(i, a)| i == name && from.is_none_or(|at| *a == at)) {
        out.remove(n);
    }
    out
}

/// Places the buttons, `inner` pixels in from the dock's two ends.
fn place(i: &Input, inner: f32) -> Layout {
    let m = &i.metrics;
    let px = |v: f32| (v * i.scale).round();
    let (w, h) = (i.w.max(0.0), i.h.max(0.0));
    let (button, small, gap, zone) = (px(m.button), px(m.small), px(m.gap), px(m.zone_gap));
    let all = i.items.len();
    let least = usize::from(i.items.iter().any(|x| x.active));

    let mut start = i.start.to_vec();
    let mut extras = i.extras.to_vec();
    let mut end = i.end.to_vec();
    let mut tray = i.tray.len();
    let mut chevron = i.tray_hidden;
    let mut dropped: Vec<Target> = Vec::new();

    let right_of = |extras: &[(Target, f32)], chevron: bool, tray: usize, end: &[(Target, f32)]| -> Vec<(Target, f32)> {
        let mut v = extras.to_vec();
        if chevron {
            v.push((Target::Chevron, small));
        }
        v.extend(i.tray[..tray].iter().map(|&t| (Target::Tray(t), small)));
        v.extend_from_slice(end);
        v
    };
    // The width left for the start buttons and the apps.
    let room_for = |right: &[(Target, f32)]| w - 2.0 * inner - if right.is_empty() { 0.0 } else { row(right, gap) + zone };
    let each = button + gap;
    // Every app fits (a row of n buttons is n * each - gap).
    let everyone = |room: f32, start: usize, more: bool| (start + all + usize::from(more)) as f32 * each - gap <= room;
    // How many apps fit beside the menu's button; none and no menu: None.
    let some = |room: f32, start: usize| -> Option<usize> {
        let left = room + gap - (start + 1) as f32 * each;
        (left >= 0.0).then(|| ((left / each) as usize).min(all))
    };

    let mut right = right_of(&extras, chevron, tray, &end);
    let labelled: Vec<f32> = i.items.iter().map(|x| if x.label > 0.0 { button + x.label.min(px(m.label_max)).ceil() + gap } else { button }).collect();
    let with_labels = start.len() as f32 * each + labelled.iter().map(|w| w + gap).sum::<f32>() - gap;
    let labels = i.items.iter().any(|x| x.label > 0.0) && with_labels <= room_for(&right);
    let mut k = all;
    if !labels && !everyone(room_for(&right), start.len(), false) {
        extras.clear();
        right = right_of(&extras, chevron, tray, &end);
        if !everyone(room_for(&right), start.len(), false) {
            // `None`: not even the menu fits yet.
            let mut fit = some(room_for(&right), start.len());
            while fit.is_none_or(|k| k < all.min(KEEP_APPS)) && tray > 0 {
                tray -= 1;
                chevron = true;
                right = right_of(&extras, chevron, tray, &end);
                fit = some(room_for(&right), start.len());
            }
            for t in DROP {
                if fit.is_some_and(|k| k >= least) {
                    break;
                }
                let before = start.len() + end.len() + usize::from(chevron);
                start.retain(|x| *x != t);
                end.retain(|(x, _)| *x != t);
                chevron &= t != Target::Chevron;
                if start.len() + end.len() + usize::from(chevron) < before {
                    dropped.push(t);
                }
                right = right_of(&extras, chevron, tray, &end);
                fit = some(room_for(&right), start.len());
            }
            k = fit.unwrap_or(0);
            // Giving way may have made room for every app after all.
            if dropped.is_empty() && everyone(room_for(&right), start.len(), false) {
                k = all;
            }
        }
    }

    let on = shown(i.items, k);
    let mut hidden: Vec<Target> = (0..all).filter(|n| !on.contains(n)).map(Target::Item).collect();
    hidden.extend(&dropped);
    let mut centre: Vec<(Target, f32)> = start.iter().map(|t| (*t, button)).collect();
    centre.extend(on.iter().map(|&n| (Target::Item(n), if labels { labelled[n] } else { button })));
    if !hidden.is_empty() {
        // On a dock narrower than one button the menu takes all of it.
        centre.push((Target::More, button.min(w)));
    }

    let cw = row(&centre, gap);
    let rw = row(&right, gap);
    let stop = if right.is_empty() { w - inner } else { w - inner - rw - zone };
    let left = inner.min(((w - cw) / 2.0).max(0.0));
    // Centred, moved over for the notification area; when full, from the dock's very start.
    let from = if hidden.is_empty() { ((w - cw) / 2.0).floor().min(stop - cw).max(left) } else { left };

    let bh = button.min(h);
    let top = ((h - bh) / 2.0).floor();
    let margin = px(m.margin);
    let (hit_y, hit_h) = match i.edge {
        Edge::Bottom => (0.0, h + margin),
        Edge::Top => (-margin, h + margin),
    };
    let mut places: Vec<Place> = Vec::new();
    for (zone, x0) in [(&centre, from), (&right, w - inner - rw)] {
        let mut x = x0;
        for &(target, width) in zone {
            let hit = Rect::new(x - gap / 2.0, hit_y, width + gap, hit_h);
            places.push(Place { target, rect: Rect::new(x, top, width, bh), hit, label: labels && width > button && matches!(target, Target::Item(_)) });
            x += width + gap;
        }
    }
    // At the dock's ends the click area goes on to the screen's edge and corner.
    if let Some(p) = places.first_mut().filter(|p| p.rect.x <= inner) {
        p.hit.w += p.hit.x + margin;
        p.hit.x = -margin;
    }
    if let Some(p) = places.last_mut().filter(|p| p.rect.right() >= w - inner) {
        p.hit.w = w + margin - p.hit.x;
    }
    Layout { places, hidden, tray, art: None }
}

/// Where a dock and its window go on a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub edge: Edge,
    /// The dock (screen pixels).
    pub bar: Rect,
    /// The window it needs: with the margin around it, so clicks at the screen's edge reach it,
    /// and `room` on its inner side for the glass's shadow.
    pub window: Rect,
    /// Where the pointer is on the dock: the dock and its margin, to the screen's edge and corners.
    pub reach: Rect,
    /// How much of the screen maximized windows leave free.
    pub reserve: f32,
}

impl Frame {
    /// The part of the dock's window that takes clicks, in the window's pixels: the dock and its
    /// margin above it, so nothing over the reserved strip does. `room` is the window's part above
    /// the dock; the rest of it only holds the faint tail of the shadow.
    pub fn click_area(&self, room: f32) -> Rect {
        let margin = (self.reserve - self.bar.h) / 2.0;
        let top = (room - margin).max(0.0);
        Rect::new(0.0, top, self.bar.w, room + self.bar.h - top)
    }

    /// Where the dock's second window goes: under the whole reach while the dock is `up`, taking
    /// the clicks in its margin; else a thin strip along the screen's edge that brings it out.
    pub fn edge_window(&self, up: bool) -> Rect {
        const THIN: f32 = 2.0;
        let r = self.reach;
        match up {
            true => r,
            false if self.edge == Edge::Top => Rect::new(r.x, r.y, r.w, THIN),
            false => Rect::new(r.x, r.bottom() - THIN, r.w, THIN),
        }
    }
}

/// A point on the screen, in the pixels of the dock's window: `bar` is the dock's top left corner
/// on the screen, `room` the window's part above it (`Edge::inset`).
pub fn in_window(at: (i32, i32), bar: (i32, i32), room: i32) -> (i32, i32) {
    (at.0 - bar.0, at.1 - bar.1 + room)
}

pub fn frame(screen: Rect, scale: f32, edge: Edge, m: &Metrics, room: f32) -> Frame {
    let margin = (m.margin * scale).round();
    let h = (m.bar_h * scale).round().min(screen.h);
    let w = (screen.w - 2.0 * margin).max(1.0);
    let y = match edge {
        Edge::Bottom => screen.bottom() - margin - h,
        Edge::Top => screen.y + margin,
    };
    let window_h = h + margin + room;
    let wy = match edge {
        Edge::Bottom => screen.bottom() - window_h,
        Edge::Top => screen.y,
    };
    let ry = match edge {
        Edge::Bottom => y,
        Edge::Top => screen.y,
    };
    Frame { edge, bar: Rect::new(screen.x + margin, y, w, h), window: Rect::new(screen.x, wy, screen.w, window_h), reach: Rect::new(screen.x, ry, screen.w, h + margin), reserve: h + 2.0 * margin }
}

// ---------- Pop-ups ----------

/// Most windows shown as pictures side by side; more are listed by title.
const STRIP_MAX: usize = 6;

/// Whether `n` window previews go side by side in `room` (else they are a list).
pub fn as_strip(n: usize, card: (f32, f32), pad: f32, room: (f32, f32)) -> bool {
    n <= STRIP_MAX && n as f32 * card.0 + pad <= room.0 && card.1 <= room.1
}

/// The rows of a list in view: from `first` on, as many whole ones as fit in `room` (at least
/// one), moved so that `want` is among them and no room is left empty at the end.
pub fn rows_in_view(heights: &[f32], first: usize, want: Option<usize>, room: f32) -> Range<usize> {
    let n = heights.len();
    if n == 0 {
        return 0..0;
    }
    // (A hundredth of a pixel over is rounding, not a row too many.)
    let end_from = |first: usize| {
        let mut left = room + 0.01;
        first + heights[first..].iter().take_while(|h| { left -= **h; left >= 0.0 }).count().max(1)
    };
    let mut first = first.min(n - 1);
    while first > 0 && end_from(first - 1) == n {
        first -= 1;
    }
    if let Some(want) = want.filter(|w| *w < n) {
        first = first.min(want);
        while end_from(first) <= want {
            first += 1;
        }
    }
    first..end_from(first)
}

// ---------- Keyboard ----------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Left,
    Right,
    Home,
    End,
    Enter,
    /// Shift+F10 or the menu key.
    Menu,
    Escape,
}

/// What a key does on the dock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Focus(Target),
    Invoke(Target),
    Menu(Target),
    /// Give the keyboard back to the window it came from.
    Leave,
    Nothing,
}

/// A key pressed on the dock while the keyboard is on `focus`; `order` is the dock's targets left
/// to right. A focus that is gone counts as none.
pub fn key(order: &[Target], focus: Option<Target>, key: Key) -> Act {
    let n = order.len();
    let at = focus.and_then(|f| order.iter().position(|t| *t == f));
    let go = |to: Option<usize>| to.and_then(|to| order.get(to)).map_or(Act::Nothing, |t| Act::Focus(*t));
    match key {
        Key::Escape => Act::Leave,
        Key::Right => go(Some(at.map_or(0, |a| (a + 1) % n))),
        Key::Left => go(at.map_or(n.checked_sub(1), |a| Some((a + n - 1) % n))),
        Key::Home => go(Some(0)),
        Key::End => go(n.checked_sub(1)),
        Key::Enter => at.map_or(Act::Nothing, |a| Act::Invoke(order[a])),
        Key::Menu => at.map_or(Act::Nothing, |a| Act::Menu(order[a])),
    }
}

/// Win+T (`back`: with Shift): the next app's button, round and round. The menu of those that did
/// not fit is one of them.
pub fn next_app(order: &[Target], focus: Option<Target>, back: bool) -> Option<Target> {
    let apps: Vec<Target> = order.iter().copied().filter(|t| matches!(t, Target::Item(_) | Target::More)).collect();
    match key(&apps, focus, if back { Key::Left } else { Key::Right }) {
        Act::Focus(t) => Some(t),
        _ => None,
    }
}

/// Win+B: the first button of the notification area.
pub fn first_of_tray(order: &[Target]) -> Option<Target> {
    use Target::*;
    order.iter().copied().find(|t| matches!(t, Chevron | Tray(_) | Input | Net | Volume | Battery | Control | Clock | Notifications))
}

/// The buttons changed from `old` to `new` with the keyboard on `focus`: it stays if it is still
/// there, else goes to the next of the old ones still there, else the one before. A focus that
/// was already gone goes to the notification area. None when `new` is empty.
pub fn refocus(old: &[Target], new: &[Target], focus: Option<Target>) -> Option<Target> {
    if let Some(f) = focus.filter(|f| new.contains(f)) {
        return Some(f);
    }
    let stays = |t: &&Target| new.contains(*t);
    match focus.and_then(|f| old.iter().position(|t| *t == f)) {
        Some(at) => old[at..].iter().find(stays).or_else(|| old[..at].iter().rev().find(stays)).copied(),
        None => first_of_tray(new),
    }
    .or_else(|| new.first().copied())
}

/// The notification icons behind the arrow, of `tray` (each with whether it is one to show) when
/// the dock has room for the first `shown` of those: the others, and the ones that did not fit.
pub fn overflow<T>(tray: impl IntoIterator<Item = (T, bool)>, shown: usize) -> Vec<T> {
    let mut fits = shown;
    let mut out = Vec::new();
    for (icon, promoted) in tray {
        if promoted && fits > 0 {
            fits -= 1;
        } else {
            out.push(icon);
        }
    }
    out
}

/// Where the keyboard goes when the buttons were rebuilt. `old` is the row before, each by what it
/// is now (None: gone), `at` the focused one's place in it, `new` the row now. Itself if it is
/// there; if it was folded into the menu, the menu; else the next of the old ones still there,
/// the one before, the menu, the first.
pub fn after_rebuild<T: Copy + PartialEq>(old: &[Option<T>], at: usize, new: &[T], more: T) -> Option<T> {
    let stays = |t: &Option<T>| t.filter(|t| new.contains(t));
    let menu = Some(more).filter(|m| new.contains(m));
    match old.get(at).copied().flatten() {
        Some(t) if new.contains(&t) => Some(t),
        Some(_) if menu.is_some() => menu,
        _ => old.get(at..).into_iter().flatten().find_map(stays).or_else(|| old.iter().take(at).rev().find_map(stays)).or(menu).or_else(|| new.first().copied()),
    }
}

// ---------- What a button shows ----------

pub use crate::badges::{Badge, Progress};

/// All an app's button shows about its app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonState {
    /// Open windows: 0 is a pinned app that is not running, more than 1 a group.
    pub windows: usize,
    pub active: bool,
    pub attention: bool,
    pub focused: bool,
    pub progress: Progress,
    pub badge: Badge,
}

impl ButtonState {
    /// The state in words: "3 windows, active".
    pub fn words(&self) -> String {
        let percent = |f: f32| (f.clamp(0.0, 1.0) * 100.0).round() as u32;
        let mut w = vec![match self.windows {
            0 => "pinned".to_owned(),
            1 => "1 window".to_owned(),
            n => format!("{n} windows"),
        }];
        if self.active {
            w.push("active".into());
        }
        if self.attention {
            w.push("needs attention".into());
        }
        match self.progress {
            Progress::None => {}
            Progress::Busy => w.push("busy".into()),
            Progress::Normal(f) => w.push(format!("{} percent", percent(f))),
            Progress::Paused(f) => w.push(format!("paused at {} percent", percent(f))),
            Progress::Error(f) => w.push(format!("error at {} percent", percent(f))),
        }
        if self.badge != Badge::None {
            w.push("has a badge".into());
        }
        w.join(", ")
    }
}

// ---------- The `combine`, `windows_on` and `edge` settings ----------

/// How many app buttons with icons only fit on the dock: the `room` of `Combine::WhenFull`.
/// From the dock's width and what is beside the apps; `items` and `extras` are not looked at,
/// else combining would make the room it then fills again.
pub fn app_room(i: &Input) -> usize {
    let px = |v: f32| (v * i.scale).round();
    let m = &i.metrics;
    let (button, small, gap, zone) = (px(m.button), px(m.small), px(m.gap), px(m.zone_gap));
    let mut right = vec![(Target::Chevron, small); usize::from(i.tray_hidden)];
    right.extend(i.tray.iter().map(|&t| (Target::Tray(t), small)));
    right.extend_from_slice(i.end);
    let taken = if right.is_empty() { 0.0 } else { row(&right, gap) + zone };
    let room = i.w.max(0.0) - 2.0 * inner(i) - taken;
    (((room + gap) / (button + gap)).max(0.0) as usize).saturating_sub(i.start.len())
}

/// The `combine` setting; `room`: `app_room` of the dock.
pub fn combining(setting: config::Combine, room: usize) -> Combine {
    match setting {
        config::Combine::Always => Combine::Always,
        config::Combine::WhenFull => Combine::WhenFull { room },
        config::Combine::Never => Combine::Never,
    }
}

/// The `windows_on` setting for the dock on screen `bar`; `bars`: the screens with a dock, the
/// main one first.
pub fn showing(setting: WindowsOn, bar: isize, bars: &[isize]) -> Show<'_> {
    match setting {
        WindowsOn::All => Show::All,
        WindowsOn::SameMonitor => Show::Own { bar, bars },
    }
}

/// Whether the hook on windows moving is needed: to see the window in front go to another screen.
/// `docks`: how many screens have one.
pub fn move_watch(windows_on: WindowsOn, docks: usize) -> bool {
    windows_on == WindowsOn::SameMonitor && docks > 1
}

impl From<config::Edge> for Edge {
    fn from(e: config::Edge) -> Edge {
        match e {
            config::Edge::Bottom => Edge::Bottom,
            config::Edge::Top => Edge::Top,
        }
    }
}

/// What depends on the screen edge. `bar` is the dock as it is on the screen (where it rests),
/// `room` its window's part on the inner side: above the dock at the bottom, below it at the top.
impl Edge {
    /// Where the dock's top is in its window.
    pub fn inset(self, room: f32) -> f32 {
        match self {
            Edge::Bottom => room,
            Edge::Top => 0.0,
        }
    }

    /// Auto-hide: how far from its place the dock is (down is positive) when `shown` of the way
    /// out (0 to 1), easing into its place. `distance`: `Frame::window.h`.
    pub fn slide(self, shown: f32, distance: f32) -> f32 {
        let gone = ((1.0 - shown.clamp(0.0, 1.0)).powi(3) * distance).round();
        match self {
            Edge::Bottom => gone,
            Edge::Top => -gone,
        }
    }

    /// The dock's window, `slide` from its place.
    pub fn window_at(self, bar: Rect, room: f32, slide: f32) -> Rect {
        Rect::new(bar.x, bar.y + slide - self.inset(room), bar.w, bar.h + room)
    }

    /// Whether a screen point is in the screen's row along this edge (it brings a hidden dock out).
    pub fn at_edge(self, screen: Rect, x: f32, y: f32) -> bool {
        let row = match self {
            Edge::Bottom => screen.bottom() - 1.0,
            Edge::Top => screen.y,
        };
        inside(&Rect::new(screen.x, row, screen.w, 1.0), x, y)
    }

    /// Whether a screen point is in the quarter of the screen by this edge (look more often).
    pub fn near_edge(self, screen: Rect, x: f32, y: f32) -> bool {
        let quarter = (screen.h / 4.0).floor();
        let top = match self {
            Edge::Bottom => screen.bottom() - quarter,
            Edge::Top => screen.y,
        };
        inside(&Rect::new(screen.x, top, screen.w, quarter), x, y)
    }

    /// Whether the pointer still holds an auto-hidden dock out: on it, within `slack` of it, or
    /// between it and the screen's edge.
    pub fn keeps_out(self, bar: Rect, x: f32, y: f32, slack: f32) -> bool {
        let inward = match self {
            Edge::Bottom => y >= bar.y - slack,
            Edge::Top => y < bar.bottom() + slack,
        };
        inward && x >= bar.x - slack && x < bar.right() + slack
    }

    /// The app bar's strip after `ABM_QUERYPOS` moved it: `thick` again, from the side of
    /// `granted` that faces the screen's edge.
    pub fn after_query(self, granted: Rect, thick: f32) -> Rect {
        let y = match self {
            Edge::Bottom => granted.bottom() - thick,
            Edge::Top => granted.y,
        };
        Rect::new(granted.x, y, granted.w, thick)
    }

    /// Where a `w` x `h` pop-up of the dock goes (top left, whole pixels): centred on `cx`, `gap`
    /// from the dock on its inner side, and `keep` inside `area`.
    pub fn popup_at(self, bar: Rect, cx: i32, (w, h): (i32, i32), gap: i32, keep: i32, area: Rect) -> (i32, i32) {
        let y = match self {
            Edge::Bottom => bar.y as i32 - h - gap,
            Edge::Top => bar.bottom() as i32 + gap,
        };
        let x = logic::fit(cx - w / 2, area.x as i32 + keep, area.right() as i32 - keep - w);
        (x, logic::fit(y, area.y as i32 + keep, area.bottom() as i32 - keep - h))
    }

    /// Where a panel over a dock button goes (top left), 8 inside the screen's sides: `popup_at`,
    /// but over a dock at the bottom it stands `gap` above the button's `top` where that is
    /// higher than the dock.
    pub fn panel_at(self, bar: Rect, cx: i32, top: Option<i32>, (w, h): (i32, i32), gap: i32, area: Rect) -> (i32, i32) {
        let (x, y) = self.popup_at(bar, cx, (w, h), gap, 8, area);
        match self {
            Edge::Bottom => (x, top.map_or(bar.y as i32, |t| t.min(bar.y as i32)) - h - gap),
            Edge::Top => (x, y),
        }
    }
}

/// The window around a pop-up: `margin` more on each side for its shadow, but never on another
/// screen nor over the dock. `dock`: its edge and rectangle; None away from a dock.
pub fn popup_window(panel: Rect, margin: f32, screen: Rect, dock: Option<(Edge, Rect)>) -> Rect {
    let (left, mut top) = ((panel.x - margin).max(screen.x), (panel.y - margin).max(screen.y));
    let (right, mut bottom) = ((panel.right() + margin).min(screen.right()), (panel.bottom() + margin).min(screen.bottom()));
    match dock {
        Some((Edge::Bottom, d)) => bottom = bottom.min(d.y).max(panel.bottom()),
        Some((Edge::Top, d)) => top = top.max(d.bottom()).min(panel.y),
        None => {}
    }
    Rect::new(left, top, right - left, bottom - top)
}

// The pop-up measures that say how far the ones along the dock reach (DIP).
pub const MENU_PAD: f32 = 6.0;
pub const MENU_ROW: f32 = 34.0;
pub const MENU_SEP: f32 = 9.0;
/// A preview card's height: its thumbnail, title and padding.
pub const PREVIEW_H: f32 = 182.0;
/// `ui::size::ROOM`, the margin for a shadow.
pub const SHADOW_ROOM: f32 = 20.0;
/// How far past a pop-up's window its glass reads: the rim bends, and the blur reaches.
pub const BLUR_REACH: f32 = 36.0;

/// How far past the dock, on its inner side, the dock's wallpaper is read: the taller of a running
/// app's plain menu (five rows and a separator, 8 off the dock) and previews (10 off it), with the
/// shadow's margin and the blur's reach, and a separator more for rounding.
pub const DOCK_REACH: f32 = {
    let menu = 2.0 * MENU_PAD + 5.0 * MENU_ROW + MENU_SEP + 8.0;
    let previews = PREVIEW_H + 10.0;
    (if menu > previews { menu } else { previews }) + SHADOW_ROOM + BLUR_REACH + MENU_SEP
};

/// The rows of the screen (top, bottom) the dock's wallpaper strip must hold for a dock at `y`,
/// `h` tall: a little past it, cut to the screen.
pub fn dock_need(y: i32, h: i32, screen_top: i32, screen_bottom: i32, scale: f32) -> (i32, i32) {
    let margin = (36.0 * scale) as i32;
    ((y - margin).max(screen_top), (y + h + margin).min(screen_bottom))
}

/// Whether a strip from `top` to `bottom` holds `need` (`dock_need`).
pub fn spans(need: (i32, i32), top: i32, bottom: i32) -> bool {
    top <= need.0 && need.1 <= bottom
}

/// The screen a pop-up's glass in `win` needs behind it.
pub fn popup_need(win: Rect, screen: Rect, scale: f32) -> Rect {
    let m = (BLUR_REACH * scale).round();
    let (x, y) = ((win.x - m).max(screen.x), (win.y - m).max(screen.y));
    Rect::new(x, y, (win.right() + m).min(screen.right()) - x, (win.bottom() + m).min(screen.bottom()) - y)
}

/// What to read of the wallpaper for `win`: `popup_need`, grown to at least 520 x 720 DIP towards
/// the middle of the screen (the other panels then fit in it too), cut to the screen.
pub fn popup_read(win: Rect, screen: Rect, scale: f32) -> Rect {
    let need = popup_need(win, screen, scale);
    let (w, h) = (need.w.max((520.0 * scale).round()), need.h.max((720.0 * scale).round()));
    let x = if need.x + need.w / 2.0 < screen.x + screen.w / 2.0 { need.x } else { need.right() - w };
    let y = if need.y + need.h / 2.0 < screen.y + screen.h / 2.0 { need.y } else { need.bottom() - h };
    let (left, top) = (x.max(screen.x), y.max(screen.y));
    Rect::new(left, top, (x + w).min(screen.right()) - left, (y + h).min(screen.bottom()) - top)
}

/// The most a grown pop-up backdrop may cover (DIP squared): two of `popup_read`'s 520 x 720.
pub const UNION_MAX: f32 = 2.0 * 520.0 * 720.0;

/// What to read of the wallpaper so that `need` is held: nothing when `old` holds it; else the box
/// around `old` and `fresh` (`popup_read`) while that is within `UNION_MAX`, so that pop-ups at two
/// places don't evict each other; else `fresh` alone.
pub fn popup_region(old: Option<Rect>, need: Rect, fresh: Rect, scale: f32) -> Option<Rect> {
    let Some(old) = old else { return Some(fresh) };
    if holds(old, need) {
        return None;
    }
    let (x, y) = (old.x.min(fresh.x), old.y.min(fresh.y));
    let both = Rect::new(x, y, old.right().max(fresh.right()) - x, old.bottom().max(fresh.bottom()) - y);
    Some(if both.w * both.h <= UNION_MAX * scale * scale { both } else { fresh })
}

/// The wallpaper to read ahead for panels expected in `windows` (screen pixels): `popup_region`
/// over them in turn, so past `UNION_MAX` the later ones win. Empty without windows.
pub fn panels_region(windows: &[Rect], screen: Rect, scale: f32) -> Rect {
    let r = windows.iter().fold(None, |old, &win| popup_region(old, popup_need(win, screen, scale), popup_read(win, screen, scale), scale).or(old));
    let r = r.unwrap_or_default();
    Rect::new(r.x, r.y, r.w.max(0.0), r.h.max(0.0))
}

/// Whether a pop-up under live glass shows the tint alone, for the first picture: the screen is
/// watched; or it has not failed and the dock is up or on its way, which is when it gets watched.
pub fn waits_for_glass(watched: bool, failures: u32, dock_coming: bool) -> bool {
    watched || (failures == 0 && dock_coming)
}

/// Whether all of `inner` is in `outer`.
pub fn holds(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x && inner.y >= outer.y && inner.right() <= outer.right() && inner.bottom() <= outer.bottom()
}

/// Columns `from..to` of BGRA rows `width` pixels wide.
pub fn crop_columns(px: &[u8], width: usize, from: usize, to: usize) -> Vec<u8> {
    px.chunks_exact(width * 4).flat_map(|row| &row[from * 4..to * 4]).copied().collect()
}

impl Frame {
    /// The strip of screen an app bar keeps free of maximized windows.
    pub fn reserve_rect(&self) -> Rect {
        let y = match self.edge {
            Edge::Bottom => self.reach.bottom() - self.reserve,
            Edge::Top => self.reach.y,
        };
        Rect::new(self.reach.x, y, self.reach.w, self.reserve)
    }

    /// `click_area` for either edge (the window's pixels): the dock and its margin on the inner
    /// side.
    pub fn input_area(&self, room: f32) -> Rect {
        match self.edge {
            Edge::Bottom => self.click_area(room),
            Edge::Top => {
                let margin = (self.reserve - self.bar.h) / 2.0;
                Rect::new(0.0, 0.0, self.bar.w, self.bar.h + margin.min(room))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_click_gives_the_hours_other_form() {
        use sprites::Phase::*;
        for phase in [Morning, Day, Dusk, Night] {
            for (name, forms) in [("cat", ["cat", "catsleep"]), ("lantern", ["lantern_on", "lantern_off"])] {
                let (was, now) = (shelf_form(name, phase, false), shelf_form(name, phase, true));
                assert!(was != now && forms.contains(&was) && forms.contains(&now), "{name} {phase:?}");
            }
            for (name, _) in sprites::SHELF {
                assert_eq!(shelf_form(name, phase, true) != shelf_form(name, phase, false), CLICKABLE.contains(&name), "{name}");
            }
        }
    }

    #[test]
    fn a_plate_has_stepped_corners_and_no_overlap() {
        for c in [1.0, 2.0, 3.0] {
            let r = Rect::new(0.0, 0.0, 10.0 * c, 8.0 * c);
            let parts = plate(r, c);
            let hits = |x: f32, y: f32| parts.iter().filter(|p| x >= p.x && x < p.right() && y >= p.y && y < p.bottom()).count();
            for i in 0..10 {
                for j in 0..8 {
                    let corner = (i == 0 || i == 9) && (j == 0 || j == 7);
                    assert_eq!(hits((i as f32 + 0.5) * c, (j as f32 + 0.5) * c), usize::from(!corner), "{c}: {i},{j}");
                }
            }
        }
    }

    #[test]
    fn the_plate_sits_on_the_frames_cells() {
        // As `frame::pixels`: 203 pixels in cells of 2 are 101 columns, column 50 three wide.
        let g = Grid { w: 203, h: 61, k: 2, top: 7.0 };
        assert_eq!([g.x(0.4), g.x(100.0), g.x(102.4), g.x(105.0), g.x(203.0)], [0.0, 100.0, 103.0, 105.0, 203.0]);
        assert_eq!([g.y(7.0), g.y(13.2), g.y(68.0)], [7.0, 13.0, 68.0]);
        let r = g.snap(Rect::new(9.3, 13.0, 40.0, 48.0));
        assert_eq!((r.x, r.y, r.right(), r.bottom()), (10.0, 13.0, 50.0, 62.0));
    }

    #[test]
    fn ink_is_readable_on_the_plates() {
        use liquid_look::mode::GlassMode;
        use liquid_look::style::{Fill, Style};
        let lum = |c: [f32; 3]| {
            let l = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
            0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2] + 0.05
        };
        let rgb = |c: liquid_look::theme::Color| [c.r, c.g, c.b].map(|v| f32::from(v) / 255.0);
        use liquid_look::sprites::Phase;
        for phase in [Phase::Morning, Phase::Day, Phase::Dusk, Phase::Night] {
            for dark in [false, true] {
                let s = Style::new(Theme::default(), dark, GlassMode::Solid, 30, None).framed(phase);
                let p = s.palette();
                let amber = liquid_look::theme::Paint { color: p.paused, opacity: PLATE_AMBER };
                let col = frame::colours(phase);
                for parchment in [col.parchment, col.shade] {
                    let [_, r, g, b] = parchment.to_be_bytes();
                    let back = rgb(liquid_look::theme::Color { r, g, b });
                    for face in [p.active, p.hover, amber] {
                        let c = rgb(face.color);
                        let under = lum(std::array::from_fn(|n| c[n] * face.opacity + back[n] * (1.0 - face.opacity)));
                        for ink in [s.text(Fill::Active), p.text_secondary] {
                            let ink = lum(rgb(ink));
                            assert!(under.max(ink) / under.min(ink) >= 4.5, "{phase:?}, dark {dark}, {parchment:06x}, {face:?}");
                        }
                    }
                }
            }
        }
    }

    use super::*;
    use liquid_look::sprites;
    use crate::taskgroup;

    const START: [Target; 3] = [Target::Start, Target::Search, Target::TaskView];

    struct Case {
        width: f32,
        scale: f32,
        metrics: Metrics,
        items: Vec<ItemIn>,
        tray: usize,
        media: bool,
    }

    impl Case {
        fn new(width: f32, scale: f32, items: usize) -> Case {
            Case { width, scale, metrics: Metrics::STANDARD, items: vec![ItemIn::default(); items], tray: 4, media: false }
        }
        fn frame(&self) -> Frame {
            frame(Rect::new(0.0, 0.0, self.width, 1080.0), self.scale, Edge::Bottom, &self.metrics, 0.0)
        }
        fn run(&self) -> Layout {
            let s = self.scale;
            let small = self.metrics.small * s;
            let end = [(Target::Input, small), (Target::Net, small), (Target::Volume, small), (Target::Battery, small), (Target::Clock, (71.3 * s).ceil()), (Target::Notifications, small), (Target::ShowDesktop, (self.metrics.strip * s).round())];
            let media = [(Target::Media, 190.0 * s), (Target::MediaPlay, small)];
            let bar = self.frame().bar;
            let tray: Vec<TrayId> = (0..self.tray as u32).map(|n| TrayId::Window(1, n)).collect();
            layout(&Input { w: bar.w, h: bar.h, scale: s, edge: Edge::Bottom, metrics: self.metrics, start: &START, items: &self.items, extras: if self.media { &media } else { &[] }, tray: &tray, tray_hidden: false, end: &end })
        }
    }

    fn has(l: &Layout, t: Target) -> bool {
        l.places.iter().any(|p| p.target == t)
    }

    #[test]
    fn moves_are_watched_only_while_needed() {
        use WindowsOn::{All, SameMonitor};
        assert!(!move_watch(All, 2));
        // One dock lists every window: no screen to follow.
        assert!(!move_watch(SameMonitor, 1));
        assert!(move_watch(SameMonitor, 2));
    }

    fn sizes(names: &[(&str, u32)]) -> Vec<(u32, (u32, u32))> {
        let m = sprites::Moment::at(13, 15);
        names.iter().map(|&(n, at)| (at, sprites::picture(sprites::shelf_sprite(n, m.phase), m).map(|p| (p.w, p.h)).unwrap())).collect()
    }

    /// A layout of nothing but buttons at these places (left, width).
    fn buttons(at: &[(f32, f32)]) -> Layout {
        let place = |&(x, w): &(f32, f32)| Place { target: Target::Start, rect: Rect::new(x, 4.0, w, 40.0), hit: Rect::new(x, 0.0, w, 48.0), label: false };
        Layout { places: at.iter().map(place).collect(), ..Layout::default() }
    }

    fn standing(l: &Layout, items: &[(u32, (u32, u32))], w: f32) -> Vec<usize> {
        shelf(l, items, w, 48.0, 2, 0.0).into_iter().map(|p| p.0).collect()
    }

    #[test]
    fn a_shelf_item_stands_on_a_whole_cell_above_the_floor_or_not_at_all() {
        let ten = |at| (at, (10, 10));
        let none = Layout::default();
        assert_eq!(shelf(&none, &[ten(101)], 1000.0, 48.0, 2, 0.0), [(0, Rect::new(100.0, 22.0, 20.0, 20.0))]);
        // Off the dock with its air, at either end.
        assert_eq!(standing(&none, &[ten(0), ten(980), ten(1000)], 1000.0), Vec::<usize>::new());
        assert_eq!(standing(&none, &[ten(2), ten(978)], 1000.0), [0, 1]);
        // Two at one place: the first stays. A cell of air between two is enough.
        assert_eq!(standing(&none, &[ten(100), ten(100), ten(120), ten(122)], 1000.0), [0, 3]);
        // No gap, one gap, and over a button.
        assert_eq!(standing(&buttons(&[(0.0, 1000.0)]), &[ten(100), ten(500)], 1000.0), Vec::<usize>::new());
        let one_gap = buttons(&[(0.0, 400.0), (424.0, 576.0)]);
        assert_eq!(standing(&one_gap, &[ten(100), ten(402), ten(800)], 1000.0), [1]);
        assert_eq!(standing(&one_gap, &[ten(400)], 1000.0), Vec::<usize>::new());
        // The frame's posts, and the end art.
        assert_eq!(shelf(&none, &[ten(2), ten(100)], 1000.0, 48.0, 2, 24.0).len(), 1);
        let art = Layout { art: Some(Art { left: Rect::new(0.0, 0.0, 120.0, 40.0), right: Rect::new(880.0, 0.0, 120.0, 40.0), scale: 1 }), ..Layout::default() };
        assert_eq!(standing(&art, &[ten(100), ten(122)], 1000.0), [1]);
    }

    #[test]
    fn shelf_items_never_overlap_on_any_dock_and_an_added_one_takes_the_first_free_place() {
        let items = sizes(&[("chest", 26), ("crops", 138), ("can", 286), ("pumpkin", 684)]);
        for metrics in [Metrics::STANDARD, Metrics::COMPACT, Metrics::TOUCH] {
            for width in [600.0, 1024.0, 1366.0, 1920.0, 3840.0] {
                for n in [0, 5, 40] {
                    let c = Case { metrics, ..Case::new(width, 1.0, n) };
                    let (l, bar) = (c.run(), c.frame().bar);
                    let k = sprites::cell(bar.h);
                    let on = shelf(&l, &items, bar.w, bar.h, k, 0.0);
                    for (i, (_, r)) in on.iter().enumerate() {
                        assert!(r.x >= 0.0 && r.right() <= bar.w && r.y >= 0.0 && r.bottom() <= bar.h);
                        assert!(l.places.iter().all(|p| r.right() <= p.rect.x || r.x >= p.rect.right()));
                        assert!(on[..i].iter().all(|(_, o)| r.right() < o.x || r.x > o.right()));
                    }
                    if let Some(at) = shelf_free(&l, &items, (10, 10), bar.w, bar.h, k, 0.0) {
                        let mut more = items.clone();
                        more.push((at, (10, 10)));
                        assert_eq!(shelf(&l, &more, bar.w, bar.h, k, 0.0).last().map(|p| p.0), Some(items.len()));
                    }
                }
            }
        }
        let none = Layout::default();
        assert_eq!(shelf_free(&none, &[], (10, 10), 1000.0, 48.0, 2, 0.0), Some(2));
        assert_eq!(shelf_free(&none, &[(2, (10, 10))], (10, 10), 1000.0, 48.0, 2, 0.0), Some(24));
        assert_eq!(shelf_free(&buttons(&[(0.0, 1000.0)]), &[], (10, 10), 1000.0, 48.0, 2, 0.0), None);
    }

    #[test]
    fn a_dragged_item_goes_to_the_nearest_free_place_under_the_pointer_or_nowhere() {
        let none = Layout::default();
        let to = |l: &Layout, items: &[(u32, (u32, u32))], x: f32| shelf_target(l, items, (10, 10), x, 1000.0, 48.0, 2, 0.0);
        // A whole cell, and the place gives the same rect again when read back.
        let (at, r) = to(&none, &[], 101.0).unwrap();
        assert_eq!(r, Rect::new(100.0, 22.0, 20.0, 20.0));
        assert_eq!(shelf(&none, &[(at, (10, 10))], 1000.0, 48.0, 2, 0.0), [(0, r)]);
        // Just into a neighbour: beside it, a cell of air between. Well inside it: nowhere.
        assert_eq!(to(&none, &[(100, (10, 10))], 116.0).map(|t| t.1.x), Some(122.0));
        assert_eq!(to(&none, &[(100, (10, 10))], 86.0).map(|t| t.1.x), Some(78.0));
        assert_eq!(to(&none, &[(100, (30, 10))], 120.0), None);
        // Past the dock's end it stops at the last place; far past it, nowhere.
        assert_eq!(to(&none, &[], -8.0).map(|t| t.1.x), Some(2.0));
        assert_eq!(to(&none, &[], -30.0), None);
        // Over a button, and no room at all, and between the frame's posts only.
        assert_eq!(to(&buttons(&[(300.0, 200.0)]), &[], 390.0), None);
        assert_eq!(to(&buttons(&[(0.0, 1000.0)]), &[], 100.0), None);
        assert_eq!(shelf_target(&none, &[], (10, 10), 20.0, 1000.0, 48.0, 2, 24.0).map(|t| t.1.x), Some(26.0));
        assert_eq!(shelf_target(&none, &[], (10, 10), 20.0, 1000.0, 48.0, 0, 0.0), None);
    }

    #[test]
    fn what_is_dragged_leaves_the_others() {
        let items: Vec<(String, u32)> = [("pot", 1), ("cat", 2), ("pot", 3)].map(|(n, a)| (n.to_owned(), a)).into();
        let left = |from| shelf_without(&items, "pot", from).into_iter().map(|i| i.1).collect::<Vec<_>>();
        assert_eq!(left(Some(3)), [1, 2]);
        assert_eq!(left(None), [2, 3]);
        assert_eq!(shelf_without(&items, "hen", None), items);
    }

    #[test]
    fn every_default_item_stands_on_an_empty_wide_dock() {
        let c = Case::new(1920.0, 1.0, 0);
        let (l, bar) = (c.run(), c.frame().bar);
        let items: Vec<(&str, u32)> = crate::config::Config::default().shelf_items.iter().map(|(n, at)| (sprites::SHELF.iter().find(|s| s.0 == n).unwrap().0, *at)).collect();
        assert_eq!(shelf(&l, &sizes(&items), bar.w, bar.h, sprites::cell(bar.h), 0.0).len(), 4);
        // And between the frame's posts.
        let c = Case { metrics: Metrics { frame: true, ..Metrics::STANDARD }, ..c };
        let ends = (sprites::cell(bar.h) * liquid_look::frame::POST) as f32;
        assert_eq!(shelf(&c.run(), &sizes(&items), bar.w, bar.h, sprites::cell(bar.h), ends).len(), 4);
    }

    #[test]
    fn the_default_theme_gives_the_constants() {
        let theme = Theme::default();
        for (size, m) in [(Size::Standard, Metrics::STANDARD), (Size::Compact, Metrics::COMPACT), (Size::Touch, Metrics::TOUCH)] {
            assert_eq!(Metrics::from_theme(&theme, size, false), m);
            assert_eq!(Metrics::from_theme(&theme, size, true), m.docked());
        }
    }

    #[test]
    fn a_theme_changes_the_measures() {
        let theme = Theme::from_toml("[size.compact]\nbar = 30\nbutton = 20\nicon = 12\n[layout]\nmargin_docked = 2\nbutton_gap = 1\nzone_gap = 3\n[radius]\nbar_docked = 5\nbutton = 7").unwrap();
        let m = Metrics::from_theme(&theme, Size::Compact, true);
        assert_eq!((m.bar_h, m.button, m.icon, m.small), (30.0, 20.0, 12.0, 20.0));
        assert_eq!((m.margin, m.radius, m.button_radius, m.gap, m.zone_gap), (2.0, 5.0, 7.0, 1.0, 3.0));
        assert_eq!(Metrics::from_theme(&theme, Size::Compact, false).margin, 6.0);
    }

    /// The largest spacing around the smallest buttons a theme may ask for.
    fn extreme() -> Metrics {
        let theme = Theme::from_toml("[size.compact]\nbar = 24\nbutton = 16\nicon = 8\n[layout]\nmargin_floating = 48\nbutton_gap = 48\nzone_gap = 96").unwrap();
        Metrics::from_theme(&theme, Size::Compact, false)
    }

    #[test]
    fn nothing_outside_nothing_lost_nothing_overlaps() {
        let metrics = [Metrics::STANDARD, Metrics::COMPACT, Metrics::TOUCH, Metrics::STANDARD.docked(), extreme()];
        let framed = |m: Metrics| Metrics { frame: true, ..m };
        let metrics = metrics.into_iter().chain([framed(Metrics::STANDARD), framed(Metrics::TOUCH), framed(extreme())]);
        let mut seen = 0;
        for metrics in metrics {
            for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
                for width in [1.0, 20.0, 60.0, 100.0, 200.0, 320.0, 480.0, 640.0, 800.0, 1024.0, 1366.0, 1920.0, 2560.0, 3840.0, 7680.0] {
                    for n in (0..=20usize).chain([37, 50, 99, 150, 200]) {
                        for active in [None, Some(0), n.checked_sub(1)] {
                            for (tray, media) in [(0, false), (4, true), (30, true)] {
                                let mut c = Case { metrics, tray, media, ..Case::new(width, scale, n) };
                                if let Some(i) = active.and_then(|a| c.items.get_mut(a)) {
                                    i.active = true;
                                }
                                let (l, bar) = (c.run(), c.frame().bar);
                                let why = || format!("{metrics:?} x{scale} {width}px {n} apps active {active:?} tray {tray}: {l:?}");
                                for p in &l.places {
                                    let r = p.rect;
                                    assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= bar.w && r.bottom() <= bar.h && r.w > 0.0 && r.h > 0.0, "outside: {:?} {}", p, why());
                                    assert!(p.hit.x <= r.x && p.hit.right() >= r.right() && p.hit.y <= r.y && p.hit.bottom() >= r.bottom(), "hit smaller: {}", why());
                                }
                                for q in l.places.windows(2) {
                                    assert!(q[0].rect.right() <= q[1].rect.x && q[0].hit.right() <= q[1].hit.x, "overlap: {}", why());
                                }
                                for t in (0..n).map(Target::Item).chain(START).chain([Target::Clock, Target::Net, Target::ShowDesktop]) {
                                    assert!(has(&l, t) != l.hidden.contains(&t), "{t:?} lost or twice: {}", why());
                                }
                                assert_eq!(has(&l, Target::More), !l.hidden.is_empty(), "{}", why());
                                if l.tray < tray {
                                    assert!(has(&l, Target::Chevron) || l.hidden.contains(&Target::Chevron), "tray icons lost: {}", why());
                                }
                                // Room for the active app and the menu: both are there.
                                if let Some(a) = active
                                    && bar.w >= (2.0 * metrics.button + 3.0 * metrics.gap) * scale + 3.0
                                    && n > 0
                                {
                                    assert!(has(&l, Target::Item(a)), "active app hidden: {}", why());
                                }
                                seen += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(seen > 10_000);
    }

    #[test]
    fn a_full_bar_stays_clear_of_the_posts() {
        for base in [Metrics::STANDARD, Metrics::COMPACT, Metrics::TOUCH, Metrics::STANDARD.docked()] {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                for width in [640.0, 1024.0, 1366.0, 1920.0, 3840.0] {
                    for n in [0, 3, 12, 60, 200] {
                        for (tray, media) in [(0, false), (30, true)] {
                            let c = Case { metrics: Metrics { frame: true, ..base }, tray, media, ..Case::new(width, scale, n) };
                            let (l, bar) = (c.run(), c.frame().bar);
                            let post = (sprites::cell(bar.h) * frame::POST) as f32;
                            for p in &l.places {
                                assert!(p.rect.x >= post && p.rect.right() <= bar.w - post, "{base:?} x{scale} {width}px {n} apps: {p:?}");
                            }
                            // The outermost buttons still reach the screen's corner.
                            let margin = (base.margin * scale).round();
                            let last = l.places.last().unwrap();
                            assert_eq!(last.hit.right(), bar.w + margin);
                        }
                    }
                }
            }
        }
    }

    fn arty(metrics: Metrics) -> Metrics {
        Metrics { art: true, ..metrics }
    }

    fn meet(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    #[test]
    fn the_theme_turns_the_art_on() {
        let theme = Theme::from_toml("[layout]\nend_art = \"homestead\"").unwrap();
        for size in [Size::Standard, Size::Compact, Size::Touch] {
            assert!(Metrics::from_theme(&theme, size, false).art);
            assert!(!Metrics::from_theme(&Theme::default(), size, false).art);
        }
    }

    #[test]
    fn art_gives_way_before_anything_and_overlaps_nothing() {
        let metrics = [Metrics::STANDARD, Metrics::COMPACT, Metrics::TOUCH, Metrics::STANDARD.docked(), extreme()];
        let (mut shown, mut gone) = (0, 0);
        for metrics in metrics {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                for width in (1..80).map(|n| n as f32 * 49.0).chain([1920.0, 2560.0, 3840.0, 7680.0]) {
                    for n in [0, 1, 3, 8, 20, 60] {
                        for (tray, media, label) in [(0, false, 0.0), (4, true, 0.0), (4, false, 90.0), (30, true, 500.0)] {
                            let case = |metrics| {
                                let mut c = Case { metrics, tray, media, ..Case::new(width, scale, n) };
                                c.items.iter_mut().for_each(|i| i.label = label * scale);
                                (c.run(), c.frame().bar)
                            };
                            let ((bare, bar), (l, _)) = (case(metrics), case(arty(metrics)));
                            let why = || format!("{metrics:?} x{scale} {width}px {n} apps tray {tray} media {media} label {label}: {l:?}");
                            let Some(art) = l.art else {
                                assert_eq!(l, bare, "{}", why());
                                gone += 1;
                                continue;
                            };
                            shown += 1;
                            // Everything the bare dock has is still there, at the same width.
                            let kept = |l: &Layout| l.places.iter().map(|p| (p.target, p.rect.w, p.label)).collect::<Vec<_>>();
                            assert_eq!((kept(&l), &l.hidden, l.tray), (kept(&bare), &bare.hidden, bare.tray), "{}", why());
                            assert!(l.hidden.is_empty() && l.tray == tray, "{}", why());
                            for r in [art.left, art.right] {
                                assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= bar.w && r.bottom() <= bar.h, "outside: {}", why());
                                assert_eq!((r.w, r.h), ((decor::W * art.scale) as f32, (decor::H * art.scale) as f32));
                                assert_eq!([r.x, r.y], [r.x.round(), r.y.round()], "between pixels: {}", why());
                                assert!(l.places.iter().all(|p| !meet(r, p.rect)), "under a button: {}", why());
                            }
                            assert!(art.left.right() <= art.right.x, "{}", why());
                            for q in l.places.windows(2) {
                                assert!(q[0].rect.right() <= q[1].rect.x && q[0].hit.right() <= q[1].hit.x, "overlap: {}", why());
                            }
                        }
                    }
                }
            }
        }
        assert!(shown > 1000 && gone > 1000, "{shown} {gone}");
    }

    #[test]
    fn art_shows_on_a_wide_dock_and_the_corners_still_click() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let reach = 6.0 * scale;
            let c = Case { metrics: arty(Metrics::STANDARD), ..Case::new(1920.0 * scale, scale, 5) };
            let (l, b) = (c.run(), c.frame().bar);
            assert!(l.art.is_some(), "x{scale}");
            assert_eq!(l.hit(b.w + reach - 1.0, b.h + reach - 1.0), Some(Target::ShowDesktop), "x{scale}");
            // Packed against the left art, the first button still has the corner.
            let widths = (600..(1900.0 * scale) as u32).map(|w| w as f32);
            let mut packed = 0;
            for width in widths {
                let c = Case { metrics: arty(Metrics::STANDARD), ..Case::new(width, scale, 8) };
                let l = c.run();
                let Some(art) = l.art else { continue };
                let first = l.places[0];
                if first.rect.x == art.left.right() + (4.0 * scale).round() {
                    assert_eq!(l.hit(1.0 - reach, c.frame().bar.h + reach - 1.0), Some(Target::Start), "x{scale} {width}");
                    packed += 1;
                }
            }
            assert!(packed > 0, "x{scale}");
        }
    }

    #[test]
    fn apps_are_centred_and_the_strip_is_at_the_end() {
        let l = Case::new(1920.0, 1.0, 5).run();
        assert!(l.hidden.is_empty());
        let (first, last) = (l.places[0], l.places[7]);
        assert_eq!((first.target, last.target), (Target::Start, Target::Item(4)));
        // The dock is 1908 wide.
        assert!((first.rect.x - (1908.0 - last.rect.right())).abs() <= 1.0);
        assert_eq!(last.rect.x - l.places[6].rect.x, 44.0);
        assert_eq!(first.rect, Rect::new(first.rect.x, 4.0, 40.0, 40.0));
        assert_eq!(l.places.last().map(|p| (p.target, p.rect.right())), Some((Target::ShowDesktop, 1904.0)));
    }

    #[test]
    fn the_screen_corner_is_a_target() {
        for (m, reach) in [(Metrics::STANDARD, 6.0), (Metrics::STANDARD.docked(), 0.0)] {
            let c = Case { metrics: m, ..Case::new(1920.0, 1.0, 3) };
            let (l, b) = (c.run(), c.frame().bar);
            assert_eq!(l.hit(b.w + reach - 0.5, b.h + reach - 0.5), Some(Target::ShowDesktop));
            let app = l.places.iter().find(|p| p.target == Target::Item(1)).map(|p| p.rect).unwrap_or_default();
            assert_eq!(l.hit(app.x + 1.0, b.h + reach - 0.5), Some(Target::Item(1)));
            // Between two buttons there is no dead gap; the empty part of the dock is nothing.
            assert_eq!(l.hit(app.right() + 1.0, 20.0), Some(Target::Item(1)));
            assert_eq!(l.hit(app.right() + 3.0, 20.0), Some(Target::Item(2)));
            assert_eq!(l.hit(100.0, 20.0), None);
        }
        // Packed to the left end, the first button reaches the left corner.
        let l = Case::new(1024.0, 1.0, 100).run();
        assert_eq!(l.hit(-5.5, 53.5), Some(Target::Start));
    }

    #[test]
    fn overflow_keeps_order_and_the_active_app() {
        let mut c = Case::new(1024.0, 1.0, 60);
        c.items[42].active = true;
        let l = c.run();
        let on: Vec<usize> = l.places.iter().filter_map(|p| if let Target::Item(n) = p.target { Some(n) } else { None }).collect();
        assert_eq!(on.last(), Some(&42));
        assert!(on.len() > 5 && on[..on.len() - 1].iter().enumerate().all(|(i, n)| i == *n));
        assert_eq!(on.len() + l.hidden.len(), 60);
        assert_eq!(l.tray, 4);
    }

    #[test]
    fn a_second_docks_apps_keep_their_own_numbers() {
        let l = Case::new(1024.0, 1.0, 60).run();
        let moved = l.clone().items_from(100);
        let items = |l: &Layout| l.places.iter().map(|p| p.target).chain(l.hidden.iter().copied()).filter_map(|t| if let Target::Item(n) = t { Some(n) } else { None }).collect::<Vec<_>>();
        assert_eq!(items(&l).len(), 60);
        assert_eq!(items(&moved), items(&l).iter().map(|n| n + 100).collect::<Vec<_>>());
        assert_eq!(moved.places[0], l.places[0]);
        assert_eq!(l.clone().items_from(0), l);
    }

    #[test]
    fn labels_and_media_give_way_before_apps() {
        let mut c = Case { media: true, ..Case::new(2560.0, 1.0, 6) };
        for i in &mut c.items {
            i.label = 500.0;
        }
        let l = c.run();
        let label = l.places.iter().find(|p| p.target == Target::Item(0)).copied();
        assert!(label.is_some_and(|p| p.label && p.rect.w == 40.0 + 160.0 + 4.0));
        c.width = 1280.0;
        let l = c.run();
        assert!(l.places.iter().all(|p| !p.label) && has(&l, Target::Media) && l.hidden.is_empty());
        c.width = 800.0;
        let l = c.run();
        assert!(!has(&l, Target::Media) && l.hidden.is_empty() && !has(&l, Target::More));
    }

    #[test]
    fn frames() {
        let screen = Rect::new(-1920.0, 100.0, 1920.0, 1080.0);
        let f = frame(screen, 1.5, Edge::Bottom, &Metrics::STANDARD, 18.0);
        assert_eq!(f.bar, Rect::new(-1911.0, 1099.0, 1902.0, 72.0));
        assert_eq!(f.window, Rect::new(-1920.0, 1081.0, 1920.0, 99.0));
        assert_eq!(f.reserve, 90.0);
        let f = frame(screen, 1.0, Edge::Top, &Metrics::TOUCH.docked(), 0.0);
        assert_eq!((f.bar, f.window, f.reserve), (Rect::new(-1920.0, 100.0, 1920.0, 56.0), Rect::new(-1920.0, 100.0, 1920.0, 56.0), 56.0));
    }

    #[test]
    fn nothing_above_the_reserved_strip_takes_clicks() {
        let screen = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        for (m, scale) in [(Metrics::STANDARD, 1.0f32), (Metrics::STANDARD, 1.5), (Metrics::STANDARD.docked(), 1.0)] {
            let room = (20.0 * scale).round();
            let f = frame(screen, scale, Edge::Bottom, &m, room);
            let a = f.click_area(room);
            // The window's top is `room` above the dock.
            assert_eq!(f.bar.y - room + a.y, screen.bottom() - f.reserve);
            assert_eq!((a.x, a.w, a.bottom()), (0.0, f.bar.w, room + f.bar.h));
        }
    }

    #[test]
    fn the_last_pixel_of_each_screen_is_the_dock() {
        // A 4K screen at 150 %, and one at 100 % to its left and lower.
        let screens = [(Rect::new(0.0, 0.0, 3840.0, 2160.0), 1.5, 9.0), (Rect::new(-1920.0, 700.0, 1920.0, 1080.0), 1.0, 6.0)];
        for (screen, scale, margin) in screens {
            let f = frame(screen, scale, Edge::Bottom, &Metrics::STANDARD, (20.0 * scale).round());
            let h = 48.0 * scale;
            assert_eq!((f.bar.x - screen.x, screen.bottom() - f.bar.bottom(), f.reserve), (margin, margin, h + 2.0 * margin));
            // Up: the second window takes the margin and leaves the room above the dock alone.
            assert_eq!(f.edge_window(true), Rect::new(screen.x, f.bar.y, screen.w, h + margin));
            assert_eq!(f.edge_window(false), Rect::new(screen.x, screen.bottom() - 2.0, screen.w, 2.0));
            let l = Case { width: screen.w, ..Case::new(0.0, scale, 100) }.run();
            let at = |x: f32, y: f32| {
                // The dock's window starts `room` above the dock, and its hits do not count that.
                let room = (20.0 * scale) as i32;
                let (x, y) = in_window((x as i32, y as i32), (f.bar.x as i32, f.bar.y as i32), room);
                l.hit(x as f32, (y - room) as f32)
            };
            let (right, bottom) = (screen.right() - 1.0, screen.bottom() - 1.0);
            assert_eq!(at(screen.x, bottom), Some(Target::Start));
            assert_eq!(at(right, bottom), Some(Target::ShowDesktop));
            let app = l.places.iter().find(|p| p.target == Target::Item(1)).map(|p| p.rect).unwrap_or_default();
            assert_eq!(at(f.bar.x + app.x + app.w / 2.0, bottom), Some(Target::Item(1)));
            // Beyond it is the next screen, not the dock.
            assert_eq!((at(right + 1.0, bottom), at(right, bottom + 1.0), at(right, f.bar.y - 1.0)), (None, None, None));
        }
        let top = frame(Rect::new(0.0, 0.0, 1000.0, 800.0), 1.0, Edge::Top, &Metrics::STANDARD, 20.0);
        assert_eq!((top.edge_window(true), top.edge_window(false)), (Rect::new(0.0, 0.0, 1000.0, 54.0), Rect::new(0.0, 0.0, 1000.0, 2.0)));
    }

    #[test]
    fn previews_strip_or_list() {
        let card = (236.0, 182.0);
        assert!(as_strip(6, card, 8.0, (1904.0, 900.0)));
        assert!(!as_strip(7, card, 8.0, (5000.0, 900.0)));
        assert!(!as_strip(6, card, 8.0, (1350.0, 900.0)));
        assert!(!as_strip(1, card, 8.0, (1350.0, 150.0)));
    }

    #[test]
    fn every_row_can_be_scrolled_to() {
        for n in [1, 5, 30, 200] {
            let h: Vec<f32> = (0..n).map(|i| if i % 7 == 3 { 9.0 } else { 34.0 }).collect();
            for room in [10.0, 100.0, 333.0, 100_000.0] {
                for want in 0..n {
                    for first in [0, want, n + 5] {
                        let v = rows_in_view(&h, first, Some(want), room);
                        assert!(v.contains(&want) && v.end <= n);
                        assert!(v.len() == 1 || h[v].iter().sum::<f32>() <= room + 0.1);
                    }
                }
                // Scrolled past the end: the last rows, filling the room.
                let v = rows_in_view(&h, usize::MAX, None, room);
                assert_eq!(v.end, n);
                assert!(v.start == 0 || h[v.start - 1..].iter().sum::<f32>() > room);
            }
        }
        assert_eq!(rows_in_view(&[], 3, Some(1), 50.0), 0..0);
    }

    #[test]
    fn keys() {
        use Target::*;
        let order = [Start, Item(0), Item(1), More, Chevron, Clock];
        assert_eq!(key(&order, None, Key::Right), Act::Focus(Start));
        assert_eq!(key(&order, None, Key::Left), Act::Focus(Clock));
        assert_eq!(key(&order, Some(Clock), Key::Right), Act::Focus(Start));
        assert_eq!(key(&order, Some(Start), Key::Left), Act::Focus(Clock));
        assert_eq!(key(&order, Some(Item(9)), Key::Right), Act::Focus(Start));
        assert_eq!(key(&order, Some(Item(1)), Key::Enter), Act::Invoke(Item(1)));
        assert_eq!(key(&order, Some(Item(1)), Key::Menu), Act::Menu(Item(1)));
        assert_eq!(key(&order, Some(Item(9)), Key::Enter), Act::Nothing);
        assert_eq!(key(&order, Some(Item(1)), Key::Escape), Act::Leave);
        assert_eq!((key(&order, None, Key::Home), key(&order, None, Key::End)), (Act::Focus(Start), Act::Focus(Clock)));
        for k in [Key::Left, Key::Right, Key::Home, Key::End, Key::Enter, Key::Menu] {
            assert_eq!(key(&[], Some(Start), k), Act::Nothing);
        }
        assert_eq!(next_app(&order, None, false), Some(Item(0)));
        assert_eq!(next_app(&order, Some(Item(1)), false), Some(More));
        assert_eq!(next_app(&order, Some(More), false), Some(Item(0)));
        assert_eq!(next_app(&order, None, true), Some(More));
        assert_eq!(next_app(&[Start], None, false), None);
        assert_eq!(first_of_tray(&order), Some(Chevron));
    }

    #[test]
    fn focus_goes_to_a_neighbour() {
        use Target::*;
        let t = |n| Tray(TrayId::Window(1, n));
        let old = [Start, Chevron, t(0), t(1), t(2), Net];
        // Still there: it stays.
        assert_eq!(refocus(&old, &old, Some(t(1))), Some(t(1)));
        // Gone or gone behind the arrow: the next one, then the one before.
        assert_eq!(refocus(&old, &[Start, Chevron, t(0), t(2), Net], Some(t(1))), Some(t(2)));
        assert_eq!(refocus(&old, &[Start, Chevron, t(0)], Some(t(1))), Some(t(0)));
        assert_eq!(refocus(&old, &[Start, Net], Some(t(1))), Some(Net));
        // Gone before the change, or nothing of the old left.
        assert_eq!(refocus(&old, &[Start, Net], Some(t(9))), Some(Net));
        assert_eq!(refocus(&old, &[Start, Net], None), Some(Net));
        assert_eq!(refocus(&old, &[Clock], Some(t(1))), Some(Clock));
        assert_eq!(refocus(&old, &[], Some(t(1))), None);
    }

    #[test]
    fn icons_that_do_not_fit_are_behind_the_arrow() {
        let tray = [(1, true), (2, false), (3, true), (4, true)];
        assert_eq!(overflow(tray, 3), [2]);
        assert_eq!(overflow(tray, 1), [2, 3, 4]);
        assert_eq!(overflow(tray, 0), [1, 2, 3, 4]);
    }

    #[test]
    fn focus_after_a_rebuild() {
        let old = [Some(1), Some(2), None, Some(4)];
        // Still there, at its new name.
        assert_eq!(after_rebuild(&old, 1, &[1, 2, 4], 9), Some(2));
        // Folded into the menu.
        assert_eq!(after_rebuild(&old, 1, &[1, 4, 9], 9), Some(9));
        // Gone: the next one, then the one before.
        assert_eq!(after_rebuild(&old, 2, &[1, 2, 4], 9), Some(4));
        assert_eq!(after_rebuild(&old, 2, &[1, 2], 9), Some(2));
        assert_eq!(after_rebuild(&old, 2, &[7, 9], 9), Some(9));
        assert_eq!(after_rebuild(&old, 2, &[7], 9), Some(7));
    }

    #[test]
    fn focus_neighbour_needs_the_row_of_the_buttons_it_replaces() {
        // 2 is focused; a first rebuild added 3 after it, this one closes 2.
        let new = [1, 3, 4];
        assert_eq!(after_rebuild(&[Some(1), None, Some(3), Some(4)], 1, &new, 9), Some(3));
        // A row drawn before the first rebuild does not know 3, and passes it by.
        assert_eq!(after_rebuild(&[Some(1), None, Some(4)], 1, &new, 9), Some(4));
    }

    #[test]
    fn states_in_words() {
        let s = ButtonState { windows: 3, active: true, ..Default::default() };
        assert_eq!(s.words(), "3 windows, active");
        assert_eq!(ButtonState::default().words(), "pinned");
        let s = ButtonState { windows: 1, attention: true, progress: Progress::Error(0.42), badge: Badge::Dot, ..Default::default() };
        assert_eq!(s.words(), "1 window, needs attention, error at 42 percent, has a badge");
    }

    #[test]
    fn room_comes_from_the_width_and_is_exactly_what_fits() {
        let metrics = [Metrics::STANDARD, Metrics::COMPACT, Metrics::TOUCH, Metrics::STANDARD.docked(), arty(Metrics::STANDARD), arty(Metrics::COMPACT), arty(Metrics::TOUCH), Metrics { frame: true, ..Metrics::STANDARD }, Metrics { frame: true, ..Metrics::TOUCH }];
        let tray = [TrayId::Window(1, 0), TrayId::Window(1, 1)];
        for metrics in metrics {
            for scale in [1.0f32, 1.25, 1.5, 2.0] {
                for width in (0..2000).step_by(7).map(|w| w as f32) {
                    for tray_hidden in [false, true] {
                        let end = [(Target::Net, (metrics.small * scale).round()), (Target::Clock, (71.3 * scale).ceil())];
                        let lay = |items: &[ItemIn], extras: &[(Target, f32)]| {
                            let i = Input { w: width, h: metrics.bar_h * scale, scale, edge: Edge::Bottom, metrics, start: &START, items, extras, tray: &tray, tray_hidden, end: &end };
                            (app_room(&i), layout(&i))
                        };
                        let room = lay(&[], &[]).0;
                        let busy = vec![ItemIn { label: 300.0, active: true }; room + 3];
                        assert_eq!(lay(&busy, &[(Target::Media, 200.0)]).0, room, "items and extras move it");
                        if room == 0 {
                            continue;
                        }
                        let fits = lay(&vec![ItemIn::default(); room], &[]).1;
                        assert!(fits.hidden.is_empty() && fits.tray == tray.len(), "{room} at {width}: {fits:?}");
                        let over = lay(&vec![ItemIn::default(); room + 1], &[]).1;
                        assert!(!over.hidden.is_empty() || over.tray < tray.len(), "more than {room} at {width}");
                    }
                }
            }
        }
    }

    #[test]
    fn combining_when_full_settles() {
        let windows: Vec<taskgroup::Window> = (0..30).map(|n| taskgroup::Window { hwnd: n, monitor: 1, group: format!("app{}", n % 4) }).collect();
        for width in (100..2000).step_by(13) {
            let i = Input { w: width as f32, h: 48.0, scale: 1.0, edge: Edge::Bottom, metrics: Metrics::STANDARD, start: &START, items: &[], extras: &[], tray: &[], tray_hidden: false, end: &[] };
            let room = app_room(&i);
            let buttons = taskgroup::arrange(&[], &windows, |_, _| None, Show::All, combining(config::Combine::WhenFull, room));
            let items = vec![ItemIn::default(); buttons.len()];
            assert_eq!(app_room(&Input { items: &items, ..i }), room);
            assert!(buttons.len() <= room.max(4), "{} buttons in {room}", buttons.len());
        }
    }

    #[test]
    fn settings_become_what_arranging_takes() {
        let bars = [10, 20];
        assert_eq!(showing(WindowsOn::All, 20, &bars), Show::All);
        assert_eq!(showing(WindowsOn::SameMonitor, 20, &bars), Show::Own { bar: 20, bars: &bars });
        assert_eq!(combining(config::Combine::Always, 3), Combine::Always);
        assert_eq!(combining(config::Combine::WhenFull, 3), Combine::WhenFull { room: 3 });
        assert_eq!(combining(config::Combine::Never, 3), Combine::Never);
        assert_eq!((Edge::from(config::Edge::Top), Edge::from(config::Edge::Bottom)), (Edge::Top, Edge::Bottom));
    }

    #[test]
    fn each_edge_reserves_hides_and_takes_clicks_on_its_side() {
        let screen = Rect::new(-1920.0, 100.0, 1920.0, 1080.0);
        let room = 30.0;
        let bottom = frame(screen, 1.5, Edge::Bottom, &Metrics::STANDARD, room);
        let top = frame(screen, 1.5, Edge::Top, &Metrics::STANDARD, room);
        assert_eq!(bottom.reserve_rect(), Rect::new(-1920.0, 1090.0, 1920.0, 90.0));
        assert_eq!(top.reserve_rect(), Rect::new(-1920.0, 100.0, 1920.0, 90.0));
        assert_eq!(Edge::Bottom.window_at(bottom.bar, room, 0.0), Rect::new(-1911.0, 1069.0, 1902.0, 102.0));
        assert_eq!(Edge::Top.window_at(top.bar, room, 0.0), Rect::new(-1911.0, 109.0, 1902.0, 102.0));
        assert_eq!((Edge::Bottom.inset(room), Edge::Top.inset(room)), (30.0, 0.0));
        assert_eq!(bottom.input_area(room), bottom.click_area(room));
        assert_eq!(top.input_area(room), Rect::new(0.0, 0.0, 1902.0, 81.0));
        assert_eq!(top.input_area(0.0), Rect::new(0.0, 0.0, 1902.0, 72.0));
        for f in [bottom, top] {
            // Nothing past the reserved strip takes clicks.
            let w = f.edge.window_at(f.bar, room, 0.0);
            let a = f.input_area(room);
            let s = f.reserve_rect();
            assert!(w.y + a.y >= s.y && w.y + a.bottom() <= s.bottom(), "{f:?}");
            assert_eq!(f.edge.slide(1.0, f.window.h), 0.0);
            let gone = f.edge.window_at(f.bar, room, f.edge.slide(0.0, f.window.h));
            assert!(gone.y >= screen.bottom() || gone.bottom() <= screen.y, "still on screen: {gone:?}");
        }
        assert_eq!((Edge::Bottom.slide(0.5, 80.0), Edge::Top.slide(0.5, 80.0)), (10.0, -10.0));
        let asked = Rect::new(0.0, 40.0, 1920.0, 1000.0);
        assert_eq!(Edge::Bottom.after_query(asked, 60.0), Rect::new(0.0, 980.0, 1920.0, 60.0));
        assert_eq!(Edge::Top.after_query(asked, 60.0), Rect::new(0.0, 40.0, 1920.0, 60.0));
    }

    #[test]
    fn the_pointer_at_each_edge() {
        let s = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let (b, t) = (Edge::Bottom, Edge::Top);
        assert!(b.at_edge(s, 0.0, 799.0) && !b.at_edge(s, 0.0, 798.0) && !b.at_edge(s, 0.0, 800.0));
        assert!(t.at_edge(s, 999.0, 0.0) && !t.at_edge(s, 999.0, 1.0) && !t.at_edge(s, 1000.0, 0.0));
        assert!(b.near_edge(s, 5.0, 600.0) && !b.near_edge(s, 5.0, 599.0));
        assert!(t.near_edge(s, 5.0, 199.0) && !t.near_edge(s, 5.0, 200.0));
        let low = Rect::new(6.0, 746.0, 988.0, 48.0);
        assert!(b.keeps_out(low, 500.0, 799.0, 8.0) && b.keeps_out(low, 500.0, 738.0, 8.0) && !b.keeps_out(low, 500.0, 737.0, 8.0));
        let high = Rect::new(6.0, 6.0, 988.0, 48.0);
        assert!(t.keeps_out(high, 500.0, 0.0, 8.0) && t.keeps_out(high, 500.0, 61.0, 8.0) && !t.keeps_out(high, 500.0, 62.0, 8.0));
        assert!(!t.keeps_out(high, 1002.0, 0.0, 8.0));
    }

    #[test]
    fn popups_open_away_from_their_edge() {
        let area = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let (low, high) = (Rect::new(6.0, 746.0, 988.0, 48.0), Rect::new(6.0, 6.0, 988.0, 48.0));
        assert_eq!(Edge::Bottom.popup_at(low, 500, (301, 200), 10, 8, area), (350, 536));
        assert_eq!(Edge::Top.popup_at(high, 500, (301, 200), 10, 8, area), (350, 64));
        // Kept on the screen at its sides and, when too tall, at its top.
        assert_eq!(Edge::Top.popup_at(high, 0, (300, 200), 10, 8, area), (8, 64));
        assert_eq!(Edge::Bottom.popup_at(low, 990, (300, 900), 10, 8, area), (692, 8));
    }

    // ---------- The window around a pop-up ----------

    #[test]
    fn panel_at_stands_over_the_dock_or_a_higher_button() {
        let area = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let low = Rect::new(100.0, 700.0, 800.0, 100.0);
        assert_eq!(Edge::Bottom.panel_at(low, 500, None, (300, 200), 10, area), (350, 490));
        assert_eq!(Edge::Bottom.panel_at(low, 500, Some(680), (300, 200), 10, area), (350, 470));
        assert_eq!(Edge::Bottom.panel_at(low, 990, Some(720), (300, 200), 10, area), (692, 490));
        // Never pushed down over the dock, however tall.
        assert_eq!(Edge::Bottom.panel_at(low, 500, None, (300, 900), 10, area), (350, -210));
        let high = Rect::new(100.0, 0.0, 800.0, 54.0);
        assert_eq!(Edge::Top.panel_at(high, 0, Some(20), (300, 200), 10, area), (8, 64));
    }

    /// A pop-up placed by `popup_at` (10 DIP from the dock, 8 DIP inside the screen) with its
    /// button at `cx` DIP, and its window, at `scale`; all given and returned in screen pixels.
    fn popup_case(screen: Rect, scale: f32, edge: Edge, cx: f32) -> (Rect, Rect, Rect) {
        let px = |dip: f32| (dip * scale).round();
        let bar = frame(screen, scale, edge, &Metrics::STANDARD, px(20.0)).bar;
        let (w, h) = (px(360.0), px(400.0));
        let (x, y) = edge.popup_at(bar, (screen.x + px(cx)) as i32, (w as i32, h as i32), px(10.0) as i32, px(8.0) as i32, screen);
        let panel = Rect::new(x as f32, y as f32, w, h);
        (panel, popup_window(panel, px(20.0), screen, Some((edge, bar))), bar)
    }

    #[test]
    fn a_dock_strip_serves_until_the_dock_leaves_it() {
        let need = dock_need(1000, 60, 0, 1080, 1.0);
        assert_eq!(need, (964, 1080));
        assert!(spans(need, 700, 1080));
        // The dock moved above the strip, or grew past it.
        assert!(!spans(dock_need(600, 60, 0, 1080, 1.0), 700, 1080));
        assert!(!spans(dock_need(720, 400, 0, 1080, 1.0), 700, 1080));
    }

    #[test]
    fn popup_backdrop_covers_the_window_and_its_reach() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let px = |dip: f32| (dip * scale).round();
            // A second screen, left of the main one.
            let screen = Rect::new(-px(1920.0), 0.0, px(1920.0), px(1080.0));
            let at = |x: f32, y: f32| Rect::new(screen.x + px(x), px(y), px(400.0), px(430.0));
            for win in [at(0.0, 0.0), at(760.0, 596.0), at(1520.0, 640.0)] {
                let (need, read) = (popup_need(win, screen, scale), popup_read(win, screen, scale));
                assert!(holds(screen, need) && holds(screen, read), "x{scale} {read:?}");
                assert!(holds(read, need) && holds(need, win), "x{scale} {read:?}");
                assert!(read.w >= px(400.0) && read.h >= px(466.0), "x{scale} {read:?}");
            }
            // Grown towards the middle: from the bottom right corner, up and to the left.
            let read = popup_read(at(1520.0, 640.0), screen, scale);
            assert_eq!((read.right(), read.bottom()), (screen.right(), screen.bottom()), "x{scale}");
            assert_eq!((read.w, read.h), (px(520.0), px(720.0)), "x{scale}");
        }
    }

    /// The windows of panels `sizes` (DIP) opened from the right end of a dock at `edge`.
    fn panel_windows(screen: Rect, scale: f32, edge: Edge, sizes: &[(f32, f32)]) -> Vec<Rect> {
        let px = |dip: f32| (dip * scale).round();
        let bar = frame(screen, scale, edge, &Metrics::STANDARD, px(20.0)).bar;
        sizes
            .iter()
            .map(|&(w, h)| {
                let (w, h) = (px(w), px(h));
                let (x, y) = edge.popup_at(bar, (screen.right() - px(60.0)) as i32, (w as i32, h as i32), px(10.0) as i32, px(8.0) as i32, screen);
                popup_window(Rect::new(x as f32, y as f32, w, h), px(SHADOW_ROOM), screen, Some((edge, bar)))
            })
            .collect()
    }

    #[test]
    fn panels_region_holds_what_each_panel_needs() {
        // Control center, calendar, network, sound (DIP).
        let sizes = [(360.0, 380.0), (340.0, 472.0), (360.0, 300.0), (360.0, 520.0)];
        for scale in [1.0f32, 1.5, 2.0] {
            let (w, h) = ((1920.0 * scale).round(), (1080.0 * scale).round());
            // The main screen, and a second one left of and above it.
            for screen in [Rect::new(0.0, 0.0, w, h), Rect::new(-w, -h, w, h)] {
                for edge in [Edge::Bottom, Edge::Top] {
                    let windows = panel_windows(screen, scale, edge, &sizes);
                    let region = panels_region(&windows, screen, scale);
                    let case = format!("x{scale} {edge:?} {screen:?}: {region:?}");
                    assert!(holds(screen, region), "{case}");
                    assert!(region.w * region.h <= UNION_MAX * scale * scale, "{case}");
                    for &win in &windows {
                        assert!(holds(region, popup_need(win, screen, scale)), "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn panels_region_on_small_screens_and_without_panels() {
        for scale in [1.0f32, 1.5, 2.0] {
            // Smaller than a panel, both ways.
            for screen in [Rect::new(0.0, 0.0, 800.0, 600.0), Rect::new(-320.0, -200.0, 320.0, 200.0)] {
                for edge in [Edge::Bottom, Edge::Top] {
                    let windows = panel_windows(screen, scale, edge, &[(360.0, 520.0), (340.0, 472.0)]);
                    let region = panels_region(&windows, screen, scale);
                    assert!(region.w > 0.0 && region.h > 0.0 && holds(screen, region), "x{scale} {edge:?} {region:?}");
                }
            }
        }
        let screen = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        assert_eq!(panels_region(&[], screen, 1.0), Rect::default());
        // A window wholly off the screen has no size there, never a negative one.
        let off = panels_region(&[Rect::new(5000.0, 5000.0, 100.0, 100.0)], screen, 1.0);
        assert!(off.w >= 0.0 && off.h >= 0.0, "{off:?}");
    }

    #[test]
    fn popup_region_fits_grows_or_replaces() {
        let need = Rect::new(1500.0, 300.0, 300.0, 400.0);
        let fresh = Rect::new(1400.0, 280.0, 520.0, 720.0);
        assert_eq!(popup_region(None, need, fresh, 1.0), Some(fresh));
        assert_eq!(popup_region(Some(fresh), need, fresh, 1.0), None);
        // A neighbour: both are kept.
        let old = Rect::new(1000.0, 280.0, 520.0, 720.0);
        assert_eq!(popup_region(Some(old), need, fresh, 1.0), Some(Rect::new(1000.0, 280.0, 920.0, 720.0)));
        // Too far to hold both: the old one goes. At twice the scale the same pixels are small.
        let far = Rect::new(0.0, 280.0, 520.0, 720.0);
        assert_eq!(popup_region(Some(far), need, fresh, 1.0), Some(fresh));
        assert_eq!(popup_region(Some(far), need, fresh, 2.0), Some(Rect::new(0.0, 280.0, 1920.0, 720.0)));
        // Exactly the limit still grows.
        let left = Rect::new(fresh.x - 520.0, fresh.y, 520.0, 720.0);
        assert_eq!(popup_region(Some(left), need, fresh, 1.0), Some(Rect::new(left.x, 280.0, 1040.0, 720.0)));
    }

    #[test]
    fn dock_reach_holds_an_app_menu_and_previews_at_each_scale() {
        for percent in 100..=350 {
            let s = percent as f32 / 100.0;
            let screen = Rect::new(0.0, 0.0, 3840.0, 2160.0);
            for edge in [Edge::Bottom, Edge::Top] {
                let bar = Rect::new(1000.0, if edge == Edge::Bottom { 1900.0 } else { 100.0 }, 800.0, (48.0 * s).round());
                // A running app's plain menu (five rows and a separator) 8 DIP off the dock, and
                // previews 10 DIP off it, sized and placed as the app does.
                let menu: f32 = [MENU_ROW, MENU_ROW, MENU_ROW, MENU_ROW, MENU_SEP, MENU_ROW].iter().map(|h| h * s).sum();
                for (h, gap) in [(2.0 * MENU_PAD * s + menu, 8.0), (PREVIEW_H * s, 10.0)] {
                    let (w, h) = ((300.0 * s).ceil() as i32, h.ceil() as i32);
                    let (x, y) = edge.popup_at(bar, 1400, (w, h), (gap * s) as i32, (8.0 * s) as i32, screen);
                    let win = popup_window(Rect::new(x as f32, y as f32, w as f32, h as f32), (SHADOW_ROOM * s).round(), screen, Some((edge, bar)));
                    let need = popup_need(win, screen, s);
                    let reach = (DOCK_REACH * s).ceil();
                    match edge {
                        Edge::Bottom => assert!(bar.y - need.y <= reach, "{percent}%: {} > {reach}", bar.y - need.y),
                        Edge::Top => assert!(need.bottom() - bar.bottom() <= reach, "{percent}%: {} > {reach}", need.bottom() - bar.bottom()),
                    }
                }
            }
        }
    }

    #[test]
    fn popup_waits_for_live_glass_only_while_it_can_come() {
        // Watched; or not yet, with the dock up or on its way (auto-hide switched on under a panel).
        assert!(waits_for_glass(true, 0, false));
        assert!(waits_for_glass(true, 3, true));
        assert!(waits_for_glass(false, 0, true));
        // It failed or was lost, or nothing will open it: the wallpaper.
        assert!(!waits_for_glass(false, 1, true));
        assert!(!waits_for_glass(false, 0, false));
    }

    #[test]
    fn popup_backdrop_crop_keeps_the_columns_asked_for() {
        // Two rows of three pixels, each byte its pixel's number.
        let px: Vec<u8> = (0..6u8).flat_map(|n| [n; 4]).collect();
        assert_eq!(crop_columns(&px, 3, 1, 3), [1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 5, 5, 5, 5]);
        assert!(!holds(Rect::new(0.0, 0.0, 10.0, 10.0), Rect::new(5.0, 5.0, 6.0, 5.0)));
    }

    #[test]
    fn popup_window_is_the_same_in_dips_at_each_scale() {
        for scale in [1.0f32, 1.5, 2.0] {
            let screen = Rect::new(0.0, 0.0, 1920.0 * scale, 1080.0 * scale);
            let dips = |r: Rect| Rect::new(r.x / scale, r.y / scale, r.w / scale, r.h / scale);
            let (panel, win, bar) = popup_case(screen, scale, Edge::Bottom, 960.0);
            // Centred on its button, 10 DIP above the dock, where the window ends.
            assert_eq!(dips(panel), Rect::new(780.0, 616.0, 360.0, 400.0), "x{scale}");
            assert_eq!(dips(win), Rect::new(760.0, 596.0, 400.0, 430.0), "x{scale}");
            assert_eq!(win.bottom(), bar.y, "x{scale}");
            let (panel, win, bar) = popup_case(screen, scale, Edge::Top, 960.0);
            assert_eq!(dips(panel), Rect::new(780.0, 64.0, 360.0, 400.0), "x{scale}");
            assert_eq!(dips(win), Rect::new(760.0, 54.0, 400.0, 430.0), "x{scale}");
            assert_eq!(win.y, bar.bottom(), "x{scale}");
        }
    }

    #[test]
    fn popup_window_stops_at_each_edge_of_each_screen() {
        // The main screen, and a second one to its left and lower, at negative coordinates.
        for screen in [Rect::new(0.0, 0.0, 1920.0, 1080.0), Rect::new(-1920.0, 700.0, 1920.0, 1080.0)] {
            for edge in [Edge::Bottom, Edge::Top] {
                // At the screen's sides the panel keeps 8 px, so the shadow gets those 8 only.
                let (panel, win, _) = popup_case(screen, 1.0, edge, 0.0);
                assert_eq!((panel.x, win.x, win.right()), (screen.x + 8.0, screen.x, panel.right() + 20.0));
                let (panel, win, _) = popup_case(screen, 1.0, edge, 1920.0);
                assert_eq!((panel.right(), win.right(), win.x), (screen.right() - 8.0, screen.right(), panel.x - 20.0));
            }
            // Each corner, away from a dock.
            let (l, t) = (screen.x + 8.0, screen.y + 8.0);
            let (r, b) = (screen.right() - 108.0, screen.bottom() - 108.0);
            for (x, y, wx, wy) in [(l, t, screen.x, screen.y), (r, t, r - 20.0, screen.y), (l, b, screen.x, b - 20.0), (r, b, r - 20.0, b - 20.0)] {
                let win = popup_window(Rect::new(x, y, 100.0, 100.0), 20.0, screen, None);
                assert_eq!(win, Rect::new(wx, wy, 128.0, 128.0));
            }
        }
    }

    #[test]
    fn popup_window_without_a_dock_has_the_margin_on_every_side() {
        let screen = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let panel = Rect::new(500.0, 300.0, 360.0, 400.0);
        assert_eq!(popup_window(panel, 20.0, screen, None), Rect::new(480.0, 280.0, 400.0, 440.0));
    }

    #[test]
    fn popup_window_never_cuts_into_the_panel() {
        let screen = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let panel = Rect::new(500.0, 300.0, 360.0, 400.0);
        // Touching the dock, then reaching over it.
        for (dock_y, edge) in [(700.0, Edge::Bottom), (690.0, Edge::Bottom), (252.0, Edge::Top), (262.0, Edge::Top)] {
            let win = popup_window(panel, 20.0, screen, Some((edge, Rect::new(0.0, dock_y, 1920.0, 48.0))));
            let want = match edge {
                Edge::Bottom => Rect::new(480.0, 280.0, 400.0, 420.0),
                Edge::Top => Rect::new(480.0, 300.0, 400.0, 420.0),
            };
            assert_eq!(win, want, "dock at {dock_y}");
        }
    }
}
