//! Чат із довіреним пристроєм. На ПК окреме вікно, на телефоні екран. Малюється однаково.
use super::*;
use khort_core::engine::Msg as Said;

/// Що пишемо зараз: нове, відповідь на щось або виправлення свого.
#[derive(Clone, PartialEq)]
enum Job { New, Reply(String), Fix(String) }
/// Що вибрали в меню повідомлення.
enum Pick { Copy, Reply, Fix, Both, Here, Open(PathBuf), Link(String) }

pub struct Talk { e: Arc<Engine>, pub id: DeviceId, dev: Option<Device>, msgs: Vec<khort_core::engine::Msg>, at: Option<Instant>, draft: String, note: Option<(&'static str, Instant)>, sure: Option<Instant>, job: Job, /// Недописане нове, поки виправляємо старе.
    kept: String, /// До якого повідомлення прокрутити й підсвітити його.
    jump: Option<(String, Instant)>, pub open: bool, /// Знімок екрана, вставлений у чат, але ще не надісланий.
    #[cfg(not(mobile))] shot: Option<(PathBuf, TextureHandle)>, #[cfg(mobile)] pub back: bool, #[cfg(not(mobile))] pub key: u64, #[cfg(not(mobile))] fresh: bool }
impl Talk {
    pub fn new(e: Arc<Engine>, id: DeviceId) -> Self {
        Self { e, id, dev: None, msgs: vec![], at: None, draft: String::new(), note: None, sure: None, job: Job::New, kept: String::new(), jump: None, open: true, #[cfg(not(mobile))] shot: None, #[cfg(mobile)] back: false, #[cfg(not(mobile))] key: now() ^ wire_key(), #[cfg(not(mobile))] fresh: true }
    }
    fn pull(&mut self) {
        if self.at.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) { return; }
        self.at = Some(Instant::now());
        self.dev = self.e.device(self.id).filter(|d| d.trusted);
        let m = self.e.chat(self.id);
        if m != self.msgs { for x in &m { rare(&x.text); } self.msgs = m; }
        // Забули або строк довіри минув: листування більше немає.
        if self.dev.is_none() { self.open = false; }
    }
    pub fn close(&mut self) { self.open = false; self.e.close_chat(self.id); }
    #[cfg(not(mobile))]
    pub fn view(&self) -> ViewportId { ViewportId::from_hash_of(("chat", self.id.0, self.key)) }
    #[cfg(not(mobile))]
    pub fn name(&self) -> String { self.dev.as_ref().map(|d| d.name.clone()).or_else(|| self.e.known(self.id).map(|k| k.name)).unwrap_or_default() }
    fn say(&mut self, t: &str) {
        let done = match &self.job { Job::New => self.e.say(self.id, t), Job::Reply(m) => self.e.say_to(self.id, t, Some(m.clone())), Job::Fix(m) => self.e.amend(self.id, m, t) };
        if done { self.at = None; self.stop(); }
    }
    /// Далі пишемо звичайне нове повідомлення.
    fn stop(&mut self) { if matches!(self.job, Job::Fix(_)) { self.draft = std::mem::take(&mut self.kept); } self.job = Job::New; }
    fn hint(&mut self, s: &'static str) { self.note = Some((s, Instant::now())); }
    fn pick(&mut self, m: &Said, p: Pick) {
        match p {
            Pick::Copy => { clipboard(&m.text); self.hint(tr("Скопійовано")); }
            Pick::Open(p) => reveal(&p),
            Pick::Link(u) => browse(&u),
            Pick::Here => { self.e.drop_msg(self.id, &m.id); self.at = None; }
            // Стара версія на тому боці змін не розуміє: чесно кажемо до того, як людина щось напише.
            Pick::Both | Pick::Fix if m.ok && !self.e.amends(self.id) => self.hint(tr("На тому пристрої старіший khort. Оновіть його")),
            Pick::Both => { self.e.erase(self.id, &m.id); self.at = None; }
            Pick::Reply => { self.stop(); self.job = Job::Reply(m.id.clone()); self.write(""); }
            Pick::Fix => { self.stop(); self.kept = std::mem::take(&mut self.draft); self.job = Job::Fix(m.id.clone()); self.write(&m.text); }
        }
    }
    /// На ПК ставимо курсор у рядок, на телефоні відкриваємо віконце для тексту.
    fn write(&mut self, t: &str) {
        #[cfg(not(mobile))]
        { if !t.is_empty() { self.draft = t.into(); } self.fresh = true; }
        #[cfg(mobile)]
        { let _ = crate::droid::ask(4, if matches!(self.job, Job::Fix(_)) { tr("Виправити") } else { tr("Відповісти") }, t, if matches!(self.job, Job::Fix(_)) { tr("Зберегти") } else { tr("Надіслати") }, true); }
    }
    /// Телефон: людина дописала у віконці.
    #[cfg(mobile)]
    pub fn typed(&mut self, t: &str) { self.say(t); }
    #[cfg(not(mobile))]
    fn menu_at(&self, q: &Response, m: &Said) -> Option<Pick> { Self::list(q, m, true) }
    fn menu(&self, q: &Response, m: &Said) -> Option<Pick> { Self::list(q, m, cfg!(mobile)) }
    /// left: відкривається звичайним натисканням, інакше правою кнопкою.
    fn list(q: &Response, m: &Said, left: bool) -> Option<Pick> {
        const W: f32 = if cfg!(mobile) { 250.0 } else { 200.0 };
        let mut out = None;
        let mut v: Vec<(Ic, &str, Pick)> = vec![];
        match &m.file {
            Some(f) => if let Some(p) = f.iter().find(|p| p.exists()) { v.push((Ic::Folder, if cfg!(mobile) { tr("Відкрити") } else { tr("Показати в папці") }, Pick::Open(p.clone()))); },
            None if !m.gone => {
                if let Some(u) = link(&m.text) { v.push((Ic::Out, tr("Відкрити посилання"), Pick::Link(u))); }
                v.push((Ic::Copy, tr("Скопіювати"), Pick::Copy));
                v.push((Ic::Reply, tr("Відповісти"), Pick::Reply));
                if m.mine() { v.push((Ic::Pen, tr("Виправити"), Pick::Fix)); v.push((Ic::Bin, tr("Видалити в обох"), Pick::Both)); }
            }
            None => {}
        }
        v.push((Ic::Close, tr("Прибрати лише тут"), Pick::Here));
        let show = |ui: &mut Ui| {
            ui.set_min_width(W);
            ui.spacing_mut().item_spacing.y = 1.0;
            for (i, t, p) in v {
                let (r, q) = ui.allocate_exact_size(vec2(W, if cfg!(mobile) { 46.0 } else { 30.0 }), Sense::click());
                if q.hovered() { ui.painter().rect_filled(r, 6.0, HOVER()); }
                let mut k = Cut(r.shrink2(vec2(9.0, 0.0)));
                icon(ui.painter(), Rect::from_center_size(k.left(18.0).center(), Vec2::splat(17.0)), i, DIM(), 1.6);
                k.left(9.0);
                line(ui, k.0, t, font(if cfg!(mobile) { 15.5 } else { 13.5 }), TEXT(), Align::Min);
                if q.clicked() { out = Some(p); ui.close(); }
            }
        };
        if left { Popup::menu(q).show(show); } else { Popup::context_menu(q).show(show); }
        out
    }
    /// front: людина дивиться саме сюди, тож усе прочитано.
    pub fn draw(&mut self, ui: &mut Ui, r: Rect, z: f32, front: bool) {
        self.pull();
        { let mut g = self.e.reading.lock().unwrap(); if front { *g = Some(self.id); } else if *g == Some(self.id) { *g = None; } }
        if front { self.e.read(self.id); }
        let Some(d) = self.dev.clone() else { return };
        let mut k = Cut(r);
        // Хто це
        let mut h = Cut(k.top(z * 3.2));
        #[cfg(not(mobile))]
        { tile(ui.painter(), Rect::from_center_size(h.left(z * 2.5).center(), Vec2::splat(z * 2.5)), pages::kind_of(&d), TEXT()); h.left(z * 0.75); }
        // На телефоні на цьому місці «назад».
        #[cfg(mobile)]
        {
            let b = h.left(z * 1.6).expand2(vec2(z * 0.4, 0.0));
            icon(ui.painter(), Rect::from_center_size(b.center() - vec2(z * 0.2, 0.0), Vec2::splat(z * 1.1)), Ic::Back, TEXT(), 2.2);
            self.back |= ui.interact(b, ui.id().with("back"), Sense::click()).clicked();
        }
        if !self.msgs.is_empty() {
            let sure = self.sure.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
            let s = if sure { tr("Точно очистити?") } else { tr("Очистити") };
            let w = ui.painter().layout_no_wrap(s.into(), font(z * 0.86), DIM()).size().x;
            let b = h.right(w);
            let q = ui.interact(b.expand2(vec2(z * 0.4, 0.0)), ui.id().with("clear"), Sense::click());
            line(ui, b.expand(1.0), s, font(z * 0.86), if sure { WARN() } else if q.hovered() { TEXT() } else { DIM() }, Align::Max);
            if q.clicked() { if sure { self.e.clear_chat(self.id); self.sure = None; self.at = None; } else { self.sure = Some(Instant::now()); } }
            h.right(z * 0.6);
        }
        let c = h.0.center();
        line(ui, Rect::from_center_size(c - vec2(0.0, z * 0.62), vec2(h.0.width(), z * 1.4)), &d.name, bold(z), TEXT(), Align::Min);
        let mut s = Rect::from_center_size(c + vec2(0.0, z * 0.66), vec2(h.0.width(), z * 1.2));
        dot(ui.painter(), pos2(s.left() + 4.0, s.center().y), if d.online() { GREEN() } else { OFF() });
        s.min.x += z * 0.9;
        line(ui, s, if d.online() { tr("На зв'язку") } else { tr("Вимкнений, отримає пізніше") }, font(z * 0.86), DIM(), Align::Min);
        k.top(z * 0.5);
        // Рядок, де пишуть
        let rows = if cfg!(mobile) { 1 } else { self.draft.lines().count().max(1).min(5) + usize::from(self.draft.ends_with('\n')) };
        let mut b = Cut(k.bottom(z * (1.9 + 1.3 * rows as f32)));
        k.bottom(z * 0.6);
        let hb = z * 3.2;
        let add = Rect::from_min_size(pos2(b.0.left(), b.0.bottom() - hb), Vec2::splat(hb));
        b.left(hb + z * 0.5);
        #[cfg(not(mobile))]
        let go = Rect::from_min_size(pos2(b.0.right() - hb, b.0.bottom() - hb), Vec2::splat(hb));
        #[cfg(not(mobile))]
        b.right(hb + z * 0.5);
        let q = ui.interact(add, ui.id().with("file"), Sense::click());
        ui.painter().rect(add, 10.0, if q.hovered() { SOFT() } else { Color32::TRANSPARENT }, Stroke::new(1.0_f32, EDGE()), StrokeKind::Inside);
        icon(ui.painter(), Rect::from_center_size(add.center(), Vec2::splat(z * 1.4)), Ic::Add, TEXT(), 2.0);
        if q.clicked() { self.file(ui.ctx()); }
        ui.painter().rect(b.0, 10.0, PANEL(), Stroke::new(1.0_f32, EDGE()), StrokeKind::Inside);
        #[cfg(mobile)]
        {
            let q = ui.interact(b.0, ui.id().with("write"), Sense::click());
            line(ui, b.0.shrink2(vec2(z * 0.9, 0.0)), tr("Повідомлення"), font(z), DIM(), Align::Min);
            if q.clicked() { self.job = Job::New; } if q.clicked() && !crate::droid::ask(4, &d.name, "", tr("Надіслати"), true) { self.say("ok"); }
        }
        #[cfg(not(mobile))]
        {
            let t = TextEdit::multiline(&mut self.draft).id_salt("draft").frame(false).font(font(z)).text_color(TEXT()).hint_text(RichText::new(tr("Повідомлення")).color(DIM())).desired_rows(rows).char_limit(10_000).return_key(Some(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))).margin(Margin::ZERO);
            let q = ui.put(b.0.shrink2(vec2(z * 0.9, z * 0.9)), t);
            if std::mem::take(&mut self.fresh) {
                q.request_focus();
                // Виправляють здебільшого кінець: курсор туди.
                if !self.draft.is_empty() { let mut t = TextEdit::load_state(ui.ctx(), q.id).unwrap_or_default(); t.cursor.set_char_range(Some(text::CCursorRange::one(text::CCursor::new(self.draft.chars().count())))); t.store(ui.ctx(), q.id); }
            }
            if (q.has_focus() || self.shot.is_some()) && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift) { self.post(); }
        }
        #[cfg(not(mobile))]
        {
            let on = !self.draft.trim().is_empty() || self.shot.is_some();
            let q = ui.interact(go, ui.id().with("go"), Sense::click());
            ui.painter().rect_filled(go, 10.0, if !on { SOFT() } else if q.hovered() { HOT() } else { LIGHT() });
            icon(ui.painter(), Rect::from_center_size(go.center(), Vec2::splat(z * 1.4)), Ic::Up, if on { INK() } else { DIM() }, 2.2);
            if q.clicked() && on { self.post(); }
        }
        if self.job != Job::New && !cfg!(mobile) {
            let (i, t, id) = match &self.job { Job::Fix(m) => (Ic::Pen, tr("Виправлення"), m.clone()), Job::Reply(m) => (Ic::Reply, tr("Відповідь"), m.clone()), Job::New => unreachable!() };
            match self.msgs.iter().find(|m| m.id == id && !m.gone).map(|m| m.text.clone()) {
                // Поки відповідали, повідомлення зникло.
                None => self.stop(),
                Some(s) => {
                    let b = k.bottom(z * 3.2);
                    k.bottom(z * 0.4);
                    ui.painter().rect_filled(b, 10.0, PANEL());
                    let mut n = Cut(b.shrink2(vec2(z * 0.8, 0.0)));
                    icon(ui.painter(), Rect::from_center_size(n.left(z * 1.2).center(), Vec2::splat(z * 1.2)), i, BLUE(), 1.8);
                    n.left(z * 0.7);
                    if icon_button(ui, Rect::from_center_size(n.right(z * 2.2).center(), Vec2::splat(z * 2.2)), Ic::Close, tr("Не треба"), DIM()) { self.stop(); }
                    let c = n.0.center();
                    line(ui, Rect::from_center_size(c - vec2(0.0, z * 0.65), vec2(n.0.width(), z * 1.3)), t, bold(z * 0.84), BLUE(), Align::Min);
                    line(ui, Rect::from_center_size(c + vec2(0.0, z * 0.6), vec2(n.0.width(), z * 1.3)), &s, font(z * 0.86), DIM(), Align::Min);
                }
            }
        }
        #[cfg(not(mobile))]
        if let Some((p, t)) = &self.shot {
            let (p, t) = (p.clone(), t.clone());
            let b = k.bottom(z * 5.4);
            k.bottom(z * 0.4);
            ui.painter().rect_filled(b, 10.0, PANEL());
            let mut n = Cut(b.shrink(z * 0.6));
            let s = t.size_vec2();
            let f = (n.0.height() / s.y).min(z * 9.0 / s.x);
            let i = Rect::from_min_size(n.0.min, s * f);
            ui.painter().image(t.id(), i, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            n.left(i.width() + z * 0.8);
            if icon_button(ui, Rect::from_center_size(n.right(z * 2.2).center(), Vec2::splat(z * 2.2)), Ic::Close, tr("Прибрати"), DIM()) { let _ = std::fs::remove_file(&p); self.shot = None; }
            let c = n.0.center();
            line(ui, Rect::from_center_size(c - vec2(0.0, z * 0.7), vec2(n.0.width(), z * 1.4)), tr("Знімок екрана"), bold(z * 0.92), TEXT(), Align::Min);
            line(ui, Rect::from_center_size(c + vec2(0.0, z * 0.7), vec2(n.0.width(), z * 1.3)), tr("Enter надсилає"), font(z * 0.84), DIM(), Align::Min);
        }
        // Файли, що йдуть просто зараз
        for t in self.e.transfers().iter().filter(|t| t.id == self.id && t.live()).take(2) {
            let mut n = Cut(k.bottom(z * 2.4));
            let p = t.done as f32 / t.total.max(1) as f32;
            let l = n.top(z * 1.5);
            let a = line(ui, l, &if t.state == State::Active { format!("{:.0}%", p * 100.0) } else { status(t) }, font(z * 0.86), DIM(), Align::Max);
            line(ui, l.with_max_x(l.right() - a - z), &format!("{}: {}", if t.out { tr("Надсилаю") } else { tr("Отримую") }, what(&t.what)), font(z * 0.86), DIM(), Align::Min);
            meter(ui, n.top(4.0), p, BLUE());
        }
        // Листування
        if self.msgs.is_empty() {
            let c = k.0.center();
            line(ui, Rect::from_center_size(c - vec2(0.0, z * 0.8), vec2(k.0.width(), z * 1.6)), tr("Тут ще порожньо"), bold(z), TEXT(), Align::Center);
            line(ui, Rect::from_center_size(c + vec2(0.0, z * 0.8), vec2(k.0.width(), z * 1.5)), tr("Прочитаєте це лише ви двоє"), font(z * 0.9), DIM(), Align::Center);
        } else {
            let area = k.0;
            let mut chosen: Option<(Said, Pick)> = None;
            let msgs = std::mem::take(&mut self.msgs);
            let mut jump = self.jump.take().filter(|j| j.1.elapsed() < Duration::from_millis(1600));
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| ScrollArea::vertical().id_salt("talk").auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let w = area.width();
                let last = msgs.iter().rposition(|m| m.out && !m.gone);
                let mut day_was = 0;
                for (i, m) in msgs.iter().enumerate() {
                    let (time, d) = clock(m.time);
                    if d != day_was { day_was = d; let (r, _) = ui.allocate_exact_size(vec2(w, z * 2.2), Sense::hover()); line(ui, r, &if d == clock(now()).1 { tr("Сьогодні").into() } else { day(d) }, font(z * 0.82), DIM(), Align::Center); }
                    let words = if m.gone { tr("Повідомлення видалено").into() } else { match &m.file { Some(_) => what(&m.text), None => m.text.clone() } };
                    let pad = if m.file.is_some() || m.gone { z * 1.7 } else { 0.0 };
                    let col = if m.gone { DIM() } else { TEXT() };
                    let most = (w * 0.8).min(z * 44.0) - z * 1.8;
                    let g = ui.painter().layout(words, font(z), col, most);
                    // Уривок того, на що відповіли.
                    let re = m.re.as_ref().map(|r| match msgs.iter().find(|x| x.id == *r) { Some(x) if x.gone => tr("Повідомлення видалено").to_string(), Some(x) => x.text.chars().take(120).collect(), None => tr("Повідомлення вже прибрано").into() });
                    let rw = re.as_ref().map_or(0.0, |t| ui.painter().layout_no_wrap(t.replace('\n', " "), font(z * 0.86), DIM()).size().x.min(most) + z * 0.8);
                    let top = if re.is_some() { z * 1.7 } else { 0.0 };
                    let size = vec2((g.size().x + pad).max(rw), g.size().y + top) + vec2(z * 1.8, z * 1.1);
                    let (r, _) = ui.allocate_exact_size(vec2(w, size.y), Sense::hover());
                    if let Some(j) = &jump { if j.0 == m.id && j.1.elapsed() < Duration::from_millis(100) { ui.scroll_to_rect(r, Some(Align::Center)); } }
                    let b = Rect::from_min_size(pos2(if m.out { r.right() - size.x } else { r.left() }, r.top()), size);
                    let q = ui.interact(b, ui.id().with(("m", &m.id)), Sense::click());
                    if ui.is_rect_visible(r) {
                        ui.painter().rect_filled(b, 10.0, if m.out && !m.gone { SOFT() } else { PANEL() });
                        if q.hovered() { ui.painter().rect_filled(b, 10.0, VEIL()); }
                        if jump.as_ref().is_some_and(|j| j.0 == m.id) { ui.painter().rect_stroke(b, 10.0, Stroke::new(2.0_f32, BLUE()), StrokeKind::Inside); }
                        let o = b.min + vec2(z * 0.9, z * 0.55);
                        if let (Some(t), Some(id)) = (&re, &m.re) {
                            let l = Rect::from_min_size(o, vec2(size.x - z * 1.8, z * 1.3));
                            ui.painter().rect_filled(l.with_max_x(l.left() + 2.5), 1.0, BLUE());
                            line(ui, l.with_min_x(l.left() + z * 0.7), t, font(z * 0.86), DIM(), Align::Min);
                            let a = ui.interact(l, ui.id().with(("re", &m.id)), Sense::click());
                            if a.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                            if a.clicked() { jump = Some((id.clone(), Instant::now())); ui.ctx().request_repaint(); }
                        }
                        if pad > 0.0 { icon(ui.painter(), Rect::from_center_size(pos2(b.left() + z * 1.4, o.y + top + z * 0.6), Vec2::splat(z * 1.15)), if m.gone { Ic::Bin } else { Ic::File }, col, 1.8); }
                        ui.painter().galley(o + vec2(pad, top), g, col);
                    }
                    if let Some(p) = self.menu(&q, m) { chosen = Some((m.clone(), p)); }
                    // Поруч із повідомленням під мишею є кнопка: меню правою кнопкою знають не всі.
                    #[cfg(not(mobile))]
                    {
                        let a = Rect::from_center_size(pos2(if m.out { b.left() - z * 1.2 } else { b.right() + z * 1.2 }, b.center().y), Vec2::splat(z * 1.9));
                        if ui.rect_contains_pointer(b.union(a)) || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&ui.interact(a, ui.id().with(("more", &m.id)), Sense::hover()))) {
                            let q = ui.interact(a, ui.id().with(("more", &m.id)), Sense::click());
                            if q.hovered() { ui.painter().rect_filled(a, 7.0, SOFT()); }
                            icon(ui.painter(), Rect::from_center_size(a.center(), Vec2::splat(16.0)), Ic::More, DIM(), 2.2);
                            if let Some(p) = self.menu_at(&q, m) { chosen = Some((m.clone(), p)); }
                        }
                        // Просте клацання: текст у буфер, файл у папці.
                        if q.clicked() && !m.gone { chosen = Some((m.clone(), match &m.file { Some(v) => match v.iter().find(|p| p.exists()) { Some(p) => Pick::Open(p.clone()), None => continue }, None => Pick::Copy })); }
                    }
                    // Час лише під останнім у розмові поспіль, а стан лише там, де він важить.
                    let end = msgs.get(i + 1).is_none_or(|n| n.out != m.out || n.time > m.time + 180 || clock(n.time).1 != d);
                    let mut s = if end { time } else { String::new() };
                    let mut add = |t: &str| { if !s.is_empty() { s += " · "; } s += t; };
                    if m.edited { add(tr("змінено")); }
                    if m.out && (!m.ok || m.todo) { add(tr("Чекає")); } else if m.out && Some(i) == last { add(tr("Доставлено")); }
                    if s.is_empty() { ui.add_space(z * 0.3); } else {
                        let (r, _) = ui.allocate_exact_size(vec2(w, z * 1.5), Sense::hover());
                        line(ui, r.shrink2(vec2(z * 0.2, 0.0)), &s, font(z * 0.8), DIM(), if m.out { Align::Max } else { Align::Min });
                        ui.add_space(z * 0.5);
                    }
                }
            }));
            self.msgs = msgs;
            self.jump = jump;
            if self.jump.is_some() { ui.ctx().request_repaint_after(Duration::from_millis(100)); }
            if let Some((m, p)) = chosen { self.pick(&m, p); }
        }
        if let Some((s, t)) = self.note { if t.elapsed() < Duration::from_secs(2) { let w = ui.painter().layout_no_wrap(s.into(), font(z * 0.9), TEXT()).size().x + z * 1.8; let q = Rect::from_center_size(pos2(k.0.center().x, k.0.bottom() - z * 1.6), vec2(w, z * 2.2)); ui.painter().rect(q, 8.0, SOFT(), Stroke::new(1.0_f32, EDGE()), StrokeKind::Inside); line(ui, q, s, font(z * 0.9), TEXT(), Align::Center); } else { self.note = None; } }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
    #[cfg(not(mobile))]
    fn post(&mut self) {
        if let Some((p, _)) = self.shot.take() { self.e.send(&[self.id], Payload::Files(vec![p])); }
        let t = std::mem::take(&mut self.draft);
        self.say(&t);
    }
    /// Ctrl+V: малюнок чекає над рядком, доки людина його не надішле.
    #[cfg(not(mobile))]
    fn paste(&mut self, ctx: &Context) {
        let Some(s) = crate::screen::take(&self.e.shots()) else { return };
        if let Some((p, _)) = self.shot.take() { let _ = std::fs::remove_file(p); }
        self.shot = Some((s.path, ctx.load_texture("shot", s.small, TextureOptions::LINEAR)));
    }
    #[cfg(mobile)]
    fn file(&mut self, _: &Context) { crate::droid::pick(false); }
    #[cfg(not(mobile))]
    fn file(&mut self, ctx: &Context) {
        let (e, id, x) = (self.e.clone(), self.id, ctx.clone());
        std::thread::spawn(move || if let Some(v) = rfd::FileDialog::new().pick_files() { e.send(&[id], Payload::Files(v)); x.request_repaint(); });
    }
}
/// Перше посилання в тексті. Лише звичайні адреси сайтів: решту відкривати одним натисканням небезпечно.
fn link(s: &str) -> Option<String> {
    // Невидимі знаки й зміна напрямку тексту показали б одну адресу, а відкрили б іншу.
    let sly = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    s.split_whitespace().find(|w| !w.contains(sly) && (w.starts_with("https://") || w.starts_with("http://")) && w.len() > 10).map(|w| w.trim_end_matches(['.', ',', ';', ')', '»', '"', '!', '?']).to_string())
}
fn reveal(p: &std::path::Path) {
    #[cfg(windows)]
    crate::win::reveal(p);
    #[cfg(mobile)]
    crate::droid::open(p);
    #[cfg(all(desk, not(mobile)))]
    crate::nix::reveal(p);
}
#[cfg(not(mobile))]
fn wire_key() -> u64 { static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1); N.fetch_add(1 << 40, SeqCst) }

/// Окреме вікно на ПК. Воно живе саме по собі: головне можна сховати до годинника.
#[cfg(not(mobile))]
pub fn window(ctx: &Context, t: &Arc<Mutex<Talk>>) {
    let (id, title) = { let g = t.lock().unwrap(); (g.view(), g.name()) };
    let b = ViewportBuilder::default().with_title(title).with_inner_size(crate::sizes::get("chat").map_or([400.0, 560.0], |v| [v[0].max(320.0), v[1].max(360.0)])).with_min_inner_size([320.0, 360.0]).with_decorations(false).with_app_id("khort");
    let t = t.clone();
    ctx.show_viewport_deferred(id, b, move |ctx, _| {
        let mut g = t.lock().unwrap();
        let front = ctx.input(|i| i.viewport().focused.unwrap_or(false) && !i.viewport().minimized.unwrap_or(false));
        if front && eframe::PASTE.swap(false, SeqCst) { g.paste(ctx); }
        let got: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !got.is_empty() && g.open { g.e.send(&[g.id], Payload::Files(got)); }
        // Esc спершу скасовує відповідь чи виправлення, а вже потім закриває чат.
        let esc = ctx.input(|i| i.key_pressed(Key::Escape)) && !Popup::is_any_open(ctx);
        let back = esc && g.job != Job::New;
        if back { g.stop(); }
        // Стрілка вгору в порожньому рядку: виправити останнє своє.
        if g.job == Job::New && g.draft.is_empty() && ctx.input(|i| i.key_pressed(Key::ArrowUp) && i.modifiers.is_none()) { if let Some(m) = g.msgs.iter().rev().find(|m| m.mine()).cloned() { g.pick(&m, Pick::Fix); } }
        let mut bye = ctx.input(|i| i.viewport().close_requested()) || esc && !back;
        CentralPanel::default().frame(Frame::NONE.fill(BG())).show(ctx, |ui| {
            let all = ui.max_rect();
            let mut k = Cut(all);
            let r = k.top(TITLE);
            let q = ui.interact(r, ui.id().with("bar"), Sense::click_and_drag());
            if q.drag_started() { ctx.send_viewport_cmd(ViewportCommand::StartDrag); }
            let mut n = Cut(r.shrink2(vec2(4.0, 2.0)));
            n.left(PAD - 4.0);
            bye |= icon_button(ui, n.right(34.0), Ic::Close, tr("Закрити"), DIM());
            if icon_button(ui, n.right(34.0), Ic::Min, tr("Згорнути"), DIM()) { ctx.send_viewport_cmd(ViewportCommand::Minimized(true)); }
            line(ui, n.0, tr("Чат"), font(13.0), DIM(), Align::Min);
            if g.open { g.draw(ui, Rect::from_min_max(k.0.min + vec2(PAD, 0.0), k.0.max - vec2(PAD, PAD)), 15.0, front); }
            ui.painter().rect_stroke(all, 0.0, Stroke::new(1.0_f32, LINE()), StrokeKind::Inside);
            edges(ui, all);
            let (t, r, still) = ctx.input(|i| (i.time, i.viewport_rect().size(), i.viewport().maximized.unwrap_or(false) || i.viewport().minimized.unwrap_or(false)));
            if !still { crate::sizes::see("chat", [400.0, 560.0], r.into(), t); }
        });
        if bye || !g.open { if g.open { g.close(); } ctx.send_viewport_cmd(ViewportCommand::Visible(false)); }
    });
}
