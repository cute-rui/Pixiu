package io.netbird.client.tool;


import android.annotation.SuppressLint;
import android.content.pm.PackageManager;
import android.net.IpPrefix;
import android.net.VpnService;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.system.OsConstants;
import android.util.Log;

import androidx.annotation.RequiresApi;

import java.net.InetAddress;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Iterator;
import java.util.LinkedList;
import java.util.List;
import java.util.concurrent.CountDownLatch;

import io.netbird.gomobile.android.TunAdapter;
import io.netbird.client.tool.wg.BackendException;
import io.netbird.client.tool.wg.InetNetwork;

class IFace implements TunAdapter {

    private static final String LOGTAG = "IFace";
    private final VPNService vpnService;

    /** When true, createTun installs 0.0.0.0/0 and ::/0 without selectRoute. */
    static volatile boolean mihomoDefaultRoute;

    /** Matches bridge.DNSAddress. EngineRunner replaces it from PixiuDNS. */
    static final String MIHOMO_DNS = "172.19.0.2";
    static volatile String mihomoDNS = MIHOMO_DNS;

    /** NetBird resolver passed into the tunnel. Mihomo uses it for overlay suffixes. */
    static volatile String netbirdResolver = "";

    /** Public peer endpoints, one CIDR per entry. Overlay prefixes are not listed. */
    static volatile List<String> mihomoExcludedRoutes = Collections.emptyList();

    /** Renews the TUN after the exclude list changes while Mihomo owns the default route. */
    static volatile Runnable mihomoRouteRefresh;

    /** Rebuilds the TUN on the caller and returns after the new fd is installed. */
    static volatile Runnable mihomoRouteRefreshBlocking;

    static void setMihomoDefaultRoute(boolean enabled) {
        mihomoDefaultRoute = enabled;
    }

    static void setMihomoDNS(String address) {
        if (address == null || address.trim().isEmpty()) {
            return;
        }
        mihomoDNS = address.trim();
    }

    static void setMihomoRouteRefresh(Runnable refresh) {
        mihomoRouteRefresh = refresh;
    }

    static void setMihomoRouteRefreshBlocking(Runnable refresh) {
        mihomoRouteRefreshBlocking = refresh;
    }

    static void awaitMihomoRouteRefresh() {
        Runnable refresh = mihomoRouteRefreshBlocking;
        if (refresh != null) {
            refresh.run();
        }
    }

    static void setMihomoExcludedRoutes(String text) {
        if (text == null || text.trim().isEmpty()) {
            mihomoExcludedRoutes = Collections.emptyList();
            return;
        }
        List<String> out = new ArrayList<>();
        for (String line : text.split("\n")) {
            String cidr = line.trim();
            if (!cidr.isEmpty()) {
                out.add(cidr);
            }
        }
        mihomoExcludedRoutes = Collections.unmodifiableList(out);
    }

    public IFace(VPNService vpnService) {
        this.vpnService = vpnService;
    }

    @Override
    public long configureInterface(String address, String addressV6, long mtu, String dns, String searchDomainsString, String routesString) throws Exception {
        String[] searchDomains = toSearchDomains(searchDomainsString);
        LinkedList<Route> routes = toRoutes(routesString);

        InetNetwork addr = InetNetwork.parse(address);
        InetNetwork addrV6 = null;
        if (addressV6 != null && !addressV6.isEmpty()) {
            addrV6 = InetNetwork.parse(addressV6);
        }
        long fd = -1;

        try {
            fd = createTun(addr.getAddress().getHostAddress(), addr.getMask(), addrV6, (int) mtu, dns, searchDomains, routes);
        } catch (Exception e) {
            Log.e(LOGTAG, "failed to create tunnel", e);
        }

        // only set the currently used TUN parameters if createTun didn't throw exceptions
        if (fd != -1) {
            this.vpnService.setCurrentTUNParameters(new TUNParameters(address, addressV6, mtu, dns, searchDomainsString, routesString));
        }

        return fd;
    }

    @Override
    public boolean protectSocket(int fd) {
        vpnService.protect(fd);
        // Ignore the error to allow the app to connect to a Management server before the VPN service
        // is up and running. This is just a workaround and should be removed in the future.
        return true;
    }

    private int createTun(String ip, int prefixLength, InetNetwork addrV6, int mtu, String dns, String[] searchDomains, LinkedList<Route> routes) throws Exception {
        VpnService.Builder builder = vpnService.getBuilder();
        builder.addAddress(ip, prefixLength);
        // Clash Meta for Android listens on 172.19.0.1/30 and hijacks DNS at
        // 172.19.0.2. NetBird's address stays first so it remains the source.
        builder.addAddress("172.19.0.1", 30);
        builder.addAddress("fdfe:dcba:9876::1", 126);
        if (addrV6 != null) {
            builder.addAddress(addrV6.getAddress().getHostAddress(), addrV6.getMask());
            Log.d(LOGTAG, "add IPv6 address: " + addrV6.getAddress().getHostAddress() + "/" + addrV6.getMask());
        }
        builder.allowFamily(OsConstants.AF_INET);
        builder.allowFamily(OsConstants.AF_INET6);
        builder.setMtu(mtu);
        prepareDnsSetting(builder, dns);
        for (String sd : searchDomains) {
            builder.addSearchDomain(sd);
            Log.d(LOGTAG,"add search domain: "+ sd);
        }

        if (addrV6 == null && hasIPv4DefaultRoute(routes)) {
            routes.add(new Route("::/0"));
        }
        if (mihomoDefaultRoute) {
            stripDefaultRoutes(routes);
            routes.add(new Route("0.0.0.0/0"));
            routes.add(new Route("::/0"));
        }

        for (Route r : routes) {
            builder.addRoute(r.addr, r.prefixLength);
            Log.d(LOGTAG, "add route: "+r.addr+"/"+r.prefixLength);
        }
        if (mihomoDefaultRoute && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            excludePublicEndpoints(builder);
        }

        applyAppFilter(builder);

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            builder.setMetered(false);
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            vpnService.setUnderlyingNetworks(null);
        }

        builder.setBlocking(true);
        try (final ParcelFileDescriptor tun = builder.establish()) {
            if (tun == null) {
                throw new BackendException(BackendException.Reason.TUN_CREATION_ERROR);
            }
            return tun.detachFd();
        }
    }

    /**
     * Adds the tunnel resolver unless Private DNS is pinned to a hostname, in
     * which case the OS could not reach it.
     */
    private void prepareDnsSetting(VpnService.Builder builder, String dns) {
        if (dns == null) {
            dns = "";
        }
        netbirdResolver = dns;
        // Mihomo has to see the query, or a domain rule only sees the address.
        final String server = mihomoDefaultRoute ? mihomoDNS : dns;
        if (server.isEmpty()) {
            return;
        }

        CountDownLatch latch = new CountDownLatch(1);

        // ConnectivityManager must to run on the main thread instead of a Go routine
        new Handler(Looper.getMainLooper()).post(() -> {
            DNSWatch dnsWatch = new DNSWatch(vpnService);
            String privateDnsHost = dnsWatch.privateDnsServerName();

            // Only a Private DNS hostname keeps the resolver out. With one set
            // the OS talks TLS to that host exclusively, so a plain resolver in
            // the tunnel would only make every lookup fail. Automatic mode
            // falls back to plain DNS when a resolver has no TLS, and Off never
            // asks, so in both the tunnel resolver works.
            if (DNSWatch.shouldAddTunnelResolver(privateDnsHost)) {
                builder.addDnsServer(server);
            } else {
                Log.d(LOGTAG, "private dns hostname " + privateDnsHost
                        + " is set, leaving the tunnel resolver out");
            }

            latch.countDown();
        });

        try {
            latch.await(); // Will block the current thread until countDown() is called
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    /**
     * Narrows the tunnel to the apps the user picked.
     *
     * The selection is read here rather than passed in because the tunnel is
     * also rebuilt from VPNService without going through the Go engine, and both
     * paths must see the same stored answer. It belongs to the active profile,
     * so switching profile switches which applications the tunnel carries —
     * unless an administrator has decided it, in which case the policy's
     * selection is the one that reaches the interface.
     */
    private void applyAppFilter(VpnService.Builder builder) {
        PackageManager packageManager = vpnService.getPackageManager();
        SplitTunnelConfig.Resolution resolution = effectiveSplitTunnel()
                .resolve(vpnService.getPackageName(), packageName -> {
                    try {
                        packageManager.getApplicationInfo(packageName, 0);
                        return true;
                    } catch (PackageManager.NameNotFoundException e) {
                        return false;
                    }
                });

        boolean allow = resolution.getFilter() == SplitTunnelConfig.Filter.ALLOW;
        for (String packageName : resolution.getPackages()) {
            try {
                if (allow) {
                    builder.addAllowedApplication(packageName);
                } else {
                    builder.addDisallowedApplication(packageName);
                }
            } catch (PackageManager.NameNotFoundException ignored) {
                // Uninstalled since it was picked. Dropping the whole tunnel over a
                // stale entry would be worse than ignoring it.
            }
        }

        Log.d(LOGTAG, "app filter: " + (allow ? "allow " : "disallow ")
                + resolution.getPackages().size() + " package(s)");
    }

    /**
     * The selection a policy imposes, or the user's own when it imposes none.
     *
     * Read on every tunnel build rather than cached: the tunnel is rebuilt when
     * the policy changes, and that rebuild is the moment the new list has to take
     * effect.
     */
    private SplitTunnelConfig effectiveSplitTunnel() {
        SplitTunnelConfig managed = MDMBridge.managedSplitTunnel(vpnService);
        if (managed != null) {
            Log.d(LOGTAG, "app filter is managed by the MDM policy");
            return managed;
        }
        return new SplitTunnelStore(vpnService).load();
    }

    @SuppressLint("DefaultLocale")
    @Override
    public void updateAddr(String s) throws Exception {
    }

    private String[] toSearchDomains(String searchDomains) {
        LinkedList<String> list = new LinkedList<>();
        if(searchDomains == null) {
            return new String[0];
        }
        if(searchDomains.isEmpty()) {
            return new String[0];
        }
        return searchDomains.split(";");
    }

    // Blackhole IPv6 when the tunnel has an IPv4 default route but no IPv6
    // address on the interface, to prevent IPv6 leaks around the tunnel.
    private static void stripDefaultRoutes(LinkedList<Route> routes) {
        Iterator<Route> it = routes.iterator();
        while (it.hasNext()) {
            Route route = it.next();
            boolean v4 = "0.0.0.0".equals(route.addr) && route.prefixLength == 0;
            boolean v6 = "::".equals(route.addr) && route.prefixLength == 0;
            if (v4 || v6) {
                it.remove();
            }
        }
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private static void excludePublicEndpoints(VpnService.Builder builder) {
        for (String cidr : mihomoExcludedRoutes) {
            int slash = cidr.indexOf('/');
            if (slash <= 0 || slash == cidr.length() - 1) {
                continue;
            }
            try {
                InetAddress address = InetAddress.getByName(cidr.substring(0, slash));
                int bits = Integer.parseInt(cidr.substring(slash + 1));
                builder.excludeRoute(new IpPrefix(address, bits));
                Log.d(LOGTAG, "exclude route: " + cidr);
            } catch (Exception e) {
                Log.w(LOGTAG, "exclude route " + cidr, e);
            }
        }
    }

    private boolean hasIPv4DefaultRoute(LinkedList<Route> routes) {
        for (Route r : routes) {
            if ("0.0.0.0".equals(r.addr) && r.prefixLength == 0) {
                return true;
            }
        }
        return false;
    }

    private LinkedList<Route> toRoutes(String routesString) {
        LinkedList<Route> routesList = new LinkedList<>();
        if(routesString == null) {
            return routesList;
        }
        if(routesString.isEmpty()) {
            return routesList;
        }
        String[] routes = routesString.split(";");
        for(String route : routes) {
            try {
                Route r = new Route(route);
                routesList.add(r);
            } catch (Exception e) {
                Log.e(LOGTAG, "invalid route: "+ route);
            }
        }
        return routesList;
    }
}