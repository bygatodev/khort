package dev.bygato.khort;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;

/** Тримає khort живим, поки він згорнутий: інакше Android зупинить передачу й пошук. */
public class Keep extends Service {
    static final String WORK = "work", NEWS = "news";
    private static WifiManager.MulticastLock ears;
    private static WifiManager.WifiLock wifi;
    private static PowerManager.WakeLock awake;

    static void channels(Context c) {
        NotificationManager m = c.getSystemService(NotificationManager.class);
        NotificationChannel a = new NotificationChannel(WORK, c.getString(R.string.work), NotificationManager.IMPORTANCE_LOW);
        a.setShowBadge(false);
        m.createNotificationChannel(a);
        m.createNotificationChannel(new NotificationChannel(NEWS, c.getString(R.string.news), NotificationManager.IMPORTANCE_HIGH));
    }
    static PendingIntent home(Context c) {
        return PendingIntent.getActivity(c, 0, new Intent(c, MainActivity.class).setAction(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE);
    }
    /** Під час передачі не даємо заснути процесору й Wi-Fi. */
    static synchronized void busy(Context c, boolean on) {
        if (awake == null) {
            awake = ((PowerManager) c.getSystemService(POWER_SERVICE)).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "khort:send");
            awake.setReferenceCounted(false);
            wifi = ((WifiManager) c.getApplicationContext().getSystemService(WIFI_SERVICE)).createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "khort:send");
            wifi.setReferenceCounted(false);
        }
        if (on) { awake.acquire(10 * 60 * 1000L); if (!wifi.isHeld()) wifi.acquire(); }
        else { if (awake.isHeld()) awake.release(); if (wifi.isHeld()) wifi.release(); }
    }
    @Override public int onStartCommand(Intent i, int flags, int id) {
        channels(this);
        Notification n = new Notification.Builder(this, WORK).setSmallIcon(R.drawable.mark).setContentTitle(getString(R.string.on)).setContentText(getString(R.string.on_text)).setContentIntent(home(this)).setOngoing(true).build();
        if (Build.VERSION.SDK_INT >= 29) startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE); else startForeground(1, n);
        if (ears == null) {
            ears = ((WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE)).createMulticastLock("khort");
            ears.setReferenceCounted(false);
            ears.acquire();
        }
        return START_NOT_STICKY;
    }
    @Override public void onTaskRemoved(Intent i) { stopSelf(); }
    @Override public IBinder onBind(Intent i) { return null; }
}
