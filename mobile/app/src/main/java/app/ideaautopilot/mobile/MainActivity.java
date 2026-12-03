package app.ideaautopilot.mobile;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.ImageDecoder;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.util.Arrays;
import java.util.List;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.WindowInsets;
import android.widget.FrameLayout;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.JavascriptInterface;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

/** A WebView shell around assets/index.html; all logic lives in the page. */
public class MainActivity extends Activity {
    private WebView web;
    private static final int PICK_FILES = 7;
    /** the page's <input type=file> waiting for the gallery / file picker */
    private ValueCallback<Uri[]> pending;
    /** a pairing link (ideaautopilot://pair?c=…) waiting for the page to load */
    private String pairLink;
    private boolean pageReady;

    /** hand a pairing link from the PC's QR to the page (window.onPair), now or once it has loaded */
    private void takePairLink(Intent i) {
        Uri u = i == null ? null : i.getData();
        if (u == null || !"ideaautopilot".equals(u.getScheme())) return;
        pairLink = u.toString();
        if (pageReady) deliverPairLink();
    }

    private void deliverPairLink() {
        if (pairLink == null) return;
        // the code is base64url: keep only the characters it can have, so nothing else reaches the script
        String safe = pairLink.replaceAll("[^A-Za-z0-9:/?=&._-]", "");
        pairLink = null;
        web.evaluateJavascript("window.onPair && window.onPair('" + safe + "')", null);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        takePairLink(intent);
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        web = new WebView(this);
        web.setBackgroundColor(Color.parseColor("#0f1218"));
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(true);
        // The phone's font-size setting: WebView would enlarge ordinary text by it but not a textarea's own text, so
        // the input box's drawn text ran ahead of its caret (ISSUE-104). Keep WebView's own text zoom off and let the
        // page zoom everything by the same factor instead (index.html reads it from IAApp.fontScale()).
        final float fontScale = getResources().getConfiguration().fontScale;
        s.setTextZoom(100);
        web.addJavascriptInterface(new Object() {
            @JavascriptInterface
            public float fontScale() { return fontScale; }
        }, "IAApp");
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest req) {
                Uri u = req.getUrl();
                // only the app's own page loads here: any other file:// (a report's relative link resolved against
                // android_asset) does not exist and stranded the user on an error page Back could not leave (ISSUE-155)
                if ("file".equals(u.getScheme())) return !"/android_asset/index.html".equals(u.getPath());
                // links in reports open in the browser, not inside the app
                startActivity(new Intent(Intent.ACTION_VIEW, u));
                return true;
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                pageReady = true;
                deliverPairLink();
            }
        });
        // <input type=file accept="image/*"> → the system picker (gallery, photos, files); without this nothing opens
        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> cb, FileChooserParams params) {
                if (pending != null) pending.onReceiveValue(null);
                pending = cb;
                Intent pick = new Intent(Intent.ACTION_GET_CONTENT);
                pick.addCategory(Intent.CATEGORY_OPENABLE);
                String[] types = params.getAcceptTypes();
                pick.setType(types != null && types.length > 0 && !types[0].isEmpty() ? types[0] : "*/*");
                pick.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, params.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE);
                try {
                    startActivityForResult(Intent.createChooser(pick, "เลือกรูป"), PICK_FILES);
                } catch (Exception e) {
                    pending = null;
                    return false;
                }
                return true;
            }
        });
        // Android 15 draws apps edge-to-edge: keep the page clear of the status bar,
        // display cutout and navigation bar by padding a container to the real insets
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.parseColor("#0f1218"));
        root.addView(web);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets b = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                v.setPadding(b.left, b.top, b.right, b.bottom);
            } else {
                v.setPadding(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                        insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
            }
            // the container has taken the bars' space: consume them, or a newer WebView turns the same insets into
            // env(safe-area-inset-*) and the page pads again — the menu floated over an empty strip (ISSUE-157)
            return Build.VERSION.SDK_INT >= 30 ? WindowInsets.CONSUMED : insets.consumeSystemWindowInsets();
        });
        setContentView(root);
        if (state != null) web.restoreState(state);
        else web.loadUrl("file:///android_asset/index.html");
        takePairLink(getIntent());
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PICK_FILES || pending == null) return;
        Uri[] picked = null;
        if (result == RESULT_OK && data != null) {
            if (data.getClipData() != null) {
                int n = data.getClipData().getItemCount();
                picked = new Uri[n];
                for (int i = 0; i < n; i++) picked[i] = data.getClipData().getItemAt(i).getUri();
            } else if (data.getData() != null) {
                picked = new Uri[] { data.getData() };
            }
        }
        // the page's browser engine cannot open HEIC/HEIF (iPhone and many Android cameras) or DNG; Android can,
        // so such photos are turned into JPEG here first (ISSUE-081). Off the UI thread: big photos take a moment.
        final Uri[] chosen = picked;
        final ValueCallback<Uri[]> cb = pending;
        pending = null;
        if (chosen == null) { cb.onReceiveValue(null); return; }
        new Thread(() -> {
            File dir = new File(getCacheDir(), "picked");
            dir.mkdirs();
            File[] old = dir.listFiles();
            if (old != null) for (File f : old) if (System.currentTimeMillis() - f.lastModified() > 3600_000L) f.delete();
            Uri[] out = new Uri[chosen.length];
            for (int i = 0; i < chosen.length; i++) out[i] = webReady(chosen[i], dir, i);
            runOnUiThread(() -> cb.onReceiveValue(out));
        }).start();
    }

    /** image types the page can open as they are */
    private static final List<String> WEB_IMAGES = Arrays.asList(
        "image/jpeg", "image/jpg", "image/png", "image/gif", "image/webp", "image/bmp", "image/x-ms-bmp", "image/avif", "image/svg+xml", "image/x-icon", "image/vnd.microsoft.icon");

    /** the picked file, or a JPEG copy of it when it is a photo the page cannot open (HEIC, HEIF, DNG…) */
    private Uri webReady(Uri uri, File dir, int n) {
        String type = getContentResolver().getType(uri);
        String name = displayName(uri);
        String lower = name.toLowerCase();
        boolean web = type != null && WEB_IMAGES.contains(type.toLowerCase())
            && !lower.endsWith(".heic") && !lower.endsWith(".heif");
        boolean image = (type != null && type.startsWith("image/")) || lower.matches(".*[.](heic|heif|dng|avif)$");
        if (web || !image) return uri;
        try {
            Bitmap bmp = decode(uri);
            if (bmp == null) return uri;
            String base = name.replaceAll("[.][^.]*$", "").replaceAll("[^A-Za-z0-9_-]+", "_");
            if (base.isEmpty()) base = "photo";
            File f = new File(dir, base + (n > 0 ? "_" + n : "") + ".jpg");
            try (FileOutputStream o = new FileOutputStream(f)) { bmp.compress(Bitmap.CompressFormat.JPEG, 90, o); }
            bmp.recycle();
            return Uri.fromFile(f);
        } catch (Throwable e) {
            return uri; // the page then says it cannot open this one
        }
    }

    /** decode at most ~2400 px on the long side (the page shrinks to 1600 anyway), turned upright */
    private Bitmap decode(Uri uri) throws Exception {
        final int max = 2400;
        if (Build.VERSION.SDK_INT >= 28) {
            ImageDecoder.Source src = ImageDecoder.createSource(getContentResolver(), uri);
            return ImageDecoder.decodeBitmap(src, (dec, info, s) -> {
                int w = info.getSize().getWidth(), h = info.getSize().getHeight();
                int scale = 1;
                while (Math.max(w, h) / scale > max) scale *= 2;
                if (scale > 1) dec.setTargetSize(w / scale, h / scale);
                dec.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
            });
        }
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        try (InputStream in = getContentResolver().openInputStream(uri)) { BitmapFactory.decodeStream(in, null, o); }
        int scale = 1;
        while (Math.max(o.outWidth, o.outHeight) / scale > max) scale *= 2;
        o = new BitmapFactory.Options();
        o.inSampleSize = scale;
        try (InputStream in = getContentResolver().openInputStream(uri)) { return BitmapFactory.decodeStream(in, null, o); }
    }

    private String displayName(Uri uri) {
        if ("file".equals(uri.getScheme())) return uri.getLastPathSegment() == null ? "photo" : uri.getLastPathSegment();
        try (Cursor c = getContentResolver().query(uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) return c.getString(0);
        } catch (Exception ignored) {}
        return "photo";
    }

    @Override
    protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        web.saveState(out);
    }

    @Override
    public void onBackPressed() {
        // let the page close its sheets/dialogs first
        web.evaluateJavascript("window.onBack && window.onBack()", v -> {
            if ("true".equals(v)) return;
            // a page the app should never have left (an error page has no onBack): go back to it, not out of the app
            if (web.canGoBack()) web.goBack();
            else MainActivity.super.onBackPressed();
        });
    }
}
