package io.netbird.client;

import android.app.Instrumentation;
import android.os.SystemClock;
import android.view.accessibility.AccessibilityNodeInfo;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.rule.ActivityTestRule;
import io.netbird.gomobile.android.URLOpener;
import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

/** Drive the actual service callbacks and NSH view without signing in to an identity provider. */
@RunWith(AndroidJUnit4.class)
public final class ConnectionTest {
    @Rule public final ActivityTestRule<PixiuActivity> screen = new ActivityTestRule<>(PixiuActivity.class);
    private final Instrumentation runner = InstrumentationRegistry.getInstrumentation();
    private PixiuVpn.Session vpn;

    private Object field(String name) throws Exception {
        var f = PixiuActivity.class.getDeclaredField(name);
        f.setAccessible(true);
        return f.get(screen.getActivity());
    }

    private AccessibilityNodeInfo waitFor(String label, long timeout) {
        long end = SystemClock.uptimeMillis() + timeout;
        do {
            var root = runner.getUiAutomation().getRootInActiveWindow();
            if (root != null) {
                for (var node : root.findAccessibilityNodeInfosByText(label)) {
                    if (label.contentEquals(String.valueOf(node.getText())) ||
                        label.contentEquals(String.valueOf(node.getContentDescription()))) return node;
                }
            }
            SystemClock.sleep(40);
        } while (SystemClock.uptimeMillis() < end);
        throw new AssertionError("Dashboard did not show " + label + " within " + timeout + "ms");
    }

    @Before public void bind() throws Exception {
        waitFor("连接网络", 15000);
        for (int i = 0; i < 100 && vpn == null; ++i) {
            vpn = (PixiuVpn.Session)field("vpn");
            SystemClock.sleep(40);
        }
        assertNotNull(vpn);
        vpn.onStarted();
    }

    @Test public void lateLoginCannotUndoConnectedOrStopped() throws Exception {
        URLOpener login = (URLOpener)field("login");
        vpn.onConnected();
        login.onLoginSuccess();
        runner.waitForIdleSync();
        assertEquals("已连接", vpn.state);
        vpn.onStopped();
        login.onLoginSuccess();
        runner.waitForIdleSync();
        assertEquals("未连接", vpn.state);
    }

    @Test public void dashboardFollowsCallbacksWithoutWaitingForAPoll() {
        vpn.onConnected();
        waitFor("已连接", 2000);
        vpn.onDisconnecting();
        waitFor("正在断开", 2000);
        vpn.onStopped();
        waitFor("连接网络", 2000);
        waitFor("已断开", 2000);
    }
}
