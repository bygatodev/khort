//! Екран «через браузер»: код, який відкриває сторінку в кого завгодно в цій самій мережі.
use super::*;
impl App {
    /// files порожній: лише прийняти.
    pub(super) fn browser(&mut self, files: Vec<PathBuf>) {
        match self.e.web(&files, lang::english()) { Ok(w) => { self.web = Some(w); self.step = Step::Web; } Err(e) => self.say(lang::msg(&e)) }
    }
    /// Екран закрито: сервер зникає, щойно догрузиться розпочате.
    pub(super) fn browser_tick(&mut self) { if self.step != Step::Web && self.web.as_ref().is_some_and(|w| w.stat().busy == 0) { self.web = None; } if self.step == Step::Web && self.web.as_ref().is_none_or(|w| w.idle() > 900) { self.web = None; self.step = Step::Home; } }
    pub(super) fn web_page(&mut self, ui: &mut Ui, r: Rect, z: f32) {
        let Some(w) = &self.web else { return };
        let (Some(u), st) = (w.url(), w.stat()) else { para(ui, r.min, r.width(), tr("Увімкніть Wi-Fi або під'єднайте кабель."), font(z), DIM()); return };
        let mut k = Cut(r);
        let foot = k.bottom(z * 3.3);
        let got = w.got();
        let state = if st.busy > 0 && st.moved > 0 { tf("Передаю, {}", &[&size(st.moved)]) } else { match (st.given, st.got) { (0, 0) => tr("Чекаю").to_string(), (g, 0) => tf("Забрали файлів: {}", &[&g]), (0, g) => tf("Отримано файлів: {}", &[&g]), (a, b) => format!("{}, {}", tf("Забрали файлів: {}", &[&a]), tf("Отримано файлів: {}", &[&b])) } };
        k.bottom(z * 0.4);
        line(ui, k.bottom(z * 1.8), &state, bold(z), TEXT(), Align::Center);
        let t = if w.files() > 0 { tr("Наведіть камеру й забирайте") } else { tr("Наведіть камеру й надсилайте") };
        let s = tr("Обидва мають бути в одному Wi-Fi. Без шифрування, тож не для таємного.");
        let n = (k.0.width() * 0.72).min(k.0.height() - z * 8.6).clamp(120.0, 340.0);
        let y = k.0.center().y - (n + z * 7.8) / 2.0;
        qr(ui, Rect::from_center_size(pos2(k.0.center().x, y + n / 2.0), Vec2::splat(n)), &u);
        let at = |d: f32, h: f32| Rect::from_min_size(pos2(k.0.left(), y + n + z * d), vec2(k.0.width(), z * h));
        line(ui, at(0.9, 1.8), t, bold(z * 1.2), TEXT(), Align::Center);
        // Адресу можна й набрати, якщо камери немає.
        let q = ui.interact(at(2.8, 1.5), ui.id().with("url"), Sense::click());
        line(ui, q.rect, &u, font(z * 0.82), if q.hovered() { TEXT() } else { DIM() }, Align::Center);
        let mut j = text::LayoutJob::simple(s.into(), font(z * 0.88), DIM(), k.0.width().min(z * 24.0));
        j.halign = Align::Center;
        let g = ui.painter().layout_job(j);
        ui.painter().galley(pos2(k.0.center().x, y + n + z * 4.6), g, DIM());
        if q.clicked() { clipboard(&u); self.say(tr("Скопійовано")); }
        let show = !got.is_empty();
        if show { let two = columns(foot, 2, 10.0); if big(ui, two[0], None, tr("Показати файли"), false, z) { self.show_paths(&got); } if big(ui, two[1], None, tr("Готово"), true, z) { self.home(); } } else if big(ui, foot, None, tr("Готово"), false, z * 1.05) { self.home(); }
        ui.ctx().request_repaint_after(Duration::from_millis(400));
    }
}
use super::pages::{big, qr};
