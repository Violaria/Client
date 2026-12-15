package org.armillary.fixture;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Bundle;
import android.view.WindowManager;
import android.widget.Button;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;

// Draw one of two known static controls. Never sample the display, keyboard,
// other windows, draft text, or a rectangle selected by the caller.
public final class Crop extends ContentProvider {
    static Lab Foreground; // main thread only

    @Override public Bundle call(String Label, String Instance, Bundle Extras) {
        if (!"org.armillary.bridge".equals(getCallingPackage()) ||
            getContext().checkCallingPermission("org.armillary.fixture.CROP") !=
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
            return Draw(Label, Instance);
        });
        new android.os.Handler(getContext().getMainLooper()).post(Render);
        try {
            return Render.get(500, TimeUnit.MILLISECONDS);
        } catch (Exception Unavailable) {
            Render.cancel(false);
            return null;
        }
    }

    private Bundle Draw(String Label, String Instance) {
        Lab App = Foreground;
        if (App == null || !App.Instance.equals(Instance) || !App.hasWindowFocus() ||
            (App.getWindow().getAttributes().flags & WindowManager.LayoutParams.FLAG_SECURE) != 0)
            return null;
        if ("Check".equals(Label)) return new Bundle();
        Button Target = "Count".equalsIgnoreCase(Label) ? App.Counter :
            "Show dialog".equalsIgnoreCase(Label) ? App.Dialog : null;
        Rect Visible = new Rect();
        if (Target == null || !Target.isShown() || !Target.isEnabled() ||
            !Label.equalsIgnoreCase(Target.getText().toString()) || !Target.getLocalVisibleRect(Visible) ||
            !Visible.equals(new Rect(0, 0, Target.getWidth(), Target.getHeight()))) return null;
        Bitmap Image = Bitmap.createBitmap(256, 32, Bitmap.Config.ARGB_8888);
        try {
            Canvas Surface = new Canvas(Image);
            Surface.drawColor(Color.WHITE);
            float Scale = 19f / Target.getTextSize();
            Surface.translate(128 - Target.getWidth() * Scale / 2, 16 - Target.getHeight() * Scale / 2);
            Surface.scale(Scale, Scale);
            Target.draw(Surface);
            byte[] Pixels = new byte[256*32];
            for (int I=0; I<Pixels.length; I++)
                Pixels[I] = (byte)Color.green(Image.getPixel(I%256, I/256));
            Bundle Frame = new Bundle();
            Frame.putByteArray("Pixels", Pixels);
            return Frame;
        } finally {
            Image.recycle();
        }
    }

    @Override public boolean onCreate() { return true; }
    @Override public Cursor query(Uri U,String[] P,String S,String[] A,String O) { throw new SecurityException(); }
    @Override public String getType(Uri U) { return null; }
    @Override public Uri insert(Uri U,ContentValues V) { throw new SecurityException(); }
    @Override public int delete(Uri U,String S,String[] A) { throw new SecurityException(); }
    @Override public int update(Uri U,ContentValues V,String S,String[] A) { throw new SecurityException(); }
}
