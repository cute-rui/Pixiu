package io.netbird.client;

import android.content.Context;
import android.content.pm.PackageManager;
import android.net.ConnectivityManager;
import android.net.InetAddresses;
import android.util.LruCache;
import io.netbird.gomobile.android.SocketOwner;
import java.net.InetSocketAddress;

/** Android 10+ only. Called by a background worker during a debug session. */
@android.annotation.TargetApi(29)
final class DebugOwner implements SocketOwner {
    private final ConnectivityManager network;
    private final PackageManager packages;
    private final LruCache<Integer,String> names=new LruCache<>(128);

    DebugOwner(Context app) {
        network=app.getSystemService(ConnectivityManager.class);
        packages=app.getPackageManager();
    }

    @Override public String lookup(long protocol,String local,long localPort,String remote,long remotePort) {
        try {
            int uid=network.getConnectionOwnerUid((int)protocol,
                new InetSocketAddress(InetAddresses.parseNumericAddress(local),(int)localPort),
                new InetSocketAddress(InetAddresses.parseNumericAddress(remote),(int)remotePort));
            if(uid<0) return "";
            String cached=names.get(uid);
            if(cached!=null) return cached;
            String name="UID "+uid;
            String[] ids=packages.getPackagesForUid(uid);
            if(ids!=null && ids.length==1) {
                String label=ids[0];
                try {
                    label=packages.getApplicationLabel(packages.getApplicationInfo(ids[0],0)).toString();
                } catch(PackageManager.NameNotFoundException ignored) {}
                name+=" · "+(label.equals(ids[0])?"":label+" · ")+ids[0];
            } else if(ids!=null && ids.length>1) {
                name+=" · 共享 UID";
            }
            names.put(uid,name);
            return name;
        } catch(RuntimeException unavailable) {
            // The VPN may have closed or the kernel may no longer own this flow.
            return "";
        }
    }
}
