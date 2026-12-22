package org.limeime;

/** Compile-time stand-in. Harness.java has the few host rules that the cases need. */
public class LIMEService extends android.app.Service {
    public android.os.IBinder onBind(android.content.Intent intent) { return null; }
    public void showReverseLookup(String text) {}
}
