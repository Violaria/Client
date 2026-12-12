use ArmillaryCli::Transport::CallDecoder;
use serde_json::json;

#[test]
fn CallStreamsAcceptDeltasWithoutIdsAndStatusEventsUnderTheirOwnIds() {
    let Call = json!({"Id":"call_1","Status":"Completed","Model":{"Route":{"Id":"pool","Revision":1},"Candidate":"brain","Recipe":{"Id":"brain","Revision":1},"Instance":{"Id":"local","Revision":1},"ProviderModel":"Fixture"},"CreatedAt":"2026-11-13T00:00:00Z","UpdatedAt":"2026-11-13T00:00:01Z"});
    let Delta = json!({"Sequence":"1","Kind":"Output.Delta","Delta":{"Block":0,"Kind":"Text","Text":"Hel"}});
    let Completed = json!({"Sequence":"2","Kind":"Call.Completed","Call":Call});
    let Stream = format!(
        "event: armillary\ndata: {Delta}\n\n: keep-alive\n\nevent: armillary\nid: call_1:2\ndata: {Completed}\n\n"
    );
    let mut Decoder = CallDecoder::New("call_1");
    // A frame split across reads is decoded once it is complete.
    let (First, Second) = Stream.as_bytes().split_at(20);
    assert!(Decoder.Push(First).unwrap().is_empty());
    let Events = Decoder.Push(Second).unwrap();
    assert_eq!(Events.len(), 2);
    assert_eq!(
        Events[0].Delta.as_ref().unwrap().Text.as_deref(),
        Some("Hel")
    );
    assert_eq!(Events[1].Kind, "Call.Completed");
    // A status event under another call's ID is refused.
    let Foreign = format!("event: armillary\nid: call_2:2\ndata: {Completed}\n\n");
    assert_eq!(
        CallDecoder::New("call_1")
            .Push(Foreign.as_bytes())
            .unwrap_err()
            .Code,
        "Events.Id"
    );
    // The Host ends a stream with the fault that ended it.
    let Fault = "event: Protocol.Error\ndata: {\"Code\":\"Auth.KeyRevoked\",\"Params\":{}}\n\n";
    assert_eq!(
        CallDecoder::New("call_1")
            .Push(Fault.as_bytes())
            .unwrap_err()
            .Code,
        "Auth.KeyRevoked"
    );
}
