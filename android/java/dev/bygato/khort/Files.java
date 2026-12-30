package dev.bygato.khort;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

/** Дає іншій програмі прочитати отриманий файл, коли людина натиснула «Відкрити». Лише тека отриманого й лише читання. Ще системі: перевірене оновлення khort. */
public class Files extends ContentProvider {
    static Uri uri(Context c, File f) throws IOException {
        String root = MainActivity.dir(c).getCanonicalPath() + "/", path = f.getCanonicalPath();
        if (!path.startsWith(root)) throw new IOException(path);
        return new Uri.Builder().scheme("content").authority(c.getPackageName() + ".files").path(path.substring(root.length())).build();
    }
    private static final String UPDATE = "/.khort-update/khort.apk";
    static File update(Context c) { return new File(c.getFilesDir(), "update/khort.apk"); }
    static Uri updateUri(Context c) { return new Uri.Builder().scheme("content").authority(c.getPackageName() + ".files").path(UPDATE).build(); }
    static String type(String name) {
        int i = name.lastIndexOf('.');
        String t = i < 0 ? null : MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substring(i + 1).toLowerCase());
        return t == null ? "application/octet-stream" : t;
    }
    private File file(Uri u) throws FileNotFoundException {
        if (UPDATE.equals(u.getPath())) return update(getContext());
        try {
            File root = MainActivity.dir(getContext()).getCanonicalFile(), f = new File(root, u.getPath()).getCanonicalFile();
            if (f.getPath().startsWith(root.getPath() + "/") && f.isFile()) return f;
        } catch (IOException e) { /* нижче */ }
        throw new FileNotFoundException(u.toString());
    }
    @Override public boolean onCreate() { return true; }
    @Override public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException { return ParcelFileDescriptor.open(file(u), ParcelFileDescriptor.MODE_READ_ONLY); }
    @Override public String getType(Uri u) { return type(u.getPath()); }
    @Override public Cursor query(Uri u, String[] want, String s, String[] a, String o) {
        String[] cols = want != null ? want : new String[] { OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE };
        MatrixCursor c = new MatrixCursor(cols, 1);
        try {
            File f = file(u);
            Object[] row = new Object[cols.length];
            for (int i = 0; i < cols.length; i++) row[i] = OpenableColumns.DISPLAY_NAME.equals(cols[i]) ? f.getName() : OpenableColumns.SIZE.equals(cols[i]) ? (Object) f.length() : null;
            c.addRow(row);
        } catch (FileNotFoundException e) { /* порожня відповідь */ }
        return c;
    }
    @Override public Uri insert(Uri u, ContentValues v) { return null; }
    @Override public int delete(Uri u, String s, String[] a) { return 0; }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { return 0; }
}
