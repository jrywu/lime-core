package android.util;

/** Test stand-in. Prints errors only, because the reference code hides many exceptions. */
public final class Log {
    public static int i(String tag, String text) { return 0; }
    public static int d(String tag, String text) { return 0; }
    public static int v(String tag, String text) { return 0; }
    public static int w(String tag, String text) { return 0; }
    public static int w(String tag, String text, Throwable error) { return 0; }
    public static int e(String tag, String text) { return e(tag, text, null); }
    public static int e(String tag, String text, Throwable error) {
        System.err.println(tag + ": " + text + (error == null ? "" : " " + error));
        return 0;
    }
}
