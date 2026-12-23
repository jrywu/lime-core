package android.database;

public class SQLException extends RuntimeException {
    public SQLException() {}
    public SQLException(String text) { super(text); }
}
