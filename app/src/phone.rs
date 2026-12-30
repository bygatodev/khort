//! Те, чого немає на комп'ютері: екрани телефона. Рядки, список і кнопки спільні, вони в `pages.rs`.
use super::*;
use crate::droid::{self, In};
use super::pages::{big, kind_of};

/// Усе на телефоні трохи більше, ніж на ПК: читають з руки й натискають пальцем.
const ZOOM: f32 = 1.12;
const Z: f32 = 15.5;
#[derive(Default)]
pub struct Phone { insets: [f32; 4], bars: Option<bool>, /// Файли ще копіюються з іншої програми.
    coming: bool, /// Відкрито через «Поділитися»: після надсилання повертаємось туди.
    outside: bool, /// Що зараз робить NFC: читає чужий код або показує наш.
    secret: bool, reads: bool, shows: String, hunts: bool, begged: bool }

fn tap(ui: &Ui, r: Rect, k: Ic, s: &str) -> bool {
    let q = ui.interact(r, ui.id().with(("tap", s)), Sense::click());
    ui.painter().rect_filled(r, 10.0, if q.is_pointer_button_down_on() { SOFT() } else { PANEL() });
    let mut n = Cut(r.shrink2(vec2(16.0, 0.0)));
    icon(ui.painter(), Rect::from_center_size(n.left(24.0).center(), Vec2::splat(24.0)), k, TEXT(), 1.8);
    n.left(14.0);
    line(ui, n.0, s, bold(Z), TEXT(), Align::Min);
    q.clicked()
}
impl App {
    pub(super) fn phone(&mut self, ctx: &Context, request: bool, meeting: bool) {
        if ctx.zoom_factor() != ZOOM { ctx.set_zoom_factor(ZOOM); }
        // Повернулись не одразу: чат під замком треба відкрити знову.
        if let Some(t) = droid::AWAY.lock().unwrap().take_if(|_| self.sh.visible.load(SeqCst)) { if self.set.lock && self.step == Step::Chat && t.elapsed() > Duration::from_secs(60) { self.free = None; self.back(); } }
        let secret = self.set.lock && self.step == Step::Chat;
        if self.phone.secret != secret { self.phone.secret = secret; droid::secret(secret); }
        self.inbox();
        let filmed = self.film_step();
        let day = DAY.load(SeqCst);
        if self.phone.bars != Some(day) { self.phone.bars = Some(day); droid::bars(day); }
        // Дотик: «Отримати» показує наш код, «Новий пристрій» читає чужий.
        let quiet = !request && !meeting && !self.progress;
        let shows = if quiet && self.step == Step::Get { self.e.link() } else { String::new() };
        if self.phone.shows != shows { droid::card(&shows); self.phone.shows = shows; }
        let reads = quiet && self.step == Step::Add;
        if self.phone.reads != reads { self.phone.reads = reads; droid::reader(reads); }
        let hunts = quiet && matches!(self.step, Step::Add | Step::Get);
        if self.phone.hunts != hunts { self.phone.hunts = hunts; droid::hunt(hunts); if hunts && !self.phone.begged && droid::bt() == "ask" { self.phone.begged = true; droid::bt_on(); } }
        // Відступи від вирізу камери й панелей рахує Android.
        self.phone.insets = droid::insets(ctx);
        if ctx.input(|i| i.key_pressed(Key::BrowserBack) || i.key_pressed(Key::Escape)) { self.back_phone(request, meeting); }
        CentralPanel::default().frame(Frame::NONE.fill(BG())).show(ctx, |ui| {
            let all = ui.max_rect();
            let [l, t, r, b] = self.phone.insets;
            let r = Rect::from_min_max(all.min + vec2(l + 16.0, t + 6.0), all.max - vec2(r + 16.0, b.max(6.0) + 10.0));
            if meeting { let z = r.height().min(372.0); let q = Rect::from_center_size(r.center(), vec2(r.width(), z)); self.meeting(ui, q.expand(PAD)); }
            else if request { self.request(ui, r.expand(PAD)); }
            else if self.phone.coming { line(ui, Rect::from_center_size(r.center() - vec2(0.0, 24.0), vec2(r.width(), 30.0)), tr("Готую файли…"), bold(20.0), TEXT(), Align::Center); wait_bar(ui, Rect::from_center_size(r.center() + vec2(0.0, 14.0), vec2(r.width() * 0.7, 4.0))); }
            else if filmed { self.filmed(ui, r); }
            else if self.progress { self.going(ui, r); }
            else { self.narrow(ui, r, Z); }
            self.modals(ui, all);
            self.snack(ui, all.with_max_y(all.max.y - self.phone.insets[3] - if self.step == Step::Home && !self.progress { 130.0 } else { 70.0 }));
        });
        ctx.request_repaint_after(Duration::from_millis(if self.e.busy() || meeting { 150 } else { 1000 }));
    }
    fn back_phone(&mut self, request: bool, meeting: bool) {
        if !matches!(self.modal, Modal::None) { self.modal = Modal::None; }
        else if meeting { self.e.meeting_answer(false); }
        else if request { if let Some(u) = self.e.with_request(|r| r.uid) { self.e.answer(u, Reply::No); } }
        else if self.film_step() { self.film_keep(); }
        else if self.progress { self.over_phone(); }
        else if self.phone.outside { self.home(); self.leave(); }
        else if self.step == Step::Chat { self.back(); }
        else if !self.back() { droid::hide(); }
    }
    fn leave(&mut self) { self.phone.outside = false; droid::hide(); }
    /// Екран передачі закрито: сама передача триває далі.
    fn over_phone(&mut self) {
        let live = self.e.transfers().iter().any(|t| self.watch.contains(&t.uid) && t.live());
        self.progress = false;
        self.watch.clear();
        if live { self.say(tr("Передача триває далі")); }
        if self.phone.outside { self.leave(); }
    }
    fn inbox(&mut self) {
        for m in droid::take() { match m {
            In::Coming(on) => { self.phone.coming = on; if on { self.progress = false; } }
            In::Files(v, out) => { self.phone.coming = false; self.phone.outside = out; if let (false, Some(t)) = (out, self.talk.as_ref().filter(|_| self.step == Step::Chat)) { if !v.is_empty() { self.e.send(&[t.id], Payload::Files(v)); } continue; } let to = if out { vec![] } else { std::mem::take(&mut self.pre) }; self.devices = self.e.devices(); self.step = Step::Home; if !v.is_empty() { self.send(&to, Payload::Files(v)); } }
            In::Shared(t) => { self.phone.outside = true; self.devices = self.e.devices(); self.send(&[], Payload::Text(t)); }
            In::Typed(1, t) => if !t.trim().is_empty() { let to = std::mem::take(&mut self.pre); self.step = Step::Home; self.send(&to, Payload::Text(t)); },
            In::Typed(2, t) => { let t: String = t.trim().chars().take(60).collect(); if !t.is_empty() { self.set.name = t; self.save(); } }
            In::Typed(3, t) => { let e = self.e.clone(); self.say(tr("Під'єднуюсь…")); self.job(&droid::ctx(), move || Some(match e.add_ip(&t) { Ok(i) => Msg::Ip(Ok(i)), Err(x) => Msg::Note(lang::msg(&x)) })); }
            In::Typed(4, t) => if let Some(k) = &mut self.talk { k.typed(&t); }
            In::Typed(..) => {}
            In::Free(n) => self.freed(match n { 0 => Some(false), 1 => Some(true), _ => None }),
            In::Chat(id) => { self.devices = self.e.devices(); self.want(After::Chat(id)); }
            In::Code(t, sure) => {
                // Не прочитане нами самими лише підказує, кого шукати: разове слово відкидаємо.
                let t = if sure { t } else { t.split('&').filter(|p| !p.starts_with("k=")).collect::<Vec<_>>().join("&") };
                let e = self.e.clone();
                self.say(tr("Під'єднуюсь…"));
                self.job(&droid::ctx(), move || Some(match e.add_link(&t) { Ok(i) => Msg::Link(i.0, i.1), Err(x) => Msg::Note(lang::msg(&x)) }));
            }
            In::NoShoot => *shoot::NOW.lock().unwrap() = None,
            In::Erased(ok) => { if let Some(s) = shoot::NOW.lock().unwrap().take() { let n = s.count().2; self.note = None; self.say(if !ok { tr("Зняте лишилось у телефоні") } else if n > 0 { tr("Що не дійшло, лишилось у телефоні") } else { tr("Тепер зняте лише на ПК") }); } }
            In::Note(s) => { self.phone.coming = false; self.say(lang::msg(&s)); }
        } }
    }
    pub(super) fn what_phone(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let n = match &self.pre[..] { [] => String::new(), [id] => self.devices.iter().find(|d| d.id == *id).map(|d| d.name.clone()).unwrap_or_default(), v => tf("Пристроїв: {}", &[&v.len()]) };
        if !n.is_empty() { line(ui, r.with_max_y(r.top() + z * 1.6), &tf("Кому: {}", &[&n]), font(z), DIM(), Align::Min); }
        // Унизу, під великим пальцем.
        let mut k = Cut(r);
        let b = |k: &mut Cut, i: Ic, s: &str| { let q = k.bottom(z * 4.2); k.bottom(z * 0.55); tap(ui, q, i, s) };
        let copy = b(&mut k, Ic::Copy, tr("Те, що я скопіював"));
        let text = b(&mut k, Ic::Text, tr("Написати текст"));
        let file = b(&mut k, Ic::File, tr("Файл"));
        let photo = b(&mut k, Ic::Photo, tr("Фото й відео"));
        if copy { self.copied(); }
        if text && !droid::ask(1, tr("Надіслати текст"), "", tr("Надіслати"), true) { let to = self.pre.clone(); self.modal = Modal::Text(String::new(), to); }
        if file { droid::pick(false); }
        if photo { droid::pick(true); }
    }
    /// Чи показувати запитання після зйомки. Коли все вже на ПК, просимо Android стерти зняте.
    fn film_step(&mut self) -> bool {
        let mut g = shoot::NOW.lock().unwrap();
        let Some(s) = g.as_mut() else { return false };
        if s.at == shoot::At::Camera { return false; }
        if s.shots.is_empty() && !s.late() { *g = None; return false; }
        if s.at == shoot::At::Keep { if s.settled() { *g = None; } return false; }
        if s.at == shoot::At::Only && s.settled() && self.sh.visible.load(SeqCst) {
            let v: Vec<i64> = s.shots.iter().filter(|x| x.ok == Some(true)).map(|x| x.id).collect();
            if v.is_empty() { *g = None; drop(g); self.say(tr("Що не дійшло, лишилось у телефоні")); return false; }
            s.at = shoot::At::Erase;
            droid::erase(&v);
        }
        !s.hidden && !s.shots.is_empty()
    }
    /// Лишити в телефоні. Надсилання триває, просто нічого не стираємо.
    fn film_keep(&mut self) { let mut g = shoot::NOW.lock().unwrap(); match g.as_mut() { Some(s) => { s.hidden = true; if s.at == shoot::At::Ask { s.at = shoot::At::Keep; } } None => {} } }
    fn filmed(&mut self, ui: &mut Ui, r: Rect) {
        let g = shoot::NOW.lock().unwrap();
        let Some(s) = g.as_ref() else { return };
        let ((n, ok, bad), name, ask) = (s.count(), s.name.clone(), s.at == shoot::At::Ask);
        drop(g);
        let mut k = Cut(r);
        line(ui, k.top(50.0), &tf("Знято для «{}»", &[&name]), bold(21.0), TEXT(), Align::Min);
        let two = [k.bottom(Z * 3.5), { k.bottom(Z * 0.55); k.bottom(Z * 3.5) }];
        let m = k.0.center().y - 40.0;
        let at = |y: f32, h: f32| Rect::from_min_size(pos2(k.0.left(), y), vec2(k.0.width(), h));
        line(ui, at(m - 70.0, 60.0), &tf("{} з {}", &[&ok, &n]), bold(52.0), TEXT(), Align::Min);
        line(ui, at(m, 24.0), &if ok == n { tr("Усе вже на ПК").to_string() } else if bad > 0 { tf("Не надіслано: {}", &[&bad]) } else { tr("Надсилаю на ПК").to_string() }, font(Z), if bad > 0 { WARN() } else { DIM() }, Align::Min);
        if ok + bad < n { meter(ui, at(m + 34.0, 8.0), ok as f32 / n as f32, BLUE()); }
        if ask {
            line(ui, at(two[1].top() - 74.0, 26.0), tr("Залишити в телефоні?"), bold(Z * 1.1), TEXT(), Align::Min);
            line(ui, at(two[1].top() - 46.0, 22.0), tr("Стираю лише те, що вже дійшло до ПК"), font(13.5), DIM(), Align::Min);
            if big(ui, two[1], None, tr("Залишити в телефоні й на ПК"), false, Z) { self.film_keep(); }
            if big(ui, two[0], None, tr("Лише на ПК"), true, Z * 1.05) { if let Some(s) = shoot::NOW.lock().unwrap().as_mut() { s.at = shoot::At::Only; } }
        } else {
            para(ui, pos2(k.0.left(), two[0].top() - 60.0), k.0.width(), tr("Щойно все дійде, Android спитає, чи видалити зняте з телефона."), font(13.5), DIM());
            if big(ui, two[0], None, tr("Сховати"), false, Z * 1.05) { self.film_keep(); }
        }
    }
    /// Хід передачі на весь екран.
    fn going(&mut self, ui: &mut Ui, r: Rect) {
        let all: Vec<_> = self.e.transfers().into_iter().filter(|t| self.watch.contains(&t.uid)).collect();
        let mut k = Cut(r);
        let foot = k.bottom(Z * 3.5);
        let Some(t) = all.iter().find(|t| t.live()).or(all.last()) else { line(ui, k.top(50.0), tr("Починаю…"), bold(21.0), TEXT(), Align::Min); if big(ui, foot, None, tr("Закрити"), false, Z * 1.08) { self.over_phone(); } return };
        if t.live() {
            line(ui, k.top(50.0), if t.out { tr("Надсилаю") } else { tr("Отримую") }, bold(21.0), TEXT(), Align::Min);
            let b = k.top(60.0);
            ui.painter().rect_filled(b, 10.0, PANEL());
            let mut n = Cut(b.shrink2(vec2(11.0, 0.0)));
            let d = self.devices.iter().find(|d| d.id == t.id).map_or_else(|| kind(&t.name), kind_of);
            tile(ui.painter(), Rect::from_center_size(n.left(38.0).center(), Vec2::splat(38.0)), d, TEXT());
            n.left(12.0);
            let c = n.0.center();
            line(ui, Rect::from_center_size(c - vec2(0.0, 10.0), vec2(n.0.width(), 22.0)), &t.name, bold(Z), TEXT(), Align::Min);
            line(ui, Rect::from_center_size(c + vec2(0.0, 11.0), vec2(n.0.width(), 20.0)), &if t.total > 0 { format!("{}, {}", what(&t.what), size(t.total)) } else { what(&t.what) }, font(13.5), DIM(), Align::Min);
            let m = k.0.center().y;
            let w = k.0.width();
            let at = |y: f32, h: f32| Rect::from_min_size(pos2(k.0.left(), y), vec2(w, h));
            if t.state == State::Waiting {
                let code = !t.code.is_empty();
                if code { line(ui, at(m - 70.0, 60.0), &t.code, bold(52.0), TEXT(), Align::Min); }
                para(ui, pos2(k.0.left(), m + 4.0), w, if code { tr("Такий самий код має бути на іншому екрані. Чекаю, поки там натиснуть «Прийняти».") } else { tr("Чекаю на відповідь") }, font(Z), DIM());
                wait_bar(ui, at(m + 74.0, 6.0));
            } else {
                let (d, z) = all.iter().fold((0, 0), |a, t| (a.0 + if t.state == State::Done { t.total } else { t.done }, a.1 + t.total));
                let p = d as f32 / z.max(1) as f32;
                line(ui, at(m - 92.0, 84.0), &format!("{:.0}%", p * 100.0), bold(74.0), TEXT(), Align::Min);
                meter(ui, at(m + 4.0, 8.0), p, BLUE());
                let s = match t.left() { Some(x) if t.state == State::Active && t.done < t.total => tf("Ще {}, {}/с", &[&left(x), &size(t.speed as u64)]), _ => status(t) };
                para(ui, pos2(k.0.left(), m + 22.0), w, &s, font(Z), DIM());
            }
            let can: Vec<_> = all.iter().filter(|t| t.can_pause()).collect();
            if !can.is_empty() {
                let still = can.iter().all(|t| t.state == State::Paused);
                k.bottom(Z * 0.55);
                if big(ui, k.bottom(Z * 3.2), None, if still { tr("Продовжити") } else { tr("Пауза") }, still, Z * 1.05) { for t in &can { self.e.pause(t.uid, !still); } }
            }
            let two = columns(foot, 2, 10.0);
            if big(ui, two[0], None, tr("Скасувати"), false, Z * 1.05) { for t in all.iter().filter(|t| t.live()) { self.e.cancel(t.uid); } }
            if big(ui, two[1], None, tr("Сховати"), false, Z * 1.05) { self.over_phone(); }
            return;
        }
        let ok = all.iter().all(|t| t.state == State::Done);
        let m = k.0.center().y;
        icon(ui.painter(), Rect::from_min_size(pos2(k.0.left() - 6.0, m - 120.0), Vec2::splat(76.0)), if ok { Ic::Check } else { Ic::Close }, if ok { TEXT() } else { WARN() }, 6.0);
        line(ui, Rect::from_min_size(pos2(k.0.left(), m - 32.0), vec2(k.0.width(), 42.0)), if !ok { ended(t.state) } else if t.out { tr("Надіслано") } else { tr("Отримано") }, bold(32.0), TEXT(), Align::Min);
        let s = if ok { format!("{}. {}", what(&t.what), tf(if t.out { "Кому: {}" } else { "Від кого: {}" }, &[&t.name])) } else if t.why.is_empty() { t.name.clone() } else { format!("{}. {}", t.name, lang::msg(&t.why)) };
        para(ui, pos2(k.0.left(), m + 16.0), k.0.width(), &s, font(Z), DIM());
        let paths: Vec<_> = all.iter().flat_map(|t| t.paths.clone()).collect();
        let done = if self.phone.outside { tr("Повернутися") } else { tr("Готово") };
        if ok && !t.out && !paths.is_empty() { if big(ui, foot, None, tr("Відкрити"), true, Z * 1.08) { self.show_paths(&paths); } k.bottom(Z * 0.55); if big(ui, k.bottom(Z * 3.5), None, done, false, Z * 1.08) { self.over_phone(); } }
        else if big(ui, foot, None, done, true, Z * 1.08) { self.over_phone(); }
    }
    pub(super) fn history_phone(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let log = self.log.clone();
        if log.is_empty() { para(ui, r.min + vec2(0.0, z), r.width(), tr("Тут з'являться надіслані й отримані файли"), font(z), DIM()); return; }
        let mut k = Cut(r);
        let b = k.bottom(z * 3.2);
        k.bottom(z * 0.6);
        if big(ui, b, None, tr("Відкрити папку «Завантаження»"), false, z) { droid::downloads(); }
        ui.scope_builder(UiBuilder::new().max_rect(k.0), |ui| ScrollArea::vertical().auto_shrink(false).show_rows(ui, z * 3.6, log.len(), |ui, n| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for q in &log[n] { let (r, _) = ui.allocate_exact_size(vec2(k.0.width(), z * 3.6), Sense::hover()); self.past(ui, r, q, z, true); }
        }));
    }
    pub(super) fn settings_phone(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let trouble = self.e.trouble.lock().unwrap().clone();
        let tall = Id::new("tall");
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let w = r.width();
            // Висота відома після першого малювання.
            let was = ui.data(|d| d.get_temp::<f32>(tall)).unwrap_or(z * 80.0);
            let (all, _) = ui.allocate_exact_size(vec2(w, was), Sense::hover());
            let mut k = Cut(all);
            if let Some(t) = trouble { line(ui, k.top(z * 2.0), &tf("Отримання не працює: {}", &[&lang::msg(&t)]), font(z), WARN(), Align::Min); }
            let head = |ui: &Ui, k: &mut Cut, s: &str| { line(ui, k.top(z * 1.7), s, bold(z * 0.92), TEXT(), Align::Min); k.top(4.0); };
            let small = |ui: &Ui, k: &mut Cut, s: &str| { k.top(z * 0.3); line(ui, k.top(z * 1.8), s, font(z * 0.9), DIM(), Align::Min); };
            let card = |ui: &Ui, k: &mut Cut| { let r = k.top(z * 3.7); k.top(6.0); ui.painter().rect_filled(r, 10.0, PANEL()); r.shrink2(vec2(14.0, 0.0)) };
            let info = |ui: &Ui, k: &mut Cut, a: &str, b: &str| { let r = k.top(z * 3.4); k.top(6.0); let q = ui.interact(r, ui.id().with(("info", a)), Sense::click()); ui.painter().rect_filled(r, 10.0, PANEL()); let i = r.shrink2(vec2(14.0, 0.0)); let x = line(ui, i, a, bold(z * 0.95), TEXT(), Align::Min); line(ui, i.with_min_x(i.left() + x + 14.0), b, font(z * 0.92), DIM(), Align::Max); q.clicked() };
            if info(ui, &mut k, tr("Назва"), &self.set.name) { droid::ask(2, tr("Назва телефона"), &self.set.name, tr("Зберегти"), false); }
            if info(ui, &mut k, tr("Зберігати в"), &format!("{}/{}", tr("Завантаження"), self.set.dest.file_name().unwrap_or_default().to_string_lossy())) { droid::downloads(); }
            k.top(z * 0.7);

            head(ui, &mut k, tr("Захист"));
            let forced = self.e.forced.load(SeqCst);
            let mut on = self.set.safe;
            let r = card(ui, &mut k);
            if switch(ui, r, tr("Захищений режим"), if forced { tr("Увімкнула ваша організація") } else { tr("Бачать і надсилають лише довірені") }, &mut on) && !forced { self.set.safe = on; self.devices_at = None; }
            let r = card(ui, &mut k);
            let mut lock = self.set.lock;
            let ask = switch(ui, r, tr("Питати, чи це ви"), tr("Перед чатом і новим пристроєм"), &mut lock);
            if self.set.safe {
                small(ui, &mut k, tr("Показатися поруч, хвилин"));
                let m = [1u8, 2, 5];
                if let Some(i) = segment(ui, k.top(z * 3.0), "beacon", m.iter().position(|x| *x == self.set.beacon).unwrap_or(1), &["1", "2", "5"]) { self.set.beacon = m[i]; }
                small(ui, &mut k, tr("Новим довіряти"));
                if let Some(i) = segment(ui, k.top(z * 3.0), "term", self.set.term.min(2) as usize, &[tr("Завжди"), tr("7 днів"), tr("1 день")]) { self.set.term = i as u8; self.e.term.store(i as u8, SeqCst); }
            } else {
                small(ui, &mut k, tr("Хто бачить цей телефон у мережі"));
                if let Some(i) = segment(ui, k.top(z * 3.0), "see", self.set.see_lan.min(2) as usize, &[tr("Усі"), tr("Довірені"), tr("Ніхто")]) { self.set.see_lan = i as u8; }
            }
            small(ui, &mut k, tr("Листування зникає"));
            if let Some(i) = segment(ui, k.top(z * 3.0), "vanish", self.set.vanish.min(2) as usize, &[tr("Ніколи"), tr("Через день"), tr("Після закриття")]) { self.set.vanish = i as u8; }
            k.top(z);

            head(ui, &mut k, tr("Отримання"));
            let safe = self.set.safe;
            for (n, (a, b, v)) in [(tr("Приймати файли"), tr("Нові пристрої завжди питають дозволу"), &mut self.set.files), (tr("Лише від довірених"), tr("Решті відмовляти без запиту"), &mut self.set.only_trusted), (tr("Сповіщення"), tr("Коли khort згорнуто"), &mut self.set.notify), (tr("Шукати без Wi-Fi"), tr("Через Bluetooth"), &mut self.set.near)].into_iter().enumerate() {
                // У захищеному режимі це й так увімкнено.
                if n == 1 && safe { continue; }
                let r = card(ui, &mut k);
                switch(ui, r, a, b, v);
            }
            if !droid::notes() && info(ui, &mut k, tr("Сповіщення вимкнено"), tr("Увімкнути")) { droid::notes_on(); }
            k.top(z * 0.7);

            head(ui, &mut k, tr("Вигляд і мова"));
            if let Some(i) = segment(ui, k.top(z * 3.0), "theme", self.set.theme.min(2) as usize, &[tr("Як у системі"), tr("Світлий"), tr("Темний")]) { self.set.theme = i as u8; }
            k.top(z * 0.5);
            let l = ["", "uk", "en"];
            if let Some(i) = segment(ui, k.top(z * 3.0), "lang", l.iter().position(|x| *x == self.set.lang).unwrap_or(0), &[tr("Як у системі"), "Українська", "English"]) { self.set.lang = l[i].into(); lang::set(&self.set.lang); }
            k.top(z * 0.8);
            if update::enabled() {
                use update::State as S;
                head(ui, &mut k, tr("Оновлення"));
                let r = card(ui, &mut k);
                switch(ui, r, tr("Перевіряти оновлення"), tr("Раз на добу, лише на GitHub"), &mut self.set.update);
                let act = match &self.upd.0 { S::Ready => tf("Оновити до {}", &[&self.upd.1.as_ref().map_or("", |i| &i.version)]), S::Loading(p) => tf("Завантажую, {}%", &[&(p * 100.0).round()]), S::Checking => tr("Перевіряю…").into(), S::Latest => tr("Найновіша версія").into(), S::Failed(e) => tr(e).into(), S::Idle => tr("Перевірити зараз").into() };
                if info(ui, &mut k, &tf("Версія {}", &[&VERSION]), &act) { match self.upd.0 { S::Ready => self.renew(ui.ctx()), S::Checking | S::Loading(_) => {} _ => self.check_update(ui.ctx().clone()) } }
            } else { line(ui, k.top(z * 1.5), &tf(if crate::TRIAL { "Версія {}, пробна" } else { "Версія {}" }, &[&VERSION]), font(z * 0.86), DIM(), Align::Min); }
            let h = k.0.top() - all.top() + z;
            if (h - was).abs() > 1.0 { ui.data_mut(|d| d.insert_temp(tall, h)); ui.ctx().request_repaint(); }
            if ask { self.want(After::Lock); }
        }));
        self.save();
    }
}
