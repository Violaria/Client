//! Shared human presentation; wire identities and command/file contents remain untranslated.
use crate::{
    Locale,
    Messages::Message as M,
    Transport::Result,
    Wire::{OptionalText, Pretty, Text},
};
use serde_json::Value;

/// An address as a message shows it: the name, then the address.
pub fn MailAddress(Value: &Value) -> String {
    let Email = OptionalText(Value, "Email");
    match Value["Name"].as_str().filter(|Name| !Name.is_empty()) {
        Some(Name) => format!("{Name} <{Email}>"),
        None => Email.to_owned(),
    }
}
fn MailAddresses(Value: &Value) -> String {
    Value
        .as_array()
        .into_iter()
        .flatten()
        .map(MailAddress)
        .collect::<Vec<_>>()
        .join(", ")
}
/// The heads of a message that it holds: sender, recipients, copies and subject.
pub fn MailHeads(Message: &Value, Locale: &Locale) -> Vec<String> {
    let From = if Message["From"].is_array() {
        MailAddresses(&Message["From"])
    } else {
        MailAddress(&Message["From"])
    };
    [
        (Locale.T(M::MailFrom), From),
        (Locale.T(M::MailTo), MailAddresses(&Message["To"])),
        (Locale.T(M::MailCc), MailAddresses(&Message["Cc"])),
        (
            Locale.T(M::MailSubject),
            OptionalText(Message, "Subject").to_owned(),
        ),
    ]
    .into_iter()
    .filter(|(_, Value)| !Value.is_empty())
    .map(|(Label, Value)| format!("{Label}: {Value}"))
    .collect()
}
/// The text of a tool preview, or nothing for a value that is not one: an
/// absent optional preview, or the prepared plan of a Job kind without one.
pub fn Preview(Value: &Value, Locale: &Locale) -> Result<Option<String>> {
    if Value["Kind"] == "Phone" {
        let Phone = &Value["Phone"];
        let Action = Locale.T(match Text(Phone, "Action")? {
            "Launch" => M::PhoneLaunch,
            "Observe" => M::PhoneObserve,
            "Tap" => M::PhoneTap,
            "Swipe" => M::PhoneSwipe,
            "Key" => M::PhoneKey,
            "Input" => M::PhoneInput,
            "OpenChat" => M::PhoneOpenChat,
            "SendMessage" => M::PhoneSendMessage,
            "Checkout" => M::PhoneCheckout,
            "Bill" => M::PhoneBill,
            "Screenshot" => M::PhoneScreenshot,
            _ => {
                return Err(crate::Transport::Failure::New(
                    "Protocol.Invalid",
                    "Unexpected phone action",
                ));
            }
        });
        let mut Output = Locale.T(M::DevicePhonePreview {
            Action: &Action,
            Package: OptionalText(Phone, "Package"),
            Phone: OptionalText(Phone, "PhoneId"),
        });
        if let Some(Id) = Phone["ReviewId"].as_str() {
            Output.push_str(&format!("\n{}  {Id}", Locale.T(M::ReviewId)));
            if matches!(Phone["Action"].as_str(), Some("OpenChat" | "SendMessage")) {
                Output.push_str(&format!("\n{}", Locale.T(M::ReviewBefore)));
            }
        }
        return Ok(Some(Output));
    }
    if Value["Kind"] == "Mail" {
        let Mail = &Value["Mail"];
        let mut Lines = vec![Locale.T(M::MailSendPreview {
            Mailbox: OptionalText(Mail, "Mailbox"),
        })];
        Lines.extend(MailHeads(Mail, Locale));
        Lines.push(String::new());
        Lines.push(OptionalText(Mail, "Body").trim_end().to_owned());
        if Mail["Truncated"] == true {
            Lines.push(Locale.T(M::MailTruncated));
        }
        return Ok(Some(Lines.join("\n")));
    }
    if Value["Kind"] == "JobInteraction" {
        return Ok(Some(format!(
            "{}\n{}\n{}: {}",
            Locale.T(M::InteractJob),
            Pretty(&Value["JobInteraction"]),
            Locale.T(M::PreviewDigest),
            Text(Value, "Digest")?
        )));
    }
    if Value["Kind"] == "Research" {
        let Research = &Value["Research"];
        let Action = &Research["Action"];
        // A search action names its query and a fetch action its URL.
        let Input = Text(
            &Action["Request"],
            if Action["Kind"] == "Search" {
                "Query"
            } else {
                "Url"
            },
        )?;
        let Search = match Research.get("Search") {
            Some(Search) => format!(
                "{} · {}@{} · {}@{}",
                Text(&Search["Instance"], "Provider")?,
                Text(&Search["Instance"], "Id")?,
                Search["Instance"]["Revision"],
                Text(&Search["Recipe"], "Id")?,
                Search["Recipe"]["Revision"]
            ),
            None => String::new(),
        };
        return Ok(Some(format!(
            "{}\n{}\n{}: {}\n{}: {}\n{}: {}\n{}",
            Locale.T(M::ResearchPreview),
            Input,
            Locale.T(M::ResearchEgress),
            Text(&Research["Scope"], "EgressRef")?,
            Locale.T(M::ResearchRequestLimit),
            Research["Budget"]["MaxRequests"],
            Locale.T(M::PreviewDigest),
            Text(Value, "Digest")?,
            Search
        )));
    }
    if Value["Kind"] == "Mcp" {
        return Ok(Some(format!(
            "{}\n{} · {}\n{}: {}\n{}: {}\n{}: {}",
            Locale.T(M::McpPreview),
            Text(&Value["Mcp"], "ServerId")?,
            Text(&Value["Mcp"], "RemoteName")?,
            Locale.T(M::Workspace),
            Text(&Value["Mcp"], "WorkspaceId")?,
            Locale.T(M::McpArgumentsDigest),
            Text(&Value["Mcp"], "ArgumentsDigest")?,
            Locale.T(M::PreviewDigest),
            Text(Value, "Digest")?
        )));
    }

    if Value["Kind"] == "Job" {
        let Plan = &Value["Job"];
        // A Job kind prepares what it will run; only some kinds prepare a tool preview.
        let Prepared = match Preview(&Plan["Prepared"], Locale)? {
            Some(Prepared) => Prepared,
            None => Pretty(Plan),
        };
        return Ok(Some(format!(
            "{}\n{}: {}\n{}: {}\n{}\n{}: {}",
            Locale.T(M::JobPreview),
            Locale.T(M::JobKind),
            Text(Plan, "Kind")?,
            Locale.T(M::CommandExecutorHash),
            Text(Plan, "ExecutorDigest")?,
            Prepared,
            Locale.T(M::PreviewDigest),
            Text(Value, "Digest")?
        )));
    }
    if Value["Kind"] == "Command" {
        let Command = &Value["Command"];
        if Command["Isolation"] == "None" {
            return HostCommand(Command, Locale).map(Some);
        }
        let Fields = [
            (
                M::CommandProgram,
                format!(
                    "{} · {}",
                    Text(Command, "ProgramId")?,
                    Text(Command, "Program")?
                ),
            ),
            (M::CommandArguments, Command["Arguments"].to_string()),
            (
                M::CommandWorkspace,
                format!(
                    "{} · {}",
                    Text(Command, "WorkspaceId")?,
                    Text(Command, "Cwd")?
                ),
            ),
            (M::CommandIsolation, Text(Command, "Isolation")?.into()),
            (M::CommandNetwork, Locale.T(M::CommandNetworkDisabled)),
            (M::CommandEnvironment, Command["Environment"].to_string()),
            (M::CommandTimeout, Command["TimeoutSeconds"].to_string()),
            (
                M::CommandOutputLimit,
                Command["OutputLimitBytes"].to_string(),
            ),
            (
                M::CommandProgramHash,
                Text(Command, "ProgramSha256")?.into(),
            ),
            (
                M::CommandDirectoryHash,
                Text(Command, "DirectoryFingerprint")?.into(),
            ),
            (
                M::CommandExecutorHash,
                Text(Command, "ExecutorDigest")?.into(),
            ),
            (M::PreviewDigest, Text(Value, "Digest")?.into()),
        ];
        return Ok(Some(format!(
            "{}\n{}",
            Locale.T(M::CommandPreview),
            Fields
                .into_iter()
                .map(|(Label, Value)| format!("{}: {Value}", Locale.T(Label)))
                .collect::<Vec<_>>()
                .join("\n")
        )));
    }
    if Value["Kind"] == "Patch" {
        let Patch = &Value["Patch"];
        let Files: Vec<String> = Patch["Changes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|Change| {
                let Path = crate::Present::OptionalText(&Change["Path"]);
                match Change["MoveTo"].as_str() {
                    Some(Target) => format!("{Path} → {Target}"),
                    None => format!(
                        "{Path} · {}",
                        crate::Present::OptionalText(&Change["Operation"])
                    ),
                }
            })
            .collect();
        return Ok(Some(format!(
            "{}: {}\n{}: {}\n{}\n{}",
            Locale.T(M::FileChange),
            Files.join(", "),
            Locale.T(M::PreviewDigest),
            Text(Value, "Digest")?,
            Locale.T(M::FileDiff),
            Text(Patch, "Diff")?
        )));
    }
    if Value["Kind"] != "FileChange" {
        return Ok(None);
    }
    let Change = &Value["FileChange"];
    Ok(Some(format!(
        "{}: {}\n{}: {}\nSHA-256: {} → {}\n{}: {}\n{}\n{}",
        Locale.T(M::FileChange),
        Text(Change, "Path")?,
        Locale.T(M::FileBefore),
        Text(Change, "BeforeVersion")?,
        Text(Change, "BeforeSha256")?,
        Text(Change, "AfterSha256")?,
        Locale.T(M::PreviewDigest),
        Text(Value, "Digest")?,
        Locale.T(M::FileDiff),
        Text(Change, "Diff")?
    )))
}
/// The preview a receipt carries; every receipt kind requires one of its own kind.
/// A command that a device runs as its operator.
fn HostCommand(Command: &Value, Locale: &Locale) -> Result<String> {
    let mut Line = vec![Text(Command, "Program")?.to_owned()];
    for Argument in Command["Arguments"].as_array().into_iter().flatten() {
        let Argument = crate::Present::OptionalText(Argument);
        Line.push(
            if Argument.is_empty() || Argument.contains(char::is_whitespace) {
                format!("'{Argument}'")
            } else {
                Argument.to_owned()
            },
        );
    }
    Ok(format!(
        "{}\n{}\n{}: {}\n{}: {}",
        Locale.T(M::CommandPreview),
        Line.join(" "),
        Locale.T(M::CommandDirectory),
        Text(Command, "Cwd")?,
        Locale.T(M::CommandTimeout),
        Command["TimeoutSeconds"],
    ))
}
fn ReceiptPreview(Value: &Value, Locale: &Locale) -> Result<String> {
    Preview(Value, Locale)?.ok_or_else(|| {
        crate::Transport::Failure::New("Protocol.Invalid", "Receipt carries no tool preview")
    })
}
/// The text of an effect receipt, or nothing for a value that is not one.
pub fn Receipt(Value: &Value, Locale: &Locale) -> Result<Option<String>> {
    if Value["Kind"] == "Phone" {
        let Plan = &Value["Phone"]["Preview"]["Phone"];
        return Ok(Some(format!(
            "{} {} · {} · {}",
            Locale.T(M::DevicePhoneReceipt),
            Text(Plan, "PhoneId")?,
            Text(Plan, "Package")?,
            Text(Plan, "Action")?
        )));
    }
    if Value["Kind"] == "Mail" {
        let Mail = &Value["Mail"]["Preview"]["Mail"];
        let mut Lines = vec![Locale.T(M::MailSent {
            Mailbox: OptionalText(Mail, "Mailbox"),
        })];
        Lines.extend(MailHeads(Mail, Locale));
        Lines.push(String::new());
        Lines.push(OptionalText(Mail, "Body").trim_end().to_owned());
        return Ok(Some(Lines.join("\n")));
    }
    if Value["Kind"] == "JobInteraction" {
        let Interaction = &Value["JobInteraction"];
        return Ok(Some(format!(
            "{}\n{}",
            ReceiptPreview(&Interaction["Preview"], Locale)?,
            Pretty(&Interaction["Value"])
        )));
    }
    if Value["Kind"] == "Research" {
        let Research = &Value["Research"];
        return Ok(Some(format!(
            "{}\n{}: {}\nSHA-256: {}\n{}: {} · {}: {}",
            Locale.T(M::ResearchReceipt),
            Locale.T(M::ResearchEvidence),
            Text(&Research["Evidence"], "Id")?,
            Text(&Research["Evidence"], "Sha256")?,
            Locale.T(M::ResearchWireBytes),
            Research["WireBytes"],
            Locale.T(M::ResearchDecodedBytes),
            Research["DecodedBytes"]
        )));
    }
    if Value["Kind"] == "Mcp" {
        return Ok(Some(format!(
            "{}\n{}: {}\n{}",
            Locale.T(M::McpReceipt),
            Locale.T(M::McpResultDigest),
            Text(&Value["Mcp"], "ResultDigest")?,
            ReceiptPreview(&Value["Mcp"]["Preview"], Locale)?
        )));
    }

    if Value["Kind"] == "JobSubmission" {
        return Ok(Some(format!(
            "{}\n{}: {}",
            Locale.T(M::JobAccepted),
            Locale.T(M::JobId),
            Text(&Value["JobSubmission"], "JobId")?
        )));
    }
    if Value["Kind"] == "Patch" {
        let Files: Vec<String> = Value["Patch"]["Files"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|File| {
                let Outcome = match File["Outcome"].as_str() {
                    Some("Created") => M::PatchCreated,
                    Some("Deleted") => M::PatchDeleted,
                    _ => M::PatchEdited,
                };
                format!(
                    "{} · {}",
                    crate::Present::OptionalText(&File["Path"]),
                    Locale.T(Outcome)
                )
            })
            .collect();
        return Ok(Some(format!(
            "{}\n{}",
            Locale.T(M::FileReceipt),
            Files.join("\n")
        )));
    }
    if Value["Kind"] == "Command" {
        let Command = &Value["Command"];
        let Status = match Command["Process"].as_str() {
            Some(Process) => format!(
                "{}: {Process} · {}",
                Locale.T(M::ProcessId),
                Locale.T(M::ProcessRunning)
            ),
            None => format!(
                "{}: {}\n{}: {}",
                Locale.T(M::CommandExit),
                Command["ExitCode"],
                Locale.T(M::CommandSignal),
                Command["Signal"]
            ),
        };
        return Ok(Some(format!(
            "{}\n{}\n{}: {}\n{}{}\n{}\n{}{}\n{}\n{}",
            Locale.T(M::CommandReceipt),
            Status,
            Locale.T(M::CommandDuration),
            Text(Command, "DurationMs")?,
            Locale.T(M::CommandStdout),
            Truncated(Command, "StdoutTruncated", Locale),
            Text(Command, "Stdout")?,
            Locale.T(M::CommandStderr),
            Truncated(Command, "StderrTruncated", Locale),
            Text(Command, "Stderr")?,
            ReceiptPreview(&Command["Preview"], Locale)?
        )));
    }
    if Value["Kind"] != "FileChange" {
        return Ok(None);
    }
    let Change = &Value["FileChange"];
    Ok(Some(format!(
        "{} · {}\n{}: {}\n{}",
        Locale.T(M::FileReceipt),
        Locale.T(if Change["Outcome"] == "Unchanged" {
            M::FileUnchanged
        } else {
            M::FileApplied
        }),
        Locale.T(M::FileAfter),
        Text(Change, "AfterVersion")?,
        ReceiptPreview(&Change["Preview"], Locale)?
    )))
}
fn Truncated(Value: &Value, Field: &str, Locale: &Locale) -> String {
    if Value[Field] == true {
        format!(" · {}", Locale.T(M::CommandTruncated))
    } else {
        String::new()
    }
}

/// One line naming a `JobSummary`: its identifier, kind and state, and why a
/// queued Job waits.
pub fn JobLine(Summary: &Value, Locale: &Locale) -> Result<String> {
    let mut Line = format!(
        "{} · {} · {}",
        Text(Summary, "Id")?,
        Text(Summary, "Kind")?,
        Locale.State(Text(Summary, "State")?)
    );
    if let Some(Waiting) = JobAdmission(Summary, Locale)? {
        Line.push_str(" · ");
        Line.push_str(&Waiting);
    }
    Ok(Line)
}
/// Why a queued Job waits, from `JobSummary.admission`; None when the Host
/// reports no reason.
pub fn JobAdmission(Summary: &Value, Locale: &Locale) -> Result<Option<String>> {
    let Some(Admission) = Summary.get("Admission").filter(|Value| !Value.is_null()) else {
        return Ok(None);
    };
    let Stamp = Text(Admission, "Since")?;
    let Since = crate::FormatDate(Stamp)
        .map_err(|Error| crate::Transport::Failure::New("Protocol.Invalid", Error))?;
    let Since = Since.as_str();
    let Phrase = match (Text(Admission, "WaitingFor")?, Admission["Holder"].as_str()) {
        ("Workspace", Some("Job")) => M::JobWaitingWorkspaceJob {
            Job: Text(Admission, "HolderJobId")?,
            Since,
        },
        ("Workspace", Some("OtherSession")) => M::JobWaitingWorkspaceOtherSession { Since },
        ("Workspace", Some("Run")) => M::JobWaitingWorkspaceRun { Since },
        ("Workspace", Some("External")) => M::JobWaitingWorkspaceExternal { Since },
        ("Workspace", _) => M::JobWaitingWorkspace { Since },
        ("SessionQuota", _) => M::JobWaitingSessionQuota { Since },
        ("PrincipalQuota", _) => M::JobWaitingPrincipalQuota { Since },
        _ => M::JobWaitingHostCapacity { Since },
    };
    Ok(Some(Locale.T(Phrase)))
}
/// The text of a `JobView`.
pub fn Job(Value: &Value, Locale: &Locale) -> Result<String> {
    let Summary = &Value["Summary"];
    let Outcome = match Value.get("Outcome") {
        None => Locale.T(M::JobPendingResult),
        // An outcome without a receipt is shown by its content.
        Some(Outcome) => match Receipt(&Outcome["Receipt"], Locale)? {
            Some(Receipt) => Receipt,
            None => Pretty(&Outcome["Content"]),
        },
    };
    let State = match JobAdmission(Summary, Locale)? {
        Some(Waiting) => format!("{} · {Waiting}", Locale.State(Text(Summary, "State")?)),
        None => Locale.State(Text(Summary, "State")?),
    };
    let mut Display = format!(
        "{}: {} · {}\n{}: {}\n{}: {}\n{}: {}\n{}\n{}\n{}",
        Locale.T(M::JobId),
        Text(Summary, "Id")?,
        State,
        Locale.T(M::JobKind),
        Text(Summary, "Kind")?,
        Locale.T(M::JobParentRun),
        Text(Summary, "RunId")?,
        Locale.T(M::JobOutputCursor),
        Text(Summary, "OutputCursor")?,
        Outcome,
        if Value["Error"].is_null() {
            String::new()
        } else {
            Value["Error"].to_string()
        },
        OptionalText(Value, "Note")
    );
    if let Some(Waits) = Value["WorkflowWaits"]
        .as_array()
        .filter(|Entries| !Entries.is_empty())
    {
        Display.push_str(&format!(
            "\n{}\n{}\n{}",
            Locale.T(M::WorkflowWaits),
            Locale.T(M::WorkflowWaitHint),
            Locale.T(M::WorkflowSignalCommand)
        ));
        for Wait in Waits {
            Display.push_str(&format!(
                "\n{} · {} · {}\n{}: {}",
                Text(Wait, "StepPath")?,
                Locale.T(if Wait["Kind"] == "Timer" {
                    M::WorkflowWaitTimer
                } else if Wait["Kind"] == "Retry" {
                    M::WorkflowRetry
                } else {
                    M::WorkflowWaitSignal
                }),
                Locale.State(Text(Wait, "State")?),
                Locale.T(M::WorkflowWaitDeadline),
                crate::Waits::Timestamp(&Wait["DeadlineUnixMs"])
            ));
            if Wait["WakeUnixMs"].is_number() {
                Display.push_str(&format!(
                    "\n{}: {}",
                    Locale.T(M::WorkflowWakeTime),
                    crate::Waits::Timestamp(&Wait["WakeUnixMs"])
                ));
            }
            if let Some(Signal) = Wait["Signal"].as_str() {
                Display.push_str(&format!("\n{}: {Signal}", Locale.T(M::WorkflowSignalName)));
            }
            if let Some(Label) = Wait["IdempotencyKey"].as_str() {
                Display.push_str(&format!("\n{}: {Label}", Locale.T(M::WorkflowSignalKey)));
            }
        }
    }
    if let Some(Steps) = Value["WorkflowSteps"].as_array() {
        Display.push_str(&format!("\n{}", Locale.T(M::WorkflowSteps)));
        for Step in Steps {
            Display.push_str(&format!(
                "\n{} · {} {} · {}\n{}: {}\n{}: {}",
                // A step outside any loop or branch is addressed by its node alone.
                match Step["StepPath"].as_str() {
                    Some(Path) => Path,
                    None => Text(Step, "NodeId")?,
                },
                Locale.T(M::WorkflowAttempt),
                Step["Attempt"],
                Locale.State(Text(Step, "State")?),
                Locale.T(M::WorkflowInput),
                Step["Input"],
                Locale.T(M::WorkflowOutput),
                Step["Output"]
            ));
            if !Step["Error"].is_null() {
                Display.push_str(&format!("\n{}", Step["Error"]));
            }
            Display.push_str(&OrchestrationStep(Step, Locale));
        }
    }
    Display.push_str(&Orchestration(Value, Locale)?);
    Ok(Display)
}
fn Orchestration(Value: &Value, Locale: &Locale) -> Result<String> {
    let mut Text = String::new();
    let Budget = &Value["WorkflowBudget"];
    if Budget.is_object() {
        Text.push_str(&format!(
            "\n{}\n{}: {} / {}\n{}: {} / {}",
            Locale.T(M::WorkflowBudget),
            Locale.T(M::WorkflowBudgetTurns),
            Budget["Turns"],
            Budget["MaxTurns"],
            Locale.T(M::WorkflowBudgetTokens),
            Budget["ChargedTokens"],
            Budget["MaxOutputTokens"]
        ));
    }
    if let Some(Iterations) = Value["WorkflowIterations"].as_array() {
        for Item in Iterations {
            Text.push_str(&format!(
                "\n{} · {} {} · {} · {}",
                Item["LoopPath"],
                Locale.T(M::WorkflowIteration),
                Item["Iteration"],
                Locale.State(crate::Wire::Text(Item, "State")?),
                Item["StateDigest"]
            ));
        }
    }
    Ok(Text)
}
fn OrchestrationStep(Step: &Value, Locale: &Locale) -> String {
    let mut Text = String::new();
    if Step["Iteration"].is_number() {
        Text.push_str(&format!(
            "\n{}: {} · {}",
            Locale.T(M::WorkflowIteration),
            Step["Iteration"],
            Step["LoopPath"]
        ));
    }
    let Output = &Step["Output"];
    if matches!(Output["Status"].as_str(), Some("Completed" | "Exhausted"))
        && Output["Iterations"].is_number()
    {
        let Status = if Output["Status"] == "Exhausted" {
            Locale.T(M::StateExhausted)
        } else {
            Locale.T(M::StateCompleted)
        };
        Text.push_str(&format!(
            "\n{}: {} · {}: {}",
            Locale.T(M::WorkflowLoopResult),
            Status,
            Locale.T(M::WorkflowIterations),
            Output["Iterations"]
        ));
    }
    let Retry = &Step["Retry"];
    if Retry.is_object() {
        let Certainty = match Retry["Certainty"].as_str() {
            Some("NotDispatched") => M::WorkflowNotDispatched,
            Some("NotExecuted") => M::WorkflowNotExecuted,
            Some("Failed") => M::WorkflowKnownFailure,
            _ => M::WorkflowUnknownResult,
        };
        Text.push_str(&format!(
            "\n{}: {}\n{}: {}\n{}: {}",
            Locale.T(M::WorkflowRetryReason),
            Retry["Failure"]["Code"],
            Locale.T(M::WorkflowCertainty),
            Locale.T(Certainty),
            Locale.T(M::WorkflowWakeTime),
            crate::Waits::Timestamp(&Retry["NextEligibleUnixMs"])
        ));
    }
    Text
}
/// The text of a `JobOutputPage`.
pub fn JobOutput(Value: &Value, Locale: &Locale) -> Result<String> {
    let Page: ArmillaryProtocol::JobOutputPage = crate::Wire::Decode(Value)?;
    Ok(JobOutputText(
        &Page.Entries,
        Page.Complete,
        Page.Truncated,
        Locale,
    ))
}
/// The text of Job output chunks, marked when more output exists than is shown.
pub fn JobOutputText(
    Entries: &[ArmillaryProtocol::JobOutputChunk],
    Complete: bool,
    Truncated: bool,
    Locale: &Locale,
) -> String {
    let mut Text = Entries
        .iter()
        .map(|Entry| format!("[{}] {}", Entry.Stream, Entry.Text))
        .collect::<Vec<_>>()
        .join("");
    if Truncated || !Complete {
        Text.push_str(&format!("\n{}", Locale.T(M::JobOutputIncomplete)));
    }
    Text
}

/// The Workflow step an approval belongs to; empty for an approval outside a Workflow.
pub fn WorkflowScope(Approval: &Value, Locale: &Locale) -> Result<String> {
    let Some(Scope) = Approval.get("Workflow") else {
        return Ok(String::new());
    };
    let Scope: ArmillaryProtocol::WorkflowApprovalScope = crate::Wire::Decode(Scope)?;
    Ok(Locale.T(M::WorkflowApprovalScope {
        Job: &Scope.JobId,
        Path: &Scope.StepPath,
        Attempt: &Scope.Attempt.to_string(),
    }))
}
