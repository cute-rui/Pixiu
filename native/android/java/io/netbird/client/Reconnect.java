package io.netbird.client;

import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;

/** Main-thread, one network refresh per stalled reconnection. */
final class Reconnect {
    private static final long GRACE_MS = 30_000;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable timer = () -> check(SystemClock.elapsedRealtime());
    private final Runnable refresh;
    private boolean previouslyConnected;
    private long due;

    Reconnect(Runnable refresh) { this.refresh = refresh; }

    void reset() {
        noNetwork();
        previouslyConnected = false;
    }

    void connected() {
        noNetwork();
        previouslyConnected = true;
    }

    void noNetwork() {
        main.removeCallbacks(timer);
        due = 0;
    }

    boolean connecting(long now) {
        if (!previouslyConnected) return false;
        if (due == 0) {
            due = now + GRACE_MS;
            main.postDelayed(timer, GRACE_MS);
        }
        return true;
    }

    // Handler delays count awake time. Recheck elapsed time on resume as well.
    void check(long now) {
        if (due <= 0 || now < due) return;
        main.removeCallbacks(timer);
        due = -1; // already requested, leave further backoff to NetBird
        refresh.run();
    }
}
