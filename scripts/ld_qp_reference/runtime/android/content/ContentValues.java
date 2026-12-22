package android.content;

import java.util.LinkedHashMap;

public final class ContentValues {
    public final LinkedHashMap<String, Object> map = new LinkedHashMap<>();
    public ContentValues() {}
    public void put(String key, String value) { map.put(key, value); }
    public void put(String key, Integer value) { map.put(key, value); }
    public void put(String key, Long value) { map.put(key, value); }
    public void put(String key, Boolean value) { map.put(key, value); }
}
