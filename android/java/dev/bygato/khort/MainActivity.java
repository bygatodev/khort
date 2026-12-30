package dev.bygato.khort;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.DownloadManager;
import android.app.NativeActivity;
import android.app.Notification;
import android.app.NotificationManager;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.database.Cursor;
import android.graphics.Color;
import android.media.MediaScannerConnection;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.net.Uri;
import android.nfc.NdefMessage;
import android.nfc.NdefRecord;
import android.nfc.NfcAdapter;
import android.nfc.Tag;
import android.nfc.cardemulation.CardEmulation;
import android.nfc.tech.Ndef;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.Process;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.text.InputType;
import android.view.DisplayCutout;
import android.view.View;
import android.view.Window;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.TimeZone;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;

/** Вікно khort. Малює все Rust, а тут лише те, що вміє сам Android. */
public class MainActivity extends NativeActivity {
    static { System.loadLibrary("khort"); }
    static native void files(String paths, boolean outside);
    static native void coming(boolean on);
    static native void shared(String text);
    static native void typed(int tag, String text);
    static native void note(String text);
    static native void insets(int l, int t, int r, int b);
    static native void day(boolean light);
    static native void moved();
    static native void link(String text, boolean sure);
    static native void seen(boolean on);
    static native void unlocked(int ok);
    static native void chat(String id);
    static native void noShoot();
    static native void erased(boolean ok);

    private static final int PICK = 1, LOOK = 2, ASK = 3, NEAR = 4, ME = 5, SHOOT = 6, ERASE = 7;
    private static int news = 10;
    private static boolean light;

    @Override protected void onCreate(Bundle state) {
        Window w = getWindow();
        w.setStatusBarColor(Color.TRANSPARENT);
        w.setNavigationBarColor(Color.TRANSPARENT);
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams p = w.getAttributes();
            p.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            w.setAttributes(p);
        }
        if (Build.VERSION.SDK_INT >= 29) w.setNavigationBarContrastEnforced(false);
        look(getResources().getConfiguration());
        super.onCreate(state);
        View v = w.getDecorView();
        layout(v, false);
        v.setOnApplyWindowInsetsListener((d, i) -> {
            int l = i.getSystemWindowInsetLeft(), t = i.getSystemWindowInsetTop(), r = i.getSystemWindowInsetRight(), b = i.getSystemWindowInsetBottom();
            if (Build.VERSION.SDK_INT >= 28 && i.getDisplayCutout() != null) {
                DisplayCutout c = i.getDisplayCutout();
                l = Math.max(l, c.getSafeInsetLeft()); t = Math.max(t, c.getSafeInsetTop()); r = Math.max(r, c.getSafeInsetRight()); b = Math.max(b, c.getSafeInsetBottom());
            }
            insets(l, t, r, b);
            return d.onApplyWindowInsets(i);
        });
        List<String> want = new ArrayList<>();
        if (Build.VERSION.SDK_INT >= 33) want.add(Manifest.permission.POST_NOTIFICATIONS);
        if (Build.VERSION.SDK_INT <= 29) want.add(Manifest.permission.WRITE_EXTERNAL_STORAGE);
        want.removeIf(p -> checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED);
        if (!want.isEmpty()) requestPermissions(want.toArray(new String[0]), ASK);
        try { startForegroundService(new Intent(this, Keep.class)); } catch (RuntimeException e) { android.util.Log.e("khort", "service", e); }
        if (state == null && (getIntent().getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0) from(getIntent());
    }
    @Override protected void onNewIntent(Intent i) { super.onNewIntent(i); setIntent(i); from(i); }
    @Override protected void onStart() { super.onStart(); seen(true); getSystemService(NotificationManager.class).cancelAll(); }
    @Override protected void onResume() { super.onResume(); front = true; touch(); }
    @Override protected void onPause() { front = false; touch(); super.onPause(); }
    @Override protected void onStop() { seen(false); super.onStop(); }
    @Override public void onConfigurationChanged(Configuration c) { super.onConfigurationChanged(c); look(c); }
    @Override protected void onDestroy() {
        // Потік малювання сам не зупиняється, а вдруге в тому самому процесі не запуститься.
        stopService(new Intent(this, Keep.class));
        Process.killProcess(Process.myPid());
    }
    /** Тримаємось Wi-Fi: інакше Android може слати все через мобільний інтернет, і сусідів не видно. */
    public void wifi() {
        // Викликає Rust, коли вже слухає порт: прийом тоді не прив'язано до однієї мережі, і зміна Wi-Fi його не ламає.
        ConnectivityManager m = getSystemService(ConnectivityManager.class);
        for (Network n : m.getAllNetworks()) if (has(m, n, NetworkCapabilities.TRANSPORT_WIFI) && !has(m, n, NetworkCapabilities.TRANSPORT_VPN)) { m.bindProcessToNetwork(n); break; }
        NetworkRequest r = new NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET).build();
        try {
            m.registerNetworkCallback(r, new ConnectivityManager.NetworkCallback() {
                @Override public void onAvailable(Network n) { if (Air.spot || n.equals(m.getBoundNetworkForProcess())) return; m.bindProcessToNetwork(n); moved(); }
                @Override public void onLost(Network n) { if (n.equals(m.getBoundNetworkForProcess())) hold(MainActivity.this); }
            });
        } catch (RuntimeException e) { android.util.Log.e("khort", "network", e); }
        moved();
    }
    /** Повернутись до звичайного Wi-Fi, якщо він є. */
    static void hold(Context c) {
        ConnectivityManager m = c.getSystemService(ConnectivityManager.class);
        Network w = null;
        for (Network n : m.getAllNetworks()) if (has(m, n, NetworkCapabilities.TRANSPORT_WIFI) && !has(m, n, NetworkCapabilities.TRANSPORT_VPN)) { w = n; break; }
        m.bindProcessToNetwork(Air.spot ? null : w);
        moved();
    }
    // ---------- без спільної мережі ----------
    private Air air;
    private synchronized Air air() { if (air == null) air = new Air(getApplicationContext()); return air; }
    public String btState() { return air().state(); }
    public void btScan(int m) { air().scan(m); }
    public void btSay(byte[] d) { air().say(d); }
    public int btDial(String mac) { return air().dial(mac); }
    public byte[] btRead(int n) { return air().read(n); }
    public boolean btWrite(int n, byte[] b) { return air().write(n, b); }
    public void btHang(int n) { air().hang(n); }
    public boolean spot(String s, String p) { return air().spot(s, p); }
    public void unspot() { air().unspot(); }
    public String join(String s, String p) { return air().join(s, p); }
    public void leave() { air().leave(); }
    /** Дозволи, а потім увімкнути сам Bluetooth. */
    public void btOn() {
        runOnUiThread(() -> {
            try {
                List<String> v = Air.wants();
                v.removeIf(p -> checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED);
                switch (air().state()) {
                    case "ask":
                        // Відмовили назавжди: Android більше не питає, лишаються налаштування.
                        if (asked && v.stream().noneMatch(this::shouldShowRequestPermissionRationale)) startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", getPackageName(), null)));
                        else { asked = true; requestPermissions(v.toArray(new String[0]), NEAR); }
                        break;
                    case "off": startActivity(new Intent(android.bluetooth.BluetoothAdapter.ACTION_REQUEST_ENABLE)); break;
                    case "place": startActivity(new Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS)); break;
                    default: if (!v.isEmpty() && !asked) { asked = true; requestPermissions(v.toArray(new String[0]), NEAR); }
                }
            } catch (RuntimeException e) { android.util.Log.w("khort", "bt", e); }
        });
    }
    private boolean asked;
    // ---------- захист ----------
    /** Ключ лежить у самому Android, дістати його з телефона не можна: скопійовані файли khort нічого не дадуть. */
    private static javax.crypto.SecretKey key() throws java.security.GeneralSecurityException, IOException {
        java.security.KeyStore k = java.security.KeyStore.getInstance("AndroidKeyStore");
        k.load(null);
        java.security.Key old = k.getKey("khort", null);
        if (old != null) return (javax.crypto.SecretKey) old;
        javax.crypto.KeyGenerator g = javax.crypto.KeyGenerator.getInstance("AES", "AndroidKeyStore");
        g.init(new android.security.keystore.KeyGenParameterSpec.Builder("khort", android.security.keystore.KeyProperties.PURPOSE_ENCRYPT | android.security.keystore.KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes("GCM").setEncryptionPaddings("NoPadding").setKeySize(256).build());
        return g.generateKey();
    }
    /** null: не вийшло. */
    public synchronized byte[] vault(boolean seal, byte[] b) {
        try {
            javax.crypto.Cipher c = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding");
            if (!seal) { c.init(javax.crypto.Cipher.DECRYPT_MODE, key(), new javax.crypto.spec.GCMParameterSpec(128, b, 0, 12)); return c.doFinal(b, 12, b.length - 12); }
            c.init(javax.crypto.Cipher.ENCRYPT_MODE, key());
            byte[] iv = c.getIV(), x = c.doFinal(b), o = java.util.Arrays.copyOf(iv, iv.length + x.length);
            System.arraycopy(x, 0, o, iv.length, x.length);
            return iv.length == 12 ? o : null;
        } catch (java.security.GeneralSecurityException | IOException | RuntimeException e) { android.util.Log.e("khort", "vault", e); return null; }
    }
    /** Відбиток, обличчя або PIN самого телефона. */
    public void unlock(String why) {
        runOnUiThread(() -> {
            android.app.KeyguardManager k = getSystemService(android.app.KeyguardManager.class);
            Intent i = k.isDeviceSecure() ? k.createConfirmDeviceCredentialIntent("khort", why) : null;
            if (i == null) { unlocked(2); return; }
            try { startActivityForResult(i, ME); } catch (ActivityNotFoundException e) { unlocked(2); }
        });
    }
    /** Чат під замком не видно у списку недавніх програм. */
    public void secret(boolean on) { runOnUiThread(() -> { if (on) getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE); else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE); }); }
    /** Правило компанії: лише захищений режим. */
    public boolean policy() {
        Bundle b = getSystemService(android.content.RestrictionsManager.class).getApplicationRestrictions();
        return b != null && b.getBoolean("safe_mode", false);
    }
    // ---------- NFC ----------
    private boolean front, read;
    private String card;
    /** «no»: немає; «off»: вимкнено; «read»: лише читає; «on». */
    public String nfc() {
        NfcAdapter a = NfcAdapter.getDefaultAdapter(this);
        return a == null ? "no" : !a.isEnabled() ? "off" : getPackageManager().hasSystemFeature(PackageManager.FEATURE_NFC_HOST_CARD_EMULATION) ? "on" : "read";
    }
    public void nfcOn() { runOnUiThread(() -> { try { startActivity(new Intent(Settings.ACTION_NFC_SETTINGS)); } catch (ActivityNotFoundException e) { try { startActivity(new Intent(Settings.ACTION_WIRELESS_SETTINGS)); } catch (ActivityNotFoundException x) { /* немає такого екрана */ } } }); }
    /** Читати чужий код дотиком. */
    public void reader(boolean on) { runOnUiThread(() -> { read = on; touch(); }); }
    /** Показувати свій код дотиком; порожньо: ні. */
    public void card(String s) { runOnUiThread(() -> { card = s.isEmpty() ? null : s; touch(); }); }
    private void touch() {
        Card.link = front ? card : null;
        NfcAdapter a = NfcAdapter.getDefaultAdapter(this);
        if (a == null) return;
        try {
            if (front && read) a.enableReaderMode(this, this::near, NfcAdapter.FLAG_READER_NFC_A | NfcAdapter.FLAG_READER_NFC_B, null); else a.disableReaderMode(this);
            if (getPackageManager().hasSystemFeature(PackageManager.FEATURE_NFC_HOST_CARD_EMULATION)) {
                // Інші програми теж можуть прикидатися міткою: поки ми на екрані, відповідаємо ми.
                CardEmulation c = CardEmulation.getInstance(a);
                if (Card.link != null) c.setPreferredService(this, new ComponentName(this, Card.class)); else c.unsetPreferredService(this);
            }
        } catch (RuntimeException e) { android.util.Log.e("khort", "nfc", e); }
    }
    private void near(Tag t) {
        String s = null;
        Ndef n = Ndef.get(t);
        try {
            NdefMessage m = n == null ? null : n.getCachedNdefMessage();
            if (m == null && n != null) { n.connect(); m = n.getNdefMessage(); }
            if (m != null) for (NdefRecord r : m.getRecords()) { Uri u = r.toUri(); if (u != null && "khort".equals(u.getScheme())) s = u.toString(); }
        } catch (IOException | android.nfc.FormatException | RuntimeException e) { android.util.Log.w("khort", "nfc", e); }
        finally { if (n != null) try { n.close(); } catch (IOException e) { /* уже закрито */ } }
        if (s != null) link(s, true); else note("Дотик не прочитано. На іншому телефоні має бути відкрито «Отримати»");
    }
    public String notes() { return getSystemService(NotificationManager.class).areNotificationsEnabled() ? "on" : "off"; }
    private static String[] media() { return Build.VERSION.SDK_INT >= 33 ? new String[] { Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO } : Build.VERSION.SDK_INT >= 30 ? new String[] { Manifest.permission.READ_EXTERNAL_STORAGE } : new String[] { Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE }; }
    private boolean seesMedia() { for (String p : media()) if (checkSelfPermission(p) != PackageManager.PERMISSION_GRANTED) return false; return true; }

    // ---------- «Зняти для ПК» ----------

    private static final Uri ALL = MediaStore.Files.getContentUri("external");
    /** Останній знімок до відкриття камери: усе новіше наше. */
    private static volatile long last = -1, since;
    private static final java.util.Map<Long, Uri> found = new java.util.concurrent.ConcurrentHashMap<>();
    public void shoot() { last = -1; runOnUiThread(() -> { if (seesMedia()) film(); else requestPermissions(media(), SHOOT); }); }
    /** Звичайна камера телефона, з усіма її режимами. */
    private void film() {
        try (Cursor c = getContentResolver().query(ALL, new String[] { "_id" }, null, null, "_id DESC")) {
            found.clear();
            since = System.currentTimeMillis() / 1000 - 2;
            last = c != null && c.moveToFirst() ? c.getLong(0) : 0;
            startActivity(new Intent(MediaStore.INTENT_ACTION_STILL_IMAGE_CAMERA));
        } catch (ActivityNotFoundException | SecurityException e) { last = -1; noShoot(); note("Не вдалося відкрити камеру"); }
    }
    public String shots() {
        if (last < 0) return "";
        StringBuilder s = new StringBuilder();
        try (Cursor c = getContentResolver().query(ALL, new String[] { "_id", "_data", "media_type" }, "_id > ? AND date_added >= ? AND media_type IN (1, 3)", new String[] { String.valueOf(last), String.valueOf(since) }, "_id")) {
            while (c != null && c.moveToNext()) {
                String p = c.getString(1);
                // Знімки й записи екрана лежать поруч, але це не камера.
                if (p == null || !p.contains("/DCIM/") || p.contains("/Screen") || p.indexOf('\n') >= 0) continue;
                found.put(c.getLong(0), android.content.ContentUris.withAppendedId(c.getInt(2) == 1 ? MediaStore.Images.Media.EXTERNAL_CONTENT_URI : MediaStore.Video.Media.EXTERNAL_CONTENT_URI, c.getLong(0)));
                s.append(c.getLong(0)).append('\t').append(p).append('\n');
            }
        } catch (RuntimeException e) { android.util.Log.w("khort", "shots", e); }
        return s.toString();
    }
    /** Стерти чуже фото Android дозволяє лише після власного запитання. */
    public void erase(String ids) {
        runOnUiThread(() -> {
            List<Uri> v = new ArrayList<>();
            for (String s : ids.split(" ")) { Uri u = s.isEmpty() ? null : found.get(Long.parseLong(s)); if (u != null) v.add(u); }
            if (v.isEmpty()) { erased(false); return; }
            try {
                if (Build.VERSION.SDK_INT >= 30) { startIntentSenderForResult(MediaStore.createDeleteRequest(getContentResolver(), v).getIntentSender(), ERASE, null, 0, 0, 0); return; }
                int n = 0;
                for (Uri u : v) n += getContentResolver().delete(u, null, null);
                erased(n == v.size());
            } catch (android.content.IntentSender.SendIntentException | RuntimeException e) { android.util.Log.w("khort", "erase", e); erased(false); }
        });
    }
    public void notesOn() { runOnUiThread(() -> { try { startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, getPackageName())); } catch (ActivityNotFoundException e) { /* немає такого екрана */ } }); }
    private static boolean has(ConnectivityManager m, Network n, int t) { NetworkCapabilities c = m.getNetworkCapabilities(n); return c != null && c.hasTransport(t); }
    public String net() {
        ConnectivityManager m = getSystemService(ConnectivityManager.class);
        boolean near = false;
        for (Network n : m.getAllNetworks()) {
            if (has(m, n, NetworkCapabilities.TRANSPORT_VPN)) return "vpn";
            near |= has(m, n, NetworkCapabilities.TRANSPORT_WIFI) || has(m, n, NetworkCapabilities.TRANSPORT_ETHERNET);
        }
        if (near) return "wifi";
        // Телефон сам роздає Wi-Fi: мережі в списку немає, але сусіди є.
        try { for (java.net.NetworkInterface i : java.util.Collections.list(java.net.NetworkInterface.getNetworkInterfaces())) if (i.isUp() && (i.getName().startsWith("wlan") || i.getName().startsWith("ap") || i.getName().startsWith("swlan")) && i.getInterfaceAddresses().size() > 0) return "other"; } catch (java.net.SocketException e) { /* вважаємо, що немає */ }
        return "none";
    }
    private static void look(Configuration c) { day((c.uiMode & Configuration.UI_MODE_NIGHT_MASK) != Configuration.UI_MODE_NIGHT_YES); }
    private static void layout(View v, boolean light) {
        int f = View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION;
        if (light) f |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        v.setSystemUiVisibility(f);
    }
    /** Куди складаємо отримане: звичайна папка «Завантаження», а якщо туди не можна, то власна. */
    static File dir(Context c) {
        File d = new File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Khort");
        if ((d.isDirectory() || d.mkdirs()) && d.canWrite()) return d;
        File own = c.getExternalFilesDir(null);
        return own != null ? own : c.getFilesDir();
    }

    // ---------- викликає Rust ----------

    public String lang() { return Locale.getDefault().getLanguage(); }
    public String model() { String n = null; try { n = Settings.Global.getString(getContentResolver(), "device_name"); } catch (RuntimeException e) { /* візьмемо модель */ } return n == null || n.trim().isEmpty() ? Build.MODEL : n; }
    public String dest() { return dir(this).getPath(); }
    public String offset() { return String.valueOf(TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000); }
    public void hide() { runOnUiThread(() -> moveTaskToBack(true)); }
    public void busy(boolean on) { Keep.busy(this, on); }
    public void bars(boolean on) {
        light = on;
        runOnUiThread(() -> {
            View v = getWindow().getDecorView();
            layout(v, light);
            if (Build.VERSION.SDK_INT >= 30 && v.getWindowInsetsController() != null) {
                int m = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                v.getWindowInsetsController().setSystemBarsAppearance(light ? m : 0, m);
            }
        });
    }
    public void clipSet(String s) { runOnUiThread(() -> getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("khort", s))); }
    public String clipGet() {
        FutureTask<String> t = new FutureTask<>(() -> {
            ClipData c = getSystemService(ClipboardManager.class).getPrimaryClip();
            CharSequence s = c == null || c.getItemCount() == 0 ? null : c.getItemAt(0).coerceToText(this);
            return s == null ? null : s.toString();
        });
        runOnUiThread(t);
        try { return t.get(1, TimeUnit.SECONDS); } catch (Exception e) { return null; }
    }
    /** Звичайне поле вводу Android: з ним працюють усі клавіатури й мови. */
    public void ask(int tag, String title, String value, String ok, boolean many) {
        runOnUiThread(() -> {
            EditText e = new EditText(this);
            e.setText(value);
            e.setSelection(value.length());
            e.setInputType(InputType.TYPE_CLASS_TEXT | (many ? InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES : 0));
            if (many) { e.setMinLines(4); e.setMaxLines(10); e.setGravity(android.view.Gravity.TOP); }
            FrameLayout f = new FrameLayout(this);
            int p = (int) (getResources().getDisplayMetrics().density * 20);
            f.setPadding(p, p / 2, p, 0);
            f.addView(e);
            AlertDialog d = new AlertDialog.Builder(this, light ? android.R.style.Theme_DeviceDefault_Light_Dialog_Alert : android.R.style.Theme_DeviceDefault_Dialog_Alert).setTitle(title).setView(f).setPositiveButton(ok, (x, n) -> typed(tag, e.getText().toString())).setNegativeButton(android.R.string.cancel, null).create();
            d.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
            d.show();
            e.requestFocus();
        });
    }
    public void tell(String title, String text) {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return;
        Keep.channels(this);
        getSystemService(NotificationManager.class).notify(news++, new Notification.Builder(this, Keep.NEWS).setSmallIcon(R.drawable.mark).setContentTitle(title).setContentText(text).setAutoCancel(true).setContentIntent(Keep.home(this)).build());
    }
    /** Повідомлення з чату: натискання відкриває саме його. */
    public void tellChat(String title, String text, String id) {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return;
        Keep.channels(this);
        Intent i = new Intent(this, MainActivity.class).putExtra("chat", id).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP);
        android.app.PendingIntent p = android.app.PendingIntent.getActivity(this, id.hashCode(), i, android.app.PendingIntent.FLAG_IMMUTABLE | android.app.PendingIntent.FLAG_UPDATE_CURRENT);
        getSystemService(NotificationManager.class).notify(id, 1, new Notification.Builder(this, Keep.NEWS).setSmallIcon(R.drawable.mark).setContentTitle(title).setContentText(text).setAutoCancel(true).setContentIntent(p).build());
    }
    public void scan(String path) { MediaScannerConnection.scanFile(this, new String[] { path }, null, null); }
    /** Завантажує файл оновлення. Що це саме він, перевіряє khort за підписом автора. Повертає код відповіді або 0. */
    public int pull(String url, String to, long max) {
        if (!url.startsWith("https://")) return 0;
        java.net.HttpURLConnection c = null;
        try {
            c = (java.net.HttpURLConnection) new java.net.URL(url).openConnection();
            c.setConnectTimeout(15000); c.setReadTimeout(30000); c.setUseCaches(false);
            c.setRequestProperty("User-Agent", "khort");
            int code = c.getResponseCode();
            if (code != 200) return code;
            byte[] b = new byte[1 << 16]; long all = 0;
            try (java.io.InputStream i = c.getInputStream(); java.io.FileOutputStream o = new java.io.FileOutputStream(to)) {
                for (int n; (n = i.read(b)) > 0; ) { all += n; if (all > max) return 0; o.write(b, 0, n); }
            }
            return 200;
        } catch (IOException | RuntimeException e) { return 0; } finally { if (c != null) c.disconnect(); }
    }
    /** Вікно встановлення показує сама система: без згоди людини нічого не зміниться. */
    public boolean install() {
        if (!Files.update(this).isFile()) return false;
        runOnUiThread(() -> { try { startActivity(new Intent(Intent.ACTION_VIEW).setDataAndType(Files.updateUri(this), "application/vnd.android.package-archive").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)); } catch (RuntimeException e) { note("Не вдалося запустити оновлення"); } });
        return true;
    }
    /** Лише сторінки: інші адреси могли б запустити чужу програму. */
    public void browse(String u) { if (!u.startsWith("https://") && !u.startsWith("http://")) return; runOnUiThread(() -> { try { startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(u)).addCategory(Intent.CATEGORY_BROWSABLE)); } catch (ActivityNotFoundException e) { note("Немає програми для такого файлу"); } }); }
    public void downloads() { runOnUiThread(() -> { try { startActivity(new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)); } catch (ActivityNotFoundException e) { note("Немає програми для такого файлу"); } }); }
    public void open(String path) {
        File f = new File(path);
        if (f.isDirectory()) { downloads(); return; }
        runOnUiThread(() -> {
            try {
                Uri u = Files.uri(this, f);
                startActivity(new Intent(Intent.ACTION_VIEW).setDataAndType(u, Files.type(f.getName())).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
            } catch (IOException | RuntimeException e) { note("Немає програми для такого файлу"); }
        });
    }
    public void camera() {
        runOnUiThread(() -> {
            if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) startActivity(new Intent(this, Camera.class));
            else requestPermissions(new String[] { Manifest.permission.CAMERA }, LOOK);
        });
    }
    @Override public void onRequestPermissionsResult(int code, String[] p, int[] r) {
        super.onRequestPermissionsResult(code, p, r);
        if (code == NEAR && "off".equals(air().state())) btOn();
        if (code == SHOOT) { if (seesMedia()) film(); else { noShoot(); note("Щоб зняте йшло на ПК, дозвольте доступ до всіх фото й відео"); } }
        if (code == LOOK && r.length > 0) { if (r[0] == PackageManager.PERMISSION_GRANTED) startActivity(new Intent(this, Camera.class)); else note("Без дозволу на камеру код не прочитати"); }
    }
    public void pick(boolean photo) {
        runOnUiThread(() -> {
            if (photo && Build.VERSION.SDK_INT >= 33) {
                try { startActivityForResult(new Intent(MediaStore.ACTION_PICK_IMAGES).putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, MediaStore.getPickImagesMaxLimit()), PICK); return; } catch (RuntimeException e) { /* старий вибір нижче */ }
            }
            Intent i = photo ? new Intent(Intent.ACTION_GET_CONTENT).setType("*/*").putExtra(Intent.EXTRA_MIME_TYPES, new String[] { "image/*", "video/*" }) : new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*");
            try { startActivityForResult(i.addCategory(Intent.CATEGORY_OPENABLE).putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true), PICK); } catch (ActivityNotFoundException e) { note("Немає програми для такого файлу"); }
        });
    }

    // ---------- файли ----------

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (code == ERASE) { erased(result == Activity.RESULT_OK); return; }
        if (code == ME) { unlocked(result == Activity.RESULT_OK ? 1 : 0); return; }
        if (code != PICK || result != Activity.RESULT_OK || data == null) return;
        List<Uri> all = new ArrayList<>();
        ClipData c = data.getClipData();
        if (c != null) for (int i = 0; i < c.getItemCount(); i++) all.add(c.getItemAt(i).getUri());
        else if (data.getData() != null) all.add(data.getData());
        take(all, false);
    }
    @SuppressWarnings("deprecation")
    private void from(Intent i) {
        if (i != null && i.getStringExtra("chat") != null) { chat(i.getStringExtra("chat")); return; }
        if (i == null || i.getAction() == null) return;
        // Такий запит може вигадати й інша програма, тож тут без звіряння цифр не знайомимось.
        if (NfcAdapter.ACTION_NDEF_DISCOVERED.equals(i.getAction())) { if (i.getDataString() != null) link(i.getDataString(), false); return; }
        List<Uri> all = new ArrayList<>();
        try {
            if (Intent.ACTION_SEND.equals(i.getAction())) { Uri u = i.getParcelableExtra(Intent.EXTRA_STREAM); if (u != null) all.add(u); }
            else if (Intent.ACTION_SEND_MULTIPLE.equals(i.getAction())) { List<Uri> v = i.getParcelableArrayListExtra(Intent.EXTRA_STREAM); if (v != null) all.addAll(v); }
            else return;
        } catch (RuntimeException e) { return; }
        // Лише дані від інших програм: шлях до власних файлів сюди підсунути не можна.
        String own = getPackageName() + ".files";
        all.removeIf(u -> u == null || !"content".equals(u.getScheme()) || own.equals(u.getAuthority()));
        if (!all.isEmpty()) { take(all, true); return; }
        CharSequence t = i.getCharSequenceExtra(Intent.EXTRA_TEXT);
        if (t != null && t.length() > 0) shared(t.toString());
    }
    /** Копіює вибране до себе: доступ до чужих файлів Android дає ненадовго, а передача може тривати. */
    private void take(List<Uri> all, boolean outside) {
        if (all.isEmpty()) return;
        coming(true);
        new Thread(() -> {
            File dir = new File(getFilesDir(), "send/" + System.nanoTime());
            try {
                if (!dir.mkdirs()) throw new IOException("mkdirs");
                long need = 0;
                for (Uri u : all) need += Math.max(0, size(u));
                if (need + 50_000_000L > dir.getUsableSpace()) { wipe(dir); note("Замало місця, щоб підготувати файли"); return; }
                StringBuilder out = new StringBuilder();
                Set<String> used = new HashSet<>();
                for (Uri u : all) {
                    String n = name(u), base = n;
                    for (int k = 2; !used.add(n.toLowerCase()); k++) { int p = base.lastIndexOf('.'); n = p > 0 ? base.substring(0, p) + " (" + k + ")" + base.substring(p) : base + " (" + k + ")"; }
                    File f = new File(dir, n);
                    try (InputStream in = getContentResolver().openInputStream(u); OutputStream o = new FileOutputStream(f)) {
                        if (in == null) throw new IOException("null");
                        byte[] b = new byte[1 << 18];
                        for (int k; (k = in.read(b)) > 0; ) o.write(b, 0, k);
                    }
                    out.append(f.getPath()).append('\n');
                }
                files(out.toString(), outside);
            } catch (IOException | RuntimeException e) {
                android.util.Log.e("khort", "take", e);
                wipe(dir);
                note("Не вдалося прочитати вибраний файл");
            }
        }).start();
    }
    private long size(Uri u) {
        try (Cursor c = getContentResolver().query(u, new String[] { OpenableColumns.SIZE }, null, null, null)) { if (c != null && c.moveToFirst() && !c.isNull(0)) return c.getLong(0); }
        catch (RuntimeException e) { /* розмір невідомий */ }
        return 0;
    }
    private String name(Uri u) {
        String n = null;
        try (Cursor c = getContentResolver().query(u, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) { if (c != null && c.moveToFirst()) n = c.getString(0); }
        catch (RuntimeException e) { /* візьмемо з адреси */ }
        if (n == null) n = u.getLastPathSegment();
        if (n == null) n = "file";
        n = n.substring(n.lastIndexOf('/') + 1).replaceAll("[\\x00-\\x1f\\\\:*?\"<>|]", "_");
        if (n.isEmpty() || n.equals(".") || n.equals("..")) n = "file";
        if (n.indexOf('.') < 0) {
            String t = null, e = null;
            try { t = getContentResolver().getType(u); } catch (RuntimeException x) { /* без типу */ }
            if (t != null) e = android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(t);
            if (e != null) n += "." + e;
        }
        return n;
    }
    private static void wipe(File f) {
        File[] l = f.listFiles();
        if (l != null) for (File x : l) wipe(x);
        f.delete();
    }
}
