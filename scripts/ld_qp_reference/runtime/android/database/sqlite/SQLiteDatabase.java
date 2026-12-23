package android.database.sqlite;

import android.content.ContentValues;
import android.database.Cursor;
import java.lang.reflect.Proxy;
import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** Test stand-in on JDBC. It has only the calls that LimeDB makes. */
public final class SQLiteDatabase {
    public final Connection jdbc;
    public SQLiteDatabase(Connection jdbc) { this.jdbc = jdbc; }

    public boolean isOpen() {
        try { return !jdbc.isClosed(); } catch (Exception e) { return false; }
    }
    public void close() { run(() -> { jdbc.close(); return 0; }); }
    public void beginTransaction() { execSQL("SAVEPOINT s"); done = false; }
    public void setTransactionSuccessful() { done = true; }
    public void endTransaction() { if (!done) execSQL("ROLLBACK TO s"); execSQL("RELEASE s"); }
    private boolean done;

    public void execSQL(String sql) { update(sql, List.of()); }
    public void execSQL(String sql, Object[] args) { update(sql, Arrays.asList(args)); }

    public Cursor rawQuery(String sql, String[] args) {
        return run(() -> {
            List<String> names = new ArrayList<>();
            List<String[]> rows = new ArrayList<>();
            try (PreparedStatement stmt = jdbc.prepareStatement(sql)) {
                for (int i = 0; args != null && i < args.length; i++) stmt.setString(i + 1, args[i]);
                ResultSet set = stmt.executeQuery();
                int width = set.getMetaData().getColumnCount();
                for (int i = 1; i <= width; i++) names.add(set.getMetaData().getColumnLabel(i));
                while (set.next()) {
                    String[] row = new String[width];
                    for (int i = 0; i < width; i++) row[i] = set.getString(i + 1);
                    rows.add(row);
                }
            }
            return cursor(names, rows);
        });
    }

    public Cursor query(String table, String[] columns, String where, String[] args,
                        String group, String having, String order) {
        return query(table, columns, where, args, group, having, order, null);
    }
    public Cursor query(String table, String[] columns, String where, String[] args,
                        String group, String having, String order, String limit) {
        String sql = "SELECT " + (columns == null ? "*" : String.join(", ", columns)) + " FROM " + table
                + (where == null || where.isEmpty() ? "" : " WHERE " + where)
                + (group == null ? "" : " GROUP BY " + group) + (having == null ? "" : " HAVING " + having)
                + (order == null ? "" : " ORDER BY " + order) + (limit == null ? "" : " LIMIT " + limit);
        return rawQuery(sql, args);
    }

    public long insert(String table, String nullColumn, ContentValues values) {
        String marks = String.join(",", java.util.Collections.nCopies(values.map.size(), "?"));
        update("INSERT INTO " + table + "(" + String.join(",", values.map.keySet()) + ") VALUES(" + marks + ")",
                new ArrayList<>(values.map.values()));
        return 1;
    }
    public int update(String table, ContentValues values, String where, String[] args) {
        List<Object> all = new ArrayList<>(values.map.values());
        if (args != null) all.addAll(Arrays.asList(args));
        return update("UPDATE " + table + " SET " + String.join("=?,", values.map.keySet()) + "=?"
                + (where == null ? "" : " WHERE " + where), all);
    }

    private int update(String sql, List<?> args) {
        return run(() -> {
            try (PreparedStatement stmt = jdbc.prepareStatement(sql)) {
                for (int i = 0; i < args.size(); i++) stmt.setObject(i + 1, args.get(i));
                stmt.execute();
                return stmt.getUpdateCount();
            }
        });
    }

    private static Cursor cursor(List<String> names, List<String[]> rows) {
        int[] at = {-1};
        return (Cursor) Proxy.newProxyInstance(Cursor.class.getClassLoader(), new Class<?>[]{Cursor.class},
                (proxy, method, a) -> {
                    switch (method.getName()) {
                        case "moveToFirst": at[0] = 0; return !rows.isEmpty();
                        case "moveToNext": return ++at[0] < rows.size();
                        case "isAfterLast": return at[0] >= rows.size();
                        case "getCount": return rows.size();
                        case "getColumnNames": return names.toArray(new String[0]);
                        case "getColumnIndex":
                            for (int i = 0; i < names.size(); i++) if (names.get(i).equalsIgnoreCase((String) a[0])) return i;
                            return -1;
                        case "getString": return rows.get(at[0])[(int) a[0]];
                        case "getInt": {
                            // Android converts NULL to 0 and truncates a real number.
                            String text = rows.get(at[0])[(int) a[0]];
                            return text == null || text.isEmpty() ? 0 : (int) Double.parseDouble(text);
                        }
                        case "close": return null;
                        default: throw new UnsupportedOperationException(method.getName());
                    }
                });
    }

    private interface Work<T> { T call() throws Exception; }
    private synchronized <T> T run(Work<T> work) {
        try { return work.call(); }
        catch (java.sql.SQLException e) { throw new SQLiteException(e.getMessage()); }
        catch (Exception e) { throw new RuntimeException(e); }
    }
}
