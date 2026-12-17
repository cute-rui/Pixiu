package io.netbird.client;

import android.os.Bundle;
import android.content.Intent;
import android.view.ViewGroup;
import com.longbridge.nsh.NshHostReply;
import com.longbridge.nsh.NshView;
import io.netbird.client.tool.Preferences;
import io.netbird.client.tool.MDMBridge;
import io.netbird.gomobile.android.Android;
import io.netbird.client.ui.home.Status;
import org.json.JSONArray;
import org.json.JSONObject;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.io.ByteArrayOutputStream;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Own the surface. MainActivity still owns consent, auth, VPN binding and policy. */
public final class PixiuActivity extends MainActivity {
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private NshView surface;
    private volatile String ip = "", fqdn = "", state = "等待服务";
    private final StateListenerAdapter listener = new StateListenerAdapter() {
        public void onAddressChanged(String name, String address) { fqdn = name; ip = address; }
        public void onConnected() { state = "已连接"; }
        public void onConnecting() { state = "连接中"; }
        public void onDisconnected() { state = "未连接"; ip = ""; fqdn = ""; }
        public void onDisconnecting() { state = "断开中"; }
        public void onLoginRequired() { state = "需要登录"; }
        public void onNoNetwork() { state = "网络不可用"; }
    };

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        registerServiceStateListener(listener);
        // Hide the covered activity from TalkBack, not from its VPN lifecycle.
        ViewGroup content = findViewById(android.R.id.content);
        content.getChildAt(0).setImportantForAccessibility(android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        surface = new NshView(this);
        surface.handle("pixiu", this::handle);
        addContentView(surface,new ViewGroup.LayoutParams(-1,-1));
        surface.runRustApp("nsh");
    }

    @Override protected void onDestroy() {
        unregisterServiceStateListener(listener);
        worker.shutdownNow();
        if (surface != null) surface.destroy();
        super.onDestroy();
    }

    private void handle(Object data, NshHostReply reply) {
        Map<?,?> args = (Map<?,?>) data;
        String op = (String) args.get("op"), arg = (String) args.get("arg");
        if ("native".equals(op)) {
            startActivity(new Intent(this,MainActivity.class));
            reply.resolve(null);
            return;
        }
        if ("up".equals(op) || "down".equals(op)) {
            switchConnection("up".equals(op));
        }
        worker.execute(() -> {
            try {
                reply.resolve(request(op,arg));
            } catch (Exception e) {
                // VPN and HTTP exceptions may contain credentials or the subscription URL.
                reply.reject("操作失败，请检查 VPN、订阅或配置 (" + e.getClass().getSimpleName() + ")");
            }
        });
    }

    private Object request(String op,String arg) throws Exception {
        JSONObject result = new JSONObject();
        Preferences prefs = new Preferences(this);
        var store = getSharedPreferences("pixiu.native",MODE_PRIVATE);
        if (MDMBridge.restrictions(this).features.disableNetworks &&
                (op.endsWith("route") || op.equals("routes") || op.equals("apply") || op.equals("select")))
            throw new SecurityException();
        switch (op) {
            case "fetch": return fetch(arg);
            case "apply":
                pixiuApplyProfile(arg);
                if (!store.edit().putString("profile",arg).commit()) throw new java.io.IOException();
                return result.put("message","已应用配置").put("selected",prefs.getPixiuNode());
            case "select":
                String yaml = store.getString("profile","");
                if (!yaml.isEmpty()) pixiuApplyProfile(yaml);
                pixiuSelectNode(arg);
                return result.put("profile",yaml).put("selected",arg).put("message","已选用出口");
            case "clear":
                pixiuClearNode();
                return result.put("selected","").put("message","已停用出口");
            case "logs": return result.put("output",pixiuLogs());
            case "details": return result.put("output",pixiuSupportLog());
            case "connections": case "close": case "settings":
                return Android.pixiuControl(op,arg);
            case "select-route":
            case "deselect-route":
                if (arg.trim().isEmpty()) throw new IllegalArgumentException();
                if (op.equals("select-route")) selectRoute(arg); else deselectRoute(arg);
                // fall through to refresh
            case "routes":
                var routes = getNetworks();
                StringBuilder out = new StringBuilder();
                if (routes != null) for(int i=0;i<routes.size();i++) {
                    var r=routes.get(i);
                    out.append(r.getIsSelected()?"✓  ":"·  ").append(r.getName()).append("    ")
                        .append(r.getNetwork()).append("    ").append(r.getStatus()).append('\n');
                }
                return result.put("output",out.toString());
            case "wifi":
                prefs.setWifiBlacklist(arg);
                return result.put("message","黑名单已保存");
            case "load": result.put("profile",store.getString("profile","")).put("wifi",prefs.getWifiBlacklist()).put("url",prefs.getPixiuSubscription());
            case "status": case "up": case "down":
                JSONArray peers=new JSONArray();
                var info=getPeersList();
                if (info!=null) for(int i=0;i<info.size();i++){
                    var p=info.get(i);
                    if (p!=null) peers.put(new JSONObject().put("fqdn",p.getFQDN()).put("netbirdIp",p.getIP())
                        .put("status",Status.fromLong(p.getConnStatus()).toString())
                        .put("connectionType",p.getRelayed()?"Relay":"P2P").put("latency",p.getLatency())
                        .put("transferReceived",p.getBytesRx()).put("transferSent",p.getBytesTx())
                        .put("netbirdIpv6",p.getIPv6()).put("lastWireguardHandshake",p.getLastWireguardHandshake()));
                }
                String selected=prefs.getPixiuNode();
                return result.put("selected",selected).put("status",new JSONObject()
                    .put("fqdn",fqdn).put("netbirdIp",ip).put("daemonStatus",state)
                    .put("engine",selected.isEmpty()?"未指定":selected).put("peers",new JSONObject().put("details",peers)));
            default: throw new IllegalArgumentException();
        }
    }

    private static String fetch(String address) throws Exception {
        URL url=new URL(address);
        if (!url.getProtocol().equals("https") && !url.getProtocol().equals("http")) throw new IllegalArgumentException();
        HttpURLConnection conn=(HttpURLConnection)url.openConnection();
        conn.setConnectTimeout(10000);
        conn.setReadTimeout(15000);
        try (var in=conn.getInputStream(); var out=new ByteArrayOutputStream()) {
            byte[] buf=new byte[16384];
            for (int n;(n=in.read(buf))!=-1;) {
                if (out.size()+n>8*1024*1024) throw new java.io.IOException();
                out.write(buf,0,n);
            }
            return new String(out.toByteArray(),StandardCharsets.UTF_8);
        } finally {conn.disconnect();}
    }
}
