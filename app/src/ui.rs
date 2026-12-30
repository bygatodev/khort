//! Вікно khort. Одне на всі випадки: мале біля трею, повне, перший запуск, запит, хід передачі.
use crate::lang::{self, tf, tr};
use crate::{clipboard, from_clipboard, update, what, Cmd, Shared};
use egui::*;
#[cfg(target_os = "android")]
use crate::rfd;
use khort_core::{discovery::Channel, engine::{now, Device, Engine, Pair, Record, Reply, Settings, State, Transfer}, names::Dup, Ap, DeviceId, Payload};
#[path = "pages.rs"]
mod pages;
#[path = "web.rs"]
mod web;
#[path = "chat.rs"]
mod chat;
#[cfg(mobile)]
use crate::shoot;
#[cfg(mobile)]
#[path = "phone.rs"]
mod phone;
use pages::Step;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const fn c(r: u8, g: u8, b: u8) -> Color32 { Color32::from_rgb(r, g, b) }
/// Світлий вигляд замість темного.
static DAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
macro_rules! palette { ($($n:ident $d:expr, $l:expr;)*) => { $(#[allow(non_snake_case)] fn $n() -> Color32 { if DAY.load(SeqCst) { $l } else { $d } })* } }
palette! {
    BG c(23, 24, 26), c(242, 243, 244);
    PANEL c(33, 35, 38), Color32::WHITE;
    RAISED c(41, 43, 47), c(228, 230, 233);
    SOFT c(51, 54, 59), c(228, 230, 233);
    HOVER c(74, 77, 84), c(211, 214, 219);
    LINE c(51, 54, 59), c(222, 225, 229);
    EDGE c(107, 111, 119), c(138, 143, 151);
    TEXT c(243, 244, 245), c(23, 24, 26);
    DIM c(176, 180, 187), c(85, 90, 98);
    LIGHT c(233, 235, 237), c(33, 35, 38);
    HOT Color32::WHITE, c(62, 65, 71);
    INK c(23, 24, 26), Color32::WHITE;
    BLUE c(90, 162, 245), c(31, 102, 196);
    GREEN c(37, 201, 139), c(22, 138, 94);
    RED c(255, 122, 133), c(190, 40, 55);
    GOLD c(245, 166, 91), c(156, 90, 16);
    WARN c(255, 158, 120), c(176, 66, 22);
    OFF c(134, 138, 146), c(138, 143, 151);
    RIM c(64, 67, 73), c(200, 204, 210);
    SCAR c(58, 40, 44), c(250, 226, 229);
    VEIL Color32::from_white_alpha(6), Color32::from_black_alpha(8);
}
const LOGO: Color32 = c(47, 134, 240);
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn font(z: f32) -> FontId { FontId::proportional(z) }
fn bold(z: f32) -> FontId { FontId::new(z, FontFamily::Name("b".into())) }

/// Відрізає від прямокутника смуги: так розкладено всі екрани.
struct Cut(Rect);
impl Cut {
    fn top(&mut self, h: f32) -> Rect { let r = Rect::from_min_size(self.0.min, vec2(self.0.width(), h)); self.0.min.y += h; r }
    fn bottom(&mut self, h: f32) -> Rect { self.0.max.y -= h; Rect::from_min_max(pos2(self.0.min.x, self.0.max.y), pos2(self.0.max.x, self.0.max.y + h)) }
    fn left(&mut self, w: f32) -> Rect { let r = Rect::from_min_size(self.0.min, vec2(w, self.0.height())); self.0.min.x += w; r }
    fn right(&mut self, w: f32) -> Rect { self.0.max.x -= w; Rect::from_min_max(pos2(self.0.max.x, self.0.min.y), pos2(self.0.max.x + w, self.0.max.y)) }
}
fn columns(r: Rect, n: usize, gap: f32) -> Vec<Rect> {
    let w = (r.width() - gap * (n as f32 - 1.0)) / n as f32;
    (0..n).map(|i| Rect::from_min_size(r.min + vec2((w + gap) * i as f32, 0.0), vec2(w, r.height()))).collect()
}
/// Шрифт програми знає латиницю й кирилицю. Емодзі, ієрогліфи та інше беремо з Windows, і лише коли вони трапились: ці шрифти великі.
static RARE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
fn rare(s: &str) {
    if RARE.load(SeqCst) == 0 && s.chars().any(|c| !matches!(c, '\0'..='\u{52f}' | '\u{2000}'..='\u{206f}' | '₴' | '€' | '№' | '™' | '\u{2190}'..='\u{2193}' | '−')) { RARE.store(1, SeqCst); }
}
fn fonts(ctx: &Context, all: bool) {
    let mut f = FontDefinitions::empty();
    let mut more = vec![];
    if all {
        let dir = std::env::var_os("SystemRoot").map(|d| PathBuf::from(d).join("Fonts")).unwrap_or_else(|| "/usr/share/fonts/truetype".into());
        for n in ["segoeui.ttf", "seguisym.ttf", "seguiemj.ttf", "msyh.ttc", "YuGothR.ttc", "malgun.ttf", "freefont/FreeSans.ttf", "wqy/wqy-zenhei.ttc"] {
            if let Ok(b) = std::fs::read(dir.join(n)) { f.font_data.insert(n.into(), Arc::new(FontData::from_owned(b))); more.push(n.to_string()); }
        }
    }
    for (n, b) in [("r", &include_bytes!("../../assets/ui-400.ttf")[..]), ("b", &include_bytes!("../../assets/ui-600.ttf")[..])] {
        f.font_data.insert(n.into(), Arc::new(FontData::from_static(b)));
        f.families.insert(FontFamily::Name(n.into()), [vec![n.to_string()], more.clone()].concat());
    }
    let r = f.families[&FontFamily::Name("r".into())].clone();
    f.families.insert(FontFamily::Proportional, r.clone());
    f.families.insert(FontFamily::Monospace, r);
    ctx.set_fonts(f);
}
/// Кольори стандартних частин egui під поточну тему.
fn dress(ctx: &Context) {
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |s| {
            let v = &mut s.visuals;
            v.panel_fill = BG(); v.window_fill = RAISED(); v.window_stroke = Stroke::new(1.0_f32, RIM()); v.extreme_bg_color = PANEL(); v.override_text_color = Some(TEXT());
            v.selection.bg_fill = HOVER(); v.selection.stroke = Stroke::new(1.0_f32, TEXT()); v.menu_corner_radius = 10.into(); v.window_corner_radius = 10.into();
            for (w, f, b) in [(&mut v.widgets.inactive, SOFT(), SOFT()), (&mut v.widgets.hovered, HOVER(), HOVER()), (&mut v.widgets.active, HOVER(), EDGE()), (&mut v.widgets.open, HOVER(), EDGE())] { w.weak_bg_fill = f; w.bg_fill = f; w.bg_stroke = Stroke::new(1.0_f32, b); w.corner_radius = 8.into(); w.fg_stroke = Stroke::new(1.2_f32, TEXT()); w.expansion = 0.0; }
            s.spacing.button_padding = vec2(10.0, 5.0);
            s.spacing.scroll = style::ScrollStyle::thin();
            s.interaction.selectable_labels = false;
        });
}
/// Один рядок; що не вміщається, закінчується крапками. Повертає ширину.
fn line(ui: &Ui, r: Rect, s: &str, f: FontId, col: Color32, a: Align) -> f32 {
    rare(s);
    let mut j = text::LayoutJob::simple_singleline(s.replace('\n', " "), f, col);
    j.wrap = text::TextWrapping::truncate_at_width(r.width().max(1.0));
    let g = ui.painter().layout_job(j);
    let x = match a { Align::Min => r.left(), Align::Center => r.center().x - g.size().x / 2.0, Align::Max => r.right() - g.size().x };
    let w = g.size().x;
    ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, col);
    w
}
/// Абзац із перенесенням. Повертає висоту.
fn para(ui: &Ui, at: Pos2, w: f32, s: &str, f: FontId, col: Color32) -> f32 {
    rare(s);
    let g = ui.painter().layout(s.into(), f, col, w);
    let h = g.size().y;
    ui.painter().galley(at, g, col);
    h
}
#[derive(Clone, Copy, PartialEq)]
enum Look { Main, Plain, Ghost, Bad }
fn focus(ui: &Ui, r: &Response) { if r.has_focus() { ui.painter().rect_stroke(r.rect.expand(2.0), 9.0, Stroke::new(1.5_f32, BLUE()), StrokeKind::Outside); } }
fn button_z(ui: &Ui, r: Rect, s: &str, k: Look, on: bool, z: f32) -> bool {
    let id = ui.id().with((s, r.min.x as i32, r.min.y as i32));
    let q = ui.interact(r, id, if on { Sense::click() } else { Sense::hover() });
    let hot = on && q.hovered();
    let (fill, ink) = match k { Look::Main => (if hot { HOT() } else { LIGHT() }, INK()), Look::Plain => (if hot { HOVER() } else { SOFT() }, TEXT()), Look::Ghost => (if hot { SOFT() } else { Color32::TRANSPARENT }, TEXT()), Look::Bad => (if hot { SCAR() } else { Color32::TRANSPARENT }, RED()) };
    let (fill, ink) = if on { (fill, ink) } else { (RAISED(), EDGE()) };
    ui.painter().rect(r, 8.0, fill, match k { Look::Ghost => Stroke::new(1.0_f32, EDGE()), Look::Bad => Stroke::new(1.0_f32, RED()), _ => Stroke::NONE }, StrokeKind::Inside);
    line(ui, r.shrink2(vec2(8.0, 0.0)), s, bold(z), ink, Align::Center);
    focus(ui, &q);
    if hot { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    q.clicked()
}
fn button(ui: &Ui, r: Rect, s: &str, k: Look) -> bool { button_z(ui, r, s, k, true, 13.5) }

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq)]
pub enum Ic { Phone, File, Folder, Text, Copy, Up, Down, Add, Back, Next, Load, Photo, Shot, Cam, Pc, Laptop, Out, In, Star, Clock, Sliders, Moon, Close, Min, Max, More, Check, Wifi, Lan, Cable, Spot, Bt, Vpn, Big, Tiny, Unmax, Sync, Reply, Pen, Bin }
fn icon(p: &Painter, r: Rect, k: Ic, col: Color32, w: f32) {
    let s = r.width() / 24.0;
    let l: &[&[(f32, f32)]] = match k {
        Ic::Phone => &[&[(7., 2.), (17., 2.), (17., 22.), (7., 22.), (7., 2.), (8., 2.)], &[(10.5, 18.5), (13.5, 18.5)]],
        Ic::File => &[&[(14., 2.5), (5., 2.5), (5., 21.5), (19., 21.5), (19., 7.5), (14., 2.5), (14., 7.5), (19., 7.5)]],
        Ic::Folder => &[&[(3., 6.), (10., 6.), (12., 9.), (21., 9.), (21., 20.), (3., 20.), (3., 6.), (4., 6.)]],
        Ic::Text => &[&[(4., 5.), (20., 5.), (20., 16.), (11., 16.), (6., 20.), (6., 16.), (4., 16.), (4., 5.), (5., 5.)], &[(8., 9.), (16., 9.)], &[(8., 12.), (13., 12.)]],
        Ic::Copy => &[&[(8., 4.5), (5., 4.5), (5., 21.), (19., 21.), (19., 4.5), (16., 4.5)], &[(8., 2.5), (16., 2.5), (16., 8.), (8., 8.), (8., 2.5), (9., 2.5)]],
        Ic::Up => &[&[(12., 20.), (12., 5.)], &[(5., 12.), (12., 5.), (19., 12.)]],
        Ic::Down => &[&[(12., 4.), (12., 19.)], &[(5., 12.), (12., 19.), (19., 12.)]],
        Ic::Add => &[&[(12., 4.), (12., 20.)], &[(4., 12.), (20., 12.)]],
        Ic::Back => &[&[(14., 5.), (7., 12.), (14., 19.)]],
        Ic::Next => &[&[(9., 5.), (16., 12.), (9., 19.)]],
        Ic::Load => &[&[(12., 4.), (12., 16.)], &[(6., 11.), (12., 17.), (18., 11.)], &[(4., 20.), (20., 20.)]],
        Ic::Photo => &[&[(3., 4.), (21., 4.), (21., 20.), (3., 20.), (3., 4.), (4., 4.)], &[(3., 16.), (8., 11.), (13., 16.), (16., 13.), (21., 18.)], &[(15., 8.), (17., 8.)]],
        Ic::Shot => &[&[(8., 7.), (9.5, 4.5), (14.5, 4.5), (16., 7.), (21., 7.), (21., 19.5), (3., 19.5), (3., 7.), (8., 7.), (9., 5.4)], &[(12., 9.6), (14.5, 10.6), (15.5, 13.1), (14.5, 15.6), (12., 16.6), (9.5, 15.6), (8.5, 13.1), (9.5, 10.6), (12., 9.6), (13., 10.)]],
        Ic::Cam => &[&[(3., 8.), (3., 3.), (8., 3.)], &[(16., 3.), (21., 3.), (21., 8.)], &[(21., 16.), (21., 21.), (16., 21.)], &[(8., 21.), (3., 21.), (3., 16.)], &[(7., 12.), (17., 12.)]],
        Ic::Pc => &[&[(3., 4.), (21., 4.), (21., 16.), (3., 16.), (3., 4.), (4., 4.)], &[(12., 16.), (12., 20.)], &[(7., 20.), (17., 20.)]],
        Ic::Laptop => &[&[(5., 5.), (19., 5.), (19., 15.), (5., 15.), (5., 5.), (6., 5.)], &[(2., 19.), (22., 19.)]],
        Ic::Out => &[&[(6., 18.), (18., 6.)], &[(8., 6.), (18., 6.), (18., 16.)]],
        Ic::In => &[&[(18., 6.), (6., 18.)], &[(16., 18.), (6., 18.), (6., 8.)]],
        Ic::Star => &[&[(12., 3.5), (14.6, 9.), (20.5, 9.7), (16.2, 13.8), (17.3, 19.7), (12., 16.8), (6.7, 19.7), (7.8, 13.8), (3.5, 9.7), (9.4, 9.), (12., 3.5), (12.4, 4.4)]],
        Ic::Clock => &[&[(12., 7.), (12., 12.), (15.5, 14.)]],
        Ic::Sliders => &[&[(3., 7.), (12., 7.)], &[(18., 7.), (21., 7.)], &[(12., 4.), (18., 4.), (18., 10.), (12., 10.), (12., 4.), (13., 4.)], &[(3., 17.), (6., 17.)], &[(12., 17.), (21., 17.)], &[(6., 14.), (12., 14.), (12., 20.), (6., 20.), (6., 14.), (7., 14.)]],
        Ic::Moon => &[&[(19.8, 14.6), (17.2, 14.9), (13.4, 13.6), (10.5, 10.4), (9.6, 7.), (10., 4.1), (6.4, 6.3), (4.2, 10.4), (4.6, 14.9), (7.3, 18.6), (11.6, 20.2), (16.2, 19.2), (19.8, 14.6), (19., 14.7)]],
        Ic::Close => &[&[(6., 6.), (18., 18.)], &[(18., 6.), (6., 18.)]],
        Ic::Min => &[&[(6., 12.), (18., 12.)]],
        Ic::Max => &[&[(6., 6.), (18., 6.), (18., 18.), (6., 18.), (6., 6.), (7., 6.)]],
        Ic::More => &[&[(5., 12.), (7.5, 12.)], &[(10.75, 12.), (13.25, 12.)], &[(16.5, 12.), (19., 12.)]],
        Ic::Lan => &[&[(9., 4.), (15., 4.), (15., 9.), (9., 9.), (9., 4.), (10., 4.)], &[(3.5, 15.), (9.5, 15.), (9.5, 20.), (3.5, 20.), (3.5, 15.), (4.5, 15.)], &[(14.5, 15.), (20.5, 15.), (20.5, 20.), (14.5, 20.), (14.5, 15.), (15.5, 15.)], &[(12., 9.), (12., 12.)], &[(6.5, 15.), (6.5, 12.), (17.5, 12.), (17.5, 15.)]],
        Ic::Cable => &[&[(4., 7.), (4., 17.)], &[(20., 7.), (20., 17.)], &[(4., 12.), (20., 12.)], &[(8., 9.), (8., 15.)], &[(16., 9.), (16., 15.)]],
        Ic::Bt => &[&[(7., 7.5), (17., 16.5), (12., 21.), (12., 3.), (17., 7.5), (7., 16.5)]],
        Ic::Vpn => &[&[(12., 3.), (19.5, 6.), (19.5, 12.), (16.5, 17.5), (12., 21.), (7.5, 17.5), (4.5, 12.), (4.5, 6.), (12., 3.), (13., 3.4)]],
        Ic::Big => &[&[(14., 4.5), (19.5, 4.5), (19.5, 10.)], &[(10., 19.5), (4.5, 19.5), (4.5, 14.)], &[(19.5, 4.5), (13., 11.)], &[(4.5, 19.5), (11., 13.)]],
        Ic::Tiny => &[&[(19.5, 10.), (14., 10.), (14., 4.5)], &[(4.5, 14.), (10., 14.), (10., 19.5)], &[(14., 10.), (20., 4.)], &[(10., 14.), (4., 20.)]],
        Ic::Unmax => &[&[(5., 9.), (15., 9.), (15., 19.), (5., 19.), (5., 9.), (6., 9.)], &[(9., 9.), (9., 5.), (19., 5.), (19., 15.), (15., 15.)]],
        Ic::Reply => &[&[(9., 5.), (4., 10.), (9., 15.)], &[(4., 10.), (15., 10.), (20., 14.), (20., 19.)]],
        Ic::Pen => &[&[(5., 19.), (5., 15.), (15.5, 4.5), (19.5, 8.5), (9., 19.), (5., 19.), (5., 18.)], &[(13., 7.), (17., 11.)]],
        Ic::Bin => &[&[(4., 7.), (20., 7.)], &[(9., 7.), (9., 4.), (15., 4.), (15., 7.)], &[(6., 7.), (7., 20.), (17., 20.), (18., 7.)]],
        Ic::Sync => &[&[(19., 4.), (19., 9.), (14., 9.)]],
        Ic::Wifi | Ic::Spot => &[],
        Ic::Check => &[&[(5., 12.4), (10., 17.4), (19.5, 7.)]],
    };
    let arc = |r0: f32, y: f32, a: f32, b: f32| { let o = r.min + vec2(12.0, y) * s; p.add(Shape::line((0..=14).map(|i| { let t = a + (b - a) * i as f32 / 14.0; o + vec2(t.cos(), t.sin()) * r0 * s }).collect(), Stroke::new(w, col))); };
    use std::f32::consts::PI;
    match k {
        Ic::Wifi => { for q in [4.5, 9.0, 13.5] { arc(q, 19.0, PI * 1.25, PI * 1.75); } p.circle_filled(r.min + vec2(12.0, 18.6) * s, 1.4 * s, col); }
        Ic::Spot => { for q in [4.5, 8.5] { arc(q, 11.0, PI * 0.8, PI * 2.2); } p.circle_filled(r.min + vec2(12.0, 11.0) * s, 1.6 * s, col); p.line_segment([r.min + vec2(12.0, 13.5) * s, r.min + vec2(12.0, 20.5) * s], Stroke::new(w, col)); }
        Ic::Sync => arc(7.5, 12.0, -PI * 0.13, PI * 1.55),
        _ => {}
    }
    if k == Ic::Clock { p.circle_stroke(r.center(), 9.0 * s, Stroke::new(w, col)); }
    for q in l { p.add(Shape::line(q.iter().map(|(x, y)| r.min + vec2(*x, *y) * s).collect(), Stroke::new(w, col))); }
}
fn icon_button(ui: &Ui, r: Rect, k: Ic, tip: &str, col: Color32) -> bool {
    let q = ui.interact(r, ui.id().with((tip, r.min.x as i32, r.min.y as i32)), Sense::click());
    if q.hovered() { ui.painter().rect_filled(r.shrink(1.0), 7.0, SOFT()); ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    icon(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(18.0)), k, if q.hovered() { TEXT() } else { col }, if k == Ic::More { 2.6 } else { 1.7 });
    focus(ui, &q);
    let hit = q.clicked();
    q.on_hover_text(tip);
    hit
}
fn logo(p: &Painter, r: Rect) {
    let s = r.width() / 256.0;
    let at = |x: f32, y: f32| r.min + vec2(x, y) * s;
    p.rect_filled(Rect::from_min_max(at(4., 4.), at(252., 252.)), 44.0 * s, c(51, 54, 59));
    p.rect_filled(Rect::from_min_max(at(60., 48.), at(84., 208.)), 0.0, c(234, 234, 232));
    for q in [&[(180., 60.), (112., 128.), (180., 196.)][..], &[(140., 60.), (180., 60.), (180., 100.)], &[(140., 196.), (180., 196.), (180., 156.)]] { p.add(Shape::line(q.iter().map(|(x, y)| at(*x, *y)).collect(), Stroke::new(22.0 * s, LOGO))); }
    p.rect_filled(Rect::from_min_max(at(169., 49.), at(191., 71.)), 0.0, LOGO);
    p.rect_filled(Rect::from_min_max(at(169., 185.), at(191., 207.)), 0.0, LOGO);
}
fn knob(ui: &Ui, s: Rect, on: bool) {
    ui.painter().rect_filled(s, 6.0, if on { LIGHT() } else { OFF() });
    let x = if on { s.right() - 17.0 } else { s.left() + 3.0 };
    ui.painter().rect_filled(Rect::from_min_size(pos2(x, s.top() + 3.0), vec2(14.0, 14.0)), 4.0, INK());
}
fn switch(ui: &Ui, r: Rect, label: &str, sub: &str, on: &mut bool) -> bool {
    let q = ui.interact(r, ui.id().with(("sw", label, r.min.x as i32)), Sense::click());
    if q.hovered() { ui.painter().rect_filled(r.expand2(vec2(8.0, 0.0)), 4.0, VEIL()); ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    let mut k = Cut(r);
    let s = Rect::from_center_size(k.right(40.0).center(), vec2(36.0, 20.0));
    k.right(12.0);
    if sub.is_empty() { line(ui, k.0, label, font(13.5), TEXT(), Align::Min); } else {
        let m = k.0.center().y;
        line(ui, Rect::from_center_size(pos2(k.0.center().x, m - 8.5), vec2(k.0.width(), 18.0)), label, font(13.5), TEXT(), Align::Min);
        line(ui, Rect::from_center_size(pos2(k.0.center().x, m + 8.5), vec2(k.0.width(), 18.0)), sub, font(12.0), DIM(), Align::Min);
    }
    knob(ui, s, *on);
    focus(ui, &q);
    if q.clicked() { *on ^= true; }
    q.clicked()
}
fn field(ui: &mut Ui, r: Rect, s: &mut String, hint: &str) -> Response { field_id(ui, r, s, hint, None) }
fn field_id(ui: &mut Ui, r: Rect, s: &mut String, hint: &str, id: Option<Id>) -> Response {
    let e = TextEdit::singleline(s);
    let e = match id { Some(i) => e.id(i), None => e };
    let q = ui.put(r, e.font(font(14.0)).text_color(TEXT()).hint_text(RichText::new(hint).color(DIM())).margin(Margin::symmetric(11, 0)).vertical_align(Align::Center).min_size(r.size()).desired_width(r.width()).frame(false));
    ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0_f32, if q.has_focus() { BLUE() } else { EDGE() }), StrokeKind::Inside);
    q
}
/// Кнопка, що відкриває список варіантів. Ширина завжди однакова, тож праві краї збігаються.
fn choose(ui: &mut Ui, r: Rect, id: &str, now: usize, all: &[&str]) -> Option<usize> {
    let mut out = None;
    let q = ui.interact(r, ui.id().with(("choose", id)), Sense::click());
    ui.painter().rect_filled(r, 8.0, if q.hovered() { HOVER() } else { SOFT() });
    let mut k = Cut(r.shrink2(vec2(10.0, 0.0)));
    let a = k.right(10.0).center();
    ui.painter().add(Shape::line(vec![a + vec2(-4.0, -2.0), a + vec2(0.0, 2.0), a + vec2(4.0, -2.0)], Stroke::new(1.5_f32, DIM())));
    k.right(6.0);
    line(ui, k.0, all[now], font(12.5), TEXT(), Align::Min);
    focus(ui, &q);
    if q.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
    Popup::menu(&q).show(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let w = r.width().max(150.0) - 12.0;
        for (i, t) in all.iter().enumerate() {
            let (b, q) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
            if q.hovered() || i == now { ui.painter().rect_filled(b, 6.0, if q.hovered() { HOVER() } else { SOFT() }); }
            line(ui, b.shrink2(vec2(9.0, 0.0)), t, font(12.5), TEXT(), Align::Min);
            if q.clicked() { out = Some(i); ui.close(); }
        }
    });
    out.filter(|i| *i != now)
}
pub fn size(b: u64) -> String {
    let (n, u) = match b { 0..1_000 => (b as f64, "{} Б"), 1_000..1_000_000 => (b as f64 / 1e3, "{} КБ"), 1_000_000..1_000_000_000 => (b as f64 / 1e6, "{} МБ"), _ => (b as f64 / 1e9, "{} ГБ") };
    let s = if n >= 100.0 || b < 1000 { format!("{n:.0}") } else { format!("{n:.1}") };
    tf(u, &[&if lang::english() { s } else { s.replace('.', ",") }])
}
fn left(s: u64) -> String { if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
fn channel(v: Option<Channel>) -> &'static str {
    match v { Some(Channel::Cable) => tr("Кабель напряму"), Some(Channel::Lan) => tr("Локальна мережа"), Some(Channel::Wifi) => "Wi-Fi", Some(Channel::Direct) => tr("Поруч, поза мережею"), Some(Channel::Hotspot) => tr("Точка доступу khort"), Some(Channel::Vpn) => tr("Tailscale / VPN"), Some(Channel::Bluetooth) => "Bluetooth", None => tr("Не в мережі") }
}
fn via_icon(v: Option<Channel>) -> Option<Ic> { Some(match v? { Channel::Cable => Ic::Cable, Channel::Lan => Ic::Lan, Channel::Wifi => Ic::Wifi, Channel::Hotspot | Channel::Direct => Ic::Spot, Channel::Vpn => Ic::Vpn, Channel::Bluetooth => Ic::Bt }) }
/// «сьогодні о 12:10», «вчора о 18:40», «14.12.2026».
fn when(t: u64) -> String { let (h, d) = clock(t); let n = clock(now()).1; if d == n { tf("сьогодні о {}", &[&h]) } else if d + 1 == n { tf("вчора о {}", &[&h]) } else { day(d) } }
fn dot(p: &Painter, at: Pos2, col: Color32) { p.circle_filled(at, 3.5, col); }
fn tile(p: &Painter, r: Rect, k: Ic, col: Color32) { p.rect_filled(r, 8.0, SOFT()); icon(p, Rect::from_center_size(r.center(), r.size() * 0.55), k, col, 1.6); }
/// Година, день і порядковий номер дня за місцевим часом.
fn clock(t: u64) -> (String, u64) {
    let t = t.saturating_add_signed(offset());
    (format!("{}:{:02}", t / 3600 % 24, t / 60 % 60), t / 86400)
}
pub fn offset() -> i64 {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Tz { bias: i32, a: [u16; 32], b: [u16; 8], sb: i32, d: [u16; 32], e: [u16; 8], db: i32 }
        #[link(name = "kernel32")]
        extern "system" { fn GetTimeZoneInformation(t: *mut Tz) -> u32; }
        static O: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
        return *O.get_or_init(|| unsafe { let mut t: Tz = std::mem::zeroed(); let r = GetTimeZoneInformation(&mut t); -60 * (t.bias + if r == 2 { t.db } else { t.sb }) as i64 });
    }
    #[cfg(target_os = "android")]
    return crate::droid::offset();
    #[cfg(not(any(windows, target_os = "android")))]
    {
        #[repr(C)]
        struct Tm { parts: [i32; 9], off: std::ffi::c_long, zone: *const std::ffi::c_char }
        extern "C" { fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm; }
        let t = now() as i64;
        let mut o = Tm { parts: [0; 9], off: 0, zone: std::ptr::null() };
        // SAFETY: обидва вказівники живі до кінця виклику, а розміщення полів однакове в glibc, musl і macOS.
        if unsafe { localtime_r(&t, &mut o) }.is_null() { 0 } else { o.off as i64 }
    }
}
fn day(n: u64) -> String {
    let today = clock(now()).1;
    if n == today { return tr("Сьогодні").into(); }
    if n + 1 == today { return tr("Учора").into(); }
    let (y, m, d) = date(n as i64 * 86400);
    format!("{d:02}.{m:02}.{y}")
}
/// Дата з кількості секунд від 1970 року (алгоритм Говарда Гіннанта).
pub fn date(t: i64) -> (i64, i64, i64) {
    let z = t.div_euclid(86400) + 719468;
    let (era, doe) = (z / 146097, z % 146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// Що зробити після відбитка чи PIN.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum After { Chat(DeviceId), Get, Add, Lock }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Page { Devices, History, Settings }
#[derive(Clone, Copy, PartialEq, Debug)]
enum View { First, Small, Full }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Surf { View(View), Request, Meeting, Progress }
enum Modal { None, Ip { text: String, busy: bool, err: String }, Text(String, Vec<DeviceId>), /// Перше надсилання недовіреному: кому, що, хто саме.
    Stranger(Vec<DeviceId>, Payload, DeviceId, String), Spot(Option<Result<Ap, ()>>), Edit(DeviceId, String, String, String), Forget(DeviceId, String), Metered(Vec<DeviceId>, Payload, u64), Clear, News, Log, /// Звіт про помилку. true: програма впала минулого разу.
    Report(String, bool), /// Повернутися до попередньої версії.
    #[cfg_attr(not(windows), allow(dead_code))] Back(String), /// Перевірка зв'язку: з ким, що показала, швидкість.
    Check(DeviceId, String, Option<Seen>) }
/// Рядки перевірки: добре, погано чи невідомо, і що це означає.
#[derive(Clone, Default)]
pub struct Seen { rows: Vec<(Option<bool>, String)>, tip: String, wall: bool }
/// Picked: файли й кому (порожньо: вибраним у вікні).
enum Msg { #[cfg_attr(target_os = "android", allow(dead_code))] Free(Option<bool>), Seen(DeviceId, Seen), AutoDir(PathBuf), #[cfg_attr(not(mobile), allow(dead_code))]
    /// Прочитали код: true, якщо вже довіряємо одне одному.
    Link(DeviceId, bool), Picked(Vec<PathBuf>, Vec<DeviceId>), Dest(PathBuf), Once(u64, PathBuf), Ip(Result<DeviceId, String>), Note(String), #[cfg_attr(not(windows), allow(dead_code))] Spot(Option<Ap>), Update(update::State, Option<update::Info>) }

pub struct App {
    e: Arc<Engine>, sh: Arc<Shared>,
    view: View, page: Page, tab: usize, step: Step, /// Кому, якщо пристрій вибрано раніше, ніж файли.
    pre: Vec<DeviceId>, modal: Modal, ready: Option<Payload>, watch: Vec<u64>, progress: bool,
    /// Вікно з'явилося саме лише заради запиту: після відповіді знову сховати.
    popped: bool,
    set: Settings, shown: Option<(Surf, Vec2)>, note: Option<(String, Instant)>, jobs: Arc<Mutex<Vec<Msg>>>,
    search: String, filter: u8, capture: Option<u8>, bad_keys: Vec<String>, log: Vec<Record>, log_at: Option<Instant>, devices: Vec<Device>, devices_at: Option<Instant>,
    upd: (update::State, Option<update::Info>), portable: bool, dragging: bool, dressed: Option<bool>, sought: Option<Instant>, /// Чи пускає нас брандмауер Windows.
    wall: Option<bool>, wall_at: Option<Instant>, paired: Option<Instant>, #[cfg(mobile)] phone: phone::Phone, request_seen: u64, armed: Instant,
    /// Вибір у вікні запиту: від яких файлів відмовились, чи довіряти, що з дублікатами.
    /// Недовірені, яким людина вже погодилась надсилати, поки програма працює.
    met: HashSet<DeviceId>,
    /// Що надіслати, щойно коди збіжаться.
    then: Option<(DeviceId, Vec<DeviceId>, Payload)>,
    /// Відкриті чати. Відбиток щойно перевірено: хвилину не питаємо знову.
    web: Option<khort_core::web::Web>,
    #[cfg(not(mobile))] talks: Vec<Arc<Mutex<chat::Talk>>>, #[cfg(mobile)] talk: Option<chat::Talk>, after: Option<After>, free: Option<Instant>,
    skip: HashSet<u32>, trust: bool, dup: Option<Dup>,
    /// Коли все закінчилось: звідси відлік до самостійного закриття.
    done_at: Option<Instant>,
    graph: Vec<f32>, graph_at: Instant,
    /// Куди ми самі поставили вікно: це не вибір людини.
    #[cfg_attr(not(windows), allow(dead_code))] put: [f32; 2], regrow: bool,
    /// Скільки важить вибране: теку рахуємо у фоні й один раз.
    heavy: Arc<Mutex<(Vec<PathBuf>, Option<u64>)>>,
    #[cfg(any(windows, target_os = "macos"))]
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    tray: Option<tray_icon::TrayIcon>,
    #[cfg(windows)]
    os: Arc<crate::win::Os>,
}
/// Найменша й найбільша ширина малого вікна.
const SLIM: (f32, f32) = (340.0, 620.0);
const TITLE: f32 = 36.0;
const PAD: f32 = 14.0;
/// Кнопки відповіді: на телефоні під палець.
const MB: f32 = if cfg!(mobile) { 48.0 } else { 36.0 };
const BTN: f32 = if cfg!(mobile) { 54.0 } else { 38.0 };

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, e: Arc<Engine>, sh: Arc<Shared>, hidden: bool, #[cfg(windows)] os: Arc<crate::win::Os>) -> Self {
        fonts(&cc.egui_ctx, false);
        // Масштаб міняємо й запам'ятовуємо самі: від нього залежать розміри вікон.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut set = e.settings();
        let fresh = !set.seen.is_empty() && set.seen != VERSION && set.ready;
        if set.seen != VERSION { set.seen = VERSION.into(); e.set(set.clone()); }
        let view = if set.ready { View::Small } else { View::First };
        #[allow(unused_mut)]
        let mut a = Self { view, page: Page::Devices, tab: 0, step: Step::Home, pre: vec![], modal: if fresh { Modal::News } else { if crate::report::crashed().is_some() { Modal::Report(String::new(), true) } else { Modal::None } }, ready: None, watch: vec![], progress: false, popped: false, shown: None, note: None, jobs: Default::default(), search: String::new(), filter: 0, capture: None, bad_keys: vec![], log: vec![], log_at: None, devices: vec![], devices_at: None, upd: (update::State::Idle, None), portable: crate::portable(&crate::data_dir()), dragging: false, dressed: None, put: [0.0; 2], regrow: false, heavy: Default::default(), sought: None, wall: None, wall_at: None, paired: None, #[cfg(mobile)] phone: Default::default(), request_seen: 0, armed: Instant::now(), met: HashSet::new(), web: None, #[cfg(not(mobile))] talks: vec![], #[cfg(mobile)] talk: None, after: None, free: None, then: None, skip: HashSet::new(), trust: false, dup: None, done_at: None, graph: vec![], graph_at: Instant::now(), set, e, sh,
            #[cfg(any(windows, target_os = "macos"))] tray: None, #[cfg(windows)] os };
        #[cfg(target_os = "macos")]
        { a.tray = a.make_tray(); a.sh.nook.store(a.tray.is_some(), SeqCst); }
        a.sh.visible.store(!hidden, SeqCst);
        #[cfg(windows)]
        { a.tray = a.make_tray(); if let Some(t) = &a.tray { a.sh.tray.store(t.window_handle() as isize, SeqCst); } a.bad_keys = crate::win::hotkeys(a.sh.clone(), a.keys()); }
        a
    }
    #[cfg(windows)]
    fn keys(&self) -> [String; 3] { [self.set.key_send.clone(), self.set.key_open.clone(), self.set.key_files.clone()] }
    #[cfg(any(windows, target_os = "macos"))]
    fn make_tray(&self) -> Option<tray_icon::TrayIcon> {
        use tray_icon::{menu::*, *};
        let m = Menu::new();
        for (id, t) in [("full", tr("Відкрити khort")), ("quit", tr("Вийти"))] { let _ = m.append(&MenuItem::with_id(id, t, true, None)); }
        let s = self.sh.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| s.push(if e.id.0 == "quit" { Cmd::Quit } else { Cmd::Full })));
        let s = self.sh.clone();
        TrayIconEvent::set_event_handler(Some(move |e| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { s.push(Cmd::Small) }));
        TrayIconBuilder::new().with_menu(Box::new(m)).with_menu_on_left_click(false).with_tooltip("khort").with_icon(tray_icon::Icon::from_rgba(include_bytes!("../../assets/icon32.rgba").to_vec(), 32, 32).ok()?).build().ok()
    }
    /// Світлий чи темний вигляд: за вибором людини або за системою.
    fn paint(&mut self, ctx: &Context) {
        #[cfg(mobile)]
        let sys = crate::droid::day();
        #[cfg(not(mobile))]
        let sys = ctx.system_theme() == Some(Theme::Light);
        let day = match self.set.theme { 1 => true, 2 => false, _ => sys };
        if self.dressed != Some(day) { self.dressed = Some(day); DAY.store(day, SeqCst); dress(ctx); }
    }
    fn face(&self, id: DeviceId, name: &str) -> Ic { self.devices.iter().find(|d| d.id == id).map_or_else(|| kind(name), pages::kind_of) }
    fn say(&mut self, s: impl Into<String>) { self.note = Some((s.into(), Instant::now())); }
    fn job(&self, ctx: &Context, f: impl FnOnce() -> Option<Msg> + Send + 'static) {
        let (j, c) = (self.jobs.clone(), ctx.clone());
        std::thread::spawn(move || if let Some(m) = f() { j.lock().unwrap().push(m); c.request_repaint(); });
    }
    fn check_update(&mut self, ctx: Context) {
        self.upd.0 = update::State::Checking;
        self.job(&ctx, || Some(match update::check() { Ok(Some(i)) => Msg::Update(update::State::Ready, Some(i)), Ok(None) => Msg::Update(update::State::Latest, None), Err(e) => Msg::Update(update::State::Failed(e), None) }));
    }
    /// Перевірка зв'язку з пристроєм: мережа, обидва напрямки, швидкість.
    fn look_into(&mut self, ctx: &Context, id: DeviceId) {
        let Some(d) = self.devices.iter().find(|d| d.id == id) else { return };
        self.modal = Modal::Check(id, d.name.clone(), None);
        let (e, blocked, name) = (self.e.clone(), self.wall == Some(false), d.name.clone());
        self.job(ctx, move || {
            let net = khort_core::online();
            let hear = e.trouble.lock().unwrap().is_none();
            let c = if net { e.check(id) } else { Default::default() };
            let fast = if c.out { e.speed_test(id).ok() } else { None };
            let mut s = Seen { wall: blocked || c.back == Some(false), ..Default::default() };
            s.rows.push((Some(net), if net { tr("Мережа є").into() } else { tr("Немає мережі").into() }));
            s.rows.push((Some(hear), if hear { tr("khort готовий приймати").into() } else { tr("khort не може приймати").into() }));
            s.rows.push(if c.out { (Some(true), tf("До нього доходить, {} мс", &[&c.ms])) } else if c.seen { (Some(false), tr("До нього не доходить").into()) } else { (Some(false), tr("Його не видно").into()) });
            s.rows.push(match c.back { Some(true) => (Some(true), tr("Від нього доходить").into()), Some(false) => (Some(false), tr("Від нього не доходить сюди").into()), None => (None, tr("Чи доходить від нього, невідомо").into()) });
            if let Some(v) = fast { s.rows.push((Some(true), tf("Швидкість {}/с, {}", &[&size(v), &channel(c.via)]))); }
            s.tip = if !net { tr("Увімкніть Wi-Fi або під'єднайте кабель.").into() }
                else if !hear { e.trouble.lock().unwrap().as_deref().map(lang::msg).unwrap_or_default() }
                else if c.back == Some(false) { if cfg!(mobile) { tr("Роутер не пускає пристрої одне до одного. Перевірте, що це не гостьова мережа.").into() } else { tr("Брандмауер цього ПК не пускає інших.").into() } }
                else if c.out { tr("Усе працює.").into() }
                else if c.seen { tf("«{}» не відповідає. Якщо це ПК, відкрийте на ньому khort і натисніть «Дозволити». Якщо обидва в одному Wi-Fi, перевірте, що він не гостьовий.", &[&name]) }
                else { tf("Відкрийте khort на «{}». Обидва мають бути в одній мережі, і VPN краще вимкнути.", &[&name]) };
            Some(Msg::Seen(id, s))
        });
    }
    fn save(&mut self) {
        let old = self.e.settings();
        if old == self.set { return; }
        self.e.set(self.set.clone());
        #[cfg(desk)]
        if old.autostart != self.set.autostart { crate::nix::autostart(self.set.autostart); }
        #[cfg(windows)]
        {
            use crate::win;
            if old.autostart != self.set.autostart { win::autostart(self.set.autostart); }
            if old.bt != self.set.bt { self.os.bluetooth_on(self.set.bt); }
            if (&old.key_send, &old.key_open, &old.key_files) != (&self.set.key_send, &self.set.key_open, &self.set.key_files) { self.bad_keys = win::hotkeys(self.sh.clone(), self.keys()); }
        }
    }
    fn pick(&self, ctx: &Context, dir: bool, to: Vec<DeviceId>) {
        self.job(ctx, move || { let d = rfd::FileDialog::new(); Some(Msg::Picked(if dir { d.pick_folders() } else { d.pick_files() }?, to)) });
    }
    /// Готове до надсилання, лишилось вибрати кому. Єдиний увімкнений довірений уже вибраний: досить натиснути кнопку.
    fn ask_whom(&mut self, p: Payload) {
        self.ready = Some(p);
        self.step = Step::Home;
        if self.pre.is_empty() { let v: Vec<_> = self.devices.iter().filter(|d| d.online() && d.trusted).map(|d| d.id).collect(); if v.len() == 1 { self.pre = v; } }
    }
    fn send(&mut self, to: &[DeviceId], p: Payload) {
        if to.is_empty() { return self.ask_whom(p); }
        // Назву й адресу може вигадати будь-хто, тож новому пристрою нічого не шлемо без згоди.
        if let Some(d) = self.devices.iter().find(|d| to.contains(&d.id) && !d.trusted && !self.met.contains(&d.id)) { self.modal = Modal::Stranger(to.to_vec(), p, d.id, d.name.clone()); self.ready = None; return; }
        // Через VPN дані йдуть інтернетом: великі файли на лімітному з'єднанні спершу питають.
        if let (true, Payload::Files(v)) = (self.set.metered && self.devices.iter().any(|d| to.contains(&d.id) && d.via == Some(Channel::Vpn)), &p) {
            // Теку рахуємо, лише коли з'єднання справді лімітне.
            let z = if self.e.metered() { weigh(v) } else { 0 };
            if z > 50_000_000 { self.ready = None; self.modal = Modal::Metered(to.to_vec(), p, z); return; }
        }
        self.send_now(to, p);
    }
    fn send_now(&mut self, to: &[DeviceId], p: Payload) {
        self.ready = None;
        let ids = self.e.send(to, p);
        self.follow(ids);
    }
    fn follow(&mut self, ids: Vec<u64>) {
        let q: Vec<_> = self.e.queued().into_iter().filter(|q| ids.contains(&q.0)).collect();
        if !q.is_empty() { self.say(tf("{} не в мережі. Надішлю, щойно з'явиться", &[&q[0].1])); }
        self.watch.extend(ids);
        let going = self.e.transfers().iter().any(|t| self.watch.contains(&t.uid));
        if going && !self.set.show_progress && self.view != View::Full { self.say(tr("Надсилаю")); }
        // У великому вікні хід видно в рядку пристрою.
        self.progress = going && (self.set.show_progress || cfg!(mobile)) && self.view != View::Full;
        self.graph.clear();
    }
    fn hide(&mut self, ctx: &Context) {
        self.popped = false;
        self.sh.visible.store(false, SeqCst);
        #[cfg(windows)]
        crate::win::hide();
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }
    fn close(&mut self, ctx: &Context) {
        if !self.set.ready { return self.quit(ctx); }
        self.modal = Modal::None;
        self.hide(ctx);
        self.view = View::Small;
        self.progress = false;
        #[cfg(not(windows))]
        if !self.sh.nook.load(SeqCst) { self.quit(ctx); }
    }
    fn quit(&mut self, ctx: &Context) { self.sh.quit.store(true, SeqCst); ctx.send_viewport_cmd(ViewportCommand::Close); }
    /// Кінець передачі: повне вікно лишається, маленьке ховається до годинника.
    fn finish(&mut self, ctx: &Context) {
        self.progress = false;
        self.watch.clear();
        self.done_at = None;
        if self.view != View::Full && self.sh.nook.load(SeqCst) { self.close(ctx); }
    }

    fn commands(&mut self, ctx: &Context) {
        for m in self.sh.take() {
            if !matches!(m, Cmd::Quit) { ctx.send_viewport_cmd(ViewportCommand::Visible(true)); ctx.send_viewport_cmd(ViewportCommand::Focus); }
            match m {
                Cmd::Small => { self.popped = false; if self.set.ready { if self.view == View::Full && self.shown.is_some() { self.view = View::Small; } self.progress = self.e.busy() && self.progress; } }
                Cmd::Full => { self.popped = false; if self.set.ready { self.view = View::Full; } }
                Cmd::Ready(p, to) => { self.popped = false; if self.set.ready { self.progress = false; self.view = View::Small; } self.devices = self.e.devices(); match to.filter(|_| self.set.ready) { Some(t) => self.send(&[t], p), None => self.ask_whom(p) } }
                Cmd::Chat(id) => { self.devices = self.e.devices(); self.want(After::Chat(id)); }
                Cmd::Request => if self.view != View::Full && !self.sh.was.load(SeqCst) { self.popped = true; },
                Cmd::SendClip | Cmd::SendSel => self.sh.push(m),
                Cmd::Quit => self.quit(ctx),
            }
        }
        let jobs = std::mem::take(&mut *self.jobs.lock().unwrap());
        for m in jobs { match m {
            Msg::Picked(v, to) => { self.step = Step::Home; self.pre.clear(); self.send(&to, Payload::Files(v)); }
            Msg::Dest(d) => { self.set.dest = d; self.save(); }
            Msg::Once(uid, d) => self.accept(uid, Some(d)),
            Msg::Ip(Ok(_)) => { self.modal = Modal::None; self.step = Step::Home; self.devices = self.e.devices(); self.devices_at = None; self.say(tr("Пристрій додано")); }
            Msg::Link(id, sure) => {
                self.note = None;
                self.modal = Modal::None;
                self.devices = self.e.devices();
                self.devices_at = None;
                self.step = Step::Home;
                // Вибране раніше йде одразу. Без довіри спершу звіряють код.
                if self.ready.is_some() { self.begin(&[id]); } else if !sure { self.meet_with(id); }
            }
            Msg::Ip(Err(e)) => if let Modal::Ip { busy, err, .. } = &mut self.modal { *busy = false; *err = lang::msg(&e); },
            Msg::Note(s) => self.say(s),
            Msg::Free(ok) => self.freed(ok),
            Msg::Seen(id, s) => if let Modal::Check(i, _, x) = &mut self.modal { if *i == id { *x = Some(s); } },
            Msg::AutoDir(d) => { if d == self.set.dest || self.set.dest.parent() == Some(&d) && self.set.per_device { self.say(tr("Це папка отримання: файли пішли б колом")); } else { self.set.auto_dir = d; self.save(); } }
            Msg::Spot(a) => if let Modal::Spot(s) = &mut self.modal { *s = Some(a.ok_or(())); },
            Msg::Update(s, i) => { self.upd.0 = s; if i.is_some() { self.upd.1 = i; } }
        } }
    }
    /// Чат і новий пристрій: якщо так налаштовано, спершу відбиток або PIN.
    fn want(&mut self, a: After) {
        if a != After::Lock && (!self.set.lock || self.free.is_some_and(|t| t.elapsed() < Duration::from_secs(60))) { return self.go(a); }
        if self.after.replace(a).is_some() { return; }
        #[cfg(target_os = "android")]
        crate::droid::unlock(tr("Підтвердьте, що це ви"));
        #[cfg(not(target_os = "android"))]
        self.job(&self.sh.ctx.lock().unwrap().clone().unwrap_or_default(), || Some(Msg::Free(crate::its_me(tr("Підтвердьте, що це ви")))));
    }
    /// None: на цьому пристрої немає ні відбитка, ні PIN.
    fn freed(&mut self, ok: Option<bool>) {
        let Some(a) = self.after.take() else { return };
        match ok {
            Some(true) => { self.free = Some(Instant::now()); self.go(a); }
            Some(false) => {}
            None => self.say(tr("Спершу ввімкніть PIN або відбиток у налаштуваннях системи")),
        }
    }
    fn go(&mut self, a: After) {
        match a {
            After::Get => self.receive(),
            After::Add => self.find(),
            After::Lock => { self.set.lock = !self.set.lock; self.save(); }
            #[cfg(mobile)]
            After::Chat(id) => { self.talk = Some(chat::Talk::new(self.e.clone(), id)); self.step = Step::Chat; }
            #[cfg(not(mobile))]
            After::Chat(id) => {
                if let Some(t) = self.talks.iter().find(|t| { let t = t.lock().unwrap(); t.id == id && t.open }) {
                    let v = t.lock().unwrap().view();
                    if let Some(c) = &*self.sh.ctx.lock().unwrap() { c.send_viewport_cmd_to(v, ViewportCommand::Minimized(false)); c.send_viewport_cmd_to(v, ViewportCommand::Focus); }
                } else { self.talks.push(Arc::new(Mutex::new(chat::Talk::new(self.e.clone(), id)))); }
            }
        }
    }
    fn accept(&mut self, uid: u64, dest: Option<PathBuf>) {
        let text = self.e.with_request(|r| r.text.is_some()).unwrap_or(false);
        let more = self.e.waiting() > 1;
        let trust = self.trust;
        self.e.answer(uid, Reply::Yes { trust, dest, dup: self.dup, skip: std::mem::take(&mut self.skip) });
        if trust { self.devices_at = None; }
        if text { self.say(tr("Текст уже в буфері обміну")); if self.popped && !more { self.popped = false; self.request_seen = 0; } }
        else if self.view != View::Full && (self.set.show_progress || cfg!(mobile)) { self.progress = true; self.watch.clear(); self.graph.clear(); self.armed = Instant::now(); }
    }
}
impl App {
    /// Розмір вибраного. None: ще рахується.
    fn weight(&self, ctx: &Context, v: &[PathBuf]) -> Option<u64> {
        let mut g = self.heavy.lock().unwrap();
        if g.0 == v { return g.1; }
        *g = (v.to_vec(), None);
        // Окремі файли видно одразу, а тека може мати тисячі.
        if !v.iter().any(|p| p.is_dir()) { g.1 = Some(weigh(v)); return g.1; }
        let (h, v, c) = (self.heavy.clone(), v.to_vec(), ctx.clone());
        std::thread::spawn(move || { let n = weigh(&v); let mut g = h.lock().unwrap(); if g.0 == v { g.1 = Some(n); } drop(g); c.request_repaint(); });
        None
    }
}
fn weigh(v: &[PathBuf]) -> u64 { v.iter().map(|p| match p.symlink_metadata() { Ok(m) if m.is_dir() => std::fs::read_dir(p).map(|d| weigh(&d.flatten().map(|e| e.path()).collect::<Vec<_>>())).unwrap_or(0), Ok(m) => m.len(), _ => 0 }).sum() }

/// Для пошуку зайвого навантаження: `KHORT_TRACE=файл` раз на секунду пише, скільки було кадрів і хто їх просив.
#[cfg(any(windows, desk))]
fn trace(ctx: &Context, more: &str) {
    use std::{collections::BTreeMap, io::Write, sync::{LazyLock, Mutex}};
    static F: LazyLock<Option<std::path::PathBuf>> = LazyLock::new(|| std::env::var_os("KHORT_TRACE").map(Into::into));
    let Some(f) = &*F else { return }; type Seen = (Option<Instant>, u32, BTreeMap<String, u32>, f64); static S: Mutex<Seen> = Mutex::new((None, 0, BTreeMap::new(), 0.0));
    let mut g = S.lock().unwrap(); g.1 += 1; for c in ctx.repaint_causes() { *g.2.entry(format!("{}:{} {}", c.file.rsplit(['/', '\\']).next().unwrap_or(""), c.line, c.reason)).or_default() += 1; } let e = ctx.input(|i| i.raw.events.iter().map(|e| format!("event {}", format!("{e:?}").split(['(', ' ', '{']).next().unwrap_or(""))).collect::<Vec<_>>()); for e in e { *g.2.entry(e).or_default() += 1; }
    if g.0.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) { let (n, c) = (g.1, std::mem::take(&mut g.2)); g.1 = 0; g.0 = Some(Instant::now()); let (t, z, r, o) = ctx.input(|i| (i.time, i.pixels_per_point, i.viewport_rect().size(), i.viewport().outer_rect.map(|r| r.min))); if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(f) { let _ = writeln!(f, "{t:.1} s: frames {n}, scale {z}, window {r:?}, at {o:?}, wanted {more}; {c:?}"); } }
}
impl eframe::App for App {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] { BG().to_normalized_gamma_f32() }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        #[cfg(any(windows, desk))]
        trace(ctx, &format!("{:?}", self.shown.map(|x| x.1)));
        if RARE.load(SeqCst) == 1 { RARE.store(2, SeqCst); fonts(ctx, true); }
        // Alt+F4 чи «Закрити» з панелі задач ховає в трей, як і хрестик.
        if ctx.input(|i| i.viewport().close_requested()) && !self.sh.quit.load(SeqCst) && self.set.ready && self.sh.nook.load(SeqCst) { ctx.send_viewport_cmd(ViewportCommand::CancelClose); self.close(ctx); }
        self.paint(ctx);
        self.commands(ctx);
        if matches!(self.upd.0, update::State::Idle | update::State::Latest) { if let Some(i) = self.sh.found.lock().unwrap().take() { self.upd = (update::State::Ready, Some(i)); } }
        if self.devices_at.is_none_or(|t| t.elapsed() > Duration::from_millis(700)) { self.devices = self.e.devices(); self.devices_at = Some(Instant::now()); }
        if self.log_at.is_none_or(|t| t.elapsed() > Duration::from_millis(700)) { self.log = self.e.history(); self.log_at = Some(Instant::now()); }
        #[cfg(windows)]
        if !matches!(self.modal, Modal::Text(..) | Modal::Ip { .. } | Modal::Edit(..)) && !ctx.wants_keyboard_input() && self.view != View::First && crate::win::ctrl_v() { self.copied(); }
        let live = self.e.transfers();
        // Прийняте щойно додається до того, що показує вікно ходу передачі.
        if self.progress { for t in &live { if !t.out && t.live() && !self.watch.contains(&t.uid) { self.watch.push(t.uid); } } }
        self.watch.retain(|u| live.iter().any(|t| t.uid == *u));
        if self.progress && self.watch.is_empty() && self.armed.elapsed() > Duration::from_secs(8) { self.progress = false; }
        if self.progress && self.graph_at.elapsed() > Duration::from_millis(500) {
            self.graph_at = Instant::now();
            self.graph.push(live.iter().filter(|t| self.watch.contains(&t.uid) && t.live()).map(|t| t.speed).sum::<f64>() as f32);
            if self.graph.len() > 240 { self.graph = self.graph.chunks(2).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect(); }
        }
        // Код діє, поки нас видно всім. Час вийшов: екран закривається, щоб не показувати недійсне.
        if (self.step == Step::Get || self.step == Step::Add && !self.set.safe) && self.e.open_left() == 0 { self.step = Step::Home; }
        self.browser_tick();
        // Вибране, що зникло зі списку, більше не вибране.
        if !self.pre.is_empty() { let d = &self.devices; self.pre.retain(|i| d.iter().any(|d| d.id == *i)); }
        // Компанія ввімкнула захищений режим: вікно має це показати.
        if self.e.forced.load(SeqCst) { self.set.safe = true; }
        #[cfg(not(mobile))]
        { self.talks.retain(|t| t.lock().unwrap().open); for t in &self.talks { chat::window(ctx, t); } }
        let request = self.e.with_request(|r| r.uid);
        let mut meeting = self.e.meeting();
        // Познайомились: вікно закривається саме.
        if meeting.as_ref().is_some_and(|m| m.state == Pair::Done) { if matches!(self.step, Step::Get | Step::Add) { self.step = Step::Home; } if self.paired.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(1800) { self.e.meeting_answer(false); self.devices_at = None; meeting = None; } } else { self.paired = None; }
        // Коди збіглись: надсилаємо те, заради чого знайомились. Не збіглись: не надсилаємо нічого.
        if let Some((id, _, _)) = &self.then {
            let ok = self.e.known(*id).is_some_and(|k| k.trusted);
            if ok || meeting.as_ref().is_none_or(|m| matches!(m.state, Pair::Failed(_))) {
                let (_, to, p) = self.then.take().unwrap();
                if ok { self.e.meeting_answer(false); self.devices = self.e.devices(); self.send(&to, p); } else { self.say(tr("Нічого не надіслано")); }
            }
        }
        if let Some(u) = request { if u != self.request_seen { self.request_seen = u; self.armed = Instant::now(); self.skip.clear(); self.trust = false; self.dup = None; } }
        if request.is_none() && meeting.is_none() && !self.progress && self.popped { self.hide(ctx); }
        #[cfg(mobile)]
        if true { return self.phone(ctx, request.is_some(), meeting.is_some()); }
        let surf = if self.view == View::Full || self.view == View::First { Surf::View(self.view) } else if meeting.is_some() { Surf::Meeting } else if request.is_some() { Surf::Request } else if self.progress { Surf::Progress } else { Surf::View(self.view) };
        self.fit(ctx, surf);
        self.keys_pc(ctx, meeting.is_some() || request.is_some() || self.progress);
        self.drops(ctx);
        #[cfg(not(mobile))]
        if ctx.input(|i| i.viewport().focused.unwrap_or(false)) && eframe::PASTE.swap(false, SeqCst) && self.view != View::First && matches!(self.modal, Modal::None) && request.is_none() && ctx.memory(|m| m.focused().is_none()) {
            // Ctrl+V у вікні: знімок екрана, а кому, питаємо звичайним чином.
            if let Some(s) = crate::screen::take(&self.e.shots()) { let to = std::mem::take(&mut self.pre); self.send(&to, Payload::Files(vec![s.path])); }
        }
        CentralPanel::default().frame(Frame::NONE.fill(BG())).show(ctx, |ui| {
            let all = ui.max_rect();
            let framed = |a: &mut Self, ui: &mut Ui, t: &str| { let mut k = Cut(all); let b = k.top(TITLE); a.bar(ui, b, t, false); k.0 };
            match surf {
                Surf::View(View::Small) => {
                    let mut k = Cut(all);
                    let b = k.top(TITLE);
                    self.bar(ui, b, "khort", false);
                    let q = Rect::from_min_size(pos2(b.right() - 106.0, b.top() + 2.0), vec2(34.0, 32.0));
                    if icon_button(ui, q, Ic::Big, tr("Велике вікно"), DIM()) { self.view = View::Full; self.page = Page::Devices; }
                    self.narrow(ui, Rect::from_min_max(k.0.min + vec2(PAD, 0.0), k.0.max - vec2(PAD, PAD)), 15.5);
                }
                Surf::View(View::Full) => self.full(ui, all),
                Surf::View(View::First) => self.first(ui, all),
                Surf::Request => { let n = self.e.waiting(); let t = if n > 1 { tf("Запит, у черзі ще {}", &[&(n - 1)]) } else { tr("Запит на отримання").into() }; let r = framed(self, ui, &t); self.request(ui, r); }
                Surf::Meeting => { let r = framed(self, ui, tr("Новий пристрій")); self.meeting(ui, r); }
                Surf::Progress => { let r = framed(self, ui, if self.done_at.is_some() { tr("Готово") } else { tr("Передача") }); self.transfer(ui, r); }
            }
            if self.view != View::Small {
                if meeting.is_some() { let z = self.size_of(Surf::Meeting) - vec2(0.0, TITLE); self.over(ui, all, z, |a, ui, r| a.meeting(ui, r)); }
                else if request.is_some() { let z = self.size_of(Surf::Request) - vec2(0.0, TITLE); self.over(ui, all, z, |a, ui, r| a.request(ui, r)); }
                else if self.progress { let z = self.size_of(Surf::Progress) - vec2(0.0, TITLE); self.over(ui, all, z, |a, ui, r| a.transfer(ui, r)); }
            }
            self.modals(ui, all);
            self.snack(ui, all);
            if self.dragging { ui.painter().rect_stroke(all.shrink(2.0), 7.0, Stroke::new(3.0_f32, BLUE()), StrokeKind::Inside); }
            if !cfg!(windows) { ui.painter().rect_stroke(all, 0.0, Stroke::new(1.0_f32, LINE()), StrokeKind::Inside); }
            #[cfg(not(mobile))]
            if let Surf::View(v @ (View::Full | View::Small)) = surf {
                let name = if v == View::Full { "full" } else { "small" };
                edges(ui, all);
                let (t, r, max, min) = ctx.input(|i| (i.time, i.viewport_rect().size(), i.viewport().maximized.unwrap_or(false), i.viewport().minimized.unwrap_or(false)));
                // Мале вікно на низькому екрані зменшуємо самі: цього не запам'ятовуємо.
                let usual = self.shown.map_or(r, |s| s.1);
                if !max && !min {
                    if crate::sizes::see(name, usual.into(), r.into(), t) { self.shown = Some((surf, r)); }
                    #[cfg(windows)]
                    if let Some(p) = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min * ctx.pixels_per_point()) { crate::sizes::see_place(name, self.put, p.into(), t); }
                }
                if v == View::Full && !min { crate::sizes::see_full("full", max, t); }
            }
        });
        // Сховане вікно не малюємо; відкрите оновлюємо раз на секунду, під час передачі частіше.
        if self.sh.visible.load(SeqCst) { ctx.request_repaint_after(Duration::from_millis(if self.e.busy() || self.done_at.is_some() || meeting.is_some() { 200 } else { 1000 })); }
    }
}

impl App {
    /// Скільки місця треба екрану: вікно рівно таке, як вміст.
    fn size_of(&self, s: Surf) -> Vec2 {
        // Розмір, який людина вибрала сама.
        #[cfg(not(mobile))]
        match s { Surf::View(View::Full) => if let Some(v) = crate::sizes::get("full") { return vec2(v[0].max(520.0), v[1].max(400.0)); }, Surf::View(View::Small) => if let Some(v) = crate::sizes::get("small") { return vec2(v[0].clamp(SLIM.0, SLIM.1), v[1].max(480.0)); }, _ => {} }
        match s {
            Surf::View(View::First) => vec2(480.0, 500.0),
            Surf::View(View::Full) => vec2(960.0, 640.0),
            Surf::View(View::Small) => vec2(380.0, 600.0),
            Surf::Meeting => vec2(380.0, TITLE + 302.0),
            Surf::Request => {
                let z = self.e.with_request(|r| (r.text.is_some(), r.files.len(), r.localsend, r.trusted, r.exists)).unwrap_or_default();
                let body = if z.0 { 120.0 } else { 34.0 + z.1.clamp(1, 6) as f32 * 30.0 };
                vec2(380.0, TITLE + 48.0 + 10.0 + if z.2 { 52.0 } else if z.3 { 28.0 } else { 74.0 } + body + 10.0 + if z.4 { 42.0 } else { 0.0 } + if z.2 { 0.0 } else { 56.0 } + 38.0 + PAD * 2.0)
            }
            Surf::Progress => {
                let n = self.watch.len().clamp(1, 4) as f32;
                if self.done_at.is_some() && n == 1.0 { vec2(380.0, TITLE + 48.0 + 12.0 + 38.0 + 36.0 + PAD * 2.0) } else { vec2(380.0, TITLE + 50.0 + 54.0 + 10.0 + 64.0 + 10.0 + n * 64.0 + 10.0 + 38.0 + if self.done_at.is_some() { 36.0 } else { 0.0 } + PAD * 2.0) }
            }
        }
    }
    /// Розмір і місце вікна для кожного екрана. Ніколи не більше за вільну частину екрана.
    fn fit(&mut self, ctx: &Context, s: Surf) {
        self.scale(ctx);
        let mut z = self.size_of(s);
        let name = match s { Surf::View(View::Full) => "full", Surf::View(View::First) => "", _ => "small" };
        #[cfg(windows)]
        let k = ctx.pixels_per_point();
        // Де вікно лежало минулого разу. Монітор від'єднали: як уперше.
        #[cfg(windows)]
        let kept = crate::sizes::place(name).and_then(|p| Some((p, crate::win::area_at(p[0] as i32, p[1] as i32, (z.x * k) as i32)?)));
        #[cfg(windows)]
        let area = kept.map(|x| x.1).or_else(crate::win::work_area).map(|w| w.map(|v| v as f32 / k));
        #[cfg(not(windows))]
        let area = std::env::var("KHORT_AREA").ok().and_then(|v| { let (a, b) = v.split_once('x')?; Some([0.0, 0.0, a.parse().ok()?, b.parse().ok()?]) });
        if let Some([l, t, r, b]) = area { z = z.min(vec2(r - l - 24.0, b - t - 24.0)); }
        let new = self.shown.is_none_or(|x| x.0 != s);
        if new { crate::sizes::anew(name); }
        if !new && (s == Surf::View(View::Full) || self.shown.is_some_and(|x| (x.1 - z).length() < 1.0)) { return; }
        self.shown = Some((s, z));
        let big = s == Surf::View(View::Full);
        if new { ctx.send_viewport_cmd(ViewportCommand::Maximized(false)); }
        let small = s == Surf::View(View::Small);
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(if big { vec2(520.0, 400.0) } else if small { vec2(SLIM.0, z.y.min(480.0)) } else { z }));
        ctx.send_viewport_cmd(ViewportCommand::MaxInnerSize(if big { Vec2::splat(10_000.0) } else if small { vec2(SLIM.1, 10_000.0) } else { z }));
        ctx.send_viewport_cmd(ViewportCommand::Resizable(big || small));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(z));
        #[cfg(windows)]
        if let Some([l, t, r, b]) = area {
            // Мале вікно, запит і передача: біля годинника. Решта: посередині.
            let mut p = if matches!(s, Surf::View(View::Full | View::First)) { pos2((l + r - z.x) / 2.0, (t + b - z.y) / 2.0) } else { pos2(r - z.x - 12.0, b - z.y - 12.0) };
            if let Some(([x, y], _)) = kept {
                p = pos2(x, y) / k;
                // Запит і передача стають нижнім краєм туди, де в людини мале вікно.
                if !big && !small { let was = self.size_of(Surf::View(View::Small)); p += was - z; }
            }
            let p = pos2(p.x.min(r - z.x).max(l), p.y.min(b - z.y).max(t));
            self.put = [p.x * k, p.y * k];
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(p));
        }
        if new && big && crate::sizes::full("full") { ctx.send_viewport_cmd(ViewportCommand::Maximized(true)); }
    }
    /// Масштаб: вибраний людиною, але не більший, ніж уміщується на екрані.
    fn scale(&mut self, ctx: &Context) {
        let own = self.set.zoom.clamp(70, 200) as f32 / 100.0;
        #[cfg(windows)]
        let tall = crate::win::work_area().map(|w| (w[3] - w[1]) as f32 / ctx.native_pixels_per_point().unwrap_or(1.0));
        #[cfg(not(windows))]
        let tall = std::env::var("KHORT_AREA").ok().and_then(|v| v.split_once('x')?.1.parse::<f32>().ok());
        let z = tall.map_or(own, |t| own.min((t / 504.0).max(0.7)));
        if (ctx.zoom_factor() - z).abs() < 0.001 {
            // Велике вікно після зміни масштабу: найменший розмір у точках той самий, а в пікселях інший.
            if std::mem::take(&mut self.regrow) && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
                let (min, now) = (vec2(520.0, 400.0), ctx.input(|i| i.viewport_rect().size()));
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(min));
                if now.x < min.x || now.y < min.y { ctx.send_viewport_cmd(ViewportCommand::InnerSize(now.max(min))); }
            }
            return;
        }
        ctx.set_zoom_factor(z);
        // Мале вікно й запити ростуть разом із літерами; велике лишається таким, як було.
        if self.shown.is_some_and(|x| x.0 != Surf::View(View::Full)) { self.shown = None; } else { self.regrow = true; ctx.request_repaint(); }
    }
    /// Клавіші, спільні для всіх сторінок. Коли людина пише, не заважаємо.
    fn keys_pc(&mut self, ctx: &Context, busy: bool) {
        let by = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        let z = if by(Key::Plus) || by(Key::Equals) { 10 } else if by(Key::Minus) { -10 } else if by(Key::Num0) { 100 - self.set.zoom as i32 } else { 0 };
        if z != 0 { self.set.zoom = (self.set.zoom as i32 + z).clamp(70, 200) as u16; self.save(); self.say(tf("Масштаб {}%", &[&self.set.zoom])); }
        if busy || self.view == View::First || !matches!(self.modal, Modal::None) { return; }
        for (k, p) in [(Key::Num1, Page::Devices), (Key::Num2, Page::History), (Key::Num3, Page::Settings)] { if by(k) { self.view = View::Full; self.page = p; self.capture = None; } }
        if self.view == View::Full && by(Key::F) { self.page = Page::History; ctx.memory_mut(|m| m.request_focus(Id::new("find"))); }
        if ctx.memory(|m| m.focused().is_some()) || self.capture.is_some() || Popup::is_any_open(ctx) || !ctx.input(|i| i.key_pressed(Key::Escape)) { return; }
        // Esc: на крок назад. З першого екрана малого вікна ховає його до годинника.
        if self.view == View::Full && self.page != Page::Devices { self.page = Page::Devices; } else if !self.back() && self.view == View::Small && self.sh.nook.load(SeqCst) { self.close(ctx); }
    }
    /// Де зараз курсор. Під час перетягування питаємо саму Windows.
    fn cursor(&self, ctx: &Context) -> Option<Pos2> {
        #[cfg(windows)]
        if self.dragging { return crate::win::cursor().map(|(x, y)| pos2(x, y) / ctx.pixels_per_point()); }
        ctx.input(|i| i.pointer.latest_pos())
    }
    fn drops(&mut self, ctx: &Context) {
        let (over, got) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>()));
        self.dragging = (over || !got.is_empty()) && self.view != View::First;
        if self.dragging { ctx.request_repaint_after(Duration::from_millis(40)); }
        // Рядки малюються щокадру наново: на іншій сторінці їх немає.
        let rows = ctx.data_mut(|d| d.remove_temp::<Vec<(Rect, Vec<DeviceId>)>>(Id::new("rows"))).unwrap_or_default();
        if got.is_empty() || self.view == View::First { return; }
        let free = matches!(self.modal, Modal::None) && !(self.view == View::Full && (self.progress || self.e.waiting() > 0 || self.e.meeting().is_some()));
        let row = self.cursor(ctx).filter(|_| free).and_then(|p| rows.into_iter().find(|(r, _)| r.contains(p)));
        // Повз рядок нічого саме не йде: у повному вікні не видно, кого вибрано в малому.
        match row { Some((_, ids)) => self.send(&ids, Payload::Files(got)), None if self.view == View::Full => { self.page = Page::Devices; let to = std::mem::take(&mut self.pre); self.send(&to, Payload::Files(got)) } None => { let to = std::mem::take(&mut self.pre); self.send(&to, Payload::Files(got)) } }
    }
    fn bar(&mut self, ui: &mut Ui, r: Rect, t: &str, big: bool) {
        let q = ui.interact(r, ui.id().with("bar"), Sense::click_and_drag());
        if q.drag_started() { ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag); }
        let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        if big && q.double_clicked() { ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!max)); }
        let mut k = Cut(r.shrink2(vec2(4.0, 2.0)));
        k.left(PAD - 4.0);
        logo(ui.painter(), Rect::from_center_size(k.left(18.0).center(), Vec2::splat(18.0)));
        k.left(9.0);
        if icon_button(ui, k.right(34.0), Ic::Close, tr("Закрити"), DIM()) {
            match self.shown.map(|s| s.0) {
                Some(Surf::Request) => { if let Some(u) = self.e.with_request(|r| r.uid) { self.e.answer(u, Reply::No); } }
                Some(Surf::Meeting) => self.e.meeting_answer(false),
                Some(Surf::Progress) if self.done_at.is_some() => self.finish(ui.ctx()),
                Some(Surf::Progress) if !self.popped => self.progress = false,
                _ => self.close(ui.ctx()),
            }
        }
        if big && icon_button(ui, k.right(34.0), if max { Ic::Unmax } else { Ic::Max }, if max { tr("Відновити розмір") } else { tr("Розгорнути") }, DIM()) { ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!max)); }
        if icon_button(ui, k.right(34.0), Ic::Min, tr("Згорнути"), DIM()) { ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)); }
        // Окремо від кнопок самого вікна: мале вікно й «Шукати ще раз». Те саме робить F5.
        if big { k.right(10.0); if icon_button(ui, k.right(34.0), Ic::Tiny, tr("Мале вікно"), DIM()) { self.view = View::Small; } }
        let page = big && self.page == Page::Devices && matches!(self.modal, Modal::None);
        if (page && icon_button(ui, k.right(34.0), Ic::Sync, tr("Шукати ще раз"), DIM())) || (matches!(self.view, View::Full | View::Small) && ui.input(|i| i.key_pressed(Key::F5))) { self.e.refresh(); self.devices_at = None; }
        line(ui, k.0, t, font(13.0), DIM(), Align::Min);
    }
    fn over(&mut self, ui: &mut Ui, all: Rect, z: Vec2, f: impl FnOnce(&mut Self, &mut Ui, Rect)) -> Rect {
        let z = z + vec2(0.0, if cfg!(mobile) { 30.0 } else { 0.0 });
        let r = Rect::from_center_size(all.center(), z.min(all.size() - vec2(20.0, 20.0)));
        Area::new(Id::new("over")).order(Order::Foreground).fixed_pos(all.min).show(ui.ctx(), |ui| {
            ui.interact(all, ui.id().with("shade"), Sense::click_and_drag());
            ui.painter().rect_filled(all, 0.0, Color32::from_black_alpha(150));
            ui.painter().rect(r, 12.0, BG(), Stroke::new(1.0_f32, RIM()), StrokeKind::Inside);
            f(self, ui, r);
        });
        r
    }
    fn snack(&mut self, ui: &mut Ui, all: Rect) {
        let Some((s, t)) = &self.note else { return };
        if t.elapsed() > Duration::from_secs(4) { self.note = None; return; }
        let s = s.clone();
        Area::new(Id::new("snack")).order(Order::Tooltip).fixed_pos(all.min).interactable(false).show(ui.ctx(), |ui| {
            let g = ui.painter().layout(s, font(13.0), TEXT(), (all.width() - 56.0).min(420.0));
            let r = Rect::from_center_size(pos2(all.center().x, all.bottom() - 24.0 - g.size().y / 2.0), g.size() + vec2(26.0, 18.0));
            ui.painter().rect(r, 8.0, SOFT(), Stroke::new(1.0_f32, EDGE()), StrokeKind::Inside);
            ui.painter().galley(r.min + vec2(13.0, 9.0), g, TEXT());
        });
    }

    /// Рядок «хто мене бачить» і його колір.
    fn seen(&self) -> (String, Color32) {
        if self.e.trouble.lock().unwrap().is_some() { return (tr("Отримання не працює, див. налаштування").into(), WARN()); }
        if self.set.dnd { return (tr("Не турбувати").into(), GOLD()); }
        let o = self.e.open_left();
        if o > 0 && self.e.beacon() { return (tf("Видно всім ще {}", &[&left(o)]), GREEN()); }
        if self.set.safe { return (tr("Вас бачать лише довірені").into(), GREEN()); }
        match self.set.see_lan { 0 => (tr("Видно всім у мережі").into(), GREEN()), 1 => (tr("Видно довіреним").into(), GREEN()), _ => (tr("Не видно нікому").into(), OFF()) }
    }
    fn open_all(&mut self) { let on = self.e.open_left() == 0; self.e.open_for(Duration::from_secs(if on { 600 } else { 0 })); self.say(if on { tr("10 хвилин вас бачать усі поруч") } else { tr("Знову видно за налаштуваннями") }); }
    fn show_paths(&mut self, p: &[PathBuf]) {
        match p.iter().find(|p| p.exists()) {
            #[cfg(windows)]
            Some(p) => crate::win::reveal(p),
            #[cfg(mobile)]
            Some(p) => crate::droid::open(p),
            #[cfg(desk)]
            Some(p) => crate::nix::reveal(p),
            None => if !p.is_empty() { self.say(tr("Файл уже переміщено або видалено")) },
        }
    }

    // ---- 2. повне вікно
    fn full(&mut self, ui: &mut Ui, all: Rect) {
        let mut k = Cut(all);
        let b = k.top(TITLE);
        self.bar(ui, b, "khort", true);
        // Вузьке вікно: у бічній смузі лишаються самі значки.
        let wide = all.width() >= 760.0;
        let mut s = Cut(k.left(if wide { 184.0 } else { 56.0 }));
        s.0 = Rect::from_min_max(s.0.min + vec2(10.0, 4.0), s.0.max - vec2(0.0, 12.0));
        for (p, t, i) in [(Page::Devices, tr("Пристрої"), Ic::Pc), (Page::History, tr("Історія"), Ic::Clock), (Page::Settings, tr("Налаштування"), Ic::Sliders)] {
            let r = s.top(36.0);
            s.top(4.0);
            let q = ui.interact(r, ui.id().with(t), Sense::click());
            let on = self.page == p;
            if on || q.hovered() { ui.painter().rect_filled(r, 8.0, if on { HOVER() } else { RAISED() }); }
            let mut n = Cut(r.shrink2(vec2(if wide { 11.0 } else { 0.0 }, 0.0)));
            let ir = if wide { n.left(18.0) } else { n.0 };
            icon(ui.painter(), Rect::from_center_size(ir.center(), Vec2::splat(18.0)), i, if on { TEXT() } else { DIM() }, 1.6);
            if wide { n.left(10.0); line(ui, n.0, t, if on { bold(13.5) } else { font(13.5) }, if on { TEXT() } else { DIM() }, Align::Min); }
            focus(ui, &q);
            if q.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
            if q.clicked() { self.page = p; self.capture = None; if p == Page::Devices { self.home(); } }
            if p == Page::Settings && matches!(self.upd.0, update::State::Ready) { dot(ui.painter(), pos2(r.right() - 11.0, r.center().y), BLUE()); }
            if !wide { q.on_hover_text(t); }
        }
        let live: Vec<_> = self.e.transfers().into_iter().filter(|t| t.live()).collect();
        let (d, t) = live.iter().fold((0, 0), |a, t| (a.0 + t.done, a.1 + t.total));
        let part = d as f32 / t.max(1) as f32;
        let mut open = false;
        if wide {
            let mut f = Cut(s.0.shrink2(vec2(11.0, 0.0)));
            line(ui, f.bottom(16.0), &tf("khort {}, by gato", &[&VERSION]), font(11.5), DIM(), Align::Min);
            if let Some(a) = khort_core::addresses().iter().map(|a| a.1).min_by_key(|a| khort_core::discovery::channel(&(*a, 1).into())) { line(ui, f.bottom(16.0), &a.to_string(), font(11.5), DIM(), Align::Min); }
            let (s, col) = self.seen();
            line(ui, f.bottom(16.0), &s, font(11.5), DIM(), Align::Min);
            let n = f.bottom(20.0);
            dot(ui.painter(), pos2(n.left() + 4.0, n.center().y), col);
            line(ui, n.with_min_x(n.left() + 13.0), &self.set.name, bold(13.0), TEXT(), Align::Min);
            if !live.is_empty() {
                f.bottom(10.0);
                let r = f.bottom(46.0).expand2(vec2(11.0, 0.0));
                let q = ui.interact(r, ui.id().with("live"), Sense::click());
                ui.painter().rect_filled(r, 10.0, if q.hovered() { SOFT() } else { RAISED() });
                let mut n = Cut(r.shrink2(vec2(11.0, 7.0)));
                let h = n.top(18.0);
                line(ui, h, &tf("Передач: {}", &[&live.len()]), font(12.5), TEXT(), Align::Min);
                line(ui, h, &format!("{:.0}%", part * 100.0), font(12.5), DIM(), Align::Max);
                n.top(5.0);
                meter(ui, n.top(4.0), part, BLUE());
                open = q.clicked();
            }
        } else if !live.is_empty() {
            let r = s.bottom(30.0);
            let q = ui.interact(r, ui.id().with("live"), Sense::click());
            line(ui, r.with_max_y(r.top() + 18.0), &format!("{:.0}%", part * 100.0), font(12.0), TEXT(), Align::Center);
            meter(ui, Rect::from_min_size(r.min + vec2(4.0, 22.0), vec2(r.width() - 8.0, 4.0)), part, BLUE());
            open = q.clicked();
        }
        if open { self.watch = live.iter().map(|t| t.uid).collect(); self.progress = true; }
        let mut r = Rect::from_min_max(k.0.min + vec2(if wide { 20.0 } else { 12.0 }, 2.0), k.0.max - vec2(if wide { 20.0 } else { 12.0 }, 14.0));
        // На дуже широкому екрані рядки не розтягуємо: око губило б, де чия кнопка.
        if r.width() > 1120.0 { r = Rect::from_center_size(r.center(), vec2(1120.0, r.height())); }
        match self.page { Page::Devices => self.page_devices(ui, r), Page::History => self.page_history(ui, r), Page::Settings => self.page_settings(ui, r) }
    }
    fn page_history(&mut self, ui: &mut Ui, r: Rect) {
        let mut k = Cut(r);
        let mut h = Cut(k.top(36.0));
        h.0 = h.0.shrink2(vec2(0.0, 2.0));
        if !self.log.is_empty() { if button_z(ui, h.right(84.0), tr("Очистити"), Look::Ghost, true, 12.5) { self.modal = Modal::Clear; } h.right(6.0); }
        if button_z(ui, h.right(72.0), tr("Журнал"), Look::Plain, true, 12.5) { self.modal = Modal::Log; }
        line(ui, h.0, tr("Історія"), bold(20.0), TEXT(), Align::Min);
        k.top(8.0);
        let mut f = Cut(k.top(36.0));
        let seg = f.right(252.0f32.min(r.width() * 0.6));
        f.right(8.0);
        if let Some(i) = segment(ui, seg, "hist", [0usize, 1, 2][self.filter as usize], &[tr("Усі"), tr("Надіслані"), tr("Отримані")]) { self.filter = i as u8; }
        field_id(ui, f.0, &mut self.search, tr("Назва або пристрій"), Some(Id::new("find")));
        k.top(6.0);
        let find = self.search.to_lowercase();
        let list: Vec<Record> = self.log.iter().filter(|q| (self.filter == 0 || (self.filter == 1) == q.out) && (find.is_empty() || title_of(q).to_lowercase().contains(&find) || q.name.to_lowercase().contains(&find))).cloned().collect();
        let queue = self.e.queued();
        if list.is_empty() && queue.is_empty() { line(ui, k.top(40.0), if self.log.is_empty() { tr("Тут з'являться надіслані й отримані файли") } else { tr("Нічого не знайдено") }, font(13.5), DIM(), Align::Min); return; }
        let wide = r.width() > 540.0;
        let (mut again, mut show, mut copy) = (None, None, None);
        ui.scope_builder(UiBuilder::new().max_rect(k.0.with_max_x(k.0.right() + 10.0)), |ui| ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width() - 10.0;
            // Повертає місце для дії праворуч.
            let base = |ui: &Ui, r: Rect, first: bool, last: bool, out: bool, a: &str, b: &str, s: &str, t: &str| {
                ui.painter().rect_filled(r, CornerRadius { nw: if first { 10 } else { 0 }, ne: if first { 10 } else { 0 }, sw: if last { 10 } else { 0 }, se: if last { 10 } else { 0 } }, PANEL());
                let mut k = Cut(r.shrink2(vec2(12.0, 0.0)));
                if !first { ui.painter().hline(k.0.x_range(), r.top(), Stroke::new(1.0_f32, LINE())); }
                icon(ui.painter(), Rect::from_center_size(k.left(18.0).center(), Vec2::splat(18.0)), if out { Ic::Out } else { Ic::In }, if out { BLUE() } else { TEXT() }, 1.8);
                k.left(11.0);
                let act = k.right(128.0).shrink2(vec2(0.0, 8.0));
                k.right(10.0);
                if wide { line(ui, k.right(38.0), t, font(12.5), DIM(), Align::Max); k.right(8.0); line(ui, k.right(62.0), s, font(12.5), DIM(), Align::Max); k.right(8.0); }
                k.top(6.0);
                line(ui, k.top(18.0), a, bold(13.5), TEXT(), Align::Min);
                line(ui, k.top(17.0), &if wide { b.to_string() } else { format!("{b}, {s}, {t}") }, font(12.0), DIM(), Align::Min);
                act
            };
            let head = |ui: &mut Ui, t: &str| { let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover()); line(ui, r.with_min_y(r.top() + 4.0), t, bold(13.0), TEXT(), Align::Min); };
            if !queue.is_empty() { head(ui, tr("Чекають на пристрій")); }
            for (i, q) in queue.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover());
                let s = base(ui, r, i == 0, i + 1 == queue.len(), true, &what(&q.2), &q.1, "", "");
                if button_z(ui, s, tr("Прибрати"), Look::Ghost, true, 12.5) { self.e.unqueue(q.0); }
            }
            for (i, q) in list.iter().enumerate() {
                let (t, d) = clock(q.time);
                let near = |j: Option<usize>| j.and_then(|j| list.get(j)).is_some_and(|x| clock(x.time).1 == d);
                let (first, last) = (!near(i.checked_sub(1)), !near(Some(i + 1)));
                if first { head(ui, &day(d)); }
                let (r, _) = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover());
                if !ui.is_rect_visible(r) { continue; }
                let bad = matches!(q.state, State::Failed | State::Rejected | State::Cancelled);
                let why = if !q.why.is_empty() { lang::msg(&q.why) } else if bad && q.out { ended(q.state).into() } else { String::new() };
                let b = [who(&q.name), channel(q.via).to_string(), why.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
                let s = base(ui, r, first, last, q.out, &title_of(q), &b, &size(q.bytes), &t);
                ui.push_id(i, |ui| {
                    if q.out && q.state != State::Done && (!q.again.is_empty() || q.text.is_some()) { let p = if q.bytes > 0 && q.state == State::Failed { q.done * 100 / q.bytes } else { 0 }; if button_z(ui, s, &if p > 0 { tf("Докачати, {}%", &[&p]) } else { tr("Надіслати ще раз").into() }, Look::Main, true, 12.5) { again = Some(q.clone()); } }
                    else if q.text.is_some() { if button_z(ui, s, tr("Скопіювати"), Look::Plain, true, 12.5) { copy = q.text.clone(); } }
                    else if !q.paths.is_empty() { if button_z(ui, s, tr("Показати в папці"), Look::Plain, true, 12.5) { show = Some(q.paths.clone()); } }
                    else { line(ui, s, if q.state == State::Done && q.out { tr("Дійшло") } else { ended(q.state) }, font(12.5), if q.state == State::Done { DIM() } else { RED() }, Align::Max); }
                });
                if !why.is_empty() { ui.interact(r.with_max_x(s.left()), ui.id().with(("why", i)), Sense::hover()).on_hover_text(why); }
            }
        }));
        if let Some(q) = again { let ids = self.e.again(&q); self.follow(ids); }
        if let Some(t) = copy { clipboard(&t); self.say(tr("Скопійовано")); }
        if let Some(p) = show { self.show_paths(&p); }
    }
    fn page_settings(&mut self, ui: &mut Ui, r: Rect) {
        let mut k = Cut(r);
        line(ui, k.top(36.0), tr("Налаштування"), bold(20.0), TEXT(), Align::Min);
        k.top(6.0);
        let tabs = [tr("Отримання"), tr("Надсилання"), tr("Захист"), tr("Видимість"), tr("Канали"), tr("Сповіщення"), if cfg!(windows) { "Windows" } else { tr("Система") }, tr("Програма")];
        // Вісім вкладок в один ряд або, якщо тісно, у два.
        if r.width() >= 560.0 { if let Some(i) = segment(ui, k.top(36.0), "tabs", self.tab, &tabs) { self.tab = i; self.capture = None; } } else {
            for n in 0..2 { if let Some(i) = segment(ui, k.top(34.0), ("tabs", n), self.tab.wrapping_sub(n * 4), &tabs[n * 4..(n * 4 + 4).min(8)]) { self.tab = n * 4 + i; self.capture = None; } k.top(4.0); }
        }
        k.top(8.0);
        let trouble = self.e.trouble.lock().unwrap().clone();
        if let Some(t) = trouble { line(ui, k.top(22.0), &tf("Отримання не працює: {}", &[&lang::msg(&t)]), font(13.5), WARN(), Align::Min); k.top(4.0); }
        let (mut typing, mut web, mut pick, mut report, mut back) = (false, false, false, false, None::<String>);
        ui.scope_builder(UiBuilder::new().max_rect(k.0.with_max_x(k.0.right() + 10.0)), |ui| ScrollArea::vertical().id_salt(self.tab).auto_shrink(false).show(ui, |ui| {
            let w = ui.available_width() - 10.0;
            let two = w >= 560.0;
            let rows = match self.tab { 0 => 5, 7 => 6, _ => 4 };
            let one = rows as f32 * H + 40.0;
            let (r, _) = ui.allocate_exact_size(vec2(w, if two { one } else { one * 2.0 + 8.0 }), Sense::hover());
            let (a, b) = if two { let c = columns(r, 2, 14.0); (c[0], c[1]) } else { (Rect::from_min_size(r.min, vec2(w, one)), Rect::from_min_size(r.min + vec2(0.0, one + 8.0), vec2(w, one))) };
            const H: f32 = 48.0;
            // Картка на rows рядків; повертає рядки.
            let sec_n = |ui: &Ui, r: Rect, t: &str, rows: usize| -> Vec<Rect> {
                line(ui, r.with_max_y(r.top() + 24.0), t, bold(13.0), TEXT(), Align::Min);
                let b = Rect::from_min_size(r.min + vec2(0.0, 28.0), vec2(r.width(), rows as f32 * H + 4.0));
                ui.painter().rect_filled(b, 10.0, PANEL());
                (0..rows).map(|i| { let q = Rect::from_min_size(b.min + vec2(12.0, 2.0 + i as f32 * H), vec2(b.width() - 24.0, H)); if i > 0 { ui.painter().hline(q.x_range(), q.top(), Stroke::new(1.0_f32, LINE())); } q }).collect()
            };
            let sec = |ui: &Ui, r: Rect, t: &str| sec_n(ui, r, t, rows);
            // Підпис ліворуч, місце для вибору праворуч.
            let val = |ui: &Ui, r: Rect, t: &str, s: &str, w: f32| -> Rect {
                let q = Rect::from_center_size(pos2(r.right() - w / 2.0, r.center().y), vec2(w, 30.0));
                let l = r.with_max_x(q.left() - 8.0);
                line(ui, Rect::from_center_size(l.center() - vec2(0.0, 8.5), vec2(l.width(), 18.0)), t, font(13.5), TEXT(), Align::Min);
                line(ui, Rect::from_center_size(l.center() + vec2(0.0, 8.5), vec2(l.width(), 18.0)), s, font(12.0), DIM(), Align::Min);
                q
            };
            let s = &mut self.set;
            match self.tab {
                0 => {
                    let q = sec(ui, a, tr("Що приймати"));
                    switch(ui, q[0], tr("Файли й папки"), tr("Нові пристрої завжди питають дозволу"), &mut s.files);
                    switch(ui, q[1], tr("Текст і посилання"), tr("Від довірених з'являються в чаті"), &mut s.text);
                    switch(ui, q[2], tr("Спільний буфер обміну"), tr("Коли на іншому пристрої натиснуто клавіші"), &mut s.clip);
                    switch(ui, q[3], tr("Знімки екрана в буфер"), tr("Отриманий знімок можна одразу вставити"), &mut s.shot_clip);
                    switch(ui, q[4], tr("Лише від довірених"), tr("Решті відмовляти без запиту"), &mut s.only_trusted);
                    let q = sec_n(ui, b, tr("Куди зберігати"), 4);
                    let short = { let c: Vec<_> = s.dest.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect(); c.into_iter().rev().collect::<Vec<_>>().join(std::path::MAIN_SEPARATOR_STR) };
                    let full = s.dest.display().to_string();
                    let v = val(ui, q[0], tr("Папка"), &full, 150.0);
                    switch(ui, q[1], tr("Питати папку щоразу"), tr("Перед кожним отриманням"), &mut s.ask_dir);
                    switch(ui, q[2], tr("Окрема папка для пристрою"), tr("Папка має назву пристрою"), &mut s.per_device);
                    let d = val(ui, q[3], tr("Якщо файл уже є"), tr("Коли назви збіглись"), 148.0);
                    let dups = [Dup::Rename, Dup::Ask, Dup::Replace, Dup::Skip];
                    if let Some(i) = choose(ui, d, "dup", dups.iter().position(|d| *d == s.dup).unwrap_or(0), &[tr("Перейменувати"), tr("Питати"), tr("Замінити"), tr("Пропустити")]) { s.dup = dups[i]; }
                    if button_z(ui, v, &short, Look::Plain, true, 12.5) { self.job(ui.ctx(), || Some(Msg::Dest(rfd::FileDialog::new().pick_folder()?))); }
                }
                1 => {
                    let q = sec_n(ui, a, tr("Папка, що надсилає сама"), 2);
                    let mut to: Vec<(String, String)> = vec![(String::new(), tr("Вимкнено").into())];
                    to.extend(self.devices.iter().filter(|d| d.trusted && !d.localsend).map(|d| (d.id.to_string(), d.name.clone())));
                    let v = val(ui, q[0], tr("Кому"), tr("Лише нове, старе не чіпаю"), 150.0);
                    if let Some(i) = choose(ui, v, "autoto", to.iter().position(|t| t.0 == s.auto_to).unwrap_or(0), &to.iter().map(|t| t.1.as_str()).collect::<Vec<_>>()) { s.auto_to = to[i].0.clone(); }
                    let full = if s.auto_dir.as_os_str().is_empty() { tr("Не вибрано").to_string() } else { s.auto_dir.display().to_string() };
                    let v = val(ui, q[1], tr("Папка"), &full, 150.0);
                    if button_z(ui, v, tr("Вибрати…"), Look::Plain, true, 12.5) { pick = true; }
                    let q = sec_n(ui, b, tr("Коли немає khort"), 1);
                    let v = val(ui, q[0], tr("Через браузер"), if s.safe { tr("Вимкнено в захищеному режимі") } else { tr("Без шифрування, не для таємного") }, 120.0);
                    if button_z(ui, v, tr("Показати код"), Look::Plain, !s.safe, 12.5) { web = true; }
                }
                2 => {
                    let q = sec_n(ui, a, tr("Захищений режим"), if s.safe { 3 } else { 1 });
                    let full = s.safe;
                    let forced = self.e.forced.load(SeqCst);
                    let mut on = s.safe;
                    if switch(ui, q[0], tr("Бачать лише довірені"), if forced { tr("Увімкнула ваша організація") } else { tr("Решта вас не помітить і нічого не надішле") }, &mut on) && !forced { s.safe = on; self.devices_at = None; }
                    if full {
                        let v = val(ui, q[1], tr("Показатися поруч"), tr("Щоб додати пристрій без коду"), 110.0);
                        let m = [1u8, 2, 5];
                        if let Some(i) = choose(ui, v, "beacon", m.iter().position(|x| *x == s.beacon).unwrap_or(1), &m.map(|x| tf("{} хв", &[&x])).each_ref().map(|x| x.as_str())) { s.beacon = m[i]; }
                        let v = val(ui, q[2], tr("Новим довіряти"), tr("Потім доведеться додати знову"), 110.0);
                        if let Some(i) = choose(ui, v, "term", s.term.min(2) as usize, &[tr("Завжди"), tr("7 днів"), tr("1 день")]) { s.term = i as u8; self.e.term.store(s.term, SeqCst); }
                    }
                    let q = sec_n(ui, b, tr("Чат"), 2);
                    let v = val(ui, q[0], tr("Листування зникає"), tr("Лише на цьому пристрої"), 160.0);
                    if let Some(i) = choose(ui, v, "vanish", s.vanish.min(2) as usize, &[tr("Ніколи"), tr("Через день"), tr("Після закриття")]) { s.vanish = i as u8; }
                    let mut lock = s.lock;
                    let ask = switch(ui, q[1], tr("Питати, чи це ви"), tr("Перед чатом і новим пристроєм"), &mut lock);
                    if ask { self.want(After::Lock); }
                }
                3 => {
                    let mut show = None;
                    if s.safe {
                        let q = sec_n(ui, a, tr("Хто мене бачить"), 1);
                        line(ui, q[0], tr("Лише довірені: увімкнено захищений режим"), font(13.5), DIM(), Align::Min);
                    } else {
                        let q = sec(ui, a, tr("Хто мене бачить"));
                        let who = [tr("Усі"), tr("Лише довірені"), tr("Ніхто")];
                        let v = val(ui, q[0], tr("У моїй мережі"), tr("Wi-Fi, роутер, кабель"), 136.0);
                        if let Some(i) = choose(ui, v, "lan", s.see_lan.min(2) as usize, &who) { s.see_lan = i as u8; }
                        let v = val(ui, q[1], tr("Поруч, поза мережею"), tr("Через Bluetooth або Wi-Fi"), 136.0);
                        if let Some(i) = choose(ui, v, "near", s.see_near.min(2) as usize, &who) { s.see_near = i as u8; }
                        let v = val(ui, q[2], "Tailscale / VPN", tr("Коли ви не вдома"), 136.0);
                        if let Some(i) = choose(ui, v, "vpn", s.see_vpn.min(2) as usize, &who) { s.see_vpn = i as u8; }
                        let o = self.e.open_left();
                        let v = val(ui, q[3], tr("Показатися всім"), tr("Щоб додати новий пристрій"), 136.0);
                        show = Some((v, o));
                    }
                    let p = sec(ui, b, tr("Пошук і з'єднання"));
                    switch(ui, p[0], tr("Шукати поза мережею"), tr("Знаходити khort поруч"), &mut s.near);
                    switch(ui, p[1], tr("Через власний Wi-Fi"), tr("Якщо Bluetooth немає або вимкнений"), &mut s.near_wifi);
                    switch(ui, p[2], tr("З'єднуватися самому"), tr("Лише з довіреними, без паролів Wi-Fi"), &mut s.auto_join);
                    switch(ui, p[3], tr("Ховати назву від незнайомих"), tr("До довіри видно лише «khort»"), &mut s.hide_name);
                    if let Some((v, o)) = show { if button_z(ui, v, &if o > 0 { tf("Ще {}", &[&left(o)]) } else { tr("На 10 хвилин").into() }, if o > 0 { Look::Ghost } else { Look::Plain }, true, 12.5) { self.open_all(); } }
                }
                4 => {
                    let q = sec(ui, a, tr("Яким шляхом"));
                    let v = val(ui, q[0], tr("Вибір каналу"), tr("Або лише мережа чи кабель"), 134.0);
                    if let Some(i) = choose(ui, v, "path", s.path.min(2) as usize, &[tr("Найшвидший"), tr("Лише мережа"), tr("Лише кабель")]) { s.path = i as u8; self.devices_at = None; }
                    switch(ui, q[1], tr("Точка доступу"), tr("Замість повільного Bluetooth"), &mut s.ap);
                    switch(ui, q[2], "Bluetooth", tr("Для пошуку, тексту й дрібних файлів"), &mut s.bt);
                    switch(ui, q[3], tr("Сумісність із LocalSend"), tr("Захист слабший, тому завжди питає"), &mut s.localsend);
                    let q = sec(ui, b, tr("Швидкість"));
                    switch(ui, q[0], tr("Обмежити швидкість"), tr("Щоб не займати всю мережу"), &mut s.limit);
                    let v = val(ui, q[1], tr("Не більше"), tr("Діє, коли обмеження ввімкнено"), 96.0);
                    ui.add_enabled_ui(s.limit, |ui| ui.put(v, DragValue::new(&mut s.limit_mb).range(1..=2000).suffix(tr(" МБ/с")).update_while_editing(false)));
                    switch(ui, q[2], tr("Не засинати під час передачі"), tr("ПК засне, коли все дійде"), &mut s.awake);
                    switch(ui, q[3], tr("Берегти лімітний інтернет"), tr("Великі файли через VPN спершу питають"), &mut s.metered);
                }
                5 => {
                    let q = sec(ui, a, tr("Вікно передачі"));
                    switch(ui, q[0], tr("Показувати хід передачі"), tr("Інакше лише біля годинника"), &mut s.show_progress);
                    switch(ui, q[1], tr("Закривати після завершення"), tr("І надіслане, і отримане"), &mut s.autoclose);
                    let v = val(ui, q[2], tr("Закривати через"), tr("Миша у вікні зупиняє відлік"), 100.0);
                    let t = [3u8, 5, 10, 30];
                    if let Some(i) = choose(ui, v, "after", t.iter().position(|x| *x == s.close_after).unwrap_or(1), &t.map(|x| tf("{} с", &[&x])).each_ref().map(|x| x.as_str())) { s.close_after = t[i]; }
                    switch(ui, q[3], tr("Закривати й після помилки"), tr("Інакше чекає на вас"), &mut s.close_bad);
                    let q = sec(ui, b, if cfg!(windows) { tr("Сповіщення Windows") } else { tr("Сповіщення") });
                    switch(ui, q[0], tr("Показувати сповіщення"), tr("Коли вікно khort сховане"), &mut s.notify);
                    switch(ui, q[1], tr("Зникають самі"), tr("Інакше лишаються, доки не закриєте"), &mut s.toast_hide);
                    switch(ui, q[2], tr("Звук"), tr("Один короткий сигнал"), &mut s.sound);
                    switch(ui, q[3], tr("Не турбувати"), tr("Від довірених приймає мовчки"), &mut s.dnd);
                }
                6 => {
                    if !cfg!(windows) {
                        let q = sec_n(ui, a, tr("Система"), 2);
                        switch(ui, q[0], tr("Запускати разом із системою"), tr("Сховано біля годинника"), &mut s.autostart);
                        let v = val(ui, q[1], tr("Брандмауер"), tr("Дозволити отримання"), 104.0);
                        if button_z(ui, v, tr("Дозволити…"), Look::Plain, true, 12.5) { self.firewall(); }
                        return;
                    }
                    let q = sec(ui, a, tr("Провідник і система"));
                    switch(ui, q[0], tr("Пункт у контекстному меню"), tr("Зі списком ваших пристроїв"), &mut s.menu);
                    switch(ui, q[1], tr("Пункт у меню «Надіслати»"), tr("Стандартне меню Windows"), &mut s.sendto);
                    switch(ui, q[2], tr("Запускати разом із Windows"), tr("Сховано біля годинника"), &mut s.autostart);
                    let wall = val(ui, q[3], tr("Брандмауер"), tr("Дозволити отримання"), 104.0);
                    let q = sec(ui, b, tr("Гарячі клавіші"));
                    let v = val(ui, q[1], tr("Кому йде буфер"), tr("Завжди той самий ПК"), 140.0);
                    let mut to: Vec<(String, String)> = vec![(String::new(), tr("Питати").into())];
                    to.extend(self.devices.iter().filter(|d| d.trusted && !d.localsend).map(|d| (d.id.to_string(), d.name.clone())));
                    if let Some(i) = choose(ui, v, "keyto", to.iter().position(|t| t.0 == s.key_to).unwrap_or(0), &to.iter().map(|t| t.1.as_str()).collect::<Vec<_>>()) { s.key_to = to[i].0.clone(); }
                    for (i, r, t, sub) in [(0u8, q[0], tr("Надіслати буфер обміну"), tr("З будь-якої програми")), (2, q[2], tr("Надіслати виділені файли"), tr("Із Провідника")), (1, q[3], tr("Відкрити мале вікно"), tr("З будь-якої програми"))] {
                        let now = match i { 0 => &s.key_send, 1 => &s.key_open, _ => &s.key_files }.clone();
                        let bad = !now.is_empty() && self.bad_keys.contains(&now);
                        let v = val(ui, r, t, if bad { tr("Клавіші зайняті іншою програмою") } else { sub }, 104.0);
                        if button_z(ui, v, if self.capture == Some(i) { tr("Натисніть…") } else if now.is_empty() { tr("Немає") } else { &now }, if self.capture == Some(i) { Look::Main } else if bad { Look::Bad } else { Look::Plain }, true, 12.5) { self.capture = if self.capture == Some(i) { None } else { Some(i) }; }
                    }
                    if let Some(i) = self.capture { if let Some(x) = captured(ui.ctx()) { match i { 0 => s.key_send = x, 1 => s.key_open = x, _ => s.key_files = x } self.capture = None; } }
                    if button_z(ui, wall, tr("Дозволити…"), Look::Plain, true, 12.5) { self.firewall(); }
                }
                _ => {
                    let q = sec(ui, a, tr("Цей ПК"));
                    let v = val(ui, q[0], tr("Назва"), tr("Так його бачать інші"), 170.0f32.min(q[0].width() * 0.55));
                    let f = field(ui, v, &mut s.name, tr("Назва цього ПК"));
                    typing = f.has_focus();
                    if f.lost_focus() { s.name = s.name.trim().chars().take(60).collect(); if s.name.is_empty() { s.name = self.e.settings().name; } }
                    let v = val(ui, q[1], tr("Мова"), "Language", 130.0);
                    let langs = ["", "uk", "en"];
                    if let Some(i) = choose(ui, v, "lang", langs.iter().position(|l| *l == s.lang).unwrap_or(0), &[if cfg!(windows) { tr("Як у Windows") } else { tr("Як у системі") }, "Українська", "English"]) { s.lang = langs[i].into(); lang::set(&s.lang); }
                    let v = val(ui, q[2], tr("Вигляд"), tr("Світлий або темний"), 130.0);
                    if let Some(i) = choose(ui, v, "theme", s.theme.min(2) as usize, &[if cfg!(windows) { tr("Як у Windows") } else { tr("Як у системі") }, tr("Світлий"), tr("Темний")]) { s.theme = i as u8; }
                    let v = val(ui, q[3], tr("Масштаб"), tr("Ctrl і плюс або мінус"), 130.0);
                    let zs = [80u16, 90, 100, 110, 125, 150, 175, 200];
                    let own = format!("{}%", s.zoom);
                    let mut names: Vec<String> = zs.iter().map(|z| format!("{z}%")).collect();
                    let at = zs.iter().position(|z| *z == s.zoom).unwrap_or_else(|| { names.push(own); zs.len() });
                    if let Some(i) = choose(ui, v, "zoom", at, &names.iter().map(String::as_str).collect::<Vec<_>>()) { s.zoom = zs[i]; }
                    let v = val(ui, q[5], tr("Щось не працює?"), tr("Звіт без назв, адрес і паролів"), 110.0);
                    if button_z(ui, v, tr("Звіт…"), Look::Plain, true, 12.5) { report = true; }
                    let v = val(ui, q[4], tr("Код і довідка"), "github.com/bygatodev/khort", 110.0);
                    if button_z(ui, v, "GitHub", Look::Plain, true, 12.5) { browse(PAGE); }
                    if !update::enabled() && !cfg!(windows) {
                        let q = sec_n(ui, b, tr("Оновлення"), if crate::sizes::any() { 2 } else { 1 });
                        if crate::sizes::any() { let v = val(ui, q[1], tr("Розмір вікон"), tr("Ви його змінили"), 130.0); if button_z(ui, v, tr("Звичайний"), Look::Plain, true, 12.5) { crate::sizes::reset(); self.shown = None; } }
                        let v = val(ui, q[0], &tf("Версія {}", &[&VERSION]), tr("Нові версії лежать на GitHub"), 130.0);
                        if button_z(ui, v, tr("Усі версії"), Look::Plain, true, 12.5) { browse(&format!("{PAGE}/releases")); }
                        return;
                    }
                    #[cfg(windows)]
                    let prev = crate::win::previous();
                    #[cfg(not(windows))]
                    let prev: Option<String> = None;
                    let sized = crate::sizes::any();
                    let q = sec_n(ui, b, tr("Оновлення"), 2 + update::quiet() as usize + prev.is_some() as usize + sized as usize);
                    // Де без людини не обійтись, про «самому» не обіцяємо.
                    let n = 1 + update::quiet() as usize;
                    switch(ui, q[0], tr("Перевіряти оновлення"), tr("Раз на добу, лише на GitHub"), &mut s.update);
                    if update::quiet() { switch(ui, q[1], tr("Встановлювати самому"), tr("Коли вікно сховане й передач немає"), &mut s.update_auto); }
                    let v = Rect::from_center_size(pos2(q[n].right() - 65.0, q[n].center().y), vec2(130.0, 30.0));
                    self.update_row(ui, q[n], v);
                    if let Some(p) = &prev { let v = val(ui, q[n + 1], &tf("Попередня версія {}", &[p]), tr("Якщо нова не сподобалась"), 130.0); if button_z(ui, v, tr("Повернути…"), Look::Plain, true, 12.5) { back = Some(p.clone()); } }
                    if sized { let v = val(ui, q[n + 1 + prev.is_some() as usize], tr("Розмір вікон"), tr("Ви його змінили"), 130.0); if button_z(ui, v, tr("Звичайний"), Look::Plain, true, 12.5) { crate::sizes::reset(); self.shown = None; } }
                }
            }
        }));
        if pick { self.job(ui.ctx(), || Some(Msg::AutoDir(rfd::FileDialog::new().pick_folder()?))); }
        if web { self.page = Page::Devices; self.browser(vec![]); }
        if report { self.modal = Modal::Report(self.report(ui.ctx()), false); }
        if let Some(v) = back { self.modal = Modal::Back(v); }
        if !typing { self.save(); }
    }
    fn report(&self, ctx: &Context) -> String {
        let (z, r, max) = ctx.input(|i| (i.pixels_per_point, i.viewport_rect().size(), i.viewport().maximized.unwrap_or(false)));
        crate::report::text(&self.e, &format!("scale {z:.2} (own {}%), size {:.0}x{:.0}{}, view {:?}, firewall {:?}", self.set.zoom, r.x, r.y, if max { " max" } else { "" }, self.view, self.wall))
    }
    fn update_row(&mut self, ui: &mut Ui, q: Rect, b: Rect) {
        use update::State as S;
        let (s, act) = match &self.upd.0 {
            _ if !update::enabled() => (tf(if crate::TRIAL { "Версія {}, пробна" } else { "Версія {}" }, &[&VERSION]), None),
            S::Idle => (tf("Версія {}", &[&VERSION]), Some((tr("Перевірити зараз"), 0))),
            S::Checking => (tr("Перевіряю…").into(), None),
            S::Latest => (tr("Найновіша версія").into(), Some((tr("Перевірити зараз"), 0))),
            S::Ready => (tf("Є версія {}", &[&self.upd.1.as_ref().map_or("", |i| &i.version)]), Some((tr("Оновити"), 1))),
            S::Loading(p) => (tf("Завантажую, {}%", &[&(p * 100.0) .round()]), None),
            S::Failed(e) => (tr(e).into(), Some((tr("Спробувати ще"), 0))),
        };
        line(ui, q.with_max_x(b.left() - 8.0), &s, font(13.5), DIM(), Align::Min);
        if let Some(i) = &self.upd.1 { ui.interact(q.with_max_x(b.left() - 8.0), ui.id().with("notes"), Sense::hover()).on_hover_text(i.notes().join("\n")); }
        let Some((t, n)) = act else { return };
        if !button_z(ui, b, t, if n == 1 { Look::Main } else { Look::Plain }, true, 13.0) { return; }
        if n == 0 { return self.check_update(ui.ctx().clone()); }
        self.renew(ui.ctx());
    }
    /// Завантажити, перевірити й поставити нову версію.
    fn renew(&mut self, ctx: &Context) {
        use update::State as S;
        if self.e.busy() { return self.say(tr("Спершу дочекайтеся кінця передач")); }
        // Портативну версію інсталятор не чіпає: відкриваємо сторінку з новим архівом.
        if self.portable || self.upd.1.as_ref().is_some_and(|i| !i.ours()) { return browse(&format!("{PAGE}/releases/latest")); }
        let Some(i) = self.upd.1.clone() else { return };
        self.upd.0 = S::Loading(0.0);
        let (j, x, sh) = (self.jobs.clone(), ctx.clone(), self.sh.clone());
        std::thread::spawn(move || {
            let r = update::fetch(&i, |p| { j.lock().unwrap().push(Msg::Update(S::Loading(p), None)); x.request_repaint(); });
            match r { Ok(p) if update::launch(&p, false) => if cfg!(target_os = "android") { j.lock().unwrap().push(Msg::Update(S::Ready, None)); } else { sh.push(Cmd::Quit) }, Ok(_) => j.lock().unwrap().push(Msg::Update(S::Failed("Не вдалося запустити оновлення"), None)), Err(e) => j.lock().unwrap().push(Msg::Update(S::Failed(e), None)) }
            x.request_repaint();
        });
    }
    fn firewall(&mut self) {
        #[cfg(windows)]
        { let ok = crate::win::firewall(); self.say(if ok { tr("Дозвіл додано") } else { tr("Windows не дала змінити брандмауер") }); }
        #[cfg(desk)]
        { let e = self.e.clone(); let c = self.sh.ctx.lock().unwrap().clone().unwrap_or_default(); self.job(&c, move || Some(Msg::Note(if crate::nix::firewall() { *e.inbound.lock().unwrap() = None; tr("Дозвіл додано").into() } else { tr("Не вдалося змінити брандмауер").into() }))); }
        *self.e.inbound.lock().unwrap() = None;
    }

    // ---- 3. перший запуск
    fn first(&mut self, ui: &mut Ui, all: Rect) {
        let mut k = Cut(all);
        let b = k.top(TITLE);
        self.bar(ui, b, tr("Перший запуск"), false);
        k.0 = Rect::from_min_max(k.0.min + vec2(22.0, 4.0), k.0.max - vec2(22.0, 18.0));
        let go = k.bottom(42.0);
        k.bottom(8.0);
        let note = k.bottom(34.0);
        let area = k.0;
        // Якщо екран зовсім низький, вміст гортається, а «Почати» лишається на видноті.
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(area.width(), 354.0), Sense::hover());
            let mut k = Cut(r);
            logo(ui.painter(), Rect::from_center_size(k.top(48.0).center(), Vec2::splat(48.0)));
            k.top(8.0);
            line(ui, k.top(26.0), tr("Три речі, і можна надсилати"), bold(20.0), TEXT(), Align::Center);
            line(ui, k.top(20.0), tr("Усе це потім є в налаштуваннях"), font(13.0), DIM(), Align::Center);
            k.top(14.0);
            let two = columns(k.top(60.0), 2, 12.0);
            let (mut a, mut b) = (Cut(two[0]), Cut(two[1]));
            line(ui, a.top(20.0), tr("Назва цього ПК"), bold(13.0), TEXT(), Align::Min);
            a.top(4.0);
            field(ui, a.0, &mut self.set.name, "");
            line(ui, b.top(20.0), tr("Куди зберігати"), bold(13.0), TEXT(), Align::Min);
            b.top(4.0);
            let q = ui.interact(b.0, ui.id().with("dest"), Sense::click());
            ui.painter().rect(b.0, 8.0, if q.hovered() { SOFT() } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, EDGE()), StrokeKind::Inside);
            let short = { let c: Vec<_> = self.set.dest.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect(); c.into_iter().rev().collect::<Vec<_>>().join(std::path::MAIN_SEPARATOR_STR) };
            line(ui, b.0.shrink2(vec2(11.0, 0.0)), &short, font(13.5), TEXT(), Align::Min);
            focus(ui, &q);
            if q.clicked() { self.job(ui.ctx(), || Some(Msg::Dest(rfd::FileDialog::new().pick_folder()?))); }
            if q.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
            q.on_hover_text(format!("{}\n{}", self.set.dest.display(), tr("Натисніть, щоб вибрати іншу")));
            k.top(14.0);
            line(ui, k.top(20.0), tr("Що приймати"), bold(13.0), TEXT(), Align::Min);
            k.top(4.0);
            ui.painter().rect_filled(k.0.with_max_y(k.0.top() + 140.0), 10.0, PANEL());
            let mut n = Cut(k.0.shrink2(vec2(12.0, 0.0)));
            n.top(1.0);
            switch(ui, n.top(46.0), tr("Файли й папки"), tr("Нові пристрої завжди питають дозволу"), &mut self.set.files);
            switch(ui, n.top(46.0), tr("Текст і посилання"), tr("Від довірених з'являються в чаті"), &mut self.set.text);
            switch(ui, n.top(46.0), tr("Спільний буфер обміну"), tr("Лише коли натиснуто гарячу клавішу"), &mut self.set.clip);
        }));
        para(ui, note.min, note.width(), if cfg!(windows) { tr("Новий пристрій завжди спершу питає дозволу. Windows може спитати про мережу: дозвольте.") } else { tr("Новий пристрій завжди спершу питає дозволу.") }, font(12.0), DIM());
        if button_z(ui, go, tr("Почати"), Look::Main, !self.set.name.trim().is_empty(), 15.0) {
            self.set.name = self.set.name.trim().chars().take(60).collect();
            self.set.ready = true;
            if let Err(e) = std::fs::create_dir_all(&self.set.dest) { self.set.ready = false; return self.say(tf("Папка недоступна: {}", &[&e])); }
            self.save();
            #[cfg(desk)]
            crate::nix::autostart(self.set.autostart);
            #[cfg(windows)]
            crate::win::autostart(self.set.autostart);
            self.view = View::Small;
        }
    }

    // ---- 4. запит
    fn request(&mut self, ui: &mut Ui, r: Rect) {
        let Some((uid, from, name, ip, via, code, files, count, text, clip, ls, trusted, exists)) = self.e.with_request(|r| (r.uid, r.from, r.name.clone(), r.ip, r.via, r.code.clone(), r.files.clone(), r.count, r.text.clone(), r.clip, r.localsend, r.trusted, r.exists)) else { return };
        let mut k = Cut(r.shrink(PAD));
        let mut h = Cut(k.top(48.0));
        tile(ui.painter(), h.left(42.0).with_max_y(h.0.top() + 42.0), self.face(from, &name), TEXT());
        h.left(11.0);
        line(ui, h.top(22.0), &name, bold(16.0), TEXT(), Align::Min);
        line(ui, h.top(18.0), &format!("{}, {}", if clip { tr("хоче поділитися буфером обміну") } else if text.is_some() { tr("хоче надіслати текст") } else { tr("хоче надіслати файли") }, if ls { "LocalSend".into() } else if via == Channel::Bluetooth { "Bluetooth".into() } else { ip.to_string() }), font(12.5), DIM(), Align::Min);
        k.top(10.0);
        if ls { let q = k.top(42.0); para(ui, q.min, q.width(), tr("LocalSend не підтверджує, хто відправник. Приймайте, лише якщо чекаєте на ці файли."), font(12.5), WARN()); k.top(10.0); }
        else if trusted { line(ui, k.top(18.0), &tf("Збережеться в {}", &[&self.set.dest.display()]), font(12.5), DIM(), Align::Min); k.top(10.0); }
        else { code_card(ui, k.top(64.0), &code, tr("Такий самий код має бути на іншому пристрої")); k.top(10.0); }
        let two = columns(k.bottom(BTN), 2, 10.0);
        k.bottom(10.0);
        if !ls {
            let q = k.bottom(46.0);
            k.bottom(10.0);
            ui.painter().rect_filled(q, 10.0, PANEL());
            if trusted { switch(ui, q.shrink2(vec2(12.0, 0.0)), tr("Далі приймати без запиту"), tr("Змінити можна у списку пристроїв"), &mut self.trust); } else { switch(ui, q.shrink2(vec2(12.0, 0.0)), tr("Довіряти цьому пристрою"), tr("Далі приймати без запиту"), &mut self.trust); }
        }
        if exists {
            let q = k.bottom(34.0);
            k.bottom(8.0);
            let all = [Dup::Rename, Dup::Replace, Dup::Skip];
            let now = all.iter().position(|d| Some(*d) == self.dup).unwrap_or(0);
            self.dup = Some(all[now]);
            if let Some(i) = segment(ui, q, "dups", now, &[tr("Перейменувати"), tr("Замінити"), tr("Пропустити")]) { self.dup = Some(all[i]); }
        }
        ui.painter().rect_filled(k.0, 10.0, PANEL());
        let mut b = Cut(k.0.shrink2(vec2(12.0, 4.0)));
        if let Some(t) = &text {
            let short: String = t.chars().take(4000).collect();
            rare(&short);
            ui.scope_builder(UiBuilder::new().max_rect(b.0.shrink2(vec2(0.0, 4.0))), |ui| ScrollArea::vertical().auto_shrink(false).show(ui, |ui| { ui.add(Label::new(RichText::new(short).size(13.0)).wrap()); }));
        } else {
            let bytes: u64 = files.iter().filter(|f| !self.skip.contains(&f.0)).map(|f| f.1.size).sum();
            let n = count - self.skip.len();
            let head = b.top(26.0);
            line(ui, head, &if exists { tr("Такі назви вже є в папці").to_string() } else { format!("{}, {}", tf("Файлів: {}", &[&n]), size(bytes)) }, bold(13.0), if exists { GOLD() } else { TEXT() }, Align::Min);
            let choose = files.len() == count && count > 1;
            if choose { let all = self.skip.is_empty(); let t = if all { tr("зняти всі") } else { tr("вибрати всі") }; let q = ui.interact(head.with_min_x(head.right() - 90.0), ui.id().with("all"), Sense::click()); line(ui, head, t, font(12.0), if q.hovered() { TEXT() } else { DIM() }, Align::Max); if q.clicked() { if all { self.skip = files.iter().map(|f| f.0).collect(); } else { self.skip.clear(); } } }
            ui.scope_builder(UiBuilder::new().max_rect(b.0), |ui| ScrollArea::vertical().auto_shrink(false).show_rows(ui, 30.0, files.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for f in &files[range] {
                    let (r, q) = ui.allocate_exact_size(vec2(b.0.width() - 4.0, 30.0), if choose { Sense::click() } else { Sense::hover() });
                    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE()));
                    let mut k = Cut(r);
                    let on = !self.skip.contains(&f.0);
                    if choose { check(ui, Rect::from_center_size(k.left(16.0).center(), Vec2::splat(15.0)), on); k.left(8.0); if q.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); } }
                    line(ui, k.right(66.0), &size(f.1.size), font(12.5), DIM(), Align::Max);
                    k.right(8.0);
                    line(ui, k.0, &f.1.path, font(13.0), if on { TEXT() } else { EDGE() }, Align::Min);
                    if q.clicked() { if on { self.skip.insert(f.0); } else { self.skip.remove(&f.0); } }
                }
            }));
        }
        // Вікно щойно вискочило: пів секунди не приймаємо випадкових клацань, півтори секунди клавіш.
        let free = matches!(self.modal, Modal::None);
        let on = self.armed.elapsed() > Duration::from_millis(600) && (text.is_some() || self.skip.len() < count.max(1));
        let keys = free && self.armed.elapsed() > Duration::from_millis(1500);
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        let ask = self.set.ask_dir && text.is_none();
        let (yes, no) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if button_z(ui, two[0], tr("Відхилити"), Look::Ghost, true, 14.0) || (keys && no) { return self.e.answer(uid, Reply::No); }
        if button_z(ui, two[1], if ask { tr("Прийняти в папку…") } else { tr("Прийняти") }, Look::Main, on, 14.0) || (keys && on && yes) {
            if ask { self.job(ui.ctx(), move || Some(Msg::Once(uid, rfd::FileDialog::new().pick_folder()?))); } else { self.accept(uid, None); }
        }
    }

    // ---- 4а. знайомство
    fn meeting(&mut self, ui: &mut Ui, r: Rect) {
        let Some(m) = self.e.meeting() else { return };
        let mut k = Cut(r.shrink(PAD));
        let mut t = Cut(Rect::from_center_size(k.top(44.0).center(), vec2(130.0, 44.0)));
        tile(ui.painter(), t.left(44.0), if cfg!(mobile) { Ic::Phone } else { Ic::Pc }, TEXT());
        tile(ui.painter(), t.right(44.0), self.face(m.id, &m.name), TEXT());
        icon(ui.painter(), Rect::from_center_size(t.0.center(), Vec2::splat(20.0)), match m.state { Pair::Done => Ic::Check, Pair::Failed(_) => Ic::Close, _ => Ic::Spot }, match m.state { Pair::Done => GREEN(), Pair::Failed(_) => RED(), _ => DIM() }, 1.8);
        k.top(8.0);
        line(ui, k.top(24.0), &m.name, bold(17.0), TEXT(), Align::Center);
        let (sub, step) = match &m.state {
            Pair::Finding => (tr("Шукаю шлях до пристрою").to_string(), 0),
            Pair::Called => (tr("Поруч хочуть з'єднатися з вами").into(), 0),
            Pair::Joining => (tr("З'єднуюсь через Wi-Fi").into(), 0),
            Pair::Code(_) => (tr("Звірте код на обох пристроях").into(), 1),
            Pair::Waiting => (tr("Чекаю на підтвердження з іншого пристрою").into(), 1),
            Pair::Done => (tr("Готово, тепер ви довіряєте одне одному").into(), 3),
            Pair::Failed(w) => (lang::msg(w), 0),
        };
        line(ui, k.top(20.0), &sub, font(13.0), if matches!(m.state, Pair::Failed(_)) { WARN() } else { DIM() }, Align::Center);
        k.top(10.0);
        let q = k.top(64.0);
        match &m.state {
            Pair::Code(c) => code_card(ui, q, c, ""),
            Pair::Called => { para(ui, q.min + vec2(0.0, 4.0), q.width(), tr("Цей ПК на хвилину перейде до мережі Wi-Fi того пристрою, а потім повернеться до вашої."), font(13.0), TEXT()); }
            _ => { ui.painter().rect_filled(q, 10.0, PANEL()); if step == 3 { icon(ui.painter(), Rect::from_center_size(q.center(), Vec2::splat(30.0)), Ic::Check, GREEN(), 2.4); } else if matches!(m.state, Pair::Failed(_)) { icon(ui.painter(), Rect::from_center_size(q.center(), Vec2::splat(26.0)), Ic::Close, RED(), 2.2); } else { wait_bar(ui, Rect::from_center_size(q.center(), vec2(q.width() - 40.0, 4.0))); } }
        }
        k.top(10.0);
        let two = columns(k.bottom(BTN), 2, 10.0);
        k.bottom(10.0);
        let r = k.0.shrink2(vec2(4.0, 2.0));
        if matches!(m.state, Pair::Failed(_)) {
            para(ui, r.min, r.width(), if matches!(&m.state, Pair::Failed(e) if e == "не вдалося з'єднатися") { tr("Перевірте, що на іншому пристрої відкрито khort і обидва в одній мережі Wi-Fi. На ПК відкрийте khort: якщо Windows його блокує, вгорі буде кнопка «Дозволити».") } else { tr("Почніть знову й підтвердьте код на обох пристроях.") }, font(13.0), DIM());
        } else if step < 3 {
            para(ui, r.min, r.width(), tr("Код звіряють один раз. Далі пристрої з'єднуються самі, напряму й зашифровано."), font(13.0), DIM());
        }
        let esc = ui.input(|i| i.key_pressed(Key::Escape));
        match &m.state {
            Pair::Code(_) => { if button(ui, two[0], tr("Не збігається"), Look::Ghost) || esc { self.e.meeting_answer(false); } if button(ui, two[1], tr("Збігається"), Look::Main) { self.e.meeting_answer(true); } }
            Pair::Called => { if button(ui, two[0], tr("Ні"), Look::Ghost) || esc { self.e.meeting_answer(false); } if button(ui, two[1], tr("З'єднатися"), Look::Main) { self.e.meeting_answer(true); } }
            Pair::Done | Pair::Failed(_) => { if button(ui, two[0].union(two[1]), tr("Закрити"), Look::Main) || esc { self.e.meeting_answer(false); self.devices_at = None; } }
            _ => if button(ui, two[0].union(two[1]), tr("Скасувати"), Look::Ghost) || esc { self.e.meeting_answer(false); },
        }
    }

    // ---- 5. хід передачі
    fn transfer(&mut self, ui: &mut Ui, r: Rect) {
        let all: Vec<_> = self.e.transfers().into_iter().filter(|t| self.watch.contains(&t.uid)).collect();
        let mut k = Cut(r.shrink(PAD));
        let foot = k.bottom(38.0);
        let Some(first) = all.first() else { line(ui, k.top(24.0), tr("Починаю…"), bold(16.0), TEXT(), Align::Min); return };
        let live = all.iter().any(|t| t.live());
        let ok = all.iter().all(|t| t.state == State::Done);
        let paths: Vec<_> = all.iter().flat_map(|t| t.paths.clone()).collect();
        let esc = ui.input(|i| i.key_pressed(Key::Escape)) && matches!(self.modal, Modal::None);
        if live { self.done_at = None; } else {
            // Відлік до самостійного закриття. Миша у вікні його зупиняє.
            let hold = ui.rect_contains_pointer(r) || !self.set.autoclose || (!ok && !self.set.close_bad);
            let at = *self.done_at.get_or_insert_with(Instant::now);
            if hold { self.done_at = Some(Instant::now()); }
            let total = self.set.close_after.max(1) as f32;
            let gone = if hold { 0.0 } else { at.elapsed().as_secs_f32() };
            if gone >= total || esc { return self.finish(ui.ctx()); }
            k.bottom(10.0);
            let q = k.bottom(26.0);
            if self.set.autoclose && (ok || self.set.close_bad) {
                let t = q.with_max_y(q.top() + 17.0);
                line(ui, t, &if hold { tr("Закриється, коли приберете мишу").to_string() } else { tf("Закриється через {} с", &[&((total - gone).ceil() as u32)]) }, font(12.0), DIM(), Align::Min);
                if !hold { line(ui, t, tr("наведіть мишу, щоб лишити"), font(12.0), DIM(), Align::Max); }
                meter(ui, Rect::from_min_size(pos2(q.left(), q.top() + 21.0), vec2(q.width(), 4.0)), 1.0 - gone / total, if ok { GREEN() } else { WARN() });
            }
        }
        let two = columns(foot, 2, 10.0);
        if !live {
            if !paths.is_empty() { if button(ui, two[0], tr("Показати в папці"), Look::Plain) { self.show_paths(&paths); self.finish(ui.ctx()); return; } }
            if button(ui, if paths.is_empty() { foot } else { two[1] }, tr("Закрити"), Look::Main) { return self.finish(ui.ctx()); }
        }
        if !live && all.len() == 1 {
            // Коротке вікно: усе сталося, показувати хід нема чого.
            let mut h = Cut(k.top(48.0));
            tile(ui.painter(), h.left(42.0).with_max_y(h.0.top() + 42.0), if ok { Ic::Check } else { Ic::Close }, if ok { GREEN() } else { WARN() });
            h.left(11.0);
            line(ui, h.top(22.0), &what(&first.what), bold(15.0), TEXT(), Align::Min);
            line(ui, h.top(18.0), &if ok { let n = first.name.clone(); let z = { let t = first.took(); if t > 1 { format!("{} {}", size(first.total), tf("за {}", &[&left(t)])) } else { size(first.total) } }; if first.total == 0 { n } else if first.out { tf("Надіслано: {}, {}", &[&n, &z]) } else { tf("Отримано: {}, {}", &[&n, &z]) } } else { format!("{}: {}", first.name, if first.why.is_empty() { ended(first.state).to_string() } else { lang::msg(&first.why) }) }, font(12.5), if ok { DIM() } else { WARN() }, Align::Min);
            return;
        }
        let mut h = Cut(k.top(50.0));
        line(ui, h.top(22.0), &what(&first.what), bold(16.0), TEXT(), Align::Min);
        line(ui, h.top(18.0), &match (all.len(), first.total) { (_, 0) => String::new(), (1, t) => size(t), (n, t) => tf("{}, пристроїв: {}", &[&size(t), &n]) }, font(12.5), DIM(), Align::Min);
        let speed: f64 = all.iter().filter(|t| t.live()).map(|t| t.speed).sum();
        let (d, t) = all.iter().fold((0, 0), |a, t| (a.0 + if t.state == State::Done { t.total } else { t.done }, a.1 + t.total));
        let part = d as f32 / t.max(1) as f32;
        for (q, (a, b)) in columns(k.top(44.0), 3, 8.0).into_iter().zip([(if speed > 1.0 { tf("{}/с", &[&size(speed as u64)]) } else { "—".into() }, tr("швидкість")), (all.iter().filter_map(|t| t.left()).max().map_or("—".into(), left), tr("залишилось")), (format!("{:.0}%", part * 100.0), tr("готово"))]) {
            ui.painter().rect_filled(q, 10.0, PANEL());
            line(ui, Rect::from_center_size(q.center() - vec2(0.0, 8.0), vec2(q.width() - 8.0, 20.0)), &a, bold(15.0), TEXT(), Align::Center);
            line(ui, Rect::from_center_size(q.center() + vec2(0.0, 10.0), vec2(q.width() - 8.0, 16.0)), b, font(11.5), DIM(), Align::Center);
        }
        k.top(10.0);
        self.curve(ui, k.top(64.0));
        k.top(10.0);
        if live { k.bottom(10.0); }
        ui.painter().rect_filled(k.0, 10.0, PANEL());
        let area = k.0.shrink2(vec2(12.0, 0.0));
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, t) in all.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(area.width(), 64.0), Sense::hover());
                if i > 0 { ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE())); }
                let mut n = Cut(r.shrink2(vec2(0.0, 7.0)));
                let mut a = Cut(n.top(20.0));
                if t.live() && all.len() > 1 { if icon_button(ui, a.right(20.0), Ic::Close, tr("Скасувати для цього пристрою"), DIM()) { self.e.cancel(t.uid); } a.right(4.0); }
                let c = channel(t.via);
                let w = line(ui, a.0.with_min_x(a.0.right() - 150.0), c, font(12.0), DIM(), Align::Max);
                a.right(w + 5.0);
                if let Some(i) = via_icon(t.via) { icon(ui.painter(), Rect::from_center_size(a.right(15.0).center(), Vec2::splat(15.0)), i, DIM(), 1.3); }
                a.right(8.0);
                line(ui, a.0, &t.name, bold(13.0), TEXT(), Align::Min);
                n.top(4.0);
                let p = if t.state == State::Done { 1.0 } else { t.done as f32 / t.total.max(1) as f32 };
                meter(ui, n.top(6.0), p, match t.state { State::Active => BLUE(), State::Done => GREEN(), _ => OFF() });
                n.top(3.0);
                let bad = matches!(t.state, State::Failed | State::Rejected);
                if !t.code.is_empty() && t.state == State::Waiting { line(ui, n.0, &tf("Код {} має збігатися на обох екранах", &[&t.code]), bold(12.5), TEXT(), Align::Min); } else {
                    let w = if t.total > 0 { line(ui, n.0, &tf("{} з {}", &[&size(t.done), &size(t.total)]), font(12.0), DIM(), Align::Min) + 10.0 } else { 0.0 };
                    line(ui, n.0.with_min_x(n.0.left() + w), &if bad { lang::msg(&t.why) } else { status(t) }, font(12.0), if bad { WARN() } else { DIM() }, Align::Max);
                }
            }
        }));
        if !live { return; }
        let mine: Vec<_> = all.iter().filter(|t| t.can_pause()).collect();
        let still = !mine.is_empty() && mine.iter().all(|t| t.state == State::Paused);
        let b = if mine.is_empty() { two } else { columns(foot, 3, 8.0) };
        if button(ui, b[0], tr("Скасувати"), Look::Bad) { for t in all.iter().filter(|t| t.live()) { self.e.cancel(t.uid); } }
        if b.len() == 3 && button(ui, b[1], if still { tr("Продовжити") } else { tr("Пауза") }, Look::Ghost) { for t in &mine { self.e.pause(t.uid, !still); } }
        if button(ui, b[b.len() - 1], tr("Сховати"), Look::Main) || esc { self.progress = false; if self.view != View::Full { self.close(ui.ctx()); } }
    }
    fn curve(&self, ui: &Ui, r: Rect) {
        ui.painter().rect_filled(r, 10.0, PANEL());
        let r = r.shrink2(vec2(10.0, 9.0));
        if self.graph.len() < 2 { return; }
        let top = self.graph.iter().copied().fold(1.0f32, f32::max) * 1.1;
        let n = self.graph.len().max(20) as f32 - 1.0;
        let p: Vec<Pos2> = self.graph.iter().enumerate().map(|(i, v)| pos2(r.left() + r.width() * i as f32 / n, r.bottom() - r.height() * v / top)).collect();
        let mut m = Mesh::default();
        for q in &p { m.colored_vertex(*q, BLUE().gamma_multiply(0.30)); m.colored_vertex(pos2(q.x, r.bottom()), BLUE().gamma_multiply(0.04)); }
        for i in 0..p.len() as u32 - 1 { m.add_triangle(i * 2, i * 2 + 1, i * 2 + 2); m.add_triangle(i * 2 + 1, i * 2 + 2, i * 2 + 3); }
        ui.painter().add(Shape::mesh(m));
        ui.painter().add(Shape::line(p, Stroke::new(1.6_f32, BLUE())));
    }

    fn modals(&mut self, ui: &mut Ui, all: Rect) {
        let esc = ui.input(|i| i.key_pressed(Key::Escape));
        let mut m = std::mem::replace(&mut self.modal, Modal::None);
        let mut stay = !esc;
        let w = (all.width() - 24.0).min(440.0);
        let title = |ui: &Ui, k: &mut Cut, t: &str| { line(ui, k.top(26.0), t, bold(16.0), TEXT(), Align::Min); k.top(10.0); };
        match &mut m {
            Modal::None => return,
            Modal::Ip { text, busy, err } => { self.over(ui, all, vec2(w, 218.0), |a, ui, r| {
                let mut k = Cut(r.shrink(22.0));
                title(ui, &mut k, tr("Додати за IP"));
                let h = para(ui, k.0.min, k.0.width(), tr("Адресу видно на іншому пристрої у khort, унизу ліворуч."), font(13.0), DIM());
                k.top(h + 10.0);
                let q = field(ui, k.top(38.0), text, "192.168.1.20");
                if !*busy && text.is_empty() { q.request_focus(); }
                let go = q.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                line(ui, k.top(24.0), if *busy { tr("Під'єднуюсь…") } else { err }, font(13.0), if *busy { DIM() } else { WARN() }, Align::Min);
                let two = columns(k.bottom(MB), 2, 10.0);
                if (button_z(ui, two[1], tr("Додати"), Look::Main, !*busy && !text.trim().is_empty(), 14.0) || go) && !*busy { *busy = true; err.clear(); let (e, t) = (a.e.clone(), text.clone()); a.job(ui.ctx(), move || Some(Msg::Ip(e.add_ip(&t)))); }
                if button(ui, two[0], tr("Скасувати"), Look::Ghost) { stay = false; }
            }); }
            Modal::Text(t, to) => { self.over(ui, all, vec2(w, 330.0), |a, ui, r| {
                let mut k = Cut(r.shrink(18.0));
                title(ui, &mut k, tr("Надіслати текст"));
                let two = columns(k.bottom(MB), 2, 10.0);
                k.bottom(12.0);
                let mut n = ui.new_child(UiBuilder::new().max_rect(k.0));
                ScrollArea::vertical().show(&mut n, |ui| { let q = ui.add_sized(k.0.size(), TextEdit::multiline(t).font(font(14.0)).text_color(TEXT()).margin(Margin::same(11)).background_color(PANEL())); if t.is_empty() { q.request_focus(); } });
                if button_z(ui, two[1], tr("Надіслати"), Look::Main, !t.trim().is_empty(), 14.0) { let p = Payload::Text(std::mem::take(t)); a.step = Step::Home; a.pre.clear(); a.send(to, p); stay = false; }
                if button(ui, two[0], tr("Скасувати"), Look::Ghost) { stay = false; }
            }); }
            Modal::Spot(s) => { self.over(ui, all, vec2(w, 300.0), |a, ui, r| {
                let mut k = Cut(r.shrink(22.0));
                title(ui, &mut k, tr("Точка доступу"));
                let b = k.bottom(MB);
                match s {
                    None => { line(ui, k.top(24.0), tr("Вмикаю…"), font(14.0), DIM(), Align::Min); }
                    Some(Err(())) => { para(ui, k.0.min, k.0.width(), tr("Не вдалося ввімкнути. Перевірте, що Wi-Fi увімкнено й адаптер підтримує Wi-Fi Direct."), font(14.0), WARN()); }
                    Some(Ok(p)) => {
                        let h = para(ui, k.0.min, k.0.width(), tr("На іншому пристрої під'єднайтеся до цієї мережі Wi-Fi. Пристрій з'явиться у списку сам."), font(14.0), DIM());
                        k.top(h + 14.0);
                        for (t, v) in [(tr("Мережа"), &p.ssid), (tr("Пароль"), &p.pass)] {
                            let mut n = Cut(k.top(44.0));
                            line(ui, n.left(90.0), t, font(14.0), DIM(), Align::Min);
                            if button_z(ui, n.right(110.0).shrink2(vec2(0.0, 5.0)), tr("Скопіювати"), Look::Plain, true, 13.0) { clipboard(v); a.say(tr("Скопійовано")); }
                            line(ui, n.0, v, bold(17.0), TEXT(), Align::Min);
                        }
                        let _ = &p.keep;
                    }
                }
                if button(ui, b, if matches!(s, Some(Ok(_))) { tr("Вимкнути й закрити") } else { tr("Закрити") }, Look::Main) { stay = false; }
            }); }
            Modal::Edit(id, name, alias, g) => { self.over(ui, all, vec2(w, 246.0), |a, ui, r| {
                let mut k = Cut(r.shrink(20.0));
                title(ui, &mut k, tr("Назва й група"));
                line(ui, k.top(18.0), tr("Назва на цьому ПК"), font(12.5), DIM(), Align::Min);
                field(ui, k.top(36.0), alias, name);
                k.top(8.0);
                line(ui, k.top(18.0), tr("Група: їй можна надіслати одним клацанням"), font(12.5), DIM(), Align::Min);
                field(ui, k.top(36.0), g, tr("Наприклад, Майстерня"));
                let two = columns(k.bottom(MB), 2, 10.0);
                if button(ui, two[0], tr("Скасувати"), Look::Ghost) { stay = false; }
                if button(ui, two[1], tr("Зберегти"), Look::Main) { let cut = |s: &str| s.trim().chars().take(40).collect::<String>(); let (n, v) = (cut(alias), cut(g)); a.e.edit(*id, name, |k| { k.alias = if n == k.name { String::new() } else { n }; k.group = v; }); a.devices_at = None; stay = false; }
            }); }
            Modal::Forget(id, name) => { self.over(ui, all, vec2(w, 166.0), |a, ui, r| {
                let mut k = Cut(r.shrink(20.0));
                title(ui, &mut k, &tf("Забути «{}»?", &[&name]));
                para(ui, k.0.min, k.0.width(), tr("Довіра, назва й група зникнуть. Щоб довіряти знову, доведеться ще раз звірити код."), font(13.0), DIM());
                let two = columns(k.bottom(MB), 2, 10.0);
                if button(ui, two[0], tr("Скасувати"), Look::Ghost) { stay = false; }
                if button(ui, two[1], tr("Забути"), Look::Bad) { a.e.forget(*id); a.devices_at = None; if a.pre.contains(id) { a.home(); } stay = false; }
            }); }
            Modal::Stranger(to, p, id, name) => { self.over(ui, all, vec2(w, 236.0), |a, ui, r| {
                let mut k = Cut(r.shrink(20.0));
                title(ui, &mut k, &tf("«{}» ще не довірений", &[&name]));
                para(ui, k.0.min, k.0.width(), tr("Назву може вигадати будь-хто. Звірте код, щоб файли точно дійшли туди, куди треба. Це робиться один раз."), font(13.0), DIM());
                let two = columns(k.bottom(MB), 2, 10.0);
                k.bottom(8.0);
                if button(ui, two[0], tr("Скасувати"), Look::Ghost) { stay = false; }
                if button(ui, two[1], tr("Надіслати так"), Look::Plain) { a.met.insert(*id); let (t, p) = (to.clone(), p.clone()); a.send(&t, p); stay = false; }
                let local = a.devices.iter().any(|d| d.id == *id && d.localsend);
                if button_z(ui, k.bottom(MB + 2.0), if local { tr("LocalSend не вміє звіряти код") } else { tr("Звірити код і надіслати") }, Look::Main, !local, 14.0) { a.then = Some((*id, to.clone(), p.clone())); a.e.pair(*id); stay = false; }
            }); }
            Modal::Metered(to, p, z) => { self.over(ui, all, vec2(w, 176.0), |a, ui, r| {
                let mut k = Cut(r.shrink(20.0));
                title(ui, &mut k, tr("Лімітний інтернет"));
                para(ui, k.0.min, k.0.width(), &tf("Пристрій доступний лише через інтернет, а Windows позначила це з'єднання як лімітне. Буде використано {}.", &[&size(*z)]), font(13.0), DIM());
                let two = columns(k.bottom(MB), 2, 10.0);
                if button(ui, two[0], tr("Скасувати"), Look::Ghost) { stay = false; }
                if button(ui, two[1], tr("Усе одно надіслати"), Look::Main) { let (t, p) = (to.clone(), p.clone()); a.send_now(&t, p); stay = false; }
            }); }
            Modal::Check(id, name, s) => { self.over(ui, all, vec2(w, 330.0), |a, ui, r| {
                let mut k = Cut(r.shrink(20.0));
                title(ui, &mut k, tr("Перевірка зв'язку"));
                let two = columns(k.bottom(MB), 2, 10.0);
                k.bottom(10.0);
                match &*s {
                    None => { line(ui, k.top(24.0), &tf("Перевіряю: {}", &[&name]), font(14.0), DIM(), Align::Min); k.top(10.0); wait_bar(ui, k.top(4.0)); }
                    Some(v) => {
                        for (ok, t) in &v.rows {
                            let mut n = Cut(k.top(30.0));
                            let c = n.left(18.0).center();
                            match ok { Some(true) => icon(ui.painter(), Rect::from_center_size(c, Vec2::splat(17.0)), Ic::Check, GREEN(), 2.4), Some(false) => icon(ui.painter(), Rect::from_center_size(c, Vec2::splat(15.0)), Ic::Close, WARN(), 2.4), None => dot(ui.painter(), c, OFF()) }
                            n.left(10.0);
                            line(ui, n.0, t, font(14.0), TEXT(), Align::Min);
                        }
                        k.top(8.0);
                        para(ui, k.0.min, k.0.width(), &v.tip, font(13.0), DIM());
                    }
                }
                let wall = s.as_ref().is_some_and(|s| s.wall) && !cfg!(mobile);
                if button(ui, two[0], tr("Закрити"), Look::Ghost) { stay = false; }
                if button_z(ui, two[1], if wall { tr("Дозволити") } else { tr("Ще раз") }, Look::Main, s.is_some(), 14.0) { if wall { a.firewall(); stay = false; } else { *s = None; a.look_into(ui.ctx(), *id); } }
            }); }
            Modal::Clear => { self.over(ui, all, vec2(w, 170.0), |a, ui, r| {
                let mut k = Cut(r.shrink(22.0));
                title(ui, &mut k, tr("Очистити історію?"));
                para(ui, k.0.min, k.0.width(), tr("Самі файли залишаться."), font(14.0), DIM());
                let two = columns(k.bottom(MB), 2, 10.0);
                if button(ui, two[1], tr("Очистити"), Look::Bad) { a.e.clear_history(); a.log_at = None; stay = false; }
                if button(ui, two[0], tr("Скасувати"), Look::Ghost) { stay = false; }
            }); }
            Modal::Log => { let z = vec2((all.width() - 80.0).min(860.0), (all.height() - 80.0).min(560.0)); self.over(ui, all, z, |a, ui, r| {
                let mut k = Cut(r.shrink(22.0));
                title(ui, &mut k, tr("Журнал з'єднань"));
                let b = k.bottom(MB);
                k.bottom(12.0);
                let mut s = String::new();
                for q in &a.log { let (t, d) = clock(q.time); s += &format!("{} {t}  {}  {}  {}  id {}  {}  {}/{}  {}\n", day(d), if q.out { "→" } else { "←" }, who(&q.name), channel(q.via), &q.id[..12.min(q.id.len())], ended(q.state), size(q.done), size(q.bytes), lang::msg(&q.why)); }
                if s.is_empty() { s = tr("Поки порожньо").into(); }
                let mut n = ui.new_child(UiBuilder::new().max_rect(k.0));
                ScrollArea::both().auto_shrink(false).show(&mut n, |ui| ui.add(Label::new(RichText::new(&s).size(13.0).color(TEXT())).extend().selectable(true)));
                let two = columns(b, 3, 10.0);
                if button(ui, two[0], tr("Скопіювати"), Look::Plain) { clipboard(&s); a.say(tr("Скопійовано")); }
                if button(ui, two[1], tr("Зберегти для Excel"), Look::Plain) { let t = csv(&a.log); a.job(ui.ctx(), move || { let p = rfd::FileDialog::new().set_file_name("khort.csv").save_file()?; Some(Msg::Note(match std::fs::write(&p, t) { Ok(()) => tr("Збережено").into(), Err(e) => e.to_string() })) }); }
                if button(ui, two[2], tr("Закрити"), Look::Main) { stay = false; }
            }); }
            Modal::Report(t, fell) => {
                if t.is_empty() { *t = self.report(ui.ctx()); }
                let z = vec2(w.max((all.width() - 80.0).min(560.0)), (all.height() - 60.0).min(480.0));
                self.over(ui, all, z, |a, ui, r| {
                    let mut k = Cut(r.shrink(22.0));
                    title(ui, &mut k, if *fell { tr("Минулого разу в khort сталася помилка") } else { tr("Звіт про помилку") });
                    let h = para(ui, k.0.min, k.0.width(), tr("Тут немає назв, адрес, паролів і ключів. Сам він нікуди не йде: скопіюйте й надішліть, кому вирішите."), font(13.0), DIM());
                    k.top(h + 10.0);
                    let b = k.bottom(MB);
                    k.bottom(12.0);
                    ui.painter().rect_filled(k.0, 10.0, PANEL());
                    let mut n = ui.new_child(UiBuilder::new().max_rect(k.0.shrink(10.0)));
                    ScrollArea::both().auto_shrink(false).show(&mut n, |ui| ui.add(Label::new(RichText::new(t.as_str()).size(12.5).color(TEXT())).extend().selectable(true)));
                    let two = columns(b, 3, 10.0);
                    if button(ui, two[0], tr("Закрити"), Look::Ghost) { stay = false; }
                    if button(ui, two[1], "GitHub", Look::Plain) { clipboard(t); browse(&format!("{PAGE}/issues/new")); a.say(tr("Звіт скопійовано, вставте його на сторінці")); }
                    if button(ui, two[2], tr("Скопіювати"), Look::Main) { clipboard(t); a.say(tr("Скопійовано")); }
                });
                // Показали один раз: далі не нагадуємо.
                if *fell && !stay { crate::report::forget(); }
            }
            Modal::Back(v) => { self.over(ui, all, vec2(w, 206.0), |a, ui, r| {
                let mut k = Cut(r.shrink(20.0));
                title(ui, &mut k, &tf("Повернути версію {}?", &[v]));
                para(ui, k.0.min, k.0.width(), tr("khort закриється й відкриється в попередній версії. Налаштування, довірені й історія лишаться. Самостійне оновлення вимкнеться, щоб нова не повернулась одразу."), font(13.0), DIM());
                let two = columns(k.bottom(MB), 2, 10.0);
                if button(ui, two[0], tr("Скасувати"), Look::Ghost) { stay = false; }
                if button(ui, two[1], tr("Повернути"), Look::Main) {
                    stay = false;
                    #[cfg(windows)]
                    if a.e.busy() { a.say(tr("Спершу дочекайтеся кінця передач")); } else if crate::win::go_back() { a.set.update_auto = false; a.save(); a.sh.push(Cmd::Quit); } else { a.say(tr("Не вдалося повернути попередню версію")); }
                    #[cfg(not(windows))]
                    let _ = a;
                }
            }); }
            Modal::News => { let tall: f32 = news().map(|n| ui.painter().layout(format!("• {n}"), font(13.0), TEXT(), w - 44.0).size().y + 6.0).sum(); self.over(ui, all, vec2(w, tall + 98.0 + MB), |_, ui, r| {
                let mut k = Cut(r.shrink(22.0));
                title(ui, &mut k, &tf("Що нового в khort {}", &[&VERSION]));
                let b = k.bottom(MB);
                k.bottom(12.0);
                // Не вмістилось на низькому екрані: гортається.
                ui.scope_builder(UiBuilder::new().max_rect(k.0.with_max_x(k.0.right() + 8.0)), |ui| ScrollArea::vertical().auto_shrink(false).show(ui, |ui| { ui.spacing_mut().item_spacing.y = 6.0; for n in news() { ui.set_max_width(w - 44.0); ui.add(Label::new(RichText::new(format!("• {n}")).size(13.0).color(TEXT())).wrap()); } }));
                if button(ui, b, tr("Зрозуміло"), Look::Main) { stay = false; }
            }); }
        }
        // Дія всередині вікна могла вже відкрити інше.
        if stay && matches!(self.modal, Modal::None) { self.modal = m; }
    }
}
/// Журнал для Excel. Назви приходять з мережі, тож формулою жодна клітинка стати не повинна.
fn csv(v: &[Record]) -> String {
    let q = |s: &str| { let s = if s.trim_start().starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.into() }; format!("\"{}\"", s.replace('"', "\"\"")) };
    let mut o = String::from("\u{feff}");
    o += &[tr("День"), tr("Час"), tr("Напрям"), tr("Пристрій"), "id", tr("Канал"), tr("Що"), tr("Байтів"), tr("Стан"), tr("Чому")].map(|s| q(s)).join(";");
    for r in v {
        let (t, d) = clock(r.time);
        o += "\r\n";
        o += &[day(d), t, (if r.out { tr("Надіслано") } else { tr("Отримано") }).into(), who(&r.name), r.id.clone(), channel(r.via).into(), if r.text.is_some() { tr("Текст").into() } else { what(&r.what) }, r.done.to_string(), ended(r.state).into(), lang::msg(&r.why)].map(|s| q(&s)).join(";");
    }
    o
}
/// Скільки ще діє довіра: «3 дні», «5 год».
fn span(s: u64) -> String { if s >= 86400 { tf("{} дн.", &[&s.div_ceil(86400)]) } else { tf("{} год", &[&s.div_ceil(3600).max(1)]) } }
/// Перед кожним випуском оновити `assets/news.txt`: звідти ж беруться слова для GitHub і для оновлення.
fn news() -> impl Iterator<Item = &'static str> { let l = if lang::english() { "en " } else { "uk " }; include_str!("../../assets/news.txt").lines().filter_map(move |x| x.strip_prefix(l)) }
const PAGE: &str = "https://github.com/bygatodev/khort";
fn browse(url: &str) {
    #[cfg(windows)]
    crate::win::browse(url);
    #[cfg(desk)]
    crate::nix::browse(url);
    #[cfg(mobile)]
    crate::droid::browse(url);
}

fn kind(name: &str) -> Ic { let n = name.to_lowercase(); if ["телефон", "phone", "pixel", "galaxy", "redmi", "xiaomi", "poco", "oneplus", "huawei", "honor", "android"].iter().any(|w| n.contains(w)) { Ic::Phone } else if ["ноут", "laptop", "notebook", "book", "dell", "thinkpad", "ideapad"].iter().any(|w| n.contains(w)) { Ic::Laptop } else { Ic::Pc } }
/// Хто надіслав: у браузера назви немає.
pub fn who(n: &str) -> String { if n == "\u{2}web" { tr("Браузер").into() } else { n.into() } }
fn title_of(q: &Record) -> String { match &q.text { Some(t) => t.chars().take(120).collect::<String>().trim().replace(['\n', '\r'], " "), None => what(&q.what) } }
fn status(t: &Transfer) -> String {
    match t.state {
        State::Waiting => tr("Чекає на дозвіл").into(),
        State::Paused => if t.theirs { tr("На іншому пристрої натиснули паузу").into() } else { tr("Пауза").into() },
        State::Broken => if t.why.is_empty() { tr("Зв'язок обірвався, продовжиться сам").into() } else { lang::msg(&t.why) },
        State::Active if t.done >= t.total => tr("Перевіряю").into(),
        State::Active => if t.speed > 1.0 { tf("{}/с", &[&size(t.speed as u64)]) } else { String::new() },
        s => ended(s).into(),
    }
}
fn ended(s: State) -> &'static str {
    match s { State::Done => tr("Готово"), State::Rejected => tr("Відхилено"), State::Cancelled => tr("Скасовано"), State::Failed => tr("Не вдалося"), State::Queued => tr("У черзі"), _ => "" }
}
fn meter(ui: &Ui, r: Rect, p: f32, col: Color32) {
    let z = r.height() / 2.0;
    ui.painter().rect_filled(r, z, RIM());
    let w = r.width() * p.clamp(0.0, 1.0);
    if w > 1.0 { ui.painter().rect_filled(r.with_max_x(r.left() + w.max(r.height())), z, col); }
}
/// Смужка, що бігає, поки тривалість невідома.
fn wait_bar(ui: &Ui, r: Rect) {
    ui.painter().rect_filled(r, 2.0, RIM());
    let t = ui.input(|i| i.time) as f32 * 0.7 % 1.0;
    let w = r.width() * 0.3;
    let x = r.left() - w + (r.width() + w) * t;
    ui.painter().rect_filled(Rect::from_min_max(pos2(x.max(r.left()), r.top()), pos2((x + w).min(r.right()), r.bottom())), 2.0, BLUE());
    ui.ctx().request_repaint_after(Duration::from_millis(30));
}
/// Краї, за які тягнуть вікно. Верхній кут поруч із хрестиком вужчий, щоб не заважав його натиснути.
#[cfg(not(mobile))]
fn edges(ui: &Ui, r: Rect) {
    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) { return; }
    use viewport::ResizeDirection as D;
    // Смуги не заходять у кути: інакше кут тягнув би лише в один бік.
    let (e, s) = (5.0, 12.0);
    for (i, (q, d, cur)) in [
        (Rect::from_min_max(pos2(r.min.x, r.min.y + s), pos2(r.min.x + e, r.max.y - s)), D::West, CursorIcon::ResizeHorizontal), (Rect::from_min_max(pos2(r.max.x - e, r.min.y + s), pos2(r.max.x, r.max.y - s)), D::East, CursorIcon::ResizeHorizontal),
        (Rect::from_min_max(pos2(r.min.x + s, r.min.y), pos2(r.max.x - s, r.min.y + 3.0)), D::North, CursorIcon::ResizeVertical), (Rect::from_min_max(pos2(r.min.x + s, r.max.y - e), pos2(r.max.x - s, r.max.y)), D::South, CursorIcon::ResizeVertical),
        (Rect::from_min_max(r.max - Vec2::splat(12.0), r.max), D::SouthEast, CursorIcon::ResizeNwSe), (Rect::from_min_max(pos2(r.min.x, r.max.y - 12.0), pos2(r.min.x + 12.0, r.max.y)), D::SouthWest, CursorIcon::ResizeNeSw),
        (Rect::from_min_max(r.min, r.min + Vec2::splat(12.0)), D::NorthWest, CursorIcon::ResizeNwSe), (Rect::from_min_max(pos2(r.max.x - 7.0, r.min.y), pos2(r.max.x, r.min.y + 7.0)), D::NorthEast, CursorIcon::ResizeNeSw),
    ].into_iter().enumerate() {
        let q = ui.interact(q, ui.id().with(("edge", i)), Sense::drag());
        if q.hovered() { ui.ctx().set_cursor_icon(cur); }
        if q.drag_started() { ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(d)); }
    }
}
fn check(ui: &Ui, b: Rect, on: bool) {
    ui.painter().rect(b, 5.0, if on { LIGHT() } else { Color32::TRANSPARENT }, Stroke::new(1.5_f32, if on { LIGHT() } else { EDGE() }), StrokeKind::Inside);
    if on { icon(ui.painter(), b.shrink(2.5), Ic::Check, INK(), 1.8); }
}
fn code_card(ui: &Ui, r: Rect, code: &str, sub: &str) {
    ui.painter().rect_filled(r, 10.0, RAISED());
    line(ui, Rect::from_center_size(r.center() - vec2(0.0, if sub.is_empty() { 0.0 } else { 9.0 }), vec2(r.width(), 40.0)), code, bold(if sub.is_empty() { 32.0 } else { 26.0 }), TEXT(), Align::Center);
    line(ui, Rect::from_center_size(r.center() + vec2(0.0, 18.0), vec2(r.width() - 16.0, 18.0)), sub, font(12.0), DIM(), Align::Center);
}
/// Кілька варіантів в одному ряду.
fn segment(ui: &Ui, r: Rect, id: impl std::hash::Hash, now: usize, all: &[&str]) -> Option<usize> {
    let mut out = None;
    let id = ui.id().with(id);
    ui.painter().rect_filled(r, 9.0, RAISED());
    for (i, q) in columns(r.shrink(3.0), all.len(), 2.0).into_iter().enumerate() {
        let a = ui.interact(q, id.with(i), Sense::click());
        if i == now || a.hovered() { ui.painter().rect_filled(q, 7.0, if i == now { HOVER() } else { SOFT() }); }
        line(ui, q.shrink2(vec2(4.0, 0.0)), all[i], if i == now { bold(12.5) } else { font(12.5) }, if i == now { TEXT() } else { DIM() }, Align::Center);
        focus(ui, &a);
        if a.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        if a.clicked() { out = Some(i); }
    }
    out
}
/// Нове сполучення: щонайменше одна з Ctrl, Alt і літера, цифра або F-клавіша. Backspace прибирає.
fn captured(ctx: &Context) -> Option<String> {
    ctx.input(|i| i.events.iter().find_map(|e| {
        let Event::Key { key, physical_key, pressed: true, modifiers: m, .. } = e else { return None };
        let k = physical_key.unwrap_or(*key);
        if k == Key::Backspace || k == Key::Delete { return Some(String::new()); }
        let n = k.name();
        let f = n.len() > 1 && n.starts_with('F') && n[1..].parse::<u8>().is_ok();
        if !(n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() || f) || !(m.ctrl || m.alt || f) { return None; }
        Some([(m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")].iter().filter(|x| x.0).map(|x| x.1).collect::<String>() + n)
    }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_and_sizes() {
        assert_eq!(day(20000), "04.10.2024");
        assert_eq!(day(19782), "29.02.2024");
        lang::set("uk");
        assert_eq!(size(1_840_000_000), "1,8 ГБ");
        assert_eq!(size(999), "999 Б");
        assert_eq!((left(6), left(3725)), ("0:06".into(), "1:02:05".into()));
    }
}
