package dev.bygato.khort;

import android.app.Activity;
import android.graphics.Color;
import android.graphics.ImageFormat;
import android.os.Bundle;
import android.view.Gravity;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.widget.FrameLayout;
import android.widget.TextView;
import java.io.IOException;
import java.util.List;

/** Камера для QR-коду. Кадри нікуди не зберігаються: код у них шукає Rust. */
@SuppressWarnings("deprecation")
public class Camera extends Activity implements SurfaceHolder.Callback, android.hardware.Camera.PreviewCallback {
    static native String look(byte[] y, int w, int h);
    private android.hardware.Camera cam;
    private SurfaceView view;
    private FrameLayout box;
    private volatile boolean busy, done;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        box = new FrameLayout(this);
        box.setBackgroundColor(Color.BLACK);
        view = new SurfaceView(this);
        box.addView(view, new FrameLayout.LayoutParams(-1, -1, Gravity.CENTER));
        TextView t = new TextView(this);
        t.setText(R.string.aim);
        t.setTextColor(Color.WHITE);
        t.setTextSize(20);
        t.setGravity(Gravity.CENTER);
        t.setBackgroundColor(0xB0000000);
        int p = (int) (getResources().getDisplayMetrics().density * 24);
        t.setPadding(p, p, p, p * 2);
        box.addView(t, new FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM));
        setContentView(box);
        view.getHolder().addCallback(this);
    }
    @Override public void surfaceCreated(SurfaceHolder h) {
        try {
            cam = android.hardware.Camera.open();
            if (cam == null) throw new RuntimeException("camera");
            android.hardware.Camera.Parameters p = cam.getParameters();
            android.hardware.Camera.Size best = null;
            for (android.hardware.Camera.Size s : p.getSupportedPreviewSizes()) if (s.width <= 1280 && (best == null || s.width * s.height > best.width * best.height)) best = s;
            if (best != null) p.setPreviewSize(best.width, best.height);
            p.setPreviewFormat(ImageFormat.NV21);
            List<String> f = p.getSupportedFocusModes();
            if (f.contains("continuous-picture")) p.setFocusMode("continuous-picture"); else if (f.contains("auto")) p.setFocusMode("auto");
            cam.setParameters(p);
            android.hardware.Camera.CameraInfo i = new android.hardware.Camera.CameraInfo();
            android.hardware.Camera.getCameraInfo(0, i);
            cam.setDisplayOrientation(i.orientation);
            // Без спотворення: ширина на весь екран, висота за кадром.
            if (best != null) { int w = box.getWidth(); view.setLayoutParams(new FrameLayout.LayoutParams(w, w * best.width / best.height, Gravity.CENTER)); }
            cam.setPreviewDisplay(h);
            cam.setPreviewCallback(this);
            cam.startPreview();
        } catch (IOException | RuntimeException e) { MainActivity.note("Камера не відкрилася"); finish(); }
    }
    @Override public void onPreviewFrame(byte[] d, android.hardware.Camera c) {
        if (busy || done || d == null) return;
        busy = true;
        android.hardware.Camera.Size s = c.getParameters().getPreviewSize();
        byte[] y = java.util.Arrays.copyOf(d, s.width * s.height);
        new Thread(() -> {
            if (!done && look(y, s.width, s.height) != null) { done = true; runOnUiThread(this::finish); }
            busy = false;
        }).start();
    }
    @Override public void surfaceChanged(SurfaceHolder h, int f, int w, int hh) { }
    @Override public void surfaceDestroyed(SurfaceHolder h) { if (cam != null) { cam.setPreviewCallback(null); cam.stopPreview(); cam.release(); cam = null; } }
}
