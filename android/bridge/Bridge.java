package org.armillary.bridge;

import android.app.Instrumentation;
import android.app.UiAutomation;
import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.AccessibilityServiceInfo;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.SystemClock;
import android.util.Base64;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityWindowInfo;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import org.json.*;

// Installed only on a disposable, account-free AVD. No network, clipboard,
// coordinates, arbitrary intents or user-provided selectors cross the bridge.
public final class Bridge extends Instrumentation {
    private static final String Package = "org.armillary.fixture";
    private JSONObject Request;
    private UiAutomation UI;
    private boolean Issued;

    @Override public void onCreate(Bundle Arguments) {
        try {
            String Hex = Arguments.getString("Request");
            if (Hex.length() > 2048 || Hex.length() % 2 != 0) throw new IllegalArgumentException();
            byte[] Bytes = new byte[Hex.length()/2];
            for (int I=0; I<Bytes.length; I++)
                Bytes[I]=(byte)Integer.parseInt(Hex.substring(2*I,2*I+2),16);
            Request = new JSONObject(new String(Bytes, StandardCharsets.UTF_8));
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
            Info.flags |= AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS;
            UI.setServiceInfo(Info);
            SystemClock.sleep(180);
            Result = Execute();
        } catch (Exception Error) {
            Result = Issued ? "Unknown" : "Protected";
        }
        String Text = Result instanceof String ? JSONObject.quote((String)Result) : Result.toString();
        Bundle Reply = new Bundle();
        Reply.putString("Reply", Base64.encodeToString(Text.getBytes(StandardCharsets.UTF_8), Base64.NO_WRAP));
        finish(-1, Reply);
    }

    // The launch itself is an effect. Do not start a package just to
    // discover that it has a different signer or an unreviewed version.
    private void VerifyPackage() throws Exception {
        PackageManager Manager=getContext().getPackageManager();
        if(Manager.checkSignatures(getContext().getPackageName(),Package)!=PackageManager.SIGNATURE_MATCH)
            throw new SecurityException();
        android.content.pm.PackageInfo Info=Manager.getPackageInfo(Package,0);
        // Compile against API 23 while checking the full version on API 28+.
        long Version=android.os.Build.VERSION.SDK_INT>=28 ?
            (Long)Info.getClass().getMethod("getLongVersionCode").invoke(Info) : Info.versionCode;
        if(Version!=3) throw new SecurityException();
    }

    private enum Control {
        Counter("android.widget.Button"), Dialog("android.widget.Button"),
        Draft("android.widget.EditText"), List("android.widget.ScrollView");

        final String Type;
        Control(String Type) { this.Type=Type; }

        static Control Match(AccessibilityNodeInfo Node) {
            for(Control Kind:values()) {
                if(!("Lab."+Kind.name()).equals(String.valueOf(Node.getContentDescription())))
                    continue;
                if(!Kind.Type.contentEquals(Node.getClassName()) || (Node.isLongClickable() && Kind!=Draft))
                    throw new SecurityException();
                if(Kind==Draft && Node.isEditable()) return Kind;
                if(Kind==List && Node.isScrollable() && !Node.isClickable()) return Kind;
                if(Kind.Button() && Node.isClickable() && !Node.isEditable()) {
                    String Expected=Kind==Counter ? "Count" : "Show dialog";
                    if(Expected.equalsIgnoreCase(String.valueOf(Node.getText()))) return Kind;
                }
                throw new SecurityException();
            }
            if(Node.isClickable() || Node.isEditable() || Node.isScrollable() || Node.isLongClickable())
                throw new SecurityException();
            return null;
        }

        boolean Button() { return this==Counter || this==Dialog; }
    }

    private static final class Page {
        final ArrayList<AccessibilityNodeInfo> Nodes = new ArrayList<>();
        final java.util.EnumSet<Control> Seen=java.util.EnumSet.noneOf(Control.class);
        final JSONArray Elements = new JSONArray();
        final MessageDigest Hash;
        String Revision;
        int Visited;
        String Instance;

        Page(AccessibilityNodeInfo Root) throws Exception {
            Hash = MessageDigest.getInstance("SHA-256");
            Visit(Root,0);
            if (Instance==null || Seen.size()!=Control.values().length) throw new SecurityException();
            StringBuilder Id=new StringBuilder();
            for(byte Byte:Hash.digest()) Id.append(String.format(java.util.Locale.ROOT,"%02x",Byte & 255));
            Revision=Id.toString();
        }

        void Visit(AccessibilityNodeInfo Node,int Depth) throws Exception {
            if (Node==null || ++Visited>256 || Depth>32 || Node.isPassword()
                || !Package.contentEquals(Node.getPackageName())) throw new SecurityException();
            Rect Bounds=new Rect();
            Node.getBoundsInScreen(Bounds);
            CharSequence Text=Node.getText();
            if(Text!=null && Text.length()>1024) throw new SecurityException();
            CharSequence Description=Node.getContentDescription();
            if (Description!=null && Description.toString().matches("[a-f0-9-]{36}")) {
                if(Instance!=null) throw new SecurityException();
                Instance=Description.toString();
            }
            Control Kind=Control.Match(Node);
            if(Kind!=null && !Seen.add(Kind)) throw new SecurityException();
            String Key=new JSONArray().put(Description).put(Node.getClassName())
                .put(Bounds.toShortString()).put(Node.isEnabled()).put(Node.isVisibleToUser())
                .put(Node.isClickable()).put(Node.isEditable()).put(Node.isScrollable())
                .put(Node.getChildCount()).put(Text).toString();
            Hash.update(Key.getBytes(StandardCharsets.UTF_8));
            String Role=Node.isEditable() ? "Field" : Node.isScrollable() ? "List" :
                Node.isClickable() ? "Button" : Text!=null ? "Text" : null;
            if(Role!=null && Node.isVisibleToUser() && !Bounds.isEmpty()) {
                Nodes.add(Node);
                Elements.put(new JSONObject().put("Role",Role).put("Enabled",Node.isEnabled()));
            }
            for(int I=0;I<Node.getChildCount();I++) Visit(Node.getChild(I),Depth+1);
        }
    }

    private AccessibilityNodeInfo Active() throws Exception {
        VerifyPackage();
        AccessibilityNodeInfo Root=UI.getRootInActiveWindow();
        if(Root==null || !Package.contentEquals(Root.getPackageName())) throw new SecurityException();
        int Apps=0;
        for(AccessibilityWindowInfo Window:UI.getWindows()) {
            if(Window.getType()==AccessibilityWindowInfo.TYPE_APPLICATION){
                if(!Window.isActive() || !Window.isFocused() || Window.getId()!=Root.getWindowId())
                    throw new SecurityException();
                Apps++;
            } else if(Window.isActive() || Window.isFocused() ||
                Window.getType()==AccessibilityWindowInfo.TYPE_ACCESSIBILITY_OVERLAY ||
                Window.getType()==AccessibilityWindowInfo.TYPE_INPUT_METHOD) throw new SecurityException();
        }
        if(Apps!=1) throw new SecurityException();
        return Root;
    }

    private Page Current() throws Exception {
        Page View=new Page(Active());
        if(getContext().getContentResolver().call(
            android.net.Uri.parse("content://org.armillary.fixture.crop"),"Check",View.Instance,null)==null)
            throw new SecurityException();
        return View;
    }

    private String Draft() throws Exception {
        String Name=Request.getString("ContentId");
        if(!Name.matches("[0-9a-f-]{36}")) throw new SecurityException();
        File Content=new File(getContext().getFilesDir(),Name);
        long Age=System.currentTimeMillis()-Content.lastModified();
        if(Age<0 || Age>120000 || Content.length()<1 || Content.length()>512) throw new SecurityException();
        byte[] Data=new byte[(int)Content.length()];
        try(DataInputStream Input=new DataInputStream(new FileInputStream(Content))) {
            Input.readFully(Data);
            if(Input.read()!=-1) throw new SecurityException();
        }
        String Value=new String(Data,StandardCharsets.UTF_8);
        if(!Content.delete() || Value.matches("(?s).*[\\p{Cc}\\p{Zl}\\p{Zp}].*") ||
           !java.util.Arrays.equals(Data,Value.getBytes(StandardCharsets.UTF_8))) throw new SecurityException();
        return Value;
    }

    private String BusinessId(AccessibilityNodeInfo Node, int Depth) {
        if(Node==null || Depth>6) return null;
        String Id=String.valueOf(Node.getContentDescription());
        if(Id.matches("Business[.][0-9a-f-]{36}")) return Id;
        for(int I=0; I<Node.getChildCount(); ++I) {
            String Found=BusinessId(Node.getChild(I),Depth+1);
            if(Found!=null) return Found;
        }
        return null;
    }

    private Object Business(String Id,String Action) throws Exception {
        Bundle Args=new Bundle();
        Args.putString("Action",Action);
        Args.putString("Revision",Request.optString("Revision"));
        Args.putInt("Target",Request.optInt("Target",-1));
        if(Action.equals("Input")) Args.putString("Draft",Draft());
        boolean Write=Action.equals("OpenChat") || Action.equals("SendMessage") ||
            Action.equals("Tap") || Action.equals("Input");
        if(!Write && !Action.equals("Observe") && !Action.equals("Inspect")) return "Protected";
        Issued=Write;
        Bundle Reply=getContext().getContentResolver().call(
            android.net.Uri.parse("content://org.armillary.fixture.crop"),"Business",Id,Args);
        if(Reply==null) return Write ? "Unknown" : "Protected";
        if(Write) return Reply.getString("Result","Unknown");
        if(!Id.equals(BusinessId(Active(),0))) return "Stale";
        return new JSONObject(Reply.getString("Page"));
    }

    private Object Execute() throws Exception {
        String Action=Request.getString("Action");
        if(Action.equals("Launch")) {
            VerifyPackage();
            if(BusinessId(UI.getRootInActiveWindow(),0)!=null) return "Protected";
            Intent Start=new Intent(Intent.ACTION_MAIN).setClassName(Package,Package+".Lab")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            Issued=true;
            getContext().startActivity(Start);
            for(int I=0;I<20;I++) {
                SystemClock.sleep(100);
                try {Current();return "Done";} catch(SecurityException Pending) {}
            }
            return "Unknown";
        }
        String Id=BusinessId(Active(),0);
        if(Id!=null) return Business(Id,Action);
        if(Action.equals("Inspect") || Action.equals("OpenChat") || Action.equals("SendMessage"))
            return "Protected";
        Page View=Current();
        if(Action.equals("Observe"))
            return new JSONObject().put("Elements",View.Elements).put("Revision",View.Revision);
        if(!View.Revision.equals(Request.getString("Revision"))) return "Stale";
        if(Action.equals("Key")){
            if(!Request.getString("Key").equals("Back")) return "Protected";
            if(!Current().Revision.equals(View.Revision)) return "Stale";
            Issued=true;
            return UI.performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK) ? "Done" : "Unknown";
        }
        AccessibilityNodeInfo Node=View.Nodes.get(Request.getInt("Target"));
        if(!Node.refresh() || !Node.isEnabled() || !Node.isVisibleToUser() || Node.isPassword()) return "Stale";
        Control Kind=Control.Match(Node);
        if(Kind==null) return "Protected";
        if(Action.equals("Screenshot")) {
            if(!Kind.Button()) return "Protected";
            String Label=String.valueOf(Node.getText());
            Bundle Frame=getContext().getContentResolver().call(
                android.net.Uri.parse("content://org.armillary.fixture.crop"),Label,View.Instance,null);
            if(Frame==null || !Current().Revision.equals(View.Revision)) return "Stale";
            byte[] Pixels=Frame.getByteArray("Pixels");
            if(Pixels==null || Pixels.length!=8192) return "Protected";
            return new JSONObject().put("Pixels",Base64.encodeToString(Pixels,Base64.NO_WRAP));
        }
        int Method;
        Bundle Arguments=new Bundle();
        String Value=null;
        if(Action.equals("Tap") && Kind.Button()) {
            Method=AccessibilityNodeInfo.ACTION_CLICK;
        } else if(Action.equals("Input") && Kind==Control.Draft) {
            Value=Draft();
            Method=AccessibilityNodeInfo.ACTION_SET_TEXT;
            Arguments.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,Value);
        } else if(Action.equals("Swipe") && Kind==Control.List){
            switch(Request.getString("Direction")){
                case "Up": Method=AccessibilityNodeInfo.ACTION_SCROLL_FORWARD;break;
                case "Down": Method=AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD;break;
                default:return "Protected";
            }
        } else return "Protected";
        if(!Current().Revision.equals(View.Revision)) return "Stale";
        Issued=true;
        if(!Node.performAction(Method,Arguments)) return "Unknown";
        SystemClock.sleep(220);
        if(Value!=null && (!Node.refresh() || !Value.contentEquals(Node.getText()))) return "Unknown";
        return "Done";
    }
}
