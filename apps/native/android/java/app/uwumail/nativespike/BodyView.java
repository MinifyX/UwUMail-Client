package app.uwumail.nativespike;

import android.app.Activity;
import android.util.Log;
import android.view.View;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.view.Gravity;
import android.widget.PopupWindow;

/**
 * The mail body over the NativeActivity: called from Rust, runs on the UI thread.
 *
 * <p>In a window of its own (a PopupWindow): NativeActivity takes its window's surface for the
 * native code, so views added to the activity are laid out but never drawn.
 */
public final class BodyView {
    private static WebView view;
    private static PopupWindow popup;

    private BodyView() {}

    /** Shows `html` (or keeps the page when null) at x, y, width, height in window pixels. */
    public static void show(final Activity activity, final String html, final int x, final int y,
            final int width, final int height, final boolean visible) {
        activity.runOnUiThread(() -> {
            WebView web = ensure(activity);
            if (html != null) {
                web.loadDataWithBaseURL(null, html, "text/html", "utf-8", null);
            }
            View anchor = activity.getWindow().getDecorView();
            if (!visible) {
                popup.dismiss();
            } else if (popup.isShowing()) {
                popup.update(x, y, Math.max(1, width), Math.max(1, height));
            } else if (anchor.getWindowToken() != null) {
                popup.setWidth(Math.max(1, width));
                popup.setHeight(Math.max(1, height));
                popup.showAtLocation(anchor, Gravity.NO_GRAVITY, x, y);
            }
        });
    }

    private static WebView ensure(Activity activity) {
        if (view != null) {
            return view;
        }
        view = new WebView(activity);
        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setBlockNetworkLoads(true);
        settings.setBlockNetworkImage(true);
        settings.setGeolocationEnabled(false);
        view.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView web, WebResourceRequest request) {
                // Links would open in the browser in a real client.
                Log.i("uwumail-native", "blocked navigation to " + request.getUrl());
                return true;
            }
        });
        // Not focusable: keys and the back gesture stay with the app; touches still reach the page.
        popup = new PopupWindow(view, 1, 1, false);
        popup.setTouchable(true);
        popup.setClippingEnabled(false);
        return view;
    }
}
