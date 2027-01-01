package io.netbird.client;

import android.content.Intent;
import android.os.IBinder;
import io.netbird.client.tool.MDMBridge;
import io.netbird.client.tool.Preferences;
import io.netbird.client.tool.ServiceStateListener;
import io.netbird.client.tool.VPNService;
import io.netbird.gomobile.android.Android;
import io.netbird.gomobile.android.ConnectionListener;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;

/** The tunnel, including always-on and tile starts, outlives the activity. */
public final class PixiuVpn extends VPNService {
    private final ScheduledExecutorService worker = Executors.newSingleThreadScheduledExecutor();
    private final Session session = new Session();

    @Override public void onCreate() {
        // The base service starts SRV sync in onCreate. It must not clear
        // a saved node just because another subscription lacks that name.
        if (getSharedPreferences("pixiu.native", MODE_PRIVATE).contains("profile")) {
            Android.pixiuUseSavedProfile();
        }
        super.onCreate();
        session.addServiceStateListener(session);
        session.setConnectionStateListener(session);
    }

    @Override public IBinder onBind(Intent intent) { return session; }

    @Override public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if(level>=TRIM_MEMORY_RUNNING_LOW) Android.pixiuTrimMemory();
    }

    @Override public void onDestroy() {
        session.removeConnectionStateListener();
        session.removeServiceStateListener(session);
        session.generation.incrementAndGet();
        worker.shutdownNow();
        super.onDestroy();
    }

    final class Session extends MyLocalBinder implements ConnectionListener, ServiceStateListener {
        volatile String ip = "", fqdn = "", state = "未连接";
        volatile String active = "", notice = "";
        private final AtomicLong generation = new AtomicLong();

        boolean protectDns(long fd) { return PixiuVpn.this.protect((int)fd); }
        public void onAddressChanged(String name, String address) { fqdn=name; ip=address; }
        public void onPeersListChanged(long count) {}
        public void onStarted() { offline("连接中"); }
        public void onStopped() { onDisconnected(); }
        public void onError(String message) { DebugNetwork.vpn(true, message); }

        // Losing management or signal can temporarily change the notification
        // without tearing down WireGuard. Keep the live exit in that case.
        public void onStateChanged(long code) {
            if (code == Android.ClientStateNoNetwork) { state = "网络不可用"; DebugNetwork.vpn(true,state); }
        }
        public void onConnecting() { state = "连接中"; DebugNetwork.vpn(false,state); }
        public void onDisconnecting() { offline("断开中"); }
        public void onDisconnected() { offline("未连接"); ip=""; fqdn=""; }

        private void offline(String phase) {
            generation.incrementAndGet();
            state = phase;
            DebugNetwork.vpn(false,phase);
            active = "";
            notice = "";
        }

        // Never call the Go engine synchronously from its own callback.
        public void onConnected() {
            state = "已连接";
            DebugNetwork.vpn(false,state);
            if (!active.isEmpty()) return;
            long ticket = generation.get();
            worker.execute(() -> {
                restore(ticket, 0);
                Android.pixiuTrimMemory();
            });
        }

        private synchronized void restore(long ticket, int attempt) {
            if (ticket != generation.get() || !active.isEmpty() || !state.equals("已连接")) return;
            var prefs = new Preferences(PixiuVpn.this);
            String name = prefs.getPixiuNode();
            if (name.isEmpty() || MDMBridge.restrictions(PixiuVpn.this).features.disableNetworks) return;
            notice = "正在恢复出口";
            try {
                if (!isRunning()) throw new IllegalStateException("Engine is starting");
                activate(name);
                if (ticket == generation.get()) {
                    active = name;
                    notice = "";
                }
            } catch (Exception failure) {
                // On a cold connection the route manager or TUN may not be ready yet.
                if (ticket != generation.get()) return;
                if (attempt < 3) {
                    worker.schedule(() -> restore(ticket, attempt + 1), 1 << attempt, TimeUnit.SECONDS);
                } else {
                    notice = "恢复失败，请重新选择出口";
                }
            }
        }

        JSONArray routes() throws Exception {
            var routes = networks();
            if (routes == null) throw new IllegalStateException("Routes not ready");
            JSONArray list = new JSONArray();
            for (int i=0; i<routes.size(); i++) {
                var r = routes.get(i);
                list.put(new JSONObject().put("selected",r.getIsSelected()).put("name",r.getName())
                    .put("network",r.getNetwork()).put("peer",r.getPeer()).put("status",r.getStatus()));
            }
            return list;
        }

        private boolean isExit(JSONObject route) throws Exception {
            for (String net : route.getString("network").split(",")) {
                if (net.trim().equals("0.0.0.0/0") || net.trim().equals("::/0")) return true;
            }
            return false;
        }

        private void dropOtherExits(JSONArray routes, String keep) throws Exception {
            for (int i=0; i<routes.length(); i++) {
                var r = routes.getJSONObject(i);
                String name = r.getString("name");
                if (isExit(r) && r.getBoolean("selected") && !name.equals(keep)) deselectRoute(name);
            }
        }

        private String activate(String name) throws Exception {
            String yaml = getSharedPreferences("pixiu.native",MODE_PRIVATE).getString("profile","");
            if (name.isEmpty() || yaml.isEmpty()) throw new IllegalArgumentException();
            var list = routes();
            try {
                // Apply device rules before publishing the VPN default route.
                loadProfile(yaml, name);
                dropOtherExits(list, null);
                // Publish the default route even for the same node on a new tunnel.
                pixiuSelectNode(name);
                return yaml;
            } catch (Exception failure) {
                pixiuClearNode();
                active = "";
                throw failure;
            }
        }

        private void loadProfile(String yaml, String name) throws Exception {
            String groups = getSharedPreferences("pixiu.native",MODE_PRIVATE).getString("localRules","[]");
            var request = new JSONObject().put("Profile",yaml).put("Node",name).put("LocalRules",groups);
            var runtime = new JSONObject(Android.pixiuControl("prepare",request.toString()));
            pixiuApplyProfile(runtime.getString("profile"));
            Android.pixiuControl("settings", runtime.getString("settings"));
        }

        synchronized void saveLocalRules(String groups) throws Exception {
            var store = getSharedPreferences("pixiu.native",MODE_PRIVATE);
            String previous = store.getString("localRules","[]");
            Android.pixiuControl("local-rules",groups);
            if (!store.edit().putString("localRules",groups).commit()) {
                store.edit().putString("localRules",previous).apply();
                Android.pixiuControl("local-rules",previous);
                throw new java.io.IOException();
            }
        }

        synchronized void apply(String yaml) throws Exception {
            loadProfile(yaml, active);
        }

        synchronized String select(String name) throws Exception {
            if (!state.equals("已连接")) throw new IllegalStateException();
            long ticket = generation.incrementAndGet();
            notice = "";
            String profile = activate(name);
            new Preferences(PixiuVpn.this).setPixiuNode(name);
            if (ticket == generation.get()) active = name;
            return profile;
        }

        synchronized void clear() {
            generation.incrementAndGet();
            notice = "";
            active = "";
            new Preferences(PixiuVpn.this).setPixiuNode("");
            pixiuClearNode();
        }

        synchronized void route(String name, boolean select, boolean exit) throws Exception {
            var list = routes();
            for (int i=0; i<list.length(); i++) {
                var route = list.getJSONObject(i);
                if (!name.equals(route.getString("name")) || exit != isExit(route)) continue;
                if (select) {
                    if (exit) {
                        clear();
                        dropOtherExits(list, name);
                    }
                    selectRoute(name);
                } else {
                    deselectRoute(name);
                }
                return;
            }
            throw new IllegalArgumentException("Route unavailable");
        }
    }
}
