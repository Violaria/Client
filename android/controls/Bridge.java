package org.armillary.controls;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.os.SystemClock;
import android.util.Base64;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityWindowInfo;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import org.json.JSONArray;
import org.json.JSONObject;

// One invocation, one pinned application. No network, clipboard, input
// coordinates or ongoing accessibility grant. Selectors come from the operator.
public final class Bridge extends Instrumentation {
    private JSONObject Request;
    private UiAutomation UI;
    private boolean Issued;
    private String Package;
    private String Activity;
    private JSONArray Rules;

    private static void Require(boolean Condition) {
        if (!Condition) throw new SecurityException();
    }

    @Override public void onCreate(Bundle Arguments) {
        try {
            String Hex = Arguments.getString("Request");
            Require(Hex.length() <= 40960 && Hex.length() % 2 == 0);
            byte[] Bytes = new byte[Hex.length()/2];
            for (int I=0; I<Bytes.length; I++)
                Bytes[I]=(byte)Integer.parseInt(Hex.substring(2*I,2*I+2),16);
            Request = new JSONObject(new String(Bytes, StandardCharsets.UTF_8));
            Package = Request.getString("Package");
            Activity = Request.getString("Activity");
            Rules = Request.getJSONArray("Elements");
            Require(Rules.length()>0 && Rules.length()<=64);
            start();
        } catch (Exception Error) {
            finish(0, new Bundle());
        }
    }

    @Override public void onStart() {
        Object Result;
        try {
            UI = getUiAutomation();
            AccessibilityServiceInfo Info = UI.getServiceInfo();
            Info.flags |= AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
                | AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS;
            UI.setServiceInfo(Info);
            SystemClock.sleep(120);
            Result = Execute();
        } catch (Exception Error) {
            Result = Issued ? "Unknown" : "Protected";
        }
        String Text = Result instanceof String ? JSONObject.quote((String)Result) : Result.toString();
        Bundle Reply = new Bundle();
        Reply.putString("Reply", Base64.encodeToString(Text.getBytes(StandardCharsets.UTF_8), Base64.NO_WRAP));
        finish(-1, Reply);
    }

    // Accessibility alone cannot attest FLAG_SECURE. Fail closed on unknown
    // window-manager formats, secondary displays and multiple window matches.
    private String Window() throws Exception {
        ByteArrayOutputStream Buffer = new ByteArrayOutputStream();
        try (InputStream Stream = new ParcelFileDescriptor.AutoCloseInputStream(
                UI.executeShellCommand("dumpsys window windows"))) {
            byte[] Chunk = new byte[4096];
            int N;
            while ((N=Stream.read(Chunk))>0) {
                Require(Buffer.size()+N<=512*1024);
                Buffer.write(Chunk,0,N);
            }
        }
        String Match = " u0 "+Package+"/"+Activity+"}:";
        String Token = null;
        for (String Section:Buffer.toString("UTF-8").split("  Window #")) {
            int End=Section.indexOf('\n');
            if (End<0 || !Section.substring(0,End).endsWith(Match)) continue;
            Require(Token==null && Section.contains("mDisplayId=0 ")
                && Section.contains("mHasSurface=true isReadyForDisplay()=true")
                && Section.contains("ty=BASE_APPLICATION") && Section.contains("\n      fl=")
                && !Section.contains("SECURE") && !Section.contains("NOT_FOCUSABLE"));
            Token=Section.substring(Section.indexOf("Window{"),End);
        }
        Require(Token!=null);
        return Token;
    }

    private final class Page {
        final ArrayList<AccessibilityNodeInfo> Nodes = new ArrayList<>();
        final JSONArray Elements = new JSONArray();
        final ArrayList<Rect> Overlays=new ArrayList<>();
        final HashSet<Integer> Seen = new HashSet<>();
        final MessageDigest Hash;
        final String Revision;
        int Count;

        Page() throws Exception {
            Hash = MessageDigest.getInstance("SHA-256");
            Hash.update(Window().getBytes(StandardCharsets.UTF_8));
            AccessibilityNodeInfo Root = UI.getRootInActiveWindow();
            Require(Root!=null && Package.contentEquals(Root.getPackageName()));
            int Apps=0;
            List<AccessibilityWindowInfo> Windows=UI.getWindows();
            int Layer=-1;
            for (AccessibilityWindowInfo W:Windows) {
                if (W.getId()==Root.getWindowId()) Layer=W.getLayer();
            }
            Require(Layer>=0);
            for (AccessibilityWindowInfo W:Windows) {
                // Older activities can remain behind a translucent app.
                if (W.getLayer()<Layer && !W.isActive() && !W.isFocused()) continue;
                if (W.getType()==AccessibilityWindowInfo.TYPE_APPLICATION && W.getId()==Root.getWindowId()) {
                    Require(W.isActive() && W.isFocused() && W.getId()==Root.getWindowId());
                    Apps++;
                } else {
                    Rect Region=new Rect();
                    W.getBoundsInScreen(Region);
                    Overlays.add(Region);
                    Require(!W.isActive() && !W.isFocused() &&
                        W.getType()!=AccessibilityWindowInfo.TYPE_ACCESSIBILITY_OVERLAY &&
                        W.getType()!=AccessibilityWindowInfo.TYPE_INPUT_METHOD);
                }
            }
            Require(Apps==1);
            Visit(Root,0);
            Require(!Nodes.isEmpty());
            StringBuilder Id=new StringBuilder();
            for (byte B:Hash.digest()) Id.append(String.format(Locale.ROOT,"%02x",B & 255));
            Revision=Id.toString();
        }

        void Visit(AccessibilityNodeInfo Node, int Depth) throws Exception {
            Require(Node!=null && ++Count<=512 && Depth<=32 && !Node.isPassword()
                && Package.contentEquals(Node.getPackageName()));
            String Id=Node.getViewIdResourceName();
            Rect Bounds=new Rect();
            Node.getBoundsInScreen(Bounds);
            String Text=Node.getText()==null ? "" : Node.getText().toString();
            String Description=Node.getContentDescription()==null ? "" : Node.getContentDescription().toString();
            Require(Text.length()<=2048 && Description.length()<=1024);
            String Key=new JSONArray().put(Id).put(Description).put(Node.getClassName())
                .put(Bounds.toShortString()).put(Node.isEnabled()).put(Node.isVisibleToUser())
                .put(Node.isClickable()).put(Node.isEditable()).put(Node.isScrollable())
                .put(Node.isFocused()).put(Node.isSelected()).put(Node.isChecked())
                .put(Node.getChildCount()).put(Text).toString();
            Hash.update(Key.getBytes(StandardCharsets.UTF_8));
            boolean Field=false;
            for (int I=0; I<Rules.length(); I++) {
                JSONObject Rule=Rules.getJSONObject(I);
                if (!(Package+":id/"+Rule.getString("Id")).equals(Id)) continue;
                Require(Seen.add(I));
                if (!Node.isVisibleToUser() || Bounds.isEmpty()) continue;
                for (Rect R:Overlays) Require(!Rect.intersects(R,Bounds));
                String Role=Rule.getString("Role");
                if (Rule.has("Caption")) {
                    String Caption=Rule.getString("Caption");
                    Require(Caption.equals(Text) || Caption.equals(Description));
                }
                Field=Role.equals("Field");
                Require(Field==Node.isEditable());
                if (Field) Require(Node.getInputType()==1);
                if (Role.equals("List")) Require(Node.isScrollable());
                boolean Button=Role.equals("Button");
                if (Button) Require(Rule.has("Caption") && !Node.isLongClickable());
                Nodes.add(Node);
                Elements.put(new JSONObject().put("Index",I).put("Role",Role)
                    .put("Enabled",Node.isEnabled() && (!Button || Node.isClickable())));
            }
            Require(!Node.isEditable() || Field);
            for (int I=0; I<Node.getChildCount(); I++) Visit(Node.getChild(I),Depth+1);
        }
    }

    private JSONObject Crop(Page Seen, AccessibilityNodeInfo Node) throws Exception {
        Rect Bounds=new Rect();
        Node.getBoundsInScreen(Bounds);
        Require(Bounds.width()>0 && Bounds.height()>0 && Bounds.width()<=1024 && Bounds.height()<=512);
        Bitmap Screen=UI.takeScreenshot();
        Require(Screen!=null && new Rect(0,0,Screen.getWidth(),Screen.getHeight()).contains(Bounds));
        Bitmap Region=Bitmap.createBitmap(Screen, Bounds.left, Bounds.top, Bounds.width(), Bounds.height());
        Bitmap Scaled=Bitmap.createScaledBitmap(Region,256,32,true);
        byte[] Bytes=new byte[256*32];
        for (int I=0; I<Bytes.length; I++) {
            int Color=Scaled.getPixel(I%256,I/256);
            Bytes[I]=(byte)((77*((Color>>16)&255)+150*((Color>>8)&255)+29*(Color&255))>>8);
        }
        Scaled.recycle();
        Region.recycle();
        Screen.recycle();
        Require(new Page().Revision.equals(Seen.Revision));
        return new JSONObject().put("Pixels",Base64.encodeToString(Bytes, Base64.NO_WRAP));
    }

    private Object Execute() throws Exception {
        String Action=Request.getString("Action");
        HashSet<String> Ids=new HashSet<>();
        for (int I=0; I<Rules.length(); I++) Require(Ids.add(Rules.getJSONObject(I).getString("Id")));
        if (Action.equals("Launch")) {
            Intent Start=getContext().getPackageManager().getLaunchIntentForPackage(Package);
            Require(Start!=null && Start.getComponent()!=null &&
                Package.equals(Start.getComponent().getPackageName()) &&
                Activity.equals(Start.getComponent().getClassName()));
            Issued=true;
            getContext().startActivity(Start.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            SystemClock.sleep(450);
            new Page();
            return "Done";
        }
        Page Current=new Page();
        if (Action.equals("Observe"))
            return new JSONObject().put("Revision",Current.Revision).put("Elements",Current.Elements);
        if (!Current.Revision.equals(Request.getString("Revision"))) return "Stale";
        int Index=Request.optInt("Target",-1);
        if (Action.equals("Key")) {
            Require(Request.getString("Key").equals("Back"));
            String Back=Request.getString("Back");
            for (int I=0; I<Current.Elements.length(); I++) {
                JSONObject Rule=Rules.getJSONObject(Current.Elements.getJSONObject(I).getInt("Index"));
                if (Rule.getString("Label").equals(Back)) {
                    Require(Index<0);
                    Index=I;
                }
            }
            Action="Tap";
        }
        AccessibilityNodeInfo Node=Current.Nodes.get(Index);
        JSONObject Element=Current.Elements.getJSONObject(Index);
        JSONObject Rule=Rules.getJSONObject(Element.getInt("Index"));
        String Role=Element.getString("Role");
        Require(Element.getBoolean("Enabled") && Node.refresh() && Node.isVisibleToUser() && Node.isEnabled());
        if (Action.equals("Screenshot")) {
            Require(Role.equals("Button") && Rule.optBoolean("Capture",false));
            return Crop(Current,Node);
        }
        int Operation;
        Bundle Arguments=new Bundle();
        if (Action.equals("Tap") && Role.equals("Button")) {
            Operation=AccessibilityNodeInfo.ACTION_CLICK;
        } else if (Action.equals("Swipe") && Role.equals("List")) {
            String D=Request.getString("Direction");
            switch (D) {
                case "Up": Operation=AccessibilityNodeInfo.ACTION_SCROLL_FORWARD; break;
                case "Down": Operation=AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD; break;
                case "Left": Operation=AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_RIGHT.getId(); break;
                case "Right": Operation=AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_LEFT.getId(); break;
                default: return "Protected";
            }
        } else if (Action.equals("Input") && Role.equals("Field")) {
            Operation=AccessibilityNodeInfo.ACTION_SET_TEXT;
            Arguments.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,
                Request.getString("Input"));
        } else return "Protected";
        Page Fresh=new Page();
        if (!Current.Revision.equals(Fresh.Revision)) return "Stale";
        Node=Fresh.Nodes.get(Index);
        Issued=true;
        Require(Node.performAction(Operation,Arguments));
        SystemClock.sleep(180);
        Page After=new Page();
        if (Action.equals("Input")) {
            Require(Node.refresh() && Request.getString("Input").contentEquals(Node.getText()));
        } else Require(!After.Revision.equals(Fresh.Revision));
        return "Done";
    }
}
