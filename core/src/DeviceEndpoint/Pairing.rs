//! One grant can authorize only one registration. A transport error after
//! submission may mean the Host committed; never synthesize a fresh join.
use super::*;
use ArmillaryProtocol::{
    DeviceJoin, DeviceJoined, DevicePairingIssued, LimitDeviceReplyBytes, ValidateDocument,
};

impl Connection {
    pub async fn Redeem(
        &mut self,
        Grant: DevicePairingIssued,
        Join: &DeviceJoin,
        Timeout: Duration,
    ) -> Result<DeviceJoined> {
        if Grant.HostId != self.Status.HostId
            || !Grant.Target.Allows(Join)
            || Join.Name.trim().is_empty()
        {
            return Err(Failure::Profile);
        }
        ValidateDocument("DevicePairingIssued", &serde_json::json!(&Grant))
            .map_err(|_| Failure::Profile)?;
        ValidateDocument("DeviceJoin", &serde_json::json!(Join)).map_err(|_| Failure::Profile)?;
        let Route = DeviceRoutes
            .iter()
            .find(|Route| {
                Route.Caller == DeviceCaller::Pairing && Route.Http.Operation == "JoinDevice"
            })
            .ok_or(Failure::Profile)?;
        let Body = serde_json::to_vec(Join).map_err(|_| Failure::Profile)?;
        if Body.len() as u64 > Route.RequestBytes
            || Grant.Credential.split('_').nth(2) != Some(Grant.PairingId.as_str())
        {
            return Err(Failure::Profile);
        }
        let Secret = Zeroizing::new(Grant.Credential);
        let Text = Zeroizing::new(format!("Bearer {}", Secret.as_str()));
        let mut Authorization =
            header::HeaderValue::from_str(&Text).map_err(|_| Failure::Profile)?;
        Authorization.set_sensitive(true);
        let Request = Request::post(Route.Http.Path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, Authorization)
            .body(Full::new(Bytes::from(Body)))
            .map_err(|_| Failure::Profile)?;
        tokio::time::timeout(Timeout, async {
            let Response = self
                .Send(Request)
                .await
                .map_err(|_| Failure::OutcomeUnknown)?;
            if Response.headers().get_all(ProtocolHeader).iter().count() != 1
                || Response.headers()[ProtocolHeader] != CurrentProtocolVersion
            {
                return Err(Failure::OutcomeUnknown);
            }
            if Response.status().is_client_error() {
                return Err(Failure::PairingRejected);
            }
            if Response.status().as_u16() != Route.Success {
                return Err(Failure::OutcomeUnknown);
            }
            let Bytes = Limited::new(Response.into_body(), LimitDeviceReplyBytes as usize)
                .collect()
                .await
                .map_err(|_| Failure::OutcomeUnknown)?
                .to_bytes();
            let Joined: DeviceJoined =
                serde_json::from_slice(&Bytes).map_err(|_| Failure::OutcomeUnknown)?;
            let Document = serde_json::from_slice(&Bytes).map_err(|_| Failure::OutcomeUnknown)?;
            ValidateDocument("DeviceJoined", &Document).map_err(|_| Failure::OutcomeUnknown)?;
            if Joined.Credential.is_none()
                || Join
                    .Rejoin
                    .as_ref()
                    .is_some_and(|Id| Id != &Joined.Device.Id)
            {
                return Err(Failure::OutcomeUnknown);
            }
            Ok(Joined)
        })
        .await
        .map_err(|_| Failure::OutcomeUnknown)?
    }
}
