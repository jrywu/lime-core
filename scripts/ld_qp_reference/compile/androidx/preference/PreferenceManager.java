package androidx.preference;

import android.content.Context;
import android.content.SharedPreferences;
import java.lang.reflect.Proxy;
import java.util.HashMap;
import java.util.Map;

/** Test stand-in. The case supplies the values. */
public final class PreferenceManager {
    public static final Map<String, Object> values = new HashMap<>();
    public static SharedPreferences getDefaultSharedPreferences(Context context) {
        return (SharedPreferences) proxy(SharedPreferences.class);
    }
    private static Object proxy(Class<?> type) {
        return Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[]{type}, (self, method, a) -> {
            String name = method.getName();
            if (name.equals("edit")) return proxy(SharedPreferences.Editor.class);
            if (name.equals("contains")) return values.containsKey(a[0]);
            if (name.startsWith("get")) return values.getOrDefault(a[0], a[1]);
            if (name.startsWith("put")) { values.put((String) a[0], a[1]); return self; }
            return method.getReturnType() == boolean.class ? (Object) true : null;
        });
    }
}
