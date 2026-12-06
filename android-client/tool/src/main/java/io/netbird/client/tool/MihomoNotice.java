package io.netbird.client.tool;

/**
 * Reload notices from the Mihomo bridge. A {@code gone:} or {@code unusable:}
 * prefix means the exit was stopped and the selected node must be cleared.
 */
public final class MihomoNotice {

    public static final String GONE = "gone:";
    public static final String UNUSABLE = "unusable:";

    private MihomoNotice() {
    }

    public static boolean stopsExit(String notice) {
        return notice != null && (notice.startsWith(GONE) || notice.startsWith(UNUSABLE));
    }

    public static boolean unusable(String notice) {
        return notice != null && notice.startsWith(UNUSABLE);
    }

    public static String node(String notice) {
        String rest = rest(notice);
        int cut = rest.indexOf('\n');
        if (cut >= 0) {
            rest = rest.substring(0, cut);
        }
        return rest;
    }

    public static String detail(String notice) {
        String rest = rest(notice);
        int cut = rest.indexOf('\n');
        if (cut < 0 || cut + 1 >= rest.length()) {
            return "";
        }
        return rest.substring(cut + 1);
    }

    private static String rest(String notice) {
        if (notice == null) {
            return "";
        }
        if (notice.startsWith(GONE)) {
            return notice.substring(GONE.length());
        }
        if (notice.startsWith(UNUSABLE)) {
            return notice.substring(UNUSABLE.length());
        }
        return "";
    }
}
