package org.armillary.controls;

import android.graphics.Rect;
import android.view.accessibility.AccessibilityNodeInfo;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import org.json.JSONObject;

// Scoped to one page traversal. The accessibility tree, labels and node IDs
// stay on the phone. Only the point and the opaque page revision leave it.
final class Target {
    private final String Digest;
    private final Rect Viewport;
    private AccessibilityNodeInfo Match;
    private Rect Bounds;
    private final MessageDigest Labels;

    Target(String Digest,Rect Viewport) throws Exception {
        this.Digest=Digest;
        this.Viewport=Viewport;
        Labels=MessageDigest.getInstance("SHA-256");
    }

    private boolean Matches(CharSequence Text) {
        if (Text==null || Text.length()==0 || Text.length()>512) return false;
        byte[] Bytes=Labels.digest(Text.toString().trim().getBytes(StandardCharsets.UTF_8));
        String Hex="0123456789abcdef";
        for (int I=0;I<Bytes.length;I++) {
            if (Hex.charAt((Bytes[I]&255)>>4)!=Digest.charAt(2*I)
                || Hex.charAt(Bytes[I]&15)!=Digest.charAt(2*I+1)) return false;
        }
        return true;
    }

    void Consider(AccessibilityNodeInfo Node,Rect Area) {
        if (Digest.isEmpty() || !Node.isVisibleToUser() || !Rect.intersects(Area,Viewport)) return;
        if (Digest.length()!=64) throw new SecurityException();
        if (!Matches(Node.getText()) && !Matches(Node.getContentDescription())) return;
        if (!Viewport.contains(Area) || Area.isEmpty()) throw new SecurityException();
        AccessibilityNodeInfo Owner=Node;
        for (int I=0;I<=64 && Owner!=null;I++,Owner=Owner.getParent()) {
            if (!Owner.isEnabled() || !Owner.isVisibleToUser() || Owner.isPassword()
                || !Node.getPackageName().equals(Owner.getPackageName())
                || Owner.getWindowId()!=Node.getWindowId()) throw new SecurityException();
            if (!Owner.isClickable() && !Owner.isEditable()) continue;
            Rect Container=new Rect();
            Owner.getBoundsInScreen(Container);
            if (!Container.contains(Area) || (Match!=null && !Owner.equals(Match)))
                throw new SecurityException();
            // A child label and the clickable parent can describe the same
            // target. Prefer the smaller label over a wide row.
            if (Bounds==null || Bounds.contains(Area)) Bounds=new Rect(Area);
            Match=Owner;
            return;
        }
        // Static text without an actionable ancestor does not prove a button.
        throw new SecurityException();
    }

    void Bind(MessageDigest Revision) {
        if (Digest.isEmpty()) return;
        Revision.update(Digest.getBytes(StandardCharsets.UTF_8));
        if (Match==null) return;
        Rect Container=new Rect();
        Match.getBoundsInScreen(Container);
        String Identity=Bounds.toShortString()+Container.toShortString()+Match.getViewIdResourceName()
            +Match.getClassName()+Match.isChecked()+Match.isSelected();
        Revision.update(Identity.getBytes(StandardCharsets.UTF_8));
    }

    private static int Normalize(int Pixel,int Size) {
        if (Size<=1) throw new SecurityException();
        return Math.round(Pixel*1000f/(Size-1));
    }

    JSONObject Position() throws Exception {
        if (Match==null) return null;
        JSONObject Point=new JSONObject()
            .put("X",Normalize(Bounds.centerX()-Viewport.left,Viewport.width()))
            .put("Y",Normalize(Bounds.centerY()-Viewport.top,Viewport.height()));
        int[] XY=Visual.Point(Viewport,Point);
        if (!Bounds.contains(XY[0],XY[1])) throw new SecurityException();
        return Point;
    }

    void Validate(JSONObject Gesture) throws Exception {
        if (Match==null) return;
        JSONObject Expected=Position();
        JSONObject Actual=Gesture.getJSONObject("Point");
        if (Actual.getInt("X")!=Expected.getInt("X") || Actual.getInt("Y")!=Expected.getInt("Y"))
            throw new SecurityException();
    }
}
