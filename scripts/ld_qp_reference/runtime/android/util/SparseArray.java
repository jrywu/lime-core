package android.util;

import java.util.TreeMap;

public class SparseArray<E> {
    private final TreeMap<Integer, E> map = new TreeMap<>();
    public SparseArray() {}
    public E get(int key) { return map.get(key); }
    public void put(int key, E value) { map.put(key, value); }
    public int size() { return map.size(); }
}
