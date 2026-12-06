package io.netbird.client.ui.about;

import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Toast;

import androidx.annotation.NonNull;
import androidx.fragment.app.Fragment;

import io.netbird.client.R;
import io.netbird.client.databinding.FragmentAboutBinding;
import io.netbird.client.update.AndroidReleaseUpdate;
import io.netbird.client.update.AndroidUpdateMonitor;

public class AboutFragment extends Fragment {

    private static final String LOGTAG = "AboutFragment";

    private FragmentAboutBinding binding;
    private final AndroidUpdateMonitor.Listener updateListener = this::showAndroidUpdate;

    public View onCreateView(@NonNull LayoutInflater inflater,
                             ViewGroup container, Bundle savedInstanceState) {

        binding = FragmentAboutBinding.inflate(inflater, container, false);
        View root = binding.getRoot();

        // Set version info text
        try {
            String packageName = requireContext().getPackageName();
            String versionName = requireContext()
                    .getPackageManager()
                    .getPackageInfo(packageName, 0).versionName;

            binding.txtVersionString.setText(versionName);
        } catch (Exception e) {
            binding.txtVersionString.setText(R.string.about_version_unknown);
        }

        binding.txtLicense.setOnClickListener(v -> onLicenseClick(v));
        binding.textPrivacy.setOnClickListener(v -> onPrivacyClick(v));
        binding.txtUpdate.setOnClickListener(v ->
                AndroidUpdateMonitor.openDownload(requireContext(), AndroidUpdateMonitor.current()));

        return root;
    }

    @Override
    public void onStart() {
        super.onStart();
        AndroidUpdateMonitor.addListener(updateListener);
        showAndroidUpdate(AndroidUpdateMonitor.current());
    }

    @Override
    public void onStop() {
        AndroidUpdateMonitor.removeListener(updateListener);
        super.onStop();
    }

    @Override
    public void onDestroyView() {
        super.onDestroyView();
        binding = null;
    }

    public void onLicenseClick(View view) {
        openUrl("https://netbird.io/terms");
    }

    public void onPrivacyClick(View view) {
        openUrl("https://netbird.io/privacy");
    }

    private void showAndroidUpdate(AndroidReleaseUpdate.Offer offer) {
        if (binding == null) {
            return;
        }
        if (offer == null) {
            binding.txtUpdate.setVisibility(View.GONE);
            return;
        }
        binding.txtUpdate.setText(getString(R.string.update_available_link, offer.version));
        binding.txtUpdate.setVisibility(View.VISIBLE);
    }

    private void openUrl(String url) {
        Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
        try {
            startActivity(intent);
        } catch (ActivityNotFoundException e) {
            Log.w(LOGTAG, "No browser available to open " + url, e);
            Toast.makeText(requireContext(),
                    getString(R.string.settings_no_browser, url),
                    Toast.LENGTH_LONG).show();
        }
    }

}
