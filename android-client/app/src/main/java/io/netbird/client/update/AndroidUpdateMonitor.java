package io.netbird.client.update;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.widget.Toast;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;

import io.netbird.client.BuildConfig;
import io.netbird.client.R;
import io.netbird.client.tool.Version;
import io.netbird.client.update.AndroidReleaseUpdate.Installed;
import io.netbird.client.update.AndroidReleaseUpdate.Offer;
import io.netbird.client.update.AndroidReleaseUpdate.RemoteRelease;

/**
 * Checks when the main UI opens, and not again until
 * {@link AndroidReleaseUpdate#CHECK_INTERVAL_MS} has passed. Opening the UI
 * does not schedule another check while it stays open. Failures are logged
 * and do not surface in the UI. The download is an https VIEW intent, never
 * an install.
 */
public final class AndroidUpdateMonitor {
    private static final String TAG = "PixiuUpdate";
    private static final String PREFS = "pixiu_android_update";

    private static final ExecutorService EXECUTOR = Executors.newSingleThreadExecutor(r -> {
        Thread thread = new Thread(r, "pixiu-update");
        thread.setDaemon(true);
        return thread;
    });
    private static final AtomicBoolean CHECK_RUNNING = new AtomicBoolean(false);
    private static final CopyOnWriteArrayList<Listener> LISTENERS = new CopyOnWriteArrayList<Listener>();

    private static volatile Context appContext;
    private static volatile Offer current;
    private static volatile String announcedSha = "";
    private static Handler mainHandler;

    private AndroidUpdateMonitor() {
    }

    public interface Listener {
        void onUpdate(Offer offer);
    }

    public static void addListener(Listener listener) {
        if (listener == null) {
            return;
        }
        LISTENERS.remove(listener);
        LISTENERS.add(listener);
    }

    public static void removeListener(Listener listener) {
        if (listener != null) {
            LISTENERS.remove(listener);
        }
    }

    public static Offer current() {
        return current;
    }

    /**
     * Call when the main UI starts. Revalidates a cached result immediately.
     * Hits the network only if the last attempt is older than the interval
     * and a check is not already running.
     */
    public static void onLaunch(Context context) {
        if (context == null) {
            return;
        }
        appContext = context.getApplicationContext();
        final Context app = appContext;
        final Installed installed = readInstalled(app);
        final SharedPreferences prefs = prefs(app);
        publish(cachedOffer(prefs, installed));
        long lastAttempt = prefs.getLong("last_attempt_ms", 0L);
        if (!AndroidReleaseUpdate.due(System.currentTimeMillis(), lastAttempt)) {
            return;
        }
        if (!CHECK_RUNNING.compareAndSet(false, true)) {
            return;
        }
        EXECUTOR.execute(() -> {
            try {
                runCheck(app, installed);
            } finally {
                CHECK_RUNNING.set(false);
            }
        });
    }

    public static boolean alreadyAnnounced(String sha) {
        if (AndroidReleaseUpdate.sameCommit(announcedSha, sha)) {
            return true;
        }
        Context context = appContext;
        if (context == null) {
            return false;
        }
        String saved = prefs(context).getString("announced_sha", "");
        if (AndroidReleaseUpdate.sameCommit(saved, sha)) {
            announcedSha = saved;
            return true;
        }
        return false;
    }

    public static void markAnnounced(String sha) {
        if (sha == null || sha.isEmpty()) {
            return;
        }
        announcedSha = sha;
        Context context = appContext;
        if (context == null) {
            return;
        }
        prefs(context).edit().putString("announced_sha", sha).apply();
    }

    /** Opens the APK in a browser. Does not download it into the app or install it. */
    public static void openDownload(Context context, Offer offer) {
        if (context == null || offer == null || !AndroidReleaseUpdate.apkUrlAllowed(offer.apkUrl)) {
            return;
        }
        Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(offer.apkUrl));
        intent.addCategory(Intent.CATEGORY_BROWSABLE);
        if (!(context instanceof Activity)) {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        }
        try {
            context.startActivity(intent);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(
                    context,
                    context.getString(R.string.settings_no_browser, offer.apkUrl),
                    Toast.LENGTH_LONG).show();
        }
    }

    private static void runCheck(Context app, Installed installed) {
        Log.d(TAG, "checking versionName=" + installed.versionName
                + " versionCode=" + installed.versionCode);
        SharedPreferences prefs = prefs(app);
        prefs.edit().putLong("last_attempt_ms", System.currentTimeMillis()).commit();
        try {
            Offer offer = AndroidReleaseUpdate.check(installed, AndroidReleaseUpdate::httpGet);
            SharedPreferences.Editor edit = prefs.edit();
            if (offer == null) {
                edit.putBoolean("offer", false);
                edit.remove("offer_tag");
                edit.remove("offer_sha");
                edit.remove("offer_url");
                edit.remove("offer_commit");
            } else {
                edit.putBoolean("offer", true);
                edit.putString("offer_tag", offer.tag);
                edit.putString("offer_sha", offer.sha);
                edit.putString("offer_url", offer.apkUrl);
                edit.putLong("offer_commit", offer.commitUnixSeconds);
            }
            edit.commit();
            publish(offer);
        } catch (Exception e) {
            Log.w(TAG, "Android update check failed", e);
        }
    }

    private static Offer cachedOffer(SharedPreferences prefs, Installed installed) {
        if (!prefs.getBoolean("offer", false)) {
            return null;
        }
        String tag = prefs.getString("offer_tag", "");
        String sha = prefs.getString("offer_sha", "");
        String url = prefs.getString("offer_url", "");
        long commit = prefs.getLong("offer_commit", 0L);
        Map<String, Long> times = new HashMap<String, Long>();
        if (commit > 0L) {
            times.put(sha, Long.valueOf(commit));
        }
        List<RemoteRelease> releases = new ArrayList<RemoteRelease>();
        releases.add(new RemoteRelease(tag, false, sha, "", url));
        return AndroidReleaseUpdate.choose(installed, releases, times);
    }

    private static Installed readInstalled(Context context) {
        return new Installed(
                Version.getVersionName(context),
                Version.getVersionCode(context),
                BuildConfig.PIXIU_GIT_SHA,
                BuildConfig.PIXIU_GIT_COMMIT_UNIX);
    }

    private static SharedPreferences prefs(Context context) {
        return context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }

    private static void publish(final Offer offer) {
        current = offer;
        onMain(() -> {
            for (Listener listener : LISTENERS) {
                try {
                    listener.onUpdate(offer);
                } catch (RuntimeException e) {
                    Log.w(TAG, "update listener failed", e);
                }
            }
        });
    }

    private static void onMain(Runnable runnable) {
        Looper main = Looper.getMainLooper();
        if (main != null && Looper.myLooper() == main) {
            runnable.run();
            return;
        }
        synchronized (AndroidUpdateMonitor.class) {
            if (mainHandler == null) {
                mainHandler = new Handler(main);
            }
        }
        mainHandler.post(runnable);
    }
}
