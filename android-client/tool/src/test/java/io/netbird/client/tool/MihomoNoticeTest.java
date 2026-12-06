package io.netbird.client.tool;

import org.junit.Test;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

public class MihomoNoticeTest {

    @Test
    public void goneNoticeStopsTheExitAndNamesTheNode() {
        String notice = MihomoNotice.GONE + "hk-1";
        assertTrue(MihomoNotice.stopsExit(notice));
        assertFalse(MihomoNotice.unusable(notice));
        assertEquals("hk-1", MihomoNotice.node(notice));
        assertEquals("", MihomoNotice.detail(notice));
    }

    @Test
    public void unusableNoticeKeepsTheDialError() {
        String notice = MihomoNotice.UNUSABLE + "hk-1\nrefusing hk-1: proxy server is not a NetBird address";
        assertTrue(MihomoNotice.stopsExit(notice));
        assertTrue(MihomoNotice.unusable(notice));
        assertEquals("hk-1", MihomoNotice.node(notice));
        assertEquals("refusing hk-1: proxy server is not a NetBird address", MihomoNotice.detail(notice));
    }

    @Test
    public void emptyNoticeLeavesTheExitAlone() {
        assertFalse(MihomoNotice.stopsExit(""));
        assertFalse(MihomoNotice.stopsExit(null));
        assertEquals("", MihomoNotice.node(null));
    }
}
