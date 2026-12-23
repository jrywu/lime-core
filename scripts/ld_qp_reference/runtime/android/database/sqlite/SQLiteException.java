package android.database.sqlite;

public class SQLiteException extends android.database.SQLException {
    public SQLiteException() {}
    public SQLiteException(String text) { super(text); }
}
