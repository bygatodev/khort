//! Екрани «кому, що, отримати». Одні й ті самі рядки й кнопки для великого вікна, малого вікна та телефона.
use super::*;


/// На якому кроці людина.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step { Home, What, Get, Add, Web, #[cfg(mobile)] Hist, #[cfg(mobile)] Set, #[cfg(mobile)] Chat }
#[derive(Clone, PartialEq)]
enum Do { Send, Wake, Meet, Cancel(Vec<u64>), Drop(Vec<u64>), Again(u64) }
/// Що написати в рядку пристрою й що робить його кнопка.
struct Now { sub: String, dot: Color32, dim: bool, act: Option<(&'static str, Do)>, part: Option<f32>, bad: bool }
fn hand(ui: &Ui, q: &Response) { focus(ui, q); if q.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); } }
/// Велика кнопка зі значком.
pub fn big(ui: &Ui, r: Rect, k: Option<Ic>, s: &str, main: bool, z: f32) -> bool {
    let q = ui.interact(r, ui.id().with(("big", s)), Sense::click());
    let (fill, ink) = if main { (if q.hovered() { HOT() } else { LIGHT() }, INK()) } else { (if q.hovered() { SOFT() } else { PANEL() }, TEXT()) };
    ui.painter().rect(r, 10.0, fill, if main { Stroke::NONE } else { Stroke::new(1.0_f32, EDGE()) }, StrokeKind::Inside);
    let w = ui.painter().layout_no_wrap(s.into(), bold(z), ink).size().x;
    let i = if k.is_some() { z * 1.25 + z * 0.55 } else { 0.0 };
    let x = r.center().x - (w + i) / 2.0;
    if let Some(k) = k { icon(ui.painter(), Rect::from_center_size(pos2(x + z * 0.62, r.center().y), Vec2::splat(z * 1.25)), k, ink, 2.0); }
    line(ui, Rect::from_min_max(pos2(x + i, r.top()), r.max), s, bold(z), ink, Align::Min);
    hand(ui, &q);
    q.clicked()
}
/// Рядок зі значком і підписом: «Файли», «Папка», «Новий пристрій».
fn choice(ui: &Ui, r: Rect, k: Ic, s: &str, edge: bool, z: f32) -> bool {
    let q = ui.interact(r, ui.id().with(("choice", s)), Sense::click());
    ui.painter().rect(r, 10.0, if q.hovered() { SOFT() } else if edge { Color32::TRANSPARENT } else { PANEL() }, if edge { Stroke::new(1.0_f32, EDGE()) } else { Stroke::NONE }, StrokeKind::Inside);
    let mut n = Cut(r.shrink2(vec2(z * 0.9, 0.0)));
    icon(ui.painter(), Rect::from_center_size(n.left(z * 1.4).center(), Vec2::splat(z * 1.4)), k, TEXT(), 1.8);
    n.left(z * 0.75);
    line(ui, n.0, s, bold(z), TEXT(), Align::Min);
    hand(ui, &q);
    q.clicked()
}
/// Невеликий перемикач із підписом ліворуч від нього. Повертає true, коли його торкнулись.
fn toggle(ui: &Ui, r: Rect, id: Id, s: &str, on: bool, z: f32) -> bool {
    let q = ui.interact(r, id, Sense::click());
    let b = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(36.0, 20.0));
    knob(ui, b, on);
    line(ui, r.with_max_x(b.left() - z * 0.6), s, font(z * 0.86), if q.hovered() { TEXT() } else { DIM() }, Align::Max);
    hand(ui, &q);
    q.clicked()
}
/// «Чат» і скільки там непрочитаних.
fn chat_button(ui: &Ui, r: Rect, id: Id, n: usize, z: f32) -> bool { lined(ui, r, id, Ic::Text, tr("Чат"), n, z) }
fn lined(ui: &Ui, r: Rect, id: Id, k: Ic, s: &str, n: usize, z: f32) -> bool {
    let q = ui.interact(r, id, Sense::click());
    ui.painter().rect(r, 8.0, if q.hovered() { SOFT() } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, EDGE()), StrokeKind::Inside);
    let w = ui.painter().layout_no_wrap(s.into(), bold(z * 0.88), TEXT()).size().x;
    let more = if n > 0 { z * 1.75 } else { 0.0 };
    let x = r.center().x - (z * 1.6 + w + more) / 2.0;
    icon(ui.painter(), Rect::from_center_size(pos2(x + z * 0.55, r.center().y), Vec2::splat(z * 1.15)), k, TEXT(), 1.8);
    line(ui, Rect::from_min_max(pos2(x + z * 1.6, r.top()), pos2(x + z * 1.6 + w + 2.0, r.bottom())), s, bold(z * 0.88), TEXT(), Align::Min);
    if n > 0 {
        let c = pos2(x + z * 1.6 + w + z * 1.05, r.center().y);
        ui.painter().circle_filled(c, z * 0.68, LIGHT());
        line(ui, Rect::from_center_size(c, Vec2::splat(z * 1.6)), &if n > 9 { "9+".to_string() } else { n.to_string() }, bold(z * 0.74), INK(), Align::Center);
    }
    hand(ui, &q);
    q.clicked()
}
/// «Надіслати на 2 пристрої».
fn to_many(n: usize) -> String {
    let (a, b) = (n % 10, n % 100);
    tf(if a == 1 && b != 11 { "Надіслати на {} пристрій" } else if (2..5).contains(&a) && !(12..15).contains(&b) { "Надіслати на {} пристрої" } else { "Надіслати на {} пристроїв" }, &[&n])
}
fn short(s: &str, n: usize) -> String { if s.chars().count() <= n { s.into() } else { s.chars().take(n - 1).collect::<String>().trim_end().to_string() + "…" } }
pub fn kind_of(d: &Device) -> Ic { match d.kind.as_str() { "phone" => Ic::Phone, "laptop" => Ic::Laptop, _ => kind(&d.name) } }
pub(super) fn qr(ui: &Ui, r: Rect, s: &str) {
    ui.painter().rect_filled(r, 10.0, Color32::WHITE);
    let Ok(q) = qrcodegen::QrCode::encode_text(s, qrcodegen::QrCodeEcc::Low) else { return };
    let n = q.size();
    let z = (r.width() - 28.0) / n as f32;
    let o = r.min + Vec2::splat(14.0);
    for y in 0..n { let mut x = 0; while x < n { let a = x; while x < n && q.get_module(x, y) { x += 1; } if x > a { ui.painter().rect_filled(Rect::from_min_max(o + vec2(a as f32, y as f32) * z, o + vec2(x as f32, y as f32 + 1.0) * z).expand(0.15), 0.0, Color32::BLACK); } x += 1; } }
}
fn pack(p: &Payload, z: Option<u64>) -> (Ic, String) {
    match p {
        Payload::Files(v) => { let n = v[0].file_name().unwrap_or_default().to_string_lossy().into_owned(); (if v.len() == 1 && v[0].is_dir() { Ic::Folder } else { Ic::File }, { let w = what(&if v.len() > 1 { format!("{n}\u{1}{}", v.len()) } else { n }); match z { Some(z) => format!("{w}, {}", size(z)), None => format!("{w}, …") } }) }
        Payload::Text(_) => (Ic::Text, tr("Текст").into()),
        Payload::Clip(_) => (Ic::Copy, tr("Скопійоване").into()),
    }
}

impl App {
    fn now(&self, d: &Device) -> Now {
        let choosing = self.ready.is_some();
        let live: Vec<_> = self.e.transfers().into_iter().filter(|t| t.id == d.id && (t.live() || t.ended.is_some_and(|e| e.elapsed().as_secs() < if t.state == State::Done { 8 } else { 30 }))).collect();
        let dot = if d.online() { GREEN() } else { OFF() };
        let base = Now { sub: String::new(), dot, dim: false, act: None, part: None, bad: false };
        let run: Vec<_> = live.iter().filter(|t| t.live()).collect();
        if let (Some(t), false) = (run.first(), choosing) {
            let (a, b) = run.iter().fold((0, 0), |s, t| (s.0 + t.done, s.1 + t.total));
            let p = a as f32 / b.max(1) as f32;
            let sub = match t.state {
                State::Waiting if !t.code.is_empty() => tf("Код {} має збігатися на обох екранах", &[&t.code]),
                State::Active if t.done < t.total => { let s = format!("{:.0}%", p * 100.0); match t.left() { Some(x) => tf("{}, ще {}", &[&s, &left(x)]), None => s } }
                _ => status(t),
            };
            return Now { sub, act: Some((tr("Скасувати"), Do::Cancel(run.iter().map(|t| t.uid).collect()))), part: Some(p), ..base };
        }
        if let (Some(t), false) = (live.last(), choosing) {
            let ok = t.state == State::Done;
            let sub = if ok { tf(if t.out { "Надіслано: {}" } else { "Отримано: {}" }, &[&what(&t.what)]) } else if t.why.is_empty() { ended(t.state).into() } else { lang::msg(&t.why) };
            let act = if ok || !t.out || !matches!(t.state, State::Failed | State::Rejected) { None } else { Some((tr("Ще раз"), Do::Again(t.uid))) };
            return Now { sub, act: act.or(if d.online() { Some((tr("Надіслати"), Do::Send)) } else { None }), bad: matches!(t.state, State::Failed | State::Rejected), ..base };
        }
        let queue: Vec<_> = self.e.queued().into_iter().filter(|q| q.3 == d.id.to_string()).map(|q| q.0).collect();
        if !queue.is_empty() && !choosing { return Now { sub: tr("Надішлю, щойно з'явиться").into(), dim: true, act: Some((tr("Скасувати"), Do::Drop(queue))), ..base }; }
        if !d.trusted && d.online() && d.addrs.is_empty() && !d.localsend { return Now { sub: tr("Новий, поруч").into(), act: Some((tr("З'єднатися"), Do::Meet)), ..base }; }
        if d.online() {
            let near = matches!(d.via, Some(Channel::Direct | Channel::Bluetooth));
            let sub = if d.localsend { "LocalSend".into() } else if !d.trusted { tr("Новий").into() } else { let s = if near { tr("Поруч").to_string() } else { format!("{}, {}", tr("На зв'язку"), channel(d.via)) }; if d.until > 0 { tf("{}, довіра ще {}", &[&s, &span(d.until.saturating_sub(now()))]) } else { s } };
            return Now { sub, act: Some(if d.trusted || d.localsend || choosing { (tr("Надіслати"), Do::Send) } else { (tr("Довіряти"), Do::Meet) }), ..base };
        }
        if choosing || self.pre.contains(&d.id) { return Now { sub: tr("Вимкнений, отримає пізніше").into(), act: Some((tr("Надіслати"), Do::Send)), ..base }; }
        let sub = if d.last > 0 { tf("Вимкнений, був {}", &[&when(d.last)]) } else { tr("Вимкнений").into() };
        Now { sub, dim: true, act: (!d.mac.is_empty()).then(|| (tr("Увімкнути"), Do::Wake)), ..base }
    }
    fn act(&mut self, d: &Device, what: Do) {
        match what {
            Do::Send => self.begin(&[d.id]),
            Do::Wake => { let ok = self.e.wake_up(d.id); self.say(if ok { tr("Сигнал пробудження надіслано. ПК може вмикатися до хвилини") } else { tr("Не вдалося надіслати сигнал пробудження") }); }
            Do::Meet => self.meet_with(d.id),
            Do::Cancel(v) => for u in v { self.e.cancel(u); },
            Do::Drop(v) => for u in v { self.e.unqueue(u); },
            Do::Again(u) => { let r = self.e.transfers().into_iter().find(|t| t.uid == u); if let Some(r) = r.and_then(|t| self.log.iter().find(|q| q.out && q.id == t.id.to_string() && q.what == t.what).cloned()) { let v = self.e.again(&r); self.follow(v); } }
        }
    }
    pub(super) fn meet_with(&mut self, id: DeviceId) { if !self.e.pair(id) { self.say(tr("Пристрій зник із мережі. Спробуйте ще раз")); } }
    /// Готове йде одразу, інакше спершу питаємо, що надіслати.
    pub(super) fn begin(&mut self, to: &[DeviceId]) {
        if let Some(p) = self.ready.take() { self.step = Step::Home; return self.send(to, p); }
        self.pre = to.to_vec();
        self.step = Step::What;
    }
    /// Вибрати пристрій або зняти вибір.
    fn mark(&mut self, id: DeviceId) { if let Some(i) = self.pre.iter().position(|x| *x == id) { self.pre.remove(i); } else { self.pre.push(id); } }
    /// Напис головної кнопки: одразу видно, кому піде.
    fn send_word(&self) -> String {
        match &self.pre[..] { [] => tr("Надіслати").into(), [id] => self.devices.iter().find(|d| d.id == *id).map_or_else(|| tr("Надіслати").into(), |d| tf("Надіслати на {}", &[&short(&d.name, 16)])), v => to_many(v.len()) }
    }
    /// Головна кнопка: готове йде одразу, інакше спершу питаємо, що надіслати.
    fn send_button(&mut self, ui: &Ui, r: Rect, z: f32) {
        if self.ready.is_some() && self.pre.is_empty() {
            ui.painter().rect_filled(r, 10.0, PANEL());
            line(ui, r, tr("Виберіть, кому надіслати"), font(z * 0.95), DIM(), Align::Center);
        } else if big(ui, r, Some(Ic::Up), &self.send_word(), true, z) {
            if self.ready.is_some() { let to = std::mem::take(&mut self.pre); self.begin(&to); } else { self.step = Step::What; }
        }
    }
    pub(super) fn home(&mut self) { self.ready = None; self.pre.clear(); self.step = Step::Home; }
    pub(super) fn receive(&mut self) { if self.e.open_left() < 540 && !self.e.beacon() || !self.set.safe && self.e.open_left() < 540 { self.e.open_code(Duration::from_secs(600)); } self.step = Step::Get; }
/// Чи є в рядку другий поверх: тумблер і чат. У великому вікні вони поміщаються в один.
    fn floors(&self, d: &Device, wide: bool) -> bool { !wide && d.trusted && !d.localsend && self.ready.is_none() }
    /// «Зняти для ПК» є лише на телефоні й лише біля довіреного ПК.
    fn films(&self, d: &Device, wide: bool) -> bool { cfg!(mobile) && self.floors(d, wide) && !matches!(kind_of(d), Ic::Phone) }
    fn tall(&self, d: &Device, wide: bool, z: f32) -> f32 { z * if self.films(d, wide) { 9.6 } else if self.floors(d, wide) { 6.7 } else { 3.9 } }
    fn one(&mut self, ui: &mut Ui, r: Rect, d: &Device, wide: bool, z: f32) {
        let n = self.now(d);
        let id = ui.id().with(d.id.0);
        let hot = self.dragging && self.cursor(ui.ctx()).is_some_and(|p| r.contains(p));
        let on = self.pre.contains(&d.id);
        let plain = d.trusted && !d.localsend && self.ready.is_none();
        let act = n.act.as_ref().filter(|a| !matches!(a.1, Do::Send)).map(|a| a.0);
        let tap = ui.interact(r, id, Sense::click());
        hand(ui, &tap);
        let p = ui.painter().clone();
        p.rect_filled(r, 10.0, PANEL());
        if tap.hovered() { p.rect_filled(r, 10.0, VEIL()); }
        if let Some(v) = n.part { p.with_clip_rect(Rect::from_min_max(pos2(r.left(), r.bottom() - 3.0), pos2(r.left() + r.width() * v.clamp(0.0, 1.0), r.bottom()))).rect_filled(r, 10.0, BLUE()); }
        if hot { p.rect_stroke(r, 10.0, Stroke::new(2.0_f32, TEXT()), StrokeKind::Inside); } else if on { p.rect_stroke(r, 10.0, Stroke::new(2.0_f32, GREEN()), StrokeKind::Inside); }
        let col = if n.dim && !on { DIM() } else { TEXT() };
        let mut hit = false;
        // Другий поверх
        if self.floors(d, wide) {
            let mut f = Rect::from_min_max(pos2(r.left() + z * 0.65, r.top() + z * 3.75), pos2(r.right() - z * 0.65, r.bottom() - z * 0.6));
            #[cfg(mobile)]
            if self.films(d, wide) {
                let b = f.with_min_y(f.bottom() - z * 2.4);
                f.max.y = b.top() - z * 0.5;
                if lined(ui, b, id.with("film"), Ic::Shot, tr("Зняти для ПК"), 0, z) { hit = true; self.home(); shoot::start(&self.e, &self.sh, d.id, &d.name); }
            }
            #[cfg(not(mobile))]
            let _ = &mut f;
            let b = Rect::from_min_max(pos2(f.right() - z * if d.unread > 0 { 7.0 } else { 5.6 }, f.top()), f.max);
            if chat_button(ui, b, id.with("chat"), d.unread, z) { hit = true; self.want(After::Chat(d.id)); }
            let w = p.layout_no_wrap(tr("Без запиту").into(), font(z * 0.86), DIM()).size().x + 36.0 + z * 0.7;
            if toggle(ui, Rect::from_min_size(f.min + vec2(z * 0.2, 0.0), vec2(w, f.height())), id.with("auto"), tr("Без запиту"), d.auto, z) { hit = true; self.auto(d); }
        }
        let mut k = Cut(Rect::from_min_size(r.min, vec2(r.width(), z * 3.9)).shrink2(vec2(z * 0.65, 0.0)));
        let t = Rect::from_center_size(k.left(z * 2.45).center(), Vec2::splat(z * 2.45));
        tile(&p, t, kind_of(d), col);
        if on {
            let c = t.right_bottom() - Vec2::splat(z * 0.25);
            p.circle_filled(c, z * 0.72, PANEL());
            p.circle_filled(c, z * 0.58, GREEN());
            icon(&p, Rect::from_center_size(c, Vec2::splat(z * 0.8)), Ic::Check, PANEL(), 2.0);
        }
        k.left(z * 0.75);
        if self.ready.is_none() && (wide || n.part.is_none()) {
            let m = Rect::from_center_size(k.right(z * 2.1).center(), Vec2::splat(z * 2.1));
            let a = ui.interact(m, id.with("more"), Sense::click());
            if a.hovered() { p.rect_filled(m, 7.0, SOFT()); }
            icon(&p, Rect::from_center_size(m.center(), Vec2::splat(18.0)), Ic::More, DIM(), 2.4);
            hand(ui, &a);
            hit |= a.clicked();
            self.more(&a, d, wide && plain && r.width() < z * 33.0);
            k.right(z * 0.3);
        }
        if let Some(s) = act {
            let w = p.layout_no_wrap(s.into(), bold(z * 0.88), col).size().x + z * 1.9;
            let b = Rect::from_center_size(k.right(w).center(), vec2(w, z * 2.4));
            if button_z(ui, b, s, Look::Ghost, true, z * 0.88) { hit = true; if let Some((_, a)) = &n.act { self.act(d, a.clone()); } }
            k.right(z * 0.5);
        }
        if wide && plain {
            let b = k.right(z * 6.6);
            if chat_button(ui, Rect::from_center_size(b.center(), vec2(b.width(), z * 2.4)), id.with("chat"), d.unread, z) { hit = true; self.want(After::Chat(d.id)); }
            k.right(z * 0.9);
            let w = p.layout_no_wrap(tr("Без запиту").into(), font(z * 0.86), DIM()).size().x + 36.0 + z * 0.7;
            // Коли тісно, місце віддаємо назві: перемикач лишається в меню.
            if r.width() >= z * 33.0 { if toggle(ui, k.right(w), id.with("auto"), tr("Без запиту"), d.auto, z) { hit = true; self.auto(d); } k.right(z * 0.9); }
        }
        let c = k.0.center();
        line(ui, Rect::from_center_size(c - vec2(0.0, z * 0.62), vec2(k.0.width(), z * 1.4)), &d.name, bold(z), col, Align::Min);
        let mut s = Rect::from_center_size(c + vec2(0.0, z * 0.66), vec2(k.0.width(), z * 1.2));
        if n.part.is_none() { p.circle_filled(pos2(s.left() + 4.0, s.center().y), z * 0.22, n.dot); s.min.x += z * 0.9; }
        line(ui, s, if hot { tr("Відпустіть, щоб надіслати") } else { &n.sub }, font(z * 0.86), if n.bad { WARN() } else { DIM() }, Align::Min);
        if tap.clicked() && !hit { match n.act { Some((_, Do::Meet)) if d.addrs.is_empty() || self.set.safe => self.meet_with(d.id), _ => self.mark(d.id) } }
    }
    fn auto(&mut self, d: &Device) { let on = !d.auto; self.e.edit(d.id, &d.name, |k| k.ask = !on); self.devices_at = None; }
    /// Меню «ще» біля пристрою.
    fn more(&mut self, q: &Response, d: &Device, tight: bool) {
        Popup::menu(q).show(|ui| {
            const W: f32 = if cfg!(mobile) { 250.0 } else { 220.0 };
            ui.set_min_width(W);
            ui.spacing_mut().item_spacing.y = 1.0;
            let item = |ui: &mut Ui, t: &str| { let (r, q) = ui.allocate_exact_size(vec2(W, if cfg!(mobile) { 46.0 } else { 30.0 }), Sense::click()); if q.hovered() { ui.painter().rect_filled(r, 6.0, HOVER()); } line(ui, r.shrink2(vec2(if cfg!(mobile) { 14.0 } else { 9.0 }, 0.0)), t, font(if cfg!(mobile) { 15.5 } else { 13.5 }), TEXT(), Align::Min); if q.clicked() { ui.close(); } q.clicked() };
            if d.localsend { ui.label(RichText::new(tr("LocalSend: щоразу питає дозволу")).size(12.0).color(DIM())); return; }
            let mine: Vec<_> = self.e.transfers().into_iter().filter(|t| t.id == d.id && t.can_pause()).collect();
            if !mine.is_empty() { let still = mine.iter().all(|t| t.state == State::Paused); if item(ui, if still { tr("Продовжити") } else { tr("Пауза") }) { for t in &mine { self.e.pause(t.uid, !still); } } if item(ui, tr("Докладно про передачу")) { self.watch = mine.iter().map(|t| t.uid).collect(); self.progress = true; } }
            if item(ui, if d.fav { tr("Прибрати з улюблених") } else { tr("До улюблених") }) { let f = d.fav; self.e.edit(d.id, &d.name, |k| k.fav = !f); self.devices_at = None; }
            if !d.online() && d.trusted && cfg!(windows) && item(ui, tr("Покликати через мій Wi-Fi")) { let (e, id) = (self.e.clone(), d.id); self.say(tr("Кличу. До хвилини")); self.job(ui.ctx(), move || Some(Msg::Note(if e.call(id) { tr("Пристрій поруч і на зв'язку").into() } else { tr("Поруч не відповідає").into() }))); }
            if d.trusted && item(ui, tr("Перевірити зв'язок")) { self.look_into(ui.ctx(), d.id); }
            if !cfg!(mobile) && item(ui, tr("Назва й група…")) { let k = self.e.known(d.id).unwrap_or_default(); self.modal = Modal::Edit(d.id, if k.name.is_empty() { d.name.clone() } else { k.name }, d.name.clone(), d.group.clone()); }
            // Коли тісно, перемикача в рядку немає.
            if tight && item(ui, if d.auto { tr("Питати щоразу") } else { tr("Приймати без запиту") }) { self.auto(d); }
            #[cfg(any(windows, desk))]
            if d.trusted && !d.localsend { let on = self.e.app_ok(d.id, crate::apps::POTIK); if (on || crate::apps::here()) && item(ui, if on { tr("Заборонити Потоку цей ПК") } else { tr("Дозволити Потоку цей ПК") }) { self.e.allow_app(d.id, &d.name, crate::apps::POTIK, !on); self.say(if on { tr("Заборонено. Потік більше не говорить із цим ПК") } else { tr("Дозволено на цьому ПК. Те саме зробіть на іншому, а папки виберіть у Потоці") }); } }
            if item(ui, tr("Забути пристрій…")) { self.modal = Modal::Forget(d.id, d.name.clone()); }
        });
    }
    /// Список пристроїв із групами. wide: велике вікно з кнопками в рядках.
    fn list(&mut self, ui: &mut Ui, area: Rect, wide: bool, z: f32, add: bool) {
        let mut groups: Vec<(u8, String, Vec<Device>)> = vec![];
        for d in self.devices.iter().filter(|d| d.online() || d.trusted || self.known_here(d)) {
            let g = if !d.group.is_empty() { (1, d.group.clone()) } else if d.trusted || !d.online() { (0, tr("Довірені").to_string()) } else { (2, tr("Нові поруч").to_string()) };
            match groups.iter_mut().find(|x| (x.0, &x.1) == (g.0, &g.1)) { Some(x) => x.2.push(d.clone()), None => groups.push((g.0, g.1, vec![d.clone()])) }
        }
        groups.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let mut rows = vec![];
        let bar = if wide { 10.0 } else { 0.0 };
        ui.scope_builder(UiBuilder::new().max_rect(area.with_max_x(area.right() + bar)), |ui| ScrollArea::vertical().id_salt("devices").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = z * 0.4;
            let w = ui.available_width() - bar;
            let empty = groups.is_empty();
            if empty {
                let (r, _) = ui.allocate_exact_size(vec2(w, z * 6.4), Sense::hover());
                ui.painter().rect_filled(r, 10.0, PANEL());
                let mut k = Cut(r.shrink(z * 0.9));
                line(ui, k.top(z * 1.5), tr("Поки нікого не видно"), bold(z), TEXT(), Align::Min);
                k.top(4.0);
                para(ui, k.0.min, k.0.width(), tr("Відкрийте khort на іншому пристрої й натисніть там «Отримати»."), font(z * 0.86), DIM());
            }
            for (g, t, ds) in &groups {
                if wide || *g > 0 {
                    let (h, _) = ui.allocate_exact_size(vec2(w, z * 1.7), Sense::hover());
                    line(ui, h, t, bold(z * 0.9), TEXT(), Align::Min);
                    if *g == 1 { let all: Vec<_> = ds.iter().map(|d| d.id).collect(); rows.push((h, all.clone())); let on = all.iter().all(|i| self.pre.contains(i)); if button_z(ui, Rect::from_min_max(pos2(h.right() - z * 8.0, h.top()), h.max), if on { tr("Зняти вибір") } else { tr("Вибрати всіх") }, Look::Plain, true, z * 0.84) { self.pre.retain(|i| !all.contains(i)); if !on { self.pre.extend(&all); } } }
                }
                for d in ds {
                    let (r, _) = ui.allocate_exact_size(vec2(w, self.tall(d, wide, z)), Sense::hover());
                    rows.push((r.intersect(area), vec![d.id]));
                    self.one(ui, r, d, wide, z);
                }
                ui.add_space(z * 0.3);
            }
            if add { let (r, _) = ui.allocate_exact_size(vec2(w, z * 3.3), Sense::hover()); if choice(ui, r.shrink(0.5), Ic::Add, tr("Новий пристрій"), true, z) { self.want(After::Add); } }
            if let (Some(Payload::Files(v)), false) = (&self.ready, self.set.safe) { let v = v.clone(); let (r, _) = ui.allocate_exact_size(vec2(w, z * 3.3), Sense::hover()); if choice(ui, r.shrink(0.5), Ic::Lan, tr("Немає khort? Через браузер"), true, z) { self.ready = None; self.browser(v); } }
        }));
        ui.ctx().data_mut(|m| m.insert_temp(Id::new("rows"), rows));
    }
    fn known_here(&self, d: &Device) -> bool { !d.group.is_empty() || d.fav }
    fn head(&mut self, ui: &mut Ui, r: Rect, s: &str, back: bool, z: f32) {
        let mut k = Cut(r);
        if back {
            let b = k.left(z * 1.6).expand2(vec2(z * 0.4, 0.0));
            let q = ui.interact(b, ui.id().with("back"), Sense::click());
            icon(ui.painter(), Rect::from_center_size(b.center() - vec2(z * 0.2, 0.0), Vec2::splat(z * 1.1)), Ic::Back, TEXT(), 2.2);
            hand(ui, &q);
            if q.clicked() { self.back(); }
        }
        line(ui, k.0, s, bold(z), TEXT(), Align::Min);
    }
    /// «Назад»: на один крок. false: далі нікуди.
    pub(super) fn back(&mut self) -> bool {
        // З пошуку назад до вибору, кому надіслати: файли лишаються.
        if self.step == Step::Add && self.ready.is_some() { self.step = Step::Home; return true; }
        if self.ready.is_some() { self.home(); return true; }
        #[cfg(mobile)]
        if self.step == Step::Chat { if let Some(mut t) = self.talk.take() { t.close(); } self.step = Step::Home; return true; }
        if self.step == Step::What { self.step = Step::Home; return true; }
        if self.step == Step::Home && !self.pre.is_empty() { self.pre.clear(); return true; }
        if self.step == Step::Home { return false; }
        self.home();
        true
    }
    fn chip(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let Some(p) = &self.ready else { return };
        let n = if let Payload::Files(v) = p { self.weight(ui.ctx(), v) } else { None };
        let (i, s) = pack(p, n);
        let mut k = Cut(r);
        icon(ui.painter(), Rect::from_center_size(k.left(z * 1.6).center(), Vec2::splat(z * 1.6)), i, TEXT(), 1.8);
        k.left(z * 0.6);
        line(ui, k.0, &s, bold(z), TEXT(), Align::Min);
    }
    fn chosen(&mut self, p: Payload) { let to = std::mem::take(&mut self.pre); self.step = Step::Home; self.send(&to, p); }
    /// «Що надіслати?» для ПК: перетягнути, файли, папка, текст, скопійоване.
    fn what_pc(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let mut k = Cut(r);
        let h = z * 3.6;
        let two = [k.bottom(h), { k.bottom(z * 0.6); k.bottom(h) }];
        k.bottom(z * 0.6);
        let q = ui.interact(k.0, ui.id().with("zone"), Sense::click());
        if q.hovered() { ui.painter().rect_filled(k.0, 10.0, VEIL()); }
        ui.painter().add(Shape::dashed_line(&[k.0.left_top(), k.0.right_top(), k.0.right_bottom(), k.0.left_bottom(), k.0.left_top()], Stroke::new(2.0_f32, if self.dragging { TEXT() } else { EDGE() }), 7.0, 5.0));
        let c = k.0.center();
        icon(ui.painter(), Rect::from_center_size(c - vec2(0.0, z * 2.4), Vec2::splat(z * 2.8)), Ic::Load, TEXT(), 2.2);
        line(ui, Rect::from_center_size(c + vec2(0.0, z * 0.4), vec2(k.0.width(), z * 2.0)), tr("Перетягніть файли сюди"), bold(z * 1.3), TEXT(), Align::Center);
        line(ui, Rect::from_center_size(c + vec2(0.0, z * 2.1), vec2(k.0.width(), z * 1.5)), tr("або натисніть, щоб вибрати"), font(z * 0.92), DIM(), Align::Center);
        hand(ui, &q);
        let a = columns(two[1], 2, z * 0.6);
        let b = columns(two[0], 2, z * 0.6);
        let to = self.pre.clone();
        if q.clicked() | choice(ui, a[0], Ic::File, tr("Файли"), false, z) { self.pick(ui.ctx(), false, to.clone()); }
        if choice(ui, a[1], Ic::Folder, tr("Папка"), false, z) { self.pick(ui.ctx(), true, to.clone()); }
        if choice(ui, b[0], Ic::Text, tr("Текст"), false, z) { self.modal = Modal::Text(String::new(), to); }
        if choice(ui, b[1], Ic::Copy, tr("Скопійоване"), false, z) { self.copied(); }
    }
    pub(super) fn copied(&mut self) { match from_clipboard(&self.e) { Some(p) => self.chosen(p), None => self.say(tr("Спершу щось скопіюйте")) } }
/// «Отримати»: код для нового пристрою. У захищеному режимі ще строк довіри й маячок.
    fn code_and_words(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let (safe, beacon, left_s) = (self.set.safe, self.e.beacon(), self.e.open_left());
        let mut k = Cut(r);
        if safe {
            let b = k.bottom(z * 3.3);
            let m = self.set.beacon.clamp(1, 5) as u64;
            if beacon { if big(ui, b, None, tr("Сховатися"), false, z * 1.05) { self.e.open_code(Duration::from_secs(600)); } }
            else if big(ui, b, Some(Ic::Spot), &tf("Показатися поруч на {} хв", &[&m]), false, z * 1.05) { self.e.open_for(Duration::from_secs(m * 60)); }
            k.bottom(z * 0.7);
            let t = k.bottom(z * 2.7);
            let now = self.e.term.load(SeqCst).min(2) as usize;
            if let Some(i) = segment(ui, t, "term", now, &[tr("Завжди"), tr("7 днів"), tr("1 день")]) { self.e.term.store(i as u8, SeqCst); }
            line(ui, k.bottom(z * 1.9), tr("Скільки довіряти новому пристрою"), font(z * 0.9), DIM(), Align::Min);
            k.bottom(z * 0.4);
        } else {
            let b = k.bottom(z * 3.2);
            if choice(ui, b, Ic::Lan, tr("Там немає khort? Через браузер"), true, z) { return self.browser(vec![]); }
            k.bottom(z * 0.4);
        }
        let r = k.0;
        #[cfg(mobile)]
        let touch = crate::droid::nfc() == "on";
        #[cfg(not(mobile))]
        let touch = false;
        let t = if beacon && safe { left(left_s) } else if touch { tr("Торкніться або наведіть камеру").to_string() } else { tr("Наведіть на цей код телефон").into() };
        let s = if beacon && safe { tf("Вас бачать усі поруч. На іншому пристрої виберіть «{}» і звірте код.", &[&self.set.name]) }
            else if safe { tr("Побачить вас лише той, хто прочитає цей код. Діє один раз.").into() }
            else { tf("Або виберіть «{}» на іншому пристрої. Новим вас видно ще {}.", &[&self.set.name, &left(left_s)]) };
        let link = self.e.link();
        if r.width() > z * 34.0 {
            let n = (r.height() - z * 1.0).min(z * 17.0);
            let q = Rect::from_center_size(pos2(r.left() + n / 2.0, r.center().y), Vec2::splat(n));
            qr(ui, q, &link);
            let x = Rect::from_min_max(pos2(q.right() + z * 2.0, r.center().y - z * 3.2), r.max);
            let h = para(ui, x.min, x.width(), &t, bold(z * 1.5), TEXT());
            para(ui, x.min + vec2(0.0, h + z * 0.8), x.width(), &s, font(z), DIM());
        } else {
            let n = (r.width() * 0.72).min(r.height() - z * 7.6).max(120.0);
            let y = r.center().y - (n + z * 6.6) / 2.0;
            qr(ui, Rect::from_center_size(pos2(r.center().x, y + n / 2.0), Vec2::splat(n)), &link);
            line(ui, Rect::from_min_size(pos2(r.left(), y + n + z), vec2(r.width(), z * 1.8)), &t, bold(z * 1.2), TEXT(), Align::Center);
            let mut j = text::LayoutJob::simple(s, font(z * 0.9), DIM(), r.width().min(z * 21.0));
            j.halign = Align::Center;
            let g = ui.painter().layout_job(j);
            ui.painter().galley(pos2(r.center().x, y + n + z * 3.2), g, DIM());
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
    /// Відкрити пошук: він починається одразу. Нас на цей час видно всім, крім захищеного режиму.
    pub(super) fn find(&mut self) { self.step = Step::Add; if !self.set.safe && self.e.open_left() < 120 { self.e.open_for(Duration::from_secs(300)); } self.e.search(); self.sought = Some(Instant::now()); }
    /// «Новий пристрій»: хід пошуку, знайдені й поради, якщо нікого.
    fn seek(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let mut k = Cut(r);
        let mut foot = vec![];
        if cfg!(mobile) { foot.push((1, Ic::Cam, tr("Навести камеру на код"))); }
        #[cfg(mobile)]
        match crate::droid::bt().as_str() { "ask" => foot.push((5, Ic::Spot, tr("Шукати й без спільного Wi-Fi"))), "off" => foot.push((5, Ic::Spot, tr("Увімкнути Bluetooth"))), "place" => foot.push((5, Ic::Spot, tr("Увімкнути місце для Bluetooth"))), _ => {} }
        #[cfg(mobile)]
        if crate::droid::nfc() == "off" { foot.push((4, Ic::Spot, tr("Увімкнути NFC"))); }
        foot.push((2, Ic::Lan, tr("Додати за адресою")));
        if cfg!(windows) { foot.push((3, Ic::Spot, tr("Немає спільної мережі: створити свою"))); }
        let going = self.e.searching();
        if big(ui, k.bottom(z * 3.3), Some(Ic::Sync), if going.is_some() { tr("Шукаю…") } else { tr("Шукати ще раз") }, going.is_none(), z * 1.05) && going.is_none() { self.find(); }
        k.bottom(z * 0.5);
        for (n, i, s) in foot.into_iter().rev() {
            let b = k.bottom(z * 3.2);
            k.bottom(z * 0.45);
            if !choice(ui, b, i, s, false, z) { continue; }
            match n {
                #[cfg(mobile)]
                1 => crate::droid::camera(),
                #[cfg(mobile)]
                4 => crate::droid::nfc_on(),
                #[cfg(mobile)]
                5 => crate::droid::bt_on(),
                #[cfg(mobile)]
                2 if crate::droid::ask(3, tr("Додати за адресою"), "192.168.", tr("Додати"), false) => {}
                2 => self.modal = Modal::Ip { text: String::new(), busy: false, err: String::new() },
                _ => {
                    self.modal = Modal::Spot(None);
                    #[cfg(windows)]
                    self.job(ui.ctx(), || Some(Msg::Spot(crate::win::access_point())));
                }
            }
        }
        k.bottom(z * 0.4);
        #[cfg(mobile)]
        if matches!(crate::droid::nfc().as_str(), "on" | "read") {
            let b = k.bottom(z * 2.9);
            let mut b = Cut(b);
            icon(ui.painter(), Rect::from_center_size(b.left(z * 1.8).center(), Vec2::splat(z * 1.7)), Ic::Spot, TEXT(), 1.8);
            b.left(z * 0.7);
            para(ui, b.0.min + vec2(0.0, z * 0.1), b.0.width(), tr("Або торкніться спинкою іншого телефона, де відкрито «Отримати»"), font(z * 0.95), TEXT());
            k.bottom(z * 0.4);
        }
        let found: Vec<_> = self.devices.iter().filter(|d| d.online() && !d.trusted).cloned().collect();
        let t = if going.is_some() { tr("Шукаю пристрої у вашій мережі…").to_string() } else if found.is_empty() { tr("Нікого не знайдено").into() } else { tf("Знайдено: {}", &[&found.len()]) };
        line(ui, k.top(z * 1.9), &t, bold(z * 1.05), TEXT(), Align::Min);
        let m = k.top(5.0);
        if let Some(p) = going { meter(ui, m, p, BLUE()); }
        k.top(z * 0.7);
        if found.is_empty() && self.set.safe {
            para(ui, k.0.min, k.0.width(), tr("На іншому пристрої натисніть «Отримати». Якщо там захищений режим, прочитайте його код або ввімкніть там «Показатися поруч»."), font(z), DIM());
        } else if found.is_empty() {
            #[cfg_attr(not(mobile), allow(unused_mut))]
            let mut tip = tr("На іншому пристрої теж має бути відкритий khort. Обидва мають бути в одній мережі Wi-Fi, не гостьовій.").to_string();
            #[cfg(mobile)]
            match crate::droid::net().as_str() {
                _ if crate::droid::shy() => tip = tr("Поруч є пристрій із khort, але ви ще не знайомі, тому він ховається. Натисніть на ньому «Отримати».").into(),
                "none" if crate::droid::bt() == "on" => tip = tr("Wi-Fi немає, шукаю через Bluetooth. На іншому пристрої ввімкніть Bluetooth, відкрийте khort і натисніть «Отримати».").into(),
                "wifi" | "other" if crate::droid::bt() == "on" => tip = tr("На іншому пристрої відкрийте khort і натисніть «Отримати». Якщо він в іншій мережі, увімкніть на ньому Bluetooth.").into(),
                "none" => tip = tr("Телефон не під'єднано до Wi-Fi. Увімкніть Wi-Fi і виберіть ту саму мережу, що й на іншому пристрої.").into(),
                "vpn" => { tip += "\n\n"; tip += tr("На телефоні ввімкнено VPN: він може ховати сусідні пристрої. Спробуйте вимкнути його."); }
                _ => {}
            }
            para(ui, k.0.min, k.0.width(), &tip, font(z), DIM());
        } else {
            let area = k.0;
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| ScrollArea::vertical().id_salt("found").auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = z * 0.4;
                for d in &found { let w = !cfg!(mobile) && area.width() > 420.0; let (r, _) = ui.allocate_exact_size(vec2(area.width(), self.tall(d, w, z)), Sense::hover()); self.one(ui, r, d, w, z); }
            }));
        }
        // Поки екран відкрито й нікого немає, шукаємо знову самі.
        if going.is_none() && found.is_empty() && self.sought.is_none_or(|t| t.elapsed().as_secs() > 20) { self.e.search(); self.sought = Some(Instant::now()); }
        ui.ctx().request_repaint_after(Duration::from_millis(if going.is_some() { 60 } else { 500 }));
    }
    /// Брандмауер Windows не пускає до нас інших: без дозволу нічого не дійде.
    fn gate(&mut self, ui: &mut Ui, k: &mut Cut, z: f32) {
        if self.wall_at.is_none_or(|t| t.elapsed().as_secs() >= 5) && self.wall != Some(true) {
            self.wall_at = Some(Instant::now());
            #[cfg(windows)]
            { self.wall = Some(crate::win::wall_open()); }
            #[cfg(not(windows))]
            { self.wall = Some(std::env::var_os("KHORT_WALL").is_none()); }
        }
        let inbound = *self.e.inbound.lock().unwrap();
        if cfg!(mobile) || self.wall != Some(false) && inbound != Some(false) { return; }
        let r = k.top(z * 3.9);
        k.top(z * 0.6);
        ui.painter().rect(r, 10.0, PANEL(), Stroke::new(1.0_f32, WARN()), StrokeKind::Inside);
        let mut n = Cut(r.shrink2(vec2(z * 0.8, 0.0)));
        let b = n.right(z * 7.0);
        if button_z(ui, Rect::from_center_size(b.center(), vec2(b.width(), z * 2.5)), tr("Дозволити"), Look::Main, true, z * 0.9) { self.firewall(); }
        n.right(z * 0.6);
        let c = n.0.center();
        line(ui, Rect::from_center_size(c - vec2(0.0, z * 0.62), vec2(n.0.width(), z * 1.4)), if cfg!(windows) { tr("Windows блокує khort") } else { tr("Брандмауер блокує khort") }, bold(z), TEXT(), Align::Min);
        line(ui, Rect::from_center_size(c + vec2(0.0, z * 0.66), vec2(n.0.width(), z * 1.3)), tr("Інші не бачать цей ПК"), font(z * 0.86), DIM(), Align::Min);
    }

    /// Є нова версія: видно одразу, а не лише в налаштуваннях.
    fn fresher(&mut self, ui: &mut Ui, k: &mut Cut, z: f32) {
        use update::State as S;
        let (Some(i), true) = (self.upd.1.clone(), matches!(self.upd.0, S::Ready | S::Loading(_) | S::Failed(_))) else { return };
        let r = k.top(z * 3.9);
        k.top(z * 0.6);
        ui.painter().rect(r, 10.0, PANEL(), Stroke::new(1.0_f32, BLUE()), StrokeKind::Inside);
        let mut n = Cut(r.shrink2(vec2(z * 0.8, 0.0)));
        let (sub, act) = match &self.upd.0 { S::Loading(p) => (tf("Завантажую, {}%", &[&(p * 100.0).round()]), None), S::Failed(e) => (tr(e).to_string(), Some(tr("Ще раз"))), _ => (i.notes().first().cloned().unwrap_or_default(), Some(tr("Оновити"))) };
        if let S::Loading(p) = self.upd.0 { meter(ui, Rect::from_min_max(pos2(r.left() + 8.0, r.bottom() - 5.0), pos2(r.right() - 8.0, r.bottom() - 2.0)), p, BLUE()); }
        if let Some(t) = act {
            let b = n.right(z * 6.6);
            if button_z(ui, Rect::from_center_size(b.center(), vec2(b.width(), z * 2.5)), t, Look::Main, true, z * 0.9) { self.renew(ui.ctx()); }
            n.right(z * 0.6);
        }
        let c = n.0.center();
        line(ui, Rect::from_center_size(c - vec2(0.0, z * 0.62), vec2(n.0.width(), z * 1.4)), &tf("Є версія {}", &[&i.version]), bold(z), TEXT(), Align::Min);
        line(ui, Rect::from_center_size(c + vec2(0.0, z * 0.66), vec2(n.0.width(), z * 1.3)), &sub, font(z * 0.86), DIM(), Align::Min);
        ui.interact(n.0, ui.id().with("whatsnew"), Sense::hover()).on_hover_text(i.notes().iter().map(|n| format!("• {n}")).collect::<Vec<_>>().join("\n"));
    }

    // ---- велике вікно
    pub(super) fn page_devices(&mut self, ui: &mut Ui, r: Rect) {
        const Z: f32 = 14.5;
        let mut k = Cut(r);
        let t = k.top(42.0);
        if self.ready.is_none() || self.step == Step::Add {
            match self.step {
                Step::What => { self.head(ui, t, tr("Що надіслати?"), true, 21.0); k.top(4.0); return self.what_pc(ui, k.0, 15.5); }
                Step::Get => { self.head(ui, t, tr("Отримати"), true, 21.0); return self.code_and_words(ui, k.0, 14.5); }
                Step::Add => { self.head(ui, t, tr("Новий пристрій"), true, 21.0); return self.seek(ui, k.0, 14.5); }
                Step::Web => { self.head(ui, t, tr("Через браузер"), true, 21.0); return self.web_page(ui, k.0, 14.5); }
                _ => {}
            }
        }
        let who = self.ready.is_some();
        self.head(ui, t, if who || self.dragging { tr("Кому надіслати?") } else { tr("Пристрої") }, who, 21.0);
        k.top(4.0);
        if who { let c = k.top(34.0); self.chip(ui, c, 15.0); k.top(6.0); } else {
            let two = columns(k.top(52.0), 2, 10.0);
            self.send_button(ui, two[0], 16.5);
            if big(ui, two[1], Some(Ic::Down), tr("Отримати"), false, 16.5) { self.want(After::Get); }
            k.top(12.0);
            self.gate(ui, &mut k, Z);
            self.fresher(ui, &mut k, Z);
        }
        if who { let b = k.bottom(52.0); k.bottom(10.0); self.send_button(ui, b, 16.5); } else {
            let t = k.bottom(24.0);
            line(ui, t, if self.dragging { tr("Відпустіть над потрібним пристроєм") } else { tr("Файли можна перетягнути просто на пристрій") }, font(13.0), DIM(), Align::Center);
            k.bottom(4.0);
        }
        self.list(ui, k.0, true, Z, true);
    }

    // ---- мале вікно й телефон
    pub(super) fn narrow(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let mut k = Cut(r);
        if self.ready.is_some() && self.step != Step::Add {
            let t = k.top(z * 3.2);
            self.head(ui, t, tr("Кому надіслати?"), true, z * 1.35);
            let c = k.top(z * 3.0);
            self.chip(ui, c, z * 1.05);
            k.top(z * 0.6);
            let b = k.bottom(z * 3.3);
            k.bottom(z * 0.6);
            self.send_button(ui, b, z * 1.1);
            return self.list(ui, k.0, false, z, true);
        }
        let title = match self.step { Step::What => tr("Що надіслати?"), Step::Get => tr("Отримати"), Step::Add => tr("Новий пристрій"), Step::Web => tr("Через браузер"), #[cfg(mobile)] Step::Hist => tr("Історія"), #[cfg(mobile)] Step::Set => tr("Налаштування"), #[cfg(mobile)] Step::Chat => tr("Чат"), Step::Home => "" };
        #[cfg(mobile)]
        let bare = matches!(self.step, Step::Home | Step::Chat);
        #[cfg(not(mobile))]
        let bare = self.step == Step::Home;
        if !bare { let t = k.top(z * 3.2); self.head(ui, t, title, true, z * 1.35); }
        match self.step {
            #[cfg(mobile)]
            Step::What => return self.what_phone(ui, k.0, z),
            #[cfg(not(mobile))]
            Step::What => return self.what_pc(ui, k.0, z),
            Step::Get => return self.code_and_words(ui, k.0, z),
            Step::Add => return self.seek(ui, k.0, z),
            Step::Web => return self.web_page(ui, k.0, z),
            #[cfg(mobile)]
            Step::Hist => return self.history_phone(ui, k.0, z),
            #[cfg(mobile)]
            Step::Set => return self.settings_phone(ui, k.0, z),
            #[cfg(mobile)]
            Step::Chat => { if let Some(t) = &mut self.talk { t.draw(ui, k.0, z, true); if t.back { self.back(); } else if !t.open { self.talk = None; self.step = Step::Home; } } else { self.step = Step::Home; } return; }
            Step::Home => {}
        }
        // Шапка
        let mut h = Cut(k.top(z * 2.9));
        for (s, p) in [(tr("Налаштування"), Page::Settings), (tr("Історія"), Page::History)] {
            let w = ui.painter().layout_no_wrap(s.into(), bold(z * 0.88), DIM()).size().x;
            let b = h.right(w);
            h.right(z * 1.1);
            let q = ui.interact(b.expand2(vec2(z * 0.5, 0.0)), ui.id().with(s), Sense::click());
            line(ui, b.expand(1.0), s, bold(z * 0.88), if q.hovered() { TEXT() } else { DIM() }, Align::Max);
            hand(ui, &q);
            if q.clicked() {
                #[cfg(mobile)]
                { self.step = if p == Page::Settings { Step::Set } else { Step::Hist }; }
                #[cfg(not(mobile))]
                { self.view = View::Full; self.page = p; }
            }
        }
        line(ui, h.0, if cfg!(mobile) { "khort" } else { &self.set.name }, bold(if cfg!(mobile) { z * 1.35 } else { z }), TEXT(), Align::Min);
        if self.set.safe {
            let mut l = Cut(k.top(z * 1.7));
            icon(ui.painter(), Rect::from_center_size(l.left(z * 1.1).center(), Vec2::splat(z * 1.15)), Ic::Vpn, DIM(), 1.8);
            l.left(z * 0.4);
            line(ui, l.0, tr("Вас бачать лише довірені"), font(z * 0.86), DIM(), Align::Min);
            k.top(z * 0.3);
        }
        // Дві кнопки внизу
        let b = z * 3.3;
        let send = k.bottom(b);
        k.bottom(z * 0.5);
        let get = k.bottom(b);
        k.bottom(z * 0.7);
        self.send_button(ui, send, z * 1.1);
        if big(ui, get, Some(Ic::Down), tr("Отримати"), false, z * 1.1) { self.want(After::Get); }
        self.gate(ui, &mut k, z);
        self.fresher(ui, &mut k, z);
        if let Some((s, col)) = self.warn() { let l = k.top(z * 1.6); line(ui, l, &s, font(z * 0.86), col, Align::Min); }
        // Останні: скільки вміститься після пристроїв
        let need = self.devices.iter().filter(|d| d.online() || d.trusted || self.known_here(d)).map(|d| self.tall(d, false, z) + z * 0.4).sum::<f32>().max(z * 6.8) + self.devices.iter().filter(|d| d.online() || d.trusted || self.known_here(d)).filter_map(|d| if !d.group.is_empty() { Some(d.group.as_str()) } else if d.trusted || !d.online() { None } else { Some("") }).collect::<HashSet<_>>().len() as f32 * z * 2.6 + z * 4.6;
        let line_h = z * 3.0;
        let fit = (((k.0.height() - need - z * 2.0) / line_h).floor().max(0.0) as usize).min(3).min(self.log.len());
        if fit > 0 {
            let top = Rect::from_min_size(k.0.min, vec2(k.0.width(), need));
            let mut l = Cut(Rect::from_min_max(pos2(k.0.left(), top.bottom()), k.0.max));
            k.0 = top;
            line(ui, l.top(z * 1.9), tr("Останні"), bold(z * 0.88), TEXT(), Align::Min);
            for q in self.log.clone().iter().take(fit) { let r = l.top(line_h); self.past(ui, r, q, z, false); }
        }
        self.list(ui, k.0, false, z, true);
    }
    /// Рядок історії.
    pub(super) fn past(&mut self, ui: &mut Ui, r: Rect, q: &Record, z: f32, arrow: bool) {
        let a = ui.interact(r, ui.id().with(("past", q.time, &q.id, &q.what)), Sense::click());
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE()));
        let mut k = Cut(r);
        if arrow { icon(ui.painter(), Rect::from_center_size(k.left(z * 1.5).center(), Vec2::splat(z * 1.4)), if q.out { Ic::Out } else { Ic::In }, if q.out { DIM() } else { TEXT() }, 2.0); k.left(z * 0.8); }
        let (h, d) = clock(q.time);
        let t = if d == clock(now()).1 { h } else { day(d) };
        let w = line(ui, k.0, &t, font(z * 0.84), DIM(), Align::Max);
        k.right(w + 10.0);
        let c = k.0.center();
        let bad = q.state != State::Done;
        line(ui, Rect::from_center_size(c - vec2(0.0, z * 0.6), vec2(k.0.width(), z * 1.4)), &title_of(q), if arrow { bold(z) } else { font(z * 0.96) }, TEXT(), Align::Min);
        let s = if bad { format!("{}. {}", q.name, ended(q.state)) } else { tf(if q.out { "Кому: {}" } else { "Від кого: {}" }, &[&who(&q.name)]) };
        line(ui, Rect::from_center_size(c + vec2(0.0, z * 0.66), vec2(k.0.width(), z * 1.3)), &s, font(z * 0.84), if bad { WARN() } else { DIM() }, Align::Min);
        hand(ui, &a);
        if a.clicked() { if let Some(t) = &q.text { clipboard(t); self.say(tr("Скопійовано")); } else if bad && q.out && !q.again.is_empty() { let v = self.e.again(q); self.follow(v); } else { self.show_paths(&q.paths); } }
    }
    fn warn(&self) -> Option<(String, Color32)> {
        if self.e.trouble.lock().unwrap().is_some() { return Some((tr("Отримання не працює, див. налаштування").into(), WARN())); }
        if self.set.dnd { return Some((tr("Не турбувати: приймаю лише від довірених").into(), GOLD())); }
        None
    }
}
