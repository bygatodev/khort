package dev.bygato.khort;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** Телефон прикидається звичайною NFC-міткою (NFC Forum Type 4), на якій записано посилання khort. Без Android, щоб перевіряти окремо. */
final class Tag4 {
    private static final byte[] APP = { (byte) 0xD2, 0x76, 0, 0, (byte) 0x85, 1, 1 };
    private static final byte[] OK = { (byte) 0x90, 0 }, NO = { 0x6A, (byte) 0x82 }, BAD = { 0x6D, 0 }, RANGE = { 0x6B, 0 };
    /** Опис мітки: версія 2.0, лише читання, файл E104 до 1024 байтів. */
    private static final byte[] ABOUT = { 0, 15, 0x20, 0, (byte) 0xFB, 0, (byte) 0xFB, 4, 6, (byte) 0xE1, 4, 4, 0, 0, (byte) 0xFF };
    private byte[] file;
    private boolean open;

    /** Запис NDEF із посиланням, перед ним довжина. */
    static byte[] pack(String link) {
        byte[] u = link.getBytes(StandardCharsets.US_ASCII);
        int n = u.length + 1;
        boolean small = n < 256;
        byte[] h = small ? new byte[] { (byte) 0xD1, 1, (byte) n, 'U', 0 } : new byte[] { (byte) 0xC1, 1, 0, 0, (byte) (n >> 8), (byte) n, 'U', 0 };
        byte[] o = new byte[2 + h.length + u.length];
        int len = o.length - 2;
        o[0] = (byte) (len >> 8);
        o[1] = (byte) len;
        System.arraycopy(h, 0, o, 2, h.length);
        System.arraycopy(u, 0, o, 2 + h.length, u.length);
        return o;
    }
    void reset() { open = false; file = null; }
    /** Відповідь на команду зчитувача. link == null: нам зараз нема чого показати. */
    byte[] answer(byte[] a, String link) {
        if (a == null || a.length < 4) return BAD;
        if (link == null) { reset(); return NO; }
        int p1 = a[2] & 255, p2 = a[3] & 255;
        if (a[1] == (byte) 0xA4) {
            int n = a.length > 4 ? a[4] & 255 : 0;
            if (a.length < 5 + n) return BAD;
            byte[] d = Arrays.copyOfRange(a, 5, 5 + n);
            file = null;
            if (p1 == 4) { open = Arrays.equals(d, APP); return open ? OK : NO; }
            if (!open || n != 2 || d[0] != (byte) 0xE1) return NO;
            if (d[1] == 3) file = ABOUT; else if (d[1] == 4) file = pack(link); else return NO;
            return OK;
        }
        if (a[1] == (byte) 0xB0) {
            if (file == null) return NO;
            int at = p1 << 8 | p2, want = a.length > 4 ? a[4] & 255 : 0;
            if (want == 0) want = 256;
            if (at > file.length) return RANGE;
            byte[] b = Arrays.copyOfRange(file, at, Math.min(file.length, at + want)), o = Arrays.copyOf(b, b.length + 2);
            o[b.length] = OK[0];
            return o;
        }
        return BAD;
    }
}
