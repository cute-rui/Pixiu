package io.netbird.client;

import androidx.annotation.Nullable;

import io.netbird.client.tool.RouteChangeListener;
import io.netbird.gomobile.android.NetworkArray;
import io.netbird.gomobile.android.PeerInfoArray;
import io.netbird.gomobile.android.SSHClient;
import io.netbird.gomobile.android.URLOpener;

public interface ServiceAccessor {
    // Add methods to interact with your service
    void switchConnection(boolean isConnected);

    /** Peer list snapshot, or null while the VPN service is not bound. */
    @Nullable
    PeerInfoArray getPeersList();

    /** Network/resource list snapshot, or null while the VPN service is not bound. */
    @Nullable
    NetworkArray getNetworks();

    void stopEngine();

    /** Rebuilds the tunnel so a split tunnelling change applies without reconnecting. */
    void applySplitTunneling();

    void selectRoute(String route) throws Exception;
    void deselectRoute(String route) throws Exception;

    String pixiuUpdateSubscription(String url) throws Exception;

    /** Hot-reloads Mihomo from profile YAML already on the device. */
    String pixiuApplyProfile(String yaml) throws Exception;

    /** Looks up _pixiu._tcp and maybe writes the one subscription slot. */
    void syncPixiuSubscription(int trigger, Runnable done);

    void pixiuSelectNode(String name) throws Exception;
    void pixiuClearNode();

    /** Mihomo core log, or empty when the service is not bound. */
    String pixiuLogs();

    /** Clash and NetBird logs, or empty when the service is not bound. */
    String pixiuSupportLog();

    void addRouteChangeListener(RouteChangeListener listener);
    void removeRouteChangeListener(RouteChangeListener listener);

    String debugBundle(boolean anonymize, String anonymizeLevel) throws Exception;

    /**
     * Generates the debug bundle into the app cache and returns the zip path
     * instead of uploading it. The caller removes the file once copied.
     */
    String debugBundleFile(boolean anonymize, String anonymizeLevel) throws Exception;

    /** SSO session deadline as unix seconds; 0 when unknown or not bound. */
    long sessionExpiresAt();

    /** Starts the interactive SSO flow to extend the session without dropping the tunnel. */
    void extendSession();

    SSHClient newSSHClient();

    URLOpener getSSHURLOpener();
}