package io.netbird.client;

import android.app.Instrumentation;
import android.content.Intent;
import android.os.SystemClock;
import android.view.accessibility.AccessibilityNodeInfo;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.rule.ActivityTestRule;
import io.netbird.gomobile.android.Android;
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

    // NSH draws text itself. Android's findAccessibilityNodeInfosByText
    // searches TextViews and misses labels exposed only in the node tree.
    private static boolean contains(AccessibilityNodeInfo node, String label, java.util.Set<String> seen) {
        if (node == null) return false;
        for (String value : new String[]{String.valueOf(node.getText()), String.valueOf(node.getContentDescription())}) {
            if (label.equals(value)) return true;
            switch (value) {
                case "连接网络": case "断开连接": case "已连接": case "未连接": case "正在连接":
                case "正在重连": case "网络不可用": case "正在断开": case "已断开":
                case "等待登录": case "登录成功": seen.add(value);
            }
        }
        for (int i = 0; i < node.getChildCount(); i++) {
            var child = node.getChild(i);
            if (child == null) continue;
            try { if (contains(child, label, seen)) return true; }
            finally { child.recycle(); }
        }
        return false;
    }

    private void waitFor(String label, long timeout) {
        var seen = new java.util.HashSet<String>();
        long end = SystemClock.uptimeMillis() + timeout;
        do {
            var root = runner.getUiAutomation().getRootInActiveWindow();
            if (root != null) {
                try { if (contains(root, label, seen)) return; }
                finally { root.recycle(); }
            }
            SystemClock.sleep(40);
        } while (SystemClock.uptimeMillis() < end);
        throw new AssertionError("Dashboard did not show " + label + " within " + timeout +
            "ms, labels=" + seen + ", service=" + (vpn == null ? "unbound" : vpn.state)
            + ", foreground=" + screen.getActivity().hasWindowFocus());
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

    @Test public void networkLossAfterConnectKeepsExitAndAllowsCancellation() {
        vpn.onStateChanged(Android.ClientStateNoNetwork);
        waitFor("网络不可用", 2000);
        vpn.onConnecting();
        waitFor("正在连接", 2000);
        vpn.onConnected();
        waitFor("已连接", 2000);
        vpn.active = "saved-exit";
        vpn.onStateChanged(Android.ClientStateNoNetwork);
        waitFor("网络不可用", 2000);
        vpn.onConnecting();
        waitFor("正在重连", 2000);
        assertEquals("saved-exit", vpn.active);
        vpn.onConnected();
        waitFor("已连接", 2000);
        assertEquals("saved-exit", vpn.active);
        vpn.onConnecting();
        waitFor("正在重连", 2000);
        var device = androidx.test.uiautomator.UiDevice.getInstance(runner);
        var cancel = device.findObject(androidx.test.uiautomator.By.desc("断开连接"));
        assertNotNull(cancel);
        cancel.click();
        waitFor("已断开", 2000);
        vpn.onConnecting();
        vpn.onConnected();
        runner.waitForIdleSync();
        assertEquals("未连接", vpn.state);
        assertEquals("", vpn.active);
    }

    @Test public void serviceCanRequestTheSdkNetworkSweep() {
        // Fail CI if a new SDK moves the service's network hook.
        assertNotNull(vpn.networkChange);
    }

    @Test public void recoveryIsBoundedAndCountsTimeAsleep() {
        runner.runOnMainSync(() -> {
            int[] requests = {0};
            var retry = new Reconnect(() -> requests[0]++);
            assertFalse(retry.connecting(0));
            retry.check(60000);
            assertEquals(0, requests[0]);
            retry.connected();
            assertTrue(retry.connecting(70000));
            retry.check(71000);
            assertEquals(0, requests[0]);
            // A repeat callback cannot postpone recovery. Waking the screen
            // after doze must not require another 30s of awake time.
            assertTrue(retry.connecting(99000));
            retry.check(100000);
            assertEquals(1, requests[0]);
            retry.connecting(101000);
            retry.check(300000);
            assertEquals(1, requests[0]);
            retry.connected();
            retry.connecting(310000);
            retry.noNetwork();
            retry.check(370000);
            assertEquals(1, requests[0]);
            assertTrue(retry.connecting(380000));
            retry.connected();
            retry.check(420000);
            assertEquals(1, requests[0]);
            retry.connecting(430000);
            retry.reset();
            retry.check(530000);
            assertEquals(1, requests[0]);
            assertFalse(retry.connecting(540000));
        });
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

    @Test public void canCancelFromTheDashboardDuringStartup() {
        waitFor("正在连接", 2000);
        var device = androidx.test.uiautomator.UiDevice.getInstance(runner);
        var cancel = device.findObject(androidx.test.uiautomator.By.desc("断开连接"));
        assertNotNull(cancel);
        cancel.click();
        waitFor("已断开", 2000);
        waitFor("连接网络", 2000);
    }
}
