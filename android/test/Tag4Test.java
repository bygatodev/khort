package dev.bygato.khort;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** javac -d /tmp/t java/dev/bygato/khort/Tag4.java test/Tag4Test.java && java -cp /tmp/t dev.bygato.khort.Tag4Test
 *  Читає мітку так, як це робить Android: за правилами NFC Forum Type 4. */
public class Tag4Test {
    static byte[] h(String s) { byte[] b = new byte[s.length() / 2]; for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(s.substring(2 * i, 2 * i + 2), 16); return b; }
    static void check(boolean ok, String what) { if (!ok) throw new AssertionError(what); }
    static byte[] ask(Tag4 t, byte[] c, String link) { byte[] r = t.answer(c, link); int n = r.length; check(r[n - 2] == (byte) 0x90 && r[n - 1] == 0, "відмова на " + Arrays.toString(c)); return Arrays.copyOf(r, n - 2); }
    static String read(String link) {
        Tag4 t = new Tag4();
        ask(t, h("00A4040007D276000085010100"), link);
        ask(t, h("00A4000C02E103"), link);
        byte[] cc = ask(t, h("00B000000F"), link);
        check(cc.length == 15 && cc[1] == 15 && cc[7] == 4 && cc[8] == 6 && cc[13] == 0, "опис");
        int step = (cc[3] & 255) << 8 | cc[4] & 255, max = (cc[11] & 255) << 8 | cc[12] & 255;
        ask(t, new byte[] { 0, (byte) 0xA4, 0, 12, 2, cc[9], cc[10] }, link);
        byte[] l = ask(t, h("00B0000002"), link);
        int n = (l[0] & 255) << 8 | l[1] & 255;
        check(n + 2 <= max, "завелике: " + n);
        byte[] m = new byte[n];
        for (int at = 0; at < n; ) { int k = Math.min(step, n - at); byte[] p = ask(t, new byte[] { 0, (byte) 0xB0, (byte) (at + 2 >> 8), (byte) (at + 2), (byte) k }, link); check(p.length == k, "шматок"); System.arraycopy(p, 0, m, at, k); at += k; }
        boolean small = (m[0] & 0x10) != 0;
        check((m[0] & 0xC7) == 0xC1 && m[1] == 1, "заголовок");
        int len = small ? m[2] & 255 : (m[2] & 255) << 24 | (m[3] & 255) << 16 | (m[4] & 255) << 8 | m[5] & 255, at = small ? 3 : 6;
        check(m[at] == 'U' && m[at + 1] == 0 && at + 1 + len == n, "довжина");
        return new String(m, at + 2, len - 1, StandardCharsets.US_ASCII);
    }
    public static void main(String[] x) {
        for (int n : new int[] { 1, 6 }) {
            StringBuilder s = new StringBuilder("khort://add?i=" + "ab".repeat(32) + "&k=" + "cd".repeat(16) + "&a=192.168.100.100:53318");
            for (int i = 1; i < n; i++) s.append(",192.168.100.").append(100 + i).append(":53318");
            check(read(s.toString()).equals(s.toString()), "посилання");
        }
        for (int n = 240; n < 270; n++) { String s = "k".repeat(n); check(read(s).equals(s), "межа " + n); }
        Tag4 t = new Tag4();
        check(t.answer(h("00A4040007D276000085010100"), null)[0] == 0x6A, "закритий екран мовчить");
        ask(t, h("00A4040007D276000085010100"), "a");
        ask(t, h("00A4000C02E104"), "a");
        check(t.answer(h("00B0000002"), null)[0] == 0x6A && t.answer(h("00B0000002"), "a")[0] == 0x6A, "закрили посеред читання");
        for (String s : new String[] { "", "00", "00A40400", "00A40400FF01", "00A4000C02E1", "00D60000", "00B0FFFF10" }) t.answer(h(s), "a");
        System.out.println("Tag4: усе гаразд");
    }
}
