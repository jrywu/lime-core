import android.content.Context;
import android.database.sqlite.SQLiteDatabase;
import androidx.preference.PreferenceManager;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.sql.DriverManager;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.limeime.SearchServer;
import org.limeime.data.Mapping;
import org.limeime.global.LIMEPreferenceManager;
import org.limeime.limedb.LimeDB;

/**
 * Runs the unmodified Android SearchServer and LimeDB classes on a SQLite file.
 * run_ld_qp_reference.py sends one tab-separated command per line and reads one line per result.
 * The host part repeats the buffer rules of LIMEService.commitTyped, handleBackspace, and onFinishInput.
 */
public final class Harness {
    private static final PrintStream out = new PrintStream(System.out, true, StandardCharsets.UTF_8);
    private static SearchServer search;
    private static LimeDB store;
    private static StringBuilder composing = new StringBuilder();
    private static String ldBuffer = "";
    private static List<Mapping> shown = new ArrayList<>();
    private static Set<Thread> baseline;

    public static void main(String[] args) throws Exception {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        PreferenceManager.getDefaultSharedPreferences(null);
        for (String line; (line = in.readLine()) != null; ) {
            String[] a = line.split("\t", -1);
            try {
                String result = run(a);
                join();
                out.println(result);
            } catch (Throwable e) {
                Throwable cause = e instanceof java.lang.reflect.InvocationTargetException ? e.getCause() : e;
                out.println("error\t" + cause);
            }
        }
    }

    private static String run(String[] a) throws Exception {
        switch (a[0]) {
            case "open": open(a[1], a[2]); return "ok";
            case "pref": PreferenceManager.values.put(a[1], a[2].equals("b") ? (Object) Boolean.valueOf(a[3])
                    : a[2].equals("i") ? (Object) Integer.valueOf(a[3]) : a[3]); return "ok";
            case "key": composing.append(a[1]); query(); return view();
            case "backspace": backspace(); return view();
            case "pick": return pick(a[1]);
            case "finish":
                if (!ldBuffer.isEmpty()) { ldBuffer = ""; search.addLDPhrase(null, true); }
                search.postFinishInput();
                composing.setLength(0);
                shown.clear();
                return "ok";
            case "ld": search.addLDPhrase(a[1].equals("null") ? null : unit(a, 1), a[6].equals("1")); return "ok";
            case "commit": search.learnRelatedPhraseAndUpdateScore(unit(a, 1)); return "ok";
            case "split": return "split\t" + length(unit(a, 1), a[6]);
            case "remap": return "remap\t" + store.preProcessingRemappingCode(a[1]);
            case "dual": set(LimeDB.class, null, "codeDualMapped", a[1].equals("1")); return "ok";
            case "stack": seed(a); return "ok";
            default: throw new IllegalArgumentException(a[0]);
        }
    }

    private static void open(String table, String file) throws Exception {
        SQLiteDatabase old = (SQLiteDatabase) get(LimeDB.class, null, "db");
        if (old != null) old.close();
        PreferenceManager.values.clear();
        baseline = new HashSet<>(Thread.getAllStackTraces().keySet());
        Field unsafeField = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        unsafeField.setAccessible(true);
        sun.misc.Unsafe unsafe = (sun.misc.Unsafe) unsafeField.get(null);
        // The constructor imports bundled resources. The cases do not need them.
        Context context = (Context) unsafe.allocateInstance(HostContext.class);
        store = (LimeDB) unsafe.allocateInstance(LimeDB.class);
        LIMEPreferenceManager prefs = new LIMEPreferenceManager(context);
        set(LimeDB.class, store, "mLIMEPref", prefs);
        set(LimeDB.class, store, "mContext", context);
        for (Field f : LimeDB.class.getDeclaredFields()) {
            if (java.lang.reflect.Modifier.isStatic(f.getModifiers())) continue;
            f.setAccessible(true);
            if (f.getType() == HashMap.class) f.set(store, new HashMap<>());
            if (f.getType() == ConcurrentHashMap.class) f.set(store, new ConcurrentHashMap<>());
        }
        for (String name : new String[]{"relatedScore", "blackListCache"}) {
            Field f = LimeDB.class.getDeclaredField(name);
            f.setAccessible(true);
            f.set(store, f.getType() == HashMap.class ? new HashMap<>() : new ConcurrentHashMap<>());
        }
        SQLiteDatabase db = new SQLiteDatabase(DriverManager.getConnection("jdbc:sqlite:" + file));
        // Mark the bundled word lists as current. This prevents an import from the application resources.
        for (String list : new String[]{"emoji", "dictionary"})
            db.execSQL("INSERT INTO im(code,title,desc) VALUES('" + list + "','version','"
                    + get(LimeDB.class, null, list.toUpperCase() + "_DATA_VERSION") + "')");
        set(LimeDB.class, null, "db", db);
        set(LimeDB.class, null, "codeDualMapped", false);
        set(LimeDB.class, null, "databaseOnHold", false);

        search = new SearchServer(null);
        set(SearchServer.class, search, "mLIMEPref", prefs);
        set(SearchServer.class, null, "dbadapter", store);
        set(SearchServer.class, null, "LDPhraseListArray", null);
        set(SearchServer.class, null, "LDPhraseList", null);
        set(SearchServer.class, null, "maxCodeLength", 4);
        set(SearchServer.class, null, "lastCode", null);
        set(SearchServer.class, null, "abandonPhraseSuggestion", false);
        set(SearchServer.class, null, "isPhysicalKeyboardPressed", false);
        set(SearchServer.class, null, "tablename", table);
        ((List<?>) get(SearchServer.class, null, "scorelist")).clear();
        store.setTableName(table);
        composing = new StringBuilder();
        ldBuffer = "";
        shown = new ArrayList<>();
    }

    // LIMEService starts this query on a second thread. The result does not depend on that.
    private static void query() throws Exception {
        List<Mapping> list = search.getMappingByCode(composing.toString(), true, false);
        shown = list == null ? new ArrayList<>() : new ArrayList<>(list);
    }

    private static void backspace() throws Exception {
        if (composing.length() > 1) {
            composing.setLength(composing.length() - 1);
            query();
        } else {
            composing.setLength(0);
            shown.clear();
        }
    }

    private static String pick(String word) throws Exception {
        Mapping selected = null;
        for (Mapping m : shown) if (selected == null && word.equals(m.getWord())) selected = m;
        if (selected == null) throw new IllegalStateException("no candidate " + word);
        int consumed = length(selected, composing.toString());
        boolean update = false;
        if (composing.length() > selected.getCode().length()) {
            if (ldBuffer.isEmpty()) ldBuffer = composing.toString();
            search.addLDPhrase(selected, false);
            composing.delete(0, consumed);
            if (!composing.toString().equals(" ")) {
                if (composing.toString().startsWith(" ")) composing.deleteCharAt(0);
                update = composing.length() > 0;
            }
        } else if (!ldBuffer.isEmpty()) {
            ldBuffer = "";
            search.addLDPhrase(selected, true);
        } else {
            search.addLDPhrase(null, true);
        }
        if (update) {
            query();
        } else {
            Mapping committed = new Mapping(selected);
            composing.setLength(0);
            shown.clear();
            search.learnRelatedPhraseAndUpdateScore(committed);
        }
        return "pick\t" + consumed + "\t" + view();
    }

    private static int length(Mapping m, String input) throws Exception {
        Method method = SearchServer.class.getDeclaredMethod("getRealCodeLength", Mapping.class, String.class);
        method.setAccessible(true);
        return (int) method.invoke(search, m, input);
    }

    // id, code, word, record type
    private static Mapping unit(String[] a, int i) {
        Mapping m = new Mapping();
        m.setId(a[i].isEmpty() ? null : a[i]);
        m.setCode(a[i + 1]);
        m.setWord(a[i + 2]);
        m.setScore(Integer.parseInt(a[i + 4]));
        switch (a[i + 3]) {
            case "exact": m.setExactMatchToCodeRecord(); break;
            case "partial": m.setPartialMatchToCodeRecord(); break;
            case "related": m.setRelatedPhraseRecord(); break;
            case "runtime": m.setRuntimeBuiltPhraseRecord(); break;
            case "composing": m.setComposingCodeRecord(); break;
            case "english": m.setEnglishSuggestionRecord(); break;
            case "punctuation": m.setChinesePunctuationSymbolRecord(); break;
            default: throw new IllegalArgumentException(a[i + 3]);
        }
        return m;
    }

    // Set one runtime phrase history: code, word, code, word, ...
    @SuppressWarnings("unchecked")
    private static void seed(String[] a) throws Exception {
        List<android.util.Pair<Mapping, String>> list = new java.util.LinkedList<>();
        for (int i = 1; i < a.length; i += 2) {
            Mapping m = new Mapping();
            m.setCode(a[i]);
            m.setWord(a[i + 1]);
            list.add(new android.util.Pair<>(m, a[i]));
        }
        List<Object> all = (List<Object>) get(SearchServer.class, null, "suggestionLoL");
        all.clear();
        all.add(list);
    }

    private static String view() {
        StringBuilder text = new StringBuilder("view\t" + composing);
        for (Mapping m : shown) text.append('\t').append(m.getWord()).append('\t').append(m.getCode()).append('\t').append(kind(m));
        return text.toString();
    }

    private static String kind(Mapping m) {
        String[] names = {"none", "composing", "exact", "partial", "related", "english", "runtime", "punctuation", "more"};
        int type = m.getRecordType();
        return type < names.length ? names[type] : "other";
    }

    private static void join() throws InterruptedException {
        for (boolean again = true; again; ) {
            again = false;
            for (Thread t : Thread.getAllStackTraces().keySet()) {
                if (t == Thread.currentThread() || t.isDaemon() || baseline == null || baseline.contains(t)) continue;
                again = true;
                t.join();
            }
        }
    }

    /** Supplies the few Context methods that the search classes call. */
    private static final class HostContext extends android.content.ContextWrapper {
        private HostContext() { super(null); }
        @Override public Context getApplicationContext() { return this; }
        @Override public java.io.File getCacheDir() { return new java.io.File("."); }
        @Override public android.content.SharedPreferences getSharedPreferences(String name, int mode) {
            return PreferenceManager.getDefaultSharedPreferences(this);
        }
    }

    private static Field field(Class<?> type, String name) throws Exception {
        Field f = type.getDeclaredField(name);
        f.setAccessible(true);
        return f;
    }
    private static Object get(Class<?> type, Object self, String name) throws Exception { return field(type, name).get(self); }
    private static void set(Class<?> type, Object self, String name, Object value) throws Exception { field(type, name).set(self, value); }
}
