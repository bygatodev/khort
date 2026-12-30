package dev.bygato.khort;

import android.Manifest;
import android.annotation.SuppressLint;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothSocket;
import android.bluetooth.le.AdvertiseCallback;
import android.bluetooth.le.AdvertiseData;
import android.bluetooth.le.AdvertiseSettings;
import android.bluetooth.le.BluetoothLeAdvertiser;
import android.bluetooth.le.BluetoothLeScanner;
import android.bluetooth.le.ScanCallback;
import android.bluetooth.le.ScanFilter;
import android.bluetooth.le.ScanRecord;
import android.bluetooth.le.ScanResult;
import android.bluetooth.le.ScanSettings;
import android.content.Context;
import android.content.pm.PackageManager;
import android.location.LocationManager;
import android.net.ConnectivityManager;
import android.net.LinkAddress;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.net.wifi.WifiNetworkSpecifier;
import android.net.wifi.p2p.WifiP2pConfig;
import android.net.wifi.p2p.WifiP2pManager;
import android.os.Build;
import android.os.Looper;
import android.util.Log;
import java.io.IOException;
import java.net.NetworkInterface;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

/** Радіо без спільної мережі: Bluetooth і власний Wi-Fi. Що й коли робити, вирішує Rust (air.rs). Дозволи перевіряє ready(). */
@SuppressLint("MissingPermission")
final class Air {
    static native void heard(byte[] v);
    private static final int MAKER = 0xffff;
    private static final UUID BOTH = UUID.fromString("6b686f72-7400-4b10-8a10-000000000002"), OLD = UUID.fromString("6b686f72-7400-4b10-8a10-000000000001");
    private final Context c;
    private final ConcurrentHashMap<Integer, BluetoothSocket> open = new ConcurrentHashMap<>();
    private final AtomicInteger next = new AtomicInteger(1);
    private int mode;
    private byte[] said = new byte[0];
    private BluetoothLeScanner ear;
    private BluetoothLeAdvertiser voice;
    private WifiP2pManager.Channel p2p;
    private ConnectivityManager.NetworkCallback guest;
    static volatile boolean spot;

    Air(Context c) { this.c = c; }
    private BluetoothAdapter bt() { BluetoothManager m = c.getSystemService(BluetoothManager.class); return m == null || !c.getPackageManager().hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE) ? null : m.getAdapter(); }
    private boolean may(String p) { return c.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED; }
    /** Чого ще просити. Для Bluetooth і для власного Wi-Fi разом: людина бачить це один раз. */
    static List<String> wants() {
        List<String> v = new ArrayList<>();
        if (Build.VERSION.SDK_INT >= 31) Collections.addAll(v, Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT, Manifest.permission.BLUETOOTH_ADVERTISE);
        if (Build.VERSION.SDK_INT >= 33) v.add(Manifest.permission.NEARBY_WIFI_DEVICES);
        else Collections.addAll(v, Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION);
        return v;
    }
    /** «no»: немає; «ask»: потрібен дозвіл; «off»: вимкнено; «place»: старий Android шукає лише з увімкненим місцем; «on». */
    String state() {
        BluetoothAdapter a = bt();
        if (a == null) return "no";
        if (Build.VERSION.SDK_INT >= 31 ? !may(Manifest.permission.BLUETOOTH_SCAN) || !may(Manifest.permission.BLUETOOTH_CONNECT) : !may(Manifest.permission.ACCESS_FINE_LOCATION)) return "ask";
        if (!a.isEnabled()) return "off";
        if (Build.VERSION.SDK_INT <= 30 && Build.VERSION.SDK_INT >= 28 && !c.getSystemService(LocationManager.class).isLocationEnabled()) return "place";
        return "on";
    }
    private final ScanCallback hears = new ScanCallback() {
        @Override public void onScanResult(int t, ScanResult r) {
            ScanRecord s = r.getScanRecord();
            byte[] v = s == null ? null : s.getManufacturerSpecificData(MAKER);
            if (v != null && v.length == 16) heard(v);
        }
        @Override public void onScanFailed(int e) { Log.w("khort", "scan " + e); synchronized (Air.this) { mode = 0; ear = null; } }
    };
    /** 0: ні; 1: ощадливо; 2: швидко. */
    synchronized void scan(int m) {
        BluetoothAdapter a = bt();
        if (a == null || m == mode && ear != null || m == 0 && ear == null) return;
        try {
            if (ear != null) ear.stopScan(hears);
            ear = null;
            mode = m;
            if (m == 0) return;
            BluetoothLeScanner s = a.getBluetoothLeScanner();
            if (s == null) return;
            ScanFilter f = new ScanFilter.Builder().setManufacturerData(MAKER, new byte[] { 'K' }, new byte[] { (byte) 0xff }).build();
            s.startScan(Collections.singletonList(f), new ScanSettings.Builder().setScanMode(m == 2 ? ScanSettings.SCAN_MODE_LOW_LATENCY : ScanSettings.SCAN_MODE_LOW_POWER).build(), hears);
            ear = s;
        } catch (RuntimeException e) { Log.w("khort", "scan", e); }
    }
    private final AdvertiseCallback talks = new AdvertiseCallback() { @Override public void onStartFailure(int e) { Log.w("khort", "advertise " + e); } };
    synchronized void say(byte[] d) {
        if (Arrays.equals(d, said)) return;
        said = d;
        BluetoothAdapter a = bt();
        if (a == null || Build.VERSION.SDK_INT >= 31 && !may(Manifest.permission.BLUETOOTH_ADVERTISE)) return;
        try {
            if (voice != null) voice.stopAdvertising(talks);
            voice = d.length == 0 ? null : a.getBluetoothLeAdvertiser();
            if (voice != null) voice.startAdvertising(new AdvertiseSettings.Builder().setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_BALANCED).setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_HIGH).setConnectable(false).build(), new AdvertiseData.Builder().addManufacturerData(MAKER, d).build(), talks);
        } catch (RuntimeException e) { Log.w("khort", "advertise", e); }
    }
    /** Подзвонити ПК. Номер каналу, від'ємний, якщо там стара версія; 0: не вийшло. */
    int dial(String mac) {
        BluetoothAdapter a = bt();
        if (a == null) return 0;
        for (UUID u : new UUID[] { BOTH, OLD }) {
            BluetoothSocket s = null;
            try {
                s = a.getRemoteDevice(mac).createInsecureRfcommSocketToServiceRecord(u);
                s.connect();
                int n = next.getAndIncrement();
                open.put(n, s);
                return u == BOTH ? n : -n;
            } catch (IOException | RuntimeException e) {
                Log.w("khort", "dial " + (u == BOTH ? 2 : 1) + ": " + e);
                if (s != null) try { s.close(); } catch (IOException x) { /* уже закрито */ }
            }
        }
        return 0;
    }
    byte[] read(int n) {
        BluetoothSocket s = open.get(n);
        if (s == null) return null;
        try { byte[] b = new byte[16384]; int k = s.getInputStream().read(b); return k <= 0 ? null : Arrays.copyOf(b, k); } catch (IOException e) { return null; }
    }
    boolean write(int n, byte[] b) {
        BluetoothSocket s = open.get(n);
        if (s == null) return false;
        try { s.getOutputStream().write(b); return true; } catch (IOException e) { return false; }
    }
    void hang(int n) { BluetoothSocket s = open.remove(n); if (s != null) try { s.close(); } catch (IOException e) { /* уже закрито */ } }

    // ---------- власний Wi-Fi ----------

    private boolean act(java.util.function.Consumer<WifiP2pManager.ActionListener> f) {
        CountDownLatch l = new CountDownLatch(1);
        AtomicBoolean ok = new AtomicBoolean();
        f.accept(new WifiP2pManager.ActionListener() {
            @Override public void onSuccess() { ok.set(true); l.countDown(); }
            @Override public void onFailure(int why) { Log.w("khort", "p2p " + why); l.countDown(); }
        });
        try { l.await(8, TimeUnit.SECONDS); } catch (InterruptedException e) { /* як невдача */ }
        return ok.get();
    }
    private static boolean here(String net) {
        try { for (NetworkInterface i : Collections.list(NetworkInterface.getNetworkInterfaces())) if (i.isUp()) for (java.net.InterfaceAddress a : i.getInterfaceAddresses()) if (a.getAddress().getHostAddress().startsWith(net)) return true; } catch (IOException e) { /* немає */ }
        return false;
    }
    /** Підняти мережу, до якої під'єднається ПК. Звичайний Wi-Fi телефона зазвичай лишається. */
    boolean spot(String ssid, String pass) {
        WifiP2pManager m = c.getSystemService(WifiP2pManager.class);
        if (m == null || Build.VERSION.SDK_INT < 29 || !may(Build.VERSION.SDK_INT >= 33 ? Manifest.permission.NEARBY_WIFI_DEVICES : Manifest.permission.ACCESS_FINE_LOCATION)) return false;
        try {
            if (p2p == null) p2p = m.initialize(c, Looper.getMainLooper(), null);
            if (p2p == null) return false;
            WifiP2pConfig g = new WifiP2pConfig.Builder().setNetworkName(ssid).setPassphrase(pass).build();
            if (here("192.168.49.")) { act(l -> m.removeGroup(p2p, l)); Thread.sleep(700); }
            // Щойно ввімкнений Wi-Fi Direct перший раз часом відмовляє.
            if (!act(l -> m.createGroup(p2p, g, l))) { Thread.sleep(1500); if (!act(l -> m.createGroup(p2p, g, l))) return false; }
            for (int i = 0; i < 50; i++) {
                if (here("192.168.49.")) {
                    // Прив'язаний до Wi-Fi процес не бачить власної мережі телефона.
                    spot = true;
                    c.getSystemService(ConnectivityManager.class).bindProcessToNetwork(null);
                    return true;
                }
                Thread.sleep(200);
            }
            unspot();
        } catch (InterruptedException | RuntimeException e) { Log.w("khort", "spot", e); }
        return false;
    }
    void unspot() {
        WifiP2pManager m = c.getSystemService(WifiP2pManager.class);
        if (m != null && p2p != null) try { act(l -> m.removeGroup(p2p, l)); } catch (RuntimeException e) { Log.w("khort", "unspot", e); }
        spot = false;
        MainActivity.hold(c);
    }
    /** Зайти в мережу, яку на час передачі підняв ПК. Android один раз питає людину. Порожньо: не вийшло. */
    String join(String ssid, String pass) {
        if (Build.VERSION.SDK_INT < 29) return "";
        ConnectivityManager m = c.getSystemService(ConnectivityManager.class);
        CountDownLatch l = new CountDownLatch(1);
        String[] ip = { "" };
        leave();
        try {
            NetworkRequest r = new NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET).setNetworkSpecifier(new WifiNetworkSpecifier.Builder().setSsid(ssid).setWpa2Passphrase(pass).build()).build();
            guest = new ConnectivityManager.NetworkCallback() {
                @Override public void onLinkPropertiesChanged(Network n, LinkProperties p) {
                    for (LinkAddress a : p.getLinkAddresses()) { String s = a.getAddress().getHostAddress(); if (s != null && s.indexOf(':') < 0) { ip[0] = s; l.countDown(); } }
                }
                @Override public void onUnavailable() { l.countDown(); }
            };
            m.requestNetwork(r, guest, 45000);
            l.await(50, TimeUnit.SECONDS);
        } catch (InterruptedException | RuntimeException e) { Log.w("khort", "join", e); }
        if (ip[0].isEmpty()) leave();
        return ip[0];
    }
    void leave() {
        if (guest == null) return;
        try { c.getSystemService(ConnectivityManager.class).unregisterNetworkCallback(guest); } catch (RuntimeException e) { /* уже немає */ }
        guest = null;
    }
}
