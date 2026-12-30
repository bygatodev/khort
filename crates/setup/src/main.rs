//! Вікно встановлення в стилі khort. Програма вбудована цілком; ярлики й реєстр робить вона сама з ключем --register.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[path = "../../../app/src/lang.rs"]
#[allow(dead_code)]
mod lang;
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};
use lang::english;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

static EXE: &[u8] = include_bytes!(env!("KHORT_EXE_FILE"));
static LICENSES: &[u8] = include_bytes!("../../../LICENSES.txt");
/// Пробна версія ставиться поруч зі звичайною й нічого в ній не змінює.
const TRIAL: bool = option_env!("KHORT_TRIAL").is_some();
const ID: &str = if TRIAL { "khort-proba" } else { "khort" };
const SIZE: Vec2 = vec2(720.0, 448.0);
const SIDE: f32 = 264.0;
const fn c(r: u8, g: u8, b: u8) -> Color32 { Color32::from_rgb(r, g, b) }
const BG: Color32 = c(23, 24, 26);
const PANEL: Color32 = c(33, 35, 38);
const LINE: Color32 = c(107, 111, 119);
const HOVER: Color32 = c(51, 54, 59);
const TEXT: Color32 = c(243, 244, 245);
const DIM: Color32 = c(176, 180, 187);
const BLUE: Color32 = c(47, 134, 240);
const INK: Color32 = c(23, 24, 26);
const LIGHT: Color32 = c(233, 235, 237);
const WARN: Color32 = c(255, 158, 120);
fn bold(s: f32) -> FontId { FontId::new(s, FontFamily::Name("b".into())) }
fn font(s: f32) -> FontId { FontId::proportional(s) }
fn t(uk: &'static str, en: &'static str) -> &'static str { if english() { en } else { uk } }

enum Step { Choose, Work(Instant, Receiver<Result<(), String>>), Done, Failed(String) }
struct Setup { step: Step, dir: PathBuf, update: bool, desk: bool, menu: bool, auto_start: bool, wall: bool, lang: Option<bool>, picked: Option<Receiver<PathBuf>>, silent: Option<u32>, begun: bool }

fn installed() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let k = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(format!(r"Software\{ID}")).ok()?;
        return Some(PathBuf::from(k.get_value::<String, _>("Dir").ok()?)).filter(|d| d.join("khort.exe").is_file());
    }
    #[cfg(not(windows))]
    None
}
/// Номер уже встановленої версії.
fn version(id: &str) -> Option<String> {
    #[cfg(windows)]
    { return winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{id}")).ok()?.get_value::<String, _>("DisplayVersion").ok(); }
    #[cfg(not(windows))]
    { let _ = id; None }
}
fn wait_for(pid: u32) {
    #[cfg(windows)]
    if pid != 0 {
        #[link(name = "kernel32")]
        extern "system" { fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize; fn WaitForSingleObject(h: isize, ms: u32) -> u32; fn CloseHandle(h: isize) -> i32; }
        unsafe { let h = OpenProcess(0x0010_0000, 0, pid); if h != 0 { WaitForSingleObject(h, 20_000); CloseHandle(h); } }
    }
    let _ = pid;
}
/// Усі запущені khort, хоч звідки: просимо закритись, бо порт у них один. Передачі докачаються потім самі.
fn quiet_others() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" { fn K32EnumProcesses(p: *mut u32, cb: u32, used: *mut u32) -> i32; fn OpenProcess(a: u32, i: i32, pid: u32) -> isize; fn QueryFullProcessImageNameW(h: isize, f: u32, s: *mut u16, n: *mut u32) -> i32; fn CloseHandle(h: isize) -> i32; }
        let all = || {
            let (mut p, mut used) = (vec![0u32; 4096], 0u32);
            // SAFETY: розміри буферів передано разом із ними.
            unsafe {
                if K32EnumProcesses(p.as_mut_ptr(), 4 * p.len() as u32, &mut used) == 0 { return vec![]; }
                p[..used as usize / 4].iter().filter_map(|pid| {
                    let h = OpenProcess(0x1000, 0, *pid);
                    if h == 0 { return None; }
                    let (mut s, mut n) = (vec![0u16; 1024], 1024u32);
                    let ok = QueryFullProcessImageNameW(h, 0, s.as_mut_ptr(), &mut n) != 0;
                    CloseHandle(h);
                    ok.then(|| PathBuf::from(String::from_utf16_lossy(&s[..n as usize])))
                }).filter(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("khort.exe"))).collect::<Vec<_>>()
            }
        };
        let v = all();
        for e in &v { let _ = Command::new(e).arg("--quit").spawn(); }
        let end = Instant::now() + Duration::from_secs(8);
        while !v.is_empty() && !all().is_empty() && Instant::now() < end { std::thread::sleep(Duration::from_millis(250)); }
    }
}
/// Куди відсунути зайняту програму: файл із попереднього разу ще може тримати завислий процес.
fn aside(dir: &Path) -> Option<PathBuf> { (0..20).map(|n| dir.join(format!("khort-old{n}.exe"))).find(|p| { let _ = std::fs::remove_file(p); !p.exists() }) }
/// Поставити нову програму на місце старої. Не вийшло: стара лишається, як була.
fn swap(new: &Path, exe: &Path) -> std::io::Result<()> {
    let Err(e) = std::fs::rename(new, exe) else { return Ok(()) };
    let Some(old) = exe.parent().and_then(aside).filter(|_| exe.is_file()) else { return Err(e) };
    std::fs::rename(exe, &old)?;
    std::fs::rename(new, exe).inspect_err(|_| { let _ = std::fs::rename(&old, exe); })
}
fn install(dir: &Path, args: &[&str]) -> Result<(), String> {
    for n in 0..20 { let _ = std::fs::remove_file(dir.join(format!("khort-old{n}.exe"))); }
    if TRIAL { quiet_others(); }
    let exe = dir.join("khort.exe");
    // Запущену програму Windows не дає відкрити на запис.
    let busy = || exe.is_file() && std::fs::OpenOptions::new().write(true).open(&exe).is_err();
    if busy() {
        let _ = Command::new(&exe).arg("--quit").spawn();
        let end = Instant::now() + Duration::from_secs(10);
        while busy() && Instant::now() < end { std::thread::sleep(Duration::from_millis(200)); }
        // Далі ставимо й так. Копія могла зависнути на виході в драйвері, і тоді її не закрити до перезавантаження,
        // а перейменувати запущену програму Windows дозволяє.
    }
    let disk = |e: std::io::Error| format!("{}: {e}", t("Не вдалося записати файли", "Could not write the files"));
    std::fs::create_dir_all(dir).map_err(disk)?;
    // Спершу поруч, потім заміна: обірване встановлення не зіпсує стару версію.
    let new = dir.join("khort.new");
    // Попередня програма лишається поруч: до неї можна повернутись із налаштувань.
    let old = version(ID).filter(|v| v != env!("CARGO_PKG_VERSION"));
    if let (Some(v), true) = (&old, exe.is_file()) { if std::fs::copy(&exe, dir.join("khort-prev.exe")).is_ok() { let _ = std::fs::write(dir.join("prev.txt"), v); } }
    let put = || -> std::io::Result<()> { let mut f = std::fs::File::create(&new)?; std::io::Write::write_all(&mut f, EXE)?; f.sync_all()?; drop(f); swap(&new, &exe) };
    put().map_err(|e| { let _ = std::fs::remove_file(&new); disk(e) })?;
    let _ = std::fs::write(dir.join("LICENSES.txt"), LICENSES);
    if cfg!(windows) {
        let ok = Command::new(&exe).arg("--register").args(args).status().is_ok_and(|s| s.success());
        if !ok { return Err(t("Програму записано, але Windows не дала її запустити. Перевірте антивірус.", "The app is in place, but Windows did not let it run. Check your antivirus.").into()); }
    }
    Ok(())
}

fn logo(p: &Painter, r: Rect) {
    let s = r.width() / 256.0;
    let at = |x: f32, y: f32| r.min + vec2(x, y) * s;
    p.rect_filled(Rect::from_min_max(at(4., 4.), at(252., 252.)), 32.0 * s, BG);
    p.rect_filled(Rect::from_min_max(at(60., 48.), at(84., 208.)), 0.0, TEXT);
    for q in [&[(180., 60.), (112., 128.), (180., 196.)][..], &[(140., 60.), (180., 60.), (180., 100.)], &[(140., 196.), (180., 196.), (180., 156.)]] { p.add(Shape::line(q.iter().map(|(x, y)| at(*x, *y)).collect(), Stroke::new(22.0 * s, BLUE))); }
    for y in [49., 185.] { p.rect_filled(Rect::from_min_max(at(169., y), at(191., y + 22.)), 0.0, BLUE); }
}

impl Setup {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut f = egui::FontDefinitions::empty();
        for (n, b) in [("r", &include_bytes!("../../../assets/ui-400.ttf")[..]), ("b", &include_bytes!("../../../assets/ui-600.ttf")[..])] { f.font_data.insert(n.into(), std::sync::Arc::new(egui::FontData::from_static(b))); f.families.insert(FontFamily::Name(n.into()), vec![n.into()]); }
        f.families.insert(FontFamily::Proportional, vec!["r".into()]);
        f.families.insert(FontFamily::Monospace, vec!["r".into()]);
        cc.egui_ctx.set_fonts(f);
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let old = installed();
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let a: Vec<String> = std::env::args().skip(1).collect();
        let silent = (old.is_some() && a.first().is_some_and(|x| x == "--update")).then(|| a.get(1).and_then(|p| p.parse().ok()).unwrap_or(0));
        Self { step: Step::Choose, update: old.is_some(), dir: old.unwrap_or_else(|| base.join("Programs").join(ID)), desk: false, menu: true, auto_start: true, wall: true, lang: None, picked: None, silent, begun: false }
    }
    fn button(ui: &egui::Ui, r: Rect, text: &str, main: bool) -> bool {
        let q = ui.interact(r, ui.id().with(text), Sense::click());
        let hot = q.hovered();
        ui.painter().rect(r, 8.0, match (main, hot) { (true, false) => LIGHT, (true, true) => Color32::WHITE, (_, true) => HOVER, _ => PANEL }, if main { Stroke::NONE } else { Stroke::new(1.0_f32, LINE) }, StrokeKind::Inside);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, text, bold(14.0), if main { INK } else { TEXT });
        if hot { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        q.clicked()
    }
    fn option(ui: &egui::Ui, at: Pos2, w: f32, title: &str, note: &str, on: &mut bool) {
        let r = Rect::from_min_size(at, vec2(w, 46.0));
        let q = ui.interact(r, ui.id().with(title), Sense::click());
        let p = ui.painter();
        if q.hovered() { p.rect_filled(r, 8.0, PANEL); }
        p.text(at + vec2(12.0, 14.0), Align2::LEFT_CENTER, title, bold(13.5), TEXT);
        p.text(at + vec2(12.0, 32.0), Align2::LEFT_CENTER, note, font(12.5), DIM);
        let s = Rect::from_center_size(pos2(r.right() - 32.0, r.center().y), vec2(40.0, 22.0));
        p.rect_filled(s, 7.0, if *on { LIGHT } else { c(134, 138, 146) });
        p.rect_filled(Rect::from_min_size(pos2(if *on { s.right() - 17.0 } else { s.left() + 3.0 }, s.top() + 3.0), vec2(14.0, 16.0)), 4.0, INK);
        if q.clicked() { *on ^= true; }
    }
    fn language(&mut self, ui: &egui::Ui, right: Pos2) {
        for (i, (name, en, w)) in [("Українська", false, 88.0), ("English", true, 68.0)].into_iter().enumerate() {
            let q = Rect::from_min_size(right + vec2(-160.0 + 90.0 * i as f32, 0.0), vec2(w, 28.0));
            let resp = ui.interact(q, ui.id().with(name), Sense::click());
            let on = english() == en;
            ui.painter().rect_filled(q, 7.0, if on { LIGHT } else if resp.hovered() { HOVER } else { PANEL });
            ui.painter().text(q.center(), Align2::CENTER_CENTER, name, if on { bold(12.5) } else { font(12.5) }, if on { INK } else { TEXT });
            if resp.clicked() && !on { lang::set(if en { "en" } else { "uk" }); self.lang = Some(en); ui.ctx().request_repaint(); }
        }
    }
    fn begin(&mut self, ctx: &egui::Context) {
        let mut a = vec![];
        if self.silent.is_none() && !self.update {
            a.push("--fresh");
            if self.desk { a.push("--desktop"); }
            if !self.menu { a.push("--no-menu"); }
            if !self.auto_start { a.push("--no-autostart"); }
            if self.wall { a.push("--firewall"); }
        }
        match self.lang { Some(true) => a.push("--lang-en"), Some(false) => a.push("--lang-uk"), None => {} }
        let (tx, rx) = channel();
        let (dir, ctx, pid) = (self.dir.clone(), ctx.clone(), self.silent.unwrap_or(0));
        std::thread::spawn(move || { wait_for(pid); let _ = tx.send(install(&dir, &a)); ctx.request_repaint(); });
        self.step = Step::Work(Instant::now(), rx);
    }
    fn run(&self) {
        let _ = Command::new(self.dir.join("khort.exe")).current_dir(&self.dir).spawn();
    }
}
impl eframe::App for Setup {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(r) = &self.picked { match r.try_recv() {
            // Завжди власна підтека, щоб не змішатися з чужими файлами.
            Ok(d) => { self.dir = if d.file_name().is_some_and(|n| n.eq_ignore_ascii_case(ID)) { d } else { d.join(ID) }; self.picked = None; }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.picked = None,
            Err(_) => {}
        } }
        if self.silent.is_some() && !self.begun { self.begun = true; self.begin(ctx); }
        if self.silent.is_some() && matches!(self.step, Step::Done) { self.run(); self.silent = None; ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
        if let Step::Work(_, rx) = &self.step { match rx.try_recv() {
            Ok(Ok(())) => self.step = Step::Done,
            Ok(Err(e)) => self.step = Step::Failed(e),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.step = Step::Failed(t("Встановлення перервалося.", "The installation was interrupted.").into()),
            Err(_) => ctx.request_repaint_after(Duration::from_millis(16)),
        } }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ctx, |ui| {
            let full = ui.max_rect();
            if ui.interact(full, ui.id().with("drag"), Sense::drag()).drag_started() { ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag); }
            let p = ui.painter().clone();
            let side = Rect::from_min_size(full.min, vec2(SIDE, full.height()));
            p.rect_filled(side, 0.0, PANEL);
            logo(&p, Rect::from_center_size(side.center() - vec2(0.0, 62.0), Vec2::splat(128.0)));
            p.text(side.center() + vec2(0.0, 38.0), Align2::CENTER_CENTER, "khort", bold(34.0), TEXT);
            p.text(side.center() + vec2(0.0, 68.0), Align2::CENTER_CENTER, t("Файли між вашими пристроями", "Files between your devices"), font(13.5), DIM);
            p.text(pos2(side.center().x, side.bottom() - 20.0), Align2::CENTER_CENTER, format!("{}{}, by gato", env!("CARGO_PKG_VERSION"), if TRIAL { t(" проба", " trial") } else { "" }), font(12.0), DIM);
            let (x, w) = (full.left() + SIDE + 30.0, full.width() - SIDE - 60.0);
            let at = |y: f32| pos2(x, full.top() + y);
            let text = |y: f32, s: &str, col| { let g = p.layout(s.into(), font(14.0), col, w); let h = g.size().y; p.galley(at(y), g, col); h };
            if !matches!(self.step, Step::Work(..)) {
                let r = Rect::from_min_size(pos2(full.right() - 44.0, full.top() + 8.0), vec2(34.0, 30.0));
                let q = ui.interact(r, ui.id().with("close"), Sense::click());
                if q.hovered() { p.rect_filled(r, 4.0, HOVER); }
                for d in [1.0, -1.0] { p.line_segment([r.center() + vec2(-5.0, -5.0 * d), r.center() + vec2(5.0, 5.0 * d)], Stroke::new(1.6_f32, DIM)); }
                if q.clicked() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
            }
            if matches!(self.step, Step::Choose) { self.language(ui, pos2(full.right() - 52.0, full.top() + 9.0)); }
            let foot = Rect::from_min_size(pos2(x + w - 170.0, full.bottom() - 68.0), vec2(170.0, 42.0));
            let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
            let mut go = false;
            match &self.step {
                Step::Choose => {
                    p.text(at(56.0), Align2::LEFT_CENTER, if self.update { t("Оновлення", "Update") } else { t("Встановлення", "Installation") }, bold(22.0), TEXT);
                    if self.update { text(92.0, t("khort уже встановлено. Оновлю програму, а налаштування, історія й довірені пристрої залишаться.", "khort is already installed. The app will be updated; settings, history and trusted devices stay."), DIM); }
                    else {
                        let (ox, ow) = (pos2(x - 12.0, full.top() + 80.0), w + 24.0);
                        Self::option(ui, ox, ow, t("Дозвіл у брандмауері", "Firewall permission"), t("Без нього інші не бачать цей ПК", "Without it others cannot see this PC"), &mut self.wall);
                        Self::option(ui, ox + vec2(0.0, 50.0), ow, t("Запускати разом із Windows", "Start with Windows"), t("Тихо, лише значок біля годинника", "Quietly, just an icon near the clock"), &mut self.auto_start);
                        Self::option(ui, ox + vec2(0.0, 100.0), ow, t("Пункт у меню Провідника", "Explorer menu item"), t("«Надіслати через khort» для файлів і папок", "“Send with khort” for files and folders"), &mut self.menu);
                        Self::option(ui, ox + vec2(0.0, 150.0), ow, t("Ярлик на робочому столі", "Desktop shortcut"), t("У меню «Пуск» він буде в будь-якому разі", "It will be in the Start menu either way"), &mut self.desk);
                        let r = Rect::from_min_size(at(306.0), vec2(w - 104.0, 34.0));
                        p.text(at(293.0), Align2::LEFT_CENTER, t("Папка", "Folder"), font(12.5), DIM);
                        p.rect(r, 8.0, PANEL, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                        let mut j = egui::text::LayoutJob::simple_singleline(self.dir.display().to_string(), font(12.5), TEXT);
                        j.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 22.0);
                        let g = p.layout_job(j);
                        p.galley(pos2(r.left() + 11.0, r.center().y - g.size().y * 0.5), g, TEXT);
                        if Self::button(ui, Rect::from_min_size(pos2(r.right() + 8.0, r.top()), vec2(96.0, 34.0)), t("Змінити", "Change"), false) && self.picked.is_none() {
                            let (tx, rx) = channel();
                            let ctx = ctx.clone();
                            std::thread::spawn(move || { if let Some(d) = rfd::FileDialog::new().pick_folder() { let _ = tx.send(d); } drop(tx); ctx.request_repaint(); });
                            self.picked = Some(rx);
                        }
                    }
                    go = Self::button(ui, foot, if self.update { t("Оновити", "Update") } else { t("Встановити", "Install") }, true) || enter;
                }
                Step::Work(t0, _) => {
                    p.text(at(56.0), Align2::LEFT_CENTER, t("Встановлюю", "Installing"), bold(22.0), TEXT);
                    text(92.0, t("Кілька секунд. Якщо Windows спитає про дозвіл, погодьтеся.", "A few seconds. If Windows asks for permission, agree."), DIM);
                    let bar = Rect::from_min_size(at(190.0), vec2(w, 10.0));
                    p.rect_filled(bar, 0.0, HOVER);
                    let e = (t0.elapsed().as_secs_f32() * 0.6 % 1.0) * (w - 5.0);
                    p.rect_filled(bar.with_max_x(bar.left() + e), 0.0, BLUE);
                    p.rect_filled(Rect::from_min_size(pos2(bar.left() + e, bar.top() - 5.0), vec2(5.0, 20.0)), 0.0, TEXT);
                }
                Step::Done => {
                    p.text(at(56.0), Align2::LEFT_CENTER, t("Готово", "Done"), bold(22.0), TEXT);
                    text(92.0, t("khort встановлено. Він працює у фоні: значок біля годинника. Щоб додати телефон, натисніть там «Новий пристрій», а тут «Отримати».", "khort is installed. It runs in the background: look for the icon near the clock. To add a phone, tap “New device” there and “Receive” here."), TEXT);
                    if Self::button(ui, foot, t("Запустити khort", "Start khort"), true) || enter { self.run(); ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                }
                Step::Failed(e) => {
                    p.text(at(56.0), Align2::LEFT_CENTER, t("Не вдалося встановити", "Installation failed"), bold(22.0), TEXT);
                    text(92.0, e, WARN);
                    go = Self::button(ui, foot, t("Спробувати ще", "Try again"), true) || enter;
                }
            }
            if go { self.begin(ctx); }
            p.rect_stroke(full, 0.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        });
    }
}
fn main() {
    lang::set("");
    let a: Vec<String> = std::env::args().skip(1).collect();
    // Без вікна: khort-setup.exe --silent [--desktop …]
    if a.first().is_some_and(|x| x == "--silent") {
        let dir = installed().unwrap_or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Programs").join(ID));
        let r = install(&dir, &a[1..].iter().map(String::as_str).collect::<Vec<_>>());
        std::process::exit(r.is_err() as i32);
    }
    // Тихе оновлення у фоні: без вікна. Програма повертається до годинника, навіть якщо оновити не вийшло.
    if a.first().is_some_and(|x| x == "--update") && a.iter().any(|x| x == "--tray") {
        if let Some(dir) = installed() {
            wait_for(a.get(1).and_then(|p| p.parse().ok()).unwrap_or(0));
            let r = install(&dir, &[]);
            let _ = Command::new(dir.join("khort.exe")).arg("--tray").current_dir(&dir).spawn();
            std::process::exit(r.is_err() as i32);
        }
    }
    let icon = egui::IconData { rgba: include_bytes!("../../../assets/icon64.rgba").to_vec(), width: 64, height: 64 };
    let opt = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(t("Встановлення khort", "khort Setup")).with_inner_size(SIZE).with_resizable(false).with_maximize_button(false).with_decorations(false).with_icon(icon),
        centered: true,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let _ = eframe::run_native("khort-setup", opt, Box::new(|cc| Ok(Box::new(Setup::new(cc)))));
}
