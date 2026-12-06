package io.netbird.client.update;

import java.io.IOException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * JSON reader for the GitHub payloads this package fetches.
 * Numbers are kept as their literal text; callers only need strings and booleans.
 */
final class JsonMini {
    private static final int MAX_CHARS = 2_000_000;
    private static final int MAX_DEPTH = 32;

    private final String s;
    private int i;

    private JsonMini(String text) {
        this.s = text;
    }

    static Object parse(String text) throws IOException {
        if (text == null || text.isEmpty()) {
            throw new IOException("empty json");
        }
        if (text.length() > MAX_CHARS) {
            throw new IOException("json too large");
        }
        JsonMini parser = new JsonMini(text);
        Object value = parser.value(0);
        parser.skip();
        if (parser.i != parser.s.length()) {
            throw new IOException("trailing json");
        }
        return value;
    }

    private Object value(int depth) throws IOException {
        if (depth > MAX_DEPTH) {
            throw new IOException("json too deep");
        }
        skip();
        if (i >= s.length()) {
            throw new IOException("truncated json");
        }
        char c = s.charAt(i);
        if (c == '{') {
            return object(depth);
        }
        if (c == '[') {
            return array(depth);
        }
        if (c == '"') {
            return string();
        }
        if (c == 't') {
            return literal("true", Boolean.TRUE);
        }
        if (c == 'f') {
            return literal("false", Boolean.FALSE);
        }
        if (c == 'n') {
            return literal("null", null);
        }
        if (c == '-' || (c >= '0' && c <= '9')) {
            return number();
        }
        throw new IOException("unexpected json");
    }

    private Map<String, Object> object(int depth) throws IOException {
        expect('{');
        Map<String, Object> map = new LinkedHashMap<String, Object>();
        skip();
        if (peek('}')) {
            i++;
            return map;
        }
        while (true) {
            skip();
            if (i >= s.length() || s.charAt(i) != '"') {
                throw new IOException("json key");
            }
            String key = string();
            skip();
            expect(':');
            map.put(key, value(depth + 1));
            skip();
            if (peek('}')) {
                i++;
                return map;
            }
            expect(',');
        }
    }

    private List<Object> array(int depth) throws IOException {
        expect('[');
        List<Object> list = new ArrayList<Object>();
        skip();
        if (peek(']')) {
            i++;
            return list;
        }
        while (true) {
            list.add(value(depth + 1));
            skip();
            if (peek(']')) {
                i++;
                return list;
            }
            expect(',');
        }
    }

    private String string() throws IOException {
        expect('"');
        StringBuilder out = new StringBuilder();
        while (i < s.length()) {
            char c = s.charAt(i);
            i++;
            if (c == '"') {
                return out.toString();
            }
            if (c == '\\') {
                out.append(escape());
                continue;
            }
            if (c < 0x20) {
                throw new IOException("raw control in json string");
            }
            out.append(c);
        }
        throw new IOException("unterminated string");
    }

    private char escape() throws IOException {
        if (i >= s.length()) {
            throw new IOException("bad escape");
        }
        char e = s.charAt(i);
        i++;
        if (e == '"' || e == '\\' || e == '/') {
            return e;
        }
        if (e == 'b') {
            return '\b';
        }
        if (e == 'f') {
            return '\f';
        }
        if (e == 'n') {
            return '\n';
        }
        if (e == 'r') {
            return '\r';
        }
        if (e == 't') {
            return '\t';
        }
        if (e == 'u') {
            if (i + 4 > s.length()) {
                throw new IOException("bad unicode");
            }
            int cp = 0;
            for (int k = 0; k < 4; k++) {
                int hex = Character.digit(s.charAt(i + k), 16);
                if (hex < 0) {
                    throw new IOException("bad unicode");
                }
                cp = (cp << 4) + hex;
            }
            i += 4;
            return (char) cp;
        }
        throw new IOException("bad escape");
    }

    private String number() throws IOException {
        int start = i;
        if (peek('-')) {
            i++;
        }
        if (i >= s.length() || !digit(s.charAt(i))) {
            throw new IOException("bad number");
        }
        if (s.charAt(i) == '0') {
            i++;
        } else {
            while (i < s.length() && digit(s.charAt(i))) {
                i++;
            }
        }
        if (i < s.length() && s.charAt(i) == '.') {
            i++;
            if (i >= s.length() || !digit(s.charAt(i))) {
                throw new IOException("bad number");
            }
            while (i < s.length() && digit(s.charAt(i))) {
                i++;
            }
        }
        if (i < s.length() && (s.charAt(i) == 'e' || s.charAt(i) == 'E')) {
            i++;
            if (i < s.length() && (s.charAt(i) == '+' || s.charAt(i) == '-')) {
                i++;
            }
            if (i >= s.length() || !digit(s.charAt(i))) {
                throw new IOException("bad number");
            }
            while (i < s.length() && digit(s.charAt(i))) {
                i++;
            }
        }
        return s.substring(start, i);
    }

    private Object literal(String word, Object value) throws IOException {
        if (!s.startsWith(word, i)) {
            throw new IOException("bad literal");
        }
        i += word.length();
        return value;
    }

    private void skip() {
        while (i < s.length()) {
            char c = s.charAt(i);
            if (c == ' ' || c == '\n' || c == '\r' || c == '\t') {
                i++;
                continue;
            }
            return;
        }
    }

    private boolean peek(char c) {
        return i < s.length() && s.charAt(i) == c;
    }

    private void expect(char c) throws IOException {
        if (!peek(c)) {
            throw new IOException("expected " + c);
        }
        i++;
    }

    private static boolean digit(char c) {
        return c >= '0' && c <= '9';
    }
}
