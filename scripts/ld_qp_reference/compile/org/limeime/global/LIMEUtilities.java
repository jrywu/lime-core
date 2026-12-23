package org.limeime.global;

import android.content.Context;
import android.content.Intent;
import java.io.File;
import java.io.InputStream;

/** Stand-in for the file and notification helpers. The search and learning code does not depend on them. */
public class LIMEUtilities {
    public static void copyRAWFile(InputStream in, File file) { throw new UnsupportedOperationException(); }
    public static File isFileExist(String path) { return null; }
    public static File isFileNotExist(String path) { return null; }
    public static void showNotification(Context context, boolean cancel, CharSequence title, CharSequence text, Intent intent) {}
}
