//! Усе, що вміє лише Windows: вікно, сповіщення, клавіші, реєстр, Bluetooth, точка доступу.
use crate::{lang::tr, Cmd, Shared};
use khort_core::{discovery::{Channel, Kind, BT_BRIDGE}, engine::{Engine, Pair, Platform}, mux, near, Ap, DeviceId};
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Devices::Bluetooth::{Advertisement::*, BluetoothAdapter, BluetoothCacheMode, BluetoothDevice, Rfcomm::*};
use windows::Devices::WiFiDirect::*;
use windows::Foundation::TypedEventHandler;
use windows::Networking::Sockets::*;
use windows::Security::Credentials::PasswordCredential;
use windows::Storage::Streams::{DataReader, DataWriter, InputStreamOptions};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use winreg::{enums::*, RegKey};

const NO_WINDOW: u32 = 0x0800_0000;
fn mta() { unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); } }
fn wide(s: &str) -> HSTRING { HSTRING::from(s) }

// ---- вікно
static WND: AtomicIsize = AtomicIsize::new(0);
pub fn set_window(h: isize) {
    WND.store(h, SeqCst);
    // Windows 11 сама малює малі заокруглення й тінь. Windows 10 цього не вміє й лишає прямі кути.
    use windows::Win32::Graphics::Dwm::*;
    unsafe { let _ = DwmSetWindowAttribute(wnd(), DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as *const _, 4); }
}
/// Де курсор у вікні, у пікселях. Під час перетягування з Провідника egui цього не знає.
pub fn cursor() -> Option<(f32, f32)> {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe { GetCursorPos(&mut p).ok()?; windows::Win32::Graphics::Gdi::ScreenToClient(wnd(), &mut p).ok().ok()?; Some((p.x as f32, p.y as f32)) }
}
/// Шифрування засобами Windows для поточного облікового запису (DPAPI).
pub fn seal(b: &[u8]) -> Option<Vec<u8>> { dpapi(b, true) }
pub fn unseal(b: &[u8]) -> Option<Vec<u8>> { dpapi(b, false) }
fn dpapi(b: &[u8], on: bool) -> Option<Vec<u8>> {
    use windows::Win32::{Foundation::{LocalFree, HLOCAL}, Security::Cryptography::*};
    let i = CRYPT_INTEGER_BLOB { cbData: b.len().try_into().ok()?, pbData: b.as_ptr() as *mut _ };
    let mut o = CRYPT_INTEGER_BLOB::default();
    unsafe {
        // Без вікон: програма працює й у фоні.
        if on { CryptProtectData(&i, w!("khort"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o).ok()?; } else { CryptUnprotectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o).ok()?; }
        let v = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(o.pbData as *mut _)));
        Some(v)
    }
}
pub fn browse(url: &str) { unsafe { ShellExecuteW(None, w!("open"), &wide(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL); } }
/// Ctrl+V, коли в буфері файли: egui про таке не повідомляє.
pub fn ctrl_v() -> bool {
    static WAS: AtomicBool = AtomicBool::new(false);
    let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
    let now = down(VK_CONTROL) && down(VK_V) && !down(VK_MENU) && unsafe { GetForegroundWindow() } == wnd();
    now && !WAS.swap(now, SeqCst) || { WAS.store(now, SeqCst); false }
}
/// Хід передачі на кнопці панелі задач і в підказці значка біля годинника. None: нічого не йде.
/// Windows каже про кожну зміну адрес: тоді список адаптерів не треба перечитувати щотри секунди.
pub fn watch_nets() {
    #[link(name = "iphlpapi")]
    extern "system" { fn NotifyAddrChange(handle: *mut isize, overlapped: *const core::ffi::c_void) -> u32; }
    std::thread::spawn(|| {
        // Без події й структури виклик просто чекає на зміну.
        while unsafe { NotifyAddrChange(std::ptr::null_mut(), std::ptr::null()) } == 0 {
            khort_core::stir(true);
            // Мережа піднімається в кілька кроків.
            std::thread::sleep(Duration::from_millis(1500));
            khort_core::stir(true);
        }
        khort_core::stir(false);
    });
    khort_core::stir(true);
}
pub fn show_progress(p: Option<(u64, u64)>, tray: isize, tip: &str) {
    // Нічого не змінилось: Провідник не чіпаємо.
    static LAST: Mutex<Option<(Option<(u64, u64)>, isize, String)>> = Mutex::new(None);
    { let mut g = LAST.lock().unwrap(); let now = Some((p, tray, tip.to_string())); if *g == now { return; } *g = now; }
    thread_local!(static BAR: Option<ITaskbarList3> = { mta(); unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok() } });
    BAR.with(|b| if let Some(b) = b { unsafe { match p { Some((d, t)) => { let _ = b.SetProgressValue(wnd(), d, t.max(1)); } None => { let _ = b.SetProgressState(wnd(), TBPF_NOPROGRESS); } } } });
    if tray == 0 { return; }
    let mut n = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: HWND(tray as *mut _), uID: 1, uFlags: NIF_TIP | NIF_SHOWTIP, ..Default::default() };
    for (a, b) in n.szTip.iter_mut().zip(tip.encode_utf16().take(120)) { *a = b; }
    unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, &n); }
}
/// Прибирає значок біля годинника перед виходом.
pub fn tray_off(tray: isize) { if tray != 0 { let n = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: HWND(tray as *mut _), uID: 1, ..Default::default() }; unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &n); } } }
static OS: OnceLock<Weak<Os>> = OnceLock::new();
/// Перед виходом: зупинити Bluetooth і Wi-Fi Direct самим, а не лишати це Windows посеред завершення процесу.
pub fn rest() {
    mta();
    let Some(o) = OS.get().and_then(|o| o.upgrade()) else { return };
    o.bluetooth_on(false);
    o.say(None);
}
/// Завершити процес одразу, не чекаючи, поки попрощаються драйвери й бібліотеки.
pub fn gone(code: i32) {
    #[link(name = "kernel32")]
    extern "system" { fn GetCurrentProcess() -> isize; fn TerminateProcess(h: isize, code: u32) -> i32; }
    // SAFETY: псевдоописувач власного процесу.
    unsafe { TerminateProcess(GetCurrentProcess(), code as u32); }
}
/// Не засинати, поки триває передача. Викликати частіше, ніж раз на хвилину.
pub fn battery() -> bool { unsafe { let mut s = Default::default(); windows::Win32::System::Power::GetSystemPowerStatus(&mut s).is_ok() && s.BatteryFlag & 128 == 0 && s.BatteryFlag != 255 } }
pub fn stay_awake() { unsafe { let _ = windows::Win32::System::Power::SetThreadExecutionState(windows::Win32::System::Power::ES_SYSTEM_REQUIRED); } }
/// Файли, виділені у вікні Провідника, яке зараз попереду.
pub fn selected() -> Vec<PathBuf> {
    mta();
    let run = || -> windows::core::Result<Vec<PathBuf>> { unsafe {
        let front = GetForegroundWindow();
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        for i in 0..all.Count()? {
            let Ok(w) = all.Item(&windows::Win32::System::Variant::VARIANT::from(i)) else { continue };
            let Ok(sp) = w.cast::<IServiceProvider>() else { continue };
            let Ok(b) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
            // Кожна вкладка Windows 11 окрема: беремо ту, яку видно.
            let Ok(v) = b.QueryActiveShellView() else { continue };
            let Ok(h) = v.GetWindow() else { continue };
            if GetAncestor(h, GA_ROOT) != front || !IsWindowVisible(h).as_bool() { continue; }
            let s = v.cast::<IFolderView2>()?.GetSelection(false)?;
            let mut out = vec![];
            for k in 0..s.GetCount()? { if let Ok(n) = s.GetItemAt(k).and_then(|x| x.GetDisplayName(SIGDN_FILESYSPATH)) { out.push(PathBuf::from(n.to_string().unwrap_or_default())); CoTaskMemFree(Some(n.0 as *const _)); } }
            return Ok(out);
        }
        Ok(vec![])
    } };
    run().unwrap_or_default()
}
fn wnd() -> HWND { HWND(WND.load(SeqCst) as *mut _) }
/// Приховане вікно не малюється, тож показуємо його напряму, а не через egui.
pub fn show() { if WND.load(SeqCst) != 0 { unsafe { let _ = ShowWindow(wnd(), SW_SHOW); let _ = ShowWindow(wnd(), SW_RESTORE); let _ = SetForegroundWindow(wnd()); } } }
pub fn hide() { unsafe { let _ = ShowWindow(wnd(), SW_HIDE); } }
/// Робоча частина того монітора, де лежить смуга заголовка вікна (x, y, ширина). None: там уже немає екрана.
pub fn area_at(x: i32, y: i32, w: i32) -> Option<[i32; 4]> {
    use windows::Win32::{Foundation::RECT, Graphics::Gdi::*};
    let r = RECT { left: x + 20, top: y + 4, right: x + (w - 20).max(40), bottom: y + 30 };
    unsafe {
        let m = MonitorFromRect(&r, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if m.is_invalid() || !GetMonitorInfoW(m, &mut i).as_bool() { return None; }
        Some([i.rcWork.left, i.rcWork.top, i.rcWork.right, i.rcWork.bottom])
    }
}
/// Робоча частина головного екрана без панелі задач, у пікселях.
pub fn work_area() -> Option<[i32; 4]> {
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?; }
    Some([r.left, r.top, r.right, r.bottom])
}

// ---- гарячі клавіші
static KEYS: AtomicU32 = AtomicU32::new(0);
pub fn parse_key(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let (mut m, mut k) = (MOD_NOREPEAT, None);
    for p in s.split('+').map(str::trim) {
        match p.to_ascii_lowercase().as_str() {
            "ctrl" => m |= MOD_CONTROL, "alt" => m |= MOD_ALT, "shift" => m |= MOD_SHIFT, "win" => m |= MOD_WIN,
            x if x.len() == 1 && x.as_bytes()[0].is_ascii_alphanumeric() => k = Some(x.to_ascii_uppercase().as_bytes()[0] as u32),
            x => if let Some(n) = x.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) { k = Some(0x6f + n) },
        }
    }
    Some((m, k?))
}
/// Окремий потік слухає клавіші. Повторний виклик замінює попередні. Повертає клавіші, які зайняла інша програма.
pub fn hotkeys(sh: Arc<Shared>, keys: [String; 3]) -> Vec<String> {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    let old = KEYS.swap(0, SeqCst);
    if old != 0 { unsafe { let _ = PostThreadMessageW(old, WM_QUIT, Default::default(), Default::default()); } std::thread::sleep(Duration::from_millis(80)); }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let mut bad = vec![];
        for (i, k) in keys.iter().enumerate() {
            if k.is_empty() { continue; }
            if !parse_key(k).is_some_and(|(m, v)| RegisterHotKey(None, i as i32 + 1, m, v).is_ok()) { bad.push(k.clone()); }
        }
        KEYS.store(GetCurrentThreadId(), SeqCst);
        let _ = tx.send(bad);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_HOTKEY { sh.push(match m.wParam.0 { 1 => Cmd::SendClip, 3 => Cmd::SendSel, _ => Cmd::Small }); }
        }
        for i in 1..=3 { let _ = UnregisterHotKey(None, i); }
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default()
}

// ---- сповіщення
fn esc(s: &str) -> String { s.chars().filter(|c| !c.is_control()).take(300).map(|c| match c { '&' => "&amp;".into(), '<' => "&lt;".into(), '>' => "&gt;".into(), '"' => "&quot;".into(), c => c.to_string() }).collect() }
fn file_uri(p: &Path) -> String {
    let mut o = String::from("file:///");
    for b in p.to_string_lossy().replace('\\', "/").bytes() { if b.is_ascii_alphanumeric() || b"/:._-~()".contains(&b) { o.push(b as char) } else { o += &format!("%{b:02X}") } }
    o
}
/// open: файл для кнопки «Відкрити», folder: тека. stay: лишається, доки не закриють.
pub fn toast(title: &str, text: &str, open: Option<&Path>, folder: Option<&Path>, stay: bool, sound: bool) { toast_with(title, text, open, folder, stay, sound, None) }
/// Натиснули на сповіщення: go.
pub fn toast_go(title: &str, text: &str, stay: bool, sound: bool, go: Option<Box<dyn Fn() + Send>>) { toast_with(title, text, None, None, stay, sound, go) }
fn toast_with(title: &str, text: &str, open: Option<&Path>, folder: Option<&Path>, stay: bool, sound: bool, go: Option<Box<dyn Fn() + Send>>) {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    let act = |t: &str, p: &Path| format!(r#"<action activationType="protocol" content="{}" arguments="{}"/>"#, esc(t), esc(&file_uri(p)));
    let mut a = String::new();
    if let Some(p) = open { a += &act(tr("Відкрити"), p); }
    if let Some(p) = folder { a += &act(tr("Показати в папці"), p); }
    // Без кнопки Windows не тримає сповіщення на екрані.
    if stay { a += &format!(r#"<action activationType="system" arguments="dismiss" content="{}"/>"#, esc(tr("Закрити"))); }
    let xml = format!(r#"<toast{}><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><actions>{a}</actions><audio silent="{}"/></toast>"#, if stay { r#" scenario="reminder""# } else { "" }, esc(title), esc(text), !sound);
    std::thread::spawn(move || {
        mta();
        let _ = (|| -> windows::core::Result<()> {
            let d = XmlDocument::new()?;
            d.LoadXml(&HSTRING::from(xml))?;
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APPID))?.Show(&{
                let t = ToastNotification::CreateToastNotification(&d)?;
                if let Some(g) = go { t.Activated(&TypedEventHandler::new(move |_, _| { g(); Ok(()) }))?; }
                // Без посилання на сповіщення Windows забуває, що робити після натискання.
                static KEEP: Mutex<Vec<ToastNotification>> = Mutex::new(vec![]);
                let mut k = KEEP.lock().unwrap();
                if k.len() >= 20 { k.remove(0); }
                k.push(t.clone());
                t
            })
        })();
    });
}

/// Правило компанії: `HKLM\\Software\\Policies\\khort`, SafeMode = 1. Змінити його може лише адміністратор.
pub fn policy() -> bool { RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"Software\Policies\khort").and_then(|k| k.get_value::<u32, _>("SafeMode")).is_ok_and(|v| v != 0) }
/// Windows Hello: відбиток, обличчя або PIN. None: не налаштовано.
pub fn its_me(why: &str) -> Option<bool> {
    use windows::Security::Credentials::UI::*;
    use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
    mta();
    let ok = UserConsentVerifier::CheckAvailabilityAsync().and_then(|a| a.join()).ok()?;
    if ok != UserConsentVerifierAvailability::Available { return None; }
    let r = (|| -> windows::core::Result<UserConsentVerificationResult> {
        let f: IUserConsentVerifierInterop = windows::core::factory::<UserConsentVerifier, _>()?;
        let a: windows_future::IAsyncOperation<UserConsentVerificationResult> = unsafe { f.RequestVerificationForWindowAsync(GetForegroundWindow(), &HSTRING::from(why))? };
        a.join()
    })();
    Some(r.is_ok_and(|r| r == UserConsentVerificationResult::Verified))
}

// ---- реєстр і ярлики
fn exe() -> String { std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default() }
fn hkcu() -> RegKey { RegKey::predef(HKEY_CURRENT_USER) }
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
use crate::ID;
const MENUS: [&str; 2] = if crate::TRIAL { [r"Software\Classes\*\shell\khort-proba", r"Software\Classes\Directory\shell\khort-proba"] } else { [r"Software\Classes\*\shell\khort", r"Software\Classes\Directory\shell\khort"] };
const UNKEY: &str = if crate::TRIAL { r"Software\Microsoft\Windows\CurrentVersion\Uninstall\khort-proba" } else { r"Software\Microsoft\Windows\CurrentVersion\Uninstall\khort" };
const HOME: &str = if crate::TRIAL { r"Software\khort-proba" } else { r"Software\khort" };
const APPID: &str = if crate::TRIAL { "gato.khort.proba" } else { "gato.khort" };
/// Назва в меню «Пуск», на робочому столі та у списку програм.
const TITLE: &str = if crate::TRIAL { "khort проба" } else { "khort" };
/// Пробна версія з архіву нічого в системі не змінює.
fn loose() -> bool { crate::TRIAL && crate::portable(&crate::data_dir()) }
/// Попросити встановлену звичайну версію закритись. Налаштувань її не чіпаємо.
pub fn rest_regular() {
    let Ok(d) = hkcu().open_subkey(r"Software\khort").and_then(|k| k.get_value::<String, _>("Dir")) else { return };
    let e = Path::new(&d).join("khort.exe");
    if e.is_file() && e != Path::new(&exe()) { if let Ok(mut c) = Command::new(e).arg("--quit").creation_flags(NO_WINDOW).spawn() { let _ = c.wait(); } }
}
fn set_reg(path: &str, name: &str, v: &str) { if let Ok((k, _)) = hkcu().create_subkey(path) { let _ = k.set_value(name, &v); } }
pub fn autostart(on: bool) {
    if loose() { return; }
    if on { set_reg(RUN, ID, &format!("\"{}\" --tray", exe())); } else if let Ok(k) = hkcu().open_subkey_with_flags(RUN, KEY_SET_VALUE) { let _ = k.delete_value(ID); }
}
fn special(var: &str, tail: &str) -> PathBuf { std::env::var_os(var).map(PathBuf::from).unwrap_or_default().join(tail) }
fn sendto() -> PathBuf { special("APPDATA", r"Microsoft\Windows\SendTo").join(format!("{TITLE}.lnk")) }
fn start_menu() -> PathBuf { special("APPDATA", r"Microsoft\Windows\Start Menu\Programs").join(format!("{TITLE}.lnk")) }
fn desktop() -> Option<PathBuf> { unsafe { let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as *const _)); s.map(|s| PathBuf::from(s).join(format!("{TITLE}.lnk"))) } }
pub fn downloads() -> Option<PathBuf> { unsafe { let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as *const _)); s.map(PathBuf::from) } }
fn shortcut(at: &Path, target: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = (|| -> windows::core::Result<()> {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&wide(target))?;
            l.SetIconLocation(&wide(target), 0)?;
            l.cast::<IPersistFile>()?.Save(&wide(&at.display().to_string()), true)
        })();
    }
}
/// Меню Провідника зі списком пристроїв. to: назва та id.
pub fn menu(on: bool, send: bool, to: &[(String, String)]) {
    if loose() { return; }
    let e = exe();
    for m in MENUS {
        let _ = hkcu().delete_subkey_all(m);
        if !on { continue; }
        set_reg(m, "MUIVerb", &format!("{}{}", tr("Надіслати через khort"), if crate::TRIAL { " (0.10)" } else { "" }));
        set_reg(m, "Icon", &format!("{e},0"));
        // Без цього Windows ховає пункт, коли вибрано понад 15 файлів.
        set_reg(m, "MultiSelectModel", "Player");
        if to.is_empty() { set_reg(&format!(r"{m}\command"), "", &format!("\"{e}\" \"%1\"")); continue; }
        set_reg(m, "SubCommands", "");
        for (i, (name, id)) in to.iter().take(12).enumerate() {
            let k = format!(r"{m}\shell\{i:02}");
            // «&» у меню підкреслює літеру.
            set_reg(&k, "MUIVerb", &name.replace('&', "&&"));
            set_reg(&k, "MultiSelectModel", "Player");
            set_reg(&format!(r"{k}\command"), "", &format!("\"{e}\" --to {id} \"%1\""));
        }
        let k = format!(r"{m}\shell\99");
        set_reg(&k, "MUIVerb", tr("Вибрати пристрої…"));
        set_reg(&k, "MultiSelectModel", "Player");
        if let Ok((r, _)) = hkcu().create_subkey(&k) { let _ = r.set_value("CommandFlags", &0x20u32); }
        set_reg(&format!(r"{k}\command"), "", &format!("\"{e}\" \"%1\""));
    }
    if send { shortcut(&sendto(), &e); } else { let _ = std::fs::remove_file(sendto()); }
}
/// Без цього запису Windows не покаже сповіщень програми.
pub fn app_id() { set_reg(&format!(r"Software\Classes\AppUserModelId\{APPID}"), "DisplayName", TITLE); }
/// Викликає інсталятор: ярлики, запис для видалення, теки.
pub fn register(desk: bool, fresh: bool) {
    let e = exe();
    app_id();
    shortcut(&start_menu(), &e);
    if let Some(d) = desktop().filter(|_| fresh) { if desk { shortcut(&d, &e); } else { let _ = std::fs::remove_file(d); } }
    let dir = Path::new(&e).parent().map(|p| p.display().to_string()).unwrap_or_default();
    set_reg(HOME, "Dir", &dir);
    for (k, v) in [("DisplayName", TITLE), ("DisplayVersion", env!("CARGO_PKG_VERSION")), ("Publisher", "gato"), ("DisplayIcon", &e), ("InstallLocation", &dir), ("UninstallString", &format!("\"{e}\" --uninstall"))] { set_reg(UNKEY, k, v); }
    if let Ok((k, _)) = hkcu().create_subkey(UNKEY) { let _ = k.set_value("NoModify", &1u32); let _ = k.set_value("NoRepair", &1u32); let _ = k.set_value("EstimatedSize", &((std::fs::metadata(&e).map_or(0, |m| m.len()) / 1024) as u32)); }
}
/// Прибирає програму. Отримані файли лишаються. purge: ще й налаштування з ключем пристрою.
pub fn uninstall(purge: bool, quiet: bool) {
    autostart(false);
    menu(false, false, &[]);
    for p in [Some(start_menu()), desktop()].into_iter().flatten() { let _ = std::fs::remove_file(p); }
    let installed = hkcu().open_subkey(HOME).and_then(|k| k.get_value::<String, _>("Dir")).ok();
    // Дозвіл у брандмауері теж наш. Він спільний для всього ПК, тож Windows спитає про права, і лише коли є що прибирати.
    if has_rule() && (!quiet || admin()) { drop_rule(); }
    for k in [UNKEY, HOME, &format!(r"Software\Classes\AppUserModelId\{APPID}")] { let _ = hkcu().delete_subkey_all(k); }
    if purge { let _ = std::fs::remove_dir_all(crate::data_dir()); }
    // Себе запущеним не видалити: це за мить зробить командний рядок. Лише власний файл і порожня тека.
    if let Some(d) = installed.filter(|d| Path::new(&exe()).parent() == Some(Path::new(d))) {
        if !d.contains(['%', '"', '&', '^']) {
            let _ = Command::new("cmd").raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del /q \"{d}\\khort.exe\" \"{d}\\khort-prev.exe\" \"{d}\\khort-old*.exe\" \"{d}\\prev.txt\" \"{d}\\LICENSES.txt\" & rmdir \"{d}\"")).current_dir(std::env::temp_dir()).creation_flags(NO_WINDOW).spawn();
        }
    }
}
pub fn message(text: &str, ask: bool) -> bool {
    unsafe { MessageBoxW(None, &wide(text), w!("khort"), if ask { MB_YESNO | MB_ICONQUESTION } else { MB_OK | MB_ICONINFORMATION }) == IDYES }
}
fn admin() -> bool { #[link(name = "shell32")] extern "system" { fn IsUserAnAdmin() -> i32; } unsafe { IsUserAnAdmin() != 0 } }
fn system32(n: &str) -> String { format!(r"{}\System32\{n}", std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into())) }
/// Чи є в брандмауері хоч одне правило саме для цього файла.
fn has_rule() -> bool {
    let e = format!("|app={}|", exe().to_lowercase());
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules").is_ok_and(|k| k.enum_values().flatten().any(|(_, v)| v.to_string().replace("\\\\", "\\").to_lowercase().contains(&e)))
}
fn drop_rule() { let a = format!("advfirewall firewall delete rule name=all program=\"{}\"", exe()); unsafe { ShellExecuteW(None, w!("runas"), &wide(&system32("netsh.exe")), &wide(&a), PCWSTR::null(), SW_HIDE); } }
/// «Windows 11 Pro 25H2 (build 26200)»: лише для звіту.
pub fn version() -> String {
    let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else { return "Windows".into() };
    let g = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
    let b = g("CurrentBuildNumber");
    // Windows 11 у реєстрі досі називає себе десятою.
    let n = if b.parse::<u32>().is_ok_and(|b| b >= 22000) { g("ProductName").replace("Windows 10", "Windows 11") } else { g("ProductName") };
    format!("{n} {} (build {b})", g("DisplayVersion"))
}

// ---- попередня версія
/// Її номер, якщо інсталятор лишив стару програму поруч.
pub fn previous() -> Option<String> {
    let d = PathBuf::from(exe()).parent()?.to_path_buf();
    if !d.join("khort-prev.exe").is_file() { return None; }
    std::fs::read_to_string(d.join("prev.txt")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s.len() < 20)
}
/// Повернутись до неї. Себе запущеним не замінити, тож роботу робить копія програми в тимчасовій теці.
pub fn go_back() -> bool {
    let t = std::env::temp_dir().join("khort-update");
    let e = PathBuf::from(exe());
    let Some(d) = e.parent() else { return false };
    let c = t.join("khort-back.exe");
    std::fs::create_dir_all(&t).and_then(|_| std::fs::copy(&e, &c)).is_ok() && Command::new(c).arg("--go-back").arg(std::process::id().to_string()).arg(d).spawn().is_ok()
}
pub fn go_back_now(a: &[String]) {
    let (Some(pid), Some(d)) = (a.get(1).and_then(|p| p.parse::<u32>().ok()), a.get(2).map(PathBuf::from)) else { return };
    use windows::Win32::{Foundation::CloseHandle, System::Threading::*};
    unsafe { if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) { WaitForSingleObject(h, 20_000); let _ = CloseHandle(h); } }
    let (now, prev, mid) = (d.join("khort.exe"), d.join("khort-prev.exe"), d.join("khort.mid"));
    // Файл ще мить може бути зайнятий антивірусом.
    let mv = |a: &Path, b: &Path| (0..25).any(|i| { if i > 0 { std::thread::sleep(Duration::from_millis(200)); } std::fs::rename(a, b).is_ok() });
    let mut ok = false;
    if prev.is_file() && mv(&now, &mid) { ok = mv(&prev, &now); if !ok { mv(&mid, &now); } }
    let _ = if ok { std::fs::remove_file(&mid) } else { Ok(()) };
    if ok { let _ = std::fs::remove_file(d.join("prev.txt")); let _ = Command::new(&now).arg("--register").status(); } else { message(crate::lang::tr("Не вдалося повернути попередню версію. Лишилась теперішня."), false); }
    // Стара версія не знає, що позначка схованого вікна дісталась їй у спадок.
    let _ = Command::new(&now).current_dir(&d).env_remove("KHORT_HIDDEN").spawn();
}
/// Правило брандмауера для всіх видів мереж (точка доступу для Windows «публічна»), але лише для сусідніх адрес. Потрібен дозвіл адміністратора.
pub fn firewall() -> bool {
    let a = format!("advfirewall firewall add rule name=\"{ID}\" dir=in action=allow program=\"{}\" enable=yes profile=any remoteip=localsubnet,100.64.0.0/10", exe());
    // Спершу прибираємо всі старі правила для цього файлу: «Скасувати» у вікні Windows лишає заборону, а вона сильніша за дозвіл.
    let a = format!("/c netsh advfirewall firewall delete rule name=all program=\"{}\" & netsh {a}", exe());
    unsafe { ShellExecuteW(None, w!("runas"), &wide(&format!(r"{}\System32\cmd.exe", std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()))), &wide(&a), PCWSTR::null(), SW_HIDE).0 as isize > 32 }
}
/// Чи пустить брандмауер інші пристрої до цього файлу. Не змогли дізнатись: вважаємо, що так.
pub fn wall_open() -> bool {
    const P: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
    let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(P) else { return true };
    let off = |n: &str| k.open_subkey(n).and_then(|k| k.get_value::<u32, _>("EnableFirewall")).is_ok_and(|v| v == 0);
    if off("StandardProfile") && off("PublicProfile") { return true; }
    let Ok(rules) = k.open_subkey("FirewallRules") else { return true };
    let all: Vec<String> = rules.enum_values().flatten().map(|(_, v)| v.to_string()).collect();
    crate::wall_allows(&all, &exe())
}
pub fn reveal(p: &Path) { let _ = Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn(); }

// ---- мережа
pub struct Os { eng: OnceLock<Weak<Engine>>, bt: Mutex<Bt>, joined: Mutex<Option<String>>, on: AtomicBool,
    mac: AtomicU64, air: Mutex<Air>, /// До якої мережі повернутись.
    before: Mutex<Option<String>> }
/// Усе, що ходить через Wi-Fi без спільної мережі.
#[derive(Default)]
struct Air { near: HashMap<DeviceId, (String, Instant)>, spot: Option<(DeviceId, Ap)>, said: Option<(Vec<u8>, WiFiDirectAdvertisementPublisher)>, refused: HashSet<String> }
#[derive(Default)]
struct Bt { near: HashMap<[u8; 8], Near>, bridges: HashMap<u64, (SocketAddr, Arc<AtomicBool>)>, /// Телефони, що подзвонили самі.
    came: HashMap<[u8; 8], (SocketAddr, Arc<AtomicBool>)>, /// Який телефон кличемо зараз.
    calling: Option<([u8; 8], Instant)>, keep: Vec<Box<dyn Send>>, ad: Option<(Vec<u8>, BluetoothLEAdvertisementPublisher)> }
struct Near { /// Що пристрій про себе сказав: повторюємо, коли кличемо телефон.
    echo: [u8; 8], mac: u64, seen: Instant, who: Option<(DeviceId, String)>, asked: Option<Instant> }
/// UUID служби khort у Bluetooth.
const SERVICE: windows::core::GUID = windows::core::GUID::from_u128(0x6b686f72_7400_4b10_8a10_000000000001);
/// Друга служба: телефон дзвонить сюди, і з'єднання можуть відкривати обидва боки.
const BOTH: windows::core::GUID = windows::core::GUID::from_u128(0x6b686f72_7400_4b10_8a10_000000000002);
use khort_core::air::block;

impl Os {
    pub fn new() -> Arc<Self> { Arc::new(Self { eng: OnceLock::new(), bt: Default::default(), joined: Mutex::new(None), on: AtomicBool::new(false), mac: AtomicU64::new(0), air: Default::default(), before: Mutex::new(None) }) }
    pub fn attach(self: &Arc<Self>, e: &Arc<Engine>) { let _ = self.eng.set(Arc::downgrade(e)); let _ = OS.set(Arc::downgrade(self)); }
    pub fn bluetooth_on(self: &Arc<Self>, on: bool) {
        if self.on.swap(on, SeqCst) == on { return; }
        if !on { let mut b = self.bt.lock().unwrap(); b.keep.clear(); b.near.clear(); if let Some((_, p)) = b.ad.take() { let _ = p.Stop(); } self.mac.store(0, SeqCst); return; }
        let me = self.clone();
        std::thread::spawn(move || {
            mta();
            // Немає адаптера або він вимкнений: пробуємо зрідка, раптом увімкнуть.
            while me.on.load(SeqCst) && me.bt_start().is_err() { std::thread::sleep(Duration::from_secs(30)); }
            while me.on.load(SeqCst) { me.bt_say(); me.meet(); std::thread::sleep(Duration::from_secs(2)); }
        });
    }
    fn bt_start(self: &Arc<Self>) -> windows::core::Result<()> {
        let Some(e) = self.eng.get().and_then(|e| e.upgrade()) else { return Ok(()) };
        let mac = BluetoothAdapter::GetDefaultAsync()?.join()?.BluetoothAddress()?;
        self.mac.store(mac, SeqCst);
        // Отримання: служба RFCOMM, кожне з'єднання йде мостом на місцевий порт khort.
        let p = RfcommServiceProvider::CreateAsync(&RfcommServiceId::FromUuid(SERVICE)?)?.join()?;
        let l = StreamSocketListener::new()?;
        l.ConnectionReceived(&TypedEventHandler::new(|_, a: windows::core::Ref<StreamSocketListenerConnectionReceivedEventArgs>| {
            if let Ok(s) = a.ok().and_then(|a| a.Socket()) {
                std::thread::spawn(move || { mta(); if let Ok((r, w)) = halves(&s) { let _ = mux::serve(r, w, ([127, 0, 0, 1], khort_core::PORT).into()); } let _ = s.Close(); });
            }
            Ok(())
        }))?;
        l.BindServiceNameWithProtectionLevelAsync(&p.ServiceId()?.AsString()?, SocketProtectionLevel::PlainSocket)?.join()?;
        p.StartAdvertisingWithRadioDiscoverability(&l, true)?;
        let p2 = RfcommServiceProvider::CreateAsync(&RfcommServiceId::FromUuid(BOTH)?)?.join()?;
        let l2 = StreamSocketListener::new()?;
        let me = Arc::downgrade(self);
        l2.ConnectionReceived(&TypedEventHandler::new(move |_, a: windows::core::Ref<StreamSocketListenerConnectionReceivedEventArgs>| {
            let Ok(s) = a.ok().and_then(|a| a.Socket()) else { return Ok(()) };
            let me = me.clone();
            std::thread::spawn(move || {
                mta();
                let Ok((r, w)) = halves(&s) else { return };
                let Ok(l) = mux::link(r, w, 0x8000, Some(([127, 0, 0, 1], khort_core::PORT).into()), move || { let _ = s.Close(); }) else { return };
                let Some(me) = me.upgrade() else { return };
                // Хто саме подзвонив, доводить TLS.
                if let Some(id) = me.eng.get().and_then(|e| e.upgrade()).and_then(|e| e.who(l.0)) {
                    let mut g = me.bt.lock().unwrap();
                    g.came.retain(|_, l| !l.1.load(SeqCst));
                    g.came.insert(block(&id), l);
                    // Тепер відомо, хто це: назву спитаємо відразу, не чекаючи хвилини.
                    if let Some(n) = g.near.get_mut(&block(&id)) { n.asked = None; }
                }
            });
            Ok(())
        }))?;
        l2.BindServiceNameWithProtectionLevelAsync(&p2.ServiceId()?.AsString()?, SocketProtectionLevel::PlainSocket)?.join()?;
        p2.StartAdvertisingWithRadioDiscoverability(&l2, true)?;
        let wt = BluetoothLEAdvertisementWatcher::new()?;
        let (me, mine) = (Arc::downgrade(self), block(&e.me.id));
        wt.Received(&TypedEventHandler::new(move |_, a: windows::core::Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            let (Some(me), Ok(a)) = (me.upgrade(), a.ok()) else { return Ok(()) };
            for m in a.Advertisement()?.GetManufacturerDataByCompanyId(0xffff)? {
                let b = m.Data()?;
                if b.Length()? != 16 { continue; }
                let mut v = [0; 16];
                DataReader::FromBuffer(&b)?.ReadBytes(&mut v)?;
                let id: [u8; 8] = v[8..].try_into().unwrap();
                let echo = id;
                let mut mac = [0; 8];
                mac[2..].copy_from_slice(&v[2..8]);
                let mut id = id;
                let mut who = None;
                if &v[..2] == b"KT" {
                    // Видно лише довіреним: адресу Bluetooth вони вже знають.
                    let Some(e) = me.eng.get().and_then(|e| e.upgrade()) else { continue };
                    let Some((i, k)) = e.whose(&id).and_then(|i| Some((i, e.known(i)?))) else { continue };
                    mac = k.bt.to_be_bytes();
                    id = block(&i);
                    who = Some((i, k.name));
                } else if &v[..2] != b"KH" { continue; }
                if id == mine { continue; }
                let mut g = me.bt.lock().unwrap();
                if g.near.len() >= 64 && !g.near.contains_key(&id) { continue; }
                let n = g.near.entry(id).or_insert(Near { echo, mac: 0, seen: Instant::now(), who: who.clone(), asked: None });
                n.echo = echo;
                n.mac = u64::from_be_bytes(mac);
                n.seen = Instant::now();
            }
            Ok(())
        }))?;
        wt.Start()?;
        struct Keep(RfcommServiceProvider, StreamSocketListener, BluetoothLEAdvertisementWatcher, RfcommServiceProvider, StreamSocketListener);
        impl Drop for Keep { fn drop(&mut self) { let _ = self.0.StopAdvertising(); let _ = self.1.Close(); let _ = self.2.Stop(); let _ = self.3.StopAdvertising(); let _ = self.4.Close(); } }
        self.bt.lock().unwrap().keep.push(Box::new(Keep(p, l, wt, p2, l2)));
        Ok(())
    }
    /// Оголошення: «KH», адреса Bluetooth, початок id. Справжність перевірить TLS.
    /// «KT»: видно лише довіреним, замість id мітка, що міняється щогодини.
    fn bt_say(&self) {
        let Some(e) = self.eng.get().and_then(|e| e.upgrade()) else { return };
        let mode = if e.settings().near { e.see().near } else { 2 };
        let want = match mode {
            0 => [&b"KH"[..], &self.mac.load(SeqCst).to_be_bytes()[2..], &block(&e.me.id)].concat(),
            1 => [&b"KT"[..], &[0; 6], &e.air_tag()[..8]].concat(),
            _ => vec![],
        };
        let mut g = self.bt.lock().unwrap();
        // Телефон ховає свою адресу Bluetooth, тож просимо його подзвонити самому.
        let want = match g.calling { Some((echo, t)) if t.elapsed() < Duration::from_secs(25) => [&b"KC"[..], &self.mac.load(SeqCst).to_be_bytes()[2..], &echo].concat(), _ => { g.calling = None; want } };
        if g.ad.as_ref().map_or(&[][..], |a| &a.0) == want { return; }
        if let Some((_, p)) = g.ad.take() { let _ = p.Stop(); }
        if want.is_empty() { return; }
        let run = || -> windows::core::Result<BluetoothLEAdvertisementPublisher> {
            let ad = BluetoothLEAdvertisementPublisher::new()?;
            let d = DataWriter::new()?;
            d.WriteBytes(&want)?;
            ad.Advertisement()?.ManufacturerData()?.Append(&BluetoothLEManufacturerData::Create(0xffff, &d.DetachBuffer()?)?)?;
            ad.Start()?;
            Ok(ad)
        };
        if let Ok(p) = run() { g.ad = Some((want, p)); }
    }

    // ---- Wi-Fi без спільної мережі
    /// Окремий потік: каже, що ми тут, слухає інших і стежить, чи не кличе нас чиясь точка доступу.
    pub fn air_on(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            mta();
            let (mut look, mut scan, mut used) = (Instant::now(), Instant::now(), None::<Instant>);
            loop {
                std::thread::sleep(Duration::from_secs(3));
                let Some(e) = me.eng.get().and_then(|e| e.upgrade()) else { return };
                let s = e.settings();
                let busy = e.busy() || e.meeting().is_some_and(|m| !matches!(m.state, Pair::Done | Pair::Failed(_)));
                // Зайшли на поклик: коли все зроблено, повертаємось до звичної мережі.
                if let Some(t) = used { if busy { used = Some(Instant::now()); } else if t.elapsed() > Duration::from_secs(40) { used = None; me.go_back(); } }
                if !s.ready || !s.near || !s.near_wifi || s.path != 0 { me.say(None); me.air.lock().unwrap().near.clear(); continue; }
                me.say(match e.see().near { 0 => Some(near::Who::Open(e.me.id, s.name.clone())), 1 => Some(near::Who::Tag(e.air_tag())), _ => None });
                me.air.lock().unwrap().near.retain(|_, n| n.1.elapsed() < Duration::from_secs(200));
                // Пошук і сканування забирають ефір, тож не під час передач.
                if busy || used.is_some() || me.air.lock().unwrap().spot.is_some() { continue; }
                if Instant::now() >= look { look = Instant::now() + Duration::from_secs(60); let _ = me.look(&e); }
                let nets = wlan(Instant::now() >= scan);
                if Instant::now() >= scan { scan = Instant::now() + Duration::from_secs(25); }
                let mut known: Vec<_> = e.trusted_ids().into_iter().map(|i| (i, e.known(i).and_then(|k| k.secret))).collect();
                known.extend(me.air.lock().unwrap().near.keys().map(|i| (*i, None)));
                let Some((ssid, c)) = nets.into_iter().filter(|n| !me.air.lock().unwrap().refused.contains(n)).find_map(|n| near::called(&n, &e.me.id, &known).map(|c| (n, c))) else { continue };
                let name = c.from.and_then(|i| e.device(i)).map_or_else(|| tr("Пристрій поруч").into(), |d| d.name);
                // Кожен поклик має власну назву, тож на один відповідаємо один раз.
                me.air.lock().unwrap().refused.insert(ssid.clone());
                if !e.called(&c, &name) { continue; }
                *me.before.lock().unwrap() = current_wifi();
                if me.join(&ssid, &c.pass).is_empty() { e.call_failed(); me.go_back(); } else { used = Some(Instant::now()); e.refresh(); }
            }
        });
    }
    fn go_back(&self) {
        self.leave();
        if let Some(p) = self.before.lock().unwrap().take() { std::thread::sleep(Duration::from_secs(1)); netsh(&["wlan", "connect", &format!("name={p}")]); }
    }
    /// Оголошення Wi-Fi Direct без жодної мережі: звичайний Wi-Fi працює далі.
    fn say(&self, w: Option<near::Who>) {
        let want = w.map(|w| near::encode(&w)).unwrap_or_default();
        let mut g = self.air.lock().unwrap();
        // Адаптер не вміє двох ролей водночас: точка доступу важливіша.
        let want = if g.spot.is_some() { vec![] } else { want };
        if g.said.as_ref().map_or(&[][..], |a| &a.0) == want { return; }
        if let Some((_, p)) = g.said.take() { let _ = p.Stop(); }
        if want.is_empty() { return; }
        let run = || -> windows::core::Result<WiFiDirectAdvertisementPublisher> {
            let p = WiFiDirectAdvertisementPublisher::new()?;
            let ad = p.Advertisement()?;
            ad.SetListenStateDiscoverability(WiFiDirectAdvertisementListenStateDiscoverability::Normal)?;
            let i = WiFiDirectInformationElement::new()?;
            let buf = |b: &[u8]| -> windows::core::Result<_> { let d = DataWriter::new()?; d.WriteBytes(b)?; d.DetachBuffer() };
            i.SetOui(&buf(&near::OUI)?)?;
            i.SetOuiType(1)?;
            i.SetValue(&buf(&want)?)?;
            ad.InformationElements()?.Append(&i)?;
            p.Start()?;
            Ok(p)
        };
        if let Ok(p) = run() { g.said = Some((want, p)); }
    }
    /// Дванадцять секунд слухає, хто поруч оголошує себе через Wi-Fi Direct.
    fn look(self: &Arc<Self>, e: &Engine) -> windows::core::Result<()> {
        use windows::Devices::Enumeration::*;
        let sel = WiFiDirectDevice::GetDeviceSelector2(WiFiDirectDeviceSelectorType::AssociationEndpoint)?;
        let more: windows_collections::IIterable<HSTRING> = vec![HSTRING::from("System.Devices.WiFiDirect.InformationElements")].into();
        let w = DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(&sel, &more)?;
        let (me, mine) = (Arc::downgrade(self), e.me.id);
        w.Added(&TypedEventHandler::new(move |_, d: windows::core::Ref<DeviceInformation>| {
            let (Some(me), Ok(d)) = (me.upgrade(), d.ok()) else { return Ok(()) };
            let bytes = |b: windows::Storage::Streams::IBuffer| -> windows::core::Result<Vec<u8>> { let mut v = vec![0; b.Length()? as usize]; DataReader::FromBuffer(&b)?.ReadBytes(&mut v)?; Ok(v) };
            for i in WiFiDirectInformationElement::CreateFromDeviceInformation(d)? {
                if i.OuiType()? != 1 || bytes(i.Oui()?)? != near::OUI { continue; }
                let who = match near::decode(&bytes(i.Value()?)?) { Some(near::Who::Open(id, n)) => Some((id, n)), Some(near::Who::Tag(t)) => me.eng.get().and_then(|e| e.upgrade()).and_then(|e| e.whose(&t)).map(|i| (i, String::new())), None => None };
                let Some((id, n)) = who.filter(|w| w.0 != mine) else { continue };
                let mut g = me.air.lock().unwrap();
                if g.near.len() < 64 || g.near.contains_key(&id) { g.near.insert(id, (n, Instant::now())); }
            }
            Ok(())
        }))?;
        // Без цих двох підписок Windows зупиняє пошук раніше.
        w.Updated(&TypedEventHandler::new(|_, _| Ok(())))?;
        w.Removed(&TypedEventHandler::new(|_, _| Ok(())))?;
        w.Start()?;
        std::thread::sleep(Duration::from_secs(12));
        w.Stop()
    }
    /// Дізнатися, хто поруч. Незнайомих питаємо один раз на хвилину, і лише якщо їх не видно в мережі.
    fn meet(&self) {
        let Some(e) = self.eng.get().and_then(|e| e.upgrade()) else { return };
        let known = e.devices();
        let ask = {
            let mut g = self.bt.lock().unwrap();
            g.near.retain(|_, n| n.seen.elapsed() < Duration::from_secs(30));
            for (k, n) in g.near.iter_mut().filter(|(_, n)| n.who.is_none()) { n.who = known.iter().find(|d| !d.localsend && block(&d.id) == *k).map(|d| (d.id, d.name.clone())); }
            for n in g.near.values() { if let Some((id, _)) = &n.who { khort_core::air::learn(&e, *id, n.mac); } }
            let x = g.near.iter_mut().find(|(_, n)| n.who.is_none() && n.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(60)));
            x.map(|(k, n)| { n.asked = Some(Instant::now()); (*k, n.mac, n.echo) })
        };
        let Some((k, mac, echo)) = ask else { return };
        let Some(at) = (if mac == 0 { self.invite(k, echo) } else { self.bridge(mac) }) else { return };
        let Some(id) = e.who(at).filter(|i| block(i) == k) else { return };
        let name = e.name_at(at, id).unwrap_or_default();
        let name = if !name.is_empty() || mac == 0 { name } else { BluetoothDevice::FromBluetoothAddressAsync(mac).and_then(|d| d.join()).and_then(|d| d.Name()).map(|n| n.to_string()).unwrap_or_default() };
        if let Some(n) = self.bt.lock().unwrap().near.get_mut(&k) { n.who = Some((id, if name.is_empty() { "Bluetooth".into() } else { name.chars().filter(|c| !c.is_control()).take(60).collect() })); }
    }
    /// Покликати телефон і дочекатись, поки він подзвонить.
    fn invite(&self, k: [u8; 8], echo: [u8; 8]) -> Option<SocketAddr> {
        let live = |g: &Bt| g.came.get(&k).filter(|l| !l.1.load(SeqCst)).map(|l| l.0);
        { let mut g = self.bt.lock().unwrap(); if let Some(a) = live(&g) { return Some(a); } g.calling = Some((echo, Instant::now())); }
        mta();
        self.bt_say();
        let end = Instant::now() + Duration::from_secs(22);
        let mut got = None;
        while got.is_none() && Instant::now() < end { std::thread::sleep(Duration::from_millis(200)); got = live(&self.bt.lock().unwrap()); }
        self.bt.lock().unwrap().calling = None;
        self.bt_say();
        got
    }
    fn bridge(&self, mac: u64) -> Option<SocketAddr> {
        mta();
        if let Some((a, dead)) = self.bt.lock().unwrap().bridges.get(&mac) { if !dead.load(SeqCst) { return Some(*a); } }
        let run = || -> windows::core::Result<(SocketAddr, Arc<AtomicBool>)> {
            let d = BluetoothDevice::FromBluetoothAddressAsync(mac)?.join()?;
            let s = d.GetRfcommServicesForIdWithCacheModeAsync(&RfcommServiceId::FromUuid(SERVICE)?, BluetoothCacheMode::Uncached)?.join()?.Services()?.GetAt(0)?;
            let c = StreamSocket::new()?;
            c.ConnectWithProtectionLevelAsync(&s.ConnectionHostName()?, &s.ConnectionServiceName()?, SocketProtectionLevel::PlainSocket)?.join()?;
            let (r, w) = halves(&c)?;
            Ok(mux::dial(r, w, move || { let _ = c.Close(); })?)
        };
        let b = run().ok()?;
        self.bt.lock().unwrap().bridges.insert(mac, b.clone());
        Some(b.0)
    }
}
struct R(DataReader);
struct W(DataWriter);
fn halves(s: &StreamSocket) -> windows::core::Result<(R, W)> {
    let r = DataReader::CreateDataReader(&s.InputStream()?)?;
    r.SetInputStreamOptions(InputStreamOptions::Partial)?;
    Ok((R(r), W(DataWriter::CreateDataWriter(&s.OutputStream()?)?)))
}
impl Read for R {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if b.is_empty() { return Ok(0); }
        if self.0.UnconsumedBufferLength()? == 0 && self.0.LoadAsync(32 * 1024)?.join()? == 0 { return Ok(0); }
        let n = b.len().min(self.0.UnconsumedBufferLength()? as usize);
        self.0.ReadBytes(&mut b[..n])?;
        Ok(n)
    }
}
impl Write for W {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> { self.0.WriteBytes(b)?; self.0.StoreAsync()?.join()?; Ok(b.len()) }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
/// Мережі Wi-Fi навколо, назви яких починаються з khort. scan: попросити Windows оновити список.
fn wlan(scan: bool) -> Vec<String> {
    use windows::Win32::NetworkManagement::WiFi::*;
    let mut out = vec![];
    with_wlan(|h, i| unsafe {
        let mut l = std::ptr::null_mut();
        if WlanGetAvailableNetworkList(h, i, 0, None, &mut l) == 0 && !l.is_null() {
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                if let Ok(s) = std::str::from_utf8(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]) { if s.starts_with("khort-") { out.push(s.to_string()); } }
            }
            WlanFreeMemory(l as *const _);
        }
        if scan { WlanScan(h, i, None, None, None); }
    });
    out
}
/// Збережена назва мережі Wi-Fi, до якої ПК під'єднаний зараз.
fn current_wifi() -> Option<String> {
    use windows::Win32::NetworkManagement::WiFi::*;
    let mut out = None;
    with_wlan(|h, i| unsafe {
        let (mut n, mut p) = (0u32, std::ptr::null_mut());
        if WlanQueryInterface(h, i, wlan_intf_opcode_current_connection, None, &mut n, &mut p, None) == 0 && !p.is_null() {
            let c = &*(p as *const WLAN_CONNECTION_ATTRIBUTES);
            let s = String::from_utf16_lossy(&c.strProfileName);
            let s = s.trim_end_matches('\0').split('\0').next().unwrap_or("").to_string();
            if !s.is_empty() && !s.starts_with("khort-") { out = Some(s); }
            WlanFreeMemory(p);
        }
    });
    out
}
fn with_wlan(mut f: impl FnMut(windows::Win32::Foundation::HANDLE, &windows::core::GUID)) {
    use windows::Win32::NetworkManagement::WiFi::*;
    unsafe {
        let (mut v, mut h) = (0, windows::Win32::Foundation::HANDLE::default());
        if WlanOpenHandle(2, None, &mut v, &mut h) != 0 { return; }
        let mut l = std::ptr::null_mut();
        if WlanEnumInterfaces(h, None, &mut l) == 0 && !l.is_null() {
            for i in std::slice::from_raw_parts((*l).InterfaceInfo.as_ptr(), (*l).dwNumberOfItems as usize) { f(h, &i.InterfaceGuid); }
            WlanFreeMemory(l as *const _);
        }
        WlanCloseHandle(h, None);
    }
}
/// Який адаптер за якою адресою: дріт, Wi-Fi чи VPN.
pub fn kinds() -> Vec<(IpAddr, Kind)> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    let mut out = vec![];
    unsafe {
        let mut n = 32 * 1024u32;
        let mut b = vec![];
        for _ in 0..3 {
            b = vec![0u64; n as usize / 8 + 1];
            let r = GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, None, Some(b.as_mut_ptr() as *mut _), &mut n);
            if r == 0 { break; }
            if r != 111 { return out; }
            b.clear();
        }
        if b.is_empty() { return out; }
        let mut p = b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = p.as_ref() {
            let d = a.Description.to_string().unwrap_or_default().to_lowercase();
            let vpn = matches!(a.IfType, 23 | 53 | 131) || ["vpn", "tap-", "wintun", "wireguard", "zerotier", "tailscale", "radmin", "hamachi"].iter().any(|w| d.contains(w));
            let k = if vpn { Kind::Vpn } else if a.IfType == 71 { Kind::Wifi } else { Kind::Lan };
            let mut u = a.FirstUnicastAddress;
            while let Some(x) = u.as_ref() {
                if let Some(s) = (x.Address.lpSockaddr as *const SOCKADDR_IN).as_ref().filter(|s| s.sin_family == AF_INET) { out.push((IpAddr::V4(std::net::Ipv4Addr::from(u32::from_be(s.sin_addr.S_un.S_addr))), k)); }
                u = x.Next;
            }
            p = a.Next;
        }
    }
    out
}
fn hotspot_ips() -> Vec<IpAddr> { if_addrs().into_iter().filter(|i| matches!(i, IpAddr::V4(a) if khort_core::discovery::is_spot(*a))).collect() }
fn if_addrs() -> Vec<IpAddr> { khort_core::addresses().into_iter().map(|a| a.1).collect() }
fn netsh(args: &[&str]) -> bool { Command::new("netsh").args(args).creation_flags(NO_WINDOW).stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success()) }
use khort_core::air::ours;
/// Точка доступу зі своєю випадковою назвою.
pub fn access_point() -> Option<Ap> {
    let r = khort_core::wire::random();
    let hex: String = r.iter().map(|b| format!("{b:02x}")).collect();
    spot(format!("khort-{}", &hex[..6]), hex[8..24].to_string())
}
fn spot(ssid: String, pass: String) -> Option<Ap> {
    mta();
    let run = || -> windows::core::Result<Option<WiFiDirectAdvertisementPublisher>> {
        let p = WiFiDirectAdvertisementPublisher::new()?;
        let ad = p.Advertisement()?;
        ad.SetIsAutonomousGroupOwnerEnabled(true)?;
        let l = ad.LegacySettings()?;
        l.SetIsEnabled(true)?;
        l.SetSsid(&wide(&ssid))?;
        let c = PasswordCredential::new()?;
        c.SetPassword(&wide(&pass))?;
        l.SetPassphrase(&c)?;
        p.Start()?;
        for _ in 0..50 {
            match p.Status()? {
                WiFiDirectAdvertisementPublisherStatus::Started if !hotspot_ips().is_empty() => return Ok(Some(p)),
                WiFiDirectAdvertisementPublisherStatus::Aborted => return Ok(None),
                _ => std::thread::sleep(Duration::from_millis(200)),
            }
        }
        p.Stop()?;
        Ok(None)
    };
    struct Keep(WiFiDirectAdvertisementPublisher);
    impl Drop for Keep { fn drop(&mut self) { let _ = self.0.Stop(); } }
    let p = run().ok().flatten()?;
    Some(Ap { ssid, pass, keep: Box::new(Keep(p)) })
}
impl Os {
    fn join(&self, ssid: &str, pass: &str) -> Vec<IpAddr> {
        if !ours(ssid, pass) { return vec![]; }
        let x = format!(r#"<?xml version="1.0"?><WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1"><name>{ssid}</name><SSIDConfig><SSID><name>{ssid}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>manual</connectionMode><MSM><security><authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{pass}</keyMaterial></sharedKey></security></MSM></WLANProfile>"#);
        let f = crate::data_dir().join("ap.xml");
        let ok = std::fs::write(&f, x).is_ok() && netsh(&["wlan", "add", "profile", &format!("filename={}", f.display()), "user=current"]);
        let _ = std::fs::remove_file(&f);
        if !ok { return vec![]; }
        *self.joined.lock().unwrap() = Some(ssid.into());
        // Windows бачить нову мережу не одразу.
        for i in 0..50 {
            if i % 6 == 0 { netsh(&["wlan", "connect", &format!("name={ssid}")]); }
            std::thread::sleep(Duration::from_millis(500));
            let v = hotspot_ips();
            if !v.is_empty() { return v; }
        }
        self.leave();
        vec![]
    }
    fn leave(&self) { if let Some(s) = self.joined.lock().unwrap().take() { netsh(&["wlan", "disconnect"]); netsh(&["wlan", "delete", "profile", &format!("name={s}")]); } }
}
pub struct Bridge(pub Arc<Os>);
impl Platform for Bridge {
    fn bluetooth(&self, id: DeviceId) -> Option<SocketAddr> {
        let (mac, echo) = self.0.bt.lock().unwrap().near.get(&block(&id)).map(|n| (n.mac, n.echo))?;
        if mac == 0 { return self.0.invite(block(&id), echo); }
        debug_assert_eq!(BT_BRIDGE.octets()[3], 2);
        self.0.bridge(mac)
    }
    fn bluetooth_at(&self, mac: u64) -> Option<SocketAddr> { self.0.bridge(mac) }
    fn near(&self) -> Vec<(DeviceId, String, Channel)> {
        let mut v: Vec<_> = self.0.bt.lock().unwrap().near.values().filter_map(|n| n.who.clone()).map(|(i, n)| (i, n, Channel::Bluetooth)).collect();
        v.extend(self.0.air.lock().unwrap().near.iter().map(|(i, n)| (*i, n.0.clone(), Channel::Direct)));
        v
    }
    fn call(&self, id: DeviceId, secret: Option<[u8; 32]>) -> bool {
        let Some(e) = self.0.eng.get().and_then(|e| e.upgrade()) else { return false };
        {
            let mut g = self.0.air.lock().unwrap();
            if let Some((i, _)) = &g.spot { return *i == id; }
            if let Some((_, p)) = g.said.take() { let _ = p.Stop(); }
        }
        let (ssid, pass) = near::call(&e.me.id, &id, secret.as_ref());
        let Some(a) = spot(ssid, pass) else { return false };
        self.0.air.lock().unwrap().spot = Some((id, a));
        true
    }
    fn hang(&self) { let a = self.0.air.lock().unwrap().spot.take(); drop(a); }
    fn bt_mac(&self) -> u64 { self.0.mac.load(SeqCst) }
    fn metered(&self) -> bool {
        use windows::Networking::Connectivity::*;
        NetworkInformation::GetInternetConnectionProfile().and_then(|p| p.GetConnectionCost()).and_then(|c| c.NetworkCostType()).is_ok_and(|t| matches!(t, NetworkCostType::Fixed | NetworkCostType::Variable))
    }
    fn hotspot(&self) -> Option<Ap> { access_point() }
    fn join(&self, ssid: &str, pass: &str) -> Vec<IpAddr> { self.0.join(ssid, pass) }
    /// Без тимчасового профілю Windows сама повертається до звичної мережі.
    fn leave(&self) { self.0.leave(); }
    fn mac(&self, ip: IpAddr) -> Option<String> {
        use windows::Win32::NetworkManagement::IpHelper::SendARP;
        let IpAddr::V4(a) = ip else { return None };
        let (mut m, mut n) = ([0u8; 8], 6u32);
        let r = unsafe { SendARP(u32::from_ne_bytes(a.octets()), 0, m.as_mut_ptr() as *mut _, &mut n) };
        (r == 0 && n == 6).then(|| m[..6].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn foreign_network_names_are_refused() {
        assert!(ours("khort-ab12cd", "0123456789abcdef"));
        let (s, p) = near::call(&DeviceId([1; 32]), &DeviceId([2; 32]), None);
        assert!(ours(&s, &p));
        for (s, p) in [("Home", "0123456789abcdef"), ("khort-ab12c\"", "0123456789abcdef"), ("khort-ab12cd", "<x/>01234567890"), ("khort-ab12cd", "short")] { assert!(!ours(s, p)); }
    }
    #[test]
    fn keys() { assert_eq!(parse_key("Ctrl+Alt+V").unwrap().1, 0x56); assert_eq!(parse_key("Shift+F5").unwrap().1, 0x74); assert!(parse_key("Ctrl+").is_none()); }
}
