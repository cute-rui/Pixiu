package io.netbird.client;

import android.content.Intent;
import android.os.IBinder;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import io.netbird.client.tool.MDMBridge;
import io.netbird.client.tool.PixiuNetwork;
import io.netbird.client.tool.Preferences;
import io.netbird.client.tool.ServiceStateListener;
import io.netbird.client.tool.SessionEventListener;
import io.netbird.client.tool.VPNService;
import io.netbird.gomobile.android.Android;
import io.netbird.gomobile.android.ConnectionListener;
import io.netbird.gomobile.android.URLOpener;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;

/** The tunnel, including always-on and tile starts, outlives the activity. */
public final class PixiuVpn extends VPNService {
    private final ScheduledExecutorService worker = Executors.newSingleThreadScheduledExecutor();
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Session session = new Session();

    @Override public void onCreate() {
        // The base service starts SRV sync in onCreate. It must not clear
        // a saved node just because another subscription lacks that name.
        if (getSharedPreferences("pixiu.native", MODE_PRIVATE).contains("profile")) {
            Android.pixiuUseSavedProfile();
        }
        super.onCreate();
        session.networkChange = PixiuNetwork.networkChange(this);
        session.addServiceStateListener(session);
        session.setConnectionStateListener(session);
        session.addSessionEventListener(session);
    }

    @Override public IBinder onBind(Intent intent) { return session; }

    @Override public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if(level>=TRIM_MEMORY_RUNNING_LOW) Android.pixiuTrimMemory();
    }

    @Override public void onDestroy() {
        session.reconnect.reset();
        session.removeSessionEventListener(session);
        session.removeConnectionStateListener();
        session.removeServiceStateListener(session);
        session.generation.incrementAndGet();
        worker.shutdownNow();
        super.onDestroy();
    }

    final class Session extends MyLocalBinder implements ConnectionListener, ServiceStateListener, SessionEventListener {
        volatile String ip = "", fqdn = "", state = "未连接";
        volatile String active = "", notice = "";
        private final AtomicLong generation = new AtomicLong();
        // Phase changes are serialized on the main queue. Never take the
        // profile lock here: restoring an exit can involve network I/O.
        private PixiuActivity screen;
        private boolean started, stopping;
        private final Reconnect reconnect = new Reconnect(this::refreshNetwork);
        private long phaseId;
        Runnable networkChange;
        private volatile long stopTicket;
        private Login pendingLogin;

        void attach(PixiuActivity host) {
            screen = host;
            if (!started && !stopping && isLoginRequired()) state = "需要登录";
            checkRecovery();
            publish();
        }

        void detach(PixiuActivity host) {
            if (screen == host) screen = null;
        }

        private void publish() {
            if (screen != null) screen.connectionChanged(false);
        }

        private void phase(String value) {
            if (!state.equals(value)) phaseId++;
            state = value;
            DebugNetwork.vpn("网络不可用".equals(value), value);
            publish();
        }

        void checkRecovery() {
            reconnect.check(SystemClock.elapsedRealtime());
        }

        private void refreshNetwork() {
            if (!started || stopping || worker.isShutdown() || pendingLogin != null) return;
            long id = phaseId;
            worker.execute(() -> {
                boolean running = isRunning();
                boolean needsLogin = isLoginRequired();
                main.post(() -> {
                    if (id != phaseId || !started || stopping || pendingLogin != null
                            || worker.isShutdown() || !"重连中".equals(state)) return;
                    if (!running) {
                        stopped();
                    } else if (needsLogin) {
                        onSessionExpired();
                    } else if (networkChange != null) {
                        // Same path as a network handover. The SDK sweeps stale
                        // service sockets without replacing WireGuard or the TUN.
                        DebugNetwork.vpn(true, "重连超时，刷新网络连接");
                        networkChange.run();
                    }
                });
            });
        }

        @Override public void onSessionDeadlineChanged(long deadline) {}
        @Override public void onSessionExpired() {
            if (stopping || pendingLogin != null || !isLoginRequired()) return;
            offline("需要登录");
        }

        URLOpener login(boolean renewal) {
            pendingLogin = new Login(renewal);
            return pendingLogin;
        }

        private final class Login implements URLOpener {
            final boolean renewal;
            boolean opened;
            Login(boolean renewal) { this.renewal = renewal; }

            public void open(String address, String code) {
                main.post(() -> {
                    if (pendingLogin != this || stopping) return;
                    if (screen == null || !screen.launchLogin(address, code)) {
                        cancelLogin();
                        return;
                    }
                    opened = true;
                    if (!renewal) phase("等待登录");
                });
            }

            public void onLoginSuccess() {
                main.post(() -> {
                    if (pendingLogin != this || stopping) return;
                    pendingLogin = null;
                    // The SDK also reports success for a cached credential.
                    // That callback can arrive after onConnected.
                    if (!opened) return;
                    if (!renewal && state.equals("等待登录")) phase("连接中");
                    if (screen != null) screen.finishLogin(true);
                });
            }
        }

        void browserClosed() {
            Login login = pendingLogin;
            if (login == null || !login.opened) return;
            // Closing the success page can race the management server's reply.
            main.postDelayed(() -> {
                if (login == pendingLogin && screen != null && screen.hasWindowFocus()
                        && (login.renewal || state.equals("等待登录"))) cancelLogin();
            }, 15000);
        }

        private void cancelLogin() {
            Login login = pendingLogin;
            pendingLogin = null;
            if (login != null && login.renewal) cancelExtendAuthSession();
            else stopEngine();
        }

        void loginFailed(URLOpener attempt) {
            main.post(() -> {
                if (pendingLogin != attempt) return;
                if (pendingLogin.opened && screen != null) screen.finishLogin(false);
                pendingLogin = null;
            });
        }

        @Override public void stopEngine() {
            if (stopping) return;
            boolean starting = "连接中".equals(state);
            stopping = true;
            Login login = pendingLogin;
            pendingLogin = null;
            offline("断开中");
            long ticket = ++stopTicket;
            cancelRun(ticket, login != null && login.renewal);
            // The SDK announces startup before it has installed the run's
            // cancellation function. Retry only for that same starting run.
            if (starting) main.postDelayed(() -> {
                if (stopping && ticket == stopTicket) cancelRun(ticket, false);
            }, 500);
        }

        private void cancelRun(long ticket, boolean renewal) {
            // The SDK's stop is synchronized with startup. It must not wait
            // on the UI thread or queue behind peer and route reads.
            new Thread(() -> {
                if (ticket != stopTicket) return;
                if (renewal) cancelExtendAuthSession();
                super.stopEngine();
                if (!isRunning()) main.post(() -> {
                    if (stopping && ticket == stopTicket) stopped();
                });
            }, "pixiu-disconnect").start();
        }

        boolean protectDns(long fd) { return PixiuVpn.this.protect((int)fd); }
        public void onAddressChanged(String name, String address) {
            main.post(() -> {
                if (!started || stopping) return;
                fqdn=name; ip=address; publish();
            });
        }
        public void onPeersListChanged(long count) {}
        public void onStarted() {
            main.post(() -> {
                started = true;
                if (!stopping) offline("连接中");
            });
        }
        public void onStopped() { main.post(this::stopped); }
        private void stopped() {
            stopTicket++;
            started = stopping = false;
            pendingLogin = null;
            ip = fqdn = "";
            offline(isLoginRequired() ? "需要登录" : "未连接");
        }
        public void onError(String message) {
            DebugNetwork.vpn(true, message);
            main.post(() -> {
                if (pendingLogin != null && pendingLogin.opened && screen != null) screen.finishLogin(false);
                pendingLogin = null;
            });
        }

        // Losing management or signal can temporarily change the notification
        // without tearing down WireGuard. Keep the live exit in that case.
        public void onStateChanged(long code) {
            if (code == Android.ClientStateNoNetwork) main.post(() -> {
                if (!started || stopping || "需要登录".equals(state)) return;
                reconnect.noNetwork();
                phase("网络不可用");
            });
        }
        public void onConnecting() { main.post(() -> {
            if (!started || stopping || "需要登录".equals(state) || "等待登录".equals(state)) return;
            phase(reconnect.connecting(SystemClock.elapsedRealtime()) ? "重连中" : "连接中");
        }); }
        public void onDisconnecting() { main.post(() -> {
            if (started && !stopping) offline("断开中");
        }); }
        public void onDisconnected() { main.post(() -> {
            if (!started || stopping) return;
            ip = fqdn = "";
            offline("未连接");
        }); }

        private void offline(String next) {
            reconnect.reset();
            generation.incrementAndGet();
            active = "";
            notice = "";
            phase(next);
        }

        // Never call the Go engine synchronously from its own callback.
        public void onConnected() { main.post(this::connected); }
        private void connected() {
            if (!started || stopping || worker.isShutdown() || "需要登录".equals(state)) return;
            reconnect.connected();
            phase("已连接");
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
            main.post(this::publish);
            try {
                if (!isRunning()) throw new IllegalStateException("Engine is starting");
                activate(name, ticket);
                if (ticket == generation.get()) {
                    active = name;
                    notice = "";
                    main.post(this::publish);
                }
            } catch (Exception failure) {
                // On a cold connection the route manager or TUN may not be ready yet.
                if (ticket != generation.get()) return;
                if (attempt < 3) {
                    worker.schedule(() -> restore(ticket, attempt + 1), 1 << attempt, TimeUnit.SECONDS);
                } else {
                    notice = "恢复失败，请重新选择出口";
                    main.post(this::publish);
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

        private String activate(String name, long ticket) throws Exception {
            String yaml = getSharedPreferences("pixiu.native",MODE_PRIVATE).getString("profile","");
            if (name.isEmpty() || yaml.isEmpty()) throw new IllegalArgumentException();
            var list = routes();
            try {
                // Apply device rules before publishing the VPN default route.
                loadProfile(yaml, name);
                // A disconnect can arrive while the first-run databases load.
                if (generation.get() != ticket) throw new IllegalStateException("Tunnel changed");
                dropOtherExits(list, null);
                // Publish the default route even for the same node on a new tunnel.
                pixiuSelectNode(name);
                if (generation.get() != ticket) throw new IllegalStateException("Tunnel changed");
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
            String profile = activate(name, ticket);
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
