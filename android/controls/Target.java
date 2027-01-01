package org.armillary.controls;

import android.graphics.Rect;
import android.view.accessibility.AccessibilityNodeInfo;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import org.json.JSONObject;

// Scoped to one page traversal. The accessibility tree, labels and node IDs
// stay on the phone. Only the point and the opaque page revision leave it.
final class Target {
    static final class Rejected extends SecurityException {
        final String Reason;
        Rejected(String Reason) { this.Reason=Reason; }
    }
    private final String Digest;
    private final Rect Viewport;
    private AccessibilityNodeInfo Match;
    private Rect Bounds;
    private final java.util.ArrayList<AccessibilityNodeInfo> Controls=new java.util.ArrayList<>();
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
        if (!Node.isVisibleToUser() || !Rect.intersects(Area,Viewport)) return;
        if (Node.isClickable() || Node.isEditable() || Node.isLongClickable()) Controls.add(Node);
        if (Digest.isEmpty()) return;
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

    private static org.json.JSONArray Box(Rect R) {
        return new org.json.JSONArray().put(R.left).put(R.top).put(R.right).put(R.bottom);
    }

    JSONObject Geometry(android.graphics.Point Size) throws Exception {
        JSONObject Map=new JSONObject().put("Width",Size.x).put("Height",Size.y).put("Viewport",Box(Viewport));
        if (Bounds!=null) Map.put("Target",Box(Bounds));
        return Map;
    }

    // Verify the original anchor separately from the sampled physical point.
    // Hidden, disabled and overlapping targets never become a jitter fallback.
    int[] Validate(JSONObject Gesture,JSONObject Landing) throws Exception {
        JSONObject Actual=Gesture.getJSONObject("Point");
        if (Match!=null) {
            JSONObject Expected=Position();
            if (Actual.getInt("X")!=Expected.getInt("X") || Actual.getInt("Y")!=Expected.getInt("Y"))
                throw new SecurityException();
        }
        int[] Anchor=Visual.Point(Viewport,Actual);
        int X=Landing==null?Anchor[0]:Landing.getInt("X");
        int Y=Landing==null?Anchor[1]:Landing.getInt("Y");
        if (!Viewport.contains(X,Y)) throw new Rejected("Bounds");
        int Radius=3;
        if (Bounds!=null) {
            Radius=Math.min(Math.min(Anchor[0]-Bounds.left,Bounds.right-1-Anchor[0]),
                Math.min(Anchor[1]-Bounds.top,Bounds.bottom-1-Anchor[1]))-2;
        }
        if (Math.hypot((double)X-Anchor[0],(double)Y-Anchor[1])>Radius) throw new Rejected("Radius");
        for (AccessibilityNodeInfo Other:Controls) {
            if (Other.equals(Match)) continue;
            Rect Area=new Rect();
            Other.getBoundsInScreen(Area);
            boolean WasInside=Area.contains(Anchor[0],Anchor[1]);
            boolean NowInside=Area.contains(X,Y);
            if (WasInside!=NowInside || (NowInside && (Match!=null || !Other.isEnabled())))
                throw new Rejected("Overlap");
        }
        return new int[]{X,Y};
    }
}
