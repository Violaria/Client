package org.armillary.controls;

import android.app.UiAutomation;
import android.view.accessibility.AccessibilityNodeInfo;
import java.util.Locale;
import org.json.JSONArray;
import org.json.JSONObject;

// Only status crosses the bridge. Never return matched text, credentials,
// account information or an instruction taken from the UI.
final class Interruption {
    static final class Stop extends RuntimeException {
        final String Status;
        Stop(String Status) {this.Status=Status;}
    }

    private final UiAutomation UI;
    private final String Package;
    private final JSONArray Verification;
    private final JSONArray Loading;

    Interruption(UiAutomation UI,String Package,JSONObject Prompts) throws Exception {
        this.UI=UI;
        this.Package=Package;
        Verification=Prompts.getJSONArray("Verification");
        Loading=Prompts.getJSONArray("Loading");
        if (Verification.length()<1 || Verification.length()>24 || Loading.length()>12)
            throw new SecurityException();
    }

    private boolean Visible(AccessibilityNodeInfo Node) {
        return Node!=null && Node.isVisibleToUser() && Package.contentEquals(Node.getPackageName());
    }

    void CheckField(AccessibilityNodeInfo Node) {
        if (Visible(Node) && Node.isPassword()) throw new Stop("Verification");
    }

    private static boolean Contains(CharSequence Text,String Phrase) {
        return Text!=null && Text.toString().toLowerCase(Locale.ROOT).contains(Phrase.toLowerCase(Locale.ROOT));
    }

    private boolean Match(AccessibilityNodeInfo Root, JSONArray Prompts) throws Exception {
        for (int I=0; I<Prompts.length(); I++) {
            String Phrase=Prompts.getString(I);
            if (Phrase.trim().isEmpty()) throw new SecurityException();
            for (AccessibilityNodeInfo Node:Root.findAccessibilityNodeInfosByText(Phrase)) {
                if (!Visible(Node)) continue;
                CheckField(Node);
                if (Contains(Node.getText(),Phrase) || Contains(Node.getContentDescription(),Phrase)) return true;
            }
        }
        return false;
    }

    void Check(boolean CheckLoading) throws Exception {
        AccessibilityNodeInfo Root=UI.getRootInActiveWindow();
        if (Root==null || !Package.contentEquals(Root.getPackageName())) return;
        CheckField(UI.findFocus(AccessibilityNodeInfo.FOCUS_INPUT));
        if (Match(Root,Verification)) throw new Stop("Verification");
        if (CheckLoading && Match(Root,Loading)) throw new Stop("Loading");
    }

    Object Execute(Bridge Bridge) throws Exception {
        Check(true);
        Object Result;
        try {
            Result=Bridge.Execute();
        } catch (Stop Signal) {
            throw Signal;
        } catch (Exception Error) {
            Check(false);
            throw Error;
        }
        try {
            Check(!Bridge.Issued);
        } catch (Stop Signal) {
            if (Bridge.Issued && "Done".equals(Result) && "Verification".equals(Signal.Status))
                return "VerificationAfter";
            throw Signal;
        }
        return Result;
    }
}
