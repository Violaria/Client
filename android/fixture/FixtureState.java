package org.armillary.fixture;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.view.WindowManager;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;

// Check fixture identity and handle only the isolated business actions.
public final class FixtureState extends ContentProvider {
    static Lab Foreground; // main thread only

    @Override public Bundle call(String Label, String Instance, Bundle Extras) {
        if (!"org.armillary.bridge".equals(getCallingPackage()) ||
            getContext().checkCallingPermission("org.armillary.fixture.STATE") !=
                android.content.pm.PackageManager.PERMISSION_GRANTED) throw new SecurityException();
        FutureTask<Bundle> Render = new FutureTask<>(() -> {
            if ("Business".equals(Label)) {
                Business Screen = Business.Foreground;
                if (Screen == null || Extras == null) return null;
                try { return Screen.Handle(Instance, Extras); }
                catch (SecurityException Rejected) {
                    Bundle Denied = new Bundle();
                    Denied.putString("Result", "Protected");
                    return Denied;
                }
            }
            return Check(Label, Instance);
        });
        new android.os.Handler(getContext().getMainLooper()).post(Render);
        try {
            return Render.get(500, TimeUnit.MILLISECONDS);
        } catch (Exception Unavailable) {
            Render.cancel(false);
            return null;
        }
    }

    private Bundle Check(String Label, String Instance) {
        Lab App = Foreground;
        if (App == null || !App.Instance.equals(Instance) || !App.hasWindowFocus() ||
            (App.getWindow().getAttributes().flags & WindowManager.LayoutParams.FLAG_SECURE) != 0)
            return null;
        return "Check".equals(Label) ? new Bundle() : null;
    }

    @Override public boolean onCreate() { return true; }
    @Override public Cursor query(Uri U,String[] P,String S,String[] A,String O) { throw new SecurityException(); }
    @Override public String getType(Uri U) { return null; }
    @Override public Uri insert(Uri U,ContentValues V) { throw new SecurityException(); }
    @Override public int delete(Uri U,String S,String[] A) { throw new SecurityException(); }
    @Override public int update(Uri U,ContentValues V,String S,String[] A) { throw new SecurityException(); }
}
