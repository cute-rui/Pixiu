package io.netbird.client.tool;

import android.util.Log;

/** The SDK's network switch hook is not exported by MyLocalBinder. */
public final class PixiuNetwork {
    private PixiuNetwork() {}

    public static Runnable networkChange(VPNService service) {
        // Resolve once by type. Keep the actual call checked at compile time,
        // and leave the SDK's normal retries alone if its service layout changes.
        try {
            for (var field : VPNService.class.getDeclaredFields()) {
                if (field.getType() != EngineRunner.class) continue;
                field.setAccessible(true);
                EngineRunner runner = (EngineRunner)field.get(service);
                if (runner != null) return runner::notifyNetworkChange;
            }
        } catch (IllegalAccessException | SecurityException ignored) {}
        Log.w("Pixiu", "Network refresh unavailable in this NetBird SDK");
        return null;
    }
}
