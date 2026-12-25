package io.netbird.client;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.os.Handler;
import android.os.Looper;
import io.netbird.gomobile.android.Android;
import java.util.HashMap;

/** Physical network changes while reproducing a failure, without SSIDs or subscriber IDs. */
final class DebugNetwork extends ConnectivityManager.NetworkCallback {
    private static final Handler main = new Handler(Looper.getMainLooper());
    private static volatile DebugNetwork current;
    private final ConnectivityManager manager;
    private final HashMap<Network,String> states = new HashMap<>();
    private final Runnable expiry = this::stop;

    private DebugNetwork(Context app) {
        manager = app.getSystemService(ConnectivityManager.class);
    }

    static synchronized void start(Context app) {
        stopCurrent();
        DebugNetwork monitor = new DebugNetwork(app);
        current = monitor;
        main.postDelayed(monitor.expiry, 15 * 60 * 1000L);
        Android.pixiuDebugEvent(false,"Android API " + android.os.Build.VERSION.SDK_INT);
        try {
            monitor.manager.registerNetworkCallback(new NetworkRequest.Builder()
                .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN).build(), monitor);
        } catch (RuntimeException unavailable) {
            Android.pixiuDebugEvent(true,"无法监听底层网络");
        }
    }

    static synchronized void stopCurrent() {
        if (current != null) current.stop();
    }

    private void stop() {
        synchronized (DebugNetwork.class) {
            if (current != this) return;
            current = null;
            main.removeCallbacks(expiry);
            try { manager.unregisterNetworkCallback(this); }
            catch (RuntimeException ignored) {}
        }
    }

    // VPN callbacks can originate inside the Go runtime. Do not call back into it inline.
    static void vpn(boolean warning, String message) {
        DebugNetwork monitor = current;
        if (monitor != null) main.post(() -> {
            if (current == monitor) Android.pixiuDebugEvent(warning, "VPN " + message);
        });
    }

    @Override public void onCapabilitiesChanged(Network network, NetworkCapabilities caps) {
        if (current != this) return;
        String kind = caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ? "Wi-Fi" :
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) ? "蜂窝网络" :
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) ? "以太网" : "其他网络";
        String state = kind + " validated=" + caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED);
        if (!state.equals(states.put(network,state))) Android.pixiuDebugEvent(false,network+" "+state);
    }

    @Override public void onLinkPropertiesChanged(Network network, LinkProperties link) {
        if (current != this) return;
        Android.pixiuDebugEvent(false,network+" MTU="+link.getMtu()+" DNS="+link.getDnsServers().size()
            +" routes="+link.getRoutes().size()+" privateDNS="+(android.os.Build.VERSION.SDK_INT>=28 && link.isPrivateDnsActive()));
    }

    @Override public void onLost(Network network) {
        if (current == this) Android.pixiuDebugEvent(true,network+" 网络断开 "+states.getOrDefault(network,""));
        states.remove(network);
    }
}
