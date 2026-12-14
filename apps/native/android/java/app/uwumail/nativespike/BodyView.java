package app.uwumail.nativespike;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.util.Log;
import android.view.View;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.view.Gravity;
import android.widget.PopupWindow;
import java.io.ByteArrayInputStream;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;

/**
 * The mail body over the NativeActivity: called from Rust, runs on the UI thread.
 *
 * <p>In a window of its own (a PopupWindow): NativeActivity takes its window's surface for the
 * native code, so views added to the activity are laid out but never drawn.
 *
 * <p>The page loads nothing from the network. Remote pictures, once the reader allowed them, are
 * {@code https://uwuimg.invalid/picture?url=…} addresses (a name that never resolves) that
 * {@link #picture} (Rust) answers; a tapped link goes to {@link #link} (Rust), which checks it
 * before anything opens.
 */
public final class BodyView {
    private static WebView view;
    private static PopupWindow popup;

    private BodyView() {}

    /** The app's picture for a picture address's query: its type, a newline, its bytes; or null. */
    static native byte[] picture(String query);

    /** A link was tapped in the page. */
    static native void link(String url);

    /** Opens a web or mail address with what the system has for it. */
    public static boolean openUrl(final Activity activity, final String url) {
        Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
        intent.addCategory(Intent.CATEGORY_BROWSABLE);
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            activity.startActivity(intent);
            return true;
        } catch (ActivityNotFoundException e) {
            return false;
        }
    }

    private static WebResourceResponse answer(byte[] found) {
        Map<String, String> headers = new HashMap<>();
        headers.put("Cache-Control", "private, max-age=86400");
        headers.put("X-Content-Type-Options", "nosniff");
        headers.put("Content-Security-Policy", "default-src 'none'; sandbox");
        int split = -1;
        for (int i = 0; found != null && i < found.length && i < 64; i++) {
            if (found[i] == '\n') {
                split = i;
                break;
            }
        }
        if (split < 0) {
            return new WebResourceResponse("text/plain", null, 404, "Not Found", headers,
                    new ByteArrayInputStream(new byte[0]));
        }
        String type = new String(found, 0, split, StandardCharsets.US_ASCII);
        return new WebResourceResponse(type, null, 200, "OK", headers,
                new ByteArrayInputStream(found, split + 1, found.length - split - 1));
    }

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
        // Nothing from the network; pictures come through shouldInterceptRequest, which a blocked
        // image setting (setBlockNetworkImage) would never reach.
        settings.setBlockNetworkLoads(true);
        settings.setGeolocationEnabled(false);
        view.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView web, WebResourceRequest request) {
                // Never in the web view: the app checks the link and asks before it opens.
                if (request.isForMainFrame()) {
                    link(request.getUrl().toString());
                } else {
                    Log.i("uwumail-native", "blocked navigation to " + request.getUrl());
                }
                return true;
            }

            @Override
            public WebResourceResponse shouldInterceptRequest(WebView web, WebResourceRequest request) {
                // On WebView's loader thread, which may wait for the picture.
                Uri url = request.getUrl();
                if ("https".equals(url.getScheme()) && "uwuimg.invalid".equals(url.getHost())
                        && "/picture".equals(url.getPath())) {
                    String query = url.getEncodedQuery();
                    return answer(picture(query == null ? "" : query));
                }
                return null;
            }
        });
        // Not focusable: keys and the back gesture stay with the app; touches still reach the page.
        popup = new PopupWindow(view, 1, 1, false);
        popup.setTouchable(true);
        popup.setClippingEnabled(false);
        return view;
    }
}
