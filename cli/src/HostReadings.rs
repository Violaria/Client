//! What the terminal reads of the Host for its overview and its status line:
//! the Host's readings, its model instances, the gateway usage of the local
//! day and the monthly budgets.
use crate::{
    Ports::{ClientPort, Command, GatewayCommand, HostCommand},
    Registry::GatewayOperation,
    Transport::{Failure, Result},
    Wire,
};
use ArmillaryProtocol::{GatewayBudgetBalance, GatewayUsagePage, HostHealth};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::OnceLock};

/// The offset of the local time from UTC, read before the runtime started.
static Offset: OnceLock<time::UtcOffset> = OnceLock::new();
/// Records of one page, the most the Host gives.
const PageSize: u64 = 200;
const DayMilliseconds: u64 = 86_400_000;

/// Reads the local offset. On Unix this is sound only while the process has
/// one thread, so the program calls it before it starts its runtime.
pub fn KeepLocalOffset() {
    if let Ok(Local) = time::UtcOffset::current_local_offset() {
        Offset.get_or_init(|| Local);
    }
}
/// Milliseconds since 1970 of the local midnight that began the day of `Now`;
/// without a known offset, of the UTC midnight.
pub fn LocalMidnight(Now: u64) -> u64 {
    let Shift = match Offset.get() {
        Some(Local) => i64::from(Local.whole_seconds()) * 1000,
        None => 0,
    };
    let Local = Now as i64 + Shift;
    let Start = Local - Local.rem_euclid(DayMilliseconds as i64) - Shift;
    u64::try_from(Start.max(0)).expect("A midnight after 1970")
}

/// The gateway usage of the local day.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Today {
    pub Calls: u64,
    pub InputTokens: u64,
    pub OutputTokens: u64,
    /// The cost of the day's attempts by currency.
    pub Costs: BTreeMap<String, f64>,
}
/// Every call of the local day, page by page.
pub async fn GatherToday(Client: &ClientPort, Now: u64) -> Result<Today> {
    let From = LocalMidnight(Now);
    let mut Today = Today::default();
    let mut Counted = std::collections::BTreeSet::new();
    let mut After = None;
    loop {
        let mut Input = json!({"FromUnixMs":From,"UntilUnixMs":Now,"Limit":PageSize});
        if let Some(After) = After {
            Input["AfterSequence"] = json!(After);
        }
        let Page: GatewayUsagePage = Wire::Decode(
            &Client
                .Request(Command::Gateway(GatewayCommand {
                    Operation: GatewayOperation::UsageQuery,
                    Input,
                }))
                .await?,
        )?;
        for Item in &Page.Items {
            // A call that was tried again is one call; each attempt costs.
            if Counted.insert(Item.Call.CallId.clone()) {
                Today.Calls += 1;
            }
            Today.InputTokens += crate::UsageStatistics::AttemptTokens(Item, "Input")?;
            Today.OutputTokens += crate::UsageStatistics::AttemptTokens(Item, "Output")?;
            for Cost in Item.Attempt.Costs.iter().flatten() {
                if let (Some(Currency), Some(Amount)) = (&Cost.Currency, &Cost.Amount) {
                    let Amount: f64 = Amount.parse().map_err(|_| {
                        Failure::New("Protocol.Invalid", "A cost amount is not a number")
                    })?;
                    *Today.Costs.entry(Currency.clone()).or_default() += Amount;
                }
            }
        }
        After = Page.NextSequence;
        if After.is_none() {
            break;
        }
    }
    Ok(Today)
}

/// A monthly limit on cost and how much of it is left.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Budget {
    pub Group: String,
    pub Limit: String,
    pub Currency: String,
    pub Amount: f64,
    pub Used: f64,
    pub Remaining: f64,
}
/// The monthly cost limits of the gateway's quota groups with their balances.
pub async fn Budgets(Client: &ClientPort) -> Result<Vec<Budget>> {
    let mut Groups = Vec::new();
    let mut Balances: Vec<GatewayBudgetBalance> = Vec::new();
    let mut After: Option<String> = None;
    loop {
        let Page = Client
            .Request(Command::Gateway(crate::Gateway::List(
                "Quotas",
                PageSize,
                After.as_deref(),
            )?))
            .await?;
        if let Some(Found) = Page.get("Budgets") {
            Balances.extend(Wire::Decode::<Vec<GatewayBudgetBalance>>(Found)?);
        }
        for Item in Page["Items"].as_array().into_iter().flatten() {
            Groups.push(Item["Value"].clone());
        }
        match Page["NextId"].as_str() {
            Some(Next) if After.as_deref() != Some(Next) => After = Some(Next.into()),
            _ => break,
        }
    }
    let Number = |Text: &str| -> Result<f64> {
        Text.parse()
            .map_err(|_| Failure::New("Protocol.Invalid", "A budget amount is not a number"))
    };
    // The list holds every revision; the newest of each group counts.
    let mut Newest: BTreeMap<String, Value> = BTreeMap::new();
    for Group in Groups {
        let Id = Wire::Text(&Group, "Id")?.to_owned();
        let Newer = Newest
            .get(&Id)
            .is_none_or(|Kept| Kept["Revision"].as_u64() < Group["Revision"].as_u64());
        if Newer {
            Newest.insert(Id, Group);
        }
    }
    let mut Found = Vec::new();
    for (Id, Group) in &Newest {
        if Group["Enabled"] == false {
            continue;
        }
        for Limit in Group["Limits"].as_array().into_iter().flatten() {
            let Monthly = Limit["Calendar"] == "Month"
                && Limit["Metric"] == "Cost"
                && Limit["Unit"] == "Currency";
            let (Some(Currency), Some(LimitId)) =
                (Limit["Currency"].as_str(), Limit["Id"].as_str())
            else {
                continue;
            };
            let Balance = Balances
                .iter()
                .find(|Balance| &Balance.Group == Id && Balance.LimitId == LimitId);
            if let (true, Some(Balance)) = (Monthly, Balance) {
                Found.push(Budget {
                    Group: Id.clone(),
                    Limit: LimitId.into(),
                    Currency: Currency.into(),
                    Amount: Number(Wire::Text(Limit, "Limit")?)?,
                    Used: Number(&Balance.Used)?,
                    Remaining: Number(&Balance.Remaining)?,
                });
            }
        }
    }
    Ok(Found)
}

/// One model instance as the overview shows it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Instance {
    pub Name: String,
    pub Driver: Option<String>,
    pub Health: String,
    pub Ready: bool,
    pub Enabled: bool,
}
/// The newest revision of each model instance with its status.
pub async fn Instances(Client: &ClientPort) -> Result<Vec<Instance>> {
    let mut Newest: BTreeMap<String, Value> = BTreeMap::new();
    let mut After: Option<String> = None;
    loop {
        let Page = Client
            .Request(Command::Gateway(crate::Gateway::List(
                "Instances",
                PageSize,
                After.as_deref(),
            )?))
            .await?;
        for Item in Page["Items"].as_array().into_iter().flatten() {
            let Value = &Item["Value"];
            let Id = Wire::Text(Value, "Id")?.to_owned();
            let Newer = Newest
                .get(&Id)
                .is_none_or(|Kept| Kept["Revision"].as_u64() < Value["Revision"].as_u64());
            if Newer {
                Newest.insert(Id, Value.clone());
            }
        }
        match Page["NextId"].as_str() {
            Some(Next) if After.as_deref() != Some(Next) => After = Some(Next.into()),
            _ => break,
        }
    }
    let mut Found = Vec::new();
    for (Id, Value) in Newest {
        let Status: ArmillaryProtocol::GatewayInstanceStatus = Wire::Decode(
            &Client
                .Request(Command::Gateway(GatewayCommand {
                    Operation: GatewayOperation::InstancesStatus,
                    Input: json!({"Instance":{"Id":Id,"Revision":Value["Revision"]}}),
                }))
                .await?,
        )?;
        Found.push(Instance {
            Name: Value["DisplayName"].as_str().map_or(Id, str::to_owned),
            Driver: Value["Driver"].as_str().map(str::to_owned),
            Health: Status.Health,
            Ready: Status.Ready,
            Enabled: Status.Enabled,
        });
    }
    Ok(Found)
}

/// The Host's readings.
pub async fn Health(Client: &ClientPort) -> Result<HostHealth> {
    Wire::Decode(&Client.Request(Command::Host(HostCommand::Health)).await?)
}
