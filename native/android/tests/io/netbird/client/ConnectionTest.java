package io.netbird.client;

import android.app.Instrumentation;
import android.content.Intent;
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
        runner.waitForIdleSync();
    }

    private URLOpener beginLogin() {
        var result = new URLOpener[1];
        runner.runOnMainSync(() -> result[0] = vpn.login(false));
        return result[0];
    }

    @Test public void lateLoginCannotUndoConnectedOrStopped() throws Exception {
        URLOpener login = beginLogin();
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

    @Test public void interactiveSuccessReturnsFromBrowser() throws Exception {
        // A system screen stands in for the browser. No real URL or account is used.
        var monitor = new Instrumentation.ActivityMonitor() {
            @Override public Instrumentation.ActivityResult onStartActivity(Intent i) {
                if (Intent.ACTION_VIEW.equals(i.getAction()) && i.getData() != null && "login.invalid".equals(i.getData().getHost())) {
                    i.setAction(android.provider.Settings.ACTION_SETTINGS);
                    i.setData(null);
                    i.setPackage("com.android.settings");
                }
                return null;
            }
        };
        runner.addMonitor(monitor);
        try {
            URLOpener login = beginLogin();
            login.open("https://login.invalid/", "");
            var device = androidx.test.uiautomator.UiDevice.getInstance(runner);
            assertTrue(device.wait(androidx.test.uiautomator.Until.hasObject(
                androidx.test.uiautomator.By.pkg("com.android.settings")), 6000));
            login.onLoginSuccess();
            waitFor("登录成功", 3000);
            waitFor("正在连接", 2000);
        } finally {
            runner.removeMonitor(monitor);
        }
    }

    @Test public void repeatedStopAndLateSuccessCannotResurrectACancelledSession() {
        var login = beginLogin();
        vpn.onConnected();
        waitFor("已连接", 2000);
        runner.runOnMainSync(() -> {
            vpn.stopEngine();
            vpn.stopEngine();
        });
        login.onLoginSuccess();
        vpn.onConnecting();
        vpn.onConnected();
        waitFor("已断开", 2000);
        assertEquals("未连接", vpn.state);
    }
}
