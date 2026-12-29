package org.armillary.controls;

import android.graphics.Rect;
import java.util.ArrayList;
import java.util.regex.Pattern;
import org.json.JSONArray;
import org.json.JSONObject;

// Only visible, non-editable text enters this short-lived buffer. Profiles are local operator data.
final class Readouts {
    private static final class Span {
        final String Id, Text;
        final Rect Box;
        Span(String Id, String Text, Rect Box) {
            this.Id=Id;
            this.Text=Text;
            this.Box=Box;
        }
    }

    private final ArrayList<Span> Spans=new ArrayList<>();

    void Add(String Id, String Text, Rect Box) {
        String Visible=Text.trim();
        if (!Visible.isEmpty() && Visible.length()<=96 && !Box.isEmpty())
            Spans.add(new Span(Id, Visible, Box));
    }

    private boolean Has(String Text) {
        for (Span S:Spans) if (S.Text.equals(Text)) return true;
        return false;
    }

    // A single displayed value may consist of several siblings in reverse traversal order.
    private String Join(Span First, Pattern Parts) {
        String Result=First.Text;
        Span Last=First;
        for (int I=0; I<5; I++) {
            Span Next=null;
            for (Span S:Spans) {
                int Gap=S.Box.left-Last.Box.right;
                if (Gap<0 || Gap>Math.max(2, Math.min(8, First.Box.height()/5)) || S.Box.centerY()<First.Box.top || S.Box.centerY()>=First.Box.bottom) continue;
                if (!Parts.matcher(S.Text).matches()) continue;
                if (Next!=null) return "";
                Next=S;
            }
            if (Next==null) return Result;
            Result+=Next.Text;
            Last=Next;
        }
        return "";
    }

    private static Pattern Optional(JSONObject Spec, String Key) throws Exception {
        return Spec.has(Key) ? Pattern.compile(Spec.getString(Key)) : null;
    }

    boolean Project(JSONObject Profile, int Index, JSONArray Out) throws Exception {
        JSONArray Anchors=Profile.getJSONArray("Anchors");
        if (Anchors.length()==0) return false;
        for (int I=0;I<Anchors.length();I++) if (!Has(Anchors.getString(I))) return false;
        JSONArray Fields=Profile.getJSONArray("Fields");
        Pattern[] Match=new Pattern[Fields.length()], Following=Match.clone(), Adjacent=Match.clone();
        for (int I=0;I<Fields.length();I++) {
            JSONObject Spec=Fields.getJSONObject(I);
            Match[I]=Pattern.compile(Spec.getString("Pattern"));
            Following[I]=Optional(Spec,"Following");
            Adjacent[I]=Optional(Spec,"Adjacent");
        }
        for (int J=0; J<Spans.size(); J++) {
            Span S=Spans.get(J);
            for (int I=0; I<Fields.length(); I++) {
                JSONObject Spec=Fields.getJSONObject(I);
                if (Spec.has("Id") && !Spec.getString("Id").equals(S.Id)) continue;
                if (Following[I]!=null && (J+1>=Spans.size() ||
                    !Following[I].matcher(Spans.get(J+1).Text).matches())) continue;
                String Text=Adjacent[I]==null ? S.Text : Join(S,Adjacent[I]);
                if (Text.isEmpty() || Text.length()>64 || Text.getBytes("UTF-8").length>192 ||
                    !Match[I].matcher(Text).matches() || Text.matches(".*\\p{N}{7,}.*")) continue;
                if (Out.length()>=64) throw new SecurityException();
                Out.put(new JSONObject().put("Profile",Index).put("Field",I).put("Role","Readout")
                    .put("Enabled",false).put("Value",Text));
                break;
            }
        }
        return true;
    }
}
