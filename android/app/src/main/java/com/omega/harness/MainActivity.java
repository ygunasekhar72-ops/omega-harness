package com.omega.harness;

import android.app.Activity;
import android.os.Bundle;
import android.webkit.JavascriptInterface;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

/** Local WebView shell for the OMEGA harness UI. All agent logic stays in Rust. */
public class MainActivity extends Activity {
    public static final String DEFAULT_API_BASE = "http://10.0.2.2:8766";

    public static class Bridge {
        @JavascriptInterface
        public String apiBase() {
            return DEFAULT_API_BASE;
        }
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        WebView view = new WebView(this);
        setContentView(view);
        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(true);
        view.addJavascriptInterface(new Bridge(), "OmegaNative");
        view.setWebViewClient(new WebViewClient());
        view.evaluateJavascript("window.OMEGA_API_BASE='" + DEFAULT_API_BASE + "';", null);
        view.loadUrl("file:///android_asset/omega-mobile.html");
    }
}
