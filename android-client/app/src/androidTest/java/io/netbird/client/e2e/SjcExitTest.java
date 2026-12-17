package io.netbird.client.e2e;

import io.netbird.client.MainActivity;
import io.netbird.client.ui.PreferenceUI;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.util.Log;

import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;

import org.json.JSONObject;
import org.junit.Assume;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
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
 * after. The profile and credentials are read from the test assets and are not logged.
 */
@RunWith(AndroidJUnit4.class)
public class SjcExitTest {

    private static final String TAG = "SjcExit";
    private static String lastProbeKind = "none";

    @Test
    public void selectedNodeCarriesProbe() throws Exception {
        Map<String, String> material = parseMap(asset("pixiu-material"));
        String profile = asset("pixiu-profile.yaml");
        Assume.assumeTrue(material.containsKey("url") && material.containsKey("key") && !profile.isEmpty());

        writeProfile(material.get("url"), material.get("key"));
        PreferenceUI.setFirstLaunchDone(InstrumentationRegistry.getInstrumentation().getTargetContext());

        MainActivity activity = E2eAppRule.activity();
        VpnTestHarness harness = new VpnTestHarness(activity);
        harness.grantVpnConsent();

        String token = UUID.randomUUID().toString().replace("-", "");
        String before = probe(harness, token);
        assertFalse(before.contains(token));
        note("probe-before=absent");

        assertTrue("vpn did not connect", harness.connectAndAwait(90));
        note("vpn=pixiu-ci");

        applyWhenBound(activity, profile);
        // Connected is painted before the engine can publish tunnel routes.
        // Selecting once in that window leaves the probe on the local network.
        selectWhenReady(activity);
        note("node=sjc");
        note(shellResolve(harness));
        note(mihomoHook(activity));
        note(networkNote(activity));

        String after = probeFor(harness, token, 90);
        if (!after.contains(token)) {
            note("probe-after=absent " + lastProbeKind + " " + shellResolve(harness) + " " + exitDial(activity));
            note(shellText(after));
            note(shellBytes(after));
        }
        assertTrue(after.contains(token));
        note("probe-after=present token=" + token);
    }

    private static String networkNote(Context context) {
        ConnectivityManager cm = (ConnectivityManager) context.getSystemService(Context.CONNECTIVITY_SERVICE);
        String active = dnsKind(cm, cm.getActiveNetwork());
        String vpn = "none";
        for (Network network : cm.getAllNetworks()) {
            NetworkCapabilities caps = cm.getNetworkCapabilities(network);
            if (caps != null && caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
                vpn = dnsKind(cm, network);
            }
        }
        return "active-dns=" + active + " vpn-dns=" + vpn;
    }

    private static String dnsKind(ConnectivityManager cm, Network network) {
        if (network == null) {
            return "missing";
        }
        LinkProperties props = cm.getLinkProperties(network);
        if (props == null || props.getDnsServers().isEmpty()) {
            return "empty";
        }
        for (java.net.InetAddress address : props.getDnsServers()) {
            if ("172.19.0.2".equals(address.getHostAddress())) {
                return "mihomo";
            }
        }
        return "other";
    }

    private static String mihomoHook(MainActivity activity) {
        String logs = "";
        try {
            logs = activity.pixiuLogs();
        } catch (Exception ignored) {
            return "mihomo-hook=unread";
        }
        if (logs == null) {
            logs = "";
        }
        String hook = "none";
        if (logs.contains("protected")) {
            hook = "protected";
        } else if (logs.contains("left unbound")) {
            hook = "unbound";
        }
        String divert = "unseen";
        if (logs.contains("divert skipped")) {
            divert = "skipped";
        } else if (logs.contains("pixiu divert")) {
            divert = "yes";
        }
        String dns = "no";
        if (logs.contains("pixiu divert 172.19.0.2")) {
            dns = "yes";
        }
        return "mihomo-hook=" + hook + " divert=" + divert + " dns-divert=" + dns;
    }

    private static String shellResolve(VpnTestHarness harness) {
        String out = harness.shell("ping -c 1 -W 3 probe.pixiu.test");
        if (out.contains("unknown host") || out.contains("Unknown host")) {
            return "shell-resolve=no";
        }
        if (out.contains("PING")) {
            return "shell-resolve=yes";
        }
        return "shell-resolve=other";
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

    private static void selectWhenReady(MainActivity activity) throws Exception {
        long deadline = System.currentTimeMillis() + 20_000;
        Exception last = null;
        while (System.currentTimeMillis() < deadline) {
            try {
                activity.pixiuSelectNode("sjc");
                last = null;
            } catch (Exception e) {
                last = e;
            }
            Thread.sleep(1000);
        }
        if (last != null) {
            fail("node was not selected");
        }
    }

    private static void writeProfile(String url, String key) throws Exception {
        // net/url.URL is stored as its struct, not as a string. A string value
        // makes the client reject the whole file and never connect.
        URI uri = URI.create(url);
        String host = uri.getHost() == null ? "" : uri.getHost();
        int port = uri.getPort();
        if (port < 0) {
            port = "https".equalsIgnoreCase(uri.getScheme()) ? 443 : 80;
        }
        host = host + ":" + port;
        JSONObject management = new JSONObject();
        management.put("Scheme", uri.getScheme() == null ? "" : uri.getScheme());
        management.put("Host", host);
        management.put("Path", uri.getRawPath() == null ? "" : uri.getRawPath());
        management.put("RawQuery", uri.getRawQuery() == null ? "" : uri.getRawQuery());
        management.put("Fragment", uri.getRawFragment() == null ? "" : uri.getRawFragment());
        management.put("ForceQuery", false);
        management.put("OmitHost", false);

        JSONObject doc = new JSONObject();
        doc.put("Name", "pixiu-ci");
        doc.put("PrivateKey", key);
        doc.put("ManagementURL", management);
        doc.put("WgIface", "wt0");
        File dir = InstrumentationRegistry.getInstrumentation().getTargetContext().getFilesDir();
        File out = new File(dir, "netbird.cfg");
        try (FileOutputStream stream = new FileOutputStream(out)) {
            stream.write(doc.toString().getBytes(StandardCharsets.UTF_8));
        }
    }

    private static String probeFor(VpnTestHarness harness, String token, int seconds) throws InterruptedException {
        long deadline = System.currentTimeMillis() + seconds * 1000L;
        String body = "";
        while (System.currentTimeMillis() < deadline) {
            body = probe(harness, token);
            if (body.contains(token)) {
                return body;
            }
            Thread.sleep(2000);
        }
        return body;
    }

    // The VPN owner is left out of its own tunnel, so a request from this
    // process never shows that the exit carried it. The shell is another uid
    // and is routed through the tun.
    private static String probe(VpnTestHarness harness, String token) {
        // executeShellCommand splits on whitespace and does not start a shell.
        // nc is present and wget is not. One sh -c argument holds the pipeline;
        // ${sp} is a single space so the source itself has no whitespace.
        // Only DNS uses the private alias. The HTTP virtual host is httpbin.org.
        // toybox nc half-closes TCP at stdin EOF. Keep the write side open
        // while the exit relays the response, then bound the remaining wait.
        String script = "sp=${IFS%\"${IFS#?}\"};"
                + "(printf${sp}'GET\\040/anything/" + token
                + "\\040HTTP/1.0\\r\\nHost:httpbin.org\\r\\nConnection:close\\r\\n\\r\\n'"
                + ";sleep${sp}5)"
                + "|toybox${sp}nc${sp}-w${sp}10${sp}-q${sp}10${sp}probe.pixiu.test${sp}80;"
                + "echo${sp}EXIT:$?";
        String out = harness.shell("sh -c " + script);
        if (out.trim().equals("EXIT:0")) {
            lastProbeKind = "shell-eof";
        } else if (out.contains("HTTP/")) {
            lastProbeKind = "shell-http";
        } else if (out.isEmpty()) {
            lastProbeKind = "shell-empty";
        } else if (out.contains("timed out") || out.contains("Timeout")) {
            lastProbeKind = "shell-timeout";
        } else if (out.contains("refused")) {
            lastProbeKind = "shell-refused";
        } else if (out.contains("bad address") || out.contains("unknown host") || out.contains("Unknown host")) {
            lastProbeKind = "shell-nx";
        } else if (out.contains("not found") || out.contains("applet")) {
            lastProbeKind = "shell-nc";
        } else {
            lastProbeKind = "shell-other";
        }
        return out;
    }

    // Classifies the shadowsocks dial without printing the log line, which
    // contains the peer address.
    private static String exitDial(MainActivity activity) {
        String logs = "";
        try {
            logs = activity.pixiuLogs();
        } catch (Exception ignored) {
            return "dial=unread";
        }
        if (logs == null) {
            logs = "";
        }
        boolean port = logs.contains(":8388");
        if (logs.contains(":8388 stay in tunnel")) {
            return "dial=stay " + flowNote(logs);
        }
        if (logs.contains(":8388 protected")) {
            return "dial=protected";
        }
        if (logs.contains("i/o timeout")) {
            return "dial=timeout";
        }
        if (logs.contains("connection refused")) {
            return "dial=refused";
        }
        if (port) {
            return "dial=seen";
        }
        String stack = logs.contains("packet stack up") ? "stack=up" : "stack=down";
        String inject = logs.contains("pixiu inject") ? "inject=fail" : "inject=ok";
        String tcp = logs.contains("pixiu divert tcp") ? "tcp-in=yes" : "tcp-in=no";
        return "dial=unseen " + stack + " " + inject + " " + tcp + " " + flowNote(logs);
    }

    private static String flowNote(String logs) {
        String flow = logs.contains("[TCP]") ? "flow=yes" : "flow=no";
        String http = "http=no";
        String via = "via=other";
        for (String line : logs.split("\n")) {
            if (line.contains("[TCP]") && line.contains(":80 ")) {
                http = "http=yes";
                if (line.endsWith(" using sjc") || line.endsWith(" using Proxy[sjc]")) {
                    via = "via=sjc";
                    break;
                }
            }
        }
        flow = flow + " " + http + " " + via;
        String err = "err=none";
        if (logs.contains("i/o timeout")) {
            err = "err=timeout";
        } else if (logs.contains("connection refused")) {
            err = "err=refused";
        } else if (logs.contains("connection reset")) {
            err = "err=reset";
        } else if (logs.contains("network is unreachable") || logs.contains("no route")) {
            err = "err=noroute";
        } else if (logs.contains("EOF")) {
            err = "err=eof";
        } else if (logs.contains("error:")) {
            err = "err=other";
        }
        return flow + " " + err;
    }

    // Letters only, so an address or a credential cannot ride along in the note.
    private static String shellText(String out) {
        String safe = out.replaceAll("[^A-Za-z ]", " ").replaceAll(" +", " ").trim();
        safe = safe.replace("password", "").replace("Password", "");
        if (safe.length() > 80) {
            safe = safe.substring(0, 80);
        }
        if (safe.isEmpty()) {
            return "shell-text=empty";
        }
        return "shell-text=" + safe;
    }

    private static String shellBytes(String out) {
        int n = Math.min(out.length(), 12);
        StringBuilder codes = new StringBuilder();
        for (int i = 0; i < n; i++) {
            if (i > 0) {
                codes.append('.');
            }
            codes.append((int) out.charAt(i));
        }
        return "shell-bytes=" + out.length() + ":" + codes;
    }

    private static String asset(String name) {
        try (InputStream in = InstrumentationRegistry.getInstrumentation().getContext().getAssets().open(name)) {
            ByteArrayOutputStream buf = new ByteArrayOutputStream();
            byte[] tmp = new byte[4096];
            int n;
            while ((n = in.read(tmp)) >= 0) {
                buf.write(tmp, 0, n);
            }
            return new String(buf.toByteArray(), StandardCharsets.UTF_8);
        } catch (IOException e) {
            return "";
        }
    }

    private static Map<String, String> parseMap(String text) {
        Map<String, String> out = new HashMap<>();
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
