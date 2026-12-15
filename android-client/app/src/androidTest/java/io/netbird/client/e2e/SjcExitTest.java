package io.netbird.client.e2e;

import io.netbird.client.MainActivity;
import io.netbird.client.ui.PreferenceUI;

import android.util.Log;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;

import org.json.JSONObject;
import org.junit.Assume;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

/**
 * Logs in as the one stable pixiu-ci peer, applies a Mihomo rule profile, and
 * checks that a probe token is absent before the node is selected and present
 * after. The profile and credentials are read from files and are not logged.
 */
@RunWith(AndroidJUnit4.class)
public class SjcExitTest {

    private static final String TAG = "SjcExit";

    @Test
    public void selectedNodeCarriesProbe() throws Exception {
        Map<String, String> material = readMap(arg("material"));
        String profile = readText(arg("profile"));
        Assume.assumeTrue(material.containsKey("url") && material.containsKey("key") && !profile.isEmpty());

        writeProfile(material.get("url"), material.get("key"));
        PreferenceUI.setFirstLaunchDone(InstrumentationRegistry.getInstrumentation().getTargetContext());

        MainActivity activity = E2eAppRule.activity();
        VpnTestHarness harness = new VpnTestHarness(activity);
        harness.grantVpnConsent();

        String token = UUID.randomUUID().toString().replace("-", "");
        String before = probe(token);
        assertFalse(before.contains(token));
        note("probe-before=absent");

        assertTrue("vpn did not connect", harness.connectAndAwait(90));
        note("vpn=pixiu-ci");

        applyWhenBound(activity, profile);
        activity.pixiuSelectNode("sjc");
        note("node=sjc");

        String after = probeFor(token, 90);
        assertTrue(after.contains(token));
        note("probe-after=present token=" + token);
    }

    private static void note(String line) {
        Log.i(TAG, line);
        System.out.println(line);
        System.out.flush();
    }

    private static void applyWhenBound(MainActivity activity, String profile) throws Exception {
        long deadline = System.currentTimeMillis() + 30_000;
        Exception last = null;
        while (System.currentTimeMillis() < deadline) {
            try {
                activity.pixiuApplyProfile(profile);
                return;
            } catch (Exception e) {
                last = e;
                Thread.sleep(500);
            }
        }
        if (last != null) {
            fail("profile was not applied");
        }
    }

    private static void writeProfile(String url, String key) throws Exception {
        JSONObject doc = new JSONObject();
        doc.put("Name", "pixiu-ci");
        doc.put("PrivateKey", key);
        doc.put("ManagementURL", url);
        doc.put("WgIface", "wt0");
        File dir = InstrumentationRegistry.getInstrumentation().getTargetContext().getFilesDir();
        File out = new File(dir, "netbird.cfg");
        try (FileOutputStream stream = new FileOutputStream(out)) {
            stream.write(doc.toString().getBytes(StandardCharsets.UTF_8));
        }
    }

    private static String probeFor(String token, int seconds) throws InterruptedException {
        long deadline = System.currentTimeMillis() + seconds * 1000L;
        String body = "";
        while (System.currentTimeMillis() < deadline) {
            body = probe(token);
            if (body.contains(token)) {
                return body;
            }
            Thread.sleep(2000);
        }
        return body;
    }

    private static String probe(String token) {
        HttpURLConnection conn = null;
        try {
            URL url = new URL("http://probe.pixiu.test/anything/" + token);
            conn = (HttpURLConnection) url.openConnection();
            conn.setConnectTimeout(8000);
            conn.setReadTimeout(8000);
            conn.setInstanceFollowRedirects(false);
            ByteArrayOutputStream buf = new ByteArrayOutputStream();
            try (java.io.InputStream in = conn.getResponseCode() >= 400 && conn.getErrorStream() != null
                    ? conn.getErrorStream() : conn.getInputStream()) {
                byte[] tmp = new byte[1024];
                int n;
                while ((n = in.read(tmp)) >= 0) {
                    buf.write(tmp, 0, n);
                }
            }
            return buf.toString(StandardCharsets.UTF_8.name());
        } catch (Exception ignored) {
            return "";
        } finally {
            if (conn != null) {
                conn.disconnect();
            }
        }
    }

    private static String arg(String name) {
        String value = InstrumentationRegistry.getArguments().getString(name);
        return value == null ? "" : value;
    }

    private static String readText(String path) throws Exception {
        if (path.isEmpty()) {
            return "";
        }
        try (FileInputStream in = new FileInputStream(path)) {
            ByteArrayOutputStream buf = new ByteArrayOutputStream();
            byte[] tmp = new byte[4096];
            int n;
            while ((n = in.read(tmp)) >= 0) {
                buf.write(tmp, 0, n);
            }
            return buf.toString(StandardCharsets.UTF_8.name());
        }
    }

    private static Map<String, String> readMap(String path) throws Exception {
        Map<String, String> out = new HashMap<>();
        String text = readText(path);
        for (String line : text.split("\n")) {
            int cut = line.indexOf('=');
            if (cut <= 0) {
                continue;
            }
            out.put(line.substring(0, cut), line.substring(cut + 1).trim());
        }
        return out;
    }
}
